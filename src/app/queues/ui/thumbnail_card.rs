//! Custom-painted thumbnail cards used by Browse, Queue, and Favorites.
use super::layout::{COMPACT_ENTRY_SIZE_THRESHOLD, entry_card_height, middle_ellipsis_to_width};
use crate::app::queues::{
    SIDEBAR_CURRENT_PRIORITY, SIDEBAR_HOVER_PRIORITY, SIDEBAR_VISIBLE_PRIORITY,
};
use crate::app::types::ViewerApp;
use crate::imaging::entry::ImageEntry;
use crate::ui_theme::scaled_text_size;
use eframe::egui;
use std::path::Path;

fn render_visibility_context_menu(ui: &mut egui::Ui, path: &Path) {
    if crate::imaging::helpers::is_supported_archive(path) {
        crate::app::tag_badges::menu_with_title(
            ui,
            "Hide this archive under",
            &[path.to_path_buf()],
        );
    } else {
        crate::app::tag_badges::menu(ui, &[path.to_path_buf()]);
    }
}

impl ViewerApp {
    fn archive_card_menu(
        &mut self,
        ui: &mut egui::Ui,
        entry: &ImageEntry,
        name: &str,
        browse_index: Option<usize>,
        browse_tab_id: Option<u64>,
        ctx: &egui::Context,
    ) {
        use crate::app::ui::AppMenu;
        if AppMenu::item(ui, "Open image").clicked() {
            if let Some(tab_id) = browse_tab_id {
                self.request_activate_workspace_tab(tab_id, ctx);
            } else if let Some(index) = browse_index {
                self.open_primary_viewer_at_index(ctx, index);
            }
            ui.close();
        }
        if AppMenu::item(ui, "Open in New Tab").clicked() {
            self.open_entry_in_image_tab(entry.clone(), true, ctx);
            ui.close();
        }
        if AppMenu::item(ui, "Share…").clicked() {
            self.share_entry(entry);
            ui.close();
        }
        if AppMenu::item(ui, "Copy entry name").clicked() {
            self.queue_status = Some(
                match arboard::Clipboard::new()
                    .and_then(|mut clipboard| clipboard.set_text(name.to_owned()))
                {
                    Ok(()) => "Copied archive entry name.".into(),
                    Err(error) => format!("Could not copy name: {error}"),
                },
            );
            ui.close();
        }
        let archive = entry.visibility_path();
        if AppMenu::item(ui, "Open containing archive").clicked() {
            if let Err(error) = open::that(archive) {
                self.queue_status = Some(format!("Could not open archive: {error}"));
            }
            ui.close();
        }
        crate::app::tag_badges::menu_with_title(
            ui,
            "Hide this archive under",
            &[archive.to_path_buf()],
        );
    }

    pub fn render_thumbnail_card(
        &mut self,
        ui: &mut egui::Ui,
        path: &Path,
        key: &str,
        label: &str,
        selected: bool,
        thumbnail_width: f32,
        entry_size: f32,
        context_index: Option<usize>,
        context_mode: u8,
        browse_tab_id: Option<u64>,
        ctx: &egui::Context,
    ) -> bool {
        self.render_card(
            ui,
            path,
            None,
            key,
            label,
            selected,
            thumbnail_width,
            entry_size,
            context_index,
            context_mode,
            browse_tab_id,
            ctx,
        )
    }

    /// The Browse card for an image inside an archive. It shares the file
    /// card's frame, badge and sizing; only the preview source and menu differ.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn render_archive_card(
        &mut self,
        ui: &mut egui::Ui,
        entry: &ImageEntry,
        label: &str,
        selected: bool,
        thumbnail_width: f32,
        entry_size: f32,
        context_index: Option<usize>,
        browse_tab_id: Option<u64>,
        ctx: &egui::Context,
    ) -> bool {
        self.render_card(
            ui,
            entry.visibility_path(),
            Some(entry),
            &entry.get_id(),
            label,
            selected,
            thumbnail_width,
            entry_size,
            context_index,
            0,
            browse_tab_id,
            ctx,
        )
    }

    /// `member` is set for archive members, and `path` is then the archive.
    #[allow(clippy::too_many_arguments)]
    fn render_card(
        &mut self,
        ui: &mut egui::Ui,
        path: &Path,
        member: Option<&ImageEntry>,
        key: &str,
        label: &str,
        selected: bool,
        thumbnail_width: f32,
        entry_size: f32,
        context_index: Option<usize>,
        context_mode: u8,
        browse_tab_id: Option<u64>,
        ctx: &egui::Context,
    ) -> bool {
        let card_width = thumbnail_width.max(1.0);
        let compact = entry_size < COMPACT_ENTRY_SIZE_THRESHOLD;
        let label_height = if compact {
            0.0
        } else {
            (card_width * 0.24).clamp(28.0, 48.0)
        };
        // Keep the renderer and its parent grid allocation on identical geometry.
        let card_height = entry_card_height(card_width, entry_size);
        let (cell_rect, response) = ui.allocate_exact_size(
            egui::vec2(card_width, card_height),
            egui::Sense::click_and_drag(),
        );
        let visuals = ui.visuals().clone();
        // Short hover animation adds depth without changing layout or hitboxes.
        let hover_t = ctx.animate_bool_with_time(
            egui::Id::unique(("thumbnail-card-hover", key)),
            response.hovered(),
            0.10,
        );
        let painter = ui.painter();
        let inner = cell_rect.shrink(3.0);
        let image_rect = if compact {
            let number_width = if context_index.is_some() { 20.0 } else { 0.0 };
            let image_size = (card_height - 4.0).clamp(12.0, 58.0);
            let image_left =
                (inner.left() + number_width + if number_width > 0.0 { 4.0 } else { 0.0 })
                    .min(inner.right());
            egui::Rect::from_min_size(
                egui::pos2(image_left, inner.center().y - image_size * 0.5),
                egui::vec2(
                    image_size.min((inner.right() - image_left).max(1.0)),
                    image_size,
                ),
            )
        } else {
            egui::Rect::from_min_max(
                inner.min,
                egui::pos2(
                    inner.max.x,
                    (inner.max.y - label_height).max(inner.min.y + 1.0),
                ),
            )
        };
        // Request enough pixels for the actual thumbnail viewport, including
        // compact rows and HiDPI displays, instead of assuming every preview
        // has the same resolution regardless of its rendered size.
        let target_thumbnail_size = crate::app::queues::thumbnail_request_size(image_rect, ctx);
        let cached_thumbnail = self.get_shared_thumbnail(key, target_thumbnail_size);
        // An archive shows its own icon; an image inside one shows a preview.
        let is_archive = member.is_none() && crate::imaging::helpers::is_supported_archive(path);
        let needs_thumbnail_upgrade = !path.is_dir()
            && !is_archive
            && !self.has_shared_thumbnail_at_least(key, target_thumbnail_size);

        let card_corner_radius = crate::ui_theme::widget_corner_radius(ui.ctx());
        if hover_t > 0.01 || selected {
            let shadow_alpha = (hover_t * 34.0).round() as u8;
            if shadow_alpha > 0 {
                painter.rect_filled(
                    cell_rect.translate(egui::vec2(0.0, 2.0 + hover_t)),
                    card_corner_radius,
                    egui::Color32::from_black_alpha(shadow_alpha),
                );
            }
        }
        let card_fill = if selected {
            visuals.selection.bg_fill
        } else if hover_t > 0.01 {
            visuals.widgets.hovered.bg_fill
        } else {
            visuals.widgets.noninteractive.bg_fill
        };
        painter.rect_filled(cell_rect, card_corner_radius, card_fill);
        // Thumbnail/card labels are custom-painted rather than standard egui labels,
        // so egui's widget foreground resolver cannot adjust them for the selected or
        // hovered fill. Derive their foreground from the fill actually painted here.
        let card_text_color = crate::ui_theme::contrast_foreground(card_fill);
        let card_weak_text_color = if crate::ui_theme::contrast_prefers_light_text(card_fill) {
            egui::Color32::from_rgb(220, 225, 232)
        } else {
            egui::Color32::from_rgb(78, 82, 88)
        };

        let image_visible = ui.is_rect_visible(image_rect);
        if image_visible && !path.is_dir() && !is_archive {
            self.sidebar_visible_sources.insert(key.to_owned());
            // The archive request checks the cached resolution itself.
            if needs_thumbnail_upgrade || member.is_some() {
                let current_image = selected
                    || self
                        .current_image_path
                        .as_ref()
                        .is_some_and(|current| current == path);
                let priority = if current_image {
                    SIDEBAR_CURRENT_PRIORITY
                } else if response.hovered() {
                    SIDEBAR_HOVER_PRIORITY
                } else {
                    SIDEBAR_VISIBLE_PRIORITY
                };
                match member {
                    Some(entry) => self.request_visible_sidebar_archive_thumbnail(
                        entry.clone(),
                        key.to_string(),
                        target_thumbnail_size,
                        priority,
                        ctx,
                    ),
                    None => self.request_visible_sidebar_thumbnail(
                        path.to_path_buf(),
                        key.to_string(),
                        target_thumbnail_size,
                        priority,
                        ctx,
                    ),
                }
            }
        }

        if path.is_dir() {
            painter.text(
                image_rect.center(),
                egui::Align2::CENTER_CENTER,
                "📁", //folder icon
                egui::FontId::proportional(scaled_text_size(
                    ui.ctx(),
                    if context_mode == 2 {
                        (entry_size * 0.28).clamp(16.0, 56.0)
                    } else {
                        14.0
                    },
                )),
                card_text_color,
            );
        } else if is_archive {
            let icon_size = (image_rect.width().min(image_rect.height()) * 0.62).clamp(16.0, 64.0);
            let icon_rect =
                egui::Rect::from_center_size(image_rect.center(), egui::Vec2::splat(icon_size));
            crate::app::ui::paint_svg_icon(
                ui,
                icon_rect,
                crate::app::ui::SvgIcon::ContextArchive,
                card_text_color,
            );
        } else if let Some(texture) = cached_thumbnail.as_ref() {
            let size = texture.resolution_vec2();
            if size.x.is_finite() && size.y.is_finite() && size.x > 0.0 && size.y > 0.0 {
                let draw_rect = crate::app::queues::thumbnail_fit_rect(image_rect, size.x / size.y);
                egui::Image::from_texture((texture.id(), draw_rect.size()))
                    .fit_to_exact_size(draw_rect.size())
                    .corner_radius(card_corner_radius)
                    .paint_at(ui, draw_rect);
            }
        } else {
            let message = if !path.exists() {
                "Missing"
            } else if self.shared_thumbnail_failed(key, target_thumbnail_size) {
                "No preview"
            } else {
                "Loading…"
            };
            painter.text(
                image_rect.center(),
                egui::Align2::CENTER_CENTER,
                message,
                egui::FontId::proportional(scaled_text_size(ui.ctx(), 11.0)),
                card_weak_text_color,
            );
        }

        crate::app::tag_badges::paint_bar(&painter, image_rect, path);

        if compact {
            let label_left = image_rect.right() + 6.0;
            let text_right = if context_mode == 1 {
                (inner.right() - 82.0).max(label_left)
            } else {
                inner.right()
            };
            let text_rect = egui::Rect::from_min_max(
                egui::pos2(label_left.min(inner.right()), inner.top()),
                egui::pos2(text_right, inner.bottom()),
            );
            painter.text(
                text_rect.left_center(),
                egui::Align2::LEFT_CENTER,
                middle_ellipsis_to_width(
                    ui,
                    label,
                    (text_rect.width() - 4.0).max(0.0),
                    egui::FontId::proportional(scaled_text_size(ui.ctx(), 12.0)),
                ),
                egui::FontId::proportional(scaled_text_size(ui.ctx(), 12.0)),
                card_text_color,
            );
        } else {
            let label_rect =
                egui::Rect::from_min_max(egui::pos2(inner.left(), image_rect.bottom()), inner.max);
            painter.text(
                label_rect.center(),
                egui::Align2::CENTER_CENTER,
                middle_ellipsis_to_width(
                    ui,
                    label,
                    (label_rect.width() - 8.0).max(0.0),
                    egui::FontId::proportional(scaled_text_size(ui.ctx(), 12.0)),
                ),
                egui::FontId::proportional(scaled_text_size(ui.ctx(), 12.0)),
                card_text_color,
            );
        }

        // The position number is painted inside the image area, not in a separate widget.
        if let Some(index) = context_index {
            let badge_size = if compact {
                egui::vec2(18.0, 18.0)
            } else {
                egui::vec2(24.0, 20.0)
            };
            let badge_rect = if compact {
                egui::Rect::from_min_size(
                    egui::pos2(inner.left(), inner.center().y - badge_size.y * 0.5),
                    badge_size,
                )
            } else {
                egui::Rect::from_min_size(image_rect.min + egui::vec2(3.0, 3.0), badge_size)
            };
            painter.rect_filled(
                badge_rect,
                crate::ui_theme::widget_corner_radius(ui.ctx()),
                egui::Color32::from_black_alpha(188),
            );
            painter.text(
                badge_rect.center(),
                egui::Align2::CENTER_CENTER,
                (index + 1).to_string(),
                egui::FontId::proportional(if compact { 10.0 } else { 12.0 }),
                egui::Color32::WHITE,
            );
        }

        if selected {
            painter.rect_stroke(
                cell_rect.shrink(1.0),
                card_corner_radius,
                egui::Stroke::new(2.0_f32, visuals.selection.stroke.color),
                egui::StrokeKind::Inside,
            );
        } else {
            let border_color = if hover_t > 0.01 {
                visuals.widgets.hovered.bg_stroke.color
            } else {
                visuals.widgets.noninteractive.bg_stroke.color
            };
            painter.rect_stroke(
                cell_rect,
                card_corner_radius,
                egui::Stroke::new(1.0 + hover_t * 0.5, border_color),
                egui::StrokeKind::Inside,
            );
        }

        let response = response.on_hover_text(match member {
            Some(_) => format!("{label}\n{}", path.display()),
            None => format!(
                "{}\nClick to select; drag to reorder or into Compare",
                path.display()
            ),
        });
        if response.drag_started() && member.is_none() && path.is_file() {
            // The path is the lightweight drag payload; Compare resolves it to
            // an ImageEntry only when a pane accepts the drop.
            ctx.data_mut(|data| {
                data.insert_temp(
                    egui::Id::unique("jpeg_viewer_compare_drag_entry"),
                    path.to_path_buf(),
                );
            });
        }

        if let Some(entry) = member {
            crate::app::ui::AppMenu::context_menu(&response, |ui| {
                self.archive_card_menu(ui, entry, label, context_index, browse_tab_id, ctx);
            });
        } else if context_mode == 1 || context_mode == 2 {
            crate::app::ui::AppMenu::context_menu(&response, |ui| {
                if path.is_dir() {
                    if crate::app::ui::AppMenu::item(ui, "Show folder contents in Browse").clicked()
                    {
                        self.show_folder_contents(path, ctx);
                        ui.close();
                    }
                    if context_index.is_some()
                        && crate::app::ui::AppMenu::item(ui, "Replace folder entry with its images")
                            .clicked()
                    {
                        let expanded = crate::app::queues::actions::collect_folder_images(path);
                        let index = context_index.unwrap();
                        if context_mode == 1 {
                            self.queue_paths.remove(index);
                            for (offset, item) in expanded.iter().cloned().enumerate() {
                                self.queue_paths
                                    .insert((index + offset).min(self.queue_paths.len()), item);
                            }
                            self.queue_status = Some(format!(
                                "Replaced folder entry with {} image(s).",
                                expanded.len()
                            ));
                        } else if context_mode == 2 {
                            self.favorite_paths.remove(index);
                            for (offset, item) in expanded.iter().cloned().enumerate() {
                                self.favorite_paths
                                    .insert((index + offset).min(self.favorite_paths.len()), item);
                            }
                            self.save_favorites_for_ui();
                        }
                        ui.close();
                    }
                    crate::app::ui::AppMenu::separator(ui);
                }
                if path.is_file() && crate::app::ui::AppMenu::item(ui, "Open in New Tab").clicked()
                {
                    self.open_entry_in_image_tab(
                        crate::imaging::entry::ImageEntry::File(path.to_path_buf()),
                        true,
                        ctx,
                    );
                    ui.close();
                }
                if path.is_file() && crate::app::ui::AppMenu::item(ui, "Share…").clicked() {
                    let entry_for_share =
                        crate::imaging::entry::ImageEntry::File(path.to_path_buf());
                    self.share_entry(&entry_for_share);
                    ui.close();
                }
                if path.is_file() && crate::app::ui::AppMenu::item(ui, "Compare…").clicked() {
                    self.compare_entry_from_context(crate::imaging::entry::ImageEntry::File(
                        path.to_path_buf(),
                    ));
                    ui.close();
                }
                if crate::app::ui::AppMenu::item(ui, "Open With…").clicked() {
                    if let Err(error) = crate::app::external_open::open_with(path) {
                        self.queue_status =
                            Some(format!("Could not open external application: {error}"));
                    }
                    ui.close();
                }
                if crate::app::ui::AppMenu::item(ui, "Locate in File Manager").clicked() {
                    if let Err(error) = crate::app::external_open::reveal_in_file_manager(path) {
                        self.queue_status = Some(format!("Could not locate file: {error}"));
                    }
                    ui.close();
                }
                if crate::app::ui::AppMenu::item(
                    ui,
                    if path.is_dir() {
                        "Show folder contents"
                    } else {
                        "Open image"
                    },
                )
                .clicked()
                {
                    if path.is_dir() {
                        self.show_folder_contents(path, ctx);
                    } else if context_mode == 0 {
                        if let Some(tab_id) = browse_tab_id {
                            self.request_activate_workspace_tab(tab_id, ctx);
                        } else if let Some(index) = context_index {
                            self.open_primary_viewer_at_index(ctx, index);
                        }
                    } else if context_mode == 1 {
                        if let Some(index) = self
                            .queue_paths
                            .iter()
                            .position(|p| crate::app::queues::storage::paths_equal(p, path))
                        {
                            self.open_queue_in_viewer_at(ctx, index);
                        }
                    } else if self
                        .favorite_paths
                        .iter()
                        .position(|p| crate::app::queues::storage::paths_equal(p, path))
                        .is_some()
                    {
                        self.open_favorites_in_viewer(path.to_path_buf(), ctx);
                    }
                    ui.close();
                }
                if path.is_file() && crate::app::ui::AppMenu::item(ui, "Rename… (F2)").clicked() {
                    self.begin_rename(path);
                    ui.close();
                }
                if let Some(index) = context_index
                    && crate::app::ui::AppMenu::item(ui, "Move to position…").clicked()
                {
                    self.sidebar_number_edit = Some((context_mode, index, (index + 1).to_string()));
                    ui.close();
                }
                if context_mode == 1
                    && crate::app::ui::AppMenu::item(ui, "Add to favorites").clicked()
                {
                    self.add_favorite_path(path.to_path_buf());
                    ui.close();
                }
                if context_mode == 2
                    && crate::app::ui::AppMenu::item(ui, "Remove from favorites").clicked()
                {
                    self.remove_favorite_path(path);
                    ui.close();
                }
                if context_mode == 1
                    && crate::app::ui::AppMenu::item(ui, "Remove from queue").clicked()
                {
                    self.queue_paths
                        .retain(|p| !crate::app::queues::storage::paths_equal(p, path));
                    self.queue_status = Some("Removed item from queue.".into());
                    ui.close();
                }
                if crate::app::ui::AppMenu::item(ui, "Copy file path").clicked() {
                    match arboard::Clipboard::new()
                        .and_then(|mut clipboard| clipboard.set_text(path.display().to_string()))
                    {
                        Ok(()) => self.queue_status = Some("Copied file path to clipboard.".into()),
                        Err(error) => {
                            self.queue_status = Some(format!("Could not copy path: {error}"))
                        }
                    }
                    ui.close();
                }
                render_visibility_context_menu(ui, path);
            });
        }

        // Image-tab entries outside the currently browsed folder are presented
        // as ordinary Browse tiles at the end of the same grid. They have no
        // primary Viewer index, but still need the ordinary single-entry menu.
        if member.is_none()
            && context_mode == 0
            && context_index.is_none()
            && browse_tab_id.is_some()
        {
            crate::app::ui::AppMenu::context_menu(&response, |ui| {
                if crate::app::ui::AppMenu::item(ui, "Open image").clicked() {
                    if let Some(tab_id) = browse_tab_id {
                        self.request_activate_workspace_tab(tab_id, ctx);
                    }
                    ui.close();
                }
                if crate::app::ui::AppMenu::item(ui, "Share…").clicked() {
                    self.share_entry(&crate::imaging::entry::ImageEntry::File(path.to_path_buf()));
                    ui.close();
                }
                if crate::app::ui::AppMenu::item(ui, "Compare…").clicked() {
                    self.compare_entry_from_context(crate::imaging::entry::ImageEntry::File(
                        path.to_path_buf(),
                    ));
                    ui.close();
                }
                if crate::app::ui::AppMenu::item(ui, "Open With…").clicked() {
                    if let Err(error) = crate::app::external_open::open_with(path) {
                        self.queue_status =
                            Some(format!("Could not open the Open With dialog: {error}"));
                    }
                    ui.close();
                }
                if crate::app::ui::AppMenu::item(ui, "Locate in File Manager").clicked() {
                    if let Err(error) = crate::app::external_open::reveal_in_file_manager(path) {
                        self.queue_status = Some(format!("Could not locate file: {error}"));
                    }
                    ui.close();
                }
                if crate::app::ui::AppMenu::item(ui, "Add to favorites").clicked() {
                    self.add_favorite_path(path.to_path_buf());
                    ui.close();
                }
                if crate::app::ui::AppMenu::item(ui, "Add to queue").clicked() {
                    let added = self.add_queue_path(path.to_path_buf());
                    self.queue_status = Some(if added {
                        "Added image to queue.".to_owned()
                    } else {
                        "Image is already in the queue.".to_owned()
                    });
                    ui.close();
                }
                if crate::app::ui::AppMenu::item(ui, "Copy file path").clicked() {
                    match arboard::Clipboard::new()
                        .and_then(|mut clipboard| clipboard.set_text(path.display().to_string()))
                    {
                        Ok(()) => self.queue_status = Some("Copied file path to clipboard.".into()),
                        Err(error) => {
                            self.queue_status = Some(format!("Could not copy path: {error}"))
                        }
                    }
                    ui.close();
                }
                render_visibility_context_menu(ui, path);
            });
        }

        let clicked = response.clicked();
        if let Some(index) = context_index {
            if response.drag_started() && !self.window_mouse_operation_active {
                self.sidebar_drag_index = Some(index);
                self.sidebar_drag_collection = context_mode;
                ctx.set_cursor_icon(egui::CursorIcon::Grabbing);
            }
            if self.sidebar_drag_index.is_some()
                && self.sidebar_drag_collection == context_mode
                && response.hovered()
                && ctx.input(|i| i.pointer.any_released())
                && let Some(from) = self.sidebar_drag_index.take()
            {
                let pointer_y = ctx
                    .input(|i| i.pointer.interact_pos())
                    .map(|p| p.y)
                    .unwrap_or(cell_rect.center().y);
                let to = if pointer_y < cell_rect.center().y {
                    index
                } else {
                    index + 1
                };
                let len = match context_mode {
                    0 => self
                        .workspace
                        .tabs
                        .iter()
                        .find(|tab| {
                            tab.kind == crate::app::workspace::WorkspaceTabKind::Viewer
                                && tab.id == 1
                        })
                        .or_else(|| {
                            self.workspace.tabs.iter().find(|tab| {
                                tab.kind == crate::app::workspace::WorkspaceTabKind::Viewer
                            })
                        })
                        .map(|tab| tab.entries.len())
                        .unwrap_or(0),
                    1 => self.queue_paths.len(),
                    2 => self.favorite_paths.len(),
                    _ => 0,
                };
                if from < len && to <= len && !(from == index && (to == index || to == index + 1)) {
                    match context_mode {
                        0 => {
                            self.reorder_primary_viewer_entries(from, to);
                        }
                        1 => {
                            let item = self.queue_paths.remove(from);
                            let insert_at = if from < to { to.saturating_sub(1) } else { to };
                            self.queue_paths
                                .insert(insert_at.min(self.queue_paths.len()), item);
                        }
                        2 => {
                            let item = self.favorite_paths.remove(from);
                            let insert_at = if from < to { to.saturating_sub(1) } else { to };
                            self.favorite_paths
                                .insert(insert_at.min(self.favorite_paths.len()), item);
                            self.save_favorites_for_ui();
                        }
                        _ => {}
                    }
                    self.queue_status = Some(format!(
                        "Moved item {} to position {}.",
                        from + 1,
                        to.min(len)
                    ));
                }
            }
            if response.hovered()
                && self.sidebar_drag_index.is_some()
                && self.sidebar_drag_collection == context_mode
            {
                let pointer_y = ctx
                    .input(|i| i.pointer.hover_pos())
                    .map(|p| p.y)
                    .unwrap_or(cell_rect.center().y);
                let y = if pointer_y < cell_rect.center().y {
                    cell_rect.top()
                } else {
                    cell_rect.bottom()
                };
                ui.painter().line_segment(
                    [
                        egui::pos2(cell_rect.left(), y),
                        egui::pos2(cell_rect.right(), y),
                    ],
                    egui::Stroke::new(3.0_f32, visuals.selection.stroke.color),
                );
                ctx.set_cursor_icon(egui::CursorIcon::Grabbing);
            }
            if context_mode == 0 {
                crate::app::ui::AppMenu::context_menu(&response, |ui| {
                    if path.is_file() && crate::app::ui::AppMenu::item(ui, "Share…").clicked() {
                        let entry_for_share =
                            crate::imaging::entry::ImageEntry::File(path.to_path_buf());
                        self.share_entry(&entry_for_share);
                        ui.close();
                    }
                    if path.is_file() && crate::app::ui::AppMenu::item(ui, "Compare…").clicked() {
                        self.compare_entry_from_context(crate::imaging::entry::ImageEntry::File(
                            path.to_path_buf(),
                        ));
                        ui.close();
                    }
                    if crate::app::ui::AppMenu::item(ui, "Open With…").clicked() {
                        if let Err(error) = crate::app::external_open::open_with(path) {
                            self.queue_status =
                                Some(format!("Could not open the Open With dialog: {error}"));
                        }
                        ui.close();
                    }
                    if crate::app::ui::AppMenu::item(ui, "Locate in File Manager").clicked() {
                        if let Err(error) = crate::app::external_open::reveal_in_file_manager(path)
                        {
                            self.queue_status = Some(format!("Could not locate file: {error}"));
                        }
                        ui.close();
                    }
                    if crate::app::ui::AppMenu::item(ui, "Open image").clicked() {
                        if let Some(tab_id) = browse_tab_id {
                            self.request_activate_workspace_tab(tab_id, ctx);
                        } else {
                            self.open_primary_viewer_at_index(ctx, index);
                        }
                        ui.close();
                    }
                    if path.is_file()
                        && crate::app::ui::AppMenu::item(ui, "Open in New Tab").clicked()
                    {
                        self.open_entry_in_image_tab(
                            crate::imaging::entry::ImageEntry::File(path.to_path_buf()),
                            true,
                            ctx,
                        );
                        ui.close();
                    }
                    if path.is_file() && crate::app::ui::AppMenu::item(ui, "Rename… (F2)").clicked()
                    {
                        self.begin_rename(path);
                        ui.close();
                    }
                    if crate::app::ui::AppMenu::item(ui, "Move to position…").clicked() {
                        self.sidebar_number_edit = Some((0, index, (index + 1).to_string()));
                        ui.close();
                    }
                    if crate::app::ui::AppMenu::item(ui, "Add to favorites").clicked() {
                        self.add_favorite_path(path.to_path_buf());
                        ui.close();
                    }
                    if crate::app::ui::AppMenu::item(ui, "Add to queue").clicked() {
                        let added = self.add_queue_path(path.to_path_buf());
                        self.queue_status = Some(if added {
                            "Added image to queue.".to_owned()
                        } else {
                            "Image is already in the queue.".to_owned()
                        });
                        ui.close();
                    }
                    if crate::app::ui::AppMenu::item(ui, "Copy file path").clicked() {
                        match arboard::Clipboard::new().and_then(|mut clipboard| {
                            clipboard.set_text(path.display().to_string())
                        }) {
                            Ok(()) => {
                                self.queue_status = Some("Copied file path to clipboard.".into())
                            }
                            Err(error) => {
                                self.queue_status = Some(format!("Could not copy path: {error}"))
                            }
                        }
                        ui.close();
                    }
                    render_visibility_context_menu(ui, path);
                });
            }
            if response.clicked() && context_mode == 0 {
                // Browse's full-cell click selects the corresponding entry in the caller.
            }
            // A sidebar drag that ends outside Compare must not leave a stale
            // path payload that a later click in Compare could consume.
            if response.drag_stopped()
                && self.workspace.active_kind() != crate::app::workspace::WorkspaceTabKind::Compare
            {
                ctx.data_mut(|data| {
                    data.remove_temp::<std::path::PathBuf>(egui::Id::unique(
                        "jpeg_viewer_compare_drag_entry",
                    ));
                });
            }
        }
        clicked
    }
}
