//! Queue and favorites tab content.
use super::layout::{COMPACT_ENTRY_SIZE_THRESHOLD, GAP, entry_card_height, fit_cards};
use crate::app::queues::actions;
use crate::app::queues::storage::{absolute_path, paths_equal};
use crate::app::types::ViewerApp;
use crate::app::ui::SvgIcon;
use crate::imaging::helpers::is_supported_image;
use eframe::egui;
use std::path::PathBuf;

/// Sidebar actions use compact icon-only controls so they remain usable at the
/// narrowest supported panel width. The tooltip carries the full action label.
fn sidebar_icon_button(ui: &mut egui::Ui, icon: SvgIcon, tooltip: &'static str) -> bool {
    sidebar_icon_button_enabled(ui, icon, tooltip, true)
}

fn sidebar_icon_button_enabled(
    ui: &mut egui::Ui,
    icon: SvgIcon,
    tooltip: &'static str,
    enabled: bool,
) -> bool {
    ui.add(
        crate::app::ui::AppButton::icon_only(icon, tooltip)
            .enabled(enabled)
            .compact()
            .width_multiplier(crate::app::constants::BTN_COMPACT_ICON_ONLY_WIDTH_MULTIPLIER)
            .tooltip(tooltip),
    )
    .clicked()
}

impl ViewerApp {
    pub fn render_queue_sidebar(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        // Remember the active queue pane's bounds so external drops can be routed
        // to the queue without changing drops elsewhere in the application.
        self.queue_drop_rect = Some(ui.available_rect_before_wrap());

        ui.heading("Queue");
        ui.label(format!("{} items", self.queue_paths.len()));
        let mut entry_size = self.settings_manager.get().queue_entry_size;
        ui.horizontal_wrapped(|ui| {
            ui.label("Entry size");
            if ui
                .add(crate::ui_theme::BorderedSlider::new(
                    egui::Slider::new(&mut entry_size, 64.0..=240.0)
                        .show_value(false)
                        .step_by(8.0),
                ))
                .changed()
            {
                let _ = self
                    .settings_manager
                    .update(|settings| settings.queue_entry_size = entry_size);
            }
            ui.label(if entry_size < COMPACT_ENTRY_SIZE_THRESHOLD {
                "Compact"
            } else if entry_size < 176.0 {
                "Medium"
            } else {
                "Large"
            });
        });

        ui.spacing_mut().item_spacing.x = 3.0;
        ui.horizontal_wrapped(|ui| {
            if sidebar_icon_button(ui, SvgIcon::OpenFile, "Add files to queue…")
                && let Some(paths) = rfd::FileDialog::new().pick_files()
            {
                let mut added = 0;
                for path in paths {
                    added += usize::from(self.add_queue_path(path));
                }
                self.queue_status = Some(format!("Added {added} file(s)."));
            }
            if sidebar_icon_button(ui, SvgIcon::ContextQueue, "Add current image to queue") {
                self.add_current_image_to_queue();
            }
            if sidebar_icon_button(ui, SvgIcon::Image, "Add images currently shown in Browse") {
                self.add_current_folder_images();
            }
            if sidebar_icon_button(ui, SvgIcon::ContextReorder, "Fill an empty queue from Browse") {
                if self.queue_paths.is_empty() {
                    self.add_current_folder_images();
                } else {
                    self.queue_status =
                        Some("Queue is not empty; existing items were preserved.".into());
                }
            }
            if sidebar_icon_button(ui, SvgIcon::FolderTree, "Add folder and its subfolders…")
                && let Some(path) = rfd::FileDialog::new().pick_folder()
            {
                let added = self.add_folder_recursively(&path);
                self.queue_status = Some(format!("Added {added} image(s) from folder tree."));
            }
            if sidebar_icon_button(ui, SvgIcon::OpenFolder, "Add folder as one queue entry…")
                && let Some(path) = rfd::FileDialog::new().pick_folder()
            {
                let added = self.add_queue_path(path);
                self.queue_status = Some(if added {
                    "Added folder as one queue entry.".into()
                } else {
                    "Folder is already in the queue.".into()
                });
            }
        });
        ui.horizontal_wrapped(|ui| {
            if sidebar_icon_button_enabled(
                ui,
                SvgIcon::Slideshow,
                "Open queue in Viewer",
                !self.queue_paths.is_empty(),
            ) {
                self.open_queue_in_viewer(ctx);
            }
            if sidebar_icon_button_enabled(
                ui,
                SvgIcon::Masonry,
                "Open queue in Masonry",
                !self.queue_paths.is_empty(),
            )
            {
                let paths = self.queue_paths.clone();
                self.open_masonry_from_paths(&paths, "Masonry · Queue");
            }
            if sidebar_icon_button(ui, SvgIcon::NavigationPrevious, "Return to previous browsing view") {
                self.return_to_previous_view(ctx);
            }
            if sidebar_icon_button(ui, SvgIcon::ContextArchive, "Save queue…") {
                self.save_queue_dialog();
            }
            if sidebar_icon_button(ui, SvgIcon::OpenFile, "Load queue…") {
                self.load_queue_dialog();
            }
        });
        ui.collapsing("Queue tools", |ui| {
            ui.horizontal_wrapped(|ui| {
                if sidebar_icon_button(ui, SvgIcon::ContextCopyPath, "Export queue paths…") {
                    self.export_queue_paths();
                }
                if sidebar_icon_button(ui, SvgIcon::ContextMove, "Remap missing queue root…") {
                    self.remap_missing_queue_root();
                }
                if sidebar_icon_button(ui, SvgIcon::ContextDelete, "Remove unavailable queue items") {
                    let before = self.queue_paths.len();
                    self.queue_paths.retain(|path| path.exists());
                    self.queue_status = Some(format!(
                        "Removed {} unavailable item(s).",
                        before - self.queue_paths.len()
                    ));
                }
                if sidebar_icon_button(ui, SvgIcon::Reset, "Clear queue") {
                    // Do not clear queue state if returning to the previous view was
                    // blocked by unsaved edits or no previous view is available.
                    if self.queue_mode && !self.return_to_previous_view(ctx) {
                        return;
                    }
                    self.queue_paths.clear();
                    self.queue_root = None;
                    self.queue_mode = false;
                    self.queue_status = Some("Queue cleared.".into());
                }
            });
            ui.horizontal_wrapped(|ui| {
                crate::ui_theme::switch(ui, &mut self.queue_repeat, "Repeat queue");
            });
        });
        if self.queue_paths.is_empty() {
            ui.label(
                "Queue is empty. Add files, the current image, or the images listed in Browse.",
            );
        } else {
            let queue_items = self.queue_paths.clone();
            let mut remove_index = None;
            let mut move_action: Option<(usize, isize)> = None;
            let mut open_index = None;

            // Dynamic sizing — same logic as the Browse sidebar.
            let available = ui.available_width().max(1.0);
            let (columns, card_size) =
                fit_cards(available, self.settings_manager.get().queue_entry_size);
            ui.spacing_mut().item_spacing.y = 0.0;

            let card_height = entry_card_height(card_size, entry_size);
            egui::ScrollArea::both()
                .id_salt("queue_sidebar_items")
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    ui.set_min_width(0.0);
                    ui.set_max_width(available.max(1.0));
                    ui.spacing_mut().item_spacing = egui::vec2(GAP, GAP);
                    for (row_index, row_items) in queue_items.chunks(columns).enumerate() {
                        let row_start = row_index * columns;
                        ui.horizontal(|ui| {
                            for (column_index, path) in row_items.iter().enumerate() {
                                let index = row_start + column_index;
                                let name = path
                                    .file_name()
                                    .unwrap_or_default()
                                    .to_string_lossy()
                                    .into_owned();
                                let label = if path.exists() {
                                    name
                                } else {
                                    format!("⚠ {name}")
                                };
                                let key = format!("file:{}", absolute_path(path).display());

                                // Card (thumbnail + label) and queue controls,
                                // stacked vertically and centered under each other.
                                let mut card_clicked = false;
                                ui.allocate_ui_with_layout(
                                    egui::vec2(card_size, card_height),
                                    egui::Layout::centered_and_justified(egui::Direction::TopDown),
                                    |ui| {
                                        card_clicked = self.render_thumbnail_card(
                                            ui,
                                            path,
                                            &key,
                                            &label,
                                            false,
                                            false,
                                            card_size,
                                            entry_size,
                                            Some(index),
                                            1,
                                            None,
                                            ctx,
                                        );
                                        // Queue controls overlay the cell: vertically centered at far right in compact mode,
                                        // or across the thumbnail's top-right corner at larger sizes.
                                        let compact = entry_size < COMPACT_ENTRY_SIZE_THRESHOLD;
                                        let rect = ui.min_rect();
                                        let bw = if compact { 25.0 } else { 26.0 };
                                        let bh = if compact { 22.0 } else { 24.0 };
                                        let gap = 2.0;
                                        for (n, (icon, tooltip, action)) in [
                                            (SvgIcon::NavigationPrevious, "Move up", -1isize),
                                            (SvgIcon::NavigationNext, "Move down", 1isize),
                                            (SvgIcon::ContextDelete, "Remove from queue", 2isize),
                                        ]
                                        .into_iter()
                                        .enumerate()
                                        {
                                            let button_rect = if compact {
                                                egui::Rect::from_min_size(
                                                    egui::pos2(
                                                        rect.right() - 3.0 * bw - 2.0 * gap - 3.0
                                                            + n as f32 * (bw + gap),
                                                        rect.center().y - bh * 0.5,
                                                    ),
                                                    egui::vec2(bw, bh),
                                                )
                                            } else {
                                                egui::Rect::from_min_size(
                                                    egui::pos2(
                                                        rect.right()
                                                            - (3.0 - n as f32) * (bw + gap),
                                                        rect.top() + 4.0,
                                                    ),
                                                    egui::vec2(bw, bh),
                                                )
                                            };
                                            if ui
                                                .put(
                                                    button_rect,
                                                    crate::app::ui::AppButton::icon_only(icon, tooltip)
                                                        .compact()
                                                        .width_multiplier(
                                                            crate::app::constants::BTN_COMPACT_ICON_ONLY_WIDTH_MULTIPLIER,
                                                        )
                                                        .min_size(egui::vec2(bw, bh))
                                                        .icon_size_multiplier(0.62)
                                                        .tooltip(tooltip),
                                                )
                                                .clicked()
                                            {
                                                if action == 2 {
                                                    remove_index = Some(index);
                                                } else {
                                                    move_action = Some((index, action));
                                                }
                                            }
                                        }
                                    },
                                );
                                if card_clicked {
                                    open_index = Some(index);
                                }
                            }
                        });
                    }
                });
            if let Some(index) = remove_index {
                self.queue_paths.remove(index);
            }
            if let Some((index, delta)) = move_action {
                let target = index as isize + delta;
                if target >= 0 && (target as usize) < self.queue_paths.len() {
                    self.queue_paths.swap(index, target as usize);
                }
            }
            if let Some(index) = open_index
                && let Some(path) = self.queue_paths.get(index).cloned()
            {
                if path.is_dir() {
                    self.show_folder_contents(&path, ctx);
                } else {
                    self.open_queue_in_viewer_at(ctx, index);
                }
            }
        }
        if let Some(status) = self.queue_status.as_deref() {
            ui.separator();
            ui.label(status);
        }

        if let Some((paths, root)) = self.queue_import_prompt.clone() {
            egui::Window::new("Import saved queue")
                .collapsible(false)
                .resizable(false)
                .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
                .show(ctx, |ui| {
                    ui.label(format!("The .jvq file contains {} item(s).", paths.len()));
                    ui.label("Add appends unique items; Replace discards the current queue.");
                    ui.horizontal_wrapped(|ui| {
                        if crate::app::ui::button(ui, "Add to queue").clicked() {
                            let mut added = 0;
                            for path in &paths {
                                added += usize::from(self.add_queue_path(path.clone()));
                            }
                            if self.queue_root.is_none() {
                                self.queue_root = root.clone();
                            }
                            self.queue_status =
                                Some(format!("Added {added} item(s) from saved queue."));
                            self.queue_import_prompt = None;
                        }
                        if crate::app::ui::button(ui, "Replace queue").clicked() {
                            self.queue_paths = paths.clone();
                            self.queue_root = root.clone();
                            self.queue_mode = false;
                            self.queue_status = Some(format!(
                                "Replaced queue with {} item(s).",
                                self.queue_paths.len()
                            ));
                            self.queue_import_prompt = None;
                        }
                        if crate::app::ui::button(ui, "Cancel").clicked() {
                            self.queue_import_prompt = None;
                        }
                    });
                });
        }
    }

    pub fn render_favorites_sidebar(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        self.ensure_favorites_loaded();
        // Keep the header, controls, and first card row visually connected;
        // the default theme spacing leaves an unnecessarily large gap here.
        ui.spacing_mut().item_spacing.y = 2.0;
        self.queue_drop_rect = Some(ui.available_rect_before_wrap());
        ui.heading("Favorites");
        ui.label(format!("{} saved item(s)", self.favorite_paths.len()));
        let mut entry_size = self.settings_manager.get().favorites_entry_size;
        ui.horizontal_wrapped(|ui| {
            ui.label("Entry size");
            if ui
                .add(crate::ui_theme::BorderedSlider::new(
                    egui::Slider::new(&mut entry_size, 64.0..=240.0)
                        .show_value(false)
                        .step_by(8.0),
                ))
                .changed()
            {
                let _ = self
                    .settings_manager
                    .update(|settings| settings.favorites_entry_size = entry_size);
            }
            ui.label(if entry_size < COMPACT_ENTRY_SIZE_THRESHOLD {
                "Compact"
            } else if entry_size < 176.0 {
                "Medium"
            } else {
                "Large"
            });
        });
        ui.horizontal_wrapped(|ui| {
            let favorite_icon = crate::app::ui::favorite_svg_icon(
                &self.settings_manager.get().favorite_icon_style,
                false,
            );
            if sidebar_icon_button(ui, favorite_icon, "Add current image to Favorites") {
                self.add_current_image_to_favorites();
            }
            if sidebar_icon_button(ui, SvgIcon::OpenFile, "Add files to Favorites…")
                && let Some(paths) = rfd::FileDialog::new().pick_files()
            {
                for path in paths {
                    self.add_favorite_path(path);
                }
            }
            if sidebar_icon_button(ui, SvgIcon::OpenFolder, "Save a folder as one favorite entry…")
                && let Some(path) = rfd::FileDialog::new().pick_folder()
            {
                self.add_favorite_path(path);
            }
            if sidebar_icon_button_enabled(
                ui,
                SvgIcon::Masonry,
                "Open Favorites in Masonry",
                !self.favorite_paths.is_empty(),
            )
            {
                let paths = self.favorite_paths.clone();
                self.open_masonry_from_paths(&paths, "Masonry · Favorites");
            }
        });
        // The list begins directly below the action row; inter-widget spacing
        // inside the preceding toolbar should not leak into the scroll region.
        ui.spacing_mut().item_spacing.y = 0.0;
        if self.favorite_paths.is_empty() {
            ui.label("No favorites yet. Right-click an image in Browse or Queue to add it here.");
            return;
        }
        let items = self.favorite_paths.clone();
        let available = ui.available_width().max(1.0);
        let (columns, card_size) =
            fit_cards(available, self.settings_manager.get().favorites_entry_size);
        let card_height = entry_card_height(card_size, entry_size);
        egui::ScrollArea::both()
            .id_salt("favorites_sidebar_items")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.set_min_width(0.0);
                ui.set_max_width(available.max(1.0));
                ui.spacing_mut().item_spacing = egui::vec2(GAP, GAP);
                for (row_index, row_items) in items.chunks(columns).enumerate() {
                    let row_start = row_index * columns;
                    ui.horizontal(|ui| {
                        for (column_index, path) in row_items.iter().enumerate() {
                            let index = row_start + column_index;
                            let name = path
                                .file_name()
                                .unwrap_or_default()
                                .to_string_lossy()
                                .into_owned();
                            let label = if path.exists() {
                                name
                            } else {
                                format!("⚠ {name}")
                            };
                            let key = format!("file:{}", absolute_path(path).display());
                            let mut clicked = false;
                            ui.allocate_ui_with_layout(
                                egui::vec2(card_size, card_height),
                                egui::Layout::centered_and_justified(egui::Direction::TopDown),
                                |ui| {
                                    clicked = self.render_thumbnail_card(
                                        ui,
                                        path,
                                        &key,
                                        &label,
                                        false,
                                        false,
                                        card_size,
                                        entry_size,
                                        Some(index),
                                        2,
                                        None,
                                        ctx,
                                    );
                                },
                            );
                            if clicked {
                                if path.is_dir() {
                                    self.show_folder_contents(path, ctx);
                                } else if path.is_file() {
                                    if self.prepare_for_image_change(
                                        "Save or discard unsaved edits before opening favorites.",
                                    ) {
                                        let mut favorite_entries = Vec::new();
                                        let mut selected_index = 0usize;
                                        for favorite in &self.favorite_paths {
                                            if paths_equal(favorite, path) {
                                                selected_index = favorite_entries.len();
                                            }
                                            if favorite.is_dir() {
                                                favorite_entries.extend(
                                                    actions::collect_folder_images(favorite)
                                                        .into_iter()
                                                        .map(
                                                            crate::imaging::entry::ImageEntry::File,
                                                        ),
                                                );
                                            } else {
                                                favorite_entries.push(
                                                    crate::imaging::entry::ImageEntry::File(
                                                        favorite.clone(),
                                                    ),
                                                );
                                            }
                                        }
                                        if !favorite_entries.is_empty() {
                                            // Selecting a favorite is an explicit request to
                                            // open it in the main Viewer. Home is hosted by the
                                            // primary Viewer tab, so make that tab active and
                                            // hide Home before replacing its collection.
                                            self.activate_primary_viewer_tab();
                                            self.queue_mode = false;
                                            self.current_directory = path
                                                .parent()
                                                .map(std::path::Path::to_path_buf);
                                            self.zoom = 1.0;
                                            self.pan = egui::Vec2::ZERO;
                                            self.b_fit_to_window = true;
                                            self.b_zoom_used = false;
                                            self.set_image_entries(
                                                favorite_entries,
                                                selected_index,
                                            );

                                            // Keep the primary tab snapshot aligned with the
                                            // collection displayed by the shared Viewer renderer.
                                            if let Some(viewer_tab) = self.workspace.active_tab_mut()
                                                && viewer_tab.kind
                                                    == crate::app::workspace::WorkspaceTabKind::Viewer
                                            {
                                                viewer_tab.entries = self.image_entries.clone();
                                                viewer_tab.current_index = self.current_index;
                                                viewer_tab.directory =
                                                    self.current_directory.clone();
                                                viewer_tab.zoom = 1.0;
                                                viewer_tab.pan = egui::Vec2::ZERO;
                                                viewer_tab.fit_to_window = true;
                                                viewer_tab.zoom_used = false;
                                            }

                                            self.sync_current_entry_after_collection_change(ctx);
                                            self.queue_status =
                                                Some("Opened favorites in the viewer.".into());
                                        }
                                    }
                                } else {
                                    self.queue_status =
                                        Some("This favorite item is unavailable.".into());
                                }
                            }
                        }
                    });
                }
            });
    }

    /// Add dropped files to the queue without changing the current viewer contents.
    pub fn add_dropped_paths_to_queue(&mut self, paths: Vec<PathBuf>) {
        let mut added = 0;
        let mut ignored = 0;
        for path in paths {
            if path.is_dir() {
                added += usize::from(self.add_queue_path(path));
            } else if path.is_file() && is_supported_image(&path) {
                added += usize::from(self.add_queue_path(path));
            } else {
                ignored += 1;
            }
        }
        self.queue_status = Some(if ignored == 0 {
            format!("Added {added} dropped item(s) to the queue.")
        } else {
            format!("Added {added} image(s); ignored {ignored} unsupported item(s).")
        });
    }
}
