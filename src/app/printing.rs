//! Full-resolution image printing with OS-native printer dialogs.
//!
//! The shared layout pipeline prepares a print-ready multipage document before
//! handing it to the native Windows, XDG portal, or macOS print interface.

use super::loading::{load_entry_content_with_metadata, read_entry_bytes_cancellable};
use super::types::{LoadedImage, ViewerApp};
use crate::imaging::entry::ImageEntry;
use crate::decoder::ImageRsDecoder;
use crate::imaging::core::ImageFormat;
use image::codecs::jpeg::JpegEncoder;
use image::codecs::png::{CompressionType, FilterType as PngFilterType, PngEncoder};
use image::imageops::{FilterType, overlay, resize};
use image::{ExtendedColorType, ImageEncoder, RgbImage, RgbaImage};
use rayon::prelude::*;
use std::collections::HashMap;
use std::fs;
#[cfg(any(target_os = "linux", target_os = "macos"))]
use std::io::{Seek, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{SystemTime, UNIX_EPOCH};

const PRINT_DPI: f32 = 300.0;
const A4_WIDTH_MM: f32 = 210.0;
const A4_HEIGHT_MM: f32 = 297.0;
const PREVIEW_DPI: f32 = 24.0;
const PREVIEW_SOURCE_MAX_EDGE: u32 = 640;
const PREVIEW_SOURCE_CACHE_BUDGET: usize = 384 * 1024 * 1024;
const RESIZED_IMAGE_CACHE_BUDGET: usize = 128 * 1024 * 1024;
const PREVIEW_JPEG_QUALITY: u8 = 88;

static PRINT_JOB_ID: AtomicU64 = AtomicU64::new(0);
static PRINT_FONT_DATABASE: OnceLock<Arc<resvg::usvg::fontdb::Database>> = OnceLock::new();
static PRINT_RENDER_POOL: OnceLock<rayon::ThreadPool> = OnceLock::new();

fn print_render_pool() -> &'static rayon::ThreadPool {
    PRINT_RENDER_POOL.get_or_init(|| {
        rayon::ThreadPoolBuilder::new()
            .num_threads(2)
            .thread_name(|index| format!("jpeg-viewer-print-{index}"))
            .build()
            .expect("the bounded print-rendering pool should be constructible")
    })
}

struct TemporaryPrintDirectory(PathBuf);

impl Drop for TemporaryPrintDirectory {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum PrintLayoutPreset {
    OnePerPage,
    TwoPerPage,
    FourPerPage,
    ContactSheet,
    Custom,
    BestFit,
}

impl PrintLayoutPreset {
    fn label(self) -> &'static str {
        match self {
            Self::OnePerPage => "One photo per page",
            Self::TwoPerPage => "Two photos per page",
            Self::FourPerPage => "Four photos per page",
            Self::ContactSheet => "Contact sheet (20 per page)",
            Self::Custom => "Custom grid",
            Self::BestFit => "Best fit (automatic grouping)",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum PrintOrientation {
    Automatic,
    Portrait,
    Landscape,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct PrintImagePlacement {
    pub(crate) scale_percent: f32,
    pub(crate) position_x: f32,
    pub(crate) position_y: f32,
}

impl Default for PrintImagePlacement {
    fn default() -> Self {
        Self {
            scale_percent: 100.0,
            position_x: 50.0,
            position_y: 50.0,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct PrintLayoutSettings {
    pub(crate) preset: PrintLayoutPreset,
    pub(crate) orientation: PrintOrientation,
    pub(crate) columns: u32,
    pub(crate) rows: u32,
    pub(crate) margin_top_mm: f32,
    pub(crate) margin_right_mm: f32,
    pub(crate) margin_bottom_mm: f32,
    pub(crate) margin_left_mm: f32,
    pub(crate) gap_mm: f32,
    pub(crate) borderless: bool,
    pub(crate) actual_size: bool,
    /// Rotate an image by 90 degrees when that gives it a larger fitted area
    /// inside its assigned cell.
    pub(crate) auto_rotate_images: bool,
    /// Per-source placement. These settings affect printed output only and do
    /// not modify or persist changes to the original image.
    pub(crate) selected_image: usize,
    pub(crate) image_placements: Vec<PrintImagePlacement>,
    pub(crate) show_filenames: bool,
    pub(crate) caption: String,
}

impl Default for PrintLayoutSettings {
    fn default() -> Self {
        Self {
            preset: PrintLayoutPreset::OnePerPage,
            orientation: PrintOrientation::Automatic,
            columns: 3,
            rows: 4,
            margin_top_mm: 10.0,
            margin_right_mm: 10.0,
            margin_bottom_mm: 10.0,
            margin_left_mm: 10.0,
            gap_mm: 4.0,
            borderless: false,
            actual_size: false,
            auto_rotate_images: false,
            selected_image: 0,
            image_placements: Vec::new(),
            show_filenames: false,
            caption: String::new(),
        }
    }
}

impl PrintLayoutSettings {
    fn grid(&self, landscape: bool) -> (usize, usize) {
        match self.preset {
            PrintLayoutPreset::OnePerPage => (1, 1),
            PrintLayoutPreset::TwoPerPage => {
                if landscape { (2, 1) } else { (1, 2) }
            }
            PrintLayoutPreset::FourPerPage => (2, 2),
            PrintLayoutPreset::ContactSheet => {
                if landscape { (5, 4) } else { (4, 5) }
            }
            PrintLayoutPreset::Custom => (
                self.columns.clamp(1, 8) as usize,
                self.rows.clamp(1, 8) as usize,
            ),
            // BestFit uses per-page row packing and doesn't use a fixed grid.
            PrintLayoutPreset::BestFit => (1, 1),
        }
    }

    fn photos_per_page(&self) -> usize {
        let (columns, rows) = self.grid(false);
        columns.saturating_mul(rows).max(1)
    }
}

struct PrintSourceImage {
    entry: ImageEntry,
    label: String,
    /// Original display-oriented dimensions, used for physical-size placement.
    width: u32,
    height: u32,
    /// Bounded-resolution RGB source retained in RAM for fast layout previews.
    preview: Arc<RgbImage>,
    /// True when this source represents the unsaved working copy of the active image.
    is_edited: bool,
}

#[derive(Clone, Copy, Debug)]
struct PrintLayoutCell {
    /// Position relative to the printable area's top-left corner, in mm.
    x_mm: f32,
    y_mm: f32,
    width_mm: f32,
    height_mm: f32,
}

#[derive(Clone, Debug)]
struct PrintPagePlan {
    start: usize,
    end: usize,
    /// `None` means use the selected fixed grid. `Some` contains one variable
    /// rectangle per source image for BestFit pages.
    cells: Option<Vec<PrintLayoutCell>>,
}

#[derive(Clone, Debug)]
struct BestFitRow {
    start_offset: usize,
    count: usize,
}

#[derive(Clone, Debug, Default)]
struct BestFitState {
    rows: Vec<BestFitRow>,
}

#[derive(Default)]
struct PrintResizeCache {
    entries: HashMap<(usize, u32, u32, bool), (Arc<RgbImage>, u64)>,
    bytes: usize,
    clock: u64,
}

impl PrintResizeCache {
    fn get(&mut self, key: (usize, u32, u32, bool)) -> Option<Arc<RgbImage>> {
        self.clock = self.clock.wrapping_add(1);
        let stamp = self.clock;
        self.entries.get_mut(&key).map(|(image, used)| {
            *used = stamp;
            Arc::clone(image)
        })
    }

    fn insert(&mut self, key: (usize, u32, u32, bool), image: RgbImage) -> Arc<RgbImage> {
        let image = Arc::new(image);
        let image_bytes = image.as_raw().len();
        if image_bytes > RESIZED_IMAGE_CACHE_BUDGET {
            return image;
        }

        self.clock = self.clock.wrapping_add(1);
        // Replacing an existing entry must first release its accounting; this
        // can happen when parallel page renders race to populate the same key.
        if let Some((old_image, _)) = self.entries.remove(&key) {
            self.bytes = self.bytes.saturating_sub(old_image.as_raw().len());
        }
        while self.bytes.saturating_add(image_bytes) > RESIZED_IMAGE_CACHE_BUDGET {
            let Some(oldest_key) = self
                .entries
                .iter()
                .min_by_key(|(_, (_, used))| *used)
                .map(|(key, _)| *key)
            else {
                break;
            };
            if let Some((old_image, _)) = self.entries.remove(&oldest_key) {
                self.bytes = self.bytes.saturating_sub(old_image.as_raw().len());
            }
        }
        self.bytes = self.bytes.saturating_add(image_bytes);
        self.entries.insert(key, (Arc::clone(&image), self.clock));
        image
    }
}

pub(crate) struct PreparedPrintJob {
    pub(crate) pdf_path: PathBuf,
    pub(crate) page_count: usize,
    #[cfg(target_os = "windows")]
    pub(crate) page_paths: Vec<PathBuf>,
    /// JPEG-compressed 24-DPI preview pages. These are never used as print output.
    pub(crate) preview_paths: Vec<PathBuf>,
    /// Preview-resolution images and original source entries, retained in RAM.
    source_images: Vec<PrintSourceImage>,
    /// Only the active image can have unsaved edits; retain its full-resolution copy
    /// so final printing does not silently revert those edits.
    edited_image: Option<(PathBuf, Arc<RgbaImage>)>,
    resized_cache: Arc<Mutex<PrintResizeCache>>,
    pub(crate) actual_size: bool,
    pub(crate) skipped: Vec<String>,
    _temporary_directory: TemporaryPrintDirectory,
}

pub(crate) type PrintBuildResult =
    Result<PreparedPrintJob, (PreparedPrintJob, String)>;

impl ViewerApp {
    /// Queue the current image for printing. Source previews are prepared at a
    /// bounded resolution; full-resolution decoding is deferred until Print.
    pub(crate) fn print_current_image(&mut self, ctx: &egui::Context) {
        match self.workspace.active_kind() {
            super::workspace::WorkspaceTabKind::Masonry => {
                let entries = self
                    .workspace
                    .active_tab()
                    .map(|tab| {
                        tab.entries
                            .iter()
                            .filter(|entry| tab.selected.contains(&entry.get_id()))
                            .cloned()
                            .collect::<Vec<_>>()
                    })
                    .unwrap_or_default();
                if entries.is_empty() {
                    self.queue_status = Some("Select one or more images in Masonry to print.".to_owned());
                } else {
                    self.print_entries(entries, ctx);
                }
                return;
            }
            super::workspace::WorkspaceTabKind::Viewer
            | super::workspace::WorkspaceTabKind::Image => {}
            super::workspace::WorkspaceTabKind::Compare
            | super::workspace::WorkspaceTabKind::Welcome => {
                self.queue_status = Some("The active workspace has no printable image.".to_owned());
                return;
            }
        }
        if self.is_home_surface_active() {
            self.queue_status = Some("There is no image to print.".to_owned());
            return;
        }

        let Some(entry) = self.image_entries.get(self.current_index).cloned() else {
            self.queue_status = Some("There is no image to print.".to_owned());
            return;
        };
        self.print_entries(vec![entry], ctx);
    }

    /// Open the native print editor and prepare low-resolution source renditions.
    pub(crate) fn print_entries(&mut self, entries: Vec<ImageEntry>, ctx: &egui::Context) {
        if self.print_window_open
            || self.printing_receiver.is_some()
            || self.print_build_receiver.is_some()
            || self.print_final_receiver.is_some()
            || self.printing_result_receiver.is_some()
        {
            self.queue_status = Some("A print job is already in progress.".to_owned());
            return;
        }

        let mut seen = std::collections::HashSet::new();
        let entries = entries
            .into_iter()
            .filter(|entry| seen.insert(entry.get_id()))
            .collect::<Vec<_>>();
        if entries.is_empty() {
            self.queue_status = Some("No images were selected for printing.".to_owned());
            return;
        }

        let edited_image = self.edit_session.as_ref().and_then(|session| {
            session
                .dirty
                .then(|| (session.source_path.clone(), Arc::new(session.materialized_image())))
        });

        let requested_count = entries.len();
        self.pending_print_summary = None;
        self.print_layout_settings = PrintLayoutSettings::default();
        self.print_layout_job = None;
        self.print_preview_job = None;
        self.print_preview_settings = None;
        self.print_preview_page = 0;
        self.print_preview_texture = None;
        self.print_preview_error = None;
        self.print_window_open = true;
        self.print_window_generation = self.print_window_generation.wrapping_add(1);
        self.print_window_initialized = false;

        let (sender, receiver) = mpsc::channel();
        self.printing_receiver = Some(receiver);
        self.queue_status = Some(format!(
            "Preparing {requested_count} image{} for the print editor…",
            if requested_count == 1 { "" } else { "s" }
        ));

        let repaint = ctx.clone();
        rayon::spawn(move || {
            let result = prepare_print_sources(entries, edited_image);
            let _ = sender.send(result);
            repaint.request_repaint();
        });
    }

    /// Poll source preparation, preview rendering, full-resolution rendering,
    /// and asynchronous platform print requests.
    pub(crate) fn process_printing(&mut self, ctx: &egui::Context) {
        let completed_print = self.printing_result_receiver.as_ref().and_then(|receiver| {
            match receiver.try_recv() {
                Ok(result) => Some(result),
                Err(mpsc::TryRecvError::Empty) => None,
                Err(mpsc::TryRecvError::Disconnected) => Some(Err(
                    "The system print request stopped unexpectedly.".to_owned(),
                )),
            }
        });
        if let Some(result) = completed_print {
            self.printing_result_receiver = None;
            self.set_print_result_status(result);
        }

        let completed_final = self.print_final_receiver.as_ref().and_then(|receiver| {
            match receiver.try_recv() {
                Ok(result) => Some(Some(result)),
                Err(mpsc::TryRecvError::Empty) => None,
                Err(mpsc::TryRecvError::Disconnected) => Some(None),
            }
        });
        if let Some(result) = completed_final {
            self.print_final_receiver = None;
            if self.print_window_open {
                match result {
                    Some(Ok(job)) => {
                        self.print_window_open = false;
                        self.print_window_initialized = false;
                        self.print_layout_job = None;
                        self.print_preview_job = None;
                        self.print_preview_settings = None;
                        self.print_preview_texture = None;
                        self.submit_prepared_print_job(job, ctx);
                    }
                    Some(Err((job, error))) => {
                        self.print_preview_job = Some(job);
                        self.queue_status = Some(format!("Could not prepare full-resolution print pages: {error}"));
                    }
                    None => {
                        self.queue_status = Some("The full-resolution print worker stopped unexpectedly.".to_owned());
                    }
                }
            }
        }

        let completed_preview = self.print_build_receiver.as_ref().and_then(|receiver| {
            match receiver.try_recv() {
                Ok(result) => Some(Some(result)),
                Err(mpsc::TryRecvError::Empty) => None,
                Err(mpsc::TryRecvError::Disconnected) => Some(None),
            }
        });
        if let Some(result) = completed_preview {
            self.print_build_receiver = None;
            if self.print_window_open {
                match result {
                    Some(Ok(job)) => {
                        self.print_preview_page = 0;
                        self.print_preview_texture = None;
                        self.print_preview_error = None;
                        self.print_preview_job = Some(job);
                        self.queue_status = Some("Preview ready. Adjust the settings and update the preview when needed.".to_owned());
                    }
                    Some(Err((job, error))) => {
                        self.print_layout_job = Some(job);
                        self.print_preview_settings = None;
                        self.print_preview_error = Some(error.clone());
                        self.queue_status = Some(format!("Could not render print preview: {error}"));
                    }
                    None => {
                        self.queue_status = Some("The print-preview worker stopped unexpectedly.".to_owned());
                    }
                }
            }
        }

        let Some(receiver) = self.printing_receiver.as_ref() else {
            return;
        };
        let received = match receiver.try_recv() {
            Ok(result) => Some(result),
            Err(mpsc::TryRecvError::Empty) => None,
            Err(mpsc::TryRecvError::Disconnected) => Some(Err(
                "The image-print preparation worker stopped unexpectedly.".to_owned(),
            )),
        };
        let Some(result) = received else {
            return;
        };
        self.printing_receiver = None;

        if !self.print_window_open {
            return;
        }
        match result {
            Ok(job) if job.source_images.is_empty() => {
                let detail = job
                    .skipped
                    .first()
                    .cloned()
                    .unwrap_or_else(|| "No printable images were produced.".to_owned());
                self.close_print_window();
                self.queue_status = Some(format!("Nothing was printed. {detail}"));
            }
            Ok(job) => {
                self.print_layout_settings.selected_image = 0;
                self.print_layout_settings.image_placements = vec![
                    PrintImagePlacement::default();
                    job.source_images.len()
                ];
                self.print_preview_page = 0;
                self.start_print_preview_build(job, ctx);
            }
            Err(error) => {
                self.close_print_window();
                self.queue_status = Some(format!("Could not prepare images for printing: {error}"));
            }
        }
    }

    fn start_print_preview_build(&mut self, job: PreparedPrintJob, ctx: &egui::Context) {
        let settings = self.print_layout_settings.clone();
        self.print_preview_settings = Some(settings.clone());
        self.print_preview_texture = None;
        self.print_preview_error = None;
        self.print_preview_page = 0;
        self.queue_status = Some("Rendering low-resolution print preview…".to_owned());
        let (sender, receiver) = mpsc::channel();
        self.print_build_receiver = Some(receiver);
        let repaint = ctx.clone();
        rayon::spawn(move || {
            let result = build_print_layout(job, settings);
            let _ = sender.send(result);
            repaint.request_repaint();
        });
    }

    fn start_final_print_build(&mut self, job: PreparedPrintJob, ctx: &egui::Context) {
        let settings = self.print_layout_settings.clone();
        self.queue_status = Some("Rendering full-resolution print pages…".to_owned());
        let (sender, receiver) = mpsc::channel();
        self.print_final_receiver = Some(receiver);
        let repaint = ctx.clone();
        rayon::spawn(move || {
            let result = build_final_print_layout(job, settings);
            let _ = sender.send(result);
            repaint.request_repaint();
        });
    }

    fn close_print_window(&mut self) {
        self.print_window_open = false;
        self.print_window_initialized = false;
        self.print_layout_job = None;
        self.print_preview_job = None;
        self.print_preview_settings = None;
        self.print_preview_texture = None;
        self.print_preview_error = None;
        self.printing_receiver = None;
        self.print_build_receiver = None;
        self.print_final_receiver = None;
    }

    /// One native OS viewport contains both the layout controls and page preview.
    /// It follows the same viewport/decorations pattern as Help and Settings.
    pub(crate) fn render_print_window(&mut self, ctx: &egui::Context) {
        if !self.print_window_open {
            return;
        }

        let generation = self.print_window_generation;
        let viewport_id = egui::ViewportId::from_hash_of(("jpeg_viewer_print_viewport", generation));
        let size = egui::vec2(1_220.0, 840.0);
        let mut builder = egui::ViewportBuilder::default()
            .with_app_id("com.jpegviewer.JpegViewer")
            .with_icon(crate::application_window_icon_data())
            .with_title("Print · JPEG Viewer")
            .with_min_inner_size([960.0, 640.0])
            .with_resizable(true)
            .with_decorations(true)
            .with_transparent(false)
            .with_clamp_size_to_monitor_size(true);
        if !self.print_window_initialized {
            builder = builder
                .with_inner_size(size)
                .with_position(crate::app::settings_menu::centered_on_main_monitor(ctx, size))
                .with_active(true);
            self.print_window_initialized = true;
        }

        let active_job = self.print_preview_job.as_ref().or(self.print_layout_job.as_ref());
        let image_count = active_job.map_or(0, |job| job.source_images.len());
        let skipped_count = active_job.map_or(0, |job| job.skipped.len());
        let source_labels = active_job
            .map(|job| job.source_images.iter().map(|source| source.label.clone()).collect::<Vec<_>>())
            .unwrap_or_default();
        if self.print_layout_settings.image_placements.len() != image_count {
            self.print_layout_settings.image_placements = vec![PrintImagePlacement::default(); image_count];
        }
        self.print_layout_settings.selected_image = self
            .print_layout_settings
            .selected_image
            .min(image_count.saturating_sub(1));

        let page_count = self.print_preview_job.as_ref().map_or(0, |job| job.page_count);
        if page_count > 0 {
            self.print_preview_page = self.print_preview_page.min(page_count - 1);
        }
        let preview_path = self.print_preview_job.as_ref().and_then(|job| {
            job.preview_paths.get(self.print_preview_page).cloned()
        });
        if self
            .print_preview_texture
            .as_ref()
            .is_none_or(|(loaded_page, _)| *loaded_page != self.print_preview_page)
        {
            self.print_preview_texture = None;
            self.print_preview_error = None;
            if let Some(path) = preview_path {
                match image::open(&path) {
                    Ok(image) => {
                        let rgb = image.into_rgb8();
                        let dimensions = [rgb.width() as usize, rgb.height() as usize];
                        let color_image = egui::ColorImage::from_rgb(dimensions, rgb.as_raw());
                        self.print_preview_texture = Some((
                            self.print_preview_page,
                            ctx.load_texture(
                                format!("jpeg_viewer_print_preview_{}", self.print_preview_page),
                                color_image,
                                egui::TextureOptions::LINEAR,
                            ),
                        ));
                    }
                    Err(error) => {
                        self.print_preview_error = Some(format!("Could not load preview page: {error}"));
                    }
                }
            }
        }

        let preview_texture = self.print_preview_texture.as_ref().map(|(_, texture)| texture.clone());
        let preview_error = self.print_preview_error.clone();
        let page_aspect = preview_texture.as_ref().map_or(A4_WIDTH_MM / A4_HEIGHT_MM, |texture| {
            let dimensions = texture.size();
            dimensions[0] as f32 / dimensions[1].max(1) as f32
        });
        let busy = self.printing_receiver.is_some()
            || self.print_build_receiver.is_some()
            || self.print_final_receiver.is_some();

        let mut close_requested = false;
        let mut cancel_clicked = false;
        let mut update_preview_clicked = false;
        let mut print_clicked = false;
        let mut previous_page_clicked = false;
        let mut next_page_clicked = false;

        ctx.show_viewport_immediate(viewport_id, builder, |ui, _class| {
            let viewport_ctx = ui.ctx().clone();
            if viewport_ctx.input(|input| input.viewport().close_requested()) {
                close_requested = true;
                viewport_ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                return;
            }

            let [r, g, b, _] = ui.visuals().panel_fill.to_srgba_unmultiplied();
            ui.painter().rect_filled(
                ui.max_rect(),
                crate::ui_theme::square_corner_radius(ui.ctx()),
                egui::Color32::from_rgb(r, g, b),
            );

            egui::Frame::central_panel(&viewport_ctx.global_style())
                .inner_margin(egui::Margin::same(12))
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.heading("Print photos");
                        ui.separator();
                        if image_count > 0 {
                            ui.label(format!("{image_count} image{}", if image_count == 1 { "" } else { "s" }));
                        }
                        if skipped_count > 0 {
                            ui.label(egui::RichText::new(format!("{skipped_count} skipped")).color(ui.visuals().warn_fg_color));
                        }
                        if busy {
                            ui.spinner();
                            if self.print_final_receiver.is_some() {
                                ui.label("Preparing full-resolution print output…");
                            } else if self.print_build_receiver.is_some() {
                                ui.label("Updating preview…");
                            } else {
                                ui.label("Preparing source images…");
                            }
                        }
                    });
                    ui.separator();

                    ui.columns(2, |columns| {
                        egui::ScrollArea::vertical()
                            .id_salt("jpeg_viewer_print_settings_scroll")
                            .show(&mut columns[0], |ui| {
                                ui.add_enabled_ui(!busy && image_count > 0, |ui| {
                                    ui.heading("Page layout");
                                    egui::ComboBox::from_id_salt("jpeg_viewer_print_layout_preset")
                                        .selected_text(self.print_layout_settings.preset.label())
                                        .show_ui(ui, |ui| {
                                            ui.selectable_value(&mut self.print_layout_settings.preset, PrintLayoutPreset::OnePerPage, PrintLayoutPreset::OnePerPage.label());
                                            ui.selectable_value(&mut self.print_layout_settings.preset, PrintLayoutPreset::TwoPerPage, PrintLayoutPreset::TwoPerPage.label());
                                            ui.selectable_value(&mut self.print_layout_settings.preset, PrintLayoutPreset::FourPerPage, PrintLayoutPreset::FourPerPage.label());
                                            ui.selectable_value(&mut self.print_layout_settings.preset, PrintLayoutPreset::ContactSheet, PrintLayoutPreset::ContactSheet.label());
                                            ui.selectable_value(&mut self.print_layout_settings.preset, PrintLayoutPreset::Custom, PrintLayoutPreset::Custom.label());
                                            ui.selectable_value(&mut self.print_layout_settings.preset, PrintLayoutPreset::BestFit, PrintLayoutPreset::BestFit.label());
                                        });
                                    egui::ComboBox::from_id_salt("jpeg_viewer_print_orientation")
                                        .selected_text(match self.print_layout_settings.orientation {
                                            PrintOrientation::Automatic => "Automatic orientation",
                                            PrintOrientation::Portrait => "Portrait",
                                            PrintOrientation::Landscape => "Landscape",
                                        })
                                        .show_ui(ui, |ui| {
                                            ui.selectable_value(&mut self.print_layout_settings.orientation, PrintOrientation::Automatic, "Automatic");
                                            ui.selectable_value(&mut self.print_layout_settings.orientation, PrintOrientation::Portrait, "Portrait");
                                            ui.selectable_value(&mut self.print_layout_settings.orientation, PrintOrientation::Landscape, "Landscape");
                                        });
                                    if self.print_layout_settings.preset == PrintLayoutPreset::BestFit {
                                        ui.label(egui::RichText::new("Keeps each photo's natural orientation, stacks wide photos as full-width rows, and places portrait photos side-by-side when they fit. Up to 8 rows and 8 photos per row.").small().weak());
                                    }
                                    ui.add_enabled_ui(self.print_layout_settings.preset != PrintLayoutPreset::BestFit, |ui| {
                                        ui.checkbox(
                                            &mut self.print_layout_settings.auto_rotate_images,
                                            "Auto-rotate images to fit their cells",
                                        );
                                    });
                                    if self.print_layout_settings.preset == PrintLayoutPreset::BestFit {
                                        ui.label(egui::RichText::new("Best fit creates cells using each photo's natural orientation; fixed-grid auto-rotation is not needed in this mode.").small().weak());
                                    }
                                    if self.print_layout_settings.preset == PrintLayoutPreset::Custom {
                                        ui.horizontal(|ui| {
                                            ui.label("Columns");
                                            ui.add(egui::DragValue::new(&mut self.print_layout_settings.columns).range(1..=8));
                                            ui.label("Rows");
                                            ui.add(egui::DragValue::new(&mut self.print_layout_settings.rows).range(1..=8));
                                        });
                                    }
                                    if self.print_layout_settings.preset == PrintLayoutPreset::BestFit {
                                        let preview_matches = self.print_preview_settings.as_ref() == Some(&self.print_layout_settings);
                                        if preview_matches {
                                            ui.label(format!("{} page(s) at the current layout", page_count));
                                        } else {
                                            ui.label("Page count is calculated when the preview updates.");
                                        }
                                    } else {
                                        ui.label(format!("{} page(s) at the current layout", estimated_page_count(image_count, &self.print_layout_settings)));
                                    }
                                    ui.separator();

                                    ui.heading("Margins and spacing");
                                    ui.checkbox(&mut self.print_layout_settings.borderless, "Borderless / full-bleed layout");
                                    if self.print_layout_settings.borderless {
                                        ui.label(egui::RichText::new("Uses the full page area. A borderless paper size must also be selected in the printer driver; ordinary printers will clip content at their hardware margins.").small().weak());
                                    }
                                    ui.add_enabled_ui(!self.print_layout_settings.borderless, |ui| {
                                        ui.horizontal(|ui| {
                                            ui.label("Top");
                                            ui.add(egui::DragValue::new(&mut self.print_layout_settings.margin_top_mm).range(0.0..=50.0).speed(0.2).suffix(" mm"));
                                            ui.label("Right");
                                            ui.add(egui::DragValue::new(&mut self.print_layout_settings.margin_right_mm).range(0.0..=50.0).speed(0.2).suffix(" mm"));
                                        });
                                        ui.horizontal(|ui| {
                                            ui.label("Bottom");
                                            ui.add(egui::DragValue::new(&mut self.print_layout_settings.margin_bottom_mm).range(0.0..=50.0).speed(0.2).suffix(" mm"));
                                            ui.label("Left");
                                            ui.add(egui::DragValue::new(&mut self.print_layout_settings.margin_left_mm).range(0.0..=50.0).speed(0.2).suffix(" mm"));
                                        });
                                    });
                                    ui.add(egui::Slider::new(&mut self.print_layout_settings.gap_mm, 0.0..=20.0).text("Photo spacing").suffix(" mm"));
                                    ui.separator();

                                    ui.heading("Image sizing and position");
                                    ui.checkbox(&mut self.print_layout_settings.actual_size, "Actual size (300 pixels per inch)");
                                    if self.print_layout_settings.actual_size {
                                        ui.label(egui::RichText::new("Each image is placed at its 300-DPI physical size. The scale control is disabled; images larger than their cell are cropped.").small().weak());
                                    } else {
                                        ui.label(egui::RichText::new("Fit keeps the whole image visible and does not enlarge small source images before the placement scale is applied.").small().weak());
                                    }
                                    egui::ComboBox::from_id_salt("jpeg_viewer_print_selected_image")
                                        .selected_text(format!(
                                            "Photo {}: {}",
                                            self.print_layout_settings.selected_image + 1,
                                            source_labels.get(self.print_layout_settings.selected_image)
                                                .map(|label| truncate_print_label(label, 48))
                                                .unwrap_or_else(|| "Image".to_owned())
                                        ))
                                        .show_ui(ui, |ui| {
                                            for (index, label) in source_labels.iter().enumerate() {
                                                ui.selectable_value(
                                                    &mut self.print_layout_settings.selected_image,
                                                    index,
                                                    format!("Photo {}: {}", index + 1, truncate_print_label(label, 48)),
                                                );
                                            }
                                        });
                                    if let Some(placement) = self.print_layout_settings.image_placements.get_mut(self.print_layout_settings.selected_image) {
                                        ui.add_enabled_ui(!self.print_layout_settings.actual_size, |ui| {
                                            ui.add(egui::Slider::new(&mut placement.scale_percent, 25.0..=200.0).text("Image scale").suffix("%"));
                                        });
                                        ui.add(egui::Slider::new(&mut placement.position_x, 0.0..=100.0).text("Horizontal position").suffix("%"));
                                        ui.add(egui::Slider::new(&mut placement.position_y, 0.0..=100.0).text("Vertical position").suffix("%"));
                                        if crate::app::ui::button(ui, "Reset this photo's placement").clicked() {
                                            *placement = PrintImagePlacement::default();
                                        }
                                    }
                                    ui.label(egui::RichText::new("Position is relative to the photo cell: 0% is left/top and 100% is right/bottom.").small().weak());
                                    ui.separator();

                                    ui.heading("Captions");
                                    ui.checkbox(&mut self.print_layout_settings.show_filenames, "Print image filenames");
                                    ui.label("Caption (repeated below every photo)");
                                    ui.add(egui::TextEdit::singleline(&mut self.print_layout_settings.caption).desired_width(f32::INFINITY).hint_text("Optional caption"));
                                });
                            });

                        columns[1].vertical(|ui| {
                            ui.horizontal(|ui| {
                                ui.heading("Page preview");
                                if page_count > 0 {
                                    ui.separator();
                                    ui.label(format!("Page {} of {page_count}", self.print_preview_page + 1));
                                }
                            });
                            ui.separator();
                            let available = ui.available_size();
                            let max_size = egui::vec2((available.x - 12.0).max(1.0), (available.y - 86.0).max(1.0));
                            let page_width = max_size.x.min(max_size.y * page_aspect);
                            let page_size = egui::vec2(page_width, page_width / page_aspect);
                            let (page_rect, _) = ui.allocate_exact_size(page_size, egui::Sense::hover());
                            ui.painter().rect_filled(page_rect, 1.0, egui::Color32::WHITE);
                            ui.painter().rect_stroke(
                                page_rect,
                                1.0,
                                egui::Stroke::new(1.0, egui::Color32::from_gray(150)),
                                egui::StrokeKind::Inside,
                            );
                            if let Some(texture) = &preview_texture {
                                ui.painter().image(
                                    texture.id(),
                                    page_rect,
                                    egui::Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1.0, 1.0)),
                                    egui::Color32::WHITE,
                                );
                            } else if let Some(error) = &preview_error {
                                ui.label(error);
                            } else if busy {
                                ui.vertical_centered(|ui| {
                                    ui.add_space(40.0);
                                    ui.spinner();
                                    ui.label("Preparing preview…");
                                });
                            } else {
                                ui.vertical_centered(|ui| {
                                    ui.add_space(40.0);
                                    ui.label("The page preview will appear here.");
                                    ui.label(egui::RichText::new("Change the layout settings, then update the preview.").small().weak());
                                });
                            }
                            ui.horizontal(|ui| {
                                previous_page_clicked = ui.add_enabled(self.print_preview_page > 0 && !busy, egui::Button::new("Previous page")).clicked();
                                next_page_clicked = ui.add_enabled(self.print_preview_page + 1 < page_count && !busy, egui::Button::new("Next page")).clicked();
                            });
                            if self.print_layout_settings.actual_size {
                                ui.label(egui::RichText::new("Actual-size output uses 300 pixels per inch. Select the matching paper size and use 100% / Actual Size (no fit-to-page scaling) in the system print dialog.").small().weak());
                            }
                        });
                    });

                    ui.separator();
                    ui.horizontal(|ui| {
                        if crate::app::ui::button(ui, "Cancel").clicked() {
                            cancel_clicked = true;
                        }
                        let preview_is_stale = self.print_preview_job.is_none()
                            || self.print_preview_settings.as_ref() != Some(&self.print_layout_settings);
                        if ui.add_enabled(!busy && image_count > 0, crate::app::ui::AppButton::new("Update preview").icon(crate::app::ui::SvgIcon::Printer)).clicked() {
                            update_preview_clicked = true;
                        }
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            let can_print = !busy && !preview_is_stale && self.print_preview_job.is_some();
                            if ui.add_enabled(can_print, crate::app::ui::AppButton::new("Print…").icon(crate::app::ui::SvgIcon::Printer)).clicked() {
                                print_clicked = true;
                            }
                            if preview_is_stale && self.print_preview_job.is_some() {
                                ui.label(egui::RichText::new("Preview needs updating").small().weak());
                            }
                        });
                    });
                });
        });

        if previous_page_clicked || next_page_clicked {
            self.print_preview_page = if previous_page_clicked {
                self.print_preview_page.saturating_sub(1)
            } else {
                (self.print_preview_page + 1).min(page_count.saturating_sub(1))
            };
            self.print_preview_texture = None;
        }

        if close_requested || cancel_clicked {
            self.close_print_window();
            self.queue_status = Some("Printing was cancelled.".to_owned());
        } else if update_preview_clicked {
            if let Some(job) = self.print_preview_job.take().or_else(|| self.print_layout_job.take()) {
                self.start_print_preview_build(job, ctx);
            }
        } else if print_clicked {
            if let Some(job) = self.print_preview_job.take() {
                self.start_final_print_build(job, ctx);
            }
        }
    }

    fn submit_prepared_print_job(&mut self, job: PreparedPrintJob, ctx: &egui::Context) {
        let printed_pages = job.page_count;
        let skipped_count = job.skipped.len();
        self.queue_status = Some("Opening the system print dialog…".to_owned());

        #[cfg(target_os = "linux")]
        {
            let (sender, receiver) = mpsc::channel();
            self.printing_result_receiver = Some(receiver);
            self.pending_print_summary = Some((printed_pages, skipped_count));
            let repaint = ctx.clone();
            std::thread::spawn(move || {
                let result = platform_print::print(&job);
                let _ = sender.send(result);
                repaint.request_repaint();
            });
        }

        #[cfg(not(target_os = "linux"))]
        {
            let result = platform_print::print(&job);
            self.set_print_result_status_with_summary(result, printed_pages, skipped_count);
        }
    }

    fn set_print_result_status(&mut self, result: Result<bool, String>) {
        let (printed_pages, skipped_count) = self.pending_print_summary.take().unwrap_or((0, 0));
        self.set_print_result_status_with_summary(result, printed_pages, skipped_count);
    }

    fn set_print_result_status_with_summary(
        &mut self,
        result: Result<bool, String>,
        printed_pages: usize,
        skipped_count: usize,
    ) {
        match result {
            Ok(true) => {
                self.queue_status = Some(if skipped_count == 0 {
                    format!("Submitted {printed_pages} page{} to the printer.", if printed_pages == 1 { "" } else { "s" })
                } else {
                    format!("Submitted {printed_pages} page{} to the printer. Skipped {skipped_count} image{} that could not be decoded.",
                        if printed_pages == 1 { "" } else { "s" },
                        if skipped_count == 1 { "" } else { "s" })
                });
            }
            Ok(false) => self.queue_status = Some("Printing was cancelled.".to_owned()),
            Err(error) => self.queue_status = Some(format!("Could not print images: {error}")),
        }
    }
}

const BEST_FIT_MAX_COLUMNS: usize = 8;
const BEST_FIT_MAX_ROWS: usize = 8;
const BEST_FIT_MIN_CELL_HEIGHT_MM: f32 = 24.0;
const BEST_FIT_HEIGHT_STEP_MM: f32 = 0.5;

fn automatic_landscape_for_images(images: &[PrintSourceImage]) -> bool {
    let landscape_count = images.iter().filter(|image| image.width > image.height).count();
    landscape_count > images.len().saturating_sub(landscape_count)
}

fn effective_layout_aspect(image: &PrintSourceImage) -> f32 {
    // BestFit builds each cell around the source's native display orientation.
    // Fixed-grid layouts use auto-rotation during cell rendering when the
    // assigned cell benefits from a quarter-turn.
    image.width.max(1) as f32 / image.height.max(1) as f32
}

fn build_print_page_plans(
    images: &[PrintSourceImage],
    settings: &PrintLayoutSettings,
    landscape: bool,
) -> Vec<PrintPagePlan> {
    if images.is_empty() {
        return Vec::new();
    }
    if settings.preset == PrintLayoutPreset::BestFit {
        return build_best_fit_page_plans(images, settings, landscape);
    }

    let capacity = settings.photos_per_page().max(1);
    (0..images.len())
        .step_by(capacity)
        .map(|start| PrintPagePlan {
            start,
            end: (start + capacity).min(images.len()),
            cells: None,
        })
        .collect()
}

/// Pack consecutive images into variable-width rows. A row is sized so every
/// image preserves its aspect ratio and the images collectively span the
/// printable width. Dynamic programming chooses up to eight rows per page to
/// maximize used page height; ties prefer more photos on the page.
fn build_best_fit_page_plans(
    images: &[PrintSourceImage],
    settings: &PrintLayoutSettings,
    landscape: bool,
) -> Vec<PrintPagePlan> {
    let page_width_mm = if landscape { A4_HEIGHT_MM } else { A4_WIDTH_MM };
    let page_height_mm = if landscape { A4_WIDTH_MM } else { A4_HEIGHT_MM };
    let margins = if settings.borderless {
        (0.0, 0.0, 0.0, 0.0)
    } else {
        (
            settings.margin_left_mm.clamp(0.0, 50.0),
            settings.margin_top_mm.clamp(0.0, 50.0),
            settings.margin_right_mm.clamp(0.0, 50.0),
            settings.margin_bottom_mm.clamp(0.0, 50.0),
        )
    };
    let content_width = (page_width_mm - margins.0 - margins.2).max(1.0);
    let content_height = (page_height_mm - margins.1 - margins.3).max(1.0);
    let gap = settings.gap_mm.clamp(0.0, 20.0);
    let caption_lines = (settings.show_filenames as usize)
        + ((!settings.caption.trim().is_empty()) as usize);
    // Match the smallest caption font used by the renderer at both 24-DPI
    // preview and 300-DPI output. The font has a 7.5 px preview minimum and
    // padding scales with DPI, so captions need about 20 mm per line block.
    let caption_height = if caption_lines == 0 {
        0.0
    } else {
        (7.5 * 1.42 * caption_lines as f32 + 8.0)
            / (PREVIEW_DPI / 25.4)
    };
    let min_image_height = 8.0 / (PREVIEW_DPI / 25.4);
    let minimum_row_height = BEST_FIT_MIN_CELL_HEIGHT_MM.max(caption_height + min_image_height);
    let max_height_units = (content_height / BEST_FIT_HEIGHT_STEP_MM).floor() as usize;
    let mut pages = Vec::new();
    let mut page_start = 0usize;

    while page_start < images.len() {
        let max_items = BEST_FIT_MAX_COLUMNS
            .saturating_mul(BEST_FIT_MAX_ROWS)
            .min(images.len() - page_start);
        let mut states: Vec<Vec<Option<BestFitState>>> = (0..=max_items)
            .map(|_| vec![None; max_height_units + 1])
            .collect();
        states[0][0] = Some(BestFitState::default());

        for consumed in 0..max_items {
            for used_units in 0..=max_height_units {
                let Some(state) = states[consumed][used_units].clone() else {
                    continue;
                };
                if state.rows.len() >= BEST_FIT_MAX_ROWS {
                    continue;
                }

                let mut aspect_sum = 0.0f32;
                let first_aspect = effective_layout_aspect(&images[page_start + consumed]);
                // Wide photographs use the full printable width and stack as
                // separate rows on portrait pages. Narrow/portrait images can
                // share a row, which avoids wasting the page width.
                let max_row_images = if first_aspect >= 1.2 {
                    1
                } else {
                    BEST_FIT_MAX_COLUMNS.min(max_items - consumed)
                };
                for count in 1..=max_row_images {
                    let image = &images[page_start + consumed + count - 1];
                    let image_aspect = effective_layout_aspect(image);
                    if count > 1 && image_aspect >= 1.2 {
                        break;
                    }
                    aspect_sum += image_aspect;
                    let row_gaps = gap * count.saturating_sub(1) as f32;
                    let row_width = (content_width - row_gaps).max(1.0);
                    let image_height = row_width / aspect_sum.max(0.01);
                    let cell_height = image_height + caption_height;
                    if cell_height < minimum_row_height {
                        break;
                    }
                    if cell_height > content_height {
                        continue;
                    }

                    let vertical_gap = if state.rows.is_empty() { 0.0 } else { gap };
                    let required_units = ((cell_height + vertical_gap)
                        / BEST_FIT_HEIGHT_STEP_MM)
                        .ceil() as usize;
                    let next_units = used_units.saturating_add(required_units);
                    if next_units > max_height_units {
                        continue;
                    }

                    let mut candidate = state.clone();
                    candidate.rows.push(BestFitRow {
                        start_offset: consumed,
                        count,
                    });
                    let slot = &mut states[consumed + count][next_units];
                    let replace = slot
                        .as_ref()
                        .is_none_or(|existing| candidate.rows.len() < existing.rows.len());
                    if replace {
                        *slot = Some(candidate);
                    }
                }
            }
        }

        let mut best: Option<(usize, usize, BestFitState)> = None;
        for consumed in 1..=max_items {
            for used_units in 1..=max_height_units {
                let Some(state) = states[consumed][used_units].as_ref() else {
                    continue;
                };
                let replace = best.as_ref().is_none_or(|(best_used, best_count, best_state)| {
                    used_units > *best_used
                        || (used_units == *best_used && consumed > *best_count)
                        || (used_units == *best_used
                            && consumed == *best_count
                            && state.rows.len() < best_state.rows.len())
                });
                if replace {
                    best = Some((used_units, consumed, state.clone()));
                }
            }
        }

        let Some((_used_units, consumed, best_state)) = best else {
            // An extreme aspect ratio or unusually large margins can make the
            // minimum cell-height constraint impossible. Still include the
            // image on a page instead of silently dropping it.
            let image = &images[page_start];
            let cell = PrintLayoutCell {
                x_mm: 0.0,
                y_mm: 0.0,
                width_mm: content_width,
                height_mm: content_height,
            };
            let _ = image;
            pages.push(PrintPagePlan {
                start: page_start,
                end: page_start + 1,
                cells: Some(vec![cell]),
            });
            page_start += 1;
            continue;
        };

        let mut cells = Vec::with_capacity(consumed);
        let mut current_y = 0.0f32;
        for row in &best_state.rows {
            let row_images = &images[page_start + row.start_offset
                ..page_start + row.start_offset + row.count];
            let aspect_sum = row_images
                .iter()
                .map(|image| effective_layout_aspect(image))
                .sum::<f32>()
                .max(0.01);
            let row_width = (content_width - gap * row.count.saturating_sub(1) as f32).max(1.0);
            let image_height = row_width / aspect_sum;
            let cell_height = image_height + caption_height;
            let mut current_x = 0.0f32;

            for image in row_images {
                let aspect = effective_layout_aspect(image);
                let width = image_height * aspect;
                cells.push(PrintLayoutCell {
                    x_mm: current_x,
                    y_mm: current_y,
                    width_mm: width,
                    height_mm: cell_height,
                });
                current_x += width + gap;
            }
            current_y += cell_height + gap;
        }

        pages.push(PrintPagePlan {
            start: page_start,
            end: page_start + consumed,
            cells: Some(cells),
        });
        page_start += consumed;
    }

    pages
}

fn estimated_page_count(image_count: usize, settings: &PrintLayoutSettings) -> usize {
    image_count.div_ceil(settings.photos_per_page())
}

fn prepare_print_sources(
    entries: Vec<ImageEntry>,
    edited_image: Option<(PathBuf, Arc<RgbaImage>)>,
) -> Result<PreparedPrintJob, String> {
    let temporary_directory = create_job_directory()?;
    let image_count = entries.len().max(1);
    let per_image_pixel_budget = PREVIEW_SOURCE_CACHE_BUDGET / image_count / 3;
    let max_preview_edge = (per_image_pixel_budget as f64)
        .sqrt()
        .floor()
        .clamp(128.0, f64::from(PREVIEW_SOURCE_MAX_EDGE)) as u32;

    // Decode at most two sources simultaneously. The preview renditions are
    // retained in RAM; full-resolution images are deliberately not persisted.
    let decoded = print_render_pool().install(|| {
        entries
            .into_par_iter()
            .enumerate()
            .map(|(index, entry)| {
                let label = entry_label(&entry);
                let is_edited = edited_image.as_ref().is_some_and(|(edited_path, _)| {
                    matches!(&entry, ImageEntry::File(path) if path == edited_path)
                });
                let (width, height, preview) = if is_edited {
                    let image = edited_image
                        .as_ref()
                        .map(|(_, image)| image.as_ref())
                        .ok_or_else(|| "the edited image buffer is no longer available.".to_owned())?;
                    (
                        image.width(),
                        image.height(),
                        make_bounded_preview(image, max_preview_edge),
                    )
                } else if let Some((width, height, preview)) =
                    decode_jpeg_preview_for_print(&entry, max_preview_edge)?
                {
                    (width, height, preview)
                } else {
                    let (rgba, probed_dimensions) = decode_for_print(entry.clone(), index, false)?;
                    // Metadata-only probes retain the sensor dimensions for RAW
                    // files even when the preview pixels come from an embedded JPEG.
                    let (width, height) = probed_dimensions.unwrap_or_else(|| rgba.dimensions());
                    let preview = make_bounded_preview(&rgba, max_preview_edge);
                    (width, height, preview)
                };
                if width == 0 || height == 0 {
                    return Err(format!("{label}: the decoded image has no pixels."));
                }

                Ok(PrintSourceImage {
                    entry,
                    label,
                    width,
                    height,
                    preview: Arc::new(preview),
                    is_edited,
                })
            })
            .collect::<Vec<Result<PrintSourceImage, String>>>()
    });

    let mut source_images = Vec::with_capacity(decoded.len());
    let mut skipped = Vec::new();
    for result in decoded {
        match result {
            Ok(source) => source_images.push(source),
            Err(error) => skipped.push(error),
        }
    }

    let pdf_path = temporary_directory.0.join("print-job.pdf");
    Ok(PreparedPrintJob {
        pdf_path,
        page_count: 0,
        #[cfg(target_os = "windows")]
        page_paths: Vec::new(),
        preview_paths: Vec::new(),
        source_images,
        edited_image,
        resized_cache: Arc::new(Mutex::new(PrintResizeCache::default())),
        actual_size: false,
        skipped,
        _temporary_directory: temporary_directory,
    })
}

/// Render a screen-quality preview only. No 300-DPI pages and no PDF are made
/// until the user actually chooses Print.
fn build_print_layout(
    mut job: PreparedPrintJob,
    settings: PrintLayoutSettings,
) -> Result<PreparedPrintJob, (PreparedPrintJob, String)> {
    match build_print_preview_inner(&mut job, &settings) {
        Ok(()) => Ok(job),
        Err(error) => Err((job, error)),
    }
}

fn build_print_preview_inner(
    job: &mut PreparedPrintJob,
    settings: &PrintLayoutSettings,
) -> Result<(), String> {
    reset_preview_output(job);
    if job.source_images.is_empty() {
        return Err("there are no decoded images to place on the page.".to_owned());
    }

    let landscape = resolve_page_orientation(
        settings.orientation,
        automatic_landscape_for_images(&job.source_images),
    );
    let page_plans = build_print_page_plans(&job.source_images, settings, landscape);
    let page_count = page_plans.len();
    let rendered_pages = print_render_pool().install(|| {
        page_plans
            .par_iter()
            .enumerate()
            .map(|(page_index, plan)| {
                let images = &job.source_images[plan.start..plan.end];
                let (page_width, page_height) = a4_pixel_dimensions_at_dpi(landscape, PREVIEW_DPI);
                let (columns, rows) = settings.grid(landscape);
                let page = render_layout_page(
                    images,
                    plan.start,
                    settings,
                    page_width,
                    page_height,
                    columns,
                    rows,
                    PREVIEW_DPI,
                    PrintRenderMode::Preview,
                    job.edited_image.as_ref(),
                    Some(&job.resized_cache),
                    plan.cells.as_deref(),
                )?;
                let path = job
                    ._temporary_directory
                    .0
                    .join(format!("preview-page-{:05}.jpg", page_index + 1));
                save_preview_jpeg(&path, &page)?;
                Ok::<PathBuf, String>(path)
            })
            .collect::<Vec<Result<PathBuf, String>>>()
    });

    let mut paths = Vec::with_capacity(rendered_pages.len());
    for result in rendered_pages {
        match result {
            Ok(path) => paths.push(path),
            Err(error) => {
                for path in paths {
                    let _ = fs::remove_file(path);
                }
                return Err(error);
            }
        }
    }
    job.preview_paths = paths;
    job.page_count = page_count;
    job.actual_size = settings.actual_size;
    Ok(())
}

/// Decode full-resolution sources and render the final print raster only after
/// the user presses Print. Page rendering remains bounded and parallel.
fn build_final_print_layout(
    mut job: PreparedPrintJob,
    settings: PrintLayoutSettings,
) -> PrintBuildResult {
    match build_final_print_layout_inner(&mut job, &settings) {
        Ok(()) => Ok(job),
        Err(error) => Err((job, error)),
    }
}

fn build_final_print_layout_inner(
    job: &mut PreparedPrintJob,
    settings: &PrintLayoutSettings,
) -> Result<(), String> {
    reset_final_output(job);
    if job.source_images.is_empty() {
        return Err("there are no decoded images to place on the page.".to_owned());
    }

    let landscape = resolve_page_orientation(
        settings.orientation,
        automatic_landscape_for_images(&job.source_images),
    );
    let page_plans = build_print_page_plans(&job.source_images, settings, landscape);
    let page_count = page_plans.len();
    let rendered_pages = print_render_pool().install(|| {
        page_plans
            .par_iter()
            .enumerate()
            .map(|(page_index, plan)| {
                let images = &job.source_images[plan.start..plan.end];
                let (page_width, page_height) = a4_pixel_dimensions_at_dpi(landscape, PRINT_DPI);
                let (columns, rows) = settings.grid(landscape);
                let page = render_layout_page(
                    images,
                    plan.start,
                    settings,
                    page_width,
                    page_height,
                    columns,
                    rows,
                    PRINT_DPI,
                    PrintRenderMode::Final,
                    job.edited_image.as_ref(),
                    None,
                    plan.cells.as_deref(),
                )?;
                let path = job
                    ._temporary_directory
                    .0
                    .join(format!("output-page-{:05}.png", page_index + 1));
                save_final_png(&path, &page)?;
                Ok::<PathBuf, String>(path)
            })
            .collect::<Vec<Result<PathBuf, String>>>()
    });

    let mut output_page_paths = Vec::with_capacity(rendered_pages.len());
    for result in rendered_pages {
        match result {
            Ok(path) => output_page_paths.push(path),
            Err(error) => {
                for path in output_page_paths {
                    let _ = fs::remove_file(path);
                }
                return Err(error);
            }
        }
    }

    #[cfg(any(target_os = "linux", target_os = "macos"))]
    {
        if let Err(error) = write_multipage_pdf(&output_page_paths, &job.pdf_path) {
            for path in output_page_paths {
                let _ = fs::remove_file(path);
            }
            return Err(error);
        }
        for path in output_page_paths {
            let _ = fs::remove_file(path);
        }
    }

    #[cfg(target_os = "windows")]
    {
        job.page_paths = output_page_paths;
    }

    job.page_count = page_count;
    job.actual_size = settings.actual_size;
    Ok(())
}

#[derive(Clone, Copy)]
enum PrintRenderMode {
    Preview,
    Final,
}

fn resolve_page_orientation(orientation: PrintOrientation, automatic_landscape: bool) -> bool {
    match orientation {
        PrintOrientation::Portrait => false,
        PrintOrientation::Landscape => true,
        PrintOrientation::Automatic => automatic_landscape,
    }
}

fn a4_pixel_dimensions_at_dpi(landscape: bool, dpi: f32) -> (u32, u32) {
    let width_mm = if landscape { A4_HEIGHT_MM } else { A4_WIDTH_MM };
    let height_mm = if landscape { A4_WIDTH_MM } else { A4_HEIGHT_MM };
    (
        (width_mm / 25.4 * dpi).round() as u32,
        (height_mm / 25.4 * dpi).round() as u32,
    )
}

fn a4_pixel_dimensions(landscape: bool) -> (u32, u32) {
    a4_pixel_dimensions_at_dpi(landscape, PRINT_DPI)
}

fn mm_to_pixels_at_dpi(value: f32, dpi: f32) -> u32 {
    (value.max(0.0) / 25.4 * dpi).round().max(0.0) as u32
}

fn render_layout_page(
    images: &[PrintSourceImage],
    source_index_start: usize,
    settings: &PrintLayoutSettings,
    page_width: u32,
    page_height: u32,
    columns: usize,
    rows: usize,
    dpi: f32,
    mode: PrintRenderMode,
    edited_image: Option<&(PathBuf, Arc<RgbaImage>)>,
    resized_cache: Option<&Arc<Mutex<PrintResizeCache>>>,
    layout_cells: Option<&[PrintLayoutCell]>,
) -> Result<RgbImage, String> {
    let margins = if settings.borderless {
        (0, 0, 0, 0)
    } else {
        (
            mm_to_pixels_at_dpi(settings.margin_left_mm, dpi),
            mm_to_pixels_at_dpi(settings.margin_top_mm, dpi),
            mm_to_pixels_at_dpi(settings.margin_right_mm, dpi),
            mm_to_pixels_at_dpi(settings.margin_bottom_mm, dpi),
        )
    };
    let gap_x = mm_to_pixels_at_dpi(settings.gap_mm, dpi);
    let gap_y = gap_x;
    let usable_width = page_width.saturating_sub(margins.0.saturating_add(margins.2));
    let usable_height = page_height.saturating_sub(margins.1.saturating_add(margins.3));
    let total_gap_width = gap_x.saturating_mul(columns.saturating_sub(1) as u32);
    let total_gap_height = gap_y.saturating_mul(rows.saturating_sub(1) as u32);
    let grid_cell_width = usable_width.saturating_sub(total_gap_width) / columns.max(1) as u32;
    let grid_cell_height = usable_height.saturating_sub(total_gap_height) / rows.max(1) as u32;
    if usable_width < 8 || usable_height < 8 || (layout_cells.is_none() && (grid_cell_width < 8 || grid_cell_height < 8)) {
        return Err("the selected margins and spacing leave no usable photo area.".to_owned());
    }

    let mut page = RgbImage::from_pixel(page_width, page_height, image::Rgb([255, 255, 255]));
    let mut text_items = Vec::new();

    for (local_index, source) in images.iter().enumerate() {
        let source_index = source_index_start + local_index;
        let (cell_x, cell_y, cell_width, cell_height) = if let Some(layout_cells) = layout_cells {
            let Some(layout_cell) = layout_cells.get(local_index) else {
                return Err("the automatic page layout did not contain a cell for every image.".to_owned());
            };
            (
                margins.0.saturating_add(mm_to_pixels_at_dpi(layout_cell.x_mm, dpi)),
                margins.1.saturating_add(mm_to_pixels_at_dpi(layout_cell.y_mm, dpi)),
                mm_to_pixels_at_dpi(layout_cell.width_mm, dpi).max(1),
                mm_to_pixels_at_dpi(layout_cell.height_mm, dpi).max(1),
            )
        } else {
            let column = local_index % columns.max(1);
            let row = local_index / columns.max(1);
            if row >= rows {
                break;
            }
            (
                margins.0 + column as u32 * (grid_cell_width + gap_x),
                margins.1 + row as u32 * (grid_cell_height + gap_y),
                grid_cell_width,
                grid_cell_height,
            )
        };

        let font_size = ((cell_width.min(cell_height) as f32) * 0.045)
            .clamp(7.5 * dpi / PREVIEW_DPI, 15.0 * dpi / PREVIEW_DPI);
        let mut labels = Vec::new();
        if settings.show_filenames {
            labels.push(source.label.clone());
        }
        if !settings.caption.trim().is_empty() {
            labels.push(settings.caption.trim().to_owned());
        }
        let caption_height = if labels.is_empty() {
            0
        } else {
            (font_size * 1.42 * labels.len() as f32 + 8.0 * dpi / PREVIEW_DPI).ceil() as u32
        };
        let image_area_height = cell_height.saturating_sub(caption_height);
        if image_area_height < 8 {
            return Err("captions leave too little room for the photos. Reduce the number of rows or remove a caption.".to_owned());
        }

        let source_image = match mode {
            PrintRenderMode::Preview => Arc::clone(&source.preview),
            PrintRenderMode::Final => {
                let rgba = if source.is_edited {
                    let Some((edited_path, edited_pixels)) = edited_image else {
                        return Err(format!("the edited source for {} is no longer available.", source.label));
                    };
                    if !matches!(&source.entry, ImageEntry::File(path) if path == edited_path) {
                        return Err(format!("the edited source path for {} no longer matches.", source.label));
                    }
                    (**edited_pixels).clone()
                } else {
                    decode_for_print(source.entry.clone(), source_index, true)
                        .map_err(|error| format!("{}: {error}", source.label))?
                        .0
                };
                Arc::new(flatten_alpha_on_white(&rgba))
            }
        };

        let mut cell_canvas = RgbImage::from_pixel(
            cell_width,
            image_area_height,
            image::Rgb([255, 255, 255]),
        );
        let placement = settings
            .image_placements
            .get(source_index)
            .copied()
            .unwrap_or_default();
        draw_source_in_cell(
            &mut cell_canvas,
            &source_image,
            (source.width, source.height),
            settings,
            placement,
            dpi,
            source_index,
            matches!(mode, PrintRenderMode::Preview).then_some(resized_cache).flatten(),
        )?;
        // Clip the cell to the page bounds. This is relevant for borderless
        // layouts and floating-point to pixel rounding in BestFit page plans.
        if cell_x < page_width && cell_y < page_height {
            let visible_width = cell_width.min(page_width - cell_x);
            let visible_height = cell_canvas.height().min(page_height - cell_y);
            if visible_width > 0 && visible_height > 0 {
                let clipped = image::imageops::crop_imm(&cell_canvas, 0, 0, visible_width, visible_height).to_image();
                overlay(&mut page, &clipped, i64::from(cell_x), i64::from(cell_y));
            }
        }

        if !labels.is_empty() {
            let max_chars = ((cell_width as f32 / (font_size * 0.58)).floor() as usize).max(4);
            for (line, label) in labels.iter().enumerate() {
                let label = truncate_print_label(label, max_chars);
                let baseline = cell_y as f32
                    + image_area_height as f32
                    + 5.0 * dpi / PREVIEW_DPI
                    + font_size * (line as f32 + 0.9);
                text_items.push((cell_x as f32 + cell_width as f32 * 0.5, baseline, font_size, label));
            }
        }
    }

    if !text_items.is_empty() {
        overlay_print_text(&mut page, &text_items)?;
    }
    Ok(page)
}

fn should_rotate_to_fit(source: (u32, u32), cell: (u32, u32)) -> bool {
    let (source_width, source_height) = source;
    let (cell_width, cell_height) = cell;
    if source_width == 0 || source_height == 0 || cell_width == 0 || cell_height == 0 {
        return false;
    }
    // Printing does not enlarge an image by default. Keep the same cap here so
    // low-resolution sources are not rotated merely because a large page could
    // theoretically upscale them in one direction more than the other.
    let normal_scale = (cell_width as f64 / source_width as f64)
        .min(cell_height as f64 / source_height as f64)
        .min(1.0);
    let rotated_scale = (cell_width as f64 / source_height as f64)
        .min(cell_height as f64 / source_width as f64)
        .min(1.0);
    rotated_scale > normal_scale * 1.01
}

fn calculate_image_draw_scale(
    physical_dimensions: (u32, u32),
    preview_dimensions: (u32, u32),
    cell_dimensions: (u32, u32),
    dpi: f32,
    actual_size: bool,
    placement_scale_percent: f32,
) -> f32 {
    let dpi_scale = dpi / PRINT_DPI;
    let preview_to_source = physical_dimensions.0 as f32 / preview_dimensions.0.max(1) as f32;
    if actual_size {
        return dpi_scale * preview_to_source;
    }

    let cell_width_at_print_dpi = cell_dimensions.0 as f32 / dpi_scale;
    let cell_height_at_print_dpi = cell_dimensions.1 as f32 / dpi_scale;
    let fit_scale = (cell_width_at_print_dpi / physical_dimensions.0 as f32)
        .min(cell_height_at_print_dpi / physical_dimensions.1 as f32)
        .min(1.0);
    fit_scale * dpi_scale * preview_to_source * placement_scale_percent.clamp(25.0, 200.0) / 100.0
}

fn draw_source_in_cell(
    cell: &mut RgbImage,
    source: &RgbImage,
    original_dimensions: (u32, u32),
    settings: &PrintLayoutSettings,
    placement: PrintImagePlacement,
    dpi: f32,
    source_index: usize,
    resized_cache: Option<&Arc<Mutex<PrintResizeCache>>>,
) -> Result<(), String> {
    let (source_width, source_height) = source.dimensions();
    if source_width == 0 || source_height == 0 {
        return Ok(());
    }

    let dpi_scale = PRINT_DPI / dpi;
    let cell_at_print_dpi = (
        (cell.width() as f32 * dpi_scale).round().max(1.0) as u32,
        (cell.height() as f32 * dpi_scale).round().max(1.0) as u32,
    );
    let rotate = settings.auto_rotate_images
        && should_rotate_to_fit(original_dimensions, cell_at_print_dpi);
    // Rotation swaps dimensions. Delay the actual pixel rotation until after
    // the resized-image cache lookup so repeated preview updates can reuse the
    // cached rotated rendition without rotating the full source again.
    let (draw_input_width, draw_input_height) = if rotate {
        (source_height, source_width)
    } else {
        (source_width, source_height)
    };
    let physical_dimensions = if rotate {
        (original_dimensions.1, original_dimensions.0)
    } else {
        original_dimensions
    };

    // A reduced preview source still represents the original physical pixel
    // dimensions. Convert its dimensions to the current page DPI for actual-size
    // placement; normal fit placement uses the preview source aspect ratio.
    let scale = calculate_image_draw_scale(
        physical_dimensions,
        (draw_input_width, draw_input_height),
        cell.dimensions(),
        dpi,
        settings.actual_size,
        placement.scale_percent,
    );
    if !scale.is_finite() || scale <= 0.0 {
        return Err("the requested image scale is invalid.".to_owned());
    }

    let draw_width = (draw_input_width as f32 * scale).round().max(1.0) as u32;
    let draw_height = (draw_input_height as f32 * scale).round().max(1.0) as u32;
    let needs_resize = draw_width != draw_input_width || draw_height != draw_input_height;
    let resized = if !rotate && !needs_resize {
        None
    } else {
        let key = (source_index, draw_width, draw_height, rotate);
        let cached = resized_cache
            .and_then(|cache| cache.lock().ok().and_then(|mut cache| cache.get(key)));
        if let Some(cached) = cached {
            Some(cached)
        } else {
            // Construct a rotated source only on a cache miss. The common
            // repeated-preview path reuses the fully transformed image.
            let rotated = rotate.then(|| image::imageops::rotate90(source));
            let draw_input = rotated.as_ref().unwrap_or(source);
            let image = if needs_resize {
                resize(draw_input, draw_width, draw_height, FilterType::Lanczos3)
            } else {
                (*draw_input).clone()
            };
            let image = match resized_cache {
                Some(cache) => match cache.lock() {
                    Ok(mut cache) => cache.insert(key, image),
                    Err(_) => Arc::new(image),
                },
                None => Arc::new(image),
            };
            Some(image)
        }
    };
    let draw_source = resized.as_deref().unwrap_or(source);

    let destination_x = ((cell.width() as f32 - draw_width as f32)
        * placement.position_x.clamp(0.0, 100.0) / 100.0)
        .round() as i64;
    let destination_y = ((cell.height() as f32 - draw_height as f32)
        * placement.position_y.clamp(0.0, 100.0) / 100.0)
        .round() as i64;

    let visible_left = destination_x.max(0) as u32;
    let visible_top = destination_y.max(0) as u32;
    let visible_right = (destination_x + i64::from(draw_width))
        .min(i64::from(cell.width()))
        .max(0) as u32;
    let visible_bottom = (destination_y + i64::from(draw_height))
        .min(i64::from(cell.height()))
        .max(0) as u32;
    if visible_left >= visible_right || visible_top >= visible_bottom {
        return Ok(());
    }

    let crop_left = (i64::from(visible_left) - destination_x).max(0) as u32;
    let crop_top = (i64::from(visible_top) - destination_y).max(0) as u32;
    let crop_width = (visible_right - visible_left).min(draw_source.width().saturating_sub(crop_left));
    let crop_height = (visible_bottom - visible_top).min(draw_source.height().saturating_sub(crop_top));
    if crop_width == 0 || crop_height == 0 {
        return Ok(());
    }
    let cropped = image::imageops::crop_imm(draw_source, crop_left, crop_top, crop_width, crop_height).to_image();
    overlay(cell, &cropped, i64::from(visible_left), i64::from(visible_top));
    Ok(())
}

fn save_preview_jpeg(path: &Path, image: &RgbImage) -> Result<(), String> {
    let file = fs::File::create(path)
        .map_err(|error| format!("could not create preview page {}: {error}", path.display()))?;
    JpegEncoder::new_with_quality(file, PREVIEW_JPEG_QUALITY)
        .write_image(
            image.as_raw(),
            image.width(),
            image.height(),
            ExtendedColorType::Rgb8,
        )
        .map_err(|error| format!("could not encode preview page {}: {error}", path.display()))
}

fn save_final_png(path: &Path, image: &RgbImage) -> Result<(), String> {
    let file = fs::File::create(path)
        .map_err(|error| format!("could not create print page {}: {error}", path.display()))?;
    PngEncoder::new_with_quality(file, CompressionType::Fast, PngFilterType::NoFilter)
        .write_image(
            image.as_raw(),
            image.width(),
            image.height(),
            ExtendedColorType::Rgb8,
        )
        .map_err(|error| format!("could not encode print page {}: {error}", path.display()))
}

fn overlay_print_text(page: &mut RgbImage, items: &[(f32, f32, f32, String)]) -> Result<(), String> {
    let width = page.width();
    let height = page.height();
    let mut svg = format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{width}\" height=\"{height}\" viewBox=\"0 0 {width} {height}\">"
    );
    for (x, y, size, text) in items {
        svg.push_str(&format!(
            "<text x=\"{x:.2}\" y=\"{y:.2}\" font-family=\"sans-serif\" font-size=\"{size:.2}\" text-anchor=\"middle\" fill=\"#202020\">{}</text>",
            escape_xml_text(text)
        ));
    }
    svg.push_str("</svg>");

    let font_database = PRINT_FONT_DATABASE
        .get_or_init(|| {
            let mut database = resvg::usvg::fontdb::Database::new();
            database.load_system_fonts();
            Arc::new(database)
        })
        .clone();
    let options = resvg::usvg::Options {
        fontdb: font_database,
        ..Default::default()
    };
    let tree = resvg::usvg::Tree::from_str(&svg, &options)
        .map_err(|error| format!("could not lay out print captions: {error}"))?;
    let mut pixmap = resvg::tiny_skia::Pixmap::new(width, height)
        .ok_or_else(|| "could not allocate the print-caption surface.".to_owned())?;
    resvg::render(&tree, resvg::tiny_skia::Transform::default(), &mut pixmap.as_mut());

    let data = pixmap.data();
    for y in 0..height {
        for x in 0..width {
            let offset = ((y * width + x) * 4) as usize;
            let alpha = u32::from(data[offset + 3]);
            if alpha == 0 {
                continue;
            }
            let unpremultiply = |value: u8| {
                ((u32::from(value) * 255 + alpha / 2) / alpha).min(255) as u8
            };
            let source = [
                unpremultiply(data[offset]),
                unpremultiply(data[offset + 1]),
                unpremultiply(data[offset + 2]),
            ];
            let destination = page.get_pixel_mut(x, y);
            let inverse_alpha = 255 - alpha;
            for channel in 0..3 {
                destination[channel] = ((u32::from(source[channel]) * alpha
                    + u32::from(destination[channel]) * inverse_alpha
                    + 127)
                    / 255) as u8;
            }
        }
    }
    Ok(())
}

fn truncate_print_label(value: &str, max_chars: usize) -> String {
    let clean = value.chars().filter(|ch| !ch.is_control()).collect::<String>();
    let count = clean.chars().count();
    if count <= max_chars {
        clean
    } else {
        let keep = max_chars.saturating_sub(1);
        format!("{}…", clean.chars().take(keep).collect::<String>())
    }
}

fn escape_xml_text(value: &str) -> String {
    value
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&apos;")
}

fn reset_preview_output(job: &mut PreparedPrintJob) {
    for path in job.preview_paths.drain(..) {
        let _ = fs::remove_file(path);
    }
    reset_final_output(job);
    job.page_count = 0;
    job.actual_size = false;
}

fn reset_final_output(job: &mut PreparedPrintJob) {
    #[cfg(target_os = "windows")]
    for path in job.page_paths.drain(..) {
        let _ = fs::remove_file(path);
    }
    let _ = fs::remove_file(&job.pdf_path);
    if let Ok(entries) = fs::read_dir(&job._temporary_directory.0) {
        for entry in entries.flatten() {
            let path = entry.path();
            if path.file_name().and_then(|name| name.to_str()).is_some_and(|name| name.starts_with("output-page-")) {
                let _ = fs::remove_file(path);
            }
        }
    }
}

fn create_job_directory() -> Result<TemporaryPrintDirectory, String> {
    let base = std::env::temp_dir();
    for _ in 0..32 {
        let timestamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        let serial = PRINT_JOB_ID.fetch_add(1, Ordering::Relaxed);
        let directory = base.join(format!(
            "jpeg-viewer-print-{}-{timestamp}-{serial}",
            std::process::id()
        ));
        match fs::create_dir(&directory) {
            Ok(()) => return Ok(TemporaryPrintDirectory(directory)),
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(error) => return Err(format!("could not create a temporary print folder: {error}")),
        }
    }
    Err("could not allocate a unique temporary print folder.".to_owned())
}

fn entry_label(entry: &ImageEntry) -> String {
    match entry {
        ImageEntry::File(path) => path
            .file_name()
            .and_then(|name| name.to_str())
            .map(str::to_owned)
            .unwrap_or_else(|| path.display().to_string()),
        ImageEntry::Zip(item) => item.name.clone(),
        ImageEntry::S7z(item) => item.name.clone(),
        ImageEntry::Rar(item) => item.name.clone(),
    }
}

fn decode_jpeg_preview_for_print(
    entry: &ImageEntry,
    max_edge: u32,
) -> Result<Option<(u32, u32, RgbImage)>, String> {
    let label = entry_label(entry);
    let is_jpeg_name = std::path::Path::new(&label)
        .extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| {
            matches!(
                extension.to_ascii_lowercase().as_str(),
                "jpg" | "jpeg" | "jpe" | "jfif"
            )
        });
    if !is_jpeg_name {
        return Ok(None);
    }

    let bytes = read_entry_bytes_cancellable(entry, None)?;
    if crate::decoder::format_detection::detect_format(bytes.as_slice()) != Some(ImageFormat::Jpeg) {
        return Ok(None);
    }
    let Some((decoded, original_dimensions)) =
        ImageRsDecoder::decode_jpeg_reduced(bytes.as_slice(), max_edge)
            .map_err(|error| error.to_string())?
    else {
        return Ok(None);
    };
    let rgba = RgbaImage::from_raw(decoded.width, decoded.height, decoded.data)
        .ok_or_else(|| format!("{label}: the reduced JPEG decoder returned an invalid buffer."))?;
    Ok(Some((
        original_dimensions.0,
        original_dimensions.1,
        flatten_alpha_on_white(&rgba),
    )))
}

fn decode_for_print(
    entry: ImageEntry,
    index: usize,
    develop_raw: bool,
) -> Result<(RgbaImage, Option<(u32, u32)>), String> {
    // The preview path prefers embedded RAW previews; final printing explicitly
    // develops sensor data at full resolution. Metadata dimensions are retained
    // separately because a RAW embedded preview may be smaller than the sensor.
    let loaded = load_entry_content_with_metadata(entry, 0, develop_raw, index, 0)?;
    let source_dimensions = loaded.metadata.dimensions;
    let image = match loaded.image {
        LoadedImage::Static(image) => RgbaImage::from_raw(image.width, image.height, image.data)
            .ok_or_else(|| "decoded pixel data had an invalid size.".to_owned())?,
        LoadedImage::Animated(animation, _) => animation
            .get_current_frame_ref()
            .cloned()
            .ok_or_else(|| "the animated image has no printable frame.".to_owned())?,
        LoadedImage::VirtualPending(_, _, _) => {
            return Err("the decoder returned a preview instead of a full-resolution image.".to_owned());
        }
    };
    Ok((image, source_dimensions))
}

/// Build only the bounded RGB buffer retained by the preview pipeline.
/// Downsample RGBA before flattening so high-resolution sources do not also
/// require a second full-size RGB allocation during print-editor startup.
fn make_bounded_preview(image: &RgbaImage, max_edge: u32) -> RgbImage {
    let (width, height) = image.dimensions();
    let largest_edge = width.max(height);
    if largest_edge > max_edge {
        let scale = max_edge as f32 / largest_edge as f32;
        let target_width = (width as f32 * scale).round().max(1.0) as u32;
        let target_height = (height as f32 * scale).round().max(1.0) as u32;
        let preview = resize(image, target_width, target_height, FilterType::Triangle);
        flatten_alpha_on_white(&preview)
    } else {
        flatten_alpha_on_white(image)
    }
}

fn flatten_alpha_on_white(image: &RgbaImage) -> RgbImage {
    let (width, height) = image.dimensions();
    RgbImage::from_fn(width, height, |x, y| {
        let pixel = image.get_pixel(x, y).0;
        let alpha = u32::from(pixel[3]);
        let inverse_alpha = 255 - alpha;
        image::Rgb([
            ((u32::from(pixel[0]) * alpha + 255 * inverse_alpha + 127) / 255) as u8,
            ((u32::from(pixel[1]) * alpha + 255 * inverse_alpha + 127) / 255) as u8,
            ((u32::from(pixel[2]) * alpha + 255 * inverse_alpha + 127) / 255) as u8,
        ])
    })
}

// A compact PDF writer embeds the already-composed full-page raster. Margins,
// image placement, captions, and borderless layout are therefore identical in
// the PDF path (Linux/macOS) and the GDI raster path (Windows).
#[cfg(any(target_os = "linux", target_os = "macos"))]
fn write_multipage_pdf(page_paths: &[PathBuf], output: &Path) -> Result<(), String> {
    let page_count = page_paths.len();
    let object_count = page_count
        .checked_mul(3)
        .and_then(|count| count.checked_add(2))
        .ok_or_else(|| "the print job contains too many pages.".to_owned())?;
    let mut pdf = fs::File::create(output)
        .map_err(|error| format!("could not create the print PDF: {error}"))?;
    pdf.write_all(b"%PDF-1.4\n%\xE2\xE3\xCF\xD3\n")
        .map_err(|error| format!("could not write the print PDF: {error}"))?;
    let mut offsets = vec![0_u64; object_count + 1];

    let mut kids = String::new();
    for index in 0..page_count {
        let page_id = 3 + index * 3;
        kids.push_str(&format!("{page_id} 0 R "));
    }
    write_pdf_object(&mut pdf, &mut offsets, 1, "<< /Type /Catalog /Pages 2 0 R >>".to_owned())?;
    write_pdf_object(
        &mut pdf,
        &mut offsets,
        2,
        format!("<< /Type /Pages /Kids [{kids}] /Count {page_count} >>"),
    )?;

    for (index, page_path) in page_paths.iter().enumerate() {
        let (width, height, idat) = read_png_dimensions_and_idat(page_path)?;
        if width == 0 || height == 0 {
            return Err(format!("temporary print page {} is empty.", page_path.display()));
        }

        let page_id = 3 + index * 3;
        let image_id = page_id + 1;
        let content_id = page_id + 2;
        let landscape = width > height;
        let (page_width, page_height) = if landscape {
            (841.89_f64, 595.28_f64)
        } else {
            (595.28_f64, 841.89_f64)
        };

        write_pdf_object(
            &mut pdf,
            &mut offsets,
            page_id,
            format!(
                "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {:.3} {:.3}] /Resources << /XObject << /Im0 {image_id} 0 R >> >> /Contents {content_id} 0 R >>",
                page_width, page_height
            ),
        )?;

        begin_pdf_object(&mut pdf, &mut offsets, image_id)?;
        write!(
            pdf,
            "<< /Type /XObject /Subtype /Image /Width {width} /Height {height} /ColorSpace /DeviceRGB /BitsPerComponent 8 /Filter /FlateDecode /DecodeParms << /Predictor 15 /Colors 3 /BitsPerComponent 8 /Columns {width} >> /Length {} >>\nstream\n",
            idat.len()
        )
        .map_err(|error| format!("could not write a print image stream: {error}"))?;
        pdf.write_all(&idat)
            .and_then(|()| pdf.write_all(b"\nendstream\nendobj\n"))
            .map_err(|error| format!("could not write a print image stream: {error}"))?;

        let content = format!(
            "q\n{page_width:.4} 0 0 {page_height:.4} 0 0 cm\n/Im0 Do\nQ\n"
        );
        begin_pdf_object(&mut pdf, &mut offsets, content_id)?;
        write!(pdf, "<< /Length {} >>\nstream\n", content.len())
            .and_then(|()| pdf.write_all(content.as_bytes()))
            .and_then(|()| pdf.write_all(b"endstream\nendobj\n"))
            .map_err(|error| format!("could not write a print page: {error}"))?;
    }

    let xref_offset = pdf
        .stream_position()
        .map_err(|error| format!("could not finish the print PDF: {error}"))?;
    write!(pdf, "xref\n0 {}\n", object_count + 1)
        .and_then(|()| pdf.write_all(b"0000000000 65535 f \n"))
        .map_err(|error| format!("could not write the print PDF index: {error}"))?;
    for offset in offsets.iter().skip(1) {
        writeln!(pdf, "{offset:010} 00000 n ")
            .map_err(|error| format!("could not write the print PDF index: {error}"))?;
    }
    write!(
        pdf,
        "trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{xref_offset}\n%%EOF\n",
        object_count + 1
    )
    .and_then(|()| pdf.flush())
    .map_err(|error| format!("could not finish the print PDF: {error}"))
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
fn write_pdf_object(
    pdf: &mut fs::File,
    offsets: &mut [u64],
    id: usize,
    body: String,
) -> Result<(), String> {
    begin_pdf_object(pdf, offsets, id)?;
    pdf.write_all(body.as_bytes())
        .and_then(|()| pdf.write_all(b"\nendobj\n"))
        .map_err(|error| format!("could not write a print PDF object: {error}"))
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
fn begin_pdf_object(pdf: &mut fs::File, offsets: &mut [u64], id: usize) -> Result<(), String> {
    offsets[id] = pdf
        .stream_position()
        .map_err(|error| format!("could not write the print PDF index: {error}"))?;
    write!(pdf, "{id} 0 obj\n")
        .map_err(|error| format!("could not write a print PDF object: {error}"))
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
fn read_png_dimensions_and_idat(path: &Path) -> Result<(u32, u32, Vec<u8>), String> {
    let bytes = fs::read(path)
        .map_err(|error| format!("could not read temporary image {}: {error}", path.display()))?;
    if bytes.len() < 8 || &bytes[..8] != b"\x89PNG\r\n\x1a\n" {
        return Err(format!("{} is not a valid PNG page.", path.display()));
    }

    let mut width = 0;
    let mut height = 0;
    let mut idat = Vec::new();
    let mut offset = 8_usize;
    while offset.checked_add(12).is_some_and(|end| end <= bytes.len()) {
        let length = u32::from_be_bytes(
            bytes[offset..offset + 4]
                .try_into()
                .map_err(|_| "invalid PNG chunk length.".to_owned())?,
        ) as usize;
        let data_start = offset + 8;
        let data_end = data_start
            .checked_add(length)
            .ok_or_else(|| "PNG chunk length overflowed.".to_owned())?;
        let chunk_end = data_end
            .checked_add(4)
            .ok_or_else(|| "PNG chunk length overflowed.".to_owned())?;
        if chunk_end > bytes.len() {
            return Err(format!("{} contains a truncated PNG chunk.", path.display()));
        }
        match &bytes[offset + 4..offset + 8] {
            b"IHDR" if length >= 8 => {
                width = u32::from_be_bytes(
                    bytes[data_start..data_start + 4]
                        .try_into()
                        .map_err(|_| "invalid PNG width.".to_owned())?,
                );
                height = u32::from_be_bytes(
                    bytes[data_start + 4..data_start + 8]
                        .try_into()
                        .map_err(|_| "invalid PNG height.".to_owned())?,
                );
            }
            b"IDAT" => idat.extend_from_slice(&bytes[data_start..data_end]),
            b"IEND" => break,
            _ => {}
        }
        offset = chunk_end;
    }
    if width == 0 || height == 0 || idat.is_empty() {
        return Err(format!("{} does not contain a usable PNG image.", path.display()));
    }
    Ok((width, height, idat))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn layout_presets_produce_expected_grids() {
        let mut settings = PrintLayoutSettings::default();
        assert_eq!(settings.grid(false), (1, 1));
        assert_eq!(settings.grid(true), (1, 1));

        settings.preset = PrintLayoutPreset::TwoPerPage;
        assert_eq!(settings.grid(false), (1, 2));
        assert_eq!(settings.grid(true), (2, 1));

        settings.preset = PrintLayoutPreset::FourPerPage;
        assert_eq!(settings.grid(false), (2, 2));
        assert_eq!(settings.grid(true), (2, 2));

        settings.preset = PrintLayoutPreset::ContactSheet;
        assert_eq!(settings.grid(false), (4, 5));
        assert_eq!(settings.grid(true), (5, 4));

        settings.preset = PrintLayoutPreset::Custom;
        settings.columns = 8;
        settings.rows = 7;
        assert_eq!(settings.grid(false), (8, 7));
        settings.columns = 0;
        settings.rows = 99;
        assert_eq!(settings.grid(false), (1, 8));
    }

    #[test]
    fn page_count_uses_selected_grid_capacity() {
        let mut settings = PrintLayoutSettings::default();
        settings.preset = PrintLayoutPreset::TwoPerPage;
        assert_eq!(estimated_page_count(5, &settings), 3);

        settings.preset = PrintLayoutPreset::ContactSheet;
        assert_eq!(estimated_page_count(41, &settings), 3);

        settings.preset = PrintLayoutPreset::Custom;
        settings.columns = 3;
        settings.rows = 2;
        assert_eq!(estimated_page_count(13, &settings), 3);
    }

    #[test]
    fn a4_dimensions_are_300_dpi_in_both_orientations() {
        assert_eq!(a4_pixel_dimensions(false), (2480, 3508));
        assert_eq!(a4_pixel_dimensions(true), (3508, 2480));
    }

    #[test]
    fn preview_pages_use_24_dpi_not_print_resolution() {
        assert_eq!(a4_pixel_dimensions_at_dpi(false, PREVIEW_DPI), (198, 281));
        assert_eq!(a4_pixel_dimensions_at_dpi(false, PRINT_DPI), (2480, 3508));
    }

    fn synthetic_print_source(width: u32, height: u32, index: usize) -> PrintSourceImage {
        PrintSourceImage {
            entry: ImageEntry::File(PathBuf::from(format!("synthetic-{index}.jpg"))),
            label: format!("synthetic-{index}.jpg"),
            width,
            height,
            preview: Arc::new(RgbImage::from_pixel(width.min(32), height.min(32), image::Rgb([30, 60, 90]))),
            is_edited: false,
        }
    }

    #[test]
    fn best_fit_stacks_wide_images_as_full_width_rows_on_portrait_pages() {
        let images = (0..5)
            .map(|index| synthetic_print_source(1600, 900, index))
            .collect::<Vec<_>>();
        let mut settings = PrintLayoutSettings::default();
        settings.preset = PrintLayoutPreset::BestFit;
        settings.orientation = PrintOrientation::Portrait;

        let plans = build_print_page_plans(&images, &settings, false);
        assert_eq!(plans.len(), 3);
        assert_eq!(plans[0].end - plans[0].start, 2);
        let first_cells = plans[0].cells.as_ref().expect("BestFit should use custom cells");
        assert_eq!(first_cells.len(), 2);
        assert!((first_cells[0].x_mm - first_cells[1].x_mm).abs() < 0.01);
        assert!(first_cells[1].y_mm > first_cells[0].y_mm);
        assert!(first_cells[0].width_mm > 180.0);
    }

    #[test]
    fn best_fit_page_plans_include_every_image_without_exceeding_page_bounds() {
        let images = (0..17)
            .map(|index| synthetic_print_source(900, 1400, index))
            .collect::<Vec<_>>();
        let mut settings = PrintLayoutSettings::default();
        settings.preset = PrintLayoutPreset::BestFit;
        settings.orientation = PrintOrientation::Portrait;

        let plans = build_print_page_plans(&images, &settings, false);
        assert_eq!(plans.first().map(|plan| plan.start), Some(0));
        assert_eq!(plans.last().map(|plan| plan.end), Some(images.len()));
        for pair in plans.windows(2) {
            assert_eq!(pair[0].end, pair[1].start);
        }
        for plan in plans {
            let cells = plan.cells.expect("BestFit should include page cells");
            assert_eq!(cells.len(), plan.end - plan.start);
            for cell in cells {
                assert!(cell.x_mm >= 0.0 && cell.y_mm >= 0.0);
                assert!(cell.x_mm + cell.width_mm <= 190.1);
                assert!(cell.y_mm + cell.height_mm <= 277.1);
            }
        }
    }

    #[test]
    fn auto_rotation_only_rotates_when_it_improves_fit() {
        assert!(should_rotate_to_fit((1600, 900), (500, 700)));
        assert!(!should_rotate_to_fit((900, 1600), (500, 700)));
        assert!(!should_rotate_to_fit((1000, 1000), (500, 700)));
        assert!(!should_rotate_to_fit((400, 300), (2_480, 3_508)));
    }

    #[test]
    fn preview_and_final_image_fit_scales_match_at_their_respective_dpi() {
        let small_preview = calculate_image_draw_scale(
            (400, 300),
            (400, 300),
            (198, 281),
            PREVIEW_DPI,
            false,
            100.0,
        );
        let small_final = calculate_image_draw_scale(
            (400, 300),
            (400, 300),
            (2_475, 3_512),
            PRINT_DPI,
            false,
            100.0,
        );
        assert!((400.0 * small_preview * 12.5 - 400.0 * small_final).abs() < 0.1);
        assert!((300.0 * small_preview * 12.5 - 300.0 * small_final).abs() < 0.1);

        let large_preview = calculate_image_draw_scale(
            (4_000, 3_000),
            (640, 480),
            (198, 281),
            PREVIEW_DPI,
            false,
            100.0,
        );
        let large_final = calculate_image_draw_scale(
            (4_000, 3_000),
            (4_000, 3_000),
            (2_475, 3_512),
            PRINT_DPI,
            false,
            100.0,
        );
        assert!((640.0 * large_preview * 12.5 - 4_000.0 * large_final).abs() < 0.1);
        assert!((480.0 * large_preview * 12.5 - 3_000.0 * large_final).abs() < 0.1);
    }

    #[test]
    fn preview_sources_are_bounded_before_rgb_conversion() {
        let source = RgbaImage::from_pixel(600, 1_200, image::Rgba([20, 40, 60, 128]));
        let preview = make_bounded_preview(&source, 256);
        assert_eq!(preview.dimensions(), (128, 256));
        assert_eq!(*preview.get_pixel(0, 0), image::Rgb([137, 147, 157]));
    }

    #[test]
    fn resized_cache_replacement_keeps_memory_accounting_consistent() {
        let mut cache = PrintResizeCache::default();
        cache.insert(
            (0, 10, 10, false),
            RgbImage::from_pixel(10, 10, image::Rgb([1, 2, 3])),
        );
        assert_eq!(cache.bytes, 300);

        cache.insert(
            (0, 10, 10, false),
            RgbImage::from_pixel(10, 10, image::Rgb([4, 5, 6])),
        );
        assert_eq!(cache.bytes, 300);
        assert_eq!(cache.entries.len(), 1);
    }

    #[test]
    fn placement_is_independent_for_each_photo() {
        let first = PrintImagePlacement::default();
        let second = PrintImagePlacement {
            scale_percent: 150.0,
            position_x: 0.0,
            position_y: 100.0,
        };
        let mut settings = PrintLayoutSettings::default();
        settings.image_placements = vec![first, second];

        assert_eq!(settings.image_placements[0].position_x, 50.0);
        assert_eq!(settings.image_placements[1].scale_percent, 150.0);
        assert_eq!(settings.image_placements[1].position_y, 100.0);
    }

    #[test]
    fn actual_size_uses_literal_source_pixel_scale() {
        let mut cell = RgbImage::from_pixel(20, 20, image::Rgb([255, 255, 255]));
        let source = RgbImage::from_pixel(10, 10, image::Rgb([255, 0, 0]));
        let settings = PrintLayoutSettings {
            actual_size: true,
            ..PrintLayoutSettings::default()
        };
        let placement = PrintImagePlacement {
            scale_percent: 200.0,
            position_x: 50.0,
            position_y: 50.0,
        };

        draw_source_in_cell(&mut cell, &source, (10, 10), &settings, placement, PRINT_DPI, 0, None)
            .expect("an image should be composited into the print cell");
        assert_eq!(*cell.get_pixel(5, 5), image::Rgb([255, 0, 0]));
        assert_eq!(*cell.get_pixel(14, 14), image::Rgb([255, 0, 0]));
        assert_eq!(*cell.get_pixel(15, 15), image::Rgb([255, 255, 255]));
    }

    #[test]
    fn captions_are_escaped_for_svg() {
        assert_eq!(
            escape_xml_text("A&B <test> \"photo\""),
            "A&amp;B &lt;test&gt; &quot;photo&quot;"
        );
    }
}

#[cfg(target_os = "windows")]
mod platform_print {
    use super::PreparedPrintJob;
    use image::RgbImage;
    use std::ffi::c_void;
    use std::fs;
    use std::mem::size_of;
    use std::os::windows::ffi::OsStrExt;
    use std::ptr;

    type Handle = *mut c_void;

    #[repr(C)]
    struct PrintDlgW {
        structure_size: u32,
        owner: Handle,
        dev_mode: Handle,
        dev_names: Handle,
        dc: Handle,
        flags: u32,
        from_page: u16,
        to_page: u16,
        min_page: u16,
        max_page: u16,
        copies: u16,
        instance: Handle,
        custom_data: isize,
        print_hook: Option<unsafe extern "system" fn() -> isize>,
        setup_hook: Option<unsafe extern "system" fn() -> isize>,
        print_template_name: *const u16,
        setup_template_name: *const u16,
        print_template: Handle,
        setup_template: Handle,
    }

    #[repr(C)]
    struct DocInfoW {
        size: i32,
        document_name: *const u16,
        output: *const u16,
        data_type: *const u16,
        flags: u32,
    }

    #[repr(C)]
    #[derive(Clone, Copy)]
    struct BitmapInfoHeader {
        size: u32,
        width: i32,
        height: i32,
        planes: u16,
        bit_count: u16,
        compression: u32,
        size_image: u32,
        x_pels_per_meter: i32,
        y_pels_per_meter: i32,
        colors_used: u32,
        colors_important: u32,
    }

    #[repr(C)]
    #[derive(Clone, Copy)]
    struct RgbQuad {
        blue: u8,
        green: u8,
        red: u8,
        reserved: u8,
    }

    #[repr(C)]
    struct BitmapInfo {
        header: BitmapInfoHeader,
        colors: [RgbQuad; 1],
    }

    #[link(name = "comdlg32")]
    unsafe extern "system" {
        fn PrintDlgW(dialog: *mut PrintDlgW) -> i32;
        fn CommDlgExtendedError() -> u32;
    }

    #[link(name = "gdi32")]
    unsafe extern "system" {
        fn DeleteDC(dc: Handle) -> i32;
        fn GetDeviceCaps(dc: Handle, index: i32) -> i32;
        fn StartDocW(dc: Handle, info: *const DocInfoW) -> i32;
        fn StartPage(dc: Handle) -> i32;
        fn EndPage(dc: Handle) -> i32;
        fn EndDoc(dc: Handle) -> i32;
        fn AbortDoc(dc: Handle) -> i32;
        fn SetStretchBltMode(dc: Handle, mode: i32) -> i32;
        fn StretchDIBits(
            dc: Handle,
            x_dest: i32,
            y_dest: i32,
            width_dest: i32,
            height_dest: i32,
            x_source: i32,
            y_source: i32,
            width_source: i32,
            height_source: i32,
            bits: *const c_void,
            bitmap_info: *const BitmapInfo,
            usage: u32,
            raster_operation: u32,
        ) -> i32;
    }

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GlobalFree(memory: Handle) -> Handle;
        fn GetLastError() -> u32;
    }

    #[link(name = "user32")]
    unsafe extern "system" {
        fn GetActiveWindow() -> Handle;
    }

    const PD_PAGENUMS: u32 = 0x0000_0002;
    const PD_RETURNDC: u32 = 0x0000_0100;
    const PD_USEDEVMODECOPIESANDCOLLATE: u32 = 0x0004_0000;
    const PD_DISABLEPRINTTOFILE: u32 = 0x0008_0000;
    const HORZRES: i32 = 8;
    const VERTRES: i32 = 10;
    const LOGPIXELSX: i32 = 88;
    const LOGPIXELSY: i32 = 90;
    const PHYSICALWIDTH: i32 = 110;
    const PHYSICALHEIGHT: i32 = 111;
    const PHYSICALOFFSETX: i32 = 112;
    const PHYSICALOFFSETY: i32 = 113;
    const HALFTONE: i32 = 4;
    const DIB_RGB_COLORS: u32 = 0;
    const SRCCOPY: u32 = 0x00CC_0020;
    const BI_RGB: u32 = 0;

    pub(super) fn print(job: &PreparedPrintJob) -> Result<bool, String> {
        if job.page_paths.len() > u16::MAX as usize {
            return Err("Windows printing supports up to 65,535 pages per print job.".to_owned());
        }
        let page_count = job.page_paths.len() as u16;
        let mut dialog = PrintDlgW {
            structure_size: size_of::<PrintDlgW>() as u32,
            owner: unsafe { GetActiveWindow() },
            dev_mode: ptr::null_mut(),
            dev_names: ptr::null_mut(),
            dc: ptr::null_mut(),
            flags: PD_RETURNDC
                | PD_USEDEVMODECOPIESANDCOLLATE
                | PD_DISABLEPRINTTOFILE
                | if page_count > 1 { PD_PAGENUMS } else { 0 },
            from_page: 1,
            to_page: page_count.max(1),
            min_page: 1,
            max_page: page_count.max(1),
            copies: 1,
            instance: ptr::null_mut(),
            custom_data: 0,
            print_hook: None,
            setup_hook: None,
            print_template_name: ptr::null(),
            setup_template_name: ptr::null(),
            print_template: ptr::null_mut(),
            setup_template: ptr::null_mut(),
        };

        let accepted = unsafe { PrintDlgW(&mut dialog) } != 0;
        if !accepted {
            let error = unsafe { CommDlgExtendedError() };
            unsafe {
                if !dialog.dev_mode.is_null() {
                    let _ = GlobalFree(dialog.dev_mode);
                }
                if !dialog.dev_names.is_null() {
                    let _ = GlobalFree(dialog.dev_names);
                }
            }
            return if error == 0 {
                Ok(false)
            } else {
                Err(format!("the Windows print dialog failed (error 0x{error:08X})."))
            };
        }

        let dc = dialog.dc;
        let from_page = usize::from(dialog.from_page.max(1)).saturating_sub(1);
        let to_page = usize::from(dialog.to_page.max(dialog.from_page).max(1));
        let first = from_page.min(job.page_paths.len());
        let last = to_page.min(job.page_paths.len());
        if first >= last {
            unsafe {
                if !dc.is_null() {
                    let _ = DeleteDC(dc);
                }
                if !dialog.dev_mode.is_null() {
                    let _ = GlobalFree(dialog.dev_mode);
                }
                if !dialog.dev_names.is_null() {
                    let _ = GlobalFree(dialog.dev_names);
                }
            }
            return Err("the selected page range contains no printable pages.".to_owned());
        }
        let doc_name = wide_null("JPEG Viewer image print job");
        let document_info = DocInfoW {
            size: size_of::<DocInfoW>() as i32,
            document_name: doc_name.as_ptr(),
            output: ptr::null(),
            data_type: ptr::null(),
            flags: 0,
        };

        let print_result = (|| -> Result<(), String> {
            if dc.is_null() {
                return Err("Windows did not return a printer device context.".to_owned());
            }
            let started = unsafe { StartDocW(dc, &document_info) };
            if started <= 0 {
                return Err(last_error("could not start the Windows print job"));
            }

            for page_path in &job.page_paths[first..last] {
                let image = image::open(page_path)
                    .map_err(|error| format!("could not read a prepared print page: {error}"))?
                    .into_rgb8();
                print_page(dc, &image, job.actual_size)?;
            }

            if unsafe { EndDoc(dc) } <= 0 {
                return Err(last_error("Windows could not finish the print job"));
            }
            Ok(())
        })();

        if print_result.is_err() && !dc.is_null() {
            unsafe {
                let _ = AbortDoc(dc);
            }
        }
        unsafe {
            if !dc.is_null() {
                let _ = DeleteDC(dc);
            }
            if !dialog.dev_mode.is_null() {
                let _ = GlobalFree(dialog.dev_mode);
            }
            if !dialog.dev_names.is_null() {
                let _ = GlobalFree(dialog.dev_names);
            }
        }
        print_result.map(|()| true)
    }

    fn print_page(dc: Handle, image: &RgbImage, actual_size: bool) -> Result<(), String> {
        let width = i32::try_from(image.width())
            .map_err(|_| "image width exceeds the Windows printer limit.".to_owned())?;
        let height = i32::try_from(image.height())
            .map_err(|_| "image height exceeds the Windows printer limit.".to_owned())?;
        let printable_width = unsafe { GetDeviceCaps(dc, HORZRES) };
        let printable_height = unsafe { GetDeviceCaps(dc, VERTRES) };
        let physical_width = unsafe { GetDeviceCaps(dc, PHYSICALWIDTH) };
        let physical_height = unsafe { GetDeviceCaps(dc, PHYSICALHEIGHT) };
        if printable_width <= 0 || printable_height <= 0 || physical_width <= 0 || physical_height <= 0 {
            return Err("the selected printer returned invalid page dimensions.".to_owned());
        }

        // The layout raster represents the full paper sheet, not merely the
        // printer's printable rectangle. Offset it by the driver's physical
        // margins so custom page margins remain physical and borderless media
        // can use the entire sheet when the selected driver exposes it.
        let offset_x = unsafe { GetDeviceCaps(dc, PHYSICALOFFSETX) };
        let offset_y = unsafe { GetDeviceCaps(dc, PHYSICALOFFSETY) };
        let dpi_x = unsafe { GetDeviceCaps(dc, LOGPIXELSX) }.max(1);
        let dpi_y = unsafe { GetDeviceCaps(dc, LOGPIXELSY) }.max(1);
        let natural_width = f64::from(width) * f64::from(dpi_x) / f64::from(super::PRINT_DPI);
        let natural_height = f64::from(height) * f64::from(dpi_y) / f64::from(super::PRINT_DPI);
        let scale = if actual_size {
            1.0
        } else {
            (f64::from(physical_width) / natural_width)
                .min(f64::from(physical_height) / natural_height)
                .min(1.0)
        };
        let dest_width = (natural_width * scale).round().max(1.0) as i32;
        let dest_height = (natural_height * scale).round().max(1.0) as i32;
        // GDI's printer DC origin is the upper-left of the printable area.
        // Negative coordinates are clipped by the driver to the physical page.
        let dest_x = (physical_width - dest_width) / 2 - offset_x;
        let dest_y = (physical_height - dest_height) / 2 - offset_y;

        let stride = (width as usize)
            .checked_mul(3)
            .and_then(|row| row.checked_add(3))
            .map(|row| row / 4 * 4)
            .ok_or_else(|| "image row size exceeds the Windows printer limit.".to_owned())?;
        let buffer_length = stride
            .checked_mul(height as usize)
            .ok_or_else(|| "image buffer size exceeds the Windows printer limit.".to_owned())?;
        let mut bgr = Vec::new();
        bgr.try_reserve_exact(buffer_length)
            .map_err(|error| format!("could not allocate the Windows printer buffer: {error}"))?;
        bgr.resize(buffer_length, 0);
        for (y, row) in image.rows().enumerate() {
            let row_start = y * stride;
            for (x, pixel) in row.enumerate() {
                let offset = row_start + x * 3;
                bgr[offset] = pixel[2];
                bgr[offset + 1] = pixel[1];
                bgr[offset + 2] = pixel[0];
            }
        }
        let bitmap_info = BitmapInfo {
            header: BitmapInfoHeader {
                size: size_of::<BitmapInfoHeader>() as u32,
                width,
                height: -height, // top-down DIB keeps image orientation intact
                planes: 1,
                bit_count: 24,
                compression: BI_RGB,
                // BI_RGB permits zero here; the stride is derived from width and bit depth.
                size_image: 0,
                x_pels_per_meter: 0,
                y_pels_per_meter: 0,
                colors_used: 0,
                colors_important: 0,
            },
            colors: [RgbQuad {
                blue: 0,
                green: 0,
                red: 0,
                reserved: 0,
            }],
        };

        if unsafe { StartPage(dc) } <= 0 {
            return Err(last_error("could not begin a Windows printer page"));
        }
        unsafe {
            let _ = SetStretchBltMode(dc, HALFTONE);
        }
        let copied = unsafe {
            StretchDIBits(
                dc,
                dest_x,
                dest_y,
                dest_width,
                dest_height,
                0,
                0,
                width,
                height,
                bgr.as_ptr().cast(),
                &bitmap_info,
                DIB_RGB_COLORS,
                SRCCOPY,
            )
        };
        if copied == 0 || copied == -1 {
            return Err(last_error("the printer rejected an image page"));
        }
        if unsafe { EndPage(dc) } <= 0 {
            return Err(last_error("could not finish a Windows printer page"));
        }
        Ok(())
    }

    fn wide_null(value: &str) -> Vec<u16> {
        std::ffi::OsStr::new(value)
            .encode_wide()
            .chain(std::iter::once(0))
            .collect()
    }

    fn last_error(context: &str) -> String {
        let error = unsafe { GetLastError() };
        format!("{context} (Windows error {error}).")
    }
}

#[cfg(target_os = "linux")]
mod platform_print {
    use super::PreparedPrintJob;
    use ashpd::desktop::print::{PrintOptions, PrintProxy};
    use std::fs::File;
    use std::os::fd::AsFd;

    pub(super) fn print(job: &PreparedPrintJob) -> Result<bool, String> {
        async_io::block_on(async {
            let proxy = PrintProxy::new()
                .await
                .map_err(|error| format!("the XDG desktop print portal is unavailable: {error}"))?;
            let file = File::open(&job.pdf_path)
                .map_err(|error| format!("could not open the prepared print document: {error}"))?;
            // Supply the PDF in the first portal request. A separate
            // PreparePrint call opens settings before the portal has received
            // the document, so preview-capable portal backends cannot preview it.
            // The Print spec opens the dialog itself when no token is supplied.
            proxy
                .print(
                    None,
                    "JPEG Viewer",
                    &file.as_fd(),
                    PrintOptions::default().set_modal(true),
                )
                .await
                .map_err(|error| {
                    format!("the desktop print portal rejected the print job: {error}")
                })?
                .response()
                .map_err(|error| format!("the print operation did not complete: {error}"))?;
            Ok(true)
        })
    }
}

#[cfg(target_os = "macos")]
mod platform_print {
    use super::PreparedPrintJob;
    use objc2::{ClassType, MainThreadMarker};
    use objc2_app_kit::{NSPrintInfo, NSPrintPanelOptions};
    use objc2_foundation::{NSString, NSURL};
    use objc2_pdf_kit::{PDFDocument, PDFPrintScalingMode};

    pub(super) fn print(job: &PreparedPrintJob) -> Result<bool, String> {
        let mtm = MainThreadMarker::new()
            .ok_or_else(|| "printing must be started from the macOS main thread.".to_owned())?;
        let url = NSURL::from_file_path(&job.pdf_path)
            .ok_or_else(|| "the prepared print document path is invalid.".to_owned())?;
        let document = unsafe { PDFDocument::initWithURL(PDFDocument::alloc(), &url) }
            .ok_or_else(|| "PDFKit could not open the prepared print document.".to_owned())?;
        if !unsafe { document.allowsPrinting() } {
            return Err("PDFKit reports that the prepared document cannot be printed.".to_owned());
        }

        let print_info = NSPrintInfo::sharedPrintInfo();
        let operation = unsafe {
            document.printOperationForPrintInfo_scalingMode_autoRotate(
                Some(&print_info),
                if job.actual_size {
                    PDFPrintScalingMode::PageScaleNone
                } else {
                    PDFPrintScalingMode::PageScaleDownToFit
                },
                true,
                mtm,
            )
        }
        .ok_or_else(|| "macOS could not create a print operation.".to_owned())?;
        operation.setJobTitle(Some(&NSString::from_str("JPEG Viewer")));
        let print_panel = operation.printPanel();
        print_panel.setOptions(
            print_panel
                .options()
                .union(NSPrintPanelOptions::ShowsPreview),
        );
        operation.setShowsPrintPanel(true);
        operation.setShowsProgressPanel(true);
        Ok(operation.runOperation())
    }
}

#[cfg(not(any(target_os = "windows", target_os = "linux", target_os = "macos")))]
mod platform_print {
    use super::PreparedPrintJob;

    pub(super) fn print(_job: &PreparedPrintJob) -> Result<bool, String> {
        Err("native printing is not implemented for this platform.".to_owned())
    }
}
