//! Saved visibility switches. They are written to `visibility.json` at once,
//! independently of the Settings window's Save button.

use crate::app::types::ViewerApp;
use crate::imaging::visibility::{self, HeaderEdit};
use eframe::egui;
use std::sync::atomic::{AtomicBool, Ordering};

static EXPAND_MANAGER: AtomicBool = AtomicBool::new(false);

/// Shows "Manage hidden items" expanded the next time the page is drawn.
pub(super) fn expand_manager() {
    EXPAND_MANAGER.store(true, Ordering::Relaxed);
}

const SYSTEM_TAB_ID: &str = "__system__";

pub fn render(app: &mut ViewerApp, ui: &mut egui::Ui, ctx: &egui::Context) {
    let error_id = egui::Id::unique("jpeg_viewer_visibility_settings_error");
    let tab_id = egui::Id::unique("jpeg_viewer_visibility_active_tab");
    let add_open_id = egui::Id::unique("jpeg_viewer_visibility_add_header_open");
    let add_name_id = egui::Id::unique("jpeg_viewer_visibility_add_header_name");
    let mut outcome: Option<Result<(), String>> = None;

    let manager_search_targeted = super::settings_search_pending_target(ctx).as_deref()
        == Some("visibility_manage_hidden_items");
    if manager_search_targeted {
        EXPAND_MANAGER.store(true, Ordering::Relaxed);
        ui.data_mut(|data| data.insert_temp(tab_id, SYSTEM_TAB_ID.to_owned()));
    }

    let mut engine_enabled = visibility::saved_switches()
        .into_iter()
        .find(|(switch, _)| *switch == visibility::Switch::Engine)
        .map_or(true, |(_, enabled)| enabled);
    if crate::ui_theme::switch(ui, &mut engine_enabled, visibility::Switch::Engine.label()) {
        outcome = Some(visibility::set_switch(
            visibility::Switch::Engine,
            engine_enabled,
        ));
    }
    // The saved flag means "apply the list"; the visible control is phrased positively.
    let apply_list = visibility::saved_switches()
        .into_iter()
        .any(|(switch, on)| switch == visibility::Switch::Exclusions && on);
    let mut show_all_headers = !apply_list;
    ui.add_enabled_ui(engine_enabled, |ui| {
        if crate::ui_theme::switch(ui, &mut show_all_headers, "Show all exclusion headers") {
            outcome = Some(visibility::set_switch(
                visibility::Switch::Exclusions,
                !show_all_headers,
            ));
        }
    });
    ui.separator();

    ui.label("Press Save to apply changes made here. No file is deleted or moved.");
    if let Some(problem) = visibility::problem() {
        ui.colored_label(
            ui.visuals().error_fg_color,
            format!("visibility.json could not be loaded: {problem}"),
        );
    }
    if visibility::session().show_all {
        ui.colored_label(
            ui.visuals().warn_fg_color,
            "\"Show all hidden items\" is on, so nothing is hidden right now.",
        );
    }

    ui.add_enabled_ui(engine_enabled, |ui| {
        let headers = visibility::saved_headers();
        let mut selected_tab = ui
            .data(|data| data.get_temp::<String>(tab_id))
            .unwrap_or_else(|| SYSTEM_TAB_ID.to_owned());
        if selected_tab != SYSTEM_TAB_ID && !headers.iter().any(|(id, _, _, _)| id == &selected_tab)
        {
            selected_tab = SYSTEM_TAB_ID.to_owned();
        }
        if super::settings_search_pending_target(ctx).as_deref() == Some("visibility_tag_rules")
            && let Some((id, _, _, _)) = headers.first()
        {
            selected_tab = id.to_owned();
        }

        let mut adding_header = ui
            .data(|data| data.get_temp::<bool>(add_open_id))
            .unwrap_or(false);
        let fill = ui.visuals().faint_bg_color;
        let line = ui.visuals().widgets.noninteractive.bg_stroke;
        let mut active_rect = egui::Rect::NOTHING;
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = 2.0;
            let active = selected_tab == SYSTEM_TAB_ID;
            let (tab, _) = browser_tab(
                ui,
                SYSTEM_TAB_ID,
                "System",
                egui::Color32::GRAY,
                true,
                active,
                false,
            );
            if active {
                active_rect = tab.rect;
            }
            if tab.clicked() {
                selected_tab = SYSTEM_TAB_ID.to_owned();
            }
            for (id, name, color_hex, hiding) in &headers {
                let color = egui::Color32::from_hex(color_hex).unwrap_or(egui::Color32::GRAY);
                let active = selected_tab == *id;
                let count = visibility::saved_rules(id).len();
                let title = if count == 0 {
                    name.clone()
                } else {
                    format!("{name} ({count})")
                };
                let (tab, edit) = browser_tab(ui, id, &title, color, !*hiding, active, true);
                if active {
                    active_rect = tab.rect;
                }
                if tab.clicked() {
                    selected_tab = id.clone();
                }
                if let Some(edit) = edit {
                    show_header_metadata_popup(&edit, id, name, color, &mut outcome);
                }
            }
            if ui.button("＋").on_hover_text("Add header").clicked() {
                adding_header = !adding_header;
            }
        });
        ui.data_mut(|data| data.insert_temp(add_open_id, adding_header));

        if adding_header {
            let mut name = ui
                .data(|data| data.get_temp::<String>(add_name_id))
                .unwrap_or_default();
            ui.horizontal(|ui| {
                ui.add(
                    egui::TextEdit::singleline(&mut name)
                        .hint_text("New header name")
                        .desired_width(180.0),
                );
                if ui.button("Create tab").clicked() {
                    let existing = headers
                        .iter()
                        .map(|(id, _, _, _)| id.clone())
                        .collect::<std::collections::HashSet<_>>();
                    let result =
                        visibility::edit_header("", HeaderEdit::Add(name.trim().to_owned()));
                    if result.is_ok() {
                        if let Some((id, _, _, _)) = visibility::saved_headers()
                            .into_iter()
                            .find(|(id, _, _, _)| !existing.contains(id))
                        {
                            selected_tab = id;
                        }
                        adding_header = false;
                        name.clear();
                    }
                    outcome = Some(result);
                }
                if ui.button("Cancel").clicked() {
                    adding_header = false;
                    name.clear();
                }
            });
            ui.data_mut(|data| {
                data.insert_temp(add_open_id, adding_header);
                data.insert_temp(add_name_id, name);
            });
        }

        // The panel starts right under the tabs so the active one joins it.
        ui.add_space(-ui.spacing().item_spacing.y);
        let panel = egui::Frame::new()
            .fill(fill)
            .stroke(line)
            .inner_margin(egui::Margin::same(12))
            .show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                match selected_tab.as_str() {
                    SYSTEM_TAB_ID => render_system_tab(app, ui, &mut outcome),
                    selected_id => {
                        if let Some((id, name, _, hiding)) =
                            headers.iter().find(|(id, ..)| id == selected_id)
                        {
                            render_header_tab(ui, id, name, *hiding, &mut outcome);
                        }
                    }
                }
            })
            .response
            .rect;
        // Erase the panel's top edge beneath the active tab (last row only).
        if (active_rect.bottom() - panel.top()).abs() < 2.0 {
            ui.painter().hline(
                active_rect.x_range().shrink(1.0),
                panel.top() + line.width * 0.5,
                egui::Stroke::new(line.width + 1.0, fill),
            );
        }
        ui.data_mut(|data| data.insert_temp(tab_id, selected_tab));
    });

    match outcome {
        Some(Ok(())) => {
            ctx.data_mut(|data| data.remove::<String>(error_id));
            ctx.request_repaint_of(egui::ViewportId::ROOT);
            ctx.request_repaint();
        }
        Some(Err(error)) => {
            ctx.data_mut(|data| data.insert_temp(error_id, error));
        }
        None => {}
    }
    if let Some(error) = ctx.data(|data| data.get_temp::<String>(error_id)) {
        ui.colored_label(
            ui.visuals().error_fg_color,
            format!("Could not save: {error}"),
        );
    }
}

fn render_system_tab(app: &ViewerApp, ui: &mut egui::Ui, outcome: &mut Option<Result<(), String>>) {
    ui.label(egui::RichText::new("What gets hidden").strong());

    for (switch, mut value) in visibility::saved_switches() {
        if matches!(
            switch,
            visibility::Switch::Engine | visibility::Switch::Exclusions
        ) {
            continue;
        }
        ui.add_enabled_ui(switch.applies_here(), |ui| {
            if crate::ui_theme::switch(ui, &mut value, switch.label()) {
                *outcome = Some(visibility::set_switch(switch, value));
            }
        });
    }

    ui.add_space(8.0);
    ui.label(egui::RichText::new("Still show these hidden items").strong());
    egui::Grid::new("visibility_system_show_switches")
        .num_columns(2)
        .spacing(egui::vec2(24.0, 8.0))
        .show(ui, |ui| {
            let mut opened = visibility::system_when_opened();
            if crate::ui_theme::switch(ui, &mut opened, "Show when directly opened") {
                *outcome = Some(visibility::set_system_when_opened(opened));
            }
            for (index, kind) in visibility::ListKind::ALL.into_iter().enumerate() {
                let mut on = visibility::system_in_list(kind);
                if crate::ui_theme::switch(ui, &mut on, kind.label()) {
                    *outcome = Some(visibility::set_system_in_list(kind, on));
                }
                // The first row already holds "directly opened" and one list.
                if index == 0 {
                    ui.end_row();
                }
            }
        });
    ui.weak("Applies to the system options above, not to exclusion headers.");

    ui.separator();
    ui.label(egui::RichText::new("Startup behavior").strong());
    ui.label("Choose which visibility state is applied when JPEG Viewer starts.");
    let mut startup_mode = visibility::startup_mode();
    let previous_startup_mode = startup_mode;
    egui::ComboBox::from_id_salt("jpeg_viewer_visibility_startup_mode")
        .selected_text(match startup_mode {
            visibility::StartupMode::Remember => "Remember last visibility state",
            visibility::StartupMode::ShowAll => "Start with all images shown",
            visibility::StartupMode::Custom => "Use custom startup visibility",
        })
        .show_ui(ui, |ui| {
            ui.selectable_value(
                &mut startup_mode,
                visibility::StartupMode::Remember,
                "Remember last visibility state",
            );
            ui.selectable_value(
                &mut startup_mode,
                visibility::StartupMode::ShowAll,
                "Start with all images shown",
            );
            ui.selectable_value(
                &mut startup_mode,
                visibility::StartupMode::Custom,
                "Use custom startup visibility",
            );
        });
    if startup_mode != previous_startup_mode {
        *outcome = Some(visibility::set_startup_mode(startup_mode));
    }
    match startup_mode {
        visibility::StartupMode::Remember => {
            ui.weak("Changes made in the quick Visibility controls are saved for the next launch.");
        }
        visibility::StartupMode::ShowAll => {
            ui.weak("All visibility rules remain saved, but are bypassed on startup.");
        }
        visibility::StartupMode::Custom => {
            ui.weak("The saved custom visibility state is applied on startup; quick-control changes do not replace it automatically.");
        }
    }
    if ui
        .button("Save current visibility as the custom startup setting")
        .clicked()
    {
        *outcome = Some(visibility::save_custom_startup_session(
            &visibility::session(),
        ));
    }

    ui.separator();
    ui.label(egui::RichText::new("Folder watching").strong());
    let mut watch_folders = visibility::folder_watching_enabled();
    if crate::ui_theme::switch(
        ui,
        &mut watch_folders,
        "Watch open folders for visibility changes",
    ) {
        *outcome = Some(visibility::set_folder_watching(watch_folders));
    }
    let mut watch_interval = visibility::folder_watch_interval_secs();
    ui.add_enabled_ui(watch_folders, |ui| {
        ui.horizontal(|ui| {
            ui.label("Check interval");
            if ui
                .add(
                    egui::DragValue::new(&mut watch_interval)
                        .range(3..=120)
                        .suffix(" sec"),
                )
                .changed()
            {
                *outcome = Some(visibility::set_folder_watch_interval_secs(watch_interval));
            }
        });
    });
    ui.weak("When enabled, open folders are checked at the selected interval (3–120 seconds). When disabled, rules are applied when an index is loaded or the app starts.");

    ui.separator();
    ui.label(egui::RichText::new("Home screen").strong());
    let mut home = visibility::home_indicator_enabled();
    if crate::ui_theme::switch(ui, &mut home, "Show header circles on Home") {
        *outcome = Some(visibility::set_home_indicator(home));
    }
    ui.weak("A filled circle means shown; a hollow circle means hidden. System is also hollow when none of its options is on.");

    ui.separator();
    ui.label(egui::RichText::new("Keyboard shortcut").strong());
    for action in visibility::Shortcut::ALL {
        shortcut_row(app, ui, action, outcome);
    }
    ui.weak("Also check your desktop's own shortcuts; they cannot be checked here.");

    render_import_export(ui, outcome);

    ui.add_space(8.0);
    egui::CollapsingHeader::new("Manage hidden items")
        .open(
            EXPAND_MANAGER
                .swap(false, Ordering::Relaxed)
                .then_some(true),
        )
        .show(ui, |ui| {
            super::settings_search_anchor(ui, "visibility_manage_hidden_items", |ui| {
                if let Some(result) = super::hidden_items::render(ui) {
                    *outcome = Some(result);
                }
            });
        });
}

fn shortcut_row(
    app: &ViewerApp,
    ui: &mut egui::Ui,
    action: visibility::Shortcut,
    outcome: &mut Option<Result<(), String>>,
) {
    use crate::app::workspace::visibility_menu::{parse_shortcut, shortcut_conflict};
    let key = egui::Id::unique(("visibility_shortcut", action.label()));
    let saved = visibility::shortcut(action);
    let mut text = ui
        .data(|d| d.get_temp::<String>(key))
        .unwrap_or_else(|| saved.clone());
    let mut done = false;
    ui.horizontal(|ui| {
        ui.label(action.label());
        ui.add(
            egui::TextEdit::singleline(&mut text)
                .hint_text("Not set")
                .desired_width(120.0),
        );
        if ui.button("Set").clicked() {
            let result = match parse_shortcut(&text) {
                None => Err("use Ctrl or Alt with a key, or a function key".to_owned()),
                Some(binding) => {
                    let taken = visibility::Shortcut::ALL.into_iter().any(|other| {
                        other != action
                            && parse_shortcut(&visibility::shortcut(other)).as_ref()
                                == Some(&binding)
                    });
                    if taken {
                        Err("another visibility shortcut already uses these keys".to_owned())
                    } else if let Some(conflict) = shortcut_conflict(&binding, &app.input_bindings)
                    {
                        Err(conflict)
                    } else {
                        visibility::set_shortcut(action, text.trim())
                    }
                }
            };
            done = result.is_ok();
            *outcome = Some(result);
        }
        if ui
            .add_enabled(!saved.is_empty(), egui::Button::new("Clear"))
            .clicked()
        {
            done = true;
            *outcome = Some(visibility::set_shortcut(action, ""));
        }
    });
    ui.data_mut(|d| {
        if done {
            d.remove::<String>(key);
        } else if text != saved {
            d.insert_temp(key, text);
        }
    });
}

/// A browser-style tab: color dot (hollow when hidden), name and edit pencil.
fn browser_tab(
    ui: &mut egui::Ui,
    id: &str,
    name: &str,
    color: egui::Color32,
    shown: bool,
    active: bool,
    editable: bool,
) -> (egui::Response, Option<egui::Response>) {
    let font = egui::TextStyle::Button.resolve(ui.style());
    let text_color = if active {
        ui.visuals().strong_text_color()
    } else {
        ui.visuals().text_color()
    };
    let text = ui
        .painter()
        .layout_no_wrap(name.to_owned(), font, text_color);
    let extra = if editable { 26.0 } else { 0.0 };
    let size = egui::vec2(text.size().x + 38.0 + extra, 32.0);
    let (rect, _) = ui.allocate_exact_size(size, egui::Sense::hover());
    let key = ui.scope_id().with(("visibility_tab", id));
    let tab = ui
        .interact(rect, key, egui::Sense::click())
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text(if shown { "Shown" } else { "Hidden" });
    tab.widget_info(|| egui::WidgetInfo::selected(egui::Role::RadioButton, true, active, name));
    // Added after the tab so that it receives its own clicks.
    let edit = editable.then(|| {
        let center = egui::pos2(rect.right() - 18.0, rect.center().y);
        let area = egui::Rect::from_center_size(center, egui::vec2(22.0, 22.0));
        let edit = ui
            .interact(area, key.with("edit"), egui::Sense::click())
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .on_hover_text("Edit name and color");
        edit.widget_info(|| {
            egui::WidgetInfo::labeled(egui::Role::Button, true, format!("Edit {name}"))
        });
        edit
    });

    let visuals = ui.visuals();
    let mut radius = crate::ui_theme::tab_corner_radius(ui.ctx());
    radius.sw = 0;
    radius.se = 0;
    let fill = if active {
        visuals.faint_bg_color
    } else if tab.hovered() || edit.as_ref().is_some_and(|e| e.hovered()) {
        visuals.widgets.hovered.weak_bg_fill
    } else {
        egui::Color32::TRANSPARENT
    };
    let stroke = if tab.has_focus() {
        visuals.selection.stroke
    } else if active {
        visuals.widgets.noninteractive.bg_stroke
    } else {
        egui::Stroke::NONE
    };
    let painter = ui.painter();
    painter.rect(rect, radius, fill, stroke, egui::StrokeKind::Inside);
    let dot = egui::pos2(rect.left() + 17.0, rect.center().y);
    if shown {
        painter.circle_filled(dot, 4.5, color);
    } else {
        painter.circle_stroke(dot, 4.5, egui::Stroke::new(1.5, color));
    }
    let text_pos = egui::pos2(rect.left() + 28.0, rect.center().y - text.size().y * 0.5);
    painter.galley(text_pos, text, text_color);
    if let Some(edit) = &edit {
        let c = edit.rect.center();
        if edit.hovered() || edit.has_focus() {
            painter.circle_filled(c, 11.0, visuals.widgets.hovered.bg_fill);
        }
        let ink = if edit.hovered() || active {
            visuals.strong_text_color()
        } else {
            visuals.weak_text_color()
        };
        // Pencil: a thick shaft and a thin tip.
        painter.line_segment(
            [c + egui::vec2(-2.0, 2.0), c + egui::vec2(4.0, -4.0)],
            egui::Stroke::new(3.0, ink),
        );
        painter.line_segment(
            [c + egui::vec2(-5.0, 5.0), c + egui::vec2(-3.0, 3.0)],
            egui::Stroke::new(1.5, ink),
        );
    }
    (tab, edit)
}

const SWATCHES: [[u8; 3]; 8] = [
    [217, 48, 37],
    [232, 144, 28],
    [242, 201, 76],
    [39, 174, 96],
    [0, 150, 136],
    [47, 128, 237],
    [142, 68, 173],
    [214, 51, 132],
];

/// The pencil's popup: name, color and deletion. It stays open until dismissed.
fn show_header_metadata_popup(
    edit: &egui::Response,
    id: &str,
    name: &str,
    color: egui::Color32,
    outcome: &mut Option<Result<(), String>>,
) {
    let state_id = egui::Id::unique(("header_metadata_popup", id));
    let shown = egui::Popup::menu(edit)
        .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
        .show(|ui| {
            ui.set_width(260.0);
            let initial = [color.r(), color.g(), color.b()];
            let (mut draft_name, mut draft_color, mut confirm) = ui
                .data(|d| d.get_temp::<(String, [u8; 3], bool)>(state_id))
                .unwrap_or_else(|| (name.to_owned(), initial, false));

            ui.label("Name");
            let field =
                ui.add(egui::TextEdit::singleline(&mut draft_name).desired_width(f32::INFINITY));
            let entered = field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            ui.add_space(6.0);
            ui.label("Color");
            ui.horizontal(|ui| {
                for swatch in SWATCHES {
                    let (rect, response) =
                        ui.allocate_exact_size(egui::vec2(25.0, 25.0), egui::Sense::click());
                    let [r, g, b] = swatch;
                    ui.painter().circle_filled(
                        rect.center(),
                        9.0,
                        egui::Color32::from_rgb(r, g, b),
                    );
                    if draft_color == swatch || response.has_focus() {
                        let ring = egui::Stroke::new(2.0, ui.visuals().strong_text_color());
                        ui.painter().circle_stroke(rect.center(), 11.5, ring);
                    }
                    if response.clicked() {
                        draft_color = swatch;
                    }
                }
            });
            let [r, g, b] = draft_color;
            let hex = format!("#{r:02x}{g:02x}{b:02x}");
            ui.collapsing(format!("Custom color  {hex}"), |ui| {
                crate::app::ui::color_picker::color_picker(
                    ui,
                    state_id.with("wheel"),
                    &mut draft_color,
                );
            });
            ui.separator();

            let valid = !draft_name.trim().is_empty();
            let changed = draft_name != name || draft_color != initial;
            let mut done = false;
            ui.horizontal(|ui| {
                let delete = if confirm {
                    "Confirm delete"
                } else {
                    "Delete…"
                };
                let delete = egui::RichText::new(delete).color(ui.visuals().error_fg_color);
                if ui
                    .button(delete)
                    .on_hover_text("Removes this header and all its rules")
                    .clicked()
                {
                    if confirm {
                        *outcome = Some(visibility::edit_header(id, HeaderEdit::Remove));
                        done = true;
                    }
                    confirm = !confirm;
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let save = ui
                        .add_enabled(valid && changed, egui::Button::new("Apply"))
                        .clicked();
                    if save || (entered && valid && changed) {
                        let [r, g, b] = draft_color;
                        let result = visibility::edit_header(
                            id,
                            HeaderEdit::Update {
                                name: draft_name.clone(),
                                color: format!("#{r:02x}{g:02x}{b:02x}"),
                            },
                        );
                        done = result.is_ok();
                        *outcome = Some(result);
                    }
                    if ui.button("Cancel").clicked() {
                        done = true;
                    }
                });
            });
            if done {
                ui.close();
            }
            ui.data_mut(|d| d.insert_temp(state_id, (draft_name, draft_color, confirm)));
        });
    // A closed popup forgets its unsaved draft.
    if shown.is_none() {
        edit.ctx
            .data_mut(|d| d.remove::<(String, [u8; 3], bool)>(state_id));
    }
}

fn render_header_tab(
    ui: &mut egui::Ui,
    id: &str,
    name: &str,
    hiding: bool,
    outcome: &mut Option<Result<(), String>>,
) {
    let mut show = !hiding;
    if crate::ui_theme::switch(ui, &mut show, format!("Show {name}")) {
        *outcome = Some(visibility::set_header(id, !show));
    }
    ui.weak("These rules apply to folders, Masonry and the viewer.");

    ui.add_space(8.0);
    ui.label(egui::RichText::new("Also show in").strong());
    ui.horizontal_wrapped(|ui| {
        for kind in visibility::ListKind::ALL {
            let mut on = visibility::header_in_list(id, kind);
            if crate::ui_theme::switch(ui, &mut on, kind.label()) {
                *outcome = Some(visibility::set_header_in_list(id, kind, on));
            }
        }
    });

    ui.separator();
    super::settings_search_anchor(ui, "visibility_tag_rules", |ui| {
        if let Some(result) = header_editor(ui, id) {
            *outcome = Some(result);
        }
    });
}

fn render_import_export(ui: &mut egui::Ui, outcome: &mut Option<Result<(), String>>) {
    ui.add_space(8.0);
    ui.label(egui::RichText::new("Import and export").strong());
    let note_id = egui::Id::unique("jpeg_viewer_visibility_import_note");
    let confirm_id = egui::Id::unique("jpeg_viewer_visibility_replace_confirm");
    let preview_id = egui::Id::unique("jpeg_viewer_visibility_import_preview");
    let mappings_id = egui::Id::unique("jpeg_viewer_visibility_import_mappings");
    let replace_id = egui::Id::unique("jpeg_viewer_visibility_import_replace");
    let mut confirm = ui.data(|d| d.get_temp::<bool>(confirm_id).unwrap_or(false));
    let dialog = || rfd::FileDialog::new().add_filter("JSON", &["json"]);
    let mut start_import = None;
    ui.horizontal(|ui| {
        if ui.button("Export…").clicked()
            && let Some(path) = dialog().set_file_name("exclusions.json").save_file()
        {
            *outcome = Some(visibility::export_to(&path));
        }
        if ui.button("Import and merge…").clicked() {
            start_import = Some(false);
        }
        let label = if confirm {
            "Click again to replace all headers and rules"
        } else {
            "Import and replace…"
        };
        if ui.button(label).clicked() {
            if confirm {
                start_import = Some(true);
            }
            confirm = !confirm;
        }
    });
    ui.data_mut(|d| d.insert_temp(confirm_id, confirm));
    if let Some(replace) = start_import
        && let Some(path) = dialog().pick_file()
    {
        match visibility::inspect_import(&path) {
            Ok(preview) => {
                ui.data_mut(|data| {
                    data.insert_temp(preview_id, preview);
                    data.insert_temp(mappings_id, Vec::<visibility::ImportPathMapping>::new());
                    data.insert_temp(replace_id, replace);
                });
            }
            Err(error) => *outcome = Some(Err(error)),
        }
    }

    if let Some(preview) = ui.data(|data| data.get_temp::<visibility::ImportPreview>(preview_id)) {
        let mut mappings = ui
            .data(|data| data.get_temp::<Vec<visibility::ImportPathMapping>>(mappings_id))
            .unwrap_or_default();
        let replace = ui
            .data(|data| data.get_temp::<bool>(replace_id))
            .unwrap_or(false);
        let mut clear_preview = false;
        ui.group(|ui| {
            ui.label(egui::RichText::new("Review import").strong());
            ui.label(format!(
                "{} header(s), {} distinct path rule group(s) checked.",
                preview.header_count(),
                preview.reviewed_path_count()
            ));
            ui.weak(preview.source().display().to_string());
            if let Some(platform) = preview.source_platform() {
                ui.small(format!("Exported on {platform}."));
            } else {
                ui.small("This export has no platform marker; path styles are checked heuristically.");
            }
            if preview.issues().is_empty() {
                ui.label("No unavailable or incompatible paths were found.");
            } else {
                ui.colored_label(
                    ui.visuals().warn_fg_color,
                    format!("{} path group(s) need review.", preview.issues().len()),
                );
                ui.label(
                    "Choose a replacement where possible. Unresolved paths are kept exactly as imported; no files or folders are moved or deleted.",
                );
                egui::ScrollArea::vertical()
                    .id_salt("jpeg_viewer_visibility_import_path_review")
                    .max_height(240.0)
                    .show(ui, |ui| {
                        for issue in preview.issues() {
                            ui.group(|ui| {
                                ui.label(egui::RichText::new(issue.list.label()).strong());
                                ui.label(issue.path.as_str());
                                ui.colored_label(ui.visuals().warn_fg_color, &issue.problem);
                                ui.small(format!("{} reference(s)", issue.references));
                                ui.horizontal_wrapped(|ui| {
                                    if matches!(
                                        issue.list,
                                        visibility::ImportPathList::Files
                                            | visibility::ImportPathList::AlwaysShow
                                    ) && ui.button("Choose replacement file…").clicked()
                                        && let Some(path) = rfd::FileDialog::new().pick_file()
                                    {
                                        mappings.retain(|mapping| {
                                            !(mapping.list == issue.list
                                                && mapping.original == issue.path)
                                        });
                                        mappings.push(visibility::ImportPathMapping {
                                            list: issue.list,
                                            original: issue.path.clone(),
                                            replacement: path,
                                        });
                                    }
                                    if matches!(
                                        issue.list,
                                        visibility::ImportPathList::Folders
                                            | visibility::ImportPathList::AlwaysShow
                                    ) && ui.button("Choose replacement folder…").clicked()
                                        && let Some(path) = rfd::FileDialog::new().pick_folder()
                                    {
                                        mappings.retain(|mapping| {
                                            !(mapping.list == issue.list
                                                && mapping.original == issue.path)
                                        });
                                        mappings.push(visibility::ImportPathMapping {
                                            list: issue.list,
                                            original: issue.path.clone(),
                                            replacement: path,
                                        });
                                    }
                                    if issue.list == visibility::ImportPathList::Folders
                                        && ui.button("Choose archive file…").clicked()
                                        && let Some(path) = rfd::FileDialog::new()
                                            .add_filter("Archives", &["zip", "7z", "rar"])
                                            .pick_file()
                                    {
                                        mappings.retain(|mapping| {
                                            !(mapping.list == issue.list
                                                && mapping.original == issue.path)
                                        });
                                        mappings.push(visibility::ImportPathMapping {
                                            list: issue.list,
                                            original: issue.path.clone(),
                                            replacement: path,
                                        });
                                    }
                                    if let Some(mapping) = mappings.iter().find(|mapping| {
                                        mapping.list == issue.list && mapping.original == issue.path
                                    }) {
                                        ui.label(format!("Mapped to: {}", mapping.replacement.display()));
                                        if ui.small_button("Clear mapping").clicked() {
                                            mappings.retain(|item| {
                                                !(item.list == issue.list && item.original == issue.path)
                                            });
                                        }
                                    }
                                });
                            });
                        }
                    });
            }
            ui.separator();
            ui.horizontal(|ui| {
                let import_label = if replace {
                    "Apply import and replace"
                } else {
                    "Apply import and merge"
                };
                if ui.button(import_label).clicked() {
                    *outcome = Some(
                        visibility::import_reviewed(&preview, replace, &mappings).map(|missing| {
                            let note = format!(
                                "Imported. {missing} path rule(s) still point to unavailable items; unresolved rules were kept.",
                            );
                            ui.data_mut(|data| data.insert_temp(note_id, note));
                            clear_preview = true;
                        }),
                    );
                }
                if ui.button("Cancel import").clicked() {
                    clear_preview = true;
                }
            });
            ui.small(format!("{} replacement(s) selected.", mappings.len()));
        });
        if clear_preview {
            ui.data_mut(|data| {
                data.remove::<visibility::ImportPreview>(preview_id);
                data.remove::<Vec<visibility::ImportPathMapping>>(mappings_id);
                data.remove::<bool>(replace_id);
            });
        } else {
            ui.data_mut(|data| data.insert_temp(mappings_id, mappings));
        }
    }
    if let Some(note) = ui.data(|d| d.get_temp::<String>(note_id)) {
        ui.label(note);
    }
}

/// A button that acts on the second click. Clicking anywhere else disarms it.
pub(super) fn confirm_button(ui: &mut egui::Ui, id: egui::Id, label: &str) -> bool {
    let armed = ui.data(|data| data.get_temp::<bool>(id)).unwrap_or(false);
    let response = ui.button(if armed {
        "Click again to remove"
    } else {
        label
    });
    let clicked = response.clicked();
    if clicked {
        ui.data_mut(|data| data.insert_temp(id, !armed));
    } else if armed && response.clicked_elsewhere() {
        ui.data_mut(|data| data.insert_temp(id, false));
    }
    armed && clicked
}

/// Per-header file, folder, keyword and tag rules.
fn header_editor(ui: &mut egui::Ui, id: &str) -> Option<Result<(), String>> {
    let mut edit = None;
    let mut picked = None;
    let key = ui.scope_id().with(("header_rules_editor", id));
    let (mut value, mut kind, mut subfolders) = ui
        .data(|d| d.get_temp::<(String, &'static str, bool)>(key))
        .unwrap_or_else(|| (String::new(), "folders", true));

    if let Some(result) = excluded_list(ui, id, key.with("list")) {
        picked = Some(result);
    }
    ui.add_space(8.0);
    ui.label(egui::RichText::new("Add a rule").strong());
    ui.horizontal(|ui| {
        for (list, label) in [
            ("folders", "Folder"),
            ("files", "File"),
            ("keywords", "Keyword"),
        ] {
            ui.selectable_value(&mut kind, list, label);
        }
    });
    if kind == "folders" {
        crate::ui_theme::switch(ui, &mut subfolders, "Include subfolders");
    }
    let mut add = Vec::new();
    ui.horizontal(|ui| {
        let hint = match kind {
            "folders" => "Folder path",
            "files" => "File path",
            _ => "Keyword",
        };
        let field = ui.add(
            egui::TextEdit::singleline(&mut value)
                .hint_text(hint)
                .desired_width(240.0),
        );
        let entered = field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
        let ready = !value.trim().is_empty();
        if ui.add_enabled(ready, egui::Button::new("Add")).clicked() || (entered && ready) {
            add.push(std::mem::take(&mut value));
        }
        if kind == "folders"
            && ui.button("Choose folder…").clicked()
            && let Some(path) = rfd::FileDialog::new().pick_folder()
            && let Some(path) = path.to_str()
        {
            add.push(path.to_owned());
        }
        if kind == "files"
            && ui.button("Choose files…").clicked()
            && let Some(paths) = rfd::FileDialog::new().pick_files()
        {
            add.extend(paths.iter().filter_map(|p| p.to_str().map(str::to_owned)));
        }
    });
    for value in add {
        let rule = if kind == "folders" {
            HeaderEdit::SetFolderRule {
                path: value,
                include_subfolders: subfolders,
            }
        } else {
            HeaderEdit::AddRule { list: kind, value }
        };
        picked = Some(visibility::edit_header(id, rule));
    }
    ui.separator();
    if let Some(tag_edit) = tag_rule_editor(ui, id, key.with("tags")) {
        edit = Some(tag_edit);
    }
    ui.data_mut(|d| d.insert_temp(key, (value, kind, subfolders)));
    edit.map(|edit| visibility::edit_header(id, edit))
        .or(picked)
}

/// The header's excluded folders, files and keywords: searchable and scrollable.
fn excluded_list(ui: &mut egui::Ui, id: &str, key: egui::Id) -> Option<Result<(), String>> {
    let rules = visibility::saved_rules(id);
    let (mut search, mut only, mut selected, mut confirm) = ui
        .data(|d| {
            d.get_temp::<(
                String,
                &'static str,
                std::collections::BTreeSet<(&'static str, String)>,
                bool,
            )>(key)
        })
        .unwrap_or_else(|| (String::new(), "", Default::default(), false));
    selected.retain(|(list, text)| rules.iter().any(|(l, _, t)| l == list && t == text));
    let mut edits = Vec::new();

    ui.label(egui::RichText::new(format!("Excluded items ({})", rules.len())).strong());
    ui.horizontal_wrapped(|ui| {
        ui.add(
            egui::TextEdit::singleline(&mut search)
                .hint_text("Search")
                .desired_width(180.0),
        );
        for (list, label) in [
            ("", "All"),
            ("folders", "Folders"),
            ("files", "Files"),
            ("keywords", "Keywords"),
        ] {
            ui.selectable_value(&mut only, list, label);
        }
    });
    let needle = search.to_lowercase();
    let visible: Vec<_> = rules
        .iter()
        .filter(|(list, _, text)| {
            (only.is_empty() || *list == only) && text.to_lowercase().contains(&needle)
        })
        .collect();

    ui.horizontal(|ui| {
        let mut all = !visible.is_empty()
            && visible
                .iter()
                .all(|(l, _, t)| selected.contains(&(*l, t.clone())));
        if ui.checkbox(&mut all, "Select all").changed() {
            for (list, _, text) in &visible {
                if all {
                    selected.insert((*list, text.clone()));
                } else {
                    selected.remove(&(*list, text.clone()));
                }
            }
            confirm = false;
        }
        let label = if confirm {
            format!("Click again to remove {}", selected.len())
        } else {
            format!("Remove selected ({})", selected.len())
        };
        if ui
            .add_enabled(!selected.is_empty(), egui::Button::new(label))
            .clicked()
        {
            if confirm {
                // Highest index first, so earlier indices stay valid.
                for (list, index, text) in rules.iter().rev() {
                    if selected.contains(&(*list, text.clone())) {
                        edits.push(HeaderEdit::RemoveRule {
                            list: *list,
                            index: *index,
                        });
                    }
                }
                selected.clear();
            }
            confirm = !confirm;
        }
    });

    egui::Frame::new()
        .stroke(ui.visuals().widgets.noninteractive.bg_stroke)
        .inner_margin(egui::Margin::same(6))
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            if visible.is_empty() {
                ui.weak(if rules.is_empty() {
                    "Nothing is excluded yet. Exclude something in Masonry or add a rule below."
                } else {
                    "No items match."
                });
                return;
            }
            egui::ScrollArea::vertical()
                .id_salt(key)
                .max_height(280.0)
                .auto_shrink([false, true])
                .show_rows(ui, 28.0, visible.len(), |ui, range| {
                    for (list, index, text) in visible[range].iter().copied() {
                        let size = egui::vec2(ui.available_width(), 28.0);
                        ui.allocate_ui_with_layout(
                            size,
                            egui::Layout::right_to_left(egui::Align::Center),
                            |ui| {
                                let path = std::path::Path::new(text);
                                if ui
                                    .button("✕")
                                    .on_hover_text("Remove from this header")
                                    .clicked()
                                {
                                    edits.push(HeaderEdit::RemoveRule {
                                        list: *list,
                                        index: *index,
                                    });
                                }
                                if *list != "keywords"
                                    && ui
                                        .button("Locate")
                                        .on_hover_text("Show in file manager")
                                        .clicked()
                                    && let Err(error) =
                                        crate::app::external_open::reveal_in_file_manager(path)
                                {
                                    eprintln!("Could not open the folder: {error}");
                                }
                                if *list == "folders"
                                    && !crate::imaging::helpers::is_supported_archive(path)
                                {
                                    let mut include =
                                        visibility::folder_includes_subfolders(id, text);
                                    if ui.checkbox(&mut include, "Subfolders").changed() {
                                        edits.push(HeaderEdit::SetFolderRule {
                                            path: text.clone(),
                                            include_subfolders: include,
                                        });
                                    }
                                }
                                ui.with_layout(
                                    egui::Layout::left_to_right(egui::Align::Center),
                                    |ui| {
                                        let item = (*list, text.clone());
                                        let mut ticked = selected.contains(&item);
                                        if ui.checkbox(&mut ticked, "").changed() {
                                            if ticked {
                                                selected.insert(item);
                                            } else {
                                                selected.remove(&item);
                                            }
                                            confirm = false;
                                        }
                                        ui.weak(match *list {
                                            "folders" => "Folder",
                                            "files" => "File",
                                            _ => "Keyword",
                                        });
                                        let name = match path.file_name() {
                                            Some(name) if *list != "keywords" => {
                                                name.to_string_lossy().into_owned()
                                            }
                                            _ => text.clone(),
                                        };
                                        ui.add(egui::Label::new(name).truncate())
                                            .on_hover_text(text);
                                    },
                                );
                            },
                        );
                    }
                });
        });

    ui.data_mut(|d| d.insert_temp(key, (search, only, selected, confirm)));
    let mut result = None;
    for edit in edits {
        let done = visibility::edit_header(id, edit);
        let failed = done.is_err();
        result = Some(done);
        if failed {
            break;
        }
    }
    result
}

/// Field names as the tag index reports them.
const TAG_FIELDS: [&str; 11] = [
    "keyword",
    "rating",
    "label",
    "title",
    "subject",
    "headline",
    "imagedescription",
    "usercomment",
    "artist",
    "copyright",
    "software",
];

/// Rules that hide images by their embedded EXIF or XMP tags.
fn tag_rule_editor(ui: &mut egui::Ui, id: &str, key: egui::Id) -> Option<HeaderEdit> {
    let mut edit = None;
    let (all, rules) = visibility::saved_tag_rules(id);
    let (mut field, mut value, mut exact) = ui.data_mut(|d| {
        d.get_temp::<(String, String, bool)>(key)
            .unwrap_or_else(|| (TAG_FIELDS[0].to_owned(), String::new(), false))
    });
    ui.label("Hide by image tag");
    ui.weak("Tags are read in the background, so a match can take a moment to disappear.");
    ui.horizontal(|ui| {
        if ui.radio(!all, "Any rule matches").clicked() && all {
            edit = Some(HeaderEdit::SetTagMode { all: false });
        }
        if ui.radio(all, "Every rule matches").clicked() && !all {
            edit = Some(HeaderEdit::SetTagMode { all: true });
        }
    });
    for (index, text) in rules.iter().enumerate() {
        ui.horizontal(|ui| {
            let armed = egui::Id::unique(("jpeg_viewer_remove_tag_rule", id, text.as_str()));
            if confirm_button(ui, armed, "✕") {
                edit = Some(HeaderEdit::RemoveTagRule { index });
            }
            ui.label(text);
        });
    }
    ui.horizontal(|ui| {
        egui::ComboBox::from_id_salt("tag_field")
            .selected_text(field.as_str())
            .show_ui(ui, |ui| {
                for name in TAG_FIELDS {
                    ui.selectable_value(&mut field, name.to_owned(), name);
                }
            });
        ui.add(egui::TextEdit::singleline(&mut value).desired_width(140.0));
        if ui.button("Add tag rule").clicked() {
            edit = Some(HeaderEdit::AddTagRule {
                field: field.clone(),
                value: std::mem::take(&mut value),
                exact,
            });
        }
    });
    crate::ui_theme::switch(ui, &mut exact, "Exact match");
    ui.data_mut(|d| d.insert_temp(key, (field, value, exact)));
    edit
}
