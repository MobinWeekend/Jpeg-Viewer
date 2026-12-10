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
use image::imageops::{FilterType, overlay, resize};
use image::{ExtendedColorType, ImageEncoder, RgbImage, RgbaImage};
use rayon::prelude::*;
use std::collections::HashMap;
use std::fs;
#[cfg(any(target_os = "linux", target_os = "macos"))]
use std::io::{Seek, Write};
use std::path::{Path, PathBuf};
use serde::{Deserialize, Serialize};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

const DEFAULT_OUTPUT_DPI: u32 = 300;
/// Fallback DPI until the native print viewport has measured its displayed page.
/// Normal preview rendering uses the full displayed physical pixel dimensions.
const PREVIEW_DPI: f32 = 24.0;
const PREVIEW_SOURCE_MAX_EDGE: u32 = 640;
const PREVIEW_SOURCE_CACHE_BUDGET: usize = 384 * 1024 * 1024;
const RESIZED_IMAGE_CACHE_BUDGET: usize = 128 * 1024 * 1024;
const PREVIEW_JPEG_QUALITY: u8 = 88;
const DEFAULT_OUTPUT_JPEG_QUALITY: u8 = 92;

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

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum PrintLayoutPreset {
    OnePerPage,
    TwoPerPage,
    FourPerPage,
    ContactSheet,
    Custom,
    BestFit,
    MasonryGrid,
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
            Self::MasonryGrid => "Masonry grid",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum PrintMasonryAxis {
    Columns,
    Rows,
}

impl PrintMasonryAxis {
    fn label(self) -> &'static str {
        match self {
            Self::Columns => "Fixed columns",
            Self::Rows => "Fixed rows",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum PrintOrientation {
    Automatic,
    Portrait,
    Landscape,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum PrintPaperKind {
    A3,
    A4,
    A5,
    B5,
    Letter,
    Legal,
    Tabloid,
    Photo4x6,
    Photo5x7,
    Custom,
}

impl PrintPaperKind {
    fn label(self) -> &'static str {
        match self {
            Self::A3 => "A3 (297 × 420 mm)",
            Self::A4 => "A4 (210 × 297 mm)",
            Self::A5 => "A5 (148 × 210 mm)",
            Self::B5 => "B5 (176 × 250 mm)",
            Self::Letter => "US Letter (8.5 × 11 in)",
            Self::Legal => "US Legal (8.5 × 14 in)",
            Self::Tabloid => "Tabloid (11 × 17 in)",
            Self::Photo4x6 => "Photo 4 × 6 in",
            Self::Photo5x7 => "Photo 5 × 7 in",
            Self::Custom => "Custom dimensions",
        }
    }

    fn dimensions_mm(self) -> (f32, f32) {
        match self {
            Self::A3 => (297.0, 420.0),
            Self::A4 => (210.0, 297.0),
            Self::A5 => (148.0, 210.0),
            Self::B5 => (176.0, 250.0),
            Self::Letter => (215.9, 279.4),
            Self::Legal => (215.9, 355.6),
            Self::Tabloid => (279.4, 431.8),
            Self::Photo4x6 => (101.6, 152.4),
            Self::Photo5x7 => (127.0, 177.8),
            Self::Custom => (210.0, 297.0),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum CustomPaperUnit {
    Millimeters,
    Inches,
}

impl CustomPaperUnit {
    fn label(self) -> &'static str {
        match self {
            Self::Millimeters => "mm",
            Self::Inches => "in",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct PrintPaperSize {
    pub(crate) kind: PrintPaperKind,
    /// User-entered dimensions in `unit`; standard paper sizes ignore these.
    pub(crate) custom_width: f32,
    pub(crate) custom_height: f32,
    pub(crate) unit: CustomPaperUnit,
}

impl Default for PrintPaperSize {
    fn default() -> Self {
        Self {
            kind: PrintPaperKind::A4,
            custom_width: 210.0,
            custom_height: 297.0,
            unit: CustomPaperUnit::Millimeters,
        }
    }
}

impl PrintPaperSize {
    fn dimensions_mm(self) -> (f32, f32) {
        if self.kind != PrintPaperKind::Custom {
            return self.kind.dimensions_mm();
        }
        let factor = if self.unit == CustomPaperUnit::Inches { 25.4 } else { 1.0 };
        (
            (self.custom_width * factor).clamp(25.0, 1000.0),
            (self.custom_height * factor).clamp(25.0, 1000.0),
        )
    }

    fn label(self) -> String {
        if self.kind != PrintPaperKind::Custom {
            return self.kind.label().to_owned();
        }
        format!(
            "Custom ({:.1} × {:.1} {})",
            self.custom_width,
            self.custom_height,
            self.unit.label()
        )
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum PrintAdjustmentScope {
    WholeDocument,
    PerPhoto,
}

impl PrintAdjustmentScope {
    fn label(self) -> &'static str {
        match self {
            Self::WholeDocument => "Whole document",
            Self::PerPhoto => "Per photo",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum PrintHalftonePattern {
    Round,
    Square,
    Diamond,
    Line,
}

impl PrintHalftonePattern {
    fn label(self) -> &'static str {
        match self {
            Self::Round => "Round dots",
            Self::Square => "Square dots",
            Self::Diamond => "Diamond dots",
            Self::Line => "Line screen",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum PrintDimensionUnit {
    Millimeters,
    Inches,
}

impl PrintDimensionUnit {
    fn label(self) -> &'static str {
        match self {
            Self::Millimeters => "mm",
            Self::Inches => "in",
        }
    }

    fn from_mm(self, value: f32) -> f32 {
        match self {
            Self::Millimeters => value,
            Self::Inches => value / 25.4,
        }
    }

    fn to_mm(self, value: f32) -> f32 {
        match self {
            Self::Millimeters => value,
            Self::Inches => value * 25.4,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct PrintImagePlacement {
    pub(crate) scale_percent: f32,
    pub(crate) position_x: f32,
    pub(crate) position_y: f32,
    /// Per-photo tone settings used when adjustment scope is PerPhoto.
    pub(crate) brightness: i16,
    pub(crate) contrast: i16,
    /// Override automatic cell fitting with an explicitly-sized physical print.
    pub(crate) physical_size_enabled: bool,
    /// Physical image bounding dimensions, stored canonically in millimeters.
    pub(crate) physical_width_mm: f32,
    pub(crate) physical_height_mm: f32,
    pub(crate) physical_size_initialized: bool,
    pub(crate) physical_size_unit: PrintDimensionUnit,
    pub(crate) lock_physical_aspect_ratio: bool,
}

impl Default for PrintImagePlacement {
    fn default() -> Self {
        Self {
            scale_percent: 100.0,
            position_x: 50.0,
            position_y: 50.0,
            brightness: 0,
            contrast: 0,
            physical_size_enabled: false,
            physical_width_mm: 100.0,
            physical_height_mm: 70.0,
            physical_size_initialized: false,
            physical_size_unit: PrintDimensionUnit::Millimeters,
            lock_physical_aspect_ratio: true,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct PrintLayoutSettings {
    pub(crate) preset: PrintLayoutPreset,
    pub(crate) orientation: PrintOrientation,
    pub(crate) paper_size: PrintPaperSize,
    pub(crate) output_dpi: u32,
    pub(crate) jpeg_quality: u8,
    pub(crate) grayscale: bool,
    pub(crate) halftone_enabled: bool,
    /// Maximum halftone dot diameter and screen pitch in millimeters.
    pub(crate) halftone_dot_size_mm: f32,
    pub(crate) halftone_contrast: u16,
    pub(crate) halftone_pattern: PrintHalftonePattern,
    pub(crate) adjustment_scope: PrintAdjustmentScope,
    /// Global brightness and contrast, in percentage points (-100..=100).
    pub(crate) brightness: i16,
    pub(crate) contrast: i16,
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
    /// Permit images in any page layout to be enlarged beyond their native
    /// pixel dimensions when fitting them into their assigned cells.
    #[serde(alias = "best_fit_allow_scaling")]
    pub(crate) allow_scaling_to_fit: bool,
    /// Fine adjustment around the calculated fit scale. Negative values leave
    /// breathing room; positive values enlarge/crop slightly.
    #[serde(alias = "best_fit_scale_adjustment_percent")]
    pub(crate) fit_scale_adjustment_percent: f32,
    /// Cover each cell completely by scaling until one image dimension reaches
    /// the cell edge, clipping the overflow on the other dimension.
    pub(crate) fill_cells_crop: bool,
    /// Reorder images by aspect ratio before Best Fit packing to improve page
    /// utilization. The original source order is preserved when disabled.
    pub(crate) best_fit_reorder_images: bool,
    /// Masonry packing axis and the requested number of fixed rows or columns.
    pub(crate) masonry_axis: PrintMasonryAxis,
    pub(crate) masonry_count: u32,
    /// Per-source placement. These settings affect printed output only and do
    /// not modify or persist changes to the original image.
    #[serde(skip)]
    pub(crate) image_placements: Vec<PrintImagePlacement>,
    pub(crate) show_filenames: bool,
    pub(crate) show_modified_date: bool,
    pub(crate) show_file_location: bool,
    pub(crate) caption: String,
    pub(crate) caption_size_pt: f32,
    pub(crate) caption_font_family: String,
    #[serde(skip)]
    pub(crate) selected_image: usize,
}

impl Default for PrintLayoutSettings {
    fn default() -> Self {
        Self {
            preset: PrintLayoutPreset::OnePerPage,
            orientation: PrintOrientation::Automatic,
            paper_size: PrintPaperSize::default(),
            output_dpi: DEFAULT_OUTPUT_DPI,
            jpeg_quality: DEFAULT_OUTPUT_JPEG_QUALITY,
            grayscale: false,
            halftone_enabled: false,
            halftone_dot_size_mm: 0.7,
            halftone_contrast: 100,
            halftone_pattern: PrintHalftonePattern::Round,
            adjustment_scope: PrintAdjustmentScope::WholeDocument,
            brightness: 0,
            contrast: 0,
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
            allow_scaling_to_fit: false,
            fit_scale_adjustment_percent: 0.0,
            fill_cells_crop: false,
            best_fit_reorder_images: false,
            masonry_axis: PrintMasonryAxis::Columns,
            masonry_count: 3,
            image_placements: Vec::new(),
            show_filenames: false,
            show_modified_date: false,
            show_file_location: false,
            caption: String::new(),
            caption_size_pt: 9.0,
            caption_font_family: "sans-serif".to_owned(),
            selected_image: 0,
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
            PrintLayoutPreset::MasonryGrid => match self.masonry_axis {
                PrintMasonryAxis::Columns => (self.masonry_count.clamp(1, 8) as usize, 1),
                PrintMasonryAxis::Rows => (1, self.masonry_count.clamp(1, 8) as usize),
            },
            // BestFit uses variable cell geometry; MasonryGrid is handled by
            // its dedicated planner.
            PrintLayoutPreset::BestFit => (1, 1),
        }
    }

    fn photos_per_page(&self) -> usize {
        match self.preset {
            // Rough estimate for the UI until variable-cell preview planning
            // returns the exact number of pages.
            PrintLayoutPreset::MasonryGrid => {
                (self.masonry_count.clamp(1, 8) as usize).saturating_mul(3)
            }
            PrintLayoutPreset::BestFit => BEST_FIT_MAX_COLUMNS * 2,
            _ => {
                let (columns, rows) = self.grid(false);
                columns.saturating_mul(rows).max(1)
            }
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) struct PrintSettingsPreset {
    pub(crate) name: String,
    pub(crate) settings: PrintLayoutSettings,
}

#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
struct PrintPreferencesFile {
    last_paper_size: PrintPaperSize,
    presets: Vec<PrintSettingsPreset>,
}

fn print_preferences_path(settings_path: &Path) -> PathBuf {
    settings_path
        .parent()
        .unwrap_or_else(|| Path::new("."))
        .join("print-preferences.json")
}

fn load_print_preferences(settings_path: &Path) -> PrintPreferencesFile {
    let path = print_preferences_path(settings_path);
    fs::read(&path)
        .ok()
        .and_then(|bytes| serde_json::from_slice::<PrintPreferencesFile>(&bytes).ok())
        .unwrap_or_default()
}

fn save_print_preferences(settings_path: &Path, preferences: &PrintPreferencesFile) -> Result<(), String> {
    let path = print_preferences_path(settings_path);
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)
            .map_err(|error| format!("could not create the print preset folder: {error}"))?;
    }
    let bytes = serde_json::to_vec_pretty(preferences)
        .map_err(|error| format!("could not serialize print preferences: {error}"))?;
    let temporary = path.with_extension("json.tmp");
    fs::write(&temporary, bytes)
        .map_err(|error| format!("could not write print preferences: {error}"))?;
    if path.exists() {
        fs::remove_file(&path)
            .map_err(|error| format!("could not replace print preferences: {error}"))?;
    }
    fs::rename(&temporary, &path)
        .map_err(|error| format!("could not finish saving print preferences: {error}"))
}

fn save_last_used_paper_size(settings_path: &Path, paper_size: PrintPaperSize) -> Result<(), String> {
    let mut preferences = load_print_preferences(settings_path);
    preferences.last_paper_size = paper_size;
    save_print_preferences(settings_path, &preferences)
}

fn save_print_presets(settings_path: &Path, presets: Vec<PrintSettingsPreset>) -> Result<(), String> {
    let mut preferences = load_print_preferences(settings_path);
    preferences.presets = presets;
    save_print_preferences(settings_path, &preferences)
}

fn preset_settings_equal(left: &PrintLayoutSettings, right: &PrintLayoutSettings) -> bool {
    let mut left = left.clone();
    let mut right = right.clone();
    left.selected_image = 0;
    right.selected_image = 0;
    left.image_placements.clear();
    right.image_placements.clear();
    left == right
}

fn current_print_preset_name(settings: &PrintLayoutSettings, presets: &[PrintSettingsPreset]) -> String {
    presets
        .iter()
        .find(|preset| preset_settings_equal(settings, &preset.settings))
        .map(|preset| preset.name.clone())
        .unwrap_or_else(|| "User Preset".to_owned())
}

fn default_print_preset_name(settings: &PrintLayoutSettings, presets: &[PrintSettingsPreset]) -> String {
    let orientation = match settings.orientation {
        PrintOrientation::Automatic => "Automatic",
        PrintOrientation::Portrait => "Portrait",
        PrintOrientation::Landscape => "Landscape",
    };
    let base = format!("{} {orientation}", settings.paper_size.label());
    let mut number = 1_u32;
    loop {
        let candidate = format!("{base} {number}");
        if !presets.iter().any(|preset| preset.name.eq_ignore_ascii_case(&candidate)) {
            return candidate;
        }
        number = number.saturating_add(1);
    }
}

fn normalize_orientation_for_image_count(settings: &mut PrintLayoutSettings, image_count: usize) {
    if image_count > 1 && settings.orientation == PrintOrientation::Automatic {
        settings.orientation = PrintOrientation::Portrait;
    }
}

fn sanitize_print_layout_settings(settings: &mut PrintLayoutSettings) {
    settings.output_dpi = settings.output_dpi.clamp(72, 1200);
    settings.jpeg_quality = settings.jpeg_quality.clamp(1, 100);
    settings.halftone_dot_size_mm = settings.halftone_dot_size_mm.clamp(0.1, 3.0);
    settings.halftone_contrast = settings.halftone_contrast.clamp(0, 200);
    settings.brightness = settings.brightness.clamp(-100, 100);
    settings.contrast = settings.contrast.clamp(-100, 100);
    settings.columns = settings.columns.clamp(1, 8);
    settings.rows = settings.rows.clamp(1, 8);
    settings.margin_top_mm = settings.margin_top_mm.clamp(0.0, 50.0);
    settings.margin_right_mm = settings.margin_right_mm.clamp(0.0, 50.0);
    settings.margin_bottom_mm = settings.margin_bottom_mm.clamp(0.0, 50.0);
    settings.margin_left_mm = settings.margin_left_mm.clamp(0.0, 50.0);
    settings.gap_mm = settings.gap_mm.clamp(0.0, 20.0);
    settings.caption_size_pt = settings.caption_size_pt.clamp(5.0, 48.0);
    settings.fit_scale_adjustment_percent =
        settings.fit_scale_adjustment_percent.clamp(-25.0, 25.0);
    settings.masonry_count = settings.masonry_count.clamp(1, 8);

    if settings.paper_size.kind == PrintPaperKind::Custom {
        let (minimum, maximum) = if settings.paper_size.unit == CustomPaperUnit::Inches {
            (1.0, 39.37)
        } else {
            (25.0, 1000.0)
        };
        settings.paper_size.custom_width = settings.paper_size.custom_width.clamp(minimum, maximum);
        settings.paper_size.custom_height = settings.paper_size.custom_height.clamp(minimum, maximum);
    }

    for placement in &mut settings.image_placements {
        placement.scale_percent = placement.scale_percent.clamp(25.0, 200.0);
        placement.position_x = placement.position_x.clamp(0.0, 100.0);
        placement.position_y = placement.position_y.clamp(0.0, 100.0);
        placement.brightness = placement.brightness.clamp(-100, 100);
        placement.contrast = placement.contrast.clamp(-100, 100);
        placement.physical_width_mm = placement.physical_width_mm.clamp(1.0, 1000.0);
        placement.physical_height_mm = placement.physical_height_mm.clamp(1.0, 1000.0);
    }
}

fn selected_page_dimensions_mm(settings: &PrintLayoutSettings, landscape: bool) -> (f32, f32) {
    let (width, height) = settings.paper_size.dimensions_mm();
    if landscape { (height, width) } else { (width, height) }
}

fn page_pixel_dimensions_at_dpi(settings: &PrintLayoutSettings, landscape: bool, dpi: f32) -> (u32, u32) {
    let (width_mm, height_mm) = selected_page_dimensions_mm(settings, landscape);
    (
        (width_mm / 25.4 * dpi).round().max(1.0) as u32,
        (height_mm / 25.4 * dpi).round().max(1.0) as u32,
    )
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
    /// Range in the page planner's logical order. For reordered Best Fit pages
    /// this is not necessarily a contiguous range in the original source list.
    start: usize,
    end: usize,
    /// Optional original source indices in the order they should be rendered.
    /// `None` means the page uses the natural contiguous source order.
    source_indices: Option<Vec<usize>>,
    /// `None` means use the selected fixed grid. `Some` contains one variable
    /// rectangle per source image for Best Fit and Masonry pages.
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

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
struct PrintResizeCacheKey {
    source_index: usize,
    width: u32,
    height: u32,
    rotated: bool,
    brightness: i16,
    contrast: i16,
    grayscale: bool,
    halftone_enabled: bool,
    halftone_dot_pitch_px: u32,
    halftone_contrast: u16,
    halftone_pattern: PrintHalftonePattern,
}

#[derive(Default)]
struct PrintResizeCache {
    entries: HashMap<PrintResizeCacheKey, (Arc<RgbImage>, u64)>,
    bytes: usize,
    clock: u64,
}

impl PrintResizeCache {
    fn get(&mut self, key: PrintResizeCacheKey) -> Option<Arc<RgbImage>> {
        self.clock = self.clock.wrapping_add(1);
        let stamp = self.clock;
        self.entries.get_mut(&key).map(|(image, used)| {
            *used = stamp;
            Arc::clone(image)
        })
    }

    fn insert(&mut self, key: PrintResizeCacheKey, image: RgbImage) -> Arc<RgbImage> {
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
    /// JPEG-compressed preview pages. Their DPI is chosen to match the
    /// displayed page's physical pixel dimensions as closely as practical.
    pub(crate) preview_paths: Vec<PathBuf>,
    preview_dpi: f32,
    /// Preview-resolution images and original source entries, retained in RAM.
    source_images: Vec<PrintSourceImage>,
    /// Only the active image can have unsaved edits; retain its full-resolution copy
    /// so final printing does not silently revert those edits.
    edited_image: Option<(PathBuf, Arc<RgbaImage>)>,
    resized_cache: Arc<Mutex<PrintResizeCache>>,
    pub(crate) actual_size: bool,
    pub(crate) output_dpi: u32,
    pub(crate) paper_dimensions_mm: (f32, f32),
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
        let preferences = load_print_preferences(self.settings_manager.path());
        self.print_presets = preferences.presets;
        self.print_selected_preset = 0;
        self.print_save_preset_open = false;
        self.print_save_preset_name.clear();
        self.pending_print_summary = None;
        self.print_layout_settings = PrintLayoutSettings::default();
        self.print_layout_settings.paper_size = preferences.last_paper_size;
        normalize_orientation_for_image_count(&mut self.print_layout_settings, requested_count);
        self.print_layout_job = None;
        self.print_preview_job = None;
        self.print_preview_settings = None;
        self.print_preview_refresh_deadline = None;
        self.print_preview_last_target_dpi = None;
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
                        self.print_preview_refresh_deadline = None;
                        self.print_preview_last_target_dpi = None;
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
                        let preview_dpi = job.preview_dpi;
                        self.print_preview_job = Some(job);
                        self.queue_status = Some(format!(
                            "Preview ready at {preview_dpi:.0} DPI. Layout changes update it automatically.",
                        ));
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
                self.print_layout_job = Some(job);
                self.print_preview_refresh_deadline = None;
            }
            Err(error) => {
                self.close_print_window();
                self.queue_status = Some(format!("Could not prepare images for printing: {error}"));
            }
        }
    }

    fn start_print_preview_build(
        &mut self,
        job: PreparedPrintJob,
        preview_dpi: f32,
        ctx: &egui::Context,
    ) {
        let mut settings = self.print_layout_settings.clone();
        sanitize_print_layout_settings(&mut settings);
        self.print_preview_settings = Some(settings.clone());
        // Keep the last completed texture visible while the replacement is
        // generated. The busy indicator makes the pending refresh explicit.
        self.print_preview_error = None;
        self.print_preview_page = 0;
        self.queue_status = Some(format!("Rendering print preview at {:.0} DPI…", preview_dpi));
        let (sender, receiver) = mpsc::channel();
        self.print_build_receiver = Some(receiver);
        let repaint = ctx.clone();
        rayon::spawn(move || {
            let result = build_print_layout(job, settings, preview_dpi);
            let _ = sender.send(result);
            repaint.request_repaint();
        });
    }

    fn start_final_print_build(&mut self, job: PreparedPrintJob, ctx: &egui::Context) {
        let mut settings = self.print_layout_settings.clone();
        sanitize_print_layout_settings(&mut settings);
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

    fn persist_pending_print_paper_size(&mut self) {
        if self.print_paper_size_save_deadline.take().is_some() {
            let settings_path = self.settings_manager.path().to_path_buf();
            if let Err(error) = save_last_used_paper_size(&settings_path, self.print_layout_settings.paper_size) {
                self.queue_status = Some(format!("Could not remember the last paper size: {error}"));
            }
        }
    }

    fn close_print_window(&mut self) {
        // Flush the current value even if Cancel/close happened in the same
        // frame as the final paper-size edit, before the debounce was armed.
        self.print_paper_size_save_deadline = Some(Instant::now());
        self.persist_pending_print_paper_size();
        self.print_window_open = false;
        self.print_window_initialized = false;
        self.print_layout_job = None;
        self.print_preview_job = None;
        self.print_preview_settings = None;
        self.print_preview_refresh_deadline = None;
        self.print_preview_last_target_dpi = None;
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

        sanitize_print_layout_settings(&mut self.print_layout_settings);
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
        normalize_orientation_for_image_count(&mut self.print_layout_settings, image_count);
        let skipped_count = active_job.map_or(0, |job| job.skipped.len());
        let source_labels = active_job
            .map(|job| job.source_images.iter().map(|source| source.label.clone()).collect::<Vec<_>>())
            .unwrap_or_default();
        let source_dimensions = active_job
            .map(|job| job.source_images.iter().map(|source| (source.width, source.height)).collect::<Vec<_>>())
            .unwrap_or_default();
        if self.print_layout_settings.image_placements.len() != image_count {
            self.print_layout_settings.image_placements = vec![PrintImagePlacement::default(); image_count];
        }
        self.print_layout_settings.selected_image = self
            .print_layout_settings
            .selected_image
            .min(image_count.saturating_sub(1));

        let preview_landscape = active_job.is_some_and(|job| {
            resolve_page_orientation(
                self.print_layout_settings.orientation,
                job.source_images.len() == 1 && automatic_landscape_for_images(&job.source_images),
            )
        });
        let (paper_width_mm, paper_height_mm) = selected_page_dimensions_mm(
            &self.print_layout_settings,
            preview_landscape,
        );
        let page_aspect = paper_width_mm / paper_height_mm;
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
        let settings_before_ui = self.print_layout_settings.clone();
        let mut target_preview_dpi = self
            .print_preview_job
            .as_ref()
            .map_or(PREVIEW_DPI, |job| job.preview_dpi);
        let busy = self.printing_receiver.is_some()
            || self.print_build_receiver.is_some()
            || self.print_final_receiver.is_some();

        let mut close_requested = false;
        let mut cancel_clicked = false;
        let mut print_clicked = false;
        let mut previous_page_clicked = false;
        let mut next_page_clicked = false;
        let mut print_viewport_ctx = None;

        ctx.show_viewport_immediate(viewport_id, builder, |ui, _class| {
            let viewport_ctx = ui.ctx().clone();
            print_viewport_ctx = Some(viewport_ctx.clone());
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
                    let footer_height = 42.0;
                    let body_height = (ui.available_height() - footer_height - 8.0).max(100.0);
                    ui.allocate_ui_with_layout(
                        egui::vec2(ui.available_width(), body_height),
                        egui::Layout::top_down(egui::Align::Min),
                        |body_ui| {
                    body_ui.horizontal(|ui| {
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
                    body_ui.separator();

                    body_ui.columns(2, |columns| {
                        egui::ScrollArea::vertical()
                            .id_salt("jpeg_viewer_print_settings_scroll")
                            .show(&mut columns[0], |ui| {
                                ui.add_enabled_ui(!busy && image_count > 0, |ui| {
                                    ui.heading("Presets");
                                    ui.label(format!("Current: {}", current_print_preset_name(&self.print_layout_settings, &self.print_presets)));
                                    ui.label(egui::RichText::new("Presets store reusable page, output and caption settings. Individual photo positions stay with the current print job.").small().weak());
                                    ui.horizontal(|ui| {
                                        let selected_text = self.print_presets
                                            .get(self.print_selected_preset)
                                            .map(|preset| preset.name.as_str())
                                            .unwrap_or("No saved presets");
                                        egui::ComboBox::from_id_salt("jpeg_viewer_print_preset_select")
                                            .selected_text(selected_text)
                                            .show_ui(ui, |ui| {
                                                for (index, preset) in self.print_presets.iter().enumerate() {
                                                    ui.selectable_value(&mut self.print_selected_preset, index, &preset.name);
                                                }
                                            });
                                        if ui.add_enabled(!self.print_presets.is_empty(), egui::Button::new("Load")).clicked() {
                                            if let Some(preset) = self.print_presets.get(self.print_selected_preset) {
                                                let mut loaded = preset.settings.clone();
                                                sanitize_print_layout_settings(&mut loaded);
                                                normalize_orientation_for_image_count(&mut loaded, image_count);
                                                loaded.image_placements = vec![PrintImagePlacement::default(); image_count];
                                                loaded.selected_image = 0;
                                                self.print_layout_settings = loaded;
                                                self.print_preview_page = 0;
                                            }
                                        }
                                        if ui.add_enabled(!self.print_presets.is_empty(), egui::Button::new("Remove")).clicked() {
                                            if self.print_selected_preset < self.print_presets.len() {
                                                self.print_presets.remove(self.print_selected_preset);
                                                self.print_selected_preset = self.print_selected_preset.min(self.print_presets.len().saturating_sub(1));
                                                let path = self.settings_manager.path().to_path_buf();
                                                if let Err(error) = save_print_presets(&path, self.print_presets.clone()) {
                                                    self.queue_status = Some(format!("Could not remove print preset: {error}"));
                                                }
                                            }
                                        }
                                        if crate::app::ui::button(ui, "Save as…").clicked() {
                                            self.print_save_preset_name = default_print_preset_name(&self.print_layout_settings, &self.print_presets);
                                            self.print_save_preset_open = true;
                                        }
                                    });
                                    if self.print_save_preset_open {
                                        ui.horizontal(|ui| {
                                            ui.add(egui::TextEdit::singleline(&mut self.print_save_preset_name).desired_width(180.0));
                                            if crate::app::ui::button(ui, "Save preset").clicked() {
                                                let name = self.print_save_preset_name.trim().to_owned();
                                                if !name.is_empty() {
                                                    let mut preset_settings = self.print_layout_settings.clone();
                                                    preset_settings.image_placements.clear();
                                                    preset_settings.selected_image = 0;
                                                    let preset = PrintSettingsPreset { name: name.clone(), settings: preset_settings };
                                                    if let Some(existing) = self.print_presets.iter_mut().find(|item| item.name.eq_ignore_ascii_case(&name)) {
                                                        *existing = preset;
                                                    } else {
                                                        self.print_presets.push(preset);
                                                    }
                                                    self.print_selected_preset = self.print_presets.iter().position(|item| item.name == name).unwrap_or(0);
                                                    let path = self.settings_manager.path().to_path_buf();
                                                    match save_print_presets(&path, self.print_presets.clone()) {
                                                        Ok(()) => self.queue_status = Some(format!("Saved print preset '{name}'.")),
                                                        Err(error) => self.queue_status = Some(format!("Could not save print preset: {error}")),
                                                    }
                                                    self.print_save_preset_open = false;
                                                }
                                            }
                                            if crate::app::ui::button(ui, "Cancel").clicked() {
                                                self.print_save_preset_open = false;
                                            }
                                        });
                                    }
                                    ui.separator();

                                    ui.heading("Paper size");
                                    ui.label(egui::RichText::new("For Windows printers, select the same paper size in the system printer dialog so the physical sheet matches this layout.").small().weak());
                                    let paper = &mut self.print_layout_settings.paper_size;
                                    let previous_unit = paper.unit;
                                    egui::ComboBox::from_id_salt("jpeg_viewer_print_paper_size")
                                        .selected_text(paper.label())
                                        .show_ui(ui, |ui| {
                                            for kind in [
                                                PrintPaperKind::A3,
                                                PrintPaperKind::A4,
                                                PrintPaperKind::A5,
                                                PrintPaperKind::B5,
                                                PrintPaperKind::Letter,
                                                PrintPaperKind::Legal,
                                                PrintPaperKind::Tabloid,
                                                PrintPaperKind::Photo4x6,
                                                PrintPaperKind::Photo5x7,
                                                PrintPaperKind::Custom,
                                            ] {
                                                ui.selectable_value(&mut paper.kind, kind, kind.label());
                                            }
                                        });
                                    if paper.kind == PrintPaperKind::Custom {
                                        ui.horizontal(|ui| {
                                            ui.label("Units");
                                            egui::ComboBox::from_id_salt("jpeg_viewer_print_custom_units")
                                                .selected_text(paper.unit.label())
                                                .show_ui(ui, |ui| {
                                                    ui.selectable_value(&mut paper.unit, CustomPaperUnit::Millimeters, "Millimeters (mm)");
                                                    ui.selectable_value(&mut paper.unit, CustomPaperUnit::Inches, "Inches (in)");
                                                });
                                        });
                                        if previous_unit != paper.unit {
                                            let factor = if paper.unit == CustomPaperUnit::Inches { 1.0 / 25.4 } else { 25.4 };
                                            paper.custom_width = (paper.custom_width * factor).clamp(0.1, 1000.0);
                                            paper.custom_height = (paper.custom_height * factor).clamp(0.1, 1000.0);
                                        }
                                        let range = if paper.unit == CustomPaperUnit::Inches { 1.0..=39.37 } else { 25.0..=1000.0 };
                                        ui.horizontal(|ui| {
                                            ui.label("Width");
                                            ui.add(egui::DragValue::new(&mut paper.custom_width).range(range.clone()).speed(0.2).suffix(format!(" {}", paper.unit.label())));
                                            ui.label("Height");
                                            ui.add(egui::DragValue::new(&mut paper.custom_height).range(range).speed(0.2).suffix(format!(" {}", paper.unit.label())));
                                        });
                                    }
                                    ui.separator();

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
                                            ui.selectable_value(&mut self.print_layout_settings.preset, PrintLayoutPreset::MasonryGrid, PrintLayoutPreset::MasonryGrid.label());
                                        });
                                    egui::ComboBox::from_id_salt("jpeg_viewer_print_orientation")
                                        .selected_text(match self.print_layout_settings.orientation {
                                            PrintOrientation::Automatic if image_count == 1 => "Automatic",
                                            PrintOrientation::Automatic | PrintOrientation::Portrait => "Portrait",
                                            PrintOrientation::Landscape => "Landscape",
                                        })
                                        .show_ui(ui, |ui| {
                                            if image_count == 1 {
                                                ui.selectable_value(&mut self.print_layout_settings.orientation, PrintOrientation::Automatic, "Automatic");
                                            }
                                            ui.selectable_value(&mut self.print_layout_settings.orientation, PrintOrientation::Portrait, "Portrait");
                                            ui.selectable_value(&mut self.print_layout_settings.orientation, PrintOrientation::Landscape, "Landscape");
                                        });
                                    if self.print_layout_settings.preset == PrintLayoutPreset::BestFit {
                                        ui.label(egui::RichText::new("Stacks wide photos as full-width rows and groups portrait photos side-by-side. Up to 8 rows and 8 photos per row.").small().weak());
                                        crate::ui_theme::switch(
                                            ui,
                                            &mut self.print_layout_settings.best_fit_reorder_images,
                                            "Reorder photos for better page fill",
                                        );
                                        ui.label(egui::RichText::new("Groups similarly shaped photos together. Printed order may differ from selection order.").small().weak());
                                    }
                                    let variable_cell_layout = matches!(
                                        self.print_layout_settings.preset,
                                        PrintLayoutPreset::BestFit | PrintLayoutPreset::MasonryGrid
                                    );
                                    ui.add_enabled_ui(!variable_cell_layout, |ui| {
                                        crate::ui_theme::switch(
                                            ui,
                                            &mut self.print_layout_settings.auto_rotate_images,
                                            "Auto-rotate images to fit their cells",
                                        );
                                    });
                                    if variable_cell_layout {
                                        ui.label(egui::RichText::new("This layout builds cells around each photo's natural aspect ratio, so automatic rotation is not needed.").small().weak());
                                    }
                                    if self.print_layout_settings.preset == PrintLayoutPreset::Custom {
                                        ui.horizontal(|ui| {
                                            ui.label("Columns");
                                            ui.add(egui::DragValue::new(&mut self.print_layout_settings.columns).range(1..=8));
                                            ui.label("Rows");
                                            ui.add(egui::DragValue::new(&mut self.print_layout_settings.rows).range(1..=8));
                                        });
                                    }
                                    if self.print_layout_settings.preset == PrintLayoutPreset::MasonryGrid {
                                        ui.horizontal(|ui| {
                                            ui.label("Masonry axis");
                                            egui::ComboBox::from_id_salt("jpeg_viewer_print_masonry_axis")
                                                .selected_text(self.print_layout_settings.masonry_axis.label())
                                                .show_ui(ui, |ui| {
                                                    ui.selectable_value(&mut self.print_layout_settings.masonry_axis, PrintMasonryAxis::Columns, PrintMasonryAxis::Columns.label());
                                                    ui.selectable_value(&mut self.print_layout_settings.masonry_axis, PrintMasonryAxis::Rows, PrintMasonryAxis::Rows.label());
                                                });
                                        });
                                        let count_label = match self.print_layout_settings.masonry_axis {
                                            PrintMasonryAxis::Columns => "Columns",
                                            PrintMasonryAxis::Rows => "Rows",
                                        };
                                        ui.add(egui::Slider::new(&mut self.print_layout_settings.masonry_count, 1..=8).text(count_label));
                                        ui.label(egui::RichText::new("Photos keep their aspect ratio and are placed into the shortest available column or row. The selected count controls the masonry structure.").small().weak());
                                    }
                                    if matches!(self.print_layout_settings.preset, PrintLayoutPreset::BestFit | PrintLayoutPreset::MasonryGrid) {
                                        let preview_matches = self
                                            .print_preview_settings
                                            .as_ref()
                                            .is_some_and(|settings| {
                                                preview_layout_settings_equal(
                                                    settings,
                                                    &self.print_layout_settings,
                                                )
                                            });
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
                                    crate::ui_theme::switch(
                                        ui,
                                        &mut self.print_layout_settings.borderless,
                                        "Borderless / full-bleed layout",
                                    );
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
                                    crate::ui_theme::switch(
                                        ui,
                                        &mut self.print_layout_settings.actual_size,
                                        format!("Actual size for all photos ({} source pixels per inch)", self.print_layout_settings.output_dpi),
                                    );
                                    if self.print_layout_settings.actual_size {
                                        ui.label(egui::RichText::new("Each image is placed at its selected output-DPI physical size. The scale control is disabled; images larger than their cell are cropped.").small().weak());
                                    } else {
                                        ui.label(egui::RichText::new("Fit keeps the whole image visible. Upscaling and fill/crop are configured below.").small().weak());
                                    }
                                    ui.add_enabled_ui(!self.print_layout_settings.actual_size, |ui| {
                                        crate::ui_theme::switch(
                                            ui,
                                            &mut self.print_layout_settings.allow_scaling_to_fit,
                                            "Allow upscaling to fit in all page layouts",
                                        );
                                        crate::ui_theme::switch(
                                            ui,
                                            &mut self.print_layout_settings.fill_cells_crop,
                                            "Fill each photo cell completely (crop overflow)",
                                        );
                                        if self.print_layout_settings.allow_scaling_to_fit
                                            && !self.print_layout_settings.fill_cells_crop
                                        {
                                            ui.add(
                                                egui::Slider::new(
                                                    &mut self.print_layout_settings.fit_scale_adjustment_percent,
                                                    -25.0..=25.0,
                                                )
                                                .text("Fit scale adjustment")
                                                .suffix("%"),
                                            );
                                        }
                                    });
                                    if self.print_layout_settings.fill_cells_crop {
                                        ui.label(egui::RichText::new("Images are scaled proportionally until each photo cell is fully covered. The excess width or height is cropped; use image positioning to choose which part remains visible.").small().weak());
                                    } else if self.print_layout_settings.allow_scaling_to_fit {
                                        ui.label(egui::RichText::new("Small images may be enlarged in every page layout to fit their cells without cropping. Positive scale adjustments can extend beyond the cell.").small().weak());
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
                                    let selected_image = self.print_layout_settings.selected_image;
                                    let output_dpi = self.print_layout_settings.output_dpi.max(1) as f32;
                                    let global_actual_size = self.print_layout_settings.actual_size;
                                    if let Some(placement) = self.print_layout_settings.image_placements.get_mut(selected_image) {
                                        ui.add_enabled_ui(!global_actual_size && !placement.physical_size_enabled, |ui| {
                                            ui.add(egui::Slider::new(&mut placement.scale_percent, 25.0..=200.0).text("Image scale").suffix("%"));
                                        });
                                        ui.add(egui::Slider::new(&mut placement.position_x, 0.0..=100.0).text("Horizontal position").suffix("%"));
                                        ui.add(egui::Slider::new(&mut placement.position_y, 0.0..=100.0).text("Vertical position").suffix("%"));

                                        let size_changed = crate::ui_theme::switch(ui, &mut placement.physical_size_enabled, "Set physical size for this photo");
                                        if size_changed && placement.physical_size_enabled && !placement.physical_size_initialized {
                                            if let Some((source_width, source_height)) = source_dimensions.get(selected_image).copied() {
                                                placement.physical_width_mm = (source_width as f32 / output_dpi * 25.4).clamp(1.0, 1000.0);
                                                placement.physical_height_mm = (source_height as f32 / output_dpi * 25.4).clamp(1.0, 1000.0);
                                                placement.lock_physical_aspect_ratio = true;
                                                placement.physical_size_initialized = true;
                                            }
                                        }
                                        if placement.physical_size_enabled {
                                            ui.label(egui::RichText::new("Automatic fitting and auto-rotation are disabled for this photo. The entered physical dimensions are used for both preview and print; content outside the cell is clipped.").small().weak());
                                            ui.horizontal(|ui| {
                                                ui.label("Units");
                                                egui::ComboBox::from_id_salt("jpeg_viewer_print_photo_size_unit")
                                                    .selected_text(placement.physical_size_unit.label())
                                                    .show_ui(ui, |ui| {
                                                        ui.selectable_value(&mut placement.physical_size_unit, PrintDimensionUnit::Millimeters, "Millimeters (mm)");
                                                        ui.selectable_value(&mut placement.physical_size_unit, PrintDimensionUnit::Inches, "Inches (in)");
                                                    });
                                            });
                                            let unit = placement.physical_size_unit;
                                            let source_ratio = source_dimensions
                                                .get(selected_image)
                                                .map(|(width, height)| {
                                                    *width as f32 / (*height).max(1) as f32
                                                })
                                                .unwrap_or(1.0)
                                                .max(0.001);
                                            let size_range = if unit == PrintDimensionUnit::Inches {
                                                0.04..=39.37
                                            } else {
                                                1.0..=1000.0
                                            };
                                            let mut width_value =
                                                unit.from_mm(placement.physical_width_mm);
                                            let width_response = ui.add(
                                                egui::DragValue::new(&mut width_value)
                                                    .range(size_range.clone())
                                                    .speed(0.1)
                                                    .suffix(format!(" {}", unit.label()))
                                                    .prefix("Width "),
                                            );
                                            if width_response.changed() {
                                                placement.physical_width_mm = unit.to_mm(width_value).clamp(1.0, 1000.0);
                                                if placement.lock_physical_aspect_ratio {
                                                    placement.physical_height_mm = (placement.physical_width_mm / source_ratio).clamp(1.0, 1000.0);
                                                }
                                            }
                                            let mut height_value =
                                                unit.from_mm(placement.physical_height_mm);
                                            let height_response = ui.add(
                                                egui::DragValue::new(&mut height_value)
                                                    .range(size_range)
                                                    .speed(0.1)
                                                    .suffix(format!(" {}", unit.label()))
                                                    .prefix("Height "),
                                            );
                                            if height_response.changed() {
                                                placement.physical_height_mm = unit.to_mm(height_value).clamp(1.0, 1000.0);
                                                if placement.lock_physical_aspect_ratio {
                                                    placement.physical_width_mm = (placement.physical_height_mm * source_ratio).clamp(1.0, 1000.0);
                                                }
                                            }
                                            crate::ui_theme::switch(ui, &mut placement.lock_physical_aspect_ratio, "Lock image aspect ratio");
                                        }

                                        if crate::app::ui::button(ui, "Reset this photo's placement and adjustments").clicked() {
                                            *placement = PrintImagePlacement::default();
                                        }
                                    }
                                    ui.label(egui::RichText::new("Position is relative to the photo cell: 0% is left/top and 100% is right/bottom.").small().weak());
                                    ui.separator();

                                    ui.heading("Color and tone");
                                    ui.horizontal(|ui| {
                                        ui.label("Adjustment scope");
                                        egui::ComboBox::from_id_salt("jpeg_viewer_print_adjustment_scope")
                                            .selected_text(self.print_layout_settings.adjustment_scope.label())
                                            .show_ui(ui, |ui| {
                                                ui.selectable_value(&mut self.print_layout_settings.adjustment_scope, PrintAdjustmentScope::WholeDocument, "Whole document");
                                                ui.selectable_value(&mut self.print_layout_settings.adjustment_scope, PrintAdjustmentScope::PerPhoto, "Per photo");
                                            });
                                    });
                                    match self.print_layout_settings.adjustment_scope {
                                        PrintAdjustmentScope::WholeDocument => {
                                            ui.add(egui::Slider::new(&mut self.print_layout_settings.brightness, -100..=100).text("Brightness"));
                                            ui.add(egui::Slider::new(&mut self.print_layout_settings.contrast, -100..=100).text("Contrast"));
                                        }
                                        PrintAdjustmentScope::PerPhoto => {
                                            ui.label(egui::RichText::new(format!("Adjusting Photo {}", selected_image + 1)).small().weak());
                                            if let Some(placement) = self.print_layout_settings.image_placements.get_mut(selected_image) {
                                                ui.add(egui::Slider::new(&mut placement.brightness, -100..=100).text("Brightness"));
                                                ui.add(egui::Slider::new(&mut placement.contrast, -100..=100).text("Contrast"));
                                            }
                                        }
                                    }
                                    ui.add_enabled_ui(!self.print_layout_settings.halftone_enabled, |ui| {
                                        crate::ui_theme::switch(ui, &mut self.print_layout_settings.grayscale, "Grayscale");
                                    });
                                    if crate::ui_theme::switch(
                                        ui,
                                        &mut self.print_layout_settings.halftone_enabled,
                                        "Halftone dot pattern (enables grayscale)",
                                    ) && self.print_layout_settings.halftone_enabled {
                                        self.print_layout_settings.grayscale = true;
                                    }
                                    if self.print_layout_settings.halftone_enabled {
                                        self.print_layout_settings.grayscale = true;
                                        ui.indent("jpeg_viewer_print_halftone_options", |ui| {
                                            ui.add(
                                                egui::Slider::new(
                                                    &mut self.print_layout_settings.halftone_dot_size_mm,
                                                    0.1..=3.0,
                                                )
                                                .text("Dot size / spacing")
                                                .suffix(" mm"),
                                            );
                                            ui.add(
                                                egui::Slider::new(
                                                    &mut self.print_layout_settings.halftone_contrast,
                                                    0..=200,
                                                )
                                                .text("Halftone contrast")
                                                .suffix("%"),
                                            );
                                            egui::ComboBox::from_id_salt("jpeg_viewer_print_halftone_pattern")
                                                .selected_text(self.print_layout_settings.halftone_pattern.label())
                                                .show_ui(ui, |ui| {
                                                    ui.selectable_value(&mut self.print_layout_settings.halftone_pattern, PrintHalftonePattern::Round, PrintHalftonePattern::Round.label());
                                                    ui.selectable_value(&mut self.print_layout_settings.halftone_pattern, PrintHalftonePattern::Square, PrintHalftonePattern::Square.label());
                                                    ui.selectable_value(&mut self.print_layout_settings.halftone_pattern, PrintHalftonePattern::Diamond, PrintHalftonePattern::Diamond.label());
                                                    ui.selectable_value(&mut self.print_layout_settings.halftone_pattern, PrintHalftonePattern::Line, PrintHalftonePattern::Line.label());
                                                });
                                        });
                                    }
                                    ui.label(egui::RichText::new("Brightness and contrast affect photo pixels only; captions and the paper background remain unchanged. Halftone uses tonal gray dots with softened edges and forces grayscale.").small().weak());
                                    ui.separator();

                                    ui.heading("Output quality");
                                    ui.horizontal(|ui| {
                                        ui.label("Output DPI");
                                        ui.add(egui::DragValue::new(&mut self.print_layout_settings.output_dpi).range(72..=1200).speed(5.0).suffix(" DPI"));
                                    });
                                    ui.add(egui::Slider::new(&mut self.print_layout_settings.jpeg_quality, 1..=100).text("JPEG quality"));
                                    ui.label(egui::RichText::new("Final pages are encoded as JPEG at this quality. Higher values preserve more detail but create larger print documents.").small().weak());
                                    ui.separator();

                                    ui.heading("Captions");
                                    crate::ui_theme::switch(ui, &mut self.print_layout_settings.show_filenames, "Print image filenames");
                                    crate::ui_theme::switch(ui, &mut self.print_layout_settings.show_modified_date, "Print file modified date");
                                    crate::ui_theme::switch(ui, &mut self.print_layout_settings.show_file_location, "Print file location");
                                    ui.label("Caption (repeated below every photo)");
                                    ui.add(egui::TextEdit::singleline(&mut self.print_layout_settings.caption).desired_width(f32::INFINITY).hint_text("Optional caption"));
                                    ui.add(egui::Slider::new(&mut self.print_layout_settings.caption_size_pt, 5.0..=48.0).text("Caption size").suffix(" pt"));
                                    ui.horizontal(|ui| {
                                        ui.label("Font family");
                                        egui::ComboBox::from_id_salt("jpeg_viewer_print_caption_font")
                                            .selected_text(&self.print_layout_settings.caption_font_family)
                                            .show_ui(ui, |ui| {
                                                for family in ["sans-serif", "serif", "monospace", "Arial", "Georgia", "Times New Roman", "DejaVu Sans", "Liberation Sans"] {
                                                    ui.selectable_value(&mut self.print_layout_settings.caption_font_family, family.to_owned(), family);
                                                }
                                            });
                                    });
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
                            target_preview_dpi = preview_dpi_for_displayed_page(
                                page_size.x,
                                viewport_ctx.pixels_per_point(),
                                paper_width_mm,
                            );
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
                                    ui.label(egui::RichText::new("The preview updates automatically when layout settings change.").small().weak());
                                });
                            }
                            ui.horizontal(|ui| {
                                previous_page_clicked = ui.add_enabled(self.print_preview_page > 0 && !busy, egui::Button::new("Previous page")).clicked();
                                next_page_clicked = ui.add_enabled(self.print_preview_page + 1 < page_count && !busy, egui::Button::new("Next page")).clicked();
                                ui.separator();
                                ui.label(egui::RichText::new(format!("{target_preview_dpi:.0} DPI · 100% display pixels")).small().weak());
                            });
                            if self.print_layout_settings.actual_size {
                                ui.label(egui::RichText::new(format!("Actual-size output uses {} pixels per inch. Select the matching paper size and use 100% / Actual Size (no fit-to-page scaling) in the system print dialog.", self.print_layout_settings.output_dpi)).small().weak());
                            }
                        });
                    });
                        },
                    );
                    ui.separator();
                    ui.allocate_ui_with_layout(
                        egui::vec2(ui.available_width(), footer_height),
                        egui::Layout::left_to_right(egui::Align::Center),
                        |footer_ui| {
                            if crate::app::ui::button(footer_ui, "Cancel").clicked() {
                                cancel_clicked = true;
                            }
                            let preview_is_stale = self.print_preview_job.as_ref().is_none_or(|job| {
                                (job.preview_dpi - target_preview_dpi).abs() >= 1.0
                            }) || self.print_preview_settings.as_ref().is_none_or(|settings| {
                                !preview_layout_settings_equal(settings, &self.print_layout_settings)
                            });
                            footer_ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                let can_print = !busy && !preview_is_stale && self.print_preview_job.is_some();
                                if ui.add_enabled(can_print, crate::app::ui::AppButton::new("Print…").icon(crate::app::ui::SvgIcon::Printer)).clicked() {
                                    print_clicked = true;
                                }
                                if preview_is_stale && image_count > 0 {
                                    ui.label(egui::RichText::new("Preview updates automatically after changes").small().weak());
                                }
                            });
                        },
                    );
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
            return;
        }

        if print_clicked {
            self.print_paper_size_save_deadline = Some(Instant::now());
            self.persist_pending_print_paper_size();
            if let Some(job) = self.print_preview_job.take() {
                self.start_final_print_build(job, ctx);
                return;
            }
        }

        let settings_changed = !preview_layout_settings_equal(
            &settings_before_ui,
            &self.print_layout_settings,
        );
        if settings_changed {
            if settings_before_ui.paper_size != self.print_layout_settings.paper_size {
                self.print_paper_size_save_deadline =
                    Some(Instant::now() + Duration::from_millis(500));
                ctx.request_repaint_after(Duration::from_millis(520));
                if let Some(viewport_ctx) = &print_viewport_ctx {
                    viewport_ctx.request_repaint_after(Duration::from_millis(520));
                }
            }
            self.print_preview_refresh_deadline = Some(
                Instant::now() + Duration::from_millis(280),
            );
            ctx.request_repaint_after(Duration::from_millis(300));
            if let Some(viewport_ctx) = &print_viewport_ctx {
                viewport_ctx.request_repaint_after(Duration::from_millis(300));
            }
        }

        if self.print_paper_size_save_deadline.is_some_and(|deadline| Instant::now() >= deadline) {
            self.persist_pending_print_paper_size();
        }

        let target_dpi_changed = self.print_preview_last_target_dpi.is_some_and(|previous| {
            (previous - target_preview_dpi).abs() >= 0.5
        });
        self.print_preview_last_target_dpi = Some(target_preview_dpi);
        let preview_dpi_mismatch = self.print_preview_job.as_ref().is_some_and(|job| {
            (job.preview_dpi - target_preview_dpi).abs() >= 1.0
        });
        if target_dpi_changed && self.print_preview_job.is_some() {
            // Repeated resize events push the deadline out, so the preview is
            // rendered once the viewport has settled instead of on every drag frame.
            self.print_preview_refresh_deadline = Some(
                Instant::now() + Duration::from_millis(180),
            );
            ctx.request_repaint_after(Duration::from_millis(200));
            if let Some(viewport_ctx) = &print_viewport_ctx {
                viewport_ctx.request_repaint_after(Duration::from_millis(200));
            }
        } else if preview_dpi_mismatch && self.print_preview_refresh_deadline.is_none() {
            self.print_preview_refresh_deadline = Some(
                Instant::now() + Duration::from_millis(180),
            );
            ctx.request_repaint_after(Duration::from_millis(200));
            if let Some(viewport_ctx) = &print_viewport_ctx {
                viewport_ctx.request_repaint_after(Duration::from_millis(200));
            }
        }

        let initial_preview_pending = self.print_preview_job.is_none()
            && self.print_preview_settings.is_none()
            && self.print_layout_job.is_some()
            && self.print_preview_error.is_none();
        let refresh_due = self
            .print_preview_refresh_deadline
            .is_some_and(|deadline| Instant::now() >= deadline);

        if !busy && image_count > 0 && (initial_preview_pending || refresh_due) {
            if let Some(job) = self.print_preview_job.take().or_else(|| self.print_layout_job.take()) {
                self.print_preview_refresh_deadline = None;
                self.start_print_preview_build(job, target_preview_dpi, ctx);
            }
        }
    }

    fn submit_prepared_print_job(&mut self, job: PreparedPrintJob, _ctx: &egui::Context) {
        let printed_pages = job.page_count;
        let skipped_count = job.skipped.len();
        self.queue_status = Some("Opening the system print dialog…".to_owned());

        #[cfg(target_os = "linux")]
        {
            let (sender, receiver) = mpsc::channel();
            self.printing_result_receiver = Some(receiver);
            self.pending_print_summary = Some((printed_pages, skipped_count));
            let repaint = _ctx.clone();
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
    // BestFit and Masonry build variable cells around the source's native
    // display orientation. Fixed-grid layouts can use auto-rotation when the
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
    match settings.preset {
        PrintLayoutPreset::BestFit => {
            return build_best_fit_page_plans(images, settings, landscape);
        }
        PrintLayoutPreset::MasonryGrid => {
            return build_masonry_page_plans(images, settings, landscape);
        }
        _ => {}
    }

    let capacity = settings.photos_per_page().max(1);
    (0..images.len())
        .step_by(capacity)
        .map(|start| PrintPagePlan {
            start,
            end: (start + capacity).min(images.len()),
            source_indices: None,
            cells: None,
        })
        .collect()
}

/// Build a variable-cell masonry layout with either a fixed number of columns
/// or a fixed number of rows. Items retain their source aspect ratio; the next
/// item is placed into the shortest available column/row. A new page starts
/// when the next item cannot fit in any track on the current page.
fn build_masonry_page_plans(
    images: &[PrintSourceImage],
    settings: &PrintLayoutSettings,
    landscape: bool,
) -> Vec<PrintPagePlan> {
    if images.is_empty() {
        return Vec::new();
    }

    let (page_width_mm, page_height_mm) = selected_page_dimensions_mm(settings, landscape);
    let (left, top, right, bottom) = if settings.borderless {
        (0.0, 0.0, 0.0, 0.0)
    } else {
        (
            settings.margin_left_mm.clamp(0.0, 50.0),
            settings.margin_top_mm.clamp(0.0, 50.0),
            settings.margin_right_mm.clamp(0.0, 50.0),
            settings.margin_bottom_mm.clamp(0.0, 50.0),
        )
    };
    let content_width = (page_width_mm - left - right).max(1.0);
    let content_height = (page_height_mm - top - bottom).max(1.0);
    let gap = settings.gap_mm.clamp(0.0, 20.0);
    let caption_lines = (settings.show_filenames as usize)
        + (settings.show_modified_date as usize)
        + (settings.show_file_location as usize)
        + ((!settings.caption.trim().is_empty()) as usize);
    let caption_height = if caption_lines == 0 {
        0.0
    } else {
        (settings.caption_size_pt.clamp(5.0, 48.0) * 1.42 * caption_lines as f32 + 5.0)
            * 25.4 / 72.0
    };
    let available_image_height = (content_height - caption_height).max(1.0);
    let track_count = settings.masonry_count.clamp(1, 8) as usize;
    let mut pages = Vec::new();
    let mut cursor = 0usize;

    while cursor < images.len() {
        let page_start = cursor;
        let mut source_indices = Vec::new();
        let mut cells = Vec::new();

        match settings.masonry_axis {
            PrintMasonryAxis::Columns => {
                let track_width = (content_width - gap * track_count.saturating_sub(1) as f32)
                    .max(1.0)
                    / track_count as f32;
                let mut column_bottoms = vec![0.0f32; track_count];

                while cursor < images.len() {
                    let image = &images[cursor];
                    let aspect = effective_layout_aspect(image).max(0.001);
                    let fitted_height = (track_width / aspect).min(available_image_height);
                    let fitted_width = (fitted_height * aspect).min(track_width);
                    let cell_height = fitted_height + caption_height;

                    let target_column = column_bottoms
                        .iter()
                        .enumerate()
                        .filter_map(|(column, used_height)| {
                            let y = if *used_height > 0.0 { *used_height + gap } else { 0.0 };
                            (y + cell_height <= content_height + 0.01)
                                .then_some((column, *used_height))
                        })
                        .min_by(|left, right| left.1.total_cmp(&right.1))
                        .map(|(column, _)| column);

                    let Some(column) = target_column else {
                        if cells.is_empty() {
                            // The image was reduced to the available track height,
                            // so this is only a floating-point safety fallback.
                            break;
                        }
                        break;
                    };

                    let y = if column_bottoms[column] > 0.0 {
                        column_bottoms[column] + gap
                    } else {
                        0.0
                    };
                    let track_x = column as f32 * (track_width + gap);
                    let x = track_x + (track_width - fitted_width) * 0.5;
                    cells.push(PrintLayoutCell {
                        x_mm: x,
                        y_mm: y,
                        width_mm: fitted_width.max(1.0),
                        height_mm: cell_height.max(caption_height + 1.0),
                    });
                    source_indices.push(cursor);
                    column_bottoms[column] = y + cell_height;
                    cursor += 1;
                }
            }
            PrintMasonryAxis::Rows => {
                let track_height = (content_height - gap * track_count.saturating_sub(1) as f32)
                    .max(1.0)
                    / track_count as f32;
                let row_image_height = (track_height - caption_height).max(1.0);
                let mut row_widths = vec![0.0f32; track_count];

                while cursor < images.len() {
                    let image = &images[cursor];
                    let aspect = effective_layout_aspect(image).max(0.001);
                    let mut fitted_height = row_image_height;
                    let mut fitted_width = fitted_height * aspect;
                    if fitted_width > content_width {
                        fitted_width = content_width;
                        fitted_height = (fitted_width / aspect).min(row_image_height);
                    }
                    let cell_height = fitted_height + caption_height;

                    let target_row = row_widths
                        .iter()
                        .enumerate()
                        .filter_map(|(row, used_width)| {
                            let x = if *used_width > 0.0 { *used_width + gap } else { 0.0 };
                            (x + fitted_width <= content_width + 0.01)
                                .then_some((row, *used_width))
                        })
                        .min_by(|left, right| left.1.total_cmp(&right.1))
                        .map(|(row, _)| row);

                    let Some(row) = target_row else {
                        if cells.is_empty() {
                            break;
                        }
                        break;
                    };

                    let x = if row_widths[row] > 0.0 {
                        row_widths[row] + gap
                    } else {
                        0.0
                    };
                    let track_y = row as f32 * (track_height + gap);
                    let y = track_y + (track_height - cell_height).max(0.0) * 0.5;
                    cells.push(PrintLayoutCell {
                        x_mm: x,
                        y_mm: y,
                        width_mm: fitted_width.max(1.0),
                        height_mm: cell_height.max(caption_height + 1.0),
                    });
                    source_indices.push(cursor);
                    row_widths[row] = x + fitted_width;
                    cursor += 1;
                }
            }
        }

        if source_indices.is_empty() {
            // Never drop a photo because a very small custom page or unusual
            // caption setting made the masonry tracks degenerate.
            let image = &images[cursor];
            let aspect = effective_layout_aspect(image).max(0.001);
            let width = content_width.min(available_image_height * aspect).max(1.0);
            let height = (width / aspect).min(available_image_height).max(1.0);
            source_indices.push(cursor);
            cells.push(PrintLayoutCell {
                x_mm: (content_width - width) * 0.5,
                y_mm: 0.0,
                width_mm: width,
                height_mm: height + caption_height,
            });
            cursor += 1;
        }

        pages.push(PrintPagePlan {
            start: page_start,
            end: cursor,
            source_indices: Some(source_indices),
            cells: Some(cells),
        });
    }

    pages
}

/// Pack images into variable-width rows. When requested, a stable descending
/// aspect-ratio sort groups similarly shaped photos before dynamic programming
/// selects page boundaries and row compositions. This is a bounded heuristic,
/// not a global bin-packing proof, but avoids many poor consecutive-order fits.
fn build_best_fit_page_plans(
    images: &[PrintSourceImage],
    settings: &PrintLayoutSettings,
    landscape: bool,
) -> Vec<PrintPagePlan> {
    let (page_width_mm, page_height_mm) = selected_page_dimensions_mm(settings, landscape);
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
        + (settings.show_modified_date as usize)
        + (settings.show_file_location as usize)
        + ((!settings.caption.trim().is_empty()) as usize);
    // Font size is defined in physical points; reserve enough space at every output DPI.
    let caption_height = if caption_lines == 0 {
        0.0
    } else {
        (settings.caption_size_pt.clamp(5.0, 48.0) * 1.42 * caption_lines as f32 + 5.0)
            * 25.4 / 72.0
    };
    let min_image_height = 8.0 * 25.4 / PREVIEW_DPI;
    let minimum_row_height = BEST_FIT_MIN_CELL_HEIGHT_MM.max(caption_height + min_image_height);
    let max_height_units = (content_height / BEST_FIT_HEIGHT_STEP_MM).floor() as usize;

    let mut image_order = (0..images.len()).collect::<Vec<_>>();
    if settings.best_fit_reorder_images {
        image_order.sort_by(|left, right| {
            let left_image = &images[*left];
            let right_image = &images[*right];
            effective_layout_aspect(right_image)
                .total_cmp(&effective_layout_aspect(left_image))
                .then_with(|| {
                    let left_area = u64::from(left_image.width) * u64::from(left_image.height);
                    let right_area = u64::from(right_image.width) * u64::from(right_image.height);
                    right_area.cmp(&left_area)
                })
                .then_with(|| left.cmp(right))
        });
    }

    let mut pages = Vec::new();
    let mut page_start = 0usize;

    while page_start < image_order.len() {
        let max_items = BEST_FIT_MAX_COLUMNS
            .saturating_mul(BEST_FIT_MAX_ROWS)
            .min(image_order.len() - page_start);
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
                let first_image = &images[image_order[page_start + consumed]];
                let first_aspect = effective_layout_aspect(first_image);
                // Wide photographs use full-width rows. Portrait images may
                // share a row to avoid wasting printable width.
                let max_row_images = if first_aspect >= 1.2 {
                    1
                } else {
                    BEST_FIT_MAX_COLUMNS.min(max_items - consumed)
                };
                for count in 1..=max_row_images {
                    let image = &images[image_order[page_start + consumed + count - 1]];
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
            // Extreme aspect ratios or margins can make the minimum cell-height
            // constraint impossible. Still place the image rather than dropping it.
            let source_index = image_order[page_start];
            let cell = PrintLayoutCell {
                x_mm: 0.0,
                y_mm: 0.0,
                width_mm: content_width,
                height_mm: content_height,
            };
            pages.push(PrintPagePlan {
                start: page_start,
                end: page_start + 1,
                source_indices: Some(vec![source_index]),
                cells: Some(vec![cell]),
            });
            page_start += 1;
            continue;
        };

        let mut cells = Vec::with_capacity(consumed);
        let mut current_y = 0.0f32;
        for row in &best_state.rows {
            let row_order = &image_order[page_start + row.start_offset
                ..page_start + row.start_offset + row.count];
            let row_images = row_order
                .iter()
                .map(|source_index| &images[*source_index])
                .collect::<Vec<_>>();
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
            source_indices: Some(image_order[page_start..page_start + consumed].to_vec()),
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
        preview_dpi: PREVIEW_DPI,
        source_images,
        edited_image,
        resized_cache: Arc::new(Mutex::new(PrintResizeCache::default())),
        actual_size: false,
        output_dpi: DEFAULT_OUTPUT_DPI,
        paper_dimensions_mm: PrintPaperSize::default().dimensions_mm(),
        skipped,
        _temporary_directory: temporary_directory,
    })
}

/// Render a screen-quality preview only. No 300-DPI pages and no PDF are made
/// until the user actually chooses Print.
fn build_print_layout(
    mut job: PreparedPrintJob,
    settings: PrintLayoutSettings,
    preview_dpi: f32,
) -> Result<PreparedPrintJob, (PreparedPrintJob, String)> {
    match build_print_preview_inner(&mut job, &settings, preview_dpi) {
        Ok(()) => Ok(job),
        Err(error) => Err((job, error)),
    }
}

fn build_print_preview_inner(
    job: &mut PreparedPrintJob,
    settings: &PrintLayoutSettings,
    preview_dpi: f32,
) -> Result<(), String> {
    reset_preview_output(job);
    if job.source_images.is_empty() {
        return Err("there are no decoded images to place on the page.".to_owned());
    }

    let landscape = resolve_page_orientation(
        settings.orientation,
        job.source_images.len() == 1 && automatic_landscape_for_images(&job.source_images),
    );
    let page_plans = build_print_page_plans(&job.source_images, settings, landscape);
    let page_count = page_plans.len();
    let rendered_pages = print_render_pool().install(|| {
        page_plans
            .par_iter()
            .enumerate()
            .map(|(page_index, plan)| {
                let source_indices = plan.source_indices.clone().unwrap_or_else(|| (plan.start..plan.end).collect());
                let images = source_indices
                    .iter()
                    .map(|source_index| &job.source_images[*source_index])
                    .collect::<Vec<_>>();
                let (page_width, page_height) = page_pixel_dimensions_at_dpi(settings, landscape, preview_dpi);
                let (columns, rows) = settings.grid(landscape);
                let page = render_layout_page(
                    &images,
                    &source_indices,
                    settings,
                    page_width,
                    page_height,
                    columns,
                    rows,
                    preview_dpi,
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
    job.preview_dpi = preview_dpi;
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
        job.source_images.len() == 1 && automatic_landscape_for_images(&job.source_images),
    );
    let page_plans = build_print_page_plans(&job.source_images, settings, landscape);
    let page_count = page_plans.len();
    let rendered_pages = print_render_pool().install(|| {
        page_plans
            .par_iter()
            .enumerate()
            .map(|(page_index, plan)| {
                let source_indices = plan.source_indices.clone().unwrap_or_else(|| (plan.start..plan.end).collect());
                let images = source_indices
                    .iter()
                    .map(|source_index| &job.source_images[*source_index])
                    .collect::<Vec<_>>();
                let (page_width, page_height) = page_pixel_dimensions_at_dpi(settings, landscape, settings.output_dpi as f32);
                let (columns, rows) = settings.grid(landscape);
                let page = render_layout_page(
                    &images,
                    &source_indices,
                    settings,
                    page_width,
                    page_height,
                    columns,
                    rows,
                    settings.output_dpi as f32,
                    PrintRenderMode::Final,
                    job.edited_image.as_ref(),
                    None,
                    plan.cells.as_deref(),
                )?;
                let path = job
                    ._temporary_directory
                    .0
                    .join(format!("output-page-{:05}.jpg", page_index + 1));
                save_final_jpeg(&path, &page, settings.jpeg_quality)?;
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
        let landscape = resolve_page_orientation(
            settings.orientation,
            job.source_images.len() == 1 && automatic_landscape_for_images(&job.source_images),
        );
        let paper_dimensions_mm = selected_page_dimensions_mm(settings, landscape);
        if let Err(error) = write_multipage_pdf(&output_page_paths, &job.pdf_path, paper_dimensions_mm) {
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
    job.output_dpi = settings.output_dpi.clamp(72, 1200);
    job.paper_dimensions_mm = selected_page_dimensions_mm(
        settings,
        resolve_page_orientation(
            settings.orientation,
            job.source_images.len() == 1 && automatic_landscape_for_images(&job.source_images),
        ),
    );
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

fn preview_layout_settings_equal(
    left: &PrintLayoutSettings,
    right: &PrintLayoutSettings,
) -> bool {
    let mut left = left.clone();
    let mut right = right.clone();
    // Selecting another photo only changes which placement controls are shown;
    // it does not change the rendered page until an actual placement is edited.
    left.selected_image = 0;
    right.selected_image = 0;
    left == right
}

/// Match the preview raster to the page's full physical display-pixel width.
/// `page_width_points` is an egui logical-point dimension and `paper_width_mm` is physical.
fn preview_dpi_for_displayed_page(
    page_width_points: f32,
    pixels_per_point: f32,
    paper_width_mm: f32,
) -> f32 {
    let physical_width_inches = (paper_width_mm.max(1.0) / 25.4).max(0.01);
    let displayed_physical_pixels = page_width_points.max(1.0) * pixels_per_point.max(0.5);
    (displayed_physical_pixels / physical_width_inches).clamp(8.0, 300.0)
}

fn mm_to_pixels_at_dpi(value: f32, dpi: f32) -> u32 {
    (value.max(0.0) / 25.4 * dpi).round().max(0.0) as u32
}

fn render_layout_page(
    images: &[&PrintSourceImage],
    source_indices: &[usize],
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
        let source = *source;
        let source_index = source_indices.get(local_index).copied().unwrap_or(local_index);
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

        let font_size = settings.caption_size_pt.clamp(5.0, 48.0) * dpi / 72.0;
        let mut labels = Vec::new();
        if settings.show_filenames {
            labels.push(source.label.clone());
        }
        if settings.show_modified_date {
            if let Some(modified) = entry_modified_date_label(&source.entry) {
                labels.push(format!("Modified: {modified}"));
            }
        }
        if settings.show_file_location {
            labels.push(format!("Location: {}", entry_location_label(&source.entry)));
        }
        if !settings.caption.trim().is_empty() {
            labels.push(settings.caption.trim().to_owned());
        }
        let caption_gap = mm_to_pixels_at_dpi(1.5, dpi);
        let caption_height = if labels.is_empty() {
            0
        } else {
            (font_size * 1.35 * labels.len() as f32).ceil() as u32 + caption_gap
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
        // layouts and floating-point to pixel rounding in variable-cell plans.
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
                    + caption_gap as f32
                    + font_size * (line as f32 + 0.95);
                text_items.push((cell_x as f32 + cell_width as f32 * 0.5, baseline, font_size, label));
            }
        }
    }

    if !text_items.is_empty() {
        overlay_print_text(&mut page, &text_items, &settings.caption_font_family)?;
    }
    Ok(page)
}

fn should_rotate_to_fit(
    source: (u32, u32),
    cell: (u32, u32),
    fill_cells_crop: bool,
) -> bool {
    let (source_width, source_height) = source;
    let (cell_width, cell_height) = cell;
    if source_width == 0 || source_height == 0 || cell_width == 0 || cell_height == 0 {
        return false;
    }
    let normal_x = cell_width as f64 / source_width as f64;
    let normal_y = cell_height as f64 / source_height as f64;
    let rotated_x = cell_width as f64 / source_height as f64;
    let rotated_y = cell_height as f64 / source_width as f64;
    if fill_cells_crop {
        // Cover mode should choose the orientation requiring the least
        // enlargement, which preserves the greatest source area.
        rotated_x.max(rotated_y) < normal_x.max(normal_y) * 0.99
    } else {
        // Contain mode chooses the orientation that occupies more of the cell.
        normal_x.min(normal_y).max(0.0).min(1.0)
            < rotated_x.min(rotated_y).max(0.0).min(1.0) * 0.99
    }
}

fn calculate_image_draw_scale(
    physical_dimensions: (u32, u32),
    preview_dimensions: (u32, u32),
    cell_dimensions: (u32, u32),
    dpi: f32,
    output_dpi: f32,
    actual_size: bool,
    placement_scale_percent: f32,
    allow_upscale: bool,
    fill_cells_crop: bool,
    fit_scale_adjustment_percent: f32,
) -> f32 {
    let dpi_scale = dpi / output_dpi.max(1.0);
    let preview_to_source = physical_dimensions.0 as f32 / preview_dimensions.0.max(1) as f32;
    if actual_size {
        return dpi_scale * preview_to_source;
    }

    let cell_width_at_print_dpi = cell_dimensions.0 as f32 / dpi_scale;
    let cell_height_at_print_dpi = cell_dimensions.1 as f32 / dpi_scale;
    let scale_x = cell_width_at_print_dpi / physical_dimensions.0.max(1) as f32;
    let scale_y = cell_height_at_print_dpi / physical_dimensions.1.max(1) as f32;
    let fit_scale = if fill_cells_crop {
        scale_x.max(scale_y)
    } else {
        scale_x.min(scale_y)
    };
    // Cover mode must be allowed to enlarge in order to remove empty cell
    // areas. Contain mode only enlarges when the user explicitly enables it.
    let fit_scale = if allow_upscale || fill_cells_crop {
        fit_scale
    } else {
        fit_scale.min(1.0)
    };
    let fit_adjustment = if allow_upscale && !fill_cells_crop {
        (100.0 + fit_scale_adjustment_percent.clamp(-25.0, 25.0)) / 100.0
    } else {
        1.0
    };
    fit_scale
        * fit_adjustment
        * dpi_scale
        * preview_to_source
        * placement_scale_percent.clamp(25.0, 200.0)
        / 100.0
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

    let dpi_scale = settings.output_dpi as f32 / dpi;
    let cell_at_print_dpi = (
        (cell.width() as f32 * dpi_scale).round().max(1.0) as u32,
        (cell.height() as f32 * dpi_scale).round().max(1.0) as u32,
    );
    let variable_cell_layout = matches!(
        settings.preset,
        PrintLayoutPreset::BestFit | PrintLayoutPreset::MasonryGrid
    );
    let rotate = settings.auto_rotate_images
        && !variable_cell_layout
        && !placement.physical_size_enabled
        && !settings.actual_size
        && should_rotate_to_fit(
            original_dimensions,
            cell_at_print_dpi,
            settings.fill_cells_crop,
        );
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
    let (brightness, contrast) = effective_print_adjustments(settings, placement);
    let grayscale = settings.grayscale || settings.halftone_enabled;
    let halftone_dot_pitch_px = mm_to_pixels_at_dpi(settings.halftone_dot_size_mm, dpi).max(2);
    let custom_physical_size = placement.physical_size_enabled;

    let (draw_width, draw_height) = if custom_physical_size {
        let (width_mm, height_mm) = if rotate {
            (placement.physical_height_mm, placement.physical_width_mm)
        } else {
            (placement.physical_width_mm, placement.physical_height_mm)
        };
        (
            mm_to_pixels_at_dpi(width_mm, dpi).max(1),
            mm_to_pixels_at_dpi(height_mm, dpi).max(1),
        )
    } else {
        let scale = calculate_image_draw_scale(
            physical_dimensions,
            (draw_input_width, draw_input_height),
            cell.dimensions(),
            dpi,
            settings.output_dpi as f32,
            settings.actual_size || placement.physical_size_enabled,
            placement.scale_percent,
            settings.allow_scaling_to_fit,
            settings.fill_cells_crop,
            settings.fit_scale_adjustment_percent,
        );
        if !scale.is_finite() || scale <= 0.0 {
            return Err("the requested image scale is invalid.".to_owned());
        }
        (
            (draw_input_width as f32 * scale).round().max(1.0) as u32,
            (draw_input_height as f32 * scale).round().max(1.0) as u32,
        )
    };
    let needs_resize = draw_width != draw_input_width || draw_height != draw_input_height;
    let needs_effects = brightness != 0 || contrast != 0 || grayscale || settings.halftone_enabled;
    let key = PrintResizeCacheKey {
        source_index,
        width: draw_width,
        height: draw_height,
        rotated: rotate,
        brightness,
        contrast,
        grayscale,
        halftone_enabled: settings.halftone_enabled,
        halftone_dot_pitch_px,
        halftone_contrast: settings.halftone_contrast,
        halftone_pattern: settings.halftone_pattern,
    };
    let resized = if !rotate && !needs_resize && !needs_effects {
        None
    } else {
        let cached = resized_cache
            .and_then(|cache| cache.lock().ok().and_then(|mut cache| cache.get(key)));
        if let Some(cached) = cached {
            Some(cached)
        } else {
            // Construct a rotated source only on a cache miss. The common
            // repeated-preview path reuses the resized and color-adjusted rendition.
            let rotated = rotate.then(|| image::imageops::rotate90(source));
            let draw_input = rotated.as_ref().unwrap_or(source);
            let mut image = if needs_resize {
                resize(draw_input, draw_width, draw_height, FilterType::Lanczos3)
            } else {
                (*draw_input).clone()
            };
            apply_print_image_effects(
                &mut image,
                brightness,
                contrast,
                grayscale,
                settings.halftone_enabled,
                halftone_dot_pitch_px,
                settings.halftone_contrast,
                settings.halftone_pattern,
            );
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

fn effective_print_adjustments(
    settings: &PrintLayoutSettings,
    placement: PrintImagePlacement,
) -> (i16, i16) {
    match settings.adjustment_scope {
        PrintAdjustmentScope::WholeDocument => (settings.brightness, settings.contrast),
        PrintAdjustmentScope::PerPhoto => (placement.brightness, placement.contrast),
    }
}

fn apply_print_image_effects(
    image: &mut RgbImage,
    brightness: i16,
    contrast: i16,
    grayscale: bool,
    halftone_enabled: bool,
    halftone_dot_pitch_px: u32,
    halftone_contrast: u16,
    halftone_pattern: PrintHalftonePattern,
) {
    let brightness_offset = brightness.clamp(-100, 100) as f32 * 2.55;
    let contrast_factor = (1.0 + contrast.clamp(-100, 100) as f32 / 100.0).max(0.0);

    if brightness != 0 || contrast != 0 || grayscale || halftone_enabled {
        for pixel in image.pixels_mut() {
            let mut channels = pixel.0;
            for channel in &mut channels {
                let adjusted = ((*channel as f32 - 127.5) * contrast_factor
                    + 127.5
                    + brightness_offset)
                    .round()
                    .clamp(0.0, 255.0) as u8;
                *channel = adjusted;
            }
            if grayscale || halftone_enabled {
                let luminance = (0.2126 * channels[0] as f32
                    + 0.7152 * channels[1] as f32
                    + 0.0722 * channels[2] as f32)
                    .round()
                    .clamp(0.0, 255.0) as u8;
                channels = [luminance; 3];
            }
            *pixel = image::Rgb(channels);
        }
    }

    if halftone_enabled {
        apply_halftone_pattern(
            image,
            halftone_dot_pitch_px.max(2),
            halftone_contrast,
            halftone_pattern,
        );
    }
}

fn apply_halftone_pattern(
    image: &mut RgbImage,
    pitch: u32,
    contrast: u16,
    pattern: PrintHalftonePattern,
) {
    let (width, height) = image.dimensions();
    if width == 0 || height == 0 {
        return;
    }

    let pitch = pitch.max(2);
    let contrast_factor = contrast.min(200) as f32 / 100.0;
    let half_pitch = pitch as f32 * 0.5;
    // At full ink coverage the round screen should fill the whole cell; the
    // sqrt(2) factor accounts for the square cell's diagonal.
    let max_radius = (pitch as f32 - 1.0) * 0.5 * std::f32::consts::SQRT_2;

    for cell_y in (0..height).step_by(pitch as usize) {
        for cell_x in (0..width).step_by(pitch as usize) {
            let cell_right = (cell_x + pitch).min(width);
            let cell_bottom = (cell_y + pitch).min(height);
            let mut luminance_sum = 0.0_f64;
            let mut sample_count = 0_u64;
            for y in cell_y..cell_bottom {
                for x in cell_x..cell_right {
                    let pixel = image.get_pixel(x, y).0;
                    luminance_sum += 0.2126 * pixel[0] as f64
                        + 0.7152 * pixel[1] as f64
                        + 0.0722 * pixel[2] as f64;
                    sample_count += 1;
                }
            }
            if sample_count == 0 {
                continue;
            }
            let average = (luminance_sum / sample_count as f64) as f32;
            let adjusted_luminance = ((average - 127.5) * contrast_factor + 127.5)
                .clamp(0.0, 255.0);
            let darkness = (1.0 - adjusted_luminance / 255.0).clamp(0.0, 1.0);
            let size_factor = darkness.sqrt();
            let radius = max_radius * size_factor;
            let center_x = cell_x as f32 + half_pitch;
            let center_y = cell_y as f32 + half_pitch;
            // Preserve a tone inside each dot rather than using pure black.
            // Brighter source cells produce smaller, lighter dots; darker cells
            // produce larger, darker dots. This adds continuous gray values to
            // the screen and avoids the harsh binary appearance of the old pass.
            let dot_gray = 255.0 * (1.0 - size_factor).clamp(0.0, 1.0);
            // Scale the antialias band with the halftone pitch. Larger dots get a
            // slightly wider tonal transition, while tiny preview dots retain a
            // narrow edge so neighboring cells do not blur together.
            let edge_softness = (pitch as f32 * 0.14).clamp(0.75, 1.6);

            // Each cell is averaged before any of its pixels are overwritten,
            // so the screen can be drawn in place without a second full-size
            // raster allocation. Smoothstep coverage antialiases every shape.
            for y in cell_y..cell_bottom {
                for x in cell_x..cell_right {
                    let dx = (x as f32 + 0.5 - center_x).abs();
                    let dy = (y as f32 + 0.5 - center_y).abs();
                    let distance = match pattern {
                        PrintHalftonePattern::Round => (dx * dx + dy * dy).sqrt(),
                        PrintHalftonePattern::Square => dx.max(dy),
                        PrintHalftonePattern::Diamond => (dx + dy) * std::f32::consts::FRAC_1_SQRT_2,
                        PrintHalftonePattern::Line => dy,
                    };
                    let coverage = if darkness <= 0.001 {
                        0.0
                    } else {
                        let edge = ((radius + edge_softness - distance)
                            / (2.0 * edge_softness))
                            .clamp(0.0, 1.0);
                        edge * edge * (3.0 - 2.0 * edge)
                    };
                    let value = (255.0 - coverage * (255.0 - dot_gray))
                        .round()
                        .clamp(0.0, 255.0) as u8;
                    image.put_pixel(x, y, image::Rgb([value, value, value]));
                }
            }
        }
    }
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

fn save_final_jpeg(path: &Path, image: &RgbImage, quality: u8) -> Result<(), String> {
    let file = fs::File::create(path)
        .map_err(|error| format!("could not create print page {}: {error}", path.display()))?;
    JpegEncoder::new_with_quality(file, quality.clamp(1, 100))
        .write_image(
            image.as_raw(),
            image.width(),
            image.height(),
            ExtendedColorType::Rgb8,
        )
        .map_err(|error| format!("could not encode print page {}: {error}", path.display()))
}

fn overlay_print_text(
    page: &mut RgbImage,
    items: &[(f32, f32, f32, String)],
    font_family: &str,
) -> Result<(), String> {
    let width = page.width();
    let height = page.height();
    let mut svg = format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{width}\" height=\"{height}\" viewBox=\"0 0 {width} {height}\">"
    );
    for (x, y, size, text) in items {
        svg.push_str(&format!(
            "<text x=\"{x:.2}\" y=\"{y:.2}\" font-family=\"{}\" font-size=\"{size:.2}\" text-anchor=\"middle\" fill=\"#202020\">{}</text>",
            escape_xml_text(font_family),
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

fn entry_modified_date_label(entry: &ImageEntry) -> Option<String> {
    let path = match entry {
        ImageEntry::File(path) => path,
        ImageEntry::Zip(item) => &item.archive_path,
        ImageEntry::S7z(item) => &item.archive_path,
        ImageEntry::Rar(item) => &item.archive_path,
    };
    let modified = fs::metadata(path).ok()?.modified().ok()?;
    Some(chrono::DateTime::<chrono::Local>::from(modified).format("%Y-%m-%d %H:%M").to_string())
}

fn entry_location_label(entry: &ImageEntry) -> String {
    match entry {
        ImageEntry::File(path) => path.display().to_string(),
        ImageEntry::Zip(item) => format!("{}::{}", item.archive_path.display(), item.name),
        ImageEntry::S7z(item) => format!("{}::{}", item.archive_path.display(), item.name),
        ImageEntry::Rar(item) => format!("{}::{}", item.archive_path.display(), item.name),
    }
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
fn write_multipage_pdf(
    page_paths: &[PathBuf],
    output: &Path,
    paper_dimensions_mm: (f32, f32),
) -> Result<(), String> {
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
        let (width, height) = image::image_dimensions(page_path)
            .map_err(|error| format!("could not inspect print page {}: {error}", page_path.display()))?;
        if width == 0 || height == 0 {
            return Err(format!("temporary print page {} is empty.", page_path.display()));
        }
        let jpeg_bytes = fs::read(page_path)
            .map_err(|error| format!("could not read print page {}: {error}", page_path.display()))?;

        let page_id = 3 + index * 3;
        let image_id = page_id + 1;
        let content_id = page_id + 2;
        let page_width = f64::from(paper_dimensions_mm.0) * 72.0 / 25.4;
        let page_height = f64::from(paper_dimensions_mm.1) * 72.0 / 25.4;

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
            "<< /Type /XObject /Subtype /Image /Width {width} /Height {height} /ColorSpace /DeviceRGB /BitsPerComponent 8 /Filter /DCTDecode /Length {} >>\nstream\n",
            jpeg_bytes.len()
        )
        .map_err(|error| format!("could not write a print image stream: {error}"))?;
        pdf.write_all(&jpeg_bytes)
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
    fn multiple_images_force_portrait_instead_of_automatic_orientation() {
        let mut settings = PrintLayoutSettings::default();
        settings.orientation = PrintOrientation::Automatic;
        normalize_orientation_for_image_count(&mut settings, 2);
        assert_eq!(settings.orientation, PrintOrientation::Portrait);

        settings.orientation = PrintOrientation::Automatic;
        normalize_orientation_for_image_count(&mut settings, 1);
        assert_eq!(settings.orientation, PrintOrientation::Automatic);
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
    fn selected_paper_dimensions_are_used_for_output_rasters() {
        let mut settings = PrintLayoutSettings::default();
        assert_eq!(page_pixel_dimensions_at_dpi(&settings, false, 300.0), (2480, 3508));
        assert_eq!(page_pixel_dimensions_at_dpi(&settings, true, 300.0), (3508, 2480));
        assert_eq!(page_pixel_dimensions_at_dpi(&settings, false, 150.0), (1240, 1754));

        settings.paper_size.kind = PrintPaperKind::Letter;
        assert_eq!(page_pixel_dimensions_at_dpi(&settings, false, 300.0), (2550, 3300));

        settings.paper_size = PrintPaperSize {
            kind: PrintPaperKind::Custom,
            custom_width: 8.5,
            custom_height: 11.0,
            unit: CustomPaperUnit::Inches,
        };
        assert_eq!(page_pixel_dimensions_at_dpi(&settings, false, 300.0), (2550, 3300));
    }

    #[test]
    fn paper_size_is_the_only_implicit_persistent_print_setting() {
        let test_directory = std::env::temp_dir()
            .join(format!("jpeg-viewer-print-prefs-test-{}", std::process::id()));
        fs::create_dir_all(&test_directory).expect("test directory should be creatable");
        let settings_path = test_directory.join("settings.ini");
        let preferences_path = print_preferences_path(&settings_path);
        let _ = fs::remove_file(&preferences_path);

        let paper_size = PrintPaperSize {
            kind: PrintPaperKind::Photo5x7,
            ..PrintPaperSize::default()
        };
        save_last_used_paper_size(&settings_path, paper_size)
            .expect("last-used paper size should be saved");
        let preferences = load_print_preferences(&settings_path);
        assert_eq!(preferences.last_paper_size, paper_size);
        assert!(preferences.presets.is_empty());

        let preset = PrintSettingsPreset {
            name: "Custom preset".to_owned(),
            settings: PrintLayoutSettings::default(),
        };
        save_print_presets(&settings_path, vec![preset.clone()])
            .expect("explicit print presets should be saved");
        save_last_used_paper_size(&settings_path, PrintPaperSize::default())
            .expect("the last paper size should be independently updated");
        let preferences = load_print_preferences(&settings_path);
        assert_eq!(preferences.last_paper_size, PrintPaperSize::default());
        assert_eq!(preferences.presets.len(), 1);
        assert_eq!(preferences.presets[0].name, preset.name);

        let _ = fs::remove_dir_all(test_directory);
    }

    #[test]
    fn loaded_print_presets_are_clamped_to_supported_ranges() {
        let mut settings = PrintLayoutSettings::default();
        settings.output_dpi = 10_000;
        settings.jpeg_quality = 0;
        settings.halftone_dot_size_mm = 0.0;
        settings.halftone_contrast = 500;
        settings.brightness = 200;
        settings.contrast = -200;
        settings.margin_left_mm = -10.0;
        settings.caption_size_pt = 100.0;
        settings.paper_size.kind = PrintPaperKind::Custom;
        settings.paper_size.custom_width = 0.1;
        settings.paper_size.custom_height = 5000.0;
        settings.image_placements = vec![PrintImagePlacement {
            scale_percent: 500.0,
            position_x: -10.0,
            position_y: 120.0,
            ..PrintImagePlacement::default()
        }];

        sanitize_print_layout_settings(&mut settings);
        assert_eq!(settings.output_dpi, 1200);
        assert_eq!(settings.jpeg_quality, 1);
        assert_eq!(settings.halftone_dot_size_mm, 0.1);
        assert_eq!(settings.halftone_contrast, 200);
        assert_eq!(settings.brightness, 100);
        assert_eq!(settings.contrast, -100);
        assert_eq!(settings.margin_left_mm, 0.0);
        assert_eq!(settings.caption_size_pt, 48.0);
        assert_eq!(settings.paper_size.custom_width, 25.0);
        assert_eq!(settings.paper_size.custom_height, 1000.0);
        assert_eq!(settings.image_placements[0].scale_percent, 200.0);
        assert_eq!(settings.image_placements[0].position_x, 0.0);
        assert_eq!(settings.image_placements[0].position_y, 100.0);
    }

    #[test]
    fn new_print_settings_default_to_300_dpi_and_jpeg_quality_92() {
        let settings = PrintLayoutSettings::default();
        assert_eq!(settings.output_dpi, 300);
        assert_eq!(settings.jpeg_quality, 92);
    }

    #[test]
    fn print_presets_round_trip_without_per_image_placement_state() {
        let mut settings = PrintLayoutSettings::default();
        settings.output_dpi = 600;
        settings.jpeg_quality = 92;
        settings.grayscale = true;
        settings.halftone_enabled = true;
        settings.halftone_dot_size_mm = 0.9;
        settings.halftone_contrast = 125;
        settings.halftone_pattern = PrintHalftonePattern::Diamond;
        settings.adjustment_scope = PrintAdjustmentScope::PerPhoto;
        settings.brightness = 12;
        settings.contrast = -8;
        settings.show_file_location = true;
        let mut preset_settings = settings.clone();
        preset_settings.image_placements = vec![PrintImagePlacement::default()];
        preset_settings.selected_image = 3;
        let preset = PrintSettingsPreset {
            name: "A4 Portrait 1".to_owned(),
            settings: preset_settings,
        };
        let encoded = serde_json::to_vec(&preset).expect("preset should serialize");
        let decoded: PrintSettingsPreset = serde_json::from_slice(&encoded).expect("preset should deserialize");
        assert_eq!(decoded.name, "A4 Portrait 1");
        assert_eq!(decoded.settings.output_dpi, 600);
        assert_eq!(decoded.settings.jpeg_quality, 92);
        assert!(decoded.settings.grayscale);
        assert!(decoded.settings.halftone_enabled);
        assert_eq!(decoded.settings.halftone_dot_size_mm, 0.9);
        assert_eq!(decoded.settings.halftone_contrast, 125);
        assert_eq!(decoded.settings.halftone_pattern, PrintHalftonePattern::Diamond);
        assert_eq!(decoded.settings.adjustment_scope, PrintAdjustmentScope::PerPhoto);
        assert_eq!(decoded.settings.brightness, 12);
        assert_eq!(decoded.settings.contrast, -8);
        assert!(decoded.settings.show_file_location);
        assert!(decoded.settings.image_placements.is_empty());
        assert_eq!(decoded.settings.selected_image, 0);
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
    fn masonry_columns_pack_every_image_inside_the_page() {
        let images = (0..24)
            .map(|index| {
                if index % 3 == 0 {
                    synthetic_print_source(1600, 900, index)
                } else {
                    synthetic_print_source(900, 1400, index)
                }
            })
            .collect::<Vec<_>>();
        let mut settings = PrintLayoutSettings::default();
        settings.preset = PrintLayoutPreset::MasonryGrid;
        settings.masonry_axis = PrintMasonryAxis::Columns;
        settings.masonry_count = 3;

        let plans = build_print_page_plans(&images, &settings, false);
        let ordered = plans
            .iter()
            .flat_map(|plan| plan.source_indices.as_ref().expect("masonry pages use source indices"))
            .copied()
            .collect::<Vec<_>>();
        assert_eq!(ordered, (0..images.len()).collect::<Vec<_>>());
        assert!(plans.iter().all(|plan| plan.cells.as_ref().unwrap().len() == plan.end - plan.start));
        let first_page_x = plans[0]
            .cells
            .as_ref()
            .unwrap()
            .iter()
            .map(|cell| (cell.x_mm * 100.0).round() as i32)
            .collect::<std::collections::BTreeSet<_>>();
        assert_eq!(first_page_x.len(), 3, "fixed-column masonry should use all requested columns");
        for plan in plans {
            for cell in plan.cells.unwrap() {
                assert!(cell.x_mm >= 0.0 && cell.y_mm >= 0.0);
                assert!(cell.x_mm + cell.width_mm <= 190.1);
                assert!(cell.y_mm + cell.height_mm <= 277.1);
            }
        }
    }

    #[test]
    fn masonry_rows_pack_every_image_inside_the_page() {
        let images = (0..24)
            .map(|index| {
                if index % 2 == 0 {
                    synthetic_print_source(1800, 900, index)
                } else {
                    synthetic_print_source(800, 1300, index)
                }
            })
            .collect::<Vec<_>>();
        let mut settings = PrintLayoutSettings::default();
        settings.preset = PrintLayoutPreset::MasonryGrid;
        settings.masonry_axis = PrintMasonryAxis::Rows;
        settings.masonry_count = 2;

        let plans = build_print_page_plans(&images, &settings, false);
        let ordered = plans
            .iter()
            .flat_map(|plan| plan.source_indices.as_ref().expect("masonry pages use source indices"))
            .copied()
            .collect::<Vec<_>>();
        assert_eq!(ordered, (0..images.len()).collect::<Vec<_>>());
        for plan in plans {
            for cell in plan.cells.unwrap() {
                assert!(cell.x_mm >= 0.0 && cell.y_mm >= 0.0);
                assert!(cell.x_mm + cell.width_mm <= 190.1);
                assert!(cell.y_mm + cell.height_mm <= 277.1);
            }
        }
    }

    #[test]
    fn masonry_fixed_rows_uses_the_requested_number_of_rows() {
        let images = (0..12)
            .map(|index| synthetic_print_source(800, 1300, index))
            .collect::<Vec<_>>();
        let mut settings = PrintLayoutSettings::default();
        settings.preset = PrintLayoutPreset::MasonryGrid;
        settings.masonry_axis = PrintMasonryAxis::Rows;
        settings.masonry_count = 2;

        let plans = build_print_page_plans(&images, &settings, false);
        let first_page_y = plans[0]
            .cells
            .as_ref()
            .unwrap()
            .iter()
            .map(|cell| (cell.y_mm * 100.0).round() as i32)
            .collect::<std::collections::BTreeSet<_>>();
        assert_eq!(first_page_y.len(), 2, "fixed-row masonry should use both requested rows");
    }

    #[test]
    fn old_best_fit_scaling_fields_are_accepted_when_loading_settings() {
        let settings: PrintLayoutSettings = serde_json::from_str(
            r#"{"best_fit_allow_scaling":true,"best_fit_scale_adjustment_percent":12.5}"#,
        )
        .expect("settings written by previous versions should still load");
        assert!(settings.allow_scaling_to_fit);
        assert_eq!(settings.fit_scale_adjustment_percent, 12.5);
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
        assert_eq!(plans[0].source_indices.as_ref().map(Vec::len), Some(2));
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
            assert_eq!(plan.source_indices.as_ref().map(Vec::len), Some(plan.end - plan.start));
            for cell in cells {
                assert!(cell.x_mm >= 0.0 && cell.y_mm >= 0.0);
                assert!(cell.x_mm + cell.width_mm <= 190.1);
                assert!(cell.y_mm + cell.height_mm <= 277.1);
            }
        }
    }

    #[test]
    fn auto_rotation_only_rotates_when_it_improves_fit() {
        assert!(should_rotate_to_fit((1600, 900), (500, 700), false));
        assert!(!should_rotate_to_fit((900, 1600), (500, 700), false));
        assert!(!should_rotate_to_fit((1000, 1000), (500, 700), false));
        assert!(!should_rotate_to_fit((400, 300), (2_480, 3_508), false));
        assert!(should_rotate_to_fit((1600, 900), (500, 700), true));
        assert!(!should_rotate_to_fit((900, 1600), (500, 700), true));
    }

    #[test]
    fn preview_and_final_image_fit_scales_match_at_their_respective_dpi() {
        let small_preview = calculate_image_draw_scale(
            (400, 300),
            (400, 300),
            (198, 281),
            PREVIEW_DPI,
            DEFAULT_OUTPUT_DPI as f32,
            false,
            100.0,
            false,
            false,
            0.0,
        );
        let small_final = calculate_image_draw_scale(
            (400, 300),
            (400, 300),
            (2_475, 3_512),
            DEFAULT_OUTPUT_DPI as f32,
            DEFAULT_OUTPUT_DPI as f32,
            false,
            100.0,
            false,
            false,
            0.0,
        );
        assert!((400.0 * small_preview * 12.5 - 400.0 * small_final).abs() < 0.1);
        assert!((300.0 * small_preview * 12.5 - 300.0 * small_final).abs() < 0.1);

        let large_preview = calculate_image_draw_scale(
            (4_000, 3_000),
            (640, 480),
            (198, 281),
            PREVIEW_DPI,
            DEFAULT_OUTPUT_DPI as f32,
            false,
            100.0,
            false,
            false,
            0.0,
        );
        let large_final = calculate_image_draw_scale(
            (4_000, 3_000),
            (4_000, 3_000),
            (2_475, 3_512),
            DEFAULT_OUTPUT_DPI as f32,
            DEFAULT_OUTPUT_DPI as f32,
            false,
            100.0,
            false,
            false,
            0.0,
        );
        assert!((640.0 * large_preview * 12.5 - 4_000.0 * large_final).abs() < 0.1);
        assert!((480.0 * large_preview * 12.5 - 3_000.0 * large_final).abs() < 0.1);
    }

    #[test]
    fn allow_scaling_can_enlarge_small_images_and_adjust_scale_in_both_directions() {
        let fit_without_upscale = calculate_image_draw_scale(
            (400, 300), (400, 300), (800, 600), DEFAULT_OUTPUT_DPI as f32, DEFAULT_OUTPUT_DPI as f32, false, 100.0, false, false, 0.0,
        );
        let fit_with_upscale = calculate_image_draw_scale(
            (400, 300), (400, 300), (800, 600), DEFAULT_OUTPUT_DPI as f32, DEFAULT_OUTPUT_DPI as f32, false, 100.0, true, false, 0.0,
        );
        let smaller = calculate_image_draw_scale(
            (400, 300), (400, 300), (800, 600), DEFAULT_OUTPUT_DPI as f32, DEFAULT_OUTPUT_DPI as f32, false, 100.0, true, false, -20.0,
        );
        let larger = calculate_image_draw_scale(
            (400, 300), (400, 300), (800, 600), DEFAULT_OUTPUT_DPI as f32, DEFAULT_OUTPUT_DPI as f32, false, 100.0, true, false, 20.0,
        );
        assert!((fit_without_upscale - 1.0).abs() < 0.001);
        assert!((fit_with_upscale - 2.0).abs() < 0.001);
        assert!(smaller < fit_with_upscale);
        assert!(larger > fit_with_upscale);
    }

    #[test]
    fn allow_scaling_to_fit_applies_to_every_page_layout() {
        let source = RgbImage::from_pixel(10, 10, image::Rgb([240, 20, 20]));
        let presets = [
            PrintLayoutPreset::OnePerPage,
            PrintLayoutPreset::TwoPerPage,
            PrintLayoutPreset::FourPerPage,
            PrintLayoutPreset::ContactSheet,
            PrintLayoutPreset::Custom,
            PrintLayoutPreset::BestFit,
            PrintLayoutPreset::MasonryGrid,
        ];

        for preset in presets {
            let mut settings = PrintLayoutSettings::default();
            settings.preset = preset;
            settings.allow_scaling_to_fit = true;
            let mut fitted = RgbImage::from_pixel(100, 80, image::Rgb([255, 255, 255]));
            draw_source_in_cell(
                &mut fitted,
                &source,
                (10, 10),
                &settings,
                PrintImagePlacement::default(),
                DEFAULT_OUTPUT_DPI as f32,
                0,
                None,
            )
            .expect("upscaling should work for every page layout");
            assert_eq!(*fitted.get_pixel(15, 10), image::Rgb([240, 20, 20]), "preset: {preset:?}");

            settings.allow_scaling_to_fit = false;
            let mut native_size = RgbImage::from_pixel(100, 80, image::Rgb([255, 255, 255]));
            draw_source_in_cell(
                &mut native_size,
                &source,
                (10, 10),
                &settings,
                PrintImagePlacement::default(),
                DEFAULT_OUTPUT_DPI as f32,
                0,
                None,
            )
            .expect("disabled upscaling should retain native image size");
            assert_eq!(*native_size.get_pixel(15, 10), image::Rgb([255, 255, 255]), "preset: {preset:?}");
            assert_eq!(*native_size.get_pixel(45, 35), image::Rgb([240, 20, 20]), "preset: {preset:?}");
        }
    }

    #[test]
    fn fill_cells_crop_uses_cover_scale_and_clips_overflow() {
        let contain = calculate_image_draw_scale(
            (400, 800), (400, 800), (800, 400),
            DEFAULT_OUTPUT_DPI as f32, DEFAULT_OUTPUT_DPI as f32,
            false, 100.0, false, false, 0.0,
        );
        let cover = calculate_image_draw_scale(
            (400, 800), (400, 800), (800, 400),
            DEFAULT_OUTPUT_DPI as f32, DEFAULT_OUTPUT_DPI as f32,
            false, 100.0, false, true, 0.0,
        );
        assert!((contain - 0.5).abs() < 0.001);
        assert!((cover - 2.0).abs() < 0.001);
        let cover_with_contain_adjustment_enabled = calculate_image_draw_scale(
            (400, 800), (400, 800), (800, 400),
            DEFAULT_OUTPUT_DPI as f32, DEFAULT_OUTPUT_DPI as f32,
            false, 100.0, true, true, -25.0,
        );
        assert!((cover_with_contain_adjustment_enabled - cover).abs() < 0.001);

        let source = RgbImage::from_pixel(2, 4, image::Rgb([240, 20, 20]));
        let mut cell = RgbImage::from_pixel(8, 4, image::Rgb([255, 255, 255]));
        let mut settings = PrintLayoutSettings::default();
        settings.preset = PrintLayoutPreset::FourPerPage;
        settings.fill_cells_crop = true;
        draw_source_in_cell(
            &mut cell,
            &source,
            (2, 4),
            &settings,
            PrintImagePlacement::default(),
            DEFAULT_OUTPUT_DPI as f32,
            0,
            None,
        )
        .expect("cover fit should clip overflow to the cell");
        assert!(cell.pixels().all(|pixel| *pixel == image::Rgb([240, 20, 20])));
    }

    #[test]
    fn best_fit_keeps_original_order_when_reordering_is_disabled() {
        let images = vec![
            synthetic_print_source(800, 1200, 0),
            synthetic_print_source(1800, 900, 1),
            synthetic_print_source(700, 1000, 2),
            synthetic_print_source(1600, 900, 3),
        ];
        let mut settings = PrintLayoutSettings::default();
        settings.preset = PrintLayoutPreset::BestFit;
        settings.orientation = PrintOrientation::Portrait;

        let plans = build_print_page_plans(&images, &settings, false);
        let order = plans
            .iter()
            .flat_map(|plan| {
                plan.source_indices
                    .clone()
                    .unwrap_or_else(|| (plan.start..plan.end).collect())
            })
            .collect::<Vec<_>>();
        assert_eq!(order, vec![0, 1, 2, 3]);
    }

    #[test]
    fn preview_settings_ignore_only_the_selected_photo_control() {
        let mut original = PrintLayoutSettings::default();
        original.image_placements = vec![PrintImagePlacement::default(); 2];
        let mut selected_another_photo = original.clone();
        selected_another_photo.selected_image = 1;
        assert!(preview_layout_settings_equal(&original, &selected_another_photo));

        selected_another_photo.image_placements[1].position_x = 65.0;
        assert!(!preview_layout_settings_equal(&original, &selected_another_photo));
    }

    #[test]
    fn best_fit_reordering_is_stable_and_preserves_every_source() {
        let images = vec![
            synthetic_print_source(800, 1200, 0),
            synthetic_print_source(1800, 900, 1),
            synthetic_print_source(700, 1000, 2),
            synthetic_print_source(1600, 900, 3),
        ];
        let mut settings = PrintLayoutSettings::default();
        settings.preset = PrintLayoutPreset::BestFit;
        settings.orientation = PrintOrientation::Portrait;
        settings.best_fit_reorder_images = true;

        let plans = build_print_page_plans(&images, &settings, false);
        let reordered = plans
            .iter()
            .flat_map(|plan| {
                plan.source_indices
                    .clone()
                    .unwrap_or_else(|| (plan.start..plan.end).collect())
            })
            .collect::<Vec<_>>();
        let mut sorted = reordered.clone();
        sorted.sort_unstable();
        assert_eq!(sorted, vec![0, 1, 2, 3]);
        assert!(reordered.iter().take(2).all(|index| *index == 1 || *index == 3));

        let second = build_print_page_plans(&images, &settings, false)
            .into_iter()
            .flat_map(|plan| {
                plan.source_indices
                    .unwrap_or_else(|| (plan.start..plan.end).collect())
            })
            .collect::<Vec<_>>();
        assert_eq!(reordered, second);
    }

    #[test]
    fn preview_dpi_tracks_all_displayed_physical_page_pixels() {
        let a4_width_inches = 210.0 / 25.4;
        let portrait = preview_dpi_for_displayed_page(400.0, 1.0, 210.0);
        let high_dpi = preview_dpi_for_displayed_page(400.0, 2.0, 210.0);
        let landscape = preview_dpi_for_displayed_page(600.0, 1.0, 297.0);
        assert!((portrait - (400.0 / a4_width_inches)).abs() < 0.01);
        assert!((high_dpi - portrait * 2.0).abs() < 0.01);
        assert!((landscape - (600.0 / (297.0 / 25.4))).abs() < 0.01);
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
        let key = PrintResizeCacheKey {
            source_index: 0,
            width: 10,
            height: 10,
            rotated: false,
            brightness: 0,
            contrast: 0,
            grayscale: false,
            halftone_enabled: false,
            halftone_dot_pitch_px: 2,
            halftone_contrast: 100,
            halftone_pattern: PrintHalftonePattern::Round,
        };
        cache.insert(
            key,
            RgbImage::from_pixel(10, 10, image::Rgb([1, 2, 3])),
        );
        assert_eq!(cache.bytes, 300);

        cache.insert(
            key,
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
            ..PrintImagePlacement::default()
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
            ..PrintImagePlacement::default()
        };

        draw_source_in_cell(&mut cell, &source, (10, 10), &settings, placement, DEFAULT_OUTPUT_DPI as f32, 0, None)
            .expect("an image should be composited into the print cell");
        assert_eq!(*cell.get_pixel(5, 5), image::Rgb([255, 0, 0]));
        assert_eq!(*cell.get_pixel(14, 14), image::Rgb([255, 0, 0]));
        assert_eq!(*cell.get_pixel(15, 15), image::Rgb([255, 255, 255]));
    }

    #[test]
    fn per_photo_dimension_units_convert_to_canonical_millimeters() {
        assert!((PrintDimensionUnit::Inches.to_mm(2.0) - 50.8).abs() < 0.001);
        assert!((PrintDimensionUnit::Inches.from_mm(50.8) - 2.0).abs() < 0.001);
        assert_eq!(PrintDimensionUnit::Millimeters.to_mm(25.0), 25.0);
    }

    #[test]
    fn grayscale_converts_color_pixels_to_equal_channels() {
        let mut image = RgbImage::from_pixel(1, 1, image::Rgb([255, 0, 0]));
        apply_print_image_effects(
            &mut image,
            0,
            0,
            true,
            false,
            3,
            100,
            PrintHalftonePattern::Round,
        );
        let pixel = image.get_pixel(0, 0).0;
        assert_eq!(pixel[0], pixel[1]);
        assert_eq!(pixel[1], pixel[2]);
    }

    #[test]
    fn brightness_and_contrast_adjust_photo_pixels_before_grayscale() {
        let mut brighter = RgbImage::from_pixel(1, 1, image::Rgb([100, 100, 100]));
        apply_print_image_effects(
            &mut brighter,
            20,
            0,
            false,
            false,
            2,
            100,
            PrintHalftonePattern::Round,
        );
        assert_eq!(*brighter.get_pixel(0, 0), image::Rgb([151, 151, 151]));

        let mut higher_contrast = RgbImage::from_pixel(1, 1, image::Rgb([100, 100, 100]));
        apply_print_image_effects(
            &mut higher_contrast,
            0,
            100,
            false,
            false,
            2,
            100,
            PrintHalftonePattern::Round,
        );
        assert_eq!(*higher_contrast.get_pixel(0, 0), image::Rgb([73, 73, 73]));
    }

    #[test]
    fn halftone_forces_grayscale_and_supports_distinct_patterns() {
        let source = RgbImage::from_pixel(24, 24, image::Rgb([32, 96, 180]));
        let mut round = source.clone();
        let mut square = source.clone();
        apply_print_image_effects(
            &mut round, 0, 0, false, true, 8, 100, PrintHalftonePattern::Round,
        );
        apply_print_image_effects(
            &mut square, 0, 0, false, true, 8, 100, PrintHalftonePattern::Square,
        );
        assert_ne!(round.as_raw(), square.as_raw());
        assert!(round.pixels().all(|pixel| pixel[0] == pixel[1] && pixel[1] == pixel[2]));
        assert!(round.pixels().any(|pixel| pixel[0] > 0 && pixel[0] < 255));
        assert!(round.pixels().any(|pixel| pixel[0] == 255));
        let tone_levels = round
            .pixels()
            .map(|pixel| pixel[0])
            .collect::<std::collections::BTreeSet<_>>();
        assert!(tone_levels.len() > 3, "halftone should retain intermediate gray values and antialiased edges");
    }

    #[test]
    fn custom_per_photo_size_uses_physical_dimensions_and_bypasses_fit_scale() {
        let mut cell = RgbImage::from_pixel(200, 200, image::Rgb([255, 255, 255]));
        let source = RgbImage::from_pixel(10, 10, image::Rgb([255, 0, 0]));
        let mut settings = PrintLayoutSettings::default();
        settings.output_dpi = 100;
        let placement = PrintImagePlacement {
            physical_size_enabled: true,
            physical_width_mm: 25.4,
            physical_height_mm: 12.7,
            physical_size_initialized: true,
            lock_physical_aspect_ratio: false,
            scale_percent: 200.0,
            ..PrintImagePlacement::default()
        };
        draw_source_in_cell(
            &mut cell, &source, (10, 10), &settings, placement, 100.0, 0, None,
        ).expect("custom physical size should render");
        // 1 inch at 100 DPI by 0.5 inch at 100 DPI, centered in a larger cell.
        assert_eq!(*cell.get_pixel(50, 75), image::Rgb([255, 0, 0]));
        assert_eq!(*cell.get_pixel(149, 124), image::Rgb([255, 0, 0]));
        assert_eq!(*cell.get_pixel(150, 125), image::Rgb([255, 255, 255]));
    }

    #[test]
    fn per_photo_adjustments_do_not_change_other_photos() {
        let mut settings = PrintLayoutSettings::default();
        settings.adjustment_scope = PrintAdjustmentScope::PerPhoto;
        settings.brightness = 75;
        let first = PrintImagePlacement { brightness: -40, ..PrintImagePlacement::default() };
        let second = PrintImagePlacement { brightness: 30, ..PrintImagePlacement::default() };
        assert_ne!(first.brightness, second.brightness);
        assert_eq!(settings.adjustment_scope, PrintAdjustmentScope::PerPhoto);
        assert_eq!(effective_print_adjustments(&settings, first), (-40, 0));
        assert_eq!(effective_print_adjustments(&settings, second), (30, 0));
        settings.adjustment_scope = PrintAdjustmentScope::WholeDocument;
        assert_eq!(effective_print_adjustments(&settings, first), (75, 0));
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
                print_page(dc, &image, job.actual_size, job.output_dpi)?;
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

    fn print_page(dc: Handle, image: &RgbImage, actual_size: bool, output_dpi: u32) -> Result<(), String> {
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
        let source_dpi = f64::from(output_dpi.clamp(72, 1200));
        let natural_width = f64::from(width) * f64::from(dpi_x) / source_dpi;
        let natural_height = f64::from(height) * f64::from(dpi_y) / source_dpi;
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
