//! Masonry folder groups, entry cards, context menus, and pointer interaction.

use super::helpers::*;
use super::masonry_prefetch::thumbnail_bytes;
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
        neighbours: &mut super::masonry_prefetch::Neighbours,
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

        // Tiles within one screen below and above the viewport.
        let screen = clip_rect.height();
        for column in column_indices.iter() {
            let first = column
                .partition_point(|index| local_tile_rects[*index].bottom() < viewport_top - screen);
            let end = column.partition_point(|index| {
                local_tile_rects[*index].top() <= viewport_bottom + screen
            });
            for index in &column[first..end] {
                let rect = local_tile_rects[*index];
                let (below, distance) = if rect.top() > viewport_bottom {
                    (true, rect.top() - viewport_bottom)
                } else if rect.bottom() < viewport_top {
                    (false, viewport_top - rect.bottom())
                } else {
                    continue;
                };
                let entry_index = entry_indices[*index];
                let id = entries[entry_index].get_id();
                let dimensions = self.workspace.tabs[tab_index]
                    .masonry_dimensions
                    .get(&id)
                    .copied();
                let size = tile_thumbnail_size(rect, dimensions, grid_layout, ctx);
                neighbours.push(below, distance, entry_index, size, dimensions);
            }
        }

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
            let target_thumbnail_size =
                tile_thumbnail_size(image_rect, source_dimensions, grid_layout, ctx);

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
            // Neighbouring tiles wait until no visible request is outstanding.
            if [target_thumbnail_size, target_thumbnail_size.min(128)]
                .iter()
                .any(|size| {
                    self.sidebar_thumbnail_pending.contains(
                        &crate::app::queues::shared_thumbnail_key(&thumbnail_source_key, *size),
                    )
                })
            {
                neighbours.visible_pending = true;
            }
            neighbours.visible_bytes += thumbnail_bytes(target_thumbnail_size);

            // Every state of a tile shares the theme's corner rounding.
            let radius = crate::ui_theme::widget_corner_radius(ui.ctx());
            painter.rect_filled(tile_rect, radius, ui.visuals().faint_bg_color);
            if let Some(texture) = texture {
                let preview_size = texture.resolution_vec2();
                // A preview can be cached without its source dimensions having
                // reached this tab. Lay the tile out from the preview rather
                // than leaving it square; real dimensions still replace this.
                let tab = &mut self.workspace.tabs[tab_index];
                if !tab.masonry_aspect_ratios.contains_key(&key)
                    && preview_size.x > 0.0
                    && preview_size.y > 0.0
                {
                    tab.masonry_aspect_ratios
                        .insert(key.clone(), preview_size.x / preview_size.y);
                    tab.invalidate_masonry_geometry();
                    ctx.request_repaint();
                }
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
                let tall =
                    source_aspect_ratio <= 1.0 / self.settings_manager.get().tall_image_ratio;
                let preview = match entry {
                    crate::imaging::entry::ImageEntry::File(path) if tall => {
                        crate::app::tall_preview::get(ctx, path)
                    }
                    _ => None,
                };
                let (texture_id, drawn_rect, uv) = match &preview {
                    Some(preview) => {
                        // Fill the tile's width and keep the top of the picture.
                        let size = preview.resolution_vec2();
                        let shown = (size.x / size.y) / (image_rect.width() / image_rect.height());
                        let max = egui::pos2((1.0 / shown).min(1.0), shown.min(1.0));
                        let uv = egui::Rect::from_min_max(egui::Pos2::ZERO, max);
                        (preview.id(), image_rect, uv)
                    }
                    None => (texture.id(), drawn_rect, uv),
                };
                painter.add(
                    egui::epaint::RectShape::filled(drawn_rect, radius, egui::Color32::WHITE)
                        .with_texture(texture_id, uv),
                );
                if tall {
                    let badge = egui::Rect::from_center_size(
                        image_rect.center_bottom() - egui::vec2(0.0, 16.0),
                        egui::vec2(58.0, 20.0),
                    );
                    painter.rect_filled(badge, 10.0, egui::Color32::from_black_alpha(170));
                    painter.text(
                        badge.center(),
                        egui::Align2::CENTER_CENTER,
                        "↕ Tall",
                        egui::FontId::proportional(12.0),
                        egui::Color32::WHITE,
                    );
                }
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
            self.paint_tile_indicators(ui, image_rect, entry);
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
                use crate::app::ui::{AppMenu, SvgIcon};
                // Right-clicking inside the selection acts on all of it;
                // right-clicking any other tile acts on that tile only.
                let targets: Vec<&ImageEntry> = if is_selected {
                    selected_entries_for_menu.to_vec()
                } else {
                    vec![&entry_for_menu]
                };
                let cloned = || targets.iter().map(|e| (**e).clone()).collect::<Vec<_>>();
                let files: Vec<std::path::PathBuf> = targets
                    .iter()
                    .filter_map(|e| match e {
                        ImageEntry::File(path) => Some(path.clone()),
                        _ => None,
                    })
                    .collect();
                let is_file = matches!(entry_for_menu, ImageEntry::File(_));
                let counted = |verb: &str| {
                    if targets.len() > 1 {
                        format!("{verb} ({} items)", targets.len())
                    } else {
                        verb.to_owned()
                    }
                };

                let strip = |ui: &mut egui::Ui, enabled: bool, icon: SvgIcon, label: &str| {
                    ui.add_enabled_ui(enabled, |ui| AppMenu::icon_action(ui, icon, label))
                        .inner
                        .clicked()
                };
                // Favorites use the user's icon style and toggle, as in the main view.
                let in_favorites = !files.is_empty()
                    && files.iter().all(|path| {
                        self.favorite_paths
                            .iter()
                            .any(|item| crate::app::queues::paths_equal(item, path))
                    });
                let favorite_icon = crate::app::ui::favorite_svg_icon(
                    &self.settings_manager.get().favorite_icon_style,
                    in_favorites,
                );
                let favorite_label = if in_favorites {
                    "Remove from Favorites"
                } else {
                    "Add to Favorites"
                };
                menu.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 2.0;
                    if strip(ui, true, SvgIcon::ContextCopy, &counted("Copy / Extract…")) {
                        *action = Some(MasonryAction::CopyEntries(cloned()));
                        ui.close();
                    }
                    let can_rename = !files.is_empty();
                    if strip(
                        ui,
                        can_rename,
                        SvgIcon::ContextRename,
                        &counted("Rename… (F2)"),
                    ) {
                        *action = Some(MasonryAction::Rename(cloned()));
                        ui.close();
                    }
                    if strip(ui, is_file, SvgIcon::ContextMove, &counted("Move…")) {
                        *action = Some(MasonryAction::MoveEntries(cloned()));
                        ui.close();
                    }
                    if strip(ui, is_file, SvgIcon::ContextDelete, &counted("Delete…")) {
                        *action = Some(MasonryAction::DeleteEntries(cloned()));
                        ui.close();
                    }
                    if strip(ui, true, SvgIcon::ContextShare, &counted("Share…")) {
                        *action = Some(MasonryAction::Share(cloned()));
                        ui.close();
                    }
                    if strip(ui, is_file, favorite_icon, &counted(favorite_label)) {
                        *action = Some(if in_favorites {
                            MasonryAction::RemoveFromFavorites(files.clone())
                        } else {
                            MasonryAction::AddToFavorites(files.clone())
                        });
                        ui.close();
                    }
                });
                AppMenu::separator(menu);

                let row = |ui: &mut egui::Ui, icon: SvgIcon, label: &str| {
                    let clicked = AppMenu::icon_item(ui, icon, label).clicked();
                    if clicked {
                        ui.close();
                    }
                    clicked
                };
                if row(menu, SvgIcon::Image, "Open in Viewer") {
                    *action = Some(MasonryAction::Open(entry_for_menu.clone()));
                }
                if row(menu, SvgIcon::ContextNewTab, "Open in New Tab") {
                    *action = Some(MasonryAction::OpenNewTab(entry_for_menu.clone()));
                }
                if row(menu, SvgIcon::Printer, &counted("Print…")) {
                    *action = Some(MasonryAction::PrintEntries(cloned()));
                }
                if row(menu, SvgIcon::BatchConvert, &counted("Batch Convert…")) {
                    *action = Some(MasonryAction::BatchConvert(cloned()));
                }
                AppMenu::separator(menu);
                let (select_icon, select_label) = if is_selected {
                    (SvgIcon::SelectOn, "Deselect entry")
                } else {
                    (SvgIcon::SelectOff, "Select entry")
                };
                if row(menu, select_icon, select_label) {
                    *action = Some(MasonryAction::ToggleSelection(key.clone()));
                }
                // A single right-clicked image can open a two-pane Compare
                // workspace with the second pane left empty. When a Compare
                // destination is pending, the same action fills that workspace.
                let compare_label = if pending_compare_target {
                    "Add to Compare"
                } else if selected_entries_for_menu.is_empty() {
                    "Open in Compare"
                } else {
                    "Compare with selection"
                };
                if row(menu, SvgIcon::ContextCompare, compare_label) {
                    // Materialized only when invoked, not on every popup frame.
                    let mut compare_entries = selected_entries_for_menu
                        .iter()
                        .map(|selected_entry| (**selected_entry).clone())
                        .collect::<Vec<_>>();
                    if !is_selected {
                        compare_entries.push(entry_for_menu.clone());
                    }
                    *action = Some(MasonryAction::CompareEntries(compare_entries));
                }
                AppMenu::separator(menu);
                match &entry_for_menu {
                    ImageEntry::File(path) => {
                        if row(menu, SvgIcon::ContextOpenWith, "Open With…") {
                            *action = Some(MasonryAction::OpenWith(path.clone()));
                        }
                        if row(menu, SvgIcon::ContextLocate, "Locate in File Manager") {
                            *action = Some(MasonryAction::Reveal(path.clone()));
                        }
                        if row(menu, SvgIcon::ContextQueue, &counted("Add to Queue")) {
                            *action = Some(MasonryAction::AddToQueue(files.clone()));
                        }
                        let copy_label = if files.len() > 1 {
                            "Copy File Paths"
                        } else {
                            "Copy File Path"
                        };
                        if row(menu, SvgIcon::ContextCopyPath, copy_label) {
                            let text = files
                                .iter()
                                .map(|path| path.display().to_string())
                                .collect::<Vec<_>>()
                                .join("\n");
                            *action = Some(MasonryAction::CopyText(text));
                        }
                        crate::app::tag_badges::menu_in_with_eye(
                            menu,
                            "Hide under",
                            &files,
                            path.parent(),
                        );
                    }
                    ImageEntry::Zip(_) | ImageEntry::S7z(_) | ImageEntry::Rar(_) => {
                        let members: Vec<_> = targets
                            .iter()
                            .filter_map(|e| match e {
                                ImageEntry::Zip(item) => Some((&item.archive_path, &item.name)),
                                ImageEntry::S7z(item) => Some((&item.archive_path, &item.name)),
                                ImageEntry::Rar(item) => Some((&item.archive_path, &item.name)),
                                ImageEntry::File(_) => None,
                            })
                            .collect();
                        let clicked_archive = match &entry_for_menu {
                            ImageEntry::Zip(item) => &item.archive_path,
                            ImageEntry::S7z(item) => &item.archive_path,
                            ImageEntry::Rar(item) => &item.archive_path,
                            ImageEntry::File(path) => path,
                        };
                        if row(menu, SvgIcon::ContextArchive, "Open Containing Archive") {
                            *action = Some(MasonryAction::OpenArchive(clicked_archive.clone()));
                        }
                        if row(menu, SvgIcon::ContextCopyName, &counted("Copy Entry Name")) {
                            let text = members
                                .iter()
                                .map(|(_, name)| name.as_str())
                                .collect::<Vec<_>>()
                                .join("\n");
                            *action = Some(MasonryAction::CopyText(text));
                        }
                        crate::app::tag_badges::menu_with_eye(
                            menu,
                            "Hide this archive under",
                            std::slice::from_ref(clicked_archive),
                        );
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

impl crate::app::types::ViewerApp {
    /// Favorite and location marks in a tile's bottom-left corner.
    fn paint_tile_indicators(&self, ui: &egui::Ui, image_rect: egui::Rect, entry: &ImageEntry) {
        let favorite = match entry {
            ImageEntry::File(path) => self
                .favorite_paths
                .iter()
                .any(|item| crate::app::queues::paths_equal(item, path)),
            // Archive members cannot be added to favorites.
            _ => false,
        };
        let located = crate::app::queues::coordinates(entry, ui.ctx())
            .flatten()
            .is_some();
        let painter = ui.painter().with_clip_rect(image_rect.intersect(ui.clip_rect()));
        let mut center = image_rect.left_bottom() + egui::vec2(16.0, -16.0);
        let mut badge = || {
            painter.circle_filled(center, 12.0, egui::Color32::from_black_alpha(170));
            let at = center;
            center.x += 28.0;
            at
        };
        if favorite {
            let icon = crate::app::ui::favorite_svg_icon(
                &self.settings_manager.get().favorite_icon_style,
                true,
            );
            let rect = egui::Rect::from_center_size(badge(), egui::Vec2::splat(16.0));
            let tint = egui::Color32::from_rgb(255, 205, 70);
            crate::app::ui::paint_svg_icon(ui, rect, icon, tint);
        }
        if located {
            // The pin's tail hangs below its centre.
            let at = badge() - egui::vec2(0.0, 1.0);
            crate::app::queues::paint_location_pin(&painter, at);
        }
    }
}

/// The thumbnail size a tile asks for. Never more pixels than the source has:
/// otherwise small icons keep requesting an impossible upgrade. Cropping to a
/// square needs the short side to cover the tile.
fn tile_thumbnail_size(
    rect: egui::Rect,
    source_dimensions: Option<(u32, u32)>,
    grid_layout: bool,
    ctx: &egui::Context,
) -> u32 {
    let crop_scale = source_dimensions
        .filter(|_| grid_layout)
        .map_or(1.0, |(width, height)| {
            (width.max(height) as f32 / width.min(height).max(1) as f32).min(3.0)
        });
    ((crate::app::queues::thumbnail_request_size(rect, ctx) as f32 * crop_scale) as u32)
        .min(source_dimensions.map_or(u32::MAX, |(width, height)| width.max(height)))
        .max(1)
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
