//! Masonry workspace surface, filtering, sorting, selection, and grid layout.

use super::helpers::*;
use super::*;
use std::hash::{Hash, Hasher};
use std::sync::Arc;

fn collect_masonry_extensions(entries: &[ImageEntry]) -> Vec<String> {
    let mut extensions = entries
        .iter()
        .filter_map(|entry| {
            let name = entry_display_name(entry);
            Path::new(&name)
                .extension()
                .and_then(|extension| extension.to_str())
                .filter(|extension| !extension.is_empty())
                .map(str::to_ascii_lowercase)
        })
        .collect::<HashSet<_>>()
        .into_iter()
        .collect::<Vec<_>>();
    extensions.sort_unstable();
    extensions
}

/// (menu label, search term) pairs offered by each preset drop-down.
type Presets = &'static [(&'static str, &'static str)];

const SHAPE_PRESETS: Presets = &[
    ("Landscape", "landscape"),
    ("Portrait", "portrait"),
    ("Square", "square"),
    ("16:9", "16:9"),
    ("16:10", "16:10"),
    ("4:3", "4:3"),
    ("3:2", "3:2"),
    ("21:9", "64:27"),
    ("9:16", "9:16"),
];
const RESOLUTION_PRESETS: Presets = &[
    ("HD or larger", "hd"),
    ("Full HD or larger", "fullhd"),
    ("4K or larger", "4k"),
    ("Over 8 MP", "mp>8"),
    ("Under 2 MP", "mp<2"),
];
const DIMENSION_PRESETS: Presets = &[
    ("Width 1920 or more", "width>=1920"),
    ("Width 2560 or more", "width>=2560"),
    ("Width 3840 or more", "width>=3840"),
    ("Height 1080 or more", "height>=1080"),
    ("Height 1440 or more", "height>=1440"),
    ("Height 2160 or more", "height>=2160"),
    ("Exactly 1920 × 1080", "1920x1080"),
    ("Exactly 2560 × 1440", "2560x1440"),
    ("Exactly 3840 × 2160", "3840x2160"),
];
const FILE_SIZE_PRESETS: Presets = &[
    ("Under 500 KB", "size<500kb"),
    ("Under 2 MB", "size<2mb"),
    ("Over 2 MB", "size>2mb"),
    ("Over 5 MB", "size>5mb"),
    ("Over 10 MB", "size>10mb"),
];
const EXCLUDE_PRESETS: Presets = &[
    ("JPEG", "-jpg"),
    ("PNG", "-png"),
    ("GIF", "-gif"),
    ("WebP", "-webp"),
    ("Landscape", "-landscape"),
    ("Portrait", "-portrait"),
    ("Square", "-square"),
];

fn has_search_term(search: &str, term: &str) -> bool {
    search
        .split_whitespace()
        .any(|part| part.eq_ignore_ascii_case(term))
}

/// A drop-down that writes its choice into the search text. "Exclude" terms
/// combine; every other group holds one choice at a time.
fn preset_dropdown(
    ui: &mut egui::Ui,
    tab_id: u64,
    search: &mut String,
    icon: crate::app::ui::SvgIcon,
    title: &str,
    options: Presets,
) {
    let combines = options.iter().all(|(_, term)| term.starts_with('-'));
    let chosen: Vec<&str> = options
        .iter()
        .filter(|(_, term)| has_search_term(search, term))
        .map(|(label, _)| *label)
        .collect();
    let shown = match chosen.as_slice() {
        [] => title.to_owned(),
        [only] if combines => format!("Not {only}"),
        [only] => (*only).to_owned(),
        many => format!("{title} ({})", many.len()),
    };
    egui::ComboBox::from_id_salt(("masonry_preset", tab_id, title))
        .selected_text((crate::app::ui::icon_atom(icon), shown))
        .show_ui(ui, |menu| {
            let any = if combines { "Nothing" } else { "Any" };
            if menu.selectable_label(chosen.is_empty(), any).clicked() {
                for (_, term) in options {
                    if has_search_term(search, term) {
                        toggle_search_term(search, term);
                    }
                }
            }
            for (label, term) in options {
                let active = has_search_term(search, term);
                if menu.selectable_label(active, *label).clicked() {
                    if !combines {
                        for (_, other) in options {
                            if other != term && has_search_term(search, other) {
                                toggle_search_term(search, other);
                            }
                        }
                    }
                    if combines || !active {
                        toggle_search_term(search, term);
                    }
                }
            }
        });
}

/// Add the quick-filter term to the query, or remove it when already there.
fn toggle_search_term(search: &mut String, term: &str) {
    let mut terms: Vec<&str> = search.split_whitespace().collect();
    let before = terms.len();
    terms.retain(|part| !part.eq_ignore_ascii_case(term));
    if terms.len() == before {
        terms.push(term);
    }
    *search = terms.join(" ");
}

fn tag_filter_key_is_selected(filters: &[String], key: &str) -> bool {
    filters.iter().any(|filter| filter == key)
}

fn toggle_tag_filter(filters: &mut Vec<String>, key: String) {
    if let Some(index) = filters.iter().position(|filter| *filter == key) {
        filters.remove(index);
    } else {
        filters.push(key);
    }
}

/// Multi-select built-in and exclusion-header tags. Selected tags use AND semantics.
fn masonry_tag_filter_button(
    ui: &mut egui::Ui,
    filters: &mut Vec<String>,
    headers: &[(String, String, String, bool)],
) -> bool {
    let selected_count = filters.len();
    let label = if selected_count == 0 {
        "Tags".to_owned()
    } else {
        format!("Tags ({selected_count})")
    };
    let mut changed = false;
    egui::ComboBox::from_id_salt("masonry_tags")
        .selected_text((
            crate::app::ui::icon_atom(crate::app::ui::SvgIcon::Inspect),
            label,
        ))
        // Several tags can be picked in one visit.
        .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
        .show_ui(ui, |menu| {
            menu.set_min_width(230.0);
            menu.label(
                egui::RichText::new("Match all selected tags")
                    .small()
                    .weak(),
            );
            if !filters.is_empty() && menu.button("Clear selected tags").clicked() {
                filters.clear();
                changed = true;
            }
            menu.separator();
            use crate::app::ui::SvgIcon;
            for (key, label, icon) in [
                ("favorite", "Favorites", SvgIcon::FavoriteHeartOutline),
                ("map-data", "Map data available", SvgIcon::Map),
            ] {
                let selected = tag_filter_key_is_selected(filters, key);
                let row = tag_row(menu, selected, label);
                let ink = menu.visuals().text_color();
                let at = egui::Rect::from_center_size(tag_mark(&row), egui::vec2(14.0, 14.0));
                crate::app::ui::paint_svg_icon(menu, at, icon, ink);
                if row.clicked() {
                    toggle_tag_filter(filters, key.to_owned());
                    changed = true;
                }
            }
            menu.separator();
            menu.label(egui::RichText::new("Tags").strong());
            let system = ("system".to_owned(), "System", egui::Color32::GRAY);
            let custom = headers.iter().map(|(id, name, color, _)| {
                let color = egui::Color32::from_hex(color).unwrap_or(egui::Color32::GRAY);
                (format!("header:{id}"), name.as_str(), color)
            });
            for (key, name, color) in std::iter::once(system).chain(custom) {
                let row = tag_row(menu, tag_filter_key_is_selected(filters, &key), name);
                menu.painter().circle_filled(tag_mark(&row), 4.5, color);
                if row.clicked() {
                    toggle_tag_filter(filters, key);
                    changed = true;
                }
            }
            if headers.is_empty() {
                menu.label(egui::RichText::new("No custom tags are defined.").weak());
            }
        });
    changed
}

/// A full-width menu row that highlights like other drop-down entries,
/// with room on the left for an icon or colour dot.
fn tag_row(menu: &mut egui::Ui, selected: bool, label: &str) -> egui::Response {
    let button = egui::Button::selectable(selected, format!("       {label}"))
        .right_text("")
        .min_size(egui::vec2(menu.available_width(), 0.0));
    menu.add(button)
}

fn tag_mark(row: &egui::Response) -> egui::Pos2 {
    row.rect.left_center() + egui::vec2(13.0, 0.0)
}

fn masonry_search_box(ui: &mut egui::Ui, tab_id: u64, search: &mut String, width: f32) {
    let id = egui::Id::unique(("masonry_search", tab_id));
    if ui.input_mut(|input| input.consume_key(egui::Modifiers::COMMAND, egui::Key::F)) {
        ui.memory_mut(|memory| memory.request_focus(id));
    }
    let focused = ui.memory(|memory| memory.has_focus(id));
    let stroke = if focused {
        ui.visuals().selection.stroke
    } else {
        ui.visuals().widgets.inactive.bg_stroke
    };
    egui::Frame::new()
        .fill(ui.visuals().extreme_bg_color)
        .stroke(stroke)
        .corner_radius(crate::ui_theme::widget_corner_radius(ui.ctx()))
        .inner_margin(egui::Margin::symmetric(8, 3))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label("🔍");
                // Keep room for the clear button so the box never changes width.
                let text_width = (width - 70.0).max(40.0);
                ui.add_sized(
                    egui::vec2(text_width, 22.0),
                    egui::TextEdit::singleline(search)
                        .id(id)
                        .frame(egui::Frame::NONE)
                        .hint_text("Search names, types, sizes, dimensions…"),
                );
                if search.is_empty() {
                    ui.add_space(24.0);
                } else if crate::app::ui::small_button(ui, "×")
                    .on_hover_text("Clear search")
                    .clicked()
                {
                    search.clear();
                }
            });
        });
}

impl crate::app::types::ViewerApp {
    /// Returns true when a non-viewer workspace rendered the central surface.
    pub(crate) fn render_active_workspace(
        &mut self,
        ui: &mut egui::Ui,
        ctx: &egui::Context,
    ) -> bool {
        if self.workspace.active_kind() != WorkspaceTabKind::Masonry {
            self.masonry_visible_sources.clear();
            crate::app::queues::update_masonry_thumbnail_visibility(&HashSet::new());
        }
        match self.workspace.active_kind() {
            WorkspaceTabKind::Viewer => {
                if self.is_home_surface_active() && !self.workspace.session_prompt {
                    self.render_welcome_ui(ctx, ui);
                    true
                } else {
                    false
                }
            }
            WorkspaceTabKind::Image => false,
            WorkspaceTabKind::Masonry => {
                crate::app::ui::render_masonry_header(self, ui, ctx);
                self.render_masonry_workspace(ui, ctx);
                true
            }
            WorkspaceTabKind::Compare => {
                self.render_compare_workspace(ui, ctx);
                true
            }
            WorkspaceTabKind::Map => {
                crate::app::queues::render_map_tab(self, ui, ctx);
                true
            }
            WorkspaceTabKind::Welcome => {
                if !self.workspace.session_prompt {
                    self.render_welcome_ui(ctx, ui);
                }
                true
            }
        }
    }

    pub(super) fn render_masonry_workspace(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        // Dimension metadata must be applied before Masonry computes its
        // shortest-column layout. Defer completed thumbnail uploads until after
        // this frame has recalculated which cards are actually visible.
        self.collect_masonry_dimensions();
        self.handle_panel_middle_click(ui, ctx);
        let Some(tab_index) = self
            .workspace
            .tabs
            .get(self.workspace.active_index)
            .map(|tab| {
                self.workspace
                    .tabs
                    .iter()
                    .position(|candidate| candidate.id == tab.id)
                    .unwrap_or(self.workspace.active_index)
            })
        else {
            return;
        };

        let mut action: Option<MasonryAction> = None;
        let mut reload_folder = false;
        let mut visibility_changed = false;
        let mut open_map = false;
        let mut selected_sort_method = self.sort_method;
        let previous_tile_size = self.workspace.tabs[tab_index]
            .masonry_tile_size
            .clamp(76.0, 512.0);
        let mut tile_size = previous_tile_size;
        let mut persist_tile_size = false;
        let mut grid_layout = self.settings_manager.get().masonry_grid_layout;
        let mut persist_grid_layout = false;
        let tab_id = self.workspace.tabs[tab_index].id;
        let selection_mode = self.workspace.tabs[tab_index].selection_mode;
        let has_pending_compare_target = self.workspace.pending_compare_target_id.is_some();

        // Masonry is a bottom-docked workspace: the image grid owns the flexible
        // area and scrolls independently, while the themed two/three-row toolbar
        // stays anchored to the bottom edge of the central view.
        let layout_rect = ui
            .available_rect_before_wrap()
            .intersect(ui.clip_rect())
            .intersect(self.main_view_rect(ctx));
        if layout_rect.width() < 80.0 || layout_rect.height() < 40.0 {
            self.masonry_visible_sources.clear();
            crate::app::queues::update_masonry_thumbnail_visibility(&HashSet::new());
            return;
        }
        // Prepare source dimensions in 32-entry batches. Only the first
        // unfinished batch is active, and each completed prefix can be shown
        // immediately while the next batch is being scanned.
        let masonry_dimensions_ready = self.prepare_masonry_dimensions_for_layout(tab_index, ctx);
        let available_extensions = {
            let tab = &mut self.workspace.tabs[tab_index];
            if tab.masonry_available_extensions.is_none() {
                tab.masonry_available_extensions = Some(collect_masonry_extensions(&tab.entries));
            }
            let extensions = tab
                .masonry_available_extensions
                .as_ref()
                .cloned()
                .unwrap_or_default();

            // A collection change can make a previously selected extension
            // unavailable. Reset it rather than keeping a filter that cannot
            // be selected from the current view's format list.
            if !tab.extension_filter.is_empty()
                && !extensions
                    .iter()
                    .any(|extension| extension.eq_ignore_ascii_case(&tab.extension_filter))
            {
                tab.extension_filter.clear();
            }
            extensions
        };
        let (masonry_dimensions_ready_count, masonry_dimensions_complete) = {
            let tab = &self.workspace.tabs[tab_index];
            (
                tab.masonry_dimensions_ready_count,
                tab.masonry_dimensions_prepared_revision == Some(tab.masonry_groups_revision),
            )
        };

        // The footer wraps on narrow windows, so use the height it had last frame.
        let footer_height_id = egui::Id::unique(("masonry_footer_height", selection_mode));
        let footer_height = ctx
            .data(|data| data.get_temp::<f32>(footer_height_id))
            .unwrap_or(if selection_mode { 120.0 } else { 86.0 });
        let footer_bottom = layout_rect.bottom();
        let footer_top = (footer_bottom - footer_height).max(layout_rect.top());
        let footer_rect = egui::Rect::from_min_max(
            egui::pos2(layout_rect.left(), footer_top),
            egui::pos2((layout_rect.right()).max(layout_rect.left()), footer_bottom),
        );
        let content_rect = egui::Rect::from_min_max(
            egui::pos2(layout_rect.left(), layout_rect.top()),
            egui::pos2(
                (layout_rect.right()).max(layout_rect.left()),
                (footer_top).max(layout_rect.top()),
            ),
        );

        // Temporarily take ownership of the Masonry entry vector while building
        // the scroll area. Cloning the complete collection here used to duplicate
        // every PathBuf/archive name on every repaint for large folders.
        let masonry_entries = std::mem::take(&mut self.workspace.tabs[tab_index].entries);

        // Only entries intersecting the current Masonry viewport should keep
        // exclusive Masonry thumbnail work alive.
        let mut visible_masonry_sources = HashSet::new();
        let mut neighbours = super::masonry_prefetch::Neighbours::default();

        // The content scroll area is constrained to the actual remaining CentralPanel
        // rect, which already accounts for both docked sidebars. The scrollbar is
        // widened and kept inside that rect; no outer-window subtraction is needed.
        ui.scope_builder(
            egui::UiBuilder::new()
                .max_rect(content_rect)
                .layout(egui::Layout::top_down(egui::Align::Min)),
            |content_ui| {
                {
                    let scroll_style = &mut content_ui.spacing_mut().scroll;
                    scroll_style.floating = true;
                    scroll_style.bar_width = 12.0;
                    scroll_style.handle_min_length = 32.0;
                    scroll_style.bar_inner_margin = 4.0;
                    scroll_style.bar_outer_margin = 2.0;
                }
                egui::ScrollArea::vertical()
                    .id_salt(("masonry_scroll", tab_id))
                    .auto_shrink([false, false])
                    .content_margin(egui::Margin {
                        left: 16,
                        right: 16,
                        top: 4,
                        bottom: 4,
                    })
                    .show(content_ui, |scroll_ui| {
                        if !masonry_dimensions_ready {
                            scroll_ui.centered_and_justified(|loading_ui| {
                                loading_ui.vertical_centered(|loading_ui| {
                                    loading_ui.add(egui::Spinner::new());
                                    loading_ui
                                        .label("Preparing Masonry layout from image dimensions…");
                                });
                            });
                            return;
                        }
                        let viewport_width = scroll_ui.available_width().max(1.0);
                        scroll_ui.set_min_width(viewport_width);
                        scroll_ui.set_max_width(viewport_width);
                        scroll_ui.horizontal(|outer| {
                            outer.spacing_mut().item_spacing.x = 8.0; //column spacing
                            outer.vertical(|grid_ui| {
                                let content_width = (viewport_width - 1.0).max(1.0);
                                grid_ui.set_min_width(content_width);
                                grid_ui.set_max_width(content_width);
                                let entries = masonry_entries.as_slice();
                                let (
                                    mut selected,
                                    search,
                                    extension_filter,
                                    masonry_tag_filters,
                                    folder_masonry,
                                    recursive,
                                    directory,
                                    preferred_size,
                                    groups_revision,
                                ) = {
                                    let tab = &self.workspace.tabs[tab_index];
                                    (
                                        tab.selected.clone(),
                                        tab.search.to_lowercase(),
                                        tab.extension_filter.to_lowercase(),
                                        tab.masonry_tag_filters.clone(),
                                        tab.folder_masonry,
                                        tab.recursive,
                                        tab.directory.clone(),
                                        tab.masonry_tile_size,
                                        tab.masonry_groups_revision,
                                    )
                                };
                                let focus_entry_id = self.workspace.tabs[tab_index]
                                    .masonry_focus_entry_id
                                    .clone();
                                let visibility_revision = crate::imaging::visibility::revision();
                                let visibility_filter_active = !folder_masonry
                                    && crate::imaging::visibility::has_active_filters();
                                let metadata_tag_filter_active =
                                    crate::imaging::visibility::needs_tag_index();
                                if visibility_filter_active && !selected.is_empty() {
                                    let visible_selected_ids = entries
                                        .iter()
                                        .filter(|entry| {
                                            selected.contains(&entry.get_id())
                                                && super::helpers::masonry_entry_visible(
                                                    entry,
                                                    focus_entry_id.as_deref(),
                                                )
                                        })
                                        .map(ImageEntry::get_id)
                                        .collect::<HashSet<_>>();
                                    let tab = &mut self.workspace.tabs[tab_index];
                                    tab.selected.retain(|id| visible_selected_ids.contains(id));
                                    selected = tab.selected.clone();
                                }
                                let selected_entries = if selected.is_empty() {
                                    Vec::new()
                                } else {
                                    entries
                                        .iter()
                                        .filter(|entry| {
                                            selected.contains(&entry.get_id())
                                                && (!visibility_filter_active
                                                    || super::helpers::masonry_entry_visible(
                                                        entry,
                                                        focus_entry_id.as_deref(),
                                                    ))
                                        })
                                        .collect::<Vec<_>>()
                                };
                                let headers_enabled =
                                    self.settings_manager.get().masonry_show_folder_headers;
                                let groups_fingerprint = {
                                    let mut hasher =
                                        std::collections::hash_map::DefaultHasher::new();
                                    groups_revision.hash(&mut hasher);
                                    search.hash(&mut hasher);
                                    extension_filter.hash(&mut hasher);
                                    folder_masonry.hash(&mut hasher);
                                    recursive.hash(&mut hasher);
                                    directory.hash(&mut hasher);
                                    headers_enabled.hash(&mut hasher);
                                    metadata_tag_filter_active.hash(&mut hasher);
                                    masonry_tag_filters.hash(&mut hasher);
                                    if masonry_tag_filters
                                        .iter()
                                        .any(|filter| filter == "favorite")
                                    {
                                        self.favorite_paths.hash(&mut hasher);
                                    }
                                    if masonry_tag_filters
                                        .iter()
                                        .any(|filter| filter == "map-data")
                                    {
                                        crate::app::queues::location_generation().hash(&mut hasher);
                                    }
                                    visibility_revision.hash(&mut hasher);
                                    entries.len().hash(&mut hasher);
                                    masonry_dimensions_ready_count.hash(&mut hasher);
                                    super::tag_index::generation().hash(&mut hasher);
                                    hasher.finish()
                                };

                                // Filtering and grouping used to walk every entry and
                                // allocate a new set of folder vectors on every scroll
                                // repaint. Cache source indices instead; the entries
                                // themselves stay in their existing collection vector.
                                let cached_groups = self.workspace.tabs[tab_index]
                                    .masonry_groups_cache
                                    .as_ref()
                                    .filter(|cache| cache.fingerprint == groups_fingerprint)
                                    .map(|cache| Arc::clone(&cache.groups));
                                let groups = if let Some(groups) = cached_groups {
                                    groups
                                } else {
                                    let query = super::masonry_search::MasonryQuery::parse(&search);
                                    if query.needs_tags() || metadata_tag_filter_active {
                                        super::tag_index::request(
                                            entries.iter().filter_map(|entry| match entry {
                                                ImageEntry::File(path) => Some(path),
                                                _ => None,
                                            }),
                                            ctx,
                                        );
                                    }
                                    let filtered_indices = if query.is_empty()
                                        && extension_filter.is_empty()
                                        && masonry_tag_filters.is_empty()
                                        && !visibility_filter_active
                                    {
                                        (0..masonry_dimensions_ready_count.min(entries.len()))
                                            .collect::<Vec<_>>()
                                    } else {
                                        entries
                                            .iter()
                                            .take(masonry_dimensions_ready_count)
                                            .enumerate()
                                            .filter_map(|(index, entry)| {
                                                let name = entry_display_name(entry).to_lowercase();
                                                let ext = Path::new(&name)
                                                    .extension()
                                                    .and_then(|value| value.to_str())
                                                    .unwrap_or("");
                                                let dimensions = self.workspace.tabs[tab_index]
                                                    .masonry_dimensions
                                                    .get(&entry.get_id())
                                                    .copied();
                                                let visible = !visibility_filter_active
                                                    || super::helpers::masonry_entry_visible(
                                                        entry,
                                                        focus_entry_id.as_deref(),
                                                    );
                                                (visible
                                                    && (extension_filter.is_empty()
                                                        || ext == extension_filter)
                                                    && query.matches(entry, dimensions)
                                                    && super::masonry_search::matches_tag_filters(
                                                        entry,
                                                        &masonry_tag_filters,
                                                        &self.favorite_paths,
                                                        ctx,
                                                    ))
                                                .then_some(index)
                                            })
                                            .collect::<Vec<_>>()
                                    };

                                    // Recursive Folder Masonry always benefits from
                                    // folder sections. Otherwise detect the first
                                    // different parent only once per collection/filter.
                                    let contains_archive = filtered_indices.iter().any(|index| {
                                        matches!(
                                            &entries[*index],
                                            ImageEntry::Zip(_)
                                                | ImageEntry::S7z(_)
                                                | ImageEntry::Rar(_)
                                        )
                                    });
                                    let show_folder_headers = if !headers_enabled {
                                        false
                                    } else if folder_masonry && recursive {
                                        true
                                    } else if contains_archive {
                                        true
                                    } else if let Some(first_index) = filtered_indices.first() {
                                        let first = entry_folder_parts(
                                            &entries[*first_index],
                                            directory.as_deref(),
                                        );
                                        filtered_indices.iter().skip(1).any(|index| {
                                            entry_folder_parts(
                                                &entries[*index],
                                                directory.as_deref(),
                                            ) != first
                                        })
                                    } else {
                                        false
                                    };

                                    let mut groups: Vec<(String, Vec<usize>)> = Vec::new();
                                    if show_folder_headers {
                                        let mut group_indices = HashMap::<String, usize>::new();
                                        for entry_index in filtered_indices {
                                            let label = entry_breadcrumb(
                                                &entries[entry_index],
                                                directory.as_deref(),
                                            );
                                            if let Some(group_index) =
                                                group_indices.get(&label).copied()
                                            {
                                                groups[group_index].1.push(entry_index);
                                            } else {
                                                let group_index = groups.len();
                                                group_indices.insert(label.clone(), group_index);
                                                groups.push((label, vec![entry_index]));
                                            }
                                        }
                                    } else {
                                        groups.push((String::new(), filtered_indices));
                                    }

                                    let groups = Arc::new(groups);
                                    let active_layout_keys = groups
                                        .iter()
                                        .map(|(label, _)| label.clone())
                                        .collect::<HashSet<_>>();
                                    self.workspace.tabs[tab_index]
                                        .masonry_layout_cache
                                        .retain(|key, _| active_layout_keys.contains(key));
                                    self.workspace.tabs[tab_index].masonry_groups_cache =
                                        Some(MasonryGroupsCache {
                                            fingerprint: groups_fingerprint,
                                            groups: Arc::clone(&groups),
                                        });
                                    groups
                                };

                                let no_matches =
                                    groups.first().is_none_or(|(_, indices)| indices.is_empty());
                                if no_matches {
                                    grid_ui.allocate_ui_with_layout(
                                        egui::vec2(
                                            content_width,
                                            (content_rect.height() - 32.0).max(60.0),
                                        ),
                                        egui::Layout::top_down(egui::Align::Center),
                                        |empty_ui| {
                                            empty_ui.add_space(
                                                (content_rect.height() * 0.25).max(20.0),
                                            );
                                            empty_ui.label(if entries.is_empty() {
                                                "No supported images in this collection."
                                            } else if !masonry_dimensions_complete {
                                                "Preparing the next Masonry batch…"
                                            } else {
                                                "No images match the current filters."
                                            });
                                        },
                                    );
                                } else {
                                    let group_count = groups.len();
                                    for (group_index, (folder_label, group_entry_indices)) in
                                        groups.iter().enumerate()
                                    {
                                        let mut render_group = true;
                                        if !folder_label.is_empty() {
                                            let focus_is_in_group = self.workspace.tabs[tab_index]
                                                .masonry_focus_entry_id
                                                .as_ref()
                                                .is_some_and(|focus_id| {
                                                    group_entry_indices.iter().any(|entry_index| {
                                                        entries[*entry_index].get_id()
                                                            == focus_id.as_str()
                                                    })
                                                });
                                            if focus_is_in_group {
                                                self.workspace.tabs[tab_index]
                                                    .collapsed_folders
                                                    .remove(folder_label);
                                            }
                                            let header_width = grid_ui.available_width();
                                            let collapsed = !focus_is_in_group
                                                && self.workspace.tabs[tab_index]
                                                    .collapsed_folders
                                                    .contains(folder_label);
                                            let (header_rect, header_response) = grid_ui
                                                .allocate_exact_size(
                                                    egui::vec2(header_width, 26.0),
                                                    egui::Sense::click(),
                                                );
                                            let visuals = grid_ui.visuals().clone();
                                            let fill = if header_response.hovered() {
                                                visuals.widgets.hovered.bg_fill
                                            } else {
                                                visuals.faint_bg_color
                                            };
                                            let painter = grid_ui.painter();
                                            let header_radius =
                                                crate::ui_theme::widget_corner_radius(
                                                    grid_ui.ctx(),
                                                );
                                            painter.rect_filled(header_rect, header_radius, fill);
                                            if header_response.hovered() {
                                                painter.rect_stroke(
                                                    header_rect,
                                                    header_radius,
                                                    visuals.widgets.hovered.fg_stroke,
                                                    egui::StrokeKind::Inside,
                                                );
                                            }
                                            painter.text(
                                                egui::pos2(
                                                    header_rect.left() + 9.0,
                                                    header_rect.center().y,
                                                ),
                                                egui::Align2::LEFT_CENTER,
                                                if collapsed { "▸" } else { "▾" },
                                                egui::FontId::proportional(24.0),
                                                visuals.text_color(),
                                            );
                                            let archive_group = group_entry_indices
                                                .first()
                                                .and_then(|entry_index| entries.get(*entry_index))
                                                .is_some_and(|entry| {
                                                    matches!(
                                                        entry,
                                                        ImageEntry::Zip(_)
                                                            | ImageEntry::S7z(_)
                                                            | ImageEntry::Rar(_)
                                                    )
                                                });
                                            if archive_group {
                                                let icon_rect = egui::Rect::from_center_size(
                                                    egui::pos2(
                                                        header_rect.left() + 36.0,
                                                        header_rect.center().y,
                                                    ),
                                                    egui::Vec2::splat(16.0),
                                                );
                                                crate::app::ui::paint_svg_icon(
                                                    grid_ui,
                                                    icon_rect,
                                                    crate::app::ui::SvgIcon::ContextArchive,
                                                    visuals.text_color(),
                                                );
                                                painter.text(
                                                    egui::pos2(
                                                        header_rect.left() + 49.0,
                                                        header_rect.center().y,
                                                    ),
                                                    egui::Align2::LEFT_CENTER,
                                                    folder_label,
                                                    egui::FontId::proportional(16.0),
                                                    visuals.text_color(),
                                                );
                                            } else {
                                                painter.text(
                                                    egui::pos2(
                                                        header_rect.left() + 26.0,
                                                        header_rect.center().y,
                                                    ),
                                                    egui::Align2::LEFT_CENTER,
                                                    format!("📁 {folder_label}"),
                                                    egui::FontId::proportional(16.0),
                                                    visuals.text_color(),
                                                );
                                            }
                                            painter.text(
                                                egui::pos2(
                                                    header_rect.right() - 9.0,
                                                    header_rect.center().y,
                                                ),
                                                egui::Align2::RIGHT_CENTER,
                                                format!("{} images", group_entry_indices.len()),
                                                egui::FontId::proportional(14.0),
                                                visuals.weak_text_color(),
                                            );
                                            if header_response.clicked() {
                                                let collapsed_folders = &mut self.workspace.tabs
                                                    [tab_index]
                                                    .collapsed_folders;
                                                if collapsed {
                                                    collapsed_folders.remove(folder_label);
                                                } else {
                                                    collapsed_folders
                                                        .insert(folder_label.to_owned());
                                                }
                                            }
                                            render_group = !collapsed;
                                            if render_group {
                                                grid_ui.add_space(4.0);
                                            }
                                        }
                                        if render_group {
                                            self.render_masonry_group(
                                                grid_ui,
                                                tab_index,
                                                tab_id,
                                                entries,
                                                group_entry_indices,
                                                &selected,
                                                &selected_entries,
                                                preferred_size,
                                                folder_label,
                                                &mut visible_masonry_sources,
                                                &mut neighbours,
                                                ctx,
                                                &mut action,
                                            );
                                        }
                                        if group_index + 1 < group_count {
                                            grid_ui.add_space(8.0);
                                        }
                                    }
                                }
                                if !masonry_dimensions_complete {
                                    grid_ui.add_space(14.0);
                                    grid_ui.horizontal(|loading_ui| {
                                        loading_ui.spinner();
                                        loading_ui.label(format!(
                                            "Preparing the next 32 images… ({}/{})",
                                            masonry_dimensions_ready_count,
                                            entries.len()
                                        ));
                                    });
                                }
                            });
                            outer.add_space(12.0);
                        });
                        scroll_ui.add_space(12.0);
                    });
            },
        );

        // Nearby rows are prepared once the visible ones are done. Their jobs
        // count as wanted, so they are neither cancelled nor thrown away.
        self.prefetch_masonry_neighbours(
            neighbours,
            &masonry_entries,
            &mut visible_masonry_sources,
            ctx,
        );
        self.masonry_visible_sources = visible_masonry_sources.clone();
        crate::app::queues::update_masonry_thumbnail_visibility(&visible_masonry_sources);
        // Restore the collection before drawing the footer or dispatching any
        // deferred actions; those controls operate on the tab's owned entries.
        self.workspace.tabs[tab_index].entries = masonry_entries;
        // Read with the collection back in its tab.
        let map_location =
            self.masonry_map_location(tab_index, &self.workspace.tabs[tab_index].entries, ctx);

        // Collect only after the current viewport has been recomputed and the
        // tab's entries restored. This prevents just-finished off-screen work
        // from being uploaded using stale visibility and preserves aspect-ratio
        // propagation into the active tab.
        self.collect_sidebar_thumbnails(ctx);

        // Look-aware bottom dock. Normal mode is exactly two rows; selection mode
        // adds only one third row for bulk selection and file-management actions.
        let settings = self.settings_manager.get().clone();
        let surface = crate::ui_theme::main_view_surface_color(
            ctx,
            &settings.main_view_background,
            settings.main_view_background_opacity,
        );
        let theme_tokens = crate::ui_theme::active_theme_paint_tokens(ctx);
        let dock_corner_radius = crate::ui_theme::dock_corner_radius(ctx);
        let dock_stroke = match theme_tokens.as_ref().map(|tokens| tokens.dock_border_style) {
            Some(crate::ui_theme::ThemeBorderStyle::Solid) => {
                ui.visuals().widgets.noninteractive.bg_stroke
            }
            Some(crate::ui_theme::ThemeBorderStyle::Beveled)
                if theme_tokens
                    .as_ref()
                    .is_some_and(|tokens| tokens.bevel.is_some()) =>
            {
                egui::Stroke::NONE
            }
            Some(crate::ui_theme::ThemeBorderStyle::Beveled) => {
                ui.visuals().widgets.noninteractive.bg_stroke
            }
            Some(crate::ui_theme::ThemeBorderStyle::None) | None => egui::Stroke::NONE,
        };

        ui.scope_builder(
            egui::UiBuilder::new()
                .max_rect(footer_rect)
                .layout(egui::Layout::top_down(egui::Align::Min)),
            |footer_ui| {
                let dock_frame_response = egui::Frame::new()
                    .fill(surface)
                    .stroke(dock_stroke)
                    .corner_radius(dock_corner_radius)
                    .inner_margin(egui::Margin::symmetric(12, 6))
                    .outer_margin(egui::Margin {
                        left: 12,
                        right: 12,
                        top: 0,
                        bottom: 8,
                    })
                    .show(footer_ui, |dock| {
                        dock.spacing_mut().item_spacing.y = 6.0;
                        let matched = self.workspace.tabs[tab_index]
                            .masonry_groups_cache
                            .as_ref()
                            .map_or(0, |cache| {
                                cache.groups.iter().map(|(_, indices)| indices.len()).sum()
                            });
                        let tab = &mut self.workspace.tabs[tab_index];
                        let filtering = !tab.search.trim().is_empty()
                            || !tab.extension_filter.is_empty()
                            || !tab.masonry_tag_filters.is_empty();

                        // Row 1: where we are, the tile size, and how many images are showing.
                        // The count and Select toggle move to their own line
                        // when the window is too narrow to share this one.
                        let summary_width_id =
                            egui::Id::unique(("masonry_summary_width", tab.id, selection_mode));
                        let summary_width = dock
                            .ctx()
                            .data(|data| data.get_temp::<f32>(summary_width_id))
                            .unwrap_or(240.0);
                        dock.horizontal_wrapped(|row| {
                            row.label(egui::RichText::new(tab.title.clone()).strong());
                            if let Some(directory_name) =
                                tab.directory.as_ref().and_then(|path| path.file_name())
                            {
                                let name = directory_name.to_string_lossy();
                                // Long folder names are shortened, not allowed to push.
                                let limit = (row.max_rect().width() * 0.3).max(60.0);
                                row.scope(|scope| {
                                    scope.set_max_width(limit);
                                    scope.add(egui::Label::new(name).truncate());
                                });
                            }
                            row.add_space(12.0);
                            egui::ComboBox::from_id_salt(("masonry_sort", tab.id))
                                .width(132.0)
                                .selected_text(sort_method_label(selected_sort_method))
                                .show_ui(row, |menu| {
                                    use crate::imaging::sort::SortMethod;
                                    for (method, label) in [
                                        (SortMethod::Natural, "Name (natural)"),
                                        (SortMethod::DateNewest, "Newest first"),
                                        (SortMethod::DateOldest, "Oldest first"),
                                        (SortMethod::SizeLargest, "Largest first"),
                                        (SortMethod::SizeSmallest, "Smallest first"),
                                        (SortMethod::Shuffle, "Random"),
                                    ] {
                                        menu.selectable_value(
                                            &mut selected_sort_method,
                                            method,
                                            label,
                                        );
                                    }
                                });
                            let was_grid = grid_layout;
                            egui::ComboBox::from_id_salt(("masonry_style", tab.id))
                                .width(92.0)
                                .selected_text((
                                    crate::app::ui::icon_atom(crate::app::ui::SvgIcon::Masonry),
                                    if grid_layout { "Grid" } else { "Masonry" },
                                ))
                                .show_ui(row, |menu| {
                                    menu.selectable_value(&mut grid_layout, false, "Masonry");
                                    menu.selectable_value(&mut grid_layout, true, "Grid");
                                })
                                .response
                                .on_hover_text("Layout style");
                            persist_grid_layout = was_grid != grid_layout;
                            // Label and slider wrap together.
                            let size_group = egui::vec2(200.0, row.spacing().interact_size.y);
                            row.allocate_ui_with_layout(
                                size_group,
                                egui::Layout::left_to_right(egui::Align::Center),
                                |group| {
                                    group.label("Size");
                                    let size_response = group.add(
                                        egui::Slider::new(&mut tile_size, 76.0..=512.0)
                                            .step_by(4.0)
                                            .show_value(true),
                                    );
                                    persist_tile_size = size_response.drag_stopped()
                                        || (size_response.changed() && !size_response.dragged());
                                },
                            );
                            if row.available_size_before_wrap().x < summary_width + 8.0 {
                                row.end_row();
                            }
                            row.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |right| {
                                    if right
                                        .add(
                                            crate::app::ui::AppButton::new(if tab.selection_mode {
                                                "Finish selecting"
                                            } else {
                                                "Select"
                                            })
                                            .selected(tab.selection_mode),
                                        )
                                        .clicked()
                                    {
                                        tab.selection_mode = !tab.selection_mode;
                                        if !tab.selection_mode {
                                            tab.selected.clear();
                                        }
                                    }
                                    if super::tag_index::is_working() {
                                        right.spinner();
                                        right.label("Reading tags…");
                                    }
                                    let shown = if filtering {
                                        format!("{matched} of {} images", tab.entries.len())
                                    } else {
                                        format!("{} images", tab.entries.len())
                                    };
                                    if selection_mode {
                                        right.strong(format!("{} selected", tab.selected.len()));
                                        right.label(format!("{shown} ·"));
                                    } else {
                                        right.label(shown);
                                    }
                                    if filtering && right.link("Clear filters").clicked() {
                                        tab.search.clear();
                                        tab.extension_filter.clear();
                                        tab.masonry_tag_filters.clear();
                                        tab.invalidate_masonry_layout();
                                    }
                                    let used = right.min_rect().width();
                                    if (used - summary_width).abs() > 0.5 {
                                        right.ctx().data_mut(|data| {
                                            data.insert_temp(summary_width_id, used)
                                        });
                                        right.ctx().request_repaint();
                                    }
                                },
                            );
                        });

                        // Row 2 exists only while selection mode is active. Use the
                        // frame-start state so the footer height and row count always
                        // agree; toggles take effect on the immediately following frame.
                        if selection_mode {
                            dock.horizontal_wrapped(|actions| {
                                if crate::app::ui::button(actions, "Select all")
                                    .on_hover_text("Select all filtered images (Ctrl+A)")
                                    .clicked()
                                {
                                    select_all_filtered_masonry_entries(
                                        tab,
                                        &self.favorite_paths,
                                        ctx,
                                    );
                                }
                                if crate::app::ui::button(actions, "Invert selection")
                                    .on_hover_text("Invert selection of filtered images (Ctrl+I)")
                                    .clicked()
                                {
                                    invert_filtered_masonry_selection(
                                        tab,
                                        &self.favorite_paths,
                                        ctx,
                                    );
                                }
                                if actions
                                    .add(
                                        crate::app::ui::AppButton::new("Clear")
                                            .icon(crate::app::ui::SvgIcon::CaptionClose),
                                    )
                                    .clicked()
                                {
                                    tab.selected.clear();
                                }
                                if actions
                                    .add(
                                        crate::app::ui::AppButton::new("View selected")
                                            .icon(crate::app::ui::SvgIcon::Eye),
                                    )
                                    .clicked()
                                {
                                    action = Some(MasonryAction::ViewSelected);
                                }
                                if actions
                                    .add(
                                        crate::app::ui::AppButton::new("Print selected")
                                            .icon(crate::app::ui::SvgIcon::Printer)
                                            .enabled(!tab.selected.is_empty()),
                                    )
                                    .clicked()
                                {
                                    action = Some(MasonryAction::Print);
                                }
                                let compare_minimum =
                                    if has_pending_compare_target { 1 } else { 2 };
                                let compare_label = if has_pending_compare_target {
                                    "Add to Compare"
                                } else {
                                    "Compare"
                                };
                                if actions
                                    .add(
                                        crate::app::ui::AppButton::new(compare_label)
                                            .icon(crate::app::ui::SvgIcon::ContextCompare)
                                            .enabled(tab.selected.len() >= compare_minimum),
                                    )
                                    .clicked()
                                {
                                    action = Some(MasonryAction::Compare);
                                }
                                if actions
                                    .add(
                                        crate::app::ui::AppButton::new("Copy / Extract…")
                                            .icon(crate::app::ui::SvgIcon::ContextCopy)
                                            .enabled(!tab.selected.is_empty()),
                                    )
                                    .clicked()
                                {
                                    action = Some(MasonryAction::Copy);
                                }
                                let all_files = !tab.selected.is_empty()
                                    && tab
                                        .entries
                                        .iter()
                                        .filter(|entry| tab.selected.contains(&entry.get_id()))
                                        .all(|entry| matches!(entry, ImageEntry::File(_)));
                                if actions
                                    .add(
                                        crate::app::ui::AppButton::new("Move…")
                                            .icon(crate::app::ui::SvgIcon::ContextMove)
                                            .enabled(all_files),
                                    )
                                    .clicked()
                                {
                                    action = Some(MasonryAction::Move);
                                }
                                if actions
                                    .add(
                                        crate::app::ui::AppButton::new("Rename…")
                                            .icon(crate::app::ui::SvgIcon::ContextRename)
                                            .enabled(!tab.selected.is_empty()),
                                    )
                                    .clicked()
                                {
                                    action = Some(MasonryAction::RenameSelected);
                                }
                                if actions
                                    .add(
                                        crate::app::ui::AppButton::new("Share…")
                                            .icon(crate::app::ui::SvgIcon::ContextShare)
                                            .enabled(!tab.selected.is_empty()),
                                    )
                                    .clicked()
                                {
                                    action = Some(MasonryAction::ShareSelected);
                                }
                                if actions
                                    .add(
                                        crate::app::ui::AppButton::new("Delete…")
                                            .icon(crate::app::ui::SvgIcon::ContextDelete)
                                            .enabled(!tab.selected.is_empty()),
                                    )
                                    .clicked()
                                {
                                    action = Some(MasonryAction::Delete);
                                }
                            });
                        }
                        dock.separator();

                        // Row 3: a search box that takes all the free width, with
                        // the Select toggle pinned at the right.
                        dock.horizontal(|row| {
                            let search_width = (row.available_width() - 54.0).max(80.0);
                            masonry_search_box(row, tab.id, &mut tab.search, search_width);
                            let help = row.add(crate::app::ui::AppButton::icon_only(
                                crate::app::ui::SvgIcon::Help,
                                "Search help",
                            ));
                            egui::Popup::menu(&help).show(|popup| {
                                popup.set_max_width(420.0);
                                popup.label(super::masonry_search::SEARCH_HELP);
                            });
                            if !egui::Popup::is_any_open(row.ctx()) {
                                help.on_hover_text(super::masonry_search::SEARCH_HELP);
                            }
                        });

                        // Row 4: search presets, format and sorting.
                        // Wraps rather than scrolling sideways.
                        dock.horizontal_wrapped(|controls| {
                            use crate::app::ui::SvgIcon;
                            let headers = crate::imaging::visibility::saved_headers();
                            let valid_header_ids = headers
                                .iter()
                                .map(|(id, ..)| format!("header:{id}"))
                                .collect::<HashSet<_>>();
                            let old_filter_count = tab.masonry_tag_filters.len();
                            tab.masonry_tag_filters.retain(|filter| {
                                matches!(filter.as_str(), "favorite" | "map-data" | "system")
                                    || valid_header_ids.contains(filter)
                            });
                            let stale_filters_removed =
                                old_filter_count != tab.masonry_tag_filters.len();
                            if masonry_tag_filter_button(
                                controls,
                                &mut tab.masonry_tag_filters,
                                &headers,
                            ) || stale_filters_removed
                            {
                                tab.invalidate_masonry_layout();
                            }
                            for (icon, title, options) in [
                                (SvgIcon::Crop, "Shape", SHAPE_PRESETS),
                                (SvgIcon::Inspect, "Resolution", RESOLUTION_PRESETS),
                                (SvgIcon::Resize, "Dimensions", DIMENSION_PRESETS),
                                (SvgIcon::OpenFile, "File size", FILE_SIZE_PRESETS),
                                (SvgIcon::CaptionClose, "Exclude", EXCLUDE_PRESETS),
                            ] {
                                preset_dropdown(
                                    controls,
                                    tab.id,
                                    &mut tab.search,
                                    icon,
                                    title,
                                    options,
                                );
                            }
                            controls.separator();
                            egui::ComboBox::from_id_salt(("masonry_format", tab.id))
                                .width(100.0)
                                .selected_text((
                                    crate::app::ui::icon_atom(SvgIcon::Image),
                                    if tab.extension_filter.is_empty() {
                                        "All formats".to_owned()
                                    } else {
                                        tab.extension_filter.to_uppercase()
                                    },
                                ))
                                .show_ui(controls, |menu| {
                                    menu.selectable_value(
                                        &mut tab.extension_filter,
                                        String::new(),
                                        "All formats",
                                    );
                                    for ext in &available_extensions {
                                        menu.selectable_value(
                                            &mut tab.extension_filter,
                                            ext.clone(),
                                            ext.to_uppercase(),
                                        );
                                    }
                                });
                            if super::visibility_menu::show(controls, tab) {
                                visibility_changed = true;
                            }
                            if map_location.is_some()
                                && controls
                                    .add(
                                        crate::app::ui::AppButton::new("Open Map")
                                            .icon(crate::app::ui::SvgIcon::Map),
                                    )
                                    .clicked()
                            {
                                open_map = true;
                            }
                            if tab.folder_masonry {
                                controls.checkbox(&mut tab.recursive, "Subfolders");
                                if crate::app::ui::small_button(controls, "↻")
                                    .on_hover_text("Refresh folder contents")
                                    .clicked()
                                {
                                    reload_folder = true;
                                }
                            }
                        });
                    });
                let height = dock_frame_response.response.rect.height();
                if (height - footer_height).abs() > 0.5 {
                    footer_ui
                        .ctx()
                        .data_mut(|data| data.insert_temp(footer_height_id, height));
                    footer_ui.ctx().request_repaint();
                }
                if theme_tokens.as_ref().is_some_and(|tokens| {
                    tokens.dock_border_style == crate::ui_theme::ThemeBorderStyle::Beveled
                        && tokens.bevel.is_some()
                }) {
                    crate::ui_theme::paint_theme_bevel(
                        footer_ui,
                        dock_frame_response.response.rect,
                        false,
                    );
                }
            },
        );

        if open_map && let Some(here) = map_location {
            let entries = self.masonry_mappable_entries(tab_index);
            self.open_map_tab(ctx, entries, here);
        }

        if persist_grid_layout {
            let _ = self
                .settings_manager
                .update(|settings| settings.masonry_grid_layout = grid_layout);
            ctx.request_repaint();
        }

        // The tile-size slider updates every open Masonry tab immediately, but
        // writes settings.ini only after the user finishes the adjustment.
        if (tile_size - previous_tile_size).abs() > f32::EPSILON {
            for tab in &mut self.workspace.tabs {
                if tab.kind == WorkspaceTabKind::Masonry {
                    tab.masonry_tile_size = tile_size;
                }
            }
            if persist_tile_size {
                let _ = self.settings_manager.update(|settings| {
                    settings.masonry_thumbnail_size = tile_size;
                });
            }
        }

        if selected_sort_method != self.sort_method {
            self.sort_method = selected_sort_method;
            let tab = &mut self.workspace.tabs[tab_index];
            crate::imaging::sort::sort_images(&mut tab.entries, self.sort_method);
            tab.invalidate_masonry_layout();
        }

        if visibility_changed {
            self.apply_visibility_change();
            ctx.request_repaint();
        } else if reload_folder {
            self.reload_folder_tab(tab_index);
        }

        if let Some(action) = action {
            self.handle_masonry_action(tab_index, action, ctx);
        }
    }
}

impl crate::app::types::ViewerApp {
    /// Invalidates whatever was built under the previous visibility rules.
    /// Lists a folder-backed tab again under the current rules and sort order.
    fn reload_folder_tab(&mut self, tab_index: usize) {
        let (directory, recursive) = {
            let tab = &self.workspace.tabs[tab_index];
            (tab.directory.clone(), tab.recursive)
        };
        if let Some(directory) = directory.filter(|_| self.workspace.tabs[tab_index].folder_masonry)
        {
            let paths = if recursive {
                let mut paths = crate::app::queues::collect_folder_images(&directory);
                crate::imaging::sort::sort_images(&mut paths, self.sort_method);
                paths
            } else {
                crate::imaging::loader::load_directory_images(&directory, self.sort_method)
            };
            let refreshed = paths.into_iter().map(ImageEntry::File).collect::<Vec<_>>();
            let valid_ids = refreshed
                .iter()
                .map(ImageEntry::get_id)
                .collect::<HashSet<_>>();
            let tab = &mut self.workspace.tabs[tab_index];
            tab.entries = refreshed;
            tab.invalidate_masonry_layout();
            tab.masonry_aspect_ratios
                .retain(|id, _| valid_ids.contains(id));
            tab.masonry_dimensions
                .retain(|id, _| valid_ids.contains(id));
            tab.selected.retain(|id| valid_ids.contains(id));
        }
    }

    /// Swaps in completed folder or local-collection listings.
    pub(crate) fn apply_relisted_tabs(&mut self, ctx: &egui::Context) {
        for listing in super::relist::finished() {
            ctx.request_repaint();
            match listing {
                super::relist::Listing::Folder {
                    tab_id,
                    directory,
                    recursive,
                    paths,
                } => {
                    let Some(tab_index) = self.workspace.tabs.iter().position(|tab| {
                        tab.id == tab_id
                            && tab.directory.as_ref() == Some(&directory)
                            && tab.recursive == recursive
                            && tab.folder_masonry
                    }) else {
                        continue;
                    };
                    let entries = paths.into_iter().map(ImageEntry::File).collect::<Vec<_>>();
                    self.sync_return_viewer_with_listing(
                        std::slice::from_ref(&directory),
                        recursive,
                        &entries,
                    );
                    let tab = &mut self.workspace.tabs[tab_index];
                    tab.entries = entries;
                    retain_valid_masonry_state(tab);
                }
                super::relist::Listing::Sources {
                    tab_id,
                    directories,
                    recursive,
                    entries,
                } => {
                    let Some(tab_index) = self.workspace.tabs.iter().position(|tab| {
                        tab.id == tab_id
                            && tab.kind == super::WorkspaceTabKind::Masonry
                            && !tab.folder_masonry
                            && tab.masonry_source_directories == directories
                            && tab.masonry_source_recursive == recursive
                    }) else {
                        continue;
                    };
                    self.sync_return_viewer_with_listing(&directories, recursive, &entries);
                    let tab = &mut self.workspace.tabs[tab_index];
                    tab.entries = entries;
                    retain_valid_masonry_state(tab);
                }
            }
        }
        if super::relist::busy() {
            ctx.request_repaint_after(std::time::Duration::from_millis(50));
        }
    }

    /// Keep the Viewer collection that opened Masonry in sync with its new
    /// source listing. The Masonry tab ID and the return Viewer tab ID are
    /// intentionally different, so resolve the return target explicitly.
    fn sync_return_viewer_with_listing(
        &mut self,
        source_directories: &[std::path::PathBuf],
        source_recursive: bool,
        entries: &[ImageEntry],
    ) {
        if self.queue_mode || source_directories.is_empty() {
            return;
        }
        let viewer_index = self
            .workspace
            .masonry_return_tab_id
            .and_then(|return_tab_id| {
                self.workspace.tabs.iter().position(|tab| {
                    tab.id == return_tab_id
                        && tab.kind == super::WorkspaceTabKind::Viewer
                        && tab.masonry_source_directories == source_directories
                })
            })
            .or_else(|| {
                self.workspace.tabs.iter().position(|tab| {
                    tab.kind == super::WorkspaceTabKind::Viewer
                        && tab.masonry_source_directories == source_directories
                })
            });
        let Some(viewer_index) = viewer_index else {
            return;
        };

        let (next_index, directory, is_active) = {
            let viewer = &self.workspace.tabs[viewer_index];
            let within_sources = |path: &std::path::Path| {
                source_directories.iter().any(|root| path.starts_with(root))
            };
            let matches_sources = viewer.directory.as_deref().is_some_and(within_sources)
                || (!viewer.entries.is_empty()
                    && viewer
                        .entries
                        .iter()
                        .all(|entry| entry.visibility_path().parent().is_some_and(within_sources)));
            if !matches_sources {
                return;
            }
            let current_id = viewer
                .entries
                .get(viewer.current_index)
                .map(ImageEntry::get_id);
            let next_index = current_id
                .as_ref()
                .and_then(|id| {
                    entries
                        .iter()
                        .position(|entry| entry.get_id() == id.as_str())
                })
                .unwrap_or_else(|| viewer.current_index.min(entries.len().saturating_sub(1)));
            (
                next_index,
                viewer.directory.clone(),
                self.workspace.active_index == viewer_index,
            )
        };

        let updated_entries = entries.to_vec();
        {
            let viewer = &mut self.workspace.tabs[viewer_index];
            viewer.entries = updated_entries.clone();
            viewer.current_index = next_index;
            viewer.masonry_source_recursive = source_recursive;
        }
        if is_active {
            self.current_directory = directory;
            self.set_image_entries_preserving_cache(updated_entries, next_index);
        }
    }

    /// Takes newly hidden items out of every tab at once, ahead of the relisting.
    pub(crate) fn drop_hidden_entries(&mut self, targets: &[std::path::PathBuf]) {
        // Image tabs hold a single file the person opened, so they are left alone.
        let collections = self.workspace.tabs.iter_mut().filter(|tab| {
            matches!(
                tab.kind,
                super::WorkspaceTabKind::Viewer | super::WorkspaceTabKind::Masonry
            )
        });
        for tab in collections {
            // Local Masonry collections keep their entries until the background
            // source listing is ready. This prevents a hide from destroying the
            // information needed to restore an entry on Unhide. Folder-backed
            // Masonry is relisted below; explicit lists remain fixed collections.
            if tab.kind == super::WorkspaceTabKind::Masonry && !tab.folder_masonry {
                continue;
            }
            let before = tab.entries.len();
            let current = tab.current_index;
            let (mut index, mut removed_before) = (0, 0);
            tab.entries.retain(|entry| {
                let path = entry.visibility_path();
                let hidden = targets.iter().any(|target| path.starts_with(target))
                    && !crate::imaging::visibility::is_path_visible(path);
                if hidden && index < current {
                    removed_before += 1;
                }
                index += 1;
                !hidden
            });
            if tab.entries.len() != before {
                // Stay on the same image, or the one after it if it was hidden.
                tab.current_index =
                    (current - removed_before).min(tab.entries.len().saturating_sub(1));
                tab.invalidate_masonry_layout();
            }
        }
    }

    pub(crate) fn apply_visibility_change(&mut self) {
        self.last_visibility_revision = Some(crate::imaging::visibility::revision());
        // Compare panes retain their selected entries while hidden. Evict only
        // hidden pane textures; visible panes stay cached and in-flight work
        // remains tracked until its worker result can be checked for visibility.
        self.refresh_compare_visibility();
        for tab in &self.workspace.tabs {
            if tab.kind != super::WorkspaceTabKind::Masonry {
                continue;
            }
            if tab.folder_masonry {
                if let Some(directory) = tab.directory.clone() {
                    super::relist::start(tab.id, directory, tab.recursive, self.sort_method);
                }
            } else if !tab.masonry_source_directories.is_empty() {
                super::relist::start_sources(
                    tab.id,
                    tab.masonry_source_directories.clone(),
                    tab.masonry_source_recursive,
                    self.sort_method,
                );
            }
        }
        // Home cards cache the image found inside each folder or playlist. Drop
        // the jobs still running too, so they cannot restore an old preview.
        self.home_preview_receivers
            .retain(|(source, ..)| source.is_none());
        self.workspace.welcome_preview_pending.clear();
        self.workspace.welcome_thumbnail_sources.clear();
        crate::app::blocked::request_relist();
    }
}

fn retain_valid_masonry_state(tab: &mut super::WorkspaceTab) {
    let valid_ids = tab
        .entries
        .iter()
        .map(ImageEntry::get_id)
        .collect::<HashSet<_>>();
    tab.invalidate_masonry_layout();
    tab.masonry_aspect_ratios
        .retain(|id, _| valid_ids.contains(id));
    tab.masonry_dimensions
        .retain(|id, _| valid_ids.contains(id));
    tab.selected.retain(|id| valid_ids.contains(id));
}

/// Whether every entry is a file directly inside `directory`.
pub(crate) fn is_folder_listing(entries: &[ImageEntry], directory: &Path) -> bool {
    entries
        .iter()
        .all(|entry| matches!(entry, ImageEntry::File(path) if path.parent() == Some(directory)))
}

#[cfg(test)]
mod folder_listing_tests {
    use super::is_folder_listing;
    use crate::imaging::entry::ImageEntry;
    use std::path::{Path, PathBuf};

    #[test]
    fn only_a_folders_own_files_count_as_its_listing() {
        let file = |path: &str| ImageEntry::File(PathBuf::from(path));
        let folder = Path::new("/photos");
        assert!(is_folder_listing(&[file("/photos/a.jpg")], folder));
        assert!(is_folder_listing(&[], folder));
        assert!(!is_folder_listing(&[file("/photos/trip/a.jpg")], folder));
    }
}

#[cfg(test)]
mod extension_filter_tests {
    use super::collect_masonry_extensions;
    use crate::imaging::entry::ImageEntry;
    use std::path::PathBuf;

    #[test]
    fn extension_options_are_unique_normalized_and_limited_to_current_entries() {
        let entries = vec![
            ImageEntry::File(PathBuf::from("first.JPG")),
            ImageEntry::File(PathBuf::from("second.png")),
            ImageEntry::File(PathBuf::from("third.jpg")),
            ImageEntry::File(PathBuf::from("extensionless")),
        ];

        assert_eq!(
            collect_masonry_extensions(&entries),
            vec!["jpg".to_owned(), "png".to_owned()]
        );
    }

    #[test]
    fn extension_options_are_empty_for_an_empty_collection() {
        assert!(collect_masonry_extensions(&[]).is_empty());
    }
}

impl crate::app::types::ViewerApp {
    /// The tab's photos that the map may show.
    pub(crate) fn masonry_mappable_entries(&self, tab_index: usize) -> Vec<ImageEntry> {
        let Some(tab) = self.workspace.tabs.get(tab_index) else {
            return Vec::new();
        };
        let focus = tab.masonry_focus_entry_id.as_deref();
        tab.entries
            .iter()
            .filter(|entry| super::helpers::masonry_entry_visible(entry, focus))
            .cloned()
            .collect()
    }

    /// Coordinates of the first photo with GPS data, if any. Files are read off
    /// the UI thread, and the collection is rescanned at most twice a second.
    fn masonry_map_location(
        &self,
        tab_index: usize,
        entries: &[ImageEntry],
        ctx: &egui::Context,
    ) -> Option<(f64, f64)> {
        type Scan = (f64, usize, Option<(f64, f64)>);
        let tab = self.workspace.tabs.get(tab_index)?;
        let id = egui::Id::unique(("masonry_map_location", tab.id));
        let now = ctx.input(|input| input.time);
        if let Some((at, count, found)) = ctx.data_mut(|data| data.get_temp::<Scan>(id))
            && count == entries.len()
            && now - at < 0.5
        {
            return found;
        }
        let focus = tab.masonry_focus_entry_id.as_deref();
        let mut pending = false;
        let found = entries
            .iter()
            .filter(|entry| super::helpers::masonry_entry_visible(entry, focus))
            .find_map(|entry| match crate::app::queues::coordinates(entry, ctx) {
                Some(found) => found,
                None => {
                    pending = true;
                    None
                }
            });
        if pending && found.is_none() {
            ctx.request_repaint_after(std::time::Duration::from_millis(600));
        }
        ctx.data_mut(|data| data.insert_temp::<Scan>(id, (now, entries.len(), found)));
        found
    }
}
