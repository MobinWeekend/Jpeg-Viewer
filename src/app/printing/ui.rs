use super::*;
use crate::app::workspace::WorkspaceTabKind;

const MAX_PRINT_PREVIEW_UPDATES: usize = 6;
const PRINT_PREVIEW_UPDATE_LIMIT_ERROR: &str =
    "The preview exceeded 6 updates without stabilizing.";

/// Reserve one preview refresh. The initial render is not counted, and the
/// caller reserves only when a worker is actually launched.
pub(super) fn reserve_print_preview_update(update_count: &mut usize) -> bool {
    if *update_count >= MAX_PRINT_PREVIEW_UPDATES {
        return false;
    }
    *update_count += 1;
    true
}

pub(super) fn reset_print_preview_update_safeguard(
    update_count: &mut usize,
    limit_reached: &mut bool,
) {
    *update_count = 0;
    *limit_reached = false;
}

/// Keep the known source count while a preview worker temporarily owns the job.
/// The placements array is retained specifically to preserve per-photo state.
pub(super) fn resolve_print_image_count(
    active_job_image_count: Option<usize>,
    current_placement_count: usize,
    preview_placement_count: usize,
) -> usize {
    active_job_image_count.unwrap_or_else(|| current_placement_count.max(preview_placement_count))
}

impl ViewerApp {
    /// Queue the current image for printing. Source previews are prepared at a
    /// bounded resolution; full-resolution decoding is deferred until Print.
    pub(crate) fn print_current_image(&mut self, ctx: &egui::Context) {
        match self.workspace.active_kind() {
            WorkspaceTabKind::Masonry => {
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
                    self.queue_status =
                        Some("Select one or more images in Masonry to print.".to_owned());
                } else {
                    self.print_entries(entries, ctx);
                }
                return;
            }
            WorkspaceTabKind::Viewer | WorkspaceTabKind::Image => {}
            WorkspaceTabKind::Compare | WorkspaceTabKind::Welcome | WorkspaceTabKind::Map => {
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
            session.dirty.then(|| {
                (
                    session.source_path.clone(),
                    Arc::new(session.materialized_image()),
                )
            })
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
        self.print_layout_settings.dimension_unit = match preferences.last_paper_size.unit {
            CustomPaperUnit::Millimeters => PrintDimensionUnit::Millimeters,
            CustomPaperUnit::Inches => PrintDimensionUnit::Inches,
        };
        synchronize_print_dimension_units(&mut self.print_layout_settings);
        normalize_orientation_for_image_count(&mut self.print_layout_settings, requested_count);
        self.print_layout_job = None;
        self.print_preview_job = None;
        self.print_preview_settings = None;
        self.print_preview_refresh_deadline = None;
        reset_print_preview_update_safeguard(
            &mut self.print_preview_update_count,
            &mut self.print_preview_update_limit_reached,
        );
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
        let completed_print =
            self.printing_result_receiver
                .as_ref()
                .and_then(|receiver| match receiver.try_recv() {
                    Ok(result) => Some(result),
                    Err(mpsc::TryRecvError::Empty) => None,
                    Err(mpsc::TryRecvError::Disconnected) => Some(Err(
                        "The system print request stopped unexpectedly.".to_owned(),
                    )),
                });
        if let Some(result) = completed_print {
            self.printing_result_receiver = None;
            self.set_print_result_status(result);
        }

        let completed_final =
            self.print_final_receiver
                .as_ref()
                .and_then(|receiver| match receiver.try_recv() {
                    Ok(result) => Some(Some(result)),
                    Err(mpsc::TryRecvError::Empty) => None,
                    Err(mpsc::TryRecvError::Disconnected) => Some(None),
                });
        if let Some(result) = completed_final {
            self.print_final_receiver = None;
            let pdf_export_path = self.print_pdf_export_path.take();
            if self.print_window_open {
                if let Some(path) = pdf_export_path {
                    match result {
                        Some(Ok(job)) => {
                            self.print_preview_job = Some(job);
                            self.print_preview_texture = None;
                            self.queue_status =
                                Some(format!("Saved print layout as PDF: {}", path.display()));
                        }
                        Some(Err((job, error))) => {
                            self.print_preview_job = Some(job);
                            self.queue_status =
                                Some(format!("Could not save print layout as PDF: {error}"));
                        }
                        None => {
                            self.queue_status =
                                Some("The PDF export worker stopped unexpectedly.".to_owned());
                        }
                    }
                } else {
                    match result {
                        Some(Ok(job)) => {
                            self.print_window_open = false;
                            self.print_window_initialized = false;
                            self.print_layout_job = None;
                            self.print_preview_job = None;
                            self.print_preview_settings = None;
                            self.print_preview_refresh_deadline = None;
                            self.print_preview_texture = None;
                            self.submit_prepared_print_job(job, ctx);
                        }
                        Some(Err((job, error))) => {
                            self.print_preview_job = Some(job);
                            self.queue_status = Some(format!(
                                "Could not prepare full-resolution print pages: {error}"
                            ));
                        }
                        None => {
                            self.queue_status = Some(
                                "The full-resolution print worker stopped unexpectedly.".to_owned(),
                            );
                        }
                    }
                }
            }
        }

        let completed_preview =
            self.print_build_receiver
                .as_ref()
                .and_then(|receiver| match receiver.try_recv() {
                    Ok(result) => Some(Some(result)),
                    Err(mpsc::TryRecvError::Empty) => None,
                    Err(mpsc::TryRecvError::Disconnected) => Some(None),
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
                        self.queue_status =
                            Some(format!("Could not render print preview: {error}"));
                    }
                    None => {
                        self.queue_status =
                            Some("The print-preview worker stopped unexpectedly.".to_owned());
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
                self.print_layout_settings.image_placements =
                    vec![PrintImagePlacement::default(); job.source_images.len()];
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
        self.queue_status = Some(format!(
            "Rendering print preview at {:.0} DPI…",
            preview_dpi
        ));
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
        self.print_pdf_export_path = None;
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

    fn start_pdf_export_build(
        &mut self,
        job: PreparedPrintJob,
        output_path: PathBuf,
        ctx: &egui::Context,
    ) {
        let mut settings = self.print_layout_settings.clone();
        sanitize_print_layout_settings(&mut settings);
        self.print_pdf_export_path = Some(output_path.clone());
        self.queue_status = Some("Rendering full-resolution pages and saving the PDF…".to_owned());
        let (sender, receiver) = mpsc::channel();
        self.print_final_receiver = Some(receiver);
        let repaint = ctx.clone();
        rayon::spawn(move || {
            let result = match build_final_print_layout(job, settings) {
                Ok(job) => match fs::copy(&job.pdf_path, &output_path) {
                    Ok(_) => Ok(job),
                    Err(error) => Err((
                        job,
                        format!("could not write {}: {error}", output_path.display()),
                    )),
                },
                Err(error) => Err(error),
            };
            let _ = sender.send(result);
            repaint.request_repaint();
        });
    }

    fn persist_pending_print_paper_size(&mut self) {
        if self.print_paper_size_save_deadline.take().is_some() {
            let settings_path = self.settings_manager.path().to_path_buf();
            if let Err(error) =
                save_last_used_paper_size(&settings_path, self.print_layout_settings.paper_size)
            {
                self.queue_status =
                    Some(format!("Could not remember the last paper size: {error}"));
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
        reset_print_preview_update_safeguard(
            &mut self.print_preview_update_count,
            &mut self.print_preview_update_limit_reached,
        );
        self.print_preview_texture = None;
        self.print_preview_error = None;
        self.printing_receiver = None;
        self.print_build_receiver = None;
        self.print_final_receiver = None;
        self.print_pdf_export_path = None;
    }

    /// One native OS viewport contains both the layout controls and page preview.
    /// It follows the same viewport/decorations pattern as Help and Settings.
    pub(crate) fn render_print_window(&mut self, ctx: &egui::Context) {
        if !self.print_window_open {
            return;
        }

        sanitize_print_layout_settings(&mut self.print_layout_settings);
        let generation = self.print_window_generation;
        let viewport_id =
            egui::ViewportId::from_hash_of(("jpeg_viewer_print_viewport", generation));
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
                .with_position(crate::app::settings_menu::centered_on_main_monitor(
                    ctx, size,
                ))
                .with_active(true);
            self.print_window_initialized = true;
        }

        let active_job = self
            .print_preview_job
            .as_ref()
            .or(self.print_layout_job.as_ref());
        // The preview worker temporarily owns the prepared job while it builds
        // a new raster. Retain the known source count from settings during that
        // interval; otherwise this becomes zero and the placement vector is
        // recreated with defaults when the preview finishes, silently dropping
        // per-photo settings such as physical-size mode.
        let image_count = resolve_print_image_count(
            active_job.map(|job| job.source_images.len()),
            self.print_layout_settings.image_placements.len(),
            self.print_preview_settings
                .as_ref()
                .map_or(0, |settings| settings.image_placements.len()),
        );
        normalize_orientation_for_image_count(&mut self.print_layout_settings, image_count);
        let skipped_count = active_job.map_or(0, |job| job.skipped.len());
        let source_labels = active_job
            .map(|job| {
                job.source_images
                    .iter()
                    .map(|source| source.label.clone())
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();
        let source_dimensions = active_job
            .map(|job| {
                job.source_images
                    .iter()
                    .map(|source| (source.width, source.height))
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();
        if self.print_layout_settings.image_placements.len() != image_count {
            self.print_layout_settings.image_placements =
                vec![PrintImagePlacement::default(); image_count];
        }
        self.print_layout_settings.selected_image = self
            .print_layout_settings
            .selected_image
            .min(image_count.saturating_sub(1));

        let preview_landscape = resolve_page_orientation(self.print_layout_settings.orientation);
        let (paper_width_mm, paper_height_mm) =
            selected_page_dimensions_mm(&self.print_layout_settings, preview_landscape);
        let page_aspect = paper_width_mm / paper_height_mm;
        let page_count = self
            .print_preview_job
            .as_ref()
            .map_or(0, |job| job.page_count);
        if page_count > 0 {
            self.print_preview_page = self.print_preview_page.min(page_count - 1);
        }
        let preview_path = self
            .print_preview_job
            .as_ref()
            .and_then(|job| job.preview_paths.get(self.print_preview_page).cloned());
        if self
            .print_preview_texture
            .as_ref()
            .is_none_or(|(loaded_page, _)| *loaded_page != self.print_preview_page)
        {
            self.print_preview_texture = None;
            self.print_preview_error = None;
            self.print_halftone_probe_texture = None;
            self.print_halftone_probe_position = None;
            self.print_halftone_probe_error = None;
            if let Some(path) = preview_path.as_ref() {
                match image::open(path) {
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
                        self.print_preview_error =
                            Some(format!("Could not load preview page: {error}"));
                    }
                }
            }
        }

        let preview_texture = self
            .print_preview_texture
            .as_ref()
            .map(|(_, texture)| texture.clone());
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
        let mut save_pdf_clicked = false;
        let mut previous_page_clicked = false;
        let mut next_page_clicked = false;
        let mut halftone_probe_click: Option<(f32, f32)> = None;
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
                    // Keep the header height invariant while a preview worker starts
                    // and finishes. A wrapping busy label changes the available page
                    // height, which changes target DPI and can trigger a needless
                    // preview-refresh feedback loop.
                    let header_width = body_ui.available_width();
                    body_ui.allocate_ui_with_layout(
                        egui::vec2(header_width, 28.0),
                        egui::Layout::left_to_right(egui::Align::Center),
                        |header_ui| {
                            header_ui.set_max_height(28.0);
                            header_ui.horizontal(|ui| {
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
                                    let status = if self.print_final_receiver.is_some() {
                                        if self.print_pdf_export_path.is_some() { "Saving PDF…" } else { "Preparing print output…" }
                                    } else if self.print_build_receiver.is_some() {
                                        "Updating preview…"
                                    } else {
                                        "Preparing images…"
                                    };
                                    ui.label(status);
                                }
                            });
                        },
                    );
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
                                                synchronize_print_dimension_units(&mut loaded);
                                                loaded.actual_size_draft = loaded.actual_size;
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
                                                    preset_settings.actual_size_draft = preset_settings.actual_size;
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
                                    ui.horizontal(|ui| {
                                        ui.label("Measurement units");
                                        let mut unit = self.print_layout_settings.dimension_unit;
                                        egui::ComboBox::from_id_salt("jpeg_viewer_print_dimension_unit")
                                            .selected_text(match unit {
                                                PrintDimensionUnit::Millimeters => "Millimeters (mm)",
                                                PrintDimensionUnit::Inches => "Inches (in)",
                                            })
                                            .show_ui(ui, |ui| {
                                                ui.selectable_value(&mut unit, PrintDimensionUnit::Millimeters, "Millimeters (mm)");
                                                ui.selectable_value(&mut unit, PrintDimensionUnit::Inches, "Inches (in)");
                                            });
                                        if unit != self.print_layout_settings.dimension_unit {
                                            set_print_dimension_unit(&mut self.print_layout_settings, unit);
                                        }
                                    });
                                    ui.label(egui::RichText::new("This unit is used for all physical size, margin, spacing and halftone measurements below.").small().weak());
                                    ui.label(egui::RichText::new("For Windows printers, select the same paper size in the system printer dialog so the physical sheet matches this layout.").small().weak());
                                    let unit = self.print_layout_settings.dimension_unit;
                                    let paper = &mut self.print_layout_settings.paper_size;
                                    egui::ComboBox::from_id_salt("jpeg_viewer_print_paper_size")
                                        .selected_text(paper.label(unit))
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
                                                ui.selectable_value(&mut paper.kind, kind, kind.label(unit));
                                            }
                                        });
                                    if paper.kind == PrintPaperKind::Custom {
                                        let (width_mm, height_mm) = paper.dimensions_mm();
                                        let mut width_value = unit.from_mm(width_mm);
                                        let mut height_value = unit.from_mm(height_mm);
                                        if paper.unit != unit.paper_unit() {
                                            paper.unit = unit.paper_unit();
                                            paper.custom_width = width_value;
                                            paper.custom_height = height_value;
                                        }
                                        let range = if unit == PrintDimensionUnit::Inches { 1.0..=39.37 } else { 25.0..=1000.0 };
                                        ui.horizontal(|ui| {
                                            ui.label("Width");
                                            let width_response = ui.add(egui::DragValue::new(&mut width_value).range(range.clone()).speed(if unit == PrintDimensionUnit::Inches { 0.02 } else { 0.2 }).suffix(format!(" {}", unit.label())));
                                            ui.label("Height");
                                            let height_response = ui.add(egui::DragValue::new(&mut height_value).range(range).speed(if unit == PrintDimensionUnit::Inches { 0.02 } else { 0.2 }).suffix(format!(" {}", unit.label())));
                                            if width_response.changed() || height_response.changed() {
                                                paper.unit = unit.paper_unit();
                                                paper.custom_width = width_value;
                                                paper.custom_height = height_value;
                                            }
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
                                            ui.selectable_value(&mut self.print_layout_settings.preset, PrintLayoutPreset::Nesting, PrintLayoutPreset::Nesting.label());
                                        });
                                    egui::ComboBox::from_id_salt("jpeg_viewer_print_orientation")
                                        .selected_text(match self.print_layout_settings.orientation {
                                            PrintOrientation::Automatic | PrintOrientation::Portrait => "Portrait",
                                            PrintOrientation::Landscape => "Landscape",
                                        })
                                        .show_ui(ui, |ui| {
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
                                        print_gap_size_ui(ui, &mut self.print_layout_settings);
                                    }
                                    let variable_cell_layout = matches!(
                                        self.print_layout_settings.preset,
                                        PrintLayoutPreset::BestFit | PrintLayoutPreset::MasonryGrid | PrintLayoutPreset::Nesting
                                    );
                                    crate::ui_theme::switch(
                                        ui,
                                        &mut self.print_layout_settings.auto_rotate_images,
                                        "Auto-rotate images to fit their cells",
                                    );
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
                                        ui.label(egui::RichText::new("Photos keep their aspect ratio and are placed into the shortest available column or row. Auto-rotate can turn a photo when that uses more of its track.").small().weak());
                                        print_gap_size_ui(ui, &mut self.print_layout_settings);
                                    }
                                    if self.print_layout_settings.preset == PrintLayoutPreset::Nesting {
                                        print_nesting_size_ui(ui, &mut self.print_layout_settings);
                                        print_gap_size_ui(ui, &mut self.print_layout_settings);
                                        ui.add_enabled_ui(!self.print_layout_settings.actual_size, |ui| {
                                            ui.horizontal(|ui| {
                                                ui.label("Maximum pages");
                                                ui.add(
                                                    egui::DragValue::new(&mut self.print_layout_settings.nesting_page_limit)
                                                        .range(0..=10_000)
                                                        .speed(1),
                                                );
                                                ui.label("0 = no limit");
                                            });
                                        });
                                        if self.print_layout_settings.actual_size {
                                            ui.label(egui::RichText::new("Actual Size sets each Nesting cell to the photo's source-pixel dimensions at the output DPI. Nesting minimum/maximum sizes and page-limit scaling are ignored; the printable page area still constrains oversized cells.").small().weak());
                                        } else {
                                            ui.label(egui::RichText::new("When a page limit is set, Nesting tries to find the largest shared image scale that packs all photos within it while preserving the configured minimum size where possible.").small().weak());
                                        }
                                    }
                                    if matches!(self.print_layout_settings.preset, PrintLayoutPreset::BestFit | PrintLayoutPreset::MasonryGrid | PrintLayoutPreset::Nesting) {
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
                                            if self.print_layout_settings.preset == PrintLayoutPreset::Nesting
                                                && self.print_layout_settings.nesting_page_limit > 0
                                                && page_count > self.print_layout_settings.nesting_page_limit as usize
                                            {
                                                let warning = if self.print_layout_settings.actual_size {
                                                    "Actual Size preserves each photo's source-pixel dimensions, so the requested page limit is not allowed to shrink them. Increase the page limit or turn off Actual Size."
                                                } else {
                                                    "The current packing result exceeds the page limit at the configured minimum size. Increase the page limit or lower the minimum size."
                                                };
                                                ui.label(
                                                    egui::RichText::new(warning)
                                                        .small()
                                                        .color(ui.visuals().warn_fg_color),
                                                );
                                            }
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
                                    let unit = self.print_layout_settings.dimension_unit;
                                    ui.add_enabled_ui(!self.print_layout_settings.borderless, |ui| {
                                        ui.horizontal(|ui| {
                                            ui.label("Top");
                                            let mut value = unit.from_mm(self.print_layout_settings.margin_top_mm);
                                            if ui.add(egui::DragValue::new(&mut value).range(0.0..=unit.from_mm(50.0)).speed(if unit == PrintDimensionUnit::Inches { 0.02 } else { 0.2 }).suffix(format!(" {}", unit.label()))).changed() {
                                                self.print_layout_settings.margin_top_mm = unit.to_mm(value);
                                            }
                                            ui.label("Right");
                                            let mut value = unit.from_mm(self.print_layout_settings.margin_right_mm);
                                            if ui.add(egui::DragValue::new(&mut value).range(0.0..=unit.from_mm(50.0)).speed(if unit == PrintDimensionUnit::Inches { 0.02 } else { 0.2 }).suffix(format!(" {}", unit.label()))).changed() {
                                                self.print_layout_settings.margin_right_mm = unit.to_mm(value);
                                            }
                                        });
                                        ui.horizontal(|ui| {
                                            ui.label("Bottom");
                                            let mut value = unit.from_mm(self.print_layout_settings.margin_bottom_mm);
                                            if ui.add(egui::DragValue::new(&mut value).range(0.0..=unit.from_mm(50.0)).speed(if unit == PrintDimensionUnit::Inches { 0.02 } else { 0.2 }).suffix(format!(" {}", unit.label()))).changed() {
                                                self.print_layout_settings.margin_bottom_mm = unit.to_mm(value);
                                            }
                                            ui.label("Left");
                                            let mut value = unit.from_mm(self.print_layout_settings.margin_left_mm);
                                            if ui.add(egui::DragValue::new(&mut value).range(0.0..=unit.from_mm(50.0)).speed(if unit == PrintDimensionUnit::Inches { 0.02 } else { 0.2 }).suffix(format!(" {}", unit.label()))).changed() {
                                                self.print_layout_settings.margin_left_mm = unit.to_mm(value);
                                            }
                                        });
                                    });
                                    if !variable_cell_layout {
                                        print_gap_size_ui(ui, &mut self.print_layout_settings);
                                    }
                                    ui.separator();

                                    ui.heading("Image sizing and position");
                                    let mut set_actual_size = false;
                                    ui.horizontal(|ui| {
                                        crate::ui_theme::switch(
                                            ui,
                                            &mut self.print_layout_settings.actual_size_draft,
                                            format!("Actual size for all photos ({} source pixels per inch)", self.print_layout_settings.output_dpi),
                                        );
                                        let can_set_actual_size =
                                            can_apply_actual_size_draft(&self.print_layout_settings);
                                        set_actual_size = ui
                                            .add_enabled(can_set_actual_size, crate::app::ui::AppButton::new("Set"))
                                            .clicked();
                                    });
                                    let has_pending_photo_size = self
                                        .print_layout_settings
                                        .image_placements
                                        .iter()
                                        .any(PrintImagePlacement::physical_size_draft_changed);
                                    if self.print_layout_settings.actual_size_draft
                                        && !self.print_layout_settings.actual_size
                                        && has_pending_photo_size
                                    {
                                        ui.label(egui::RichText::new("Apply or reset pending per-photo size changes before enabling Actual Size.").small().weak());
                                    }
                                    if set_actual_size {
                                        self.print_layout_settings.actual_size =
                                            self.print_layout_settings.actual_size_draft;
                                    }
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
                                            if self.print_layout_settings.preset == PrintLayoutPreset::Nesting {
                                                ui.label(egui::RichText::new("Positive values enlarge photos within their Nesting cells to cover more of each allocated area; overflow is clipped to the cell and page bounds.").small().weak());
                                            }
                                        }
                                    });
                                    if self.print_layout_settings.fill_cells_crop {
                                        ui.label(egui::RichText::new("Images are scaled proportionally until each photo cell is fully covered. The excess width or height is cropped; page margins and photo spacing remain unchanged in every layout. Use image positioning to choose which part remains visible.").small().weak());
                                        ui.label(egui::RichText::new("Fill/crop takes precedence over per-photo output dimensions. In Nesting, the configured physical dimensions still define each cell's size.").small().weak());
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
                                    let dimension_unit = self.print_layout_settings.dimension_unit;
                                    let nesting_layout = self.print_layout_settings.preset == PrintLayoutPreset::Nesting;
                                    if let Some(placement) = self.print_layout_settings.image_placements.get_mut(selected_image) {
                                        placement.ensure_physical_size_draft();
                                        ui.add_enabled_ui(!global_actual_size && !placement.physical_size_enabled, |ui| {
                                            ui.add(egui::Slider::new(&mut placement.scale_percent, 25.0..=200.0).text("Image scale").suffix("%"));
                                        });
                                        ui.add(egui::Slider::new(&mut placement.position_x, 0.0..=100.0).text("Horizontal position").suffix("%"));
                                        ui.add(egui::Slider::new(&mut placement.position_y, 0.0..=100.0).text("Vertical position").suffix("%"));

                                        if global_actual_size {
                                            ui.label(egui::RichText::new("Actual size for all photos is active. Per-photo physical sizing is temporarily overridden until Actual size is turned off.").small().weak());
                                        }
                                        let unit = dimension_unit;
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
                                        let mut set_physical_size = false;
                                        ui.add_enabled_ui(!global_actual_size, |ui| {
                                            ui.horizontal(|ui| {
                                                let enabled_changed = crate::ui_theme::switch(
                                                    ui,
                                                    &mut placement.draft_physical_size_enabled,
                                                    "Set physical size for this photo",
                                                );
                                                if enabled_changed
                                                    && placement.draft_physical_size_enabled
                                                    && !placement.physical_size_initialized
                                                {
                                                    if let Some((source_width, source_height)) = source_dimensions.get(selected_image).copied() {
                                                        placement.draft_physical_width_mm = (source_width as f32 / output_dpi * 25.4).clamp(1.0, 1000.0);
                                                        placement.draft_physical_height_mm = (source_height as f32 / output_dpi * 25.4).clamp(1.0, 1000.0);
                                                        placement.draft_lock_physical_aspect_ratio = true;
                                                    }
                                                }
                                                set_physical_size = ui
                                                    .add_enabled(
                                                        placement.physical_size_draft_changed(),
                                                        crate::app::ui::AppButton::new("Set"),
                                                    )
                                                    .clicked();
                                            });
                                            if placement.draft_physical_size_enabled {
                                                if nesting_layout {
                                                    ui.label(egui::RichText::new("Nesting uses these dimensions as this photo's target size, then applies the minimum/maximum limits and page-fit constraint.").small().weak());
                                                } else {
                                                    ui.label(egui::RichText::new("The entered physical dimensions define the photo's print size; content outside its cell is clipped. Changes are applied only when you press Set.").small().weak());
                                                }
                                                let mut width_value = unit.from_mm(placement.draft_physical_width_mm);
                                                let width_response = ui.add(
                                                    egui::DragValue::new(&mut width_value)
                                                        .range(size_range.clone())
                                                        .speed(if unit == PrintDimensionUnit::Inches { 0.01 } else { 0.2 })
                                                        .suffix(format!(" {}", unit.label()))
                                                        .prefix("Width "),
                                                );
                                                if width_response.changed() {
                                                    placement.draft_physical_width_mm = unit.to_mm(width_value).clamp(1.0, 1000.0);
                                                    if placement.draft_lock_physical_aspect_ratio {
                                                        placement.draft_physical_height_mm = (placement.draft_physical_width_mm / source_ratio).clamp(1.0, 1000.0);
                                                    }
                                                }
                                                let mut height_value = unit.from_mm(placement.draft_physical_height_mm);
                                                let height_response = ui.add(
                                                    egui::DragValue::new(&mut height_value)
                                                        .range(size_range)
                                                        .speed(if unit == PrintDimensionUnit::Inches { 0.01 } else { 0.2 })
                                                        .suffix(format!(" {}", unit.label()))
                                                        .prefix("Height "),
                                                );
                                                if height_response.changed() {
                                                    placement.draft_physical_height_mm = unit.to_mm(height_value).clamp(1.0, 1000.0);
                                                    if placement.draft_lock_physical_aspect_ratio {
                                                        placement.draft_physical_width_mm = (placement.draft_physical_height_mm * source_ratio).clamp(1.0, 1000.0);
                                                    }
                                                }
                                                crate::ui_theme::switch(ui, &mut placement.draft_lock_physical_aspect_ratio, "Lock image aspect ratio");
                                            }
                                        });
                                        if set_physical_size {
                                            placement.apply_physical_size_draft();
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
                                    crate::ui_theme::switch(ui, &mut self.print_layout_settings.grayscale, "Grayscale");
                                    crate::ui_theme::switch(
                                        ui,
                                        &mut self.print_layout_settings.halftone_enabled,
                                        "Halftone AM screen",
                                    );
                                    if self.print_layout_settings.halftone_enabled {
                                        ui.indent("jpeg_viewer_print_halftone_options", |ui| {
                                            ui.add(
                                                egui::Slider::new(
                                                    &mut self.print_layout_settings.halftone_dot_pitch_dots,
                                                    3..=128,
                                                )
                                                .text("Screen cell spacing")
                                                .suffix(" printer dots"),
                                            );
                                            let pitch = self.print_layout_settings.halftone_dot_pitch_dots.max(3);
                                            let lpi = self.print_layout_settings.output_dpi.max(1) as f32 / pitch as f32;
                                            ui.label(egui::RichText::new(format!(
                                                "Approx. screen ruling: {lpi:.1} lines/in ({pitch} device dots per cell)",
                                            )).small().weak());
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
                                            let screen_angles = match (
                                                self.print_layout_settings.grayscale,
                                                self.print_layout_settings.halftone_pattern,
                                            ) {
                                                (true, PrintHalftonePattern::Round | PrintHalftonePattern::Square) => {
                                                    "K 45° (single black screen)"
                                                }
                                                (true, PrintHalftonePattern::Diamond | PrintHalftonePattern::Line) => {
                                                    "K 135° (single black screen)"
                                                }
                                                (false, PrintHalftonePattern::Round | PrintHalftonePattern::Square) => {
                                                    "C 15° · M 75° · Y 0° · K 45°"
                                                }
                                                (false, PrintHalftonePattern::Diamond | PrintHalftonePattern::Line) => {
                                                    "C 15° · M 75° · Y 0° · K 135°"
                                                }
                                            };
                                            let screen_mode_note = if self.print_layout_settings.grayscale {
                                                "Grayscale mode screens only the black (K) channel."
                                            } else {
                                                "Colour mode screens C, M, Y and K separately."
                                            };
                                            ui.label(egui::RichText::new(screen_mode_note).small().weak());
                                            ui.label(egui::RichText::new(format!("Conventional screen angles: {screen_angles}.")).small().weak());
                                            ui.label(egui::RichText::new(
                                                "This is an RGB-simulated AM screen, not calibrated CMYK plate separation. For commercial press work, use the print provider's RIP/profile and agree on screen ruling, angles, dot shape and dot-gain compensation.",
                                            ).small().weak());
                                        });
                                    }
                                    ui.label(egui::RichText::new("Brightness and contrast affect photo pixels only; captions and the paper background remain unchanged.").small().weak());
                                    ui.separator();

                                    ui.heading("Output quality");
                                    ui.horizontal(|ui| {
                                        ui.label("Output DPI");
                                        ui.add(egui::DragValue::new(&mut self.print_layout_settings.output_dpi).range(72..=1200).speed(5.0).suffix(" DPI"));
                                    });
                                    ui.add_enabled_ui(!self.print_layout_settings.halftone_enabled, |ui| {
                                        ui.add(egui::Slider::new(&mut self.print_layout_settings.jpeg_quality, 1..=100).text("JPEG quality"));
                                    });
                                    let output_note = if self.print_layout_settings.halftone_enabled {
                                        "Halftone pages are saved losslessly as PNG so JPEG compression does not damage the screen dots."
                                    } else {
                                        "Final pages are encoded as JPEG at this quality. Higher values preserve more detail but create larger print documents."
                                    };
                                    ui.label(egui::RichText::new(output_note).small().weak());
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
                            let proof_height = if self.print_layout_settings.halftone_enabled { 164.0 } else { 0.0 };
                            let max_size = egui::vec2(
                                (available.x - 12.0).max(1.0),
                                (available.y - 86.0 - proof_height).max(1.0),
                            );
                            let page_width = max_size.x.min(max_size.y * page_aspect);
                            let page_size = egui::vec2(page_width, page_width / page_aspect);
                            target_preview_dpi = preview_dpi_for_displayed_page(
                                page_size.x,
                                viewport_ctx.pixels_per_point(),
                                paper_width_mm,
                            );
                            let can_pick_halftone = self.print_layout_settings.halftone_enabled
                                && !busy
                                && preview_texture.is_some()
                                && preview_error.is_none();
                            let sense = if can_pick_halftone { egui::Sense::click() } else { egui::Sense::hover() };
                            let (page_rect, page_response) = ui.allocate_exact_size(page_size, sense);
                            if can_pick_halftone && page_response.clicked() {
                                if let Some(pointer) = page_response.interact_pointer_pos() {
                                    halftone_probe_click = Some((
                                        ((pointer.x - page_rect.left()) / page_rect.width().max(1.0)).clamp(0.0, 1.0),
                                        ((pointer.y - page_rect.top()) / page_rect.height().max(1.0)).clamp(0.0, 1.0),
                                    ));
                                }
                            }
                            ui.painter().rect_filled(page_rect, 1.0, egui::Color32::WHITE);
                            ui.painter().rect_stroke(
                                page_rect,
                                1.0,
                                egui::Stroke::new(1.0, egui::Color32::from_gray(150)),
                                egui::StrokeKind::Inside,
                            );
                            if let Some(error) = &preview_error {
                                ui.vertical_centered(|ui| {
                                    ui.add_space(28.0);
                                    ui.label(egui::RichText::new("Preview stopped").strong().color(ui.visuals().error_fg_color));
                                    ui.label(error);
                                    ui.label(egui::RichText::new("Change the layout or one of its options to try again.").small().weak());
                                });
                            } else if let Some(texture) = &preview_texture {
                                ui.painter().image(
                                    texture.id(),
                                    page_rect,
                                    egui::Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1.0, 1.0)),
                                    egui::Color32::WHITE,
                                );
                                if let Some((selected_page, nx, ny)) = self.print_halftone_probe_position {
                                    if selected_page == self.print_preview_page {
                                        let center = egui::pos2(
                                            page_rect.left() + nx * page_rect.width(),
                                            page_rect.top() + ny * page_rect.height(),
                                        );
                                        ui.painter().circle_stroke(
                                            center,
                                            7.0,
                                            egui::Stroke::new(1.5, egui::Color32::RED),
                                        );
                                        ui.painter().line_segment(
                                            [center - egui::vec2(10.0, 0.0), center + egui::vec2(10.0, 0.0)],
                                            egui::Stroke::new(1.0, egui::Color32::RED),
                                        );
                                        ui.painter().line_segment(
                                            [center - egui::vec2(0.0, 10.0), center + egui::vec2(0.0, 10.0)],
                                            egui::Stroke::new(1.0, egui::Color32::RED),
                                        );
                                    }
                                }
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
                            if self.print_layout_settings.halftone_enabled {
                                ui.separator();
                                ui.horizontal(|ui| {
                                    ui.vertical(|ui| {
                                        ui.label(egui::RichText::new("Halftone pixel detail").strong());
                                        if let Some((page, _, texture)) = &self.print_halftone_probe_texture {
                                            if *page == self.print_preview_page {
                                                ui.image((texture.id(), egui::vec2(128.0, 128.0)));
                                            } else {
                                                ui.label(egui::RichText::new("Click a photo on the page").small().weak());
                                            }
                                        } else if let Some(error) = &self.print_halftone_probe_error {
                                            ui.label(egui::RichText::new(error).color(ui.visuals().error_fg_color).small());
                                        } else {
                                            ui.allocate_ui(egui::vec2(128.0, 128.0), |ui| {
                                                ui.centered_and_justified(|ui| {
                                                    ui.label(egui::RichText::new("Click a photo on the page").small().weak());
                                                });
                                            });
                                        }
                                    });
                                    ui.vertical(|ui| {
                                        ui.add_space(24.0);
                                        ui.label("64 × 64 output-device pixels, shown at 2× with nearest-neighbour sampling.");
                                        ui.label(egui::RichText::new("This is a local AM-screen proof at the selected Output DPI. It uses the bounded preview source; the final page uses the full-resolution image.").small().weak());
                                    });
                                });
                            }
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
                            let sizing_changes_pending =
                                has_unapplied_sizing_changes(&self.print_layout_settings);
                            let preview_is_stale = sizing_changes_pending
                                || self.print_preview_job.as_ref().is_none_or(|job| {
                                    (job.preview_dpi - target_preview_dpi).abs() >= 1.0
                                })
                                || self.print_preview_settings.as_ref().is_none_or(|settings| {
                                    !preview_layout_settings_equal(settings, &self.print_layout_settings)
                                });
                            footer_ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                let can_print = !busy && !preview_is_stale && self.print_preview_job.is_some();
                                if ui.add_enabled(can_print, crate::app::ui::AppButton::new("Print…").icon(crate::app::ui::SvgIcon::Printer)).clicked() {
                                    print_clicked = true;
                                }
                                if ui.add_enabled(can_print, crate::app::ui::AppButton::new("Save as PDF…")).clicked() {
                                    save_pdf_clicked = true;
                                }
                                if sizing_changes_pending {
                                    ui.label(egui::RichText::new("Press Set to apply pending sizing changes").small().weak());
                                } else if preview_is_stale && image_count > 0 {
                                    ui.label(egui::RichText::new("Preview updates automatically after changes").small().weak());
                                }
                            });
                        },
                    );
                });
            crate::app::ui::render_visibility_recovery_shield(&viewport_ctx);
        });

        if let Some(position) = halftone_probe_click {
            // A new click represents a new inspection request. Clear the old
            // patch first so clicking a margin or gap cannot leave stale proof
            // pixels visible from the previous successful selection.
            self.print_halftone_probe_texture = None;
            self.print_halftone_probe_position = None;
            self.print_halftone_probe_error = None;
            if let Some(job) = self.print_preview_job.as_ref() {
                match build_halftone_probe_patch(
                    job,
                    &self.print_layout_settings,
                    self.print_preview_page,
                    position,
                ) {
                    Ok(patch) => {
                        let color_image = egui::ColorImage::from_rgb(
                            [patch.width() as usize, patch.height() as usize],
                            patch.as_raw(),
                        );
                        self.print_halftone_probe_serial =
                            self.print_halftone_probe_serial.wrapping_add(1);
                        let texture = ctx.load_texture(
                            format!(
                                "jpeg_viewer_halftone_probe_{}_{}",
                                self.print_preview_page, self.print_halftone_probe_serial,
                            ),
                            color_image,
                            egui::TextureOptions::NEAREST,
                        );
                        self.print_halftone_probe_texture = Some((
                            self.print_preview_page,
                            self.print_halftone_probe_serial,
                            texture,
                        ));
                        self.print_halftone_probe_position =
                            Some((self.print_preview_page, position.0, position.1));
                        self.print_halftone_probe_error = None;
                    }
                    Err(error) => {
                        self.print_halftone_probe_error = Some(error);
                    }
                }
            }
            if let Some(viewport_ctx) = &print_viewport_ctx {
                viewport_ctx.request_repaint();
            } else {
                ctx.request_repaint();
            }
        }

        if previous_page_clicked || next_page_clicked {
            self.print_preview_page = if previous_page_clicked {
                self.print_preview_page.saturating_sub(1)
            } else {
                (self.print_preview_page + 1).min(page_count.saturating_sub(1))
            };
            self.print_preview_texture = None;
            self.print_halftone_probe_texture = None;
            self.print_halftone_probe_position = None;
            self.print_halftone_probe_error = None;
        }

        if close_requested || cancel_clicked {
            self.close_print_window();
            self.queue_status = Some("Printing was cancelled.".to_owned());
            return;
        }

        if save_pdf_clicked {
            let selected_path = rfd::FileDialog::new()
                .add_filter("PDF document", &["pdf"])
                .set_file_name("jpeg-viewer-print.pdf")
                .save_file();
            if let Some(path) = selected_path {
                let path = ensure_pdf_extension(path);
                self.print_paper_size_save_deadline = Some(Instant::now());
                self.persist_pending_print_paper_size();
                if let Some(job) = self.print_preview_job.take() {
                    self.start_pdf_export_build(job, path, ctx);
                    return;
                }
            }
        }

        if print_clicked {
            self.print_paper_size_save_deadline = Some(Instant::now());
            self.persist_pending_print_paper_size();
            if let Some(job) = self.print_preview_job.take() {
                self.start_final_print_build(job, ctx);
                return;
            }
        }

        let settings_changed =
            !preview_layout_settings_equal(&settings_before_ui, &self.print_layout_settings);
        if settings_changed {
            // A real, applied print-setting change is an explicit user retry.
            // Draft-only edits are excluded by preview_layout_settings_equal.
            reset_print_preview_update_safeguard(
                &mut self.print_preview_update_count,
                &mut self.print_preview_update_limit_reached,
            );
            self.print_preview_error = None;
            self.print_halftone_probe_texture = None;
            self.print_halftone_probe_position = None;
            self.print_halftone_probe_error = None;
            if settings_before_ui.paper_size != self.print_layout_settings.paper_size {
                self.print_paper_size_save_deadline =
                    Some(Instant::now() + Duration::from_millis(500));
                ctx.request_repaint_after(Duration::from_millis(520));
                if let Some(viewport_ctx) = &print_viewport_ctx {
                    viewport_ctx.request_repaint_after(Duration::from_millis(520));
                }
            }
            self.print_preview_refresh_deadline = Some(Instant::now() + Duration::from_millis(280));
            ctx.request_repaint_after(Duration::from_millis(300));
            if let Some(viewport_ctx) = &print_viewport_ctx {
                viewport_ctx.request_repaint_after(Duration::from_millis(300));
            }
        }

        if self
            .print_paper_size_save_deadline
            .is_some_and(|deadline| Instant::now() >= deadline)
        {
            self.persist_pending_print_paper_size();
        }

        let preview_dpi_mismatch = self
            .print_preview_job
            .as_ref()
            .is_some_and(|job| preview_dpi_requires_refresh(job.preview_dpi, target_preview_dpi));
        if !self.print_preview_update_limit_reached
            && preview_dpi_mismatch
            && self.print_preview_refresh_deadline.is_none()
        {
            // Refresh only when the completed raster is actually at least one
            // DPI away from the displayed page's target. Small point/scale jitter
            // must not repeatedly rebuild an already adequate preview.
            self.print_preview_refresh_deadline = Some(Instant::now() + Duration::from_millis(180));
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

        if !busy
            && image_count > 0
            && (initial_preview_pending || refresh_due)
            && (self.print_preview_job.is_some() || self.print_layout_job.is_some())
        {
            self.print_preview_refresh_deadline = None;
            // The first render is initialization, not an update. Count only
            // subsequent preview rebuilds, so users get six retries after the
            // initial preview has appeared.
            let update_allowed = initial_preview_pending
                || reserve_print_preview_update(&mut self.print_preview_update_count);
            if update_allowed {
                if let Some(job) = self
                    .print_preview_job
                    .take()
                    .or_else(|| self.print_layout_job.take())
                {
                    self.start_print_preview_build(job, target_preview_dpi, ctx);
                }
            } else {
                self.print_preview_update_limit_reached = true;
                self.print_preview_texture = None;
                self.print_preview_error = Some(PRINT_PREVIEW_UPDATE_LIMIT_ERROR.to_owned());
                ctx.request_repaint();
                if let Some(viewport_ctx) = &print_viewport_ctx {
                    viewport_ctx.request_repaint();
                }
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
                let result = super::platform::print(&job);
                let _ = sender.send(result);
                repaint.request_repaint();
            });
        }

        #[cfg(not(target_os = "linux"))]
        {
            let result = super::platform::print(&job);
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
                    format!(
                        "Submitted {printed_pages} page{} to the printer.",
                        if printed_pages == 1 { "" } else { "s" }
                    )
                } else {
                    format!(
                        "Submitted {printed_pages} page{} to the printer. Skipped {skipped_count} image{} that could not be decoded.",
                        if printed_pages == 1 { "" } else { "s" },
                        if skipped_count == 1 { "" } else { "s" }
                    )
                });
            }
            Ok(false) => self.queue_status = Some("Printing was cancelled.".to_owned()),
            Err(error) => self.queue_status = Some(format!("Could not print images: {error}")),
        }
    }
}
