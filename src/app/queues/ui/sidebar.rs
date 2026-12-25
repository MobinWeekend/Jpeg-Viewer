//! Queue and favorites tab content.
use super::layout::{
    COMPACT_ENTRY_SIZE_THRESHOLD, entry_card_height, fit_cards, virtual_card_grid,
};
use crate::app::queues::storage::absolute_path;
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
    /// Position of the image on screen while the Viewer is playing the queue.
    fn current_queue_index(&self) -> Option<usize> {
        let current = self
            .current_image_path
            .as_ref()
            .filter(|_| self.queue_mode)?;
        self.queue_paths
            .iter()
            .position(|path| crate::app::queues::storage::paths_equal(path, current))
    }

    /// Title, main actions and view options. Returns the chosen entry size.
    fn queue_header(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) -> f32 {
        let count = self.queue_paths.len();
        ui.horizontal(|ui| {
            ui.heading("Queue");
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let more = ui
                    .button("⋯")
                    .on_hover_text("Save, load and manage the queue");
                egui::Popup::menu(&more).show(|ui| self.queue_more_menu(ui, ctx));
            });
        });
        let items = if count == 1 { "item" } else { "items" };
        match self.current_queue_index() {
            Some(index) => ui.weak(format!("{count} {items} · viewing {}", index + 1)),
            None => ui.weak(format!("{count} {items}")),
        };

        ui.horizontal_wrapped(|ui| {
            let any = count > 0;
            if ui
                .add_enabled(any, egui::Button::new("▶ Play").selected(self.queue_mode))
                .on_hover_text("Open the queue in the Viewer")
                .clicked()
            {
                self.open_queue_in_viewer(ctx);
            }
            let add = ui.button("➕ Add ⏷");
            egui::Popup::menu(&add).show(|ui| self.queue_add_menu(ui));
            if ui
                .add_enabled(any, egui::Button::new("Masonry"))
                .on_hover_text("Show the queue as a picture wall")
                .clicked()
            {
                let paths = self.queue_paths.clone();
                self.open_masonry_from_paths(&paths, "Masonry · Queue");
            }
        });

        let mut entry_size = self.settings_manager.get().queue_entry_size;
        ui.horizontal(|ui| {
            ui.label("Size");
            let slider = egui::Slider::new(&mut entry_size, 64.0..=240.0)
                .show_value(false)
                .step_by(8.0);
            if ui
                .add(crate::ui_theme::BorderedSlider::new(slider))
                .changed()
            {
                let _ = self
                    .settings_manager
                    .update(|settings| settings.queue_entry_size = entry_size);
            }
        });
        crate::ui_theme::switch(ui, &mut self.queue_repeat, "Repeat queue");
        ui.separator();
        entry_size
    }

    fn queue_add_menu(&mut self, ui: &mut egui::Ui) {
        if ui.button("Current image").clicked() {
            self.add_current_image_to_queue();
        }
        if ui.button("All images in Browse").clicked() {
            self.add_current_folder_images();
        }
        if ui.button("Files…").clicked()
            && let Some(paths) = rfd::FileDialog::new().pick_files()
        {
            let mut added = 0;
            for path in paths {
                added += usize::from(self.add_queue_path(path));
            }
            self.queue_status = Some(format!("Added {added} file(s)."));
        }
        if ui.button("Images from a folder and subfolders…").clicked()
            && let Some(path) = rfd::FileDialog::new().pick_folder()
        {
            let added = self.add_folder_recursively(&path);
            self.queue_status = Some(format!("Added {added} image(s) from folder tree."));
        }
        if ui.button("A folder as one entry…").clicked()
            && let Some(path) = rfd::FileDialog::new().pick_folder()
        {
            self.queue_status = Some(if self.add_queue_path(path) {
                "Added folder as one queue entry.".into()
            } else {
                "Folder is already in the queue.".into()
            });
        }
    }

    fn queue_more_menu(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let any = !self.queue_paths.is_empty();
        if ui.button("Load queue…").clicked() {
            self.load_queue_dialog();
        }
        if ui.button("Save queue…").clicked() {
            self.save_queue_dialog();
        }
        if ui
            .add_enabled(any, egui::Button::new("Export paths…"))
            .clicked()
        {
            self.export_queue_paths();
        }
        ui.separator();
        if ui.button("Back to previous view").clicked() {
            self.return_to_previous_view(ctx);
        }
        if ui
            .add_enabled(any, egui::Button::new("Relocate missing files…"))
            .clicked()
        {
            self.remap_missing_queue_root();
        }
        if ui
            .add_enabled(any, egui::Button::new("Remove unavailable items"))
            .clicked()
        {
            let before = self.queue_paths.len();
            self.queue_paths.retain(|path| path.exists());
            self.queue_status = Some(format!(
                "Removed {} unavailable item(s).",
                before - self.queue_paths.len()
            ));
        }
        ui.separator();
        if ui
            .add_enabled(any, egui::Button::new("Clear queue"))
            .clicked()
        {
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
    }

    fn queue_empty_state(&mut self, ui: &mut egui::Ui) {
        ui.vertical_centered(|ui| {
            ui.add_space(24.0);
            ui.strong("Your queue is empty");
            ui.weak("Collect images from anywhere, then play them in order.");
            ui.add_space(8.0);
            if ui.button("Add current image").clicked() {
                self.add_current_image_to_queue();
            }
            if ui.button("Add all images in Browse").clicked() {
                self.add_current_folder_images();
            }
            ui.add_space(8.0);
            ui.weak("You can also drop files here.");
        });
    }

    pub fn render_queue_sidebar(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        // Remember the active queue pane's bounds so external drops can be routed
        // to the queue without changing drops elsewhere in the application.
        self.queue_drop_rect = Some(ui.available_rect_before_wrap());

        let entry_size = self.queue_header(ui, ctx);

        if self.queue_paths.is_empty() {
            self.queue_empty_state(ui);
        } else {
            let mut remove_index = None;
            let mut move_action: Option<(usize, isize)> = None;
            let mut open_index = None;

            // Dynamic sizing — same logic as the Browse sidebar.
            let available = ui.available_width().max(1.0);
            let (columns, card_size) =
                fit_cards(available, self.settings_manager.get().queue_entry_size);
            ui.spacing_mut().item_spacing.y = 0.0;

            let card_height = entry_card_height(card_size, entry_size);
            let current = self.current_queue_index();
            let last_current_id = egui::Id::unique("queue_sidebar_last_current");
            let follow_current =
                ui.data(|data| data.get_temp::<Option<usize>>(last_current_id)) != Some(current);
            ui.data_mut(|data| data.insert_temp(last_current_id, current));
            virtual_card_grid(
                ui,
                "queue_sidebar_items",
                (self.queue_paths.len(), columns, card_height),
                current.filter(|_| follow_current),
                |ui, range| {
                    // Copy just this row: card menus may edit the queue.
                    let end = range.end.min(self.queue_paths.len());
                    let row_items = self.queue_paths[range.start.min(end)..end].to_vec();
                    for (column_index, path) in row_items.iter().enumerate() {
                        let index = range.start + column_index;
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
                        let is_current = current == Some(index);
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
                                    is_current,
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
                                // Controls appear on the card under the pointer only.
                                let show = ui.rect_contains_pointer(rect);
                                for (n, (label, tooltip, action)) in [
                                    ("⏶", "Move up", -1isize),
                                    ("⏷", "Move down", 1isize),
                                    ("✕", "Remove from queue", 2isize),
                                ]
                                .into_iter()
                                .enumerate()
                                .filter(|_| show)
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
                                                rect.right() - (3.0 - n as f32) * (bw + gap),
                                                rect.top() + 4.0,
                                            ),
                                            egui::vec2(bw, bh),
                                        )
                                    };
                                    if ui
                                        .put(
                                            button_rect,
                                            egui::Button::new(label).min_size(egui::vec2(bw, bh)),
                                        )
                                        .on_hover_text(tooltip)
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
                },
            );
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
        if let Some((paths, root)) = self.queue_import_prompt.clone() {
            egui::Window::new("Import saved queue")
                .collapsible(false)
                .resizable(false)
                .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
                .constrain_to(crate::app::ui::main_window_surface_rect(ctx))
                .max_size(crate::app::ui::main_window_surface_rect(ctx).size())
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
            if sidebar_icon_button(
                ui,
                SvgIcon::OpenFolder,
                "Save a folder as one favorite entry…",
            ) && let Some(path) = rfd::FileDialog::new().pick_folder()
            {
                self.add_favorite_path(path);
            }
            if sidebar_icon_button_enabled(
                ui,
                SvgIcon::Masonry,
                "Open Favorites in Masonry",
                !self.favorite_paths.is_empty(),
            ) {
                let paths = crate::imaging::visibility::visible_paths(&self.favorite_paths);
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
        let available = ui.available_width().max(1.0);
        let (columns, card_size) =
            fit_cards(available, self.settings_manager.get().favorites_entry_size);
        let card_height = entry_card_height(card_size, entry_size);
        let shown = crate::imaging::visibility::visible_paths(&self.favorite_paths);
        virtual_card_grid(
            ui,
            "favorites_sidebar_items",
            (shown.len(), columns, card_height),
            None,
            |ui, range| {
                let end = range.end.min(shown.len());
                let row_items = shown[range.start.min(end)..end].to_vec();
                for path in row_items.iter() {
                    // Reorder and remove act on the saved list, not the filtered one.
                    let Some(index) = self.favorite_paths.iter().position(|p| p == path) else {
                        continue;
                    };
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
                            self.open_favorites_in_viewer(path.to_path_buf(), ctx);
                        } else {
                            self.queue_status = Some("This favorite item is unavailable.".into());
                        }
                    }
                }
            },
        );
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
