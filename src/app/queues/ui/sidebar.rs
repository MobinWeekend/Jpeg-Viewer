//! Queue and favorites tab content.
use super::layout::{
    COMPACT_ENTRY_SIZE_THRESHOLD, entry_card_height, fit_cards, virtual_card_grid,
};
use crate::app::queues::storage::absolute_path;
use crate::app::types::ViewerApp;
use crate::app::ui::SvgIcon;
use crate::imaging::helpers::is_supported_image;
use eframe::egui;
use std::path::{Path, PathBuf};

/// Keep the persisted queue intact while deriving the entries that the sidebar
/// is allowed to display. A queue file matching the currently viewed image
/// remains available, matching the playback exception for a picked item.
fn filter_queue_entries(
    paths: &[PathBuf],
    current_index: Option<usize>,
    mut is_visible: impl FnMut(&Path) -> bool,
) -> Vec<(usize, PathBuf)> {
    let mut visible = Vec::new();
    for (index, path) in paths.iter().enumerate() {
        if current_index == Some(index) || is_visible(path) {
            visible.push((index, path.clone()));
        }
    }
    visible
}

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
        if !self.queue_mode {
            return None;
        }
        let current = self
            .image_entries
            .get(self.current_index)?
            .visibility_path();
        self.queue_paths
            .iter()
            .position(|path| crate::app::queues::storage::paths_equal(path, current))
    }

    /// Title, main actions and view options. Returns the chosen entry size.
    fn queue_header(
        &mut self,
        ui: &mut egui::Ui,
        ctx: &egui::Context,
        visible_count: usize,
    ) -> f32 {
        let count = self.queue_paths.len();
        let excluded_count = count.saturating_sub(visible_count);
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
            Some(index) if excluded_count > 0 => ui.weak(format!(
                "{visible_count} visible · {excluded_count} hidden · {count} saved {items} · viewing {}",
                index + 1
            )),
            Some(index) => ui.weak(format!("{count} {items} · viewing {}", index + 1)),
            None if excluded_count > 0 => ui.weak(format!(
                "{visible_count} visible · {excluded_count} hidden by visibility rules · {count} saved {items}"
            )),
            None => ui.weak(format!("{count} {items}")),
        };

        ui.horizontal_wrapped(|ui| {
            let any = visible_count > 0;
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
                let paths = self
                    .queue_paths
                    .iter()
                    .filter(|path| crate::imaging::visibility::is_path_visible(path))
                    .cloned()
                    .collect::<Vec<_>>();
                if !paths.is_empty() {
                    self.open_masonry_from_paths(&paths, "Masonry · Queue");
                }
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

        let visible_count = self
            .queue_paths
            .iter()
            .filter(|path| crate::imaging::visibility::is_in_list(path, crate::imaging::visibility::ListKind::Queue))
            .count();
        let entry_size = self.queue_header(ui, ctx, visible_count);

        // The queue header's management menu can load, relocate or clear
        // entries. Derive the displayed rows after that UI has had a chance to
        // change the saved queue.
        let current = self.current_queue_index();
        let visible_entries = filter_queue_entries(
            &self.queue_paths,
            current,
            |path| crate::imaging::visibility::is_in_list(path, crate::imaging::visibility::ListKind::Queue),
        );

        if self.queue_paths.is_empty() {
            self.queue_empty_state(ui);
        } else if visible_entries.is_empty() {
            ui.vertical_centered(|ui| {
                ui.add_space(24.0);
                ui.strong("All queue entries are hidden");
                ui.weak("The entries are still saved in the queue. Change the visibility rules to show them.");
            });
        } else {
            let mut remove_index = None;
            let mut move_action: Option<(usize, usize)> = None;
            let mut open_index = None;

            // Dynamic sizing — same logic as the Browse sidebar.
            let available = ui.available_width().max(1.0);
            let (columns, card_size) =
                fit_cards(available, self.settings_manager.get().queue_entry_size);
            ui.spacing_mut().item_spacing.y = 0.0;

            let card_height = entry_card_height(card_size, entry_size);
            let current_visible_index = current.and_then(|index| {
                visible_entries
                    .iter()
                    .position(|(queue_index, _)| *queue_index == index)
            });
            let last_current_id = egui::Id::unique("queue_sidebar_last_current");
            let follow_current =
                ui.data(|data| data.get_temp::<Option<usize>>(last_current_id))
                    != Some(current_visible_index);
            ui.data_mut(|data| data.insert_temp(last_current_id, current_visible_index));
            virtual_card_grid(
                ui,
                "queue_sidebar_items",
                (visible_entries.len(), columns, card_height),
                current_visible_index.filter(|_| follow_current),
                |ui, range| {
                    // Copy just this row: card menus may edit the queue.
                    let end = range.end.min(visible_entries.len());
                    let row_items = visible_entries[range.start.min(end)..end].to_vec();
                    for (column_index, (index, path)) in row_items.iter().enumerate() {
                        let visible_index = range.start + column_index;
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
                        let is_current = current == Some(*index);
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
                                    Some(*index),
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
                                let previous_visible = visible_index
                                    .checked_sub(1)
                                    .and_then(|position| visible_entries.get(position))
                                    .map(|(queue_index, _)| *queue_index);
                                let next_visible = visible_entries
                                    .get(visible_index + 1)
                                    .map(|(queue_index, _)| *queue_index);
                                for (n, (label, tooltip, action)) in [
                                    (
                                        "⏶",
                                        "Move up",
                                        previous_visible.map(|target| (0, target)),
                                    ),
                                    (
                                        "⏷",
                                        "Move down",
                                        next_visible.map(|target| (1, target)),
                                    ),
                                    ("✕", "Remove from queue", Some((2, *index))),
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
                                        if let Some((kind, target)) = action {
                                            if kind == 2 {
                                                remove_index = Some(*index);
                                            } else {
                                                move_action = Some((*index, target));
                                            }
                                        }
                                    }
                                }
                            },
                        );
                        if card_clicked {
                            open_index = Some(*index);
                        }
                    }
                },
            );
            if let Some(index) = remove_index {
                self.queue_paths.remove(index);
            }
            if let Some((index, target_index)) = move_action {
                if index < self.queue_paths.len() && target_index < self.queue_paths.len() {
                    self.queue_paths.swap(index, target_index);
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
        let shown = crate::imaging::visibility::paths_in(&self.favorite_paths, crate::imaging::visibility::ListKind::Favorites);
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
            } else if path.is_file()
                && (is_supported_image(&path) || crate::imaging::helpers::is_supported_archive(&path))
            {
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

#[cfg(test)]
mod tests {
    use super::filter_queue_entries;
    use std::path::PathBuf;

    #[test]
    fn queue_sidebar_filters_hidden_entries_without_changing_saved_indices() {
        let paths = [
            PathBuf::from("visible-a.jpg"),
            PathBuf::from("hidden.jpg"),
            PathBuf::from("visible-b.jpg"),
        ];

        let shown = filter_queue_entries(&paths, None, |path| {
            path.file_name().and_then(|name| name.to_str()) != Some("hidden.jpg")
        });

        assert_eq!(
            shown.iter().map(|(index, _)| *index).collect::<Vec<_>>(),
            vec![0, 2]
        );
        assert_eq!(paths[1], PathBuf::from("hidden.jpg"));
    }

    #[test]
    fn queue_sidebar_keeps_the_explicitly_viewed_hidden_entry() {
        let paths = [
            PathBuf::from("hidden.jpg"),
            PathBuf::from("visible.jpg"),
        ];

        let shown = filter_queue_entries(&paths, Some(0), |_| false);

        assert_eq!(shown, vec![(0, PathBuf::from("hidden.jpg"))]);
    }
}
