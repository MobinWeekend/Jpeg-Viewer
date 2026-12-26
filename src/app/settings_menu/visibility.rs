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

    let manager_search_targeted =
        super::settings_search_pending_target(ctx).as_deref()
            == Some("visibility_manage_hidden_items");
    if manager_search_targeted {
        EXPAND_MANAGER.store(true, Ordering::Relaxed);
        ui.data_mut(|data| data.insert_temp(tab_id, SYSTEM_TAB_ID.to_owned()));
    }

    let mut engine_enabled = visibility::saved_switches()
        .into_iter()
        .find(|(switch, _)| *switch == visibility::Switch::Engine)
        .map_or(true, |(_, enabled)| enabled);
    if crate::ui_theme::switch(
        ui,
        &mut engine_enabled,
        visibility::Switch::Engine.label(),
    ) {
        outcome = Some(visibility::set_switch(visibility::Switch::Engine, engine_enabled));
    }
    ui.separator();

    ui.label(
        "Changes here apply immediately and are kept even if you close Settings without saving. \
         No file is deleted or moved.",
    );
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
        if selected_tab != SYSTEM_TAB_ID
            && !headers.iter().any(|(id, _, _, _)| id == &selected_tab)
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
        ui.horizontal_wrapped(|ui| {
            header_status_marker(ui, egui::Color32::GRAY, true);
            if ui
                .selectable_label(selected_tab == SYSTEM_TAB_ID, "System")
                .clicked()
            {
                selected_tab = SYSTEM_TAB_ID.to_owned();
            }

            for (id, name, color_hex, hiding) in &headers {
                let color = egui::Color32::from_hex(color_hex).unwrap_or(egui::Color32::GRAY);
                let shown = !*hiding;
                header_status_marker(ui, color, shown);
                if ui
                    .selectable_label(selected_tab.as_str() == id.as_str(), name.as_str())
                    .clicked()
                {
                    selected_tab = id.clone();
                }
                show_header_metadata_popup(ui, id, name, color, &mut outcome);
            }

            if ui.button("＋ Add header").clicked() {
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
                    let result = visibility::edit_header(
                        "",
                        HeaderEdit::Add(name.trim().to_owned()),
                    );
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

        ui.separator();
        match selected_tab.as_str() {
            SYSTEM_TAB_ID => render_system_tab(app, ui, &mut outcome),
            selected_id => {
                if let Some((id, name, color, hiding)) = headers
                    .iter()
                    .find(|(id, _, _, _)| id.as_str() == selected_id)
                    .cloned()
                {
                    render_header_tab(ui, &id, &name, &color, hiding, &mut outcome);
                } else {
                    ui.weak("The selected header is no longer available.");
                }
            }
        }
        ui.data_mut(|data| data.insert_temp(tab_id, selected_tab));
    });

    match outcome {
        Some(Ok(())) => {
            ctx.data_mut(|data| data.remove::<String>(error_id));
            app.apply_visibility_change();
            ctx.request_repaint_of(egui::ViewportId::ROOT);
            ctx.request_repaint();
        }
        Some(Err(error)) => {
            ctx.data_mut(|data| data.insert_temp(error_id, error));
        }
        None => {}
    }
    if let Some(error) = ctx.data(|data| data.get_temp::<String>(error_id)) {
        ui.colored_label(ui.visuals().error_fg_color, format!("Could not save: {error}"));
    }
}

fn render_system_tab(
    app: &ViewerApp,
    ui: &mut egui::Ui,
    outcome: &mut Option<Result<(), String>>,
) {
    ui.heading(egui::RichText::new("System").color(egui::Color32::GRAY));
    ui.label("General visibility behavior and system-level exclusion rules.");

    for (switch, mut value) in visibility::saved_switches() {
        if switch == visibility::Switch::Engine {
            continue;
        }
        ui.add_enabled_ui(switch.applies_here(), |ui| {
            // The saved flag means "apply the list"; the visible control is phrased positively.
            let show_all = matches!(switch, visibility::Switch::Exclusions);
            let label = if show_all {
                "Show all exclusion headers"
            } else {
                switch.label()
            };
            let mut ticked = value != show_all;
            if crate::ui_theme::switch(ui, &mut ticked, label) {
                value = ticked != show_all;
                *outcome = Some(visibility::set_switch(switch, value));
            }
        });
    }

    ui.add_space(8.0);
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
    if ui.button("Save current visibility as the custom startup setting").clicked() {
        *outcome = Some(visibility::save_custom_startup_session(&visibility::session()));
    }

    ui.add_space(8.0);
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

    ui.add_space(8.0);
    let shortcut_id = egui::Id::unique("jpeg_viewer_visibility_shortcut");
    let mut shortcut = ui
        .data(|data| data.get_temp::<String>(shortcut_id))
        .unwrap_or_else(visibility::shortcut);
    ui.horizontal(|ui| {
        ui.label("Quick controls shortcut");
        ui.add(egui::TextEdit::singleline(&mut shortcut).desired_width(120.0));
        if ui.button("Save shortcut").clicked() {
            *outcome = Some(match crate::app::workspace::visibility_menu::parse_shortcut(&shortcut) {
                Some(binding) => {
                    if let Some(conflict) =
                        crate::app::workspace::visibility_menu::shortcut_conflict(
                            &binding,
                            &app.input_bindings,
                        )
                    {
                        Err(conflict)
                    } else {
                        visibility::set_shortcut(shortcut.trim())
                    }
                }
                None => Err("use Ctrl or Alt with a key, or a function key".into()),
            });
        }
    });
    let saved_shortcut_conflict =
        crate::app::workspace::visibility_menu::parse_shortcut(&shortcut).and_then(|binding| {
            crate::app::workspace::visibility_menu::shortcut_conflict(
                &binding,
                &app.input_bindings,
            )
        });
    ui.data_mut(|data| data.insert_temp(shortcut_id, shortcut));
    if let Some(conflict) = saved_shortcut_conflict {
        ui.colored_label(
            ui.visuals().warn_fg_color,
            format!("The saved shortcut is inactive: {conflict}"),
        );
    }
    ui.weak(
        "Application shortcut conflicts are checked when saving. Desktop-environment and other-app shortcuts cannot be queried reliably here; check your system keyboard-shortcut settings too.",
    );

    render_import_export(ui, outcome);

    ui.add_space(8.0);
    egui::CollapsingHeader::new("Manage hidden items")
        .open(EXPAND_MANAGER.swap(false, Ordering::Relaxed).then_some(true))
        .show(ui, |ui| {
            super::settings_search_anchor(ui, "visibility_manage_hidden_items", |ui| {
                if let Some(result) = super::hidden_items::render(ui) {
                    *outcome = Some(result);
                }
            });
        });
}

/// Shows the header's saved visibility state without making the marker itself a toggle.
fn header_status_marker(ui: &mut egui::Ui, color: egui::Color32, shown: bool) {
    let size = egui::vec2(14.0, ui.spacing().interact_size.y);
    let (rect, _) = ui.allocate_exact_size(size, egui::Sense::hover());
    let center = rect.center();
    if shown {
        ui.painter().circle_filled(center, 4.5, color);
    } else {
        ui.painter().circle_stroke(center, 4.5, egui::Stroke::new(1.5, color));
    }
}

/// The tab's Edit button opens a small popup for its name and color only.
fn show_header_metadata_popup(
    ui: &mut egui::Ui,
    id: &str,
    name: &str,
    color: egui::Color32,
    outcome: &mut Option<Result<(), String>>,
) {
    let state_id = ui.scope_id().with(("header_metadata_popup", id));
    let edit_button = ui
        .small_button("Edit")
        .on_hover_text("Edit this header's name and color");

    egui::Popup::menu(&edit_button).show(|popup_ui| {
        popup_ui.set_min_width(270.0);
        let initial_rgb = [color.r(), color.g(), color.b()];
        let (mut draft_name, mut draft_color) = popup_ui.data_mut(|data| {
            data.get_temp::<(String, [u8; 3])>(state_id)
                .unwrap_or_else(|| (name.to_owned(), initial_rgb))
        });

        popup_ui.label(egui::RichText::new("Edit header").strong());
        popup_ui.label("Name");
        popup_ui.add(egui::TextEdit::singleline(&mut draft_name).desired_width(240.0));
        popup_ui.label("Color");
        let color_picker_id = state_id.with("color_wheel");
        crate::app::ui::color_picker::color_picker(
            popup_ui,
            color_picker_id,
            &mut draft_color,
        );

        let color_hex = format!(
            "#{:02x}{:02x}{:02x}",
            draft_color[0], draft_color[1], draft_color[2]
        );
        let mut saved = false;
        popup_ui.horizontal(|ui| {
            ui.label(egui::RichText::new(&color_hex).monospace());
            if ui.button("Save").clicked() {
                let result = visibility::edit_header(
                    id,
                    HeaderEdit::Update {
                        name: draft_name.clone(),
                        color: color_hex.clone(),
                    },
                );
                saved = result.is_ok();
                *outcome = Some(result);
            }
        });

        popup_ui.data_mut(|data| {
            if saved {
                data.remove::<(String, [u8; 3])>(state_id);
            } else {
                data.insert_temp(state_id, (draft_name, draft_color));
            }
        });
    });
}

fn render_header_tab(
    ui: &mut egui::Ui,
    id: &str,
    name: &str,
    color_hex: &str,
    hiding: bool,
    outcome: &mut Option<Result<(), String>>,
) {
    let color = egui::Color32::from_hex(color_hex).unwrap_or(egui::Color32::GRAY);
    ui.horizontal(|ui| {
        header_status_marker(ui, color, !hiding);
        ui.heading(name);
    });

    let mut show = !hiding;
    if crate::ui_theme::switch(ui, &mut show, &format!("Show {name}")) {
        *outcome = Some(visibility::set_header(id, !show));
    }
    ui.weak("This header's rules apply to folders, Masonry and the viewer.");

    ui.label(egui::RichText::new("List visibility").strong());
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
        let replace = ui.data(|data| data.get_temp::<bool>(replace_id)).unwrap_or(false);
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
    let response = ui.button(if armed { "Click again to remove" } else { label });
    let clicked = response.clicked();
    if clicked {
        ui.data_mut(|data| data.insert_temp(id, !armed));
    } else if armed && response.clicked_elsewhere() {
        ui.data_mut(|data| data.insert_temp(id, false));
    }
    armed && clicked
}

/// Per-header rules and removal actions; name and color are edited from the tab popup.
fn header_editor(ui: &mut egui::Ui, id: &str) -> Option<Result<(), String>> {
    let mut edit = None;
    let mut picked = None;
    let key = ui.scope_id().with(("header_rules_editor", id));
    let (mut value, mut confirm) = ui.data_mut(|data| {
        data.get_temp::<(String, bool)>(key)
            .unwrap_or_else(|| (String::new(), false))
    });

    ui.label(egui::RichText::new("Header rules").strong());
    let rules = visibility::saved_rules(id);
    if rules.is_empty() {
        ui.weak("No file, folder or keyword rules yet.");
    }
    for (list, index, text) in rules {
        ui.horizontal(|ui| {
            let armed = egui::Id::unique(("jpeg_viewer_remove_rule", id, list, text.as_str()));
            if confirm_button(ui, armed, "✕") {
                edit = Some(HeaderEdit::RemoveRule { list, index });
            }
            ui.label(format!("{list}: {text}"));
        });
    }
    ui.text_edit_singleline(&mut value);
    ui.horizontal_wrapped(|ui| {
        for (label, list) in [
            ("Add keyword", "keywords"),
            ("Add file path", "files"),
            ("Add folder path", "folders"),
        ] {
            if ui.button(label).clicked() {
                edit = Some(HeaderEdit::AddRule {
                    list,
                    value: std::mem::take(&mut value),
                });
            }
        }
    });
    ui.horizontal_wrapped(|ui| {
        if ui.button("Choose files…").clicked()
            && let Some(paths) = rfd::FileDialog::new().pick_files()
        {
            for path in paths {
                if let Some(value) = path.to_str() {
                    let add = HeaderEdit::AddRule {
                        list: "files",
                        value: value.to_owned(),
                    };
                    picked = Some(visibility::edit_header(id, add));
                }
            }
        }
        if ui.button("Choose folder…").clicked()
            && let Some(path) = rfd::FileDialog::new().pick_folder()
            && let Some(value) = path.to_str()
        {
            let add = HeaderEdit::AddRule {
                list: "folders",
                value: value.to_owned(),
            };
            picked = Some(visibility::edit_header(id, add));
        }
    });
    ui.separator();
    if let Some(tag_edit) = tag_rule_editor(ui, id, key.with("tags")) {
        edit = Some(tag_edit);
    }
    ui.separator();
    let remove = if confirm {
        "Click again to remove this header and its rules"
    } else {
        "Remove header"
    };
    if ui.button(remove).clicked() {
        if confirm {
            edit = Some(HeaderEdit::Remove);
        }
        confirm = !confirm;
    }
    ui.data_mut(|data| {
        data.insert_temp(key, (value, confirm));
    });
    edit.map(|edit| visibility::edit_header(id, edit)).or(picked)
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
