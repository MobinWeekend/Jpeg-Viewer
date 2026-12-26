//! Masonry folder groups, entry cards, context menus, and pointer interaction.

use super::helpers::*;
use super::*;
use std::hash::{Hash, Hasher};
use std::sync::Arc;

impl crate::app::types::ViewerApp {
    pub(super) fn render_masonry_group(
        &mut self,
        ui: &mut egui::Ui,
        tab_index: usize,
        tab_id: u64,
        entries: &[ImageEntry],
        entry_indices: &[usize],
        selected: &HashSet<String>,
        selected_entries: &[&ImageEntry],
        preferred_tile_width: f32,
        layout_group_key: &str,
        visible_sources: &mut HashSet<String>,
        ctx: &egui::Context,
        action: &mut Option<MasonryAction>,
    ) {
        // A right-click highlight is only a visual aid for the open context menu.
        // Clear it as soon as egui reports that the popup has closed; persistent
        // multi-selection remains untouched.
        let context_menu_open = egui::Popup::is_any_open(ctx);
        if !context_menu_open && !ctx.input(|input| input.pointer.secondary_down()) {
            self.workspace.tabs[tab_index].context_highlight = None;
        }

        let available_width = ui.available_width().max(1.0);
        ui.set_min_width(available_width);
        ui.set_max_width(available_width);
        let horizontal_gap = ui.spacing().item_spacing.x.max(10.0);
        let vertical_gap = ui.spacing().item_spacing.y.max(10.0);
        let preferred_tile_width = preferred_tile_width.clamp(76.0, 512.0);
        let grid_layout = self.settings_manager.get().masonry_grid_layout;
        let columns = (((available_width + horizontal_gap)
            / (preferred_tile_width + horizontal_gap.max(0.001)))
        .floor() as usize)
            .max(1);
        let tile_width = ((available_width - horizontal_gap * columns.saturating_sub(1) as f32)
            / columns as f32)
            .max(1.0);
        const TILE_MARGIN: f32 = 0.0;

        // The caller prepares the selected-entry slice once for the entire
        // collection, so selections spanning different folder groups remain
        // available without cloning the complete source list for every card.
        let pending_compare_target = self.workspace.pending_compare_target_id.is_some();
        // Compare by ImageEntry identity rather than filesystem path so images
        // opened from ZIP/7z/RAR archives receive the same current-view marker.
        let current_viewed_entry_id = self
            .image_entries
            .get(self.current_index)
            .map(ImageEntry::get_id);

        // Masonry's shortest-column assignment is O(entries × columns). The
        // previous version repeated it on every scroll repaint, even though the
        // collection and viewport width usually had not changed. Keep the local
        // rectangles in the tab and rebuild only when the entry order, aspect
        // ratios, available width, gaps, or preferred tile width changes.
        let fingerprint = {
            let tab = &self.workspace.tabs[tab_index];
            let mut hasher = std::collections::hash_map::DefaultHasher::new();
            tab.masonry_layout_revision.hash(&mut hasher);
            tab.search.hash(&mut hasher);
            tab.extension_filter.hash(&mut hasher);
            tab.folder_masonry.hash(&mut hasher);
            tab.recursive.hash(&mut hasher);
            tab.directory.hash(&mut hasher);
            // Hash the entries themselves: a filter can swap images without
            // changing how many there are.
            entry_indices.hash(&mut hasher);
            grid_layout.hash(&mut hasher);
            available_width.to_bits().hash(&mut hasher);
            horizontal_gap.to_bits().hash(&mut hasher);
            vertical_gap.to_bits().hash(&mut hasher);
            preferred_tile_width.to_bits().hash(&mut hasher);
            columns.hash(&mut hasher);
            hasher.finish()
        };

        let cached_layout = self.workspace.tabs[tab_index]
            .masonry_layout_cache
            .get(layout_group_key)
            .filter(|layout| layout.fingerprint == fingerprint)
            .map(|layout| {
                (
                    Arc::clone(&layout.local_tile_rects),
                    Arc::clone(&layout.column_indices),
                    layout.content_height,
                )
            });
        let (local_tile_rects, column_indices, content_height) = if let Some(layout) = cached_layout
        {
            layout
        } else {
            let mut column_heights = vec![0.0_f32; columns];
            let mut column_indices = vec![Vec::new(); columns];
            let mut local_tile_rects = Vec::with_capacity(entry_indices.len());
            let tab = &self.workspace.tabs[tab_index];
            for (index, entry_index) in entry_indices.iter().enumerate() {
                let entry = &entries[*entry_index];
                let key = entry.get_id();
                // Equal squares make the shortest-column rule fill row by row.
                let aspect = if grid_layout {
                    1.0
                } else {
                    tab.masonry_aspect_ratios
                        .get(&key)
                        .copied()
                        .unwrap_or(1.0)
                        .clamp(1.0 / 3.0, 3.0)
                };
                let column = column_heights
                    .iter()
                    .enumerate()
                    .min_by(|a, b| a.1.total_cmp(b.1))
                    .map(|(column_index, _)| column_index)
                    .unwrap_or(index % columns);
                let outer_height = (tile_width / aspect).max(64.0);
                local_tile_rects.push(egui::Rect::from_min_size(
                    egui::pos2(
                        column as f32 * (tile_width + horizontal_gap),
                        column_heights[column],
                    ),
                    egui::vec2(tile_width, outer_height),
                ));
                // Shortest-column placement only appends to a column, so
                // each list is already sorted by vertical position.
                column_indices[column].push(index);
                column_heights[column] += outer_height + vertical_gap;
            }
            let content_height =
                (column_heights.into_iter().fold(0.0_f32, f32::max) - vertical_gap).max(64.0);
            let local_tile_rects = Arc::new(local_tile_rects);
            let column_indices = Arc::new(column_indices);
            self.workspace.tabs[tab_index].masonry_layout_cache.insert(
                layout_group_key.to_owned(),
                MasonryGroupLayoutCache {
                    fingerprint,
                    local_tile_rects: Arc::clone(&local_tile_rects),
                    column_indices: Arc::clone(&column_indices),
                    content_height,
                },
            );
            (local_tile_rects, column_indices, content_height)
        };
        let (_, grid_rect) = ui.allocate_space(egui::vec2(available_width, content_height));

        // Resolve the initial focus only after the dimension-first Masonry pass
        // has supplied stable tile geometry. Calling scroll_to_rect here also
        // works when the target tile is outside the current virtualized viewport.
        let focus_entry_id = self.workspace.tabs[tab_index]
            .masonry_focus_entry_id
            .clone();
        if let Some(focus_entry_id) = focus_entry_id
            && let Some(layout_index) = entry_indices
                .iter()
                .position(|entry_index| entries[*entry_index].get_id() == focus_entry_id.as_str())
        {
            let focus_rect = local_tile_rects[layout_index].translate(grid_rect.min.to_vec2());
            ui.scroll_to_rect(focus_rect, Some(egui::Align::Center));
            let tab = &mut self.workspace.tabs[tab_index];
            tab.masonry_focus_entry_id = None;
            tab.masonry_focus_highlight_id = Some(focus_entry_id);
        }

        let clip_rect = ui.clip_rect();
        let painter = ui.painter().clone();

        // Find the small range intersecting the viewport in each column. The
        // cached vertical order lets us binary-search instead of checking every
        // off-screen rectangle on every scroll repaint.
        let viewport_top = clip_rect.top() - grid_rect.top();
        let viewport_bottom = clip_rect.bottom() - grid_rect.top();
        let mut visible_indices = Vec::new();
        for column in column_indices.iter() {
            let first =
                column.partition_point(|index| local_tile_rects[*index].bottom() < viewport_top);
            let end =
                column.partition_point(|index| local_tile_rects[*index].top() <= viewport_bottom);
            visible_indices.extend_from_slice(&column[first..end]);
        }
        // Preserve original collection order for deterministic painter/widget
        // ordering across columns.
        visible_indices.sort_unstable();

        for index in visible_indices {
            let entry = &entries[entry_indices[index]];
            let local_rect = local_tile_rects[index];
            let tile_rect = local_rect.translate(grid_rect.min.to_vec2());

            if !tile_rect.intersects(clip_rect) {
                continue;
            }

            let key = entry.get_id();
            let thumbnail_source_key = crate::app::queues::source_thumbnail_key(entry);
            visible_sources.insert(thumbnail_source_key.clone());
            // The progressive dimension pass has prepared this entry's chunk.
            // Keep this cheap cache-application step for every visible entry:
            // thumbnail pipelines can still discover better source dimensions
            // later (for example, when a header probe could not read a format).
            // Archive entries reuse dimensions from their thumbnail byte buffer,
            // so this does not trigger a second archive extraction.
            self.request_masonry_dimensions(entry, ctx);
            let image_rect = tile_rect.shrink(TILE_MARGIN);
            // Request exactly the largest physical dimension needed by this
            // entry's image viewport. This is not restricted to fixed 64/128/
            // 256/512px buckets; native providers decide which sizes they can
            // actually produce.
            let source_dimensions = self.workspace.tabs[tab_index]
                .masonry_dimensions
                .get(&key)
                .copied();
            // Never request more pixels than the source actually contains. This
            // matters for small icons and thumbnails: otherwise Masonry can keep
            // requesting an impossible high-resolution upgrade.
            // Cropping to a square needs the short side to cover the tile.
            let crop_scale =
                source_dimensions
                    .filter(|_| grid_layout)
                    .map_or(1.0, |(width, height)| {
                        (width.max(height) as f32 / width.min(height).max(1) as f32).min(3.0)
                    });
            let target_thumbnail_size =
                ((crate::app::queues::thumbnail_request_size(image_rect, ctx) as f32 * crop_scale)
                    as u32)
                    .min(
                        source_dimensions
                            .map(|(width, height)| width.max(height))
                            .unwrap_or(u32::MAX),
                    )
                    .max(1);

            let best_cached_resolution =
                self.best_shared_thumbnail_resolution(&thumbnail_source_key);
            // Prefer the smallest cached preview that satisfies this entry's
            // current display size. Otherwise the best low-resolution candidate
            // remains visible while its high-resolution upgrade is generated.
            let texture = self.get_shared_thumbnail(&thumbnail_source_key, target_thumbnail_size);

            match best_cached_resolution {
                None => {
                    // Stage one: populate every visible tile with a quick
                    // native/embedded preview before requesting full detail.
                    self.request_masonry_thumbnail(
                        (*entry).clone(),
                        target_thumbnail_size.min(128),
                        source_dimensions,
                        ctx,
                    );
                }
                Some(resolution)
                    if resolution
                        < target_thumbnail_size.min(
                            96_u32.max(target_thumbnail_size.saturating_mul(2).div_ceil(3)),
                        ) =>
                {
                    // Stage two: only after a placeholder exists, request a
                    // closer native/OS match to the actual physical display size.
                    self.request_masonry_thumbnail(
                        (*entry).clone(),
                        target_thumbnail_size,
                        source_dimensions,
                        ctx,
                    );
                }
                _ => {}
            }

            // Every state of a tile shares the theme's corner rounding.
            let radius = crate::ui_theme::widget_corner_radius(ui.ctx());
            painter.rect_filled(tile_rect, radius, ui.visuals().faint_bg_color);
            if let Some(texture) = texture {
                let preview_size = texture.resolution_vec2();
                // The source image remains authoritative for Masonry's layout.
                // The shared thumbnail pipeline also normalizes preview pixels
                // to this ratio so the same cached texture looks correct in
                // Masonry, sidebar cards, and New Tab previews. Keeping the
                // layout ratio separately makes it stable across texture eviction.
                let source_aspect_ratio = self.workspace.tabs[tab_index]
                    .masonry_aspect_ratios
                    .get(&key)
                    .copied()
                    .filter(|ratio| ratio.is_finite() && *ratio > 0.0)
                    .unwrap_or_else(|| {
                        if preview_size.y > 0.0 {
                            preview_size.x / preview_size.y
                        } else {
                            1.0
                        }
                    });
                let (drawn_rect, uv) = if grid_layout {
                    (image_rect, cover_uv(source_aspect_ratio))
                } else {
                    (
                        crate::app::queues::thumbnail_fit_rect(image_rect, source_aspect_ratio),
                        egui::Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1.0, 1.0)),
                    )
                };
                painter.add(
                    egui::epaint::RectShape::filled(drawn_rect, radius, egui::Color32::WHITE)
                        .with_texture(texture.id(), uv),
                );
            } else {
                painter.text(
                    image_rect.center(),
                    egui::Align2::CENTER_CENTER,
                    if self.shared_thumbnail_failed(&thumbnail_source_key, target_thumbnail_size) {
                        "Preview unavailable"
                    } else {
                        "Loading preview…"
                    },
                    egui::FontId::proportional(12.0),
                    ui.visuals().text_color(),
                );
            }

            let response = ui
                .interact(
                    tile_rect,
                    egui::Id::unique(("masonry_entry", tab_id, key.clone())),
                    egui::Sense::click(),
                )
                .on_hover_text(format!(
                    "{}\n{}",
                    entry_display_name(entry),
                    entry_breadcrumb(entry, self.workspace.tabs[tab_index].directory.as_deref()),
                ));

            let is_current_viewed = current_viewed_entry_id.as_deref() == Some(key.as_str());
            // The eye marks the current image independently from selection,
            // context highlighting, and hover feedback.
            if selected.contains(&key) {
                let visuals = ui.visuals().clone();
                let selection_fill = visuals.selection.bg_fill;
                let tint = egui::Color32::from_rgba_unmultiplied(
                    selection_fill.r(),
                    selection_fill.g(),
                    selection_fill.b(),
                    64,
                );
                painter.rect_filled(
                    tile_rect,
                    crate::ui_theme::widget_corner_radius(ui.ctx()),
                    tint,
                );
                painter.rect_stroke(
                    tile_rect,
                    crate::ui_theme::widget_corner_radius(ui.ctx()),
                    egui::Stroke::new(2.0_f32, visuals.selection.stroke.color),
                    egui::StrokeKind::Inside,
                );
                let check_center = image_rect.right_top() + egui::vec2(-16.0, 16.0);
                painter.circle_filled(check_center, 10.0, selection_fill);
                painter.text(
                    check_center,
                    egui::Align2::CENTER_CENTER,
                    "✓",
                    egui::FontId::proportional(14.0),
                    crate::ui_theme::contrast_foreground(selection_fill),
                );
            } else if self.workspace.tabs[tab_index].context_highlight.as_deref()
                == Some(key.as_str())
                || (!is_current_viewed
                    && self.workspace.tabs[tab_index]
                        .masonry_focus_highlight_id
                        .as_deref()
                        == Some(key.as_str()))
            {
                // Context highlighting is deliberately separate from the
                // selection set: right-clicking never changes multi-selection.
                let visuals = ui.visuals();
                let tint = egui::Color32::from_rgba_unmultiplied(
                    visuals.widgets.hovered.bg_fill.r(),
                    visuals.widgets.hovered.bg_fill.g(),
                    visuals.widgets.hovered.bg_fill.b(),
                    88,
                );
                painter.rect_filled(
                    tile_rect,
                    crate::ui_theme::widget_corner_radius(ui.ctx()),
                    tint,
                );
                painter.rect_stroke(
                    tile_rect,
                    crate::ui_theme::widget_corner_radius(ui.ctx()),
                    visuals.widgets.hovered.fg_stroke,
                    egui::StrokeKind::Inside,
                );
            }

            // Hover is an independent state, not an alternative to selection.
            // The current image can therefore show its eye, its multi-select
            // marker, and the normal hover outline at the same time.
            crate::app::tag_badges::paint_dots(ui, image_rect, entry.visibility_path());
            if response.hovered() {
                let visuals = ui.visuals().clone();
                let hover = visuals.widgets.hovered;
                let tint = egui::Color32::from_rgba_unmultiplied(
                    hover.bg_fill.r(),
                    hover.bg_fill.g(),
                    hover.bg_fill.b(),
                    54,
                );
                let hover_corner_radius = crate::ui_theme::widget_corner_radius(ui.ctx());
                painter.rect_filled(tile_rect, hover_corner_radius, tint);
                painter.rect_stroke(
                    tile_rect,
                    hover_corner_radius,
                    hover.fg_stroke,
                    egui::StrokeKind::Inside,
                );
            }

            if is_current_viewed {
                // Three times the previous badge's 28px diameter / 16px glyph.
                // Keep the badge inside the tile even for narrow thumbnails.
                let eye_margin = 4.0_f32;
                let eye_diameter = 64.0_f32
                    .min((tile_rect.width().min(tile_rect.height()) - eye_margin * 2.0).max(1.0));
                let eye_rect = egui::Rect::from_center_size(
                    tile_rect.center(),
                    egui::vec2(eye_diameter, eye_diameter),
                );
                ui.painter().circle_filled(
                    eye_rect.center(),
                    eye_diameter * 0.5,
                    egui::Color32::from_black_alpha(165),
                );
                let eye_icon_size = (eye_diameter * 0.62).clamp(18.0, 52.0);
                let icon_rect = egui::Rect::from_center_size(
                    eye_rect.center(),
                    egui::vec2(eye_icon_size, eye_icon_size),
                );
                crate::app::ui::paint_svg_icon(
                    ui,
                    icon_rect,
                    crate::app::ui::SvgIcon::Eye,
                    egui::Color32::WHITE,
                );
            }

            if response.secondary_clicked() {
                self.workspace.tabs[tab_index].context_highlight = Some(key.clone());
                ctx.request_repaint();
            }

            // The context menu owns only this entry and the selected subset. The
            // collection-wide Vec is never cloned from inside each card.
            let entry_for_menu = (*entry).clone();
            let selected_entries_for_menu = selected_entries;
            let is_selected = selected.contains(&key);
            crate::app::ui::AppMenu::context_menu(&response, |menu| {
                if crate::app::ui::AppMenu::item(menu, "Open in Viewer").clicked() {
                    *action = Some(MasonryAction::Open(entry_for_menu.clone()));
                    menu.close();
                }
                if crate::app::ui::AppMenu::item(menu, "Open in New Tab").clicked() {
                    *action = Some(MasonryAction::OpenNewTab(entry_for_menu.clone()));
                    menu.close();
                }
                if crate::app::ui::AppMenu::item(menu, "Share…").clicked() {
                    *action = Some(MasonryAction::Share(entry_for_menu.clone()));
                    menu.close();
                }
                if crate::app::ui::AppMenu::item(menu, "Print…").clicked() {
                    let print_entries = if is_selected {
                        selected_entries_for_menu
                            .iter()
                            .map(|selected_entry| (**selected_entry).clone())
                            .collect::<Vec<_>>()
                    } else {
                        vec![entry_for_menu.clone()]
                    };
                    *action = Some(MasonryAction::PrintEntries(print_entries));
                    menu.close();
                }
                if crate::app::ui::AppMenu::item(menu, "Batch Convert…").clicked() {
                    let convert_entries = if is_selected {
                        selected_entries_for_menu
                            .iter()
                            .map(|selected_entry| (**selected_entry).clone())
                            .collect::<Vec<_>>()
                    } else {
                        vec![entry_for_menu.clone()]
                    };
                    *action = Some(MasonryAction::BatchConvert(convert_entries));
                    menu.close();
                }
                crate::app::ui::AppMenu::separator(menu);
                if crate::app::ui::AppMenu::item_selected(
                    menu,
                    is_selected,
                    if is_selected {
                        "Deselect entry"
                    } else {
                        "Select entry"
                    },
                )
                .clicked()
                {
                    *action = Some(MasonryAction::ToggleSelection(key.clone()));
                    menu.close();
                }
                // A single right-clicked image can open a two-pane Compare
                // workspace with the second pane left empty. When a Compare
                // destination is pending, the same action fills that workspace.
                let compare_minimum = 1;
                let compare_label = if pending_compare_target {
                    "Add to Compare"
                } else if selected_entries_for_menu.is_empty() {
                    "Open in Compare"
                } else {
                    "Compare with selection"
                };
                let compare_count = selected_entries_for_menu.len() + usize::from(!is_selected);
                if crate::app::ui::AppMenu::item_enabled(
                    menu,
                    compare_count >= compare_minimum,
                    compare_label,
                )
                .clicked()
                {
                    // Materialize the selected collection only when the command is
                    // actually invoked, not on every frame that a popup is open.
                    let mut compare_entries = selected_entries_for_menu
                        .iter()
                        .map(|selected_entry| (**selected_entry).clone())
                        .collect::<Vec<_>>();
                    if !is_selected {
                        compare_entries.push(entry_for_menu.clone());
                    }
                    *action = Some(MasonryAction::CompareEntries(compare_entries));
                    menu.close();
                }
                crate::app::ui::AppMenu::separator(menu);
                if crate::app::ui::AppMenu::item(menu, "Copy / Extract…").clicked() {
                    *action = Some(MasonryAction::CopyEntries(vec![entry_for_menu.clone()]));
                    menu.close();
                }
                match &entry_for_menu {
                    ImageEntry::File(path) => {
                        if crate::app::ui::AppMenu::item(menu, "Move…").clicked() {
                            *action =
                                Some(MasonryAction::MoveEntries(vec![entry_for_menu.clone()]));
                            menu.close();
                        }
                        if crate::app::ui::AppMenu::item(menu, "Delete…").clicked() {
                            *action =
                                Some(MasonryAction::DeleteEntries(vec![entry_for_menu.clone()]));
                            menu.close();
                        }
                        crate::app::ui::AppMenu::separator(menu);
                        if crate::app::ui::AppMenu::item(menu, "Open With…").clicked() {
                            *action = Some(MasonryAction::OpenWith(path.clone()));
                            menu.close();
                        }
                        if crate::app::ui::AppMenu::item(menu, "Locate in File Manager").clicked() {
                            *action = Some(MasonryAction::Reveal(path.clone()));
                            menu.close();
                        }
                        if crate::app::ui::AppMenu::item(menu, "Rename… (F2)").clicked() {
                            *action = Some(MasonryAction::Rename(path.clone()));
                            menu.close();
                        }
                        if crate::app::ui::AppMenu::item(menu, "Add to Queue").clicked() {
                            *action = Some(MasonryAction::AddToQueue(path.clone()));
                            menu.close();
                        }
                        if crate::app::ui::AppMenu::item(menu, "Add to Favorites").clicked() {
                            *action = Some(MasonryAction::AddToFavorites(path.clone()));
                            menu.close();
                        }
                        if let Some(folder) = path.parent() {
                            crate::app::tag_badges::toggles(
                                menu,
                                "Hide this folder under",
                                &[folder.to_path_buf()],
                            );
                        }
                        let targets = if is_selected {
                            selected_entries_for_menu
                                .iter()
                                .filter_map(|entry| match &**entry {
                                    ImageEntry::File(path) => Some(path.clone()),
                                    _ => None,
                                })
                                .collect()
                        } else {
                            vec![path.clone()]
                        };
                        crate::app::tag_badges::menu(menu, &targets);
                        if crate::app::ui::AppMenu::item(menu, "Copy File Path").clicked() {
                            *action = Some(MasonryAction::CopyText(path.display().to_string()));
                            menu.close();
                        }
                    }
                    ImageEntry::Zip(item) => {
                        crate::app::tag_badges::menu_with_title(
                            menu,
                            "Hide this archive under",
                            &[item.archive_path.clone()],
                        );
                        if crate::app::ui::AppMenu::item(menu, "Open Containing Archive").clicked()
                        {
                            *action = Some(MasonryAction::OpenArchive(item.archive_path.clone()));
                            menu.close();
                        }
                        if crate::app::ui::AppMenu::item(menu, "Copy Entry Name").clicked() {
                            *action = Some(MasonryAction::CopyText(item.name.clone()));
                            menu.close();
                        }
                    }
                    ImageEntry::S7z(item) => {
                        crate::app::tag_badges::menu_with_title(
                            menu,
                            "Hide this archive under",
                            &[item.archive_path.clone()],
                        );
                        if crate::app::ui::AppMenu::item(menu, "Open Containing Archive").clicked()
                        {
                            *action = Some(MasonryAction::OpenArchive(item.archive_path.clone()));
                            menu.close();
                        }
                        if crate::app::ui::AppMenu::item(menu, "Copy Entry Name").clicked() {
                            *action = Some(MasonryAction::CopyText(item.name.clone()));
                            menu.close();
                        }
                    }
                    ImageEntry::Rar(item) => {
                        crate::app::tag_badges::menu_with_title(
                            menu,
                            "Hide this archive under",
                            &[item.archive_path.clone()],
                        );
                        if crate::app::ui::AppMenu::item(menu, "Open Containing Archive").clicked()
                        {
                            *action = Some(MasonryAction::OpenArchive(item.archive_path.clone()));
                            menu.close();
                        }
                        if crate::app::ui::AppMenu::item(menu, "Copy Entry Name").clicked() {
                            *action = Some(MasonryAction::CopyText(item.name.clone()));
                            menu.close();
                        }
                    }
                }
            });

            if response.clicked() {
                self.workspace.tabs[tab_index].context_highlight = None;
                let ctrl = ctx.input(|input| input.modifiers.ctrl || input.modifiers.command);
                let tab = &mut self.workspace.tabs[tab_index];
                if ctrl {
                    // Ctrl+click always enters Select mode, even when the user
                    // started from ordinary browsing, then toggles this entry.
                    tab.selection_mode = true;
                    if !tab.selected.insert(key.clone()) {
                        tab.selected.remove(&key);
                    }
                } else if tab.selection_mode {
                    // Once Select mode is active, plain clicks also toggle
                    // membership; Ctrl is no longer required for multi-select.
                    if !tab.selected.insert(key.clone()) {
                        tab.selected.remove(&key);
                    }
                } else {
                    *action = Some(MasonryAction::Open((*entry).clone()));
                }
            }
        }
    }
}

/// The centered square part of a picture, in texture coordinates.
fn cover_uv(aspect: f32) -> egui::Rect {
    let size = if aspect > 1.0 {
        egui::vec2(1.0 / aspect, 1.0)
    } else {
        egui::vec2(1.0, aspect)
    };
    egui::Rect::from_center_size(egui::pos2(0.5, 0.5), size)
}
