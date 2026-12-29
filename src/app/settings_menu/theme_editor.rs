//! Optional TOML working-copy editor for external JPEG Viewer themes.
//!
//! The editor combines structured controls for migration-specific geometry with
//! a complete TOML working-copy editor for the full v1/v2 schema. Validation and
//! preview use the same loader/model path as installed themes. Export always
//! creates a new directory and never overwrites an installed theme.

use std::collections::BTreeMap;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Write};
use std::path::{Component, Path, PathBuf};
use std::sync::Arc;

use toml_edit::{
    Array as EditArray, DocumentMut, Item as EditItem, Table as EditTable, value as edit_value,
};

use eframe::egui;

use crate::app::theme_editor::{MAX_THEME_EDITOR_SOURCE_BYTES, ThemeEditorState};
use crate::app::types::ViewerApp;
use crate::settings::AppSettings;
use crate::ui_theme::external::{
    ResolvedThemeAsset, ResolvedThemeVariant, ThemeDefinition, ThemeMode, ThemeOrigin,
    ThemeRegistry,
};

const MAX_THEME_BUNDLE_FILES: usize = 1024;
const MAX_THEME_BUNDLE_BYTES: u64 = 64 * 1024 * 1024;

pub(crate) fn render(app: &mut ViewerApp, ui: &mut egui::Ui, ctx: &egui::Context) {
    egui::CollapsingHeader::new("Optional theme editor")
        .id_salt("optional_external_theme_editor")
        .default_open(false)
        .show(ui, |ui| {
            ui.label(
                egui::RichText::new(
                    "Edit a private TOML working copy. Save changes directly to a user-created theme, save it as a new user theme, or export a copy elsewhere. Bundled and system themes cannot be overwritten.",
                )
                .small()
                .weak(),
            );
            render_theme_property_controls(&mut app.theme_editor, ui);
            ui.add_space(5.0);

            ui.horizontal_wrapped(|ui| {
                if ui
                    .add(crate::app::ui::AppButton::new("Load active theme as copy"))
                    .on_hover_text("Copy the active theme definition into the editor; the original file remains untouched")
                    .clicked()
                {
                    load_active_theme(app);
                }
                if ui
                    .add(crate::app::ui::AppButton::new("Open theme file…"))
                    .clicked()
                {
                    browse_theme_file(app);
                }
                if ui
                    .add(crate::app::ui::AppButton::new("New theme"))
                    .clicked()
                {
                    let source = new_theme_template();
                    let _ = app.theme_editor.set_working_copy(
                        source,
                        None,
                        "New theme template",
                    );
                }
            });

            if let Some(label) = &app.theme_editor.source_label {
                ui.label(egui::RichText::new(format!("Working copy: {label}")).small().weak());
            }

            let source_too_large = app.theme_editor.source.len() > MAX_THEME_EDITOR_SOURCE_BYTES;
            let editor_height = 320.0_f32.min(ui.available_height().max(180.0));
            let response = ui.add_sized(
                [ui.available_width(), editor_height],
                egui::TextEdit::multiline(&mut app.theme_editor.source)
                    .font(egui::TextStyle::Monospace)
                    .desired_rows(18)
                    .desired_width(ui.available_width())
                    .code_editor(),
            );
            let mut source_was_truncated = false;
            if response.changed() {
                if app.theme_editor.source.len() > MAX_THEME_EDITOR_SOURCE_BYTES {
                    let mut boundary = MAX_THEME_EDITOR_SOURCE_BYTES;
                    while !app.theme_editor.source.is_char_boundary(boundary) {
                        boundary -= 1;
                    }
                    app.theme_editor.source.truncate(boundary);
                    source_was_truncated = true;
                }
                app.theme_editor.invalidate();
            }

            let source_too_large = source_too_large
                || app.theme_editor.source.len() > MAX_THEME_EDITOR_SOURCE_BYTES;
            if source_too_large {
                ui.colored_label(
                    ui.visuals().error_fg_color,
                    format!(
                        "Working copy exceeds the {} byte editor limit. Reduce its size before validating or exporting.",
                        MAX_THEME_EDITOR_SOURCE_BYTES
                    ),
                );
            }
            if source_was_truncated {
                ui.colored_label(
                    ui.visuals().warn_fg_color,
                    "Input was truncated at the 1 MiB editor limit.",
                );
            }

            ui.horizontal_wrapped(|ui| {
                if ui
                    .add_enabled(
                        !app.theme_editor.source.is_empty() && !source_too_large,
                        crate::app::ui::AppButton::new("Validate & preview"),
                    )
                    .clicked()
                {
                    validate_working_copy(&mut app.theme_editor);
                }

                let can_export = app.theme_editor.validated.is_some() && !source_too_large;
                let can_save_in_place = can_export
                    && app.theme_editor.target_file.as_deref().is_some_and(
                        super::external_themes::is_user_theme_file,
                    );
                if ui
                    .add_enabled(
                        can_save_in_place,
                        crate::app::ui::AppButton::new("Save changes to user theme"),
                    )
                    .on_hover_text("Overwrite the source of this user-created theme after validation")
                    .clicked()
                {
                    save_working_copy_to_user_theme(app, ctx);
                }

                if ui
                    .add_enabled(
                        can_export,
                        crate::app::ui::AppButton::new("Save as new user theme"),
                    )
                    .on_hover_text("Create a new theme folder under your user theme directory; choose a unique theme ID")
                    .clicked()
                {
                    save_working_copy_as_new_user_theme(app, ctx);
                }

                if ui
                    .add_enabled(
                        can_export,
                        crate::app::ui::AppButton::new("Export working copy…"),
                    )
                    .on_hover_text("Create a new theme folder at a location you choose; existing folders are never overwritten")
                    .clicked()
                {
                    export_working_copy(app);
                }

                if ui
                    .add(crate::app::ui::AppButton::new("Clear editor"))
                    .clicked()
                {
                    app.theme_editor.clear();
                }
            });

            if let Some(error) = &app.theme_editor.validation_error {
                ui.colored_label(ui.visuals().error_fg_color, error);
            }
            if let Some(definition) = app.theme_editor.validated.clone() {
                let light = app.theme_editor.preview_light.clone();
                let dark = app.theme_editor.preview_dark.clone();
                render_validated_preview(ui, &definition, light.as_deref(), dark.as_deref());
            }

        });
}

#[derive(Clone, Debug)]
enum ThemeEditorValue {
    Integer(i64),
    Number(f64),
    Text(&'static str),
    Quad([f64; 4]),
}

#[derive(Clone, Debug)]
struct ThemeEditorChange {
    table_path: String,
    key: String,
    value: ThemeEditorValue,
}

fn render_theme_property_controls(state: &mut ThemeEditorState, ui: &mut egui::Ui) {
    if state.source.is_empty() || state.source.len() > MAX_THEME_EDITOR_SOURCE_BYTES {
        return;
    }
    let document = match toml::from_str::<toml::Value>(&state.source) {
        Ok(document) => document,
        Err(_) => {
            ui.colored_label(
                ui.visuals().weak_text_color(),
                "Structured theme controls become available after the TOML parses successfully.",
            );
            return;
        }
    };
    let schema_version = document
        .get("theme")
        .and_then(toml::Value::as_table)
        .and_then(|theme| theme.get("schema_version"))
        .and_then(toml::Value::as_integer)
        .unwrap_or(1);

    ui.collapsing("Theme geometry and menu metrics", |ui| {
        ui.label(
            egui::RichText::new(
                "These controls edit Light and Dark independently. The TOML editor below remains available for every other schema property.",
            )
            .small()
            .weak(),
        );

        if schema_version == 1 {
            ui.label("This file uses schema v1. Upgrade the working copy to v2 to edit numeric radii, menu metrics and viewport geometry.");
            if ui
                .add(crate::app::ui::AppButton::new("Upgrade working copy to schema v2"))
                .clicked()
            {
                match upgrade_legacy_theme_to_v2(&state.source) {
                    Ok(source) => {
                        state.source = source;
                        state.invalidate();
                    }
                    Err(error) => state.validation_error = Some(error),
                }
            }
            return;
        }
        if schema_version != 2 {
            ui.colored_label(ui.visuals().error_fg_color, "Structured controls support theme schema v1 and v2.");
            return;
        }

        let mut changes = Vec::<ThemeEditorChange>::new();
        for variant_name in ["light", "dark"] {
            let Some(variant) = document.get(variant_name).and_then(toml::Value::as_table) else {
                continue;
            };
            let variant_label = if variant_name == "light" { "Light variant" } else { "Dark variant" };
            egui::CollapsingHeader::new(variant_label)
                .id_salt(("theme_editor_properties", variant_name))
                .default_open(variant_name == "light")
                .show(ui, |ui| {
                    render_variant_property_controls(
                        ui,
                        variant_name,
                        variant,
                        &mut changes,
                    );
                });
        }

        if !changes.is_empty() {
            let mut source = state.source.clone();
            for change in changes {
                let result = set_theme_editor_value(
                    &source,
                    &change.table_path,
                    &change.key,
                    change.value,
                );
                match result {
                    Ok(updated) => source = updated,
                    Err(error) => {
                        state.validation_error = Some(format!("Could not update structured property: {error}"));
                        return;
                    }
                }
            }
            state.source = source;
            state.invalidate();
        }
    });
}

fn render_variant_property_controls(
    ui: &mut egui::Ui,
    variant_name: &str,
    variant: &toml::Table,
    changes: &mut Vec<ThemeEditorChange>,
) {
    let geometry = variant.get("geometry").and_then(toml::Value::as_table);
    let radii = geometry
        .and_then(|geometry| geometry.get("corner_radii"))
        .and_then(toml::Value::as_table);
    let radius_path = format!("{variant_name}.geometry.corner_radii");
    let mut subtle = radii
        .and_then(|table| table.get("subtle"))
        .and_then(toml::Value::as_integer)
        .unwrap_or(4)
        .clamp(0, 64);
    let mut rounded = radii
        .and_then(|table| table.get("rounded"))
        .and_then(toml::Value::as_integer)
        .unwrap_or(10)
        .clamp(subtle, 64);

    ui.label(egui::RichText::new("Corner radii (logical points)").strong());
    ui.horizontal_wrapped(|ui| {
        let square = radii
            .and_then(|table| table.get("square"))
            .and_then(toml::Value::as_integer)
            .unwrap_or(0);
        ui.label("Square (fixed at 0)");
        if square != 0 && ui.button("Reset").clicked() {
            changes.push(ThemeEditorChange {
                table_path: radius_path.clone(),
                key: "square".to_owned(),
                value: ThemeEditorValue::Integer(0),
            });
        }

        ui.label("Subtle");
        if ui
            .add(egui::DragValue::new(&mut subtle).range(0..=rounded))
            .changed()
        {
            changes.push(ThemeEditorChange {
                table_path: radius_path.clone(),
                key: "subtle".to_owned(),
                value: ThemeEditorValue::Integer(subtle),
            });
        }

        ui.label("Rounded");
        if ui
            .add(egui::DragValue::new(&mut rounded).range(subtle..=64))
            .changed()
        {
            changes.push(ThemeEditorChange {
                table_path: radius_path,
                key: "rounded".to_owned(),
                value: ThemeEditorValue::Integer(rounded),
            });
        }
    });

    ui.add_space(4.0);
    ui.label(egui::RichText::new("Menu metrics").strong());
    let menus = variant.get("menus").and_then(toml::Value::as_table);
    let menu_path = format!("{variant_name}.menus");
    let float_fields = [
        ("item_min_height", "Minimum item height", 24.0, 1.0, 128.0),
        ("horizontal_padding", "Horizontal padding", 8.0, 0.0, 64.0),
        ("item_spacing", "Item spacing", 0.0, 0.0, 32.0),
        ("submenu_gap", "Submenu gap", 2.0, 0.0, 32.0),
        ("icon_size", "Icon size", 16.0, 1.0, 64.0),
        ("icon_action_size", "Icon action size", 34.0, 1.0, 128.0),
        ("border_stroke", "Border stroke", 1.0, 0.0, 8.0),
        ("bevel_stroke", "Bevel stroke", 1.0, 0.0, 8.0),
        ("separator_stroke", "Separator stroke", 1.0, 0.0, 8.0),
    ];
    egui::Grid::new(("theme_editor_menu_metrics", variant_name))
        .num_columns(2)
        .spacing([12.0, 3.0])
        .show(ui, |ui| {
            for (key, label, default, min, max) in float_fields {
                let mut value = menus
                    .and_then(|table| table.get(key))
                    .and_then(toml_numeric)
                    .unwrap_or(default);
                ui.label(label);
                if ui
                    .add(egui::DragValue::new(&mut value).speed(0.1).range(min..=max))
                    .changed()
                {
                    changes.push(ThemeEditorChange {
                        table_path: menu_path.clone(),
                        key: key.to_owned(),
                        value: ThemeEditorValue::Number(value),
                    });
                }
                ui.end_row();
            }

            let mut popup_margin = menus
                .and_then(|table| table.get("popup_margin"))
                .and_then(toml::Value::as_integer)
                .unwrap_or(5);
            ui.label("Popup margin");
            if ui
                .add(egui::DragValue::new(&mut popup_margin).range(0..=32))
                .changed()
            {
                changes.push(ThemeEditorChange {
                    table_path: menu_path,
                    key: "popup_margin".to_owned(),
                    value: ThemeEditorValue::Integer(popup_margin),
                });
            }
            ui.end_row();
        });

    ui.add_space(4.0);
    ui.label(egui::RichText::new("Image viewport geometry").strong());
    let default_padding = [0.0_f64; 4];
    let mut padding = geometry
        .and_then(|table| table.get("image_viewport_padding"))
        .and_then(toml::Value::as_array)
        .filter(|values| values.len() == 4)
        .map(|values| {
            [
                toml_numeric(&values[0]).unwrap_or(0.0),
                toml_numeric(&values[1]).unwrap_or(0.0),
                toml_numeric(&values[2]).unwrap_or(0.0),
                toml_numeric(&values[3]).unwrap_or(0.0),
            ]
        })
        .unwrap_or(default_padding);
    let labels = ["Top", "Right", "Bottom", "Left"];
    let mut padding_changed = false;
    ui.horizontal_wrapped(|ui| {
        for index in 0..4 {
            ui.label(labels[index]);
            padding_changed |= ui
                .add(
                    egui::DragValue::new(&mut padding[index])
                        .speed(0.5)
                        .range(0.0..=400.0),
                )
                .changed();
        }
    });
    if padding_changed {
        changes.push(ThemeEditorChange {
            table_path: format!("{variant_name}.geometry"),
            key: "image_viewport_padding".to_owned(),
            value: ThemeEditorValue::Quad(padding),
        });
    }

    let mut fit_padding = geometry
        .and_then(|table| table.get("fit_window_padding"))
        .and_then(toml::Value::as_str)
        .unwrap_or("none")
        .to_owned();
    let mut fit_padding_changed = false;
    ui.horizontal(|ui| {
        ui.label("Fit-window padding");
        egui::ComboBox::from_id_salt(("theme_editor_fit_padding", variant_name))
            .selected_text(&fit_padding)
            .show_ui(ui, |ui| {
                for option in ["none", "top_only", "all"] {
                    fit_padding_changed |= ui
                        .selectable_value(&mut fit_padding, option.to_owned(), option)
                        .changed();
                }
            });
    });
    if fit_padding_changed {
        let option = match fit_padding.as_str() {
            "top_only" => "top_only",
            "all" => "all",
            _ => "none",
        };
        changes.push(ThemeEditorChange {
            table_path: format!("{variant_name}.geometry"),
            key: "fit_window_padding".to_owned(),
            value: ThemeEditorValue::Text(option),
        });
    }
}

fn toml_numeric(value: &toml::Value) -> Option<f64> {
    value
        .as_float()
        .or_else(|| value.as_integer().map(|number| number as f64))
        .filter(|number| number.is_finite())
}

fn set_theme_editor_value(
    source: &str,
    table_path: &str,
    key: &str,
    new_value: ThemeEditorValue,
) -> Result<String, String> {
    let mut document = source
        .parse::<DocumentMut>()
        .map_err(|error| format!("invalid TOML working copy: {error}"))?;
    let mut segments = table_path.split('.');
    let first = segments
        .next()
        .filter(|segment| !segment.is_empty())
        .ok_or_else(|| "empty TOML table path".to_owned())?;
    let mut current = document
        .as_table_mut()
        .get_mut(first)
        .ok_or_else(|| format!("missing table '{first}'"))?;

    for segment in segments {
        let table = current
            .as_table_mut()
            .ok_or_else(|| format!("'{table_path}' contains a non-table component"))?;
        if !table.contains_key(segment) {
            table.insert(segment, EditItem::Table(EditTable::new()));
        }
        current = table
            .get_mut(segment)
            .ok_or_else(|| format!("could not create table '{segment}'"))?;
    }

    let table = current
        .as_table_mut()
        .ok_or_else(|| format!("'{table_path}' is not a table"))?;
    let replacement = match new_value {
        ThemeEditorValue::Integer(number) => edit_value(number),
        ThemeEditorValue::Number(number) => edit_value(number),
        ThemeEditorValue::Text(text) => edit_value(text),
        ThemeEditorValue::Quad(values) => {
            let mut array = EditArray::new();
            for number in values {
                array.push(number);
            }
            edit_value(array)
        }
    };

    if let Some(existing) = table.get_mut(key) {
        let decor = existing.as_value().map(|value| value.decor().clone());
        let mut replacement = replacement;
        if let (Some(new_value), Some(old_decor)) = (replacement.as_value_mut(), decor) {
            *new_value.decor_mut() = old_decor;
        }
        *existing = replacement;
    } else {
        table.insert(key, replacement);
    }
    Ok(document.to_string())
}

fn upgrade_legacy_theme_to_v2(source: &str) -> Result<String, String> {
    let parsed = toml::from_str::<toml::Value>(source)
        .map_err(|error| format!("cannot upgrade invalid TOML: {error}"))?;
    let mut updated = set_theme_editor_value(
        source,
        "theme",
        "schema_version",
        ThemeEditorValue::Integer(2),
    )?;
    let menu_defaults = [
        ("item_min_height", 24.0),
        ("horizontal_padding", 8.0),
        ("item_spacing", 0.0),
        ("submenu_gap", 2.0),
        ("icon_size", 16.0),
        ("icon_action_size", 34.0),
        ("border_stroke", 1.0),
        ("bevel_stroke", 1.0),
        ("separator_stroke", 1.0),
    ];
    for variant_name in ["light", "dark"] {
        if parsed
            .get(variant_name)
            .and_then(toml::Value::as_table)
            .is_none()
        {
            continue;
        }
        let geometry_path = format!("{variant_name}.geometry");
        for (key, value) in [("square", 0_i64), ("subtle", 4), ("rounded", 10)] {
            updated = set_theme_editor_value(
                &updated,
                &format!("{geometry_path}.corner_radii"),
                key,
                ThemeEditorValue::Integer(value),
            )?;
        }
        updated = set_theme_editor_value(
            &updated,
            &geometry_path,
            "image_viewport_padding",
            ThemeEditorValue::Quad([0.0; 4]),
        )?;
        updated = set_theme_editor_value(
            &updated,
            &geometry_path,
            "fit_window_padding",
            ThemeEditorValue::Text("none"),
        )?;
        let menu_path = format!("{variant_name}.menus");
        for (key, value) in menu_defaults {
            updated =
                set_theme_editor_value(&updated, &menu_path, key, ThemeEditorValue::Number(value))?;
        }
        updated = set_theme_editor_value(
            &updated,
            &menu_path,
            "popup_margin",
            ThemeEditorValue::Integer(5),
        )?;
    }
    Ok(updated)
}

fn load_active_theme(app: &mut ViewerApp) {
    let Some(selection) = app.theme_registry.active_selection() else {
        app.theme_selection_error =
            Some("There is no active theme to load into the editor.".to_owned());
        return;
    };
    let id = selection.active.theme_id.clone();
    let Some(definition) = app.theme_registry.get(&id).cloned() else {
        app.theme_selection_error = Some(format!("Active theme '{id}' is no longer registered."));
        return;
    };

    let loaded = match &definition.origin {
        ThemeOrigin::File(path) => {
            let source = match read_theme_source(path) {
                Ok(source) => source,
                Err(error) => {
                    app.theme_selection_error =
                        Some(format!("Could not open theme source: {error}"));
                    return;
                }
            };
            let root = path.parent().map(Path::to_path_buf);
            (source, root, path.display().to_string(), Some(path.clone()))
        }
        ThemeOrigin::Embedded(name) => {
            let Some(source) = crate::ui_theme::external::embedded_theme_source(&id) else {
                app.theme_selection_error =
                    Some(format!("Embedded source for '{name}' is unavailable."));
                return;
            };
            (
                source.to_owned(),
                None,
                format!("bundled theme '{id}'"),
                None,
            )
        }
    };

    match app
        .theme_editor
        .set_working_copy(loaded.0, loaded.1, loaded.2)
    {
        Ok(()) => {
            app.theme_editor.target_file = loaded.3;
            app.theme_management_status = Some(
                "Loaded a private theme working copy. The installed theme was not changed."
                    .to_owned(),
            )
        }
        Err(error) => app.theme_selection_error = Some(error),
    }
}

fn browse_theme_file(app: &mut ViewerApp) {
    let Some(path) = rfd::FileDialog::new()
        .add_filter("JPEG Viewer theme", &["toml"])
        .pick_file()
    else {
        return;
    };
    if path.file_name().and_then(|name| name.to_str()) != Some("theme.toml") {
        app.theme_selection_error = Some("Choose a theme definition named theme.toml.".to_owned());
        return;
    }

    let mut validator = ThemeRegistry::default();
    let definition = match validator.load_file(&path) {
        Ok(definition) => definition,
        Err(error) => {
            app.theme_selection_error = Some(format!("Could not open theme in editor: {error}"));
            return;
        }
    };
    let canonical_path = match &definition.origin {
        ThemeOrigin::File(path) => path.clone(),
        ThemeOrigin::Embedded(_) => {
            app.theme_selection_error =
                Some("The selected theme did not resolve to a file.".to_owned());
            return;
        }
    };
    let source = match read_theme_source(&canonical_path) {
        Ok(source) => source,
        Err(error) => {
            app.theme_selection_error = Some(format!("Could not read theme source: {error}"));
            return;
        }
    };
    let root = canonical_path.parent().map(Path::to_path_buf);
    match app
        .theme_editor
        .set_working_copy(source, root, canonical_path.display().to_string())
    {
        Ok(()) => {
            app.theme_editor.target_file = Some(canonical_path.clone());
            app.theme_management_status = Some(format!(
                "Opened '{}' as a private working copy. The source file was not changed.",
                definition.metadata.name
            ))
        }
        Err(error) => app.theme_selection_error = Some(error),
    }
}

fn validate_working_copy(state: &mut ThemeEditorState) {
    if state.source.is_empty() || state.source.len() > MAX_THEME_EDITOR_SOURCE_BYTES {
        state.invalidate();
        state.validation_error = Some(format!(
            "Theme TOML must be between 1 byte and {} bytes.",
            MAX_THEME_EDITOR_SOURCE_BYTES
        ));
        return;
    }

    match ThemeRegistry::validate_source(&state.source, state.asset_root.as_deref()) {
        Ok(definition) => {
            let light = if definition.supports(ThemeMode::Light) {
                match definition.resolve_variant(ThemeMode::Light) {
                    Ok(variant) => Some(Arc::new(variant)),
                    Err(error) => {
                        state.invalidate();
                        state.validation_error = Some(error.to_string());
                        return;
                    }
                }
            } else {
                None
            };
            let dark = if definition.supports(ThemeMode::Dark) {
                match definition.resolve_variant(ThemeMode::Dark) {
                    Ok(variant) => Some(Arc::new(variant)),
                    Err(error) => {
                        state.invalidate();
                        state.validation_error = Some(error.to_string());
                        return;
                    }
                }
            } else {
                None
            };
            if light.is_none() && dark.is_none() {
                state.invalidate();
                state.validation_error =
                    Some("The theme has no usable appearance variant.".to_owned());
                return;
            }
            state.validated = Some(definition);
            state.preview_light = light;
            state.preview_dark = dark;
            state.validation_error = None;
        }
        Err(error) => {
            state.invalidate();
            state.validation_error = Some(error.to_string());
        }
    }
}

fn render_validated_preview(
    ui: &mut egui::Ui,
    definition: &Arc<ThemeDefinition>,
    light: Option<&ResolvedThemeVariant>,
    dark: Option<&ResolvedThemeVariant>,
) {
    ui.add_space(7.0);
    ui.separator();
    ui.label(egui::RichText::new("Validated working-copy preview").strong());
    ui.label(
        egui::RichText::new(format!(
            "{} · {} · v{}",
            definition.metadata.name, definition.metadata.id, definition.metadata.version
        ))
        .small()
        .weak(),
    );
    if let Some(description) = definition.metadata.description.as_deref() {
        ui.label(egui::RichText::new(description).small());
    }

    ui.horizontal_wrapped(|ui| {
        if let Some(variant) = light {
            render_variant_preview(ui, "Light", variant);
        }
        if let Some(variant) = dark {
            render_variant_preview(ui, "Dark", variant);
        }
    });
    ui.label(
        egui::RichText::new("Preview is a palette and control-surface sample; it does not activate or modify the running application theme.")
            .small()
            .weak(),
    );
}

fn render_variant_preview(ui: &mut egui::Ui, label: &str, variant: &ResolvedThemeVariant) {
    ui.group(|ui| {
        ui.set_min_width(210.0);
        ui.label(egui::RichText::new(label).strong());
        let colors = variant.table("colors");
        let palette = [
            ("Window", "window"),
            ("Panel", "panel"),
            ("Surface", "surface"),
            ("Text", "text"),
            ("Accent", "accent"),
        ];
        ui.horizontal_wrapped(|ui| {
            for (name, key) in palette {
                let color = colors
                    .and_then(|table| table.get(key))
                    .and_then(toml::Value::as_str)
                    .and_then(parse_theme_color)
                    .unwrap_or(ui.visuals().extreme_bg_color);
                ui.vertical(|ui| {
                    let (rect, _) =
                        ui.allocate_exact_size(egui::vec2(34.0, 25.0), egui::Sense::hover());
                    ui.painter().rect_filled(
                        rect,
                        crate::ui_theme::widget_corner_radius(ui.ctx()),
                        color,
                    );
                    ui.painter().rect_stroke(
                        rect,
                        crate::ui_theme::widget_corner_radius(ui.ctx()),
                        egui::Stroke::new(1.0, ui.visuals().widgets.noninteractive.bg_stroke.color),
                        egui::StrokeKind::Inside,
                    );
                    ui.label(egui::RichText::new(name).small().weak());
                });
            }
        });
        let background = colors
            .and_then(|table| table.get("surface"))
            .and_then(toml::Value::as_str)
            .and_then(parse_theme_color)
            .unwrap_or(ui.visuals().panel_fill);
        let foreground = colors
            .and_then(|table| table.get("text"))
            .and_then(toml::Value::as_str)
            .and_then(parse_theme_color)
            .unwrap_or(ui.visuals().text_color());
        let accent = colors
            .and_then(|table| table.get("accent"))
            .and_then(toml::Value::as_str)
            .and_then(parse_theme_color)
            .unwrap_or(ui.visuals().selection.bg_fill);
        let (rect, _) = ui.allocate_exact_size(
            egui::vec2(ui.available_width().min(190.0), 34.0),
            egui::Sense::hover(),
        );
        ui.painter().rect_filled(
            rect,
            crate::ui_theme::widget_corner_radius(ui.ctx()),
            background,
        );
        ui.painter().rect_stroke(
            rect,
            crate::ui_theme::widget_corner_radius(ui.ctx()),
            egui::Stroke::new(1.0, accent),
            egui::StrokeKind::Inside,
        );
        ui.painter().text(
            rect.center(),
            egui::Align2::CENTER_CENTER,
            "Sample control",
            egui::FontId::proportional(12.0),
            foreground,
        );

        let radii = variant
            .table("geometry")
            .and_then(|table| table.get("corner_radii"))
            .and_then(toml::Value::as_table);
        if let Some(radii) = radii {
            ui.add_space(4.0);
            ui.label(egui::RichText::new("Corner presets").small().strong());
            ui.horizontal(|ui| {
                for (name, key) in [
                    ("Square", "square"),
                    ("Subtle", "subtle"),
                    ("Rounded", "rounded"),
                ] {
                    let radius = radii
                        .get(key)
                        .and_then(toml::Value::as_integer)
                        .unwrap_or(0)
                        .clamp(0, 64) as u8;
                    ui.vertical(|ui| {
                        let (sample, _) =
                            ui.allocate_exact_size(egui::vec2(34.0, 24.0), egui::Sense::hover());
                        ui.painter()
                            .rect_filled(sample, egui::CornerRadius::same(radius), accent);
                        ui.painter().rect_stroke(
                            sample,
                            egui::CornerRadius::same(radius),
                            egui::Stroke::new(1.0, foreground),
                            egui::StrokeKind::Inside,
                        );
                        ui.label(
                            egui::RichText::new(format!("{name} · {radius}"))
                                .small()
                                .weak(),
                        );
                    });
                }
            });
        }

        let menu_metrics = variant.table("menus");
        let item_height = menu_metrics
            .and_then(|table| table.get("item_min_height"))
            .and_then(toml_numeric)
            .unwrap_or(24.0)
            .clamp(16.0, 32.0) as f32;
        let horizontal_padding = menu_metrics
            .and_then(|table| table.get("horizontal_padding"))
            .and_then(toml_numeric)
            .unwrap_or(8.0)
            .clamp(0.0, 32.0) as f32;
        let popup_margin = menu_metrics
            .and_then(|table| table.get("popup_margin"))
            .and_then(toml::Value::as_integer)
            .unwrap_or(5)
            .clamp(0, 16) as f32;
        ui.add_space(4.0);
        ui.label(egui::RichText::new("Menu sample").small().strong());
        let sample_width = ui.available_width().min(190.0).max(120.0);
        let row_height = item_height.clamp(16.0, 32.0);
        let sample_height = popup_margin * 2.0 + row_height * 2.0 + 1.0;
        let (menu_rect, _) = ui.allocate_exact_size(
            egui::vec2(sample_width, sample_height),
            egui::Sense::hover(),
        );
        let menu_radius = egui::CornerRadius::same(
            radii
                .and_then(|table| table.get("subtle"))
                .and_then(toml::Value::as_integer)
                .unwrap_or(4)
                .clamp(0, 64) as u8,
        );
        ui.painter().rect_filled(menu_rect, menu_radius, background);
        ui.painter().rect_stroke(
            menu_rect,
            menu_radius,
            egui::Stroke::new(1.0, accent),
            egui::StrokeKind::Inside,
        );
        let left = menu_rect.left() + popup_margin + horizontal_padding;
        let top = menu_rect.top() + popup_margin;
        for (index, label) in ["Open file…", "Compare"].into_iter().enumerate() {
            let y = top + row_height * (index as f32 + 0.5);
            ui.painter().text(
                egui::pos2(left, y),
                egui::Align2::LEFT_CENTER,
                label,
                egui::FontId::proportional(11.0),
                foreground,
            );
        }
        ui.painter().hline(
            menu_rect.left() + popup_margin..=menu_rect.right() - popup_margin,
            top + row_height,
            egui::Stroke::new(
                menu_metrics
                    .and_then(|table| table.get("separator_stroke"))
                    .and_then(toml_numeric)
                    .unwrap_or(1.0)
                    .clamp(0.0, 8.0) as f32,
                accent,
            ),
        );
    });
}

fn parse_theme_color(value: &str) -> Option<egui::Color32> {
    let hex = value.strip_prefix('#')?;
    let byte = |index: usize| u8::from_str_radix(hex.get(index..index + 2)?, 16).ok();
    match hex.len() {
        6 => Some(egui::Color32::from_rgb(byte(0)?, byte(2)?, byte(4)?)),
        8 => Some(egui::Color32::from_rgba_unmultiplied(
            byte(0)?,
            byte(2)?,
            byte(4)?,
            byte(6)?,
        )),
        _ => None,
    }
}

fn save_working_copy_to_user_theme(app: &mut ViewerApp, ctx: &egui::Context) {
    let Some(definition) = app.theme_editor.validated.clone() else {
        app.theme_selection_error = Some("Validate the working copy before saving it.".to_owned());
        return;
    };
    let Some(path) = app.theme_editor.target_file.clone() else {
        app.theme_selection_error =
            Some("Load a user theme file before saving over it.".to_owned());
        return;
    };
    if !super::external_themes::is_user_theme_file(&path) {
        app.theme_selection_error = Some(
            "Only themes stored in your user theme directory can be overwritten here.".to_owned(),
        );
        return;
    }
    let Some(asset_root) = path.parent() else {
        app.theme_selection_error = Some("The theme file has no parent directory.".to_owned());
        return;
    };
    let previous_source = match read_theme_source(&path) {
        Ok(source) => source,
        Err(error) => {
            app.theme_selection_error =
                Some(format!("Could not read the previous theme file: {error}"));
            return;
        }
    };
    let previous_definition =
        match ThemeRegistry::validate_source(&previous_source, Some(asset_root)) {
            Ok(definition) => definition,
            Err(error) => {
                app.theme_selection_error = Some(format!(
                    "The existing theme can no longer be validated: {error}"
                ));
                return;
            }
        };
    if previous_definition.metadata.id != definition.metadata.id
        || asset_root.file_name().and_then(|name| name.to_str())
            != Some(definition.metadata.id.as_str())
    {
        app.theme_selection_error = Some(
            "Changing the theme ID requires saving as a new theme. In-place updates must retain the existing ID and folder name.".to_owned(),
        );
        return;
    }

    let updated_source = app.theme_editor.source.clone();
    if let Err(error) = replace_theme_source_atomic(&path, &updated_source) {
        app.theme_selection_error = Some(format!("Could not write the theme file: {error}"));
        return;
    }

    match app.reload_theme_file(ctx, &path) {
        Ok(name) => {
            app.theme_selection_error = None;
            app.theme_management_status = Some(format!(
                "Saved changes to user theme '{name}'. The updated theme is now reloaded."
            ));
            app.theme_editor.source_label = Some(path.display().to_string());
        }
        Err(error) => {
            let rollback = replace_theme_source_atomic(&path, &previous_source);
            let reload_rollback = app.reload_theme_file(ctx, &path);
            let rollback_note = match (rollback, reload_rollback) {
                (Ok(()), Ok(_)) => " The previous file and active theme were restored.".to_owned(),
                (Err(file_error), reload_result) => format!(
                    " Restoring the previous file also failed: {file_error}. Reload status: {reload_result:?}."
                ),
                (Ok(()), Err(reload_error)) => format!(
                    " The previous file was restored, but the prior theme could not be reloaded: {reload_error}."
                ),
            };
            app.theme_selection_error = Some(format!(
                "The saved theme could not be reloaded: {error}.{rollback_note}"
            ));
            app.theme_management_status = None;
        }
    }
}

fn save_working_copy_as_new_user_theme(app: &mut ViewerApp, ctx: &egui::Context) {
    let Some(definition) = app.theme_editor.validated.clone() else {
        app.theme_selection_error =
            Some("Validate the working copy before saving it as a new theme.".to_owned());
        return;
    };
    let id = definition.metadata.id.clone();
    if app.theme_registry.get(&id).is_some() {
        app.theme_selection_error = Some(format!(
            "Theme ID '{id}' is already installed. Change [theme].id in the working copy to a unique ID, then validate again."
        ));
        return;
    }

    let destination = super::external_themes::user_theme_directory().join(&id);
    match path_entry_exists(&destination) {
        Ok(true) => {
            app.theme_selection_error = Some(format!(
                "A folder already exists for theme ID '{id}': {}",
                destination.display()
            ));
            return;
        }
        Ok(false) => {}
        Err(error) => {
            app.theme_selection_error = Some(format!("Could not inspect the destination: {error}"));
            return;
        }
    }

    let source = app.theme_editor.source.clone();
    if let Err(error) = write_working_copy_bundle(&destination, &definition, &source) {
        app.theme_selection_error = Some(format!("Could not save the new user theme: {error}"));
        return;
    }
    let theme_file = destination.join("theme.toml");
    let registered = match app.theme_registry.load_file(&theme_file) {
        Ok(registered) => registered,
        Err(error) => {
            let _ = fs::remove_dir_all(&destination);
            app.theme_selection_error = Some(format!(
                "The theme folder was created but could not be registered: {error}"
            ));
            return;
        }
    };

    let supports_both_modes =
        registered.supports(ThemeMode::Light) && registered.supports(ThemeMode::Dark);
    if supports_both_modes {
        let _ = app.settings_manager.update(|settings| {
            settings.external_theme_id = id.clone();
            settings.external_theme_light_id = id.clone();
            settings.external_theme_dark_id = id.clone();
            settings.external_theme_use_separate_modes = false;
            settings.look_preference = "auto".to_owned();
        });
        let settings = app.settings_manager.get().clone();
        app.apply_external_theme_from_settings(ctx, &settings);
    }
    app.theme_editor.target_file = Some(theme_file.clone());
    app.theme_editor.asset_root = Some(destination.clone());
    app.theme_editor.source_label = Some(theme_file.display().to_string());
    validate_working_copy(&mut app.theme_editor);
    app.theme_selection_error = None;
    app.theme_management_status = Some(if supports_both_modes {
        format!(
            "Saved '{}' as a new user theme and selected it for both appearance modes. Future edits can be saved over this theme.",
            registered.metadata.name
        )
    } else {
        format!(
            "Saved '{}' as a user theme. It was not selected because it does not provide both Light and Dark variants.",
            registered.metadata.name
        )
    });
    ctx.request_repaint();
}

const MODIFIED_THEME_OVERWRITE_CONFIRMATION_ID: &str =
    "jpeg_viewer_modified_theme_overwrite_confirmation";

/// Whether the active user theme differs from the currently stored theme-owned
/// settings because one or more user overrides are active.
pub(super) fn active_user_theme_is_modified(app: &ViewerApp) -> bool {
    let Some((_, definition, _, mode)) = active_user_theme_context(app) else {
        return false;
    };
    theme_settings_are_modified(definition.as_ref(), app.settings_manager.get(), mode)
}

/// Render the user-theme save workflow for the active theme. Only an active
/// user-owned theme can be overwritten; saving as new is always non-destructive.
pub(super) fn render_user_theme_changes(
    app: &mut ViewerApp,
    ui: &mut egui::Ui,
    ctx: &egui::Context,
) {
    let Some((id, definition, path, mode)) = active_user_theme_context(app) else {
        return;
    };
    let modified =
        theme_settings_are_modified(definition.as_ref(), app.settings_manager.get(), mode);
    let display_name = if modified {
        format!("{} (modified)", definition.metadata.name)
    } else {
        definition.metadata.name.clone()
    };

    ui.add_space(6.0);
    ui.separator();
    ui.label(egui::RichText::new("User theme").strong());
    ui.label(egui::RichText::new(display_name).size(16.0).strong());
    ui.label(
        egui::RichText::new(format!("{} · {}", definition.metadata.id, path.display()))
            .small()
            .weak(),
    );

    if modified {
        ui.label(
            egui::RichText::new(
                "One or more theme-controlled settings differ from this theme's saved defaults. Save those values into the theme to make them its new defaults.",
            )
            .small()
            .weak(),
        );

        let mut overwrite_requested = false;
        ui.horizontal_wrapped(|ui| {
            if ui
                .add(crate::app::ui::AppButton::new("Overwrite this theme…"))
                .on_hover_text(
                    "Replace this user theme's stored defaults with the current settings",
                )
                .clicked()
            {
                overwrite_requested = true;
            }
        });
        if overwrite_requested {
            ctx.data_mut(|data| {
                data.insert_temp(
                    egui::Id::unique(MODIFIED_THEME_OVERWRITE_CONFIRMATION_ID),
                    id.clone(),
                );
            });
        }

        let field_id = egui::Id::unique(("jpeg_viewer_modified_theme_new_id", id.as_str()));
        let mut new_id = ctx
            .data(|data| data.get_temp::<String>(field_id))
            .unwrap_or_else(|| format!("{id}-modified"));
        let mut save_as_new = false;
        ui.horizontal_wrapped(|ui| {
            ui.label("New theme ID");
            ui.add(
                egui::TextEdit::singleline(&mut new_id)
                    .desired_width(160.0)
                    .hint_text("my-theme-copy"),
            );
            if ui
                .add(crate::app::ui::AppButton::new("Save as new theme"))
                .on_hover_text("Create a separate user theme with these modified defaults")
                .clicked()
            {
                save_as_new = true;
            }
        });
        ctx.data_mut(|data| data.insert_temp(field_id, new_id.clone()));
        if save_as_new {
            save_modified_settings_as_new_theme(app, ctx, &id, new_id.trim());
        }
    } else {
        ui.label(
            egui::RichText::new("No theme-controlled settings are modified. Change a setting and it will appear here as a saveable theme modification.")
                .small()
                .weak(),
        );
    }

    render_modified_theme_overwrite_confirmation(app, ctx);
}

fn active_user_theme_context(
    app: &ViewerApp,
) -> Option<(String, Arc<ThemeDefinition>, PathBuf, ThemeMode)> {
    let selection = app.theme_registry.active_selection()?.clone();
    let id = selection.active.theme_id.clone();
    let definition = Arc::clone(app.theme_registry.get(&id)?);
    // Clone the path before moving `definition` into the returned context.
    // Borrowing `definition.origin` through the return expression otherwise
    // conflicts with moving the Arc itself (E0505).
    let path = match &definition.origin {
        ThemeOrigin::File(path) => path.clone(),
        _ => return None,
    };
    if !super::external_themes::is_user_theme_file(&path) {
        return None;
    }
    Some((id, definition, path, selection.active_mode))
}

fn theme_settings_are_modified(
    definition: &ThemeDefinition,
    settings: &AppSettings,
    mode: ThemeMode,
) -> bool {
    let defaults = AppSettings::default();
    let preferences = definition.feature_preferences();
    let bool_modified = |configured: bool, current: bool, theme: Option<bool>, default: bool| {
        configured && current != theme.unwrap_or(default)
    };
    let (theme_subtle_radius, theme_rounded_radius) =
        theme_corner_radii_for_mode(definition, mode).unwrap_or((4, 10));
    let corner_radius_modified = settings
        .theme_corner_radius_subtle_override
        .is_some_and(|value| value != theme_subtle_radius)
        || settings
            .theme_corner_radius_rounded_override
            .is_some_and(|value| value != theme_rounded_radius);
    let string_modified = |configured: bool, current: &str, theme: Option<&str>, default: &str| {
        configured && current != theme.unwrap_or(default)
    };

    bool_modified(
        settings.show_side_navigation_buttons_preference_configured,
        settings.show_side_navigation_buttons,
        preferences.show_side_navigation_buttons,
        defaults.show_side_navigation_buttons,
    ) || bool_modified(
        settings.show_slideshow_navigation_buttons_preference_configured,
        settings.show_slideshow_navigation_buttons,
        preferences.show_slideshow_navigation_buttons,
        defaults.show_slideshow_navigation_buttons,
    ) || bool_modified(
        settings.navigation_ui_show_metadata_preference_configured,
        settings.navigation_ui_show_metadata,
        preferences.navigation_ui_show_metadata,
        defaults.navigation_ui_show_metadata,
    ) || bool_modified(
        settings.navigation_ui_show_image_counter_preference_configured,
        settings.navigation_ui_show_image_counter,
        preferences.navigation_ui_show_image_counter,
        defaults.navigation_ui_show_image_counter,
    ) || bool_modified(
        settings.os_background_blur_preference_configured,
        settings.os_background_blur,
        preferences.os_background_blur,
        defaults.os_background_blur,
    ) || (settings.main_view_background_opacity_preference_configured
        && (settings.main_view_background_opacity.clamp(0.15, 1.0)
            - preferences
                .main_view_background_opacity
                .unwrap_or(defaults.main_view_background_opacity))
        .abs()
            > f32::EPSILON)
        || bool_modified(
            settings.workspace_tabs_in_titlebar_preference_configured,
            settings.workspace_tabs_in_titlebar,
            preferences.workspace_tabs_in_titlebar,
            defaults.workspace_tabs_in_titlebar,
        )
        || bool_modified(
            settings.center_custom_window_title_preference_configured,
            settings.center_custom_window_title,
            preferences.center_custom_window_title,
            defaults.center_custom_window_title,
        )
        || bool_modified(
            settings.native_window_rounding_preference_configured,
            settings.native_window_rounding,
            preferences.native_window_rounding,
            defaults.native_window_rounding,
        )
        || bool_modified(
            settings.custom_titlebar_navigation_preference_configured,
            settings.custom_titlebar_navigation,
            preferences.custom_titlebar_navigation,
            defaults.custom_titlebar_navigation,
        )
        || string_modified(
            settings.title_bar_color_mode_preference_configured,
            &settings.title_bar_color_mode,
            preferences.title_bar_color_mode.as_deref(),
            &defaults.title_bar_color_mode,
        )
        || corner_radius_modified
        || (settings.switch_style_preference != "auto"
            && normalize_switch_style(&settings.switch_style_preference)
                != normalize_switch_style(
                    theme_switch_style(definition, mode).unwrap_or("standard"),
                ))
}

fn theme_corner_radii_for_mode(definition: &ThemeDefinition, mode: ThemeMode) -> Option<(u8, u8)> {
    let resolved = definition.resolve_variant(mode).ok()?;
    let radii = resolved
        .table("geometry")?
        .get("corner_radii")?
        .as_table()?;
    let subtle = u8::try_from(radii.get("subtle")?.as_integer()?).ok()?;
    let rounded = u8::try_from(radii.get("rounded")?.as_integer()?).ok()?;
    Some((subtle, rounded))
}

fn normalize_switch_style(style: &str) -> &str {
    match style {
        "standard" | "square" | "japanese" | "checkbox" => style,
        "classic" => "square",
        _ => "standard",
    }
}

fn theme_switch_style(definition: &ThemeDefinition, mode: ThemeMode) -> Option<&str> {
    let variant = match mode {
        ThemeMode::Light => definition.light.as_ref(),
        ThemeMode::Dark => definition.dark.as_ref(),
    };
    variant
        .and_then(|variant| variant.data.get("widgets"))
        .and_then(toml::Value::as_table)
        .and_then(|widgets| widgets.get("switch_style"))
        .and_then(toml::Value::as_str)
}

fn render_modified_theme_overwrite_confirmation(app: &mut ViewerApp, ctx: &egui::Context) {
    let confirmation_id = egui::Id::unique(MODIFIED_THEME_OVERWRITE_CONFIRMATION_ID);
    let Some(id) = ctx.data(|data| data.get_temp::<String>(confirmation_id)) else {
        return;
    };
    let name = app
        .theme_registry
        .get(&id)
        .map(|definition| definition.metadata.name.clone())
        .unwrap_or_else(|| id.clone());
    let mut confirm = false;
    let mut cancel = false;
    egui::Window::new("Overwrite user theme?")
        .id(egui::Id::unique("jpeg_viewer_overwrite_modified_user_theme_dialog"))
        .collapsible(false)
        .resizable(false)
        .show(ctx, |ui| {
            ui.label(format!(
                "Replace the saved defaults in '{name}' with the current theme-controlled settings?"
            ));
            ui.label(
                egui::RichText::new("The previous theme.toml will be replaced. The theme assets will remain unchanged.")
                    .small()
                    .weak(),
            );
            ui.horizontal(|ui| {
                if ui
                    .add(crate::app::ui::AppButton::new("Overwrite theme"))
                    .clicked()
                {
                    confirm = true;
                }
                if ui.button("Cancel").clicked() {
                    cancel = true;
                }
            });
        });
    if confirm {
        ctx.data_mut(|data| data.remove_temp::<String>(confirmation_id));
        overwrite_modified_user_theme(app, ctx, &id);
    } else if cancel {
        ctx.data_mut(|data| data.remove_temp::<String>(confirmation_id));
    }
}

fn overwrite_modified_user_theme(app: &mut ViewerApp, ctx: &egui::Context, id: &str) {
    let Some(definition) = app.theme_registry.get(id).cloned() else {
        app.theme_selection_error = Some(format!("User theme '{id}' is no longer installed."));
        return;
    };
    let ThemeOrigin::File(path) = &definition.origin else {
        app.theme_selection_error =
            Some("Only user-created file themes can be overwritten.".to_owned());
        return;
    };
    if !super::external_themes::is_user_theme_file(path) {
        app.theme_selection_error =
            Some("Only themes in the user theme folder can be overwritten.".to_owned());
        return;
    }
    let Some(asset_root) = path.parent() else {
        app.theme_selection_error = Some("The user theme file has no parent directory.".to_owned());
        return;
    };
    let previous_source = match read_theme_source(path) {
        Ok(source) => source,
        Err(error) => {
            app.theme_selection_error = Some(format!("Could not read the theme source: {error}"));
            return;
        }
    };
    let settings = app.settings_manager.get().clone();
    let updated_source =
        match build_theme_source_with_settings(definition.as_ref(), &previous_source, &settings) {
            Ok(source) => source,
            Err(error) => {
                app.theme_selection_error = Some(error);
                return;
            }
        };
    if let Err(error) = ThemeRegistry::validate_source(&updated_source, Some(asset_root)) {
        app.theme_selection_error = Some(format!("The modified theme failed validation: {error}"));
        return;
    }
    if let Err(error) = replace_theme_source_atomic(path, &updated_source) {
        app.theme_selection_error = Some(format!("Could not overwrite the user theme: {error}"));
        return;
    }

    match app.reload_theme_file(ctx, path) {
        Ok(name) => {
            clear_saved_theme_overrides(app, ctx);
            app.theme_selection_error = None;
            app.theme_management_status = Some(format!(
                "Saved the modified settings into '{name}'. The theme now supplies those defaults."
            ));
        }
        Err(error) => {
            let rollback = replace_theme_source_atomic(path, &previous_source);
            let reload_rollback = app.reload_theme_file(ctx, path);
            let rollback_note = match (rollback, reload_rollback) {
                (Ok(()), Ok(_)) => {
                    " The previous theme file and active appearance were restored.".to_owned()
                }
                (Err(file_error), reload_result) => format!(
                    " Restoring the previous theme file also failed: {file_error}. Reload status: {reload_result:?}."
                ),
                (Ok(()), Err(reload_error)) => format!(
                    " The previous file was restored, but the prior theme could not be reloaded: {reload_error}."
                ),
            };
            app.theme_selection_error = Some(format!(
                "The modified theme could not be reloaded: {error}.{rollback_note}"
            ));
            app.theme_management_status = None;
        }
    }
    ctx.request_repaint();
}

fn save_modified_settings_as_new_theme(
    app: &mut ViewerApp,
    ctx: &egui::Context,
    source_id: &str,
    new_id: &str,
) {
    if new_id.is_empty() {
        app.theme_selection_error =
            Some("Enter a theme ID before saving the modified theme as new.".to_owned());
        return;
    }
    let Some(source_definition) = app.theme_registry.get(source_id).cloned() else {
        app.theme_selection_error =
            Some(format!("User theme '{source_id}' is no longer installed."));
        return;
    };
    let ThemeOrigin::File(source_path) = &source_definition.origin else {
        app.theme_selection_error =
            Some("Only user-created file themes can be copied this way.".to_owned());
        return;
    };
    if !super::external_themes::is_user_theme_file(source_path) {
        app.theme_selection_error =
            Some("Only themes in the user theme folder can be copied this way.".to_owned());
        return;
    }
    if app.theme_registry.get(new_id).is_some() {
        app.theme_selection_error = Some(format!(
            "Theme ID '{new_id}' is already installed. Choose another ID."
        ));
        return;
    }
    let destination = super::external_themes::user_theme_directory().join(new_id);
    match path_entry_exists(&destination) {
        Ok(true) => {
            app.theme_selection_error = Some(format!(
                "A theme folder already exists for '{new_id}'. Choose another ID."
            ));
            return;
        }
        Ok(false) => {}
        Err(error) => {
            app.theme_selection_error = Some(format!(
                "Could not inspect the new theme destination: {error}"
            ));
            return;
        }
    }
    let Some(asset_root) = source_path.parent() else {
        app.theme_selection_error =
            Some("The source theme file has no parent directory.".to_owned());
        return;
    };
    let old_source = match read_theme_source(source_path) {
        Ok(source) => source,
        Err(error) => {
            app.theme_selection_error = Some(format!("Could not read the source theme: {error}"));
            return;
        }
    };
    let settings = app.settings_manager.get().clone();
    let modified_source = match build_theme_source_with_settings(
        source_definition.as_ref(),
        &old_source,
        &settings,
    ) {
        Ok(source) => source,
        Err(error) => {
            app.theme_selection_error = Some(error);
            return;
        }
    };
    let new_source = match set_theme_identity(
        &modified_source,
        new_id,
        &format!("{} (modified)", source_definition.metadata.name),
    ) {
        Ok(source) => source,
        Err(error) => {
            app.theme_selection_error = Some(error);
            return;
        }
    };
    let new_definition = match ThemeRegistry::validate_source(&new_source, Some(asset_root)) {
        Ok(definition) => definition,
        Err(error) => {
            app.theme_selection_error = Some(format!("The new theme failed validation: {error}"));
            return;
        }
    };
    if let Err(error) = write_working_copy_bundle(&destination, &new_definition, &new_source) {
        app.theme_selection_error = Some(format!("Could not create the new user theme: {error}"));
        return;
    }
    let new_theme_file = destination.join("theme.toml");
    let registered = match app.theme_registry.load_file(&new_theme_file) {
        Ok(registered) => registered,
        Err(error) => {
            let _ = fs::remove_dir_all(&destination);
            app.theme_selection_error = Some(format!(
                "The new theme was written but could not be registered: {error}"
            ));
            return;
        }
    };

    let selected_id = registered.metadata.id.clone();
    let supports_both_modes =
        registered.supports(ThemeMode::Light) && registered.supports(ThemeMode::Dark);
    if supports_both_modes {
        let _ = app.settings_manager.update(|current| {
            current.external_theme_use_separate_modes = false;
            current.external_theme_id = selected_id.clone();
            current.external_theme_light_id = selected_id.clone();
            current.external_theme_dark_id = selected_id.clone();
            current.look_preference = "auto".to_owned();
        });
    }
    if supports_both_modes {
        clear_saved_theme_overrides(app, ctx);
        let updated = app.settings_manager.get().clone();
        app.apply_external_theme_from_settings(ctx, &updated);
    }
    app.theme_selection_error = None;
    app.theme_management_status = Some(if supports_both_modes {
        format!(
            "Saved the modified settings as new user theme '{}'. It is now selected for both appearance modes.",
            registered.metadata.name
        )
    } else {
        format!(
            "Saved the modified settings as new user theme '{}'. It was not selected because it does not provide both Light and Dark variants.",
            registered.metadata.name
        )
    });
    ctx.data_mut(|data| {
        data.remove::<String>(egui::Id::unique((
            "jpeg_viewer_modified_theme_new_id",
            source_id,
        )));
    });
    ctx.request_repaint();
}

fn clear_saved_theme_overrides(app: &mut ViewerApp, ctx: &egui::Context) {
    let _ = app.settings_manager.update(|settings| {
        settings.show_side_navigation_buttons_preference_configured = false;
        settings.show_slideshow_navigation_buttons_preference_configured = false;
        settings.navigation_ui_show_metadata_preference_configured = false;
        settings.navigation_ui_show_image_counter_preference_configured = false;
        settings.os_background_blur_preference_configured = false;
        settings.main_view_background_opacity_preference_configured = false;
        settings.workspace_tabs_in_titlebar_preference_configured = false;
        settings.center_custom_window_title_preference_configured = false;
        settings.native_window_rounding_preference_configured = false;
        settings.custom_titlebar_navigation_preference_configured = false;
        settings.title_bar_color_mode_preference_configured = false;
        settings.theme_corner_radius_subtle_override = None;
        settings.theme_corner_radius_rounded_override = None;
        settings.switch_style_preference = "auto".to_owned();
    });
    crate::ui_theme::set_switch_style_preference(ctx, "auto");
    let updated = app.settings_manager.get().clone();
    app.apply_external_theme_from_settings(ctx, &updated);
}

fn build_theme_source_with_settings(
    definition: &ThemeDefinition,
    source: &str,
    settings: &AppSettings,
) -> Result<String, String> {
    // Saving user overrides can introduce schema-v2 fields (notably numeric
    // corner radii). Upgrade legacy themes before writing those fields so the
    // saved document remains valid under the same schema the runtime validates.
    let parsed_source = toml::from_str::<toml::Value>(source)
        .map_err(|error| format!("Cannot update invalid theme TOML: {error}"))?;
    let schema_version = parsed_source
        .get("theme")
        .and_then(toml::Value::as_table)
        .and_then(|theme| theme.get("schema_version"))
        .and_then(toml::Value::as_integer)
        .unwrap_or(1);
    let upgraded_source = if schema_version == 1 {
        upgrade_legacy_theme_to_v2(source)?
    } else {
        source.to_owned()
    };
    let mut document = upgraded_source
        .parse::<DocumentMut>()
        .map_err(|error| format!("Cannot update invalid theme TOML: {error}"))?;
    let mut preference_keys = Vec::<&str>::new();

    macro_rules! add_preference {
        ($configured:expr, $key:literal, $value:expr) => {
            if $configured {
                set_document_table_value(
                    &mut document,
                    &["preferences"],
                    $key,
                    edit_value($value),
                )?;
                preference_keys.push($key);
            }
        };
    }

    add_preference!(
        settings.show_side_navigation_buttons_preference_configured,
        "show_side_navigation_buttons",
        settings.show_side_navigation_buttons
    );
    add_preference!(
        settings.show_slideshow_navigation_buttons_preference_configured,
        "show_slideshow_navigation_buttons",
        settings.show_slideshow_navigation_buttons
    );
    add_preference!(
        settings.navigation_ui_show_metadata_preference_configured,
        "navigation_ui_show_metadata",
        settings.navigation_ui_show_metadata
    );
    add_preference!(
        settings.navigation_ui_show_image_counter_preference_configured,
        "navigation_ui_show_image_counter",
        settings.navigation_ui_show_image_counter
    );
    add_preference!(
        settings.os_background_blur_preference_configured,
        "os_background_blur",
        settings.os_background_blur
    );
    add_preference!(
        settings.workspace_tabs_in_titlebar_preference_configured,
        "workspace_tabs_in_titlebar",
        settings.workspace_tabs_in_titlebar
    );
    add_preference!(
        settings.center_custom_window_title_preference_configured,
        "center_custom_window_title",
        settings.center_custom_window_title
    );
    add_preference!(
        settings.native_window_rounding_preference_configured,
        "native_window_rounding",
        settings.native_window_rounding
    );
    add_preference!(
        settings.custom_titlebar_navigation_preference_configured,
        "custom_titlebar_navigation",
        settings.custom_titlebar_navigation
    );
    add_preference!(
        settings.title_bar_color_mode_preference_configured,
        "title_bar_color_mode",
        settings.title_bar_color_mode.clone()
    );
    add_preference!(
        settings.main_view_background_opacity_preference_configured,
        "main_view_background_opacity",
        (f64::from(settings.main_view_background_opacity.clamp(0.15, 1.0)) * 1000.0).round()
            / 1000.0
    );

    if !preference_keys.is_empty() {
        for key in preference_keys {
            append_document_array_string(&mut document, &["capabilities"], "preferences", key)?;
        }
    }
    if settings.main_view_background_opacity_preference_configured
        || (settings.os_background_blur_preference_configured && settings.os_background_blur)
    {
        append_document_array_string(
            &mut document,
            &["capabilities"],
            "features",
            "window_transparency",
        )?;
    }

    if settings.switch_style_preference != "auto" {
        let style = normalize_switch_style(&settings.switch_style_preference);
        if definition.light.is_some() {
            set_document_table_value(
                &mut document,
                &["light", "widgets"],
                "switch_style",
                edit_value(style),
            )?;
        }
        if definition.dark.is_some() {
            set_document_table_value(
                &mut document,
                &["dark", "widgets"],
                "switch_style",
                edit_value(style),
            )?;
        }
    }

    // Corner radius overrides are global user choices. Persist the effective
    // values into every supported variant before clearing the overrides, while
    // retaining each variant's own untouched radius when only one is overridden.
    if settings.theme_corner_radius_subtle_override.is_some()
        || settings.theme_corner_radius_rounded_override.is_some()
    {
        for mode in [ThemeMode::Light, ThemeMode::Dark] {
            if !definition.supports(mode) {
                continue;
            }
            let (theme_subtle, theme_rounded) =
                theme_corner_radii_for_mode(definition, mode).unwrap_or((4, 10));
            let rounded = settings
                .theme_corner_radius_rounded_override
                .unwrap_or(theme_rounded)
                .min(64);
            let subtle = settings
                .theme_corner_radius_subtle_override
                .unwrap_or(theme_subtle)
                .min(rounded);
            let variant = mode.table_name();
            set_document_table_value(
                &mut document,
                &[variant, "geometry", "corner_radii"],
                "square",
                edit_value(0_i64),
            )?;
            set_document_table_value(
                &mut document,
                &[variant, "geometry", "corner_radii"],
                "subtle",
                edit_value(i64::from(subtle)),
            )?;
            set_document_table_value(
                &mut document,
                &[variant, "geometry", "corner_radii"],
                "rounded",
                edit_value(i64::from(rounded)),
            )?;
        }
    }

    Ok(document.to_string())
}

fn set_theme_identity(source: &str, id: &str, name: &str) -> Result<String, String> {
    let mut document = source
        .parse::<DocumentMut>()
        .map_err(|error| format!("Cannot update theme identity: {error}"))?;
    set_document_table_value(&mut document, &["theme"], "id", edit_value(id.to_owned()))?;
    set_document_table_value(
        &mut document,
        &["theme"],
        "name",
        edit_value(name.to_owned()),
    )?;
    Ok(document.to_string())
}

fn set_document_table_value(
    document: &mut DocumentMut,
    table_path: &[&str],
    key: &str,
    replacement: EditItem,
) -> Result<(), String> {
    let table = document_table_mut(document, table_path)?;
    table.insert(key, replacement);
    Ok(())
}

fn append_document_array_string(
    document: &mut DocumentMut,
    table_path: &[&str],
    key: &str,
    value: &str,
) -> Result<(), String> {
    let table = document_table_mut(document, table_path)?;
    let item = table.entry(key).or_insert(edit_value(EditArray::new()));
    let array = item
        .as_array_mut()
        .ok_or_else(|| format!("theme capability '{key}' must be an array"))?;
    if !array
        .iter()
        .any(|existing| existing.as_str() == Some(value))
    {
        array.push(value);
    }
    Ok(())
}

fn document_table_mut<'a>(
    document: &'a mut DocumentMut,
    table_path: &[&str],
) -> Result<&'a mut EditTable, String> {
    let mut current = document.as_table_mut();
    for segment in table_path {
        let item = current
            .entry(*segment)
            .or_insert(EditItem::Table(EditTable::new()));
        current = item
            .as_table_mut()
            .ok_or_else(|| format!("theme table '{}' is not a table", table_path.join(".")))?;
    }
    Ok(current)
}

fn replace_theme_source_atomic(path: &Path, source: &str) -> Result<(), String> {
    if source.is_empty() || source.len() > MAX_THEME_EDITOR_SOURCE_BYTES {
        return Err("theme TOML must be between 1 byte and 1 MiB".to_owned());
    }
    let parent = path
        .parent()
        .ok_or_else(|| "theme file has no parent directory".to_owned())?;
    let unique = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let temporary = parent.join(format!(".theme.toml.tmp-{}-{unique}", std::process::id()));
    #[cfg(windows)]
    let backup = parent.join(format!(".theme.toml.bak-{}-{unique}", std::process::id()));

    let write_result = (|| -> Result<(), String> {
        let mut output = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&temporary)
            .map_err(|error| format!("cannot create temporary theme file: {error}"))?;
        output
            .write_all(source.as_bytes())
            .map_err(|error| format!("cannot write temporary theme file: {error}"))?;
        output
            .sync_all()
            .map_err(|error| format!("cannot flush temporary theme file: {error}"))?;
        drop(output);

        #[cfg(windows)]
        {
            fs::rename(path, &backup)
                .map_err(|error| format!("cannot stage the previous theme file: {error}"))?;
            if let Err(error) = fs::rename(&temporary, path) {
                let _ = fs::rename(&backup, path);
                return Err(format!(
                    "cannot install the replacement theme file: {error}"
                ));
            }
            let _ = fs::remove_file(&backup);
        }
        #[cfg(not(windows))]
        {
            fs::rename(&temporary, path)
                .map_err(|error| format!("cannot atomically replace theme file: {error}"))?;
        }
        Ok(())
    })();
    if write_result.is_err() {
        let _ = fs::remove_file(&temporary);
    }
    write_result
}

fn export_working_copy(app: &mut ViewerApp) {
    let Some(definition) = app.theme_editor.validated.clone() else {
        app.theme_selection_error =
            Some("Validate the working copy before exporting it.".to_owned());
        return;
    };
    let source = app.theme_editor.source.clone();
    let Some(destination_parent) = rfd::FileDialog::new().pick_folder() else {
        return;
    };
    let destination = destination_parent.join(&definition.metadata.id);
    match path_entry_exists(&destination) {
        Ok(true) => {
            app.theme_selection_error = Some(format!(
                "{} already exists. The editor will not overwrite an existing theme folder.",
                destination.display()
            ));
            return;
        }
        Ok(false) => {}
        Err(error) => {
            app.theme_selection_error =
                Some(format!("Could not inspect export destination: {error}"));
            return;
        }
    }

    match write_working_copy_bundle(&destination, &definition, &source) {
        Ok(()) => {
            app.theme_selection_error = None;
            app.theme_management_status = Some(format!(
                "Exported '{}' as a new theme folder: {}. The installed source was not modified.",
                definition.metadata.name,
                destination.display()
            ));
        }
        Err(error) => {
            app.theme_selection_error = Some(format!("Could not export working copy: {error}"));
        }
    }
}

fn write_working_copy_bundle(
    destination_root: &Path,
    definition: &ThemeDefinition,
    source: &str,
) -> Result<(), String> {
    if source.is_empty() || source.len() > MAX_THEME_EDITOR_SOURCE_BYTES {
        return Err("theme TOML exceeds the 1 MiB editor limit".to_owned());
    }

    // Export the exact asset bytes that passed validation, rather than reopening
    // their source paths. This prevents a file from changing between validation
    // and export and also supports themes whose assets were already resolved.
    let mut assets = BTreeMap::<PathBuf, &ResolvedThemeAsset>::new();
    if let Some(asset) = &definition.assets.preview {
        assets.insert(asset.relative_path.clone(), asset);
    }
    for asset in definition.assets.fonts.values() {
        assets.insert(asset.relative_path.clone(), asset);
    }
    for asset in definition.assets.icons.values() {
        assets.insert(asset.relative_path.clone(), asset);
    }
    for asset in definition.assets.textures.values() {
        assets.insert(asset.relative_path.clone(), asset);
    }
    if assets.len().saturating_add(1) > MAX_THEME_BUNDLE_FILES {
        return Err(format!(
            "theme references more than {MAX_THEME_BUNDLE_FILES} files"
        ));
    }

    if let Some(parent) = destination_root.parent() {
        fs::create_dir_all(parent)
            .map_err(|error| format!("cannot create export destination parent: {error}"))?;
    }
    fs::create_dir(destination_root)
        .map_err(|error| format!("cannot create new export directory: {error}"))?;

    let result = (|| {
        let mut total_bytes = source.len() as u64;
        if total_bytes > MAX_THEME_BUNDLE_BYTES {
            return Err("theme bundle exceeds the 64 MiB limit".to_owned());
        }
        let theme_file = destination_root.join("theme.toml");
        let mut theme_output = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&theme_file)
            .map_err(|error| format!("cannot create theme.toml: {error}"))?;
        theme_output
            .write_all(source.as_bytes())
            .and_then(|()| theme_output.flush())
            .map_err(|error| format!("cannot write theme.toml: {error}"))?;

        for (relative, asset) in assets {
            validate_relative_path(&relative)?;
            let bytes = asset.bytes();
            let remaining = MAX_THEME_BUNDLE_BYTES.saturating_sub(total_bytes);
            if bytes.is_empty() || bytes.len() as u64 > remaining {
                return Err(
                    "theme bundle exceeds the 64 MiB limit or contains an empty asset".to_owned(),
                );
            }

            let output_path = destination_root.join(&relative);
            if let Some(parent) = output_path.parent() {
                fs::create_dir_all(parent)
                    .map_err(|error| format!("cannot create asset directory: {error}"))?;
            }
            let mut output = OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&output_path)
                .map_err(|error| format!("cannot create '{}': {error}", relative.display()))?;
            output
                .write_all(bytes)
                .and_then(|()| output.flush())
                .map_err(|error| format!("cannot write '{}': {error}", relative.display()))?;
            total_bytes = total_bytes.saturating_add(bytes.len() as u64);
        }
        Ok(())
    })();

    if result.is_err() {
        let _ = fs::remove_dir_all(destination_root);
    }
    result
}

fn read_theme_source(path: &Path) -> Result<String, String> {
    let supplied_parent = path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let canonical_parent = fs::canonicalize(supplied_parent)
        .map_err(|error| format!("cannot resolve source directory: {error}"))?;
    let canonical_path =
        fs::canonicalize(path).map_err(|error| format!("cannot resolve theme file: {error}"))?;
    if !canonical_path.starts_with(&canonical_parent) {
        return Err("theme file resolves outside its containing directory".to_owned());
    }
    let metadata = fs::metadata(&canonical_path)
        .map_err(|error| format!("cannot inspect theme file: {error}"))?;
    if !metadata.is_file()
        || metadata.len() == 0
        || metadata.len() > MAX_THEME_EDITOR_SOURCE_BYTES as u64
    {
        return Err("theme file must be a regular file between 1 byte and 1 MiB".to_owned());
    }
    let file =
        File::open(&canonical_path).map_err(|error| format!("cannot open theme file: {error}"))?;
    let mut bytes = Vec::new();
    file.take(MAX_THEME_EDITOR_SOURCE_BYTES as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(|error| format!("cannot read theme file: {error}"))?;
    if bytes.is_empty() || bytes.len() > MAX_THEME_EDITOR_SOURCE_BYTES {
        return Err("theme file exceeds the 1 MiB editor limit".to_owned());
    }
    String::from_utf8(bytes).map_err(|error| format!("theme file is not valid UTF-8: {error}"))
}

fn path_entry_exists(path: &Path) -> Result<bool, String> {
    match fs::symlink_metadata(path) {
        Ok(_) => Ok(true),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(false),
        Err(error) => Err(error.to_string()),
    }
}

fn validate_relative_path(path: &Path) -> Result<(), String> {
    if path.as_os_str().is_empty() || path.is_absolute() {
        return Err("theme asset path is empty or absolute".to_owned());
    }
    for component in path.components() {
        match component {
            Component::Normal(_) => {}
            _ => return Err("theme asset path contains an unsafe component".to_owned()),
        }
    }
    Ok(())
}

fn new_theme_template() -> String {
    r##"# JPEG Viewer theme v2
# Edit this working copy, validate it, then export it as a new theme folder.

[theme]
id = "my-theme"
name = "My Theme"
author = ""
version = "1.0.0"
schema_version = 2
description = "A custom JPEG Viewer theme"
license = ""

[common]
density = "normal"
corner_style = "rounded"
window_corner_style = "rounded"
button_style = "standard"
context_menu_style = "standard"

[light.colors]
window = "#F4F4F4"
panel = "#ECECEC"
surface = "#FFFFFF"
text = "#202020"
accent = "#00857B"

[light.geometry]
density = "normal"
corner_style = "rounded"
window_corner_style = "rounded"
image_viewport_padding = [0.0, 0.0, 0.0, 0.0]
fit_window_padding = "none"

[light.geometry.corner_radii]
square = 0
subtle = 4
rounded = 10

[light.menus]
item_min_height = 24.0
horizontal_padding = 8.0
item_spacing = 0.0
popup_margin = 5
submenu_gap = 2.0
icon_size = 16.0
icon_action_size = 34.0
border_stroke = 1.0
bevel_stroke = 1.0
separator_stroke = 1.0

[dark.colors]
window = "#202124"
panel = "#292A2D"
surface = "#303134"
text = "#F1F3F4"
accent = "#71CFC3"

[dark.geometry]
density = "normal"
corner_style = "rounded"
window_corner_style = "rounded"
image_viewport_padding = [0.0, 0.0, 0.0, 0.0]
fit_window_padding = "none"

[dark.geometry.corner_radii]
square = 0
subtle = 4
rounded = 10

[dark.menus]
item_min_height = 24.0
horizontal_padding = 8.0
item_spacing = 0.0
popup_margin = 5
submenu_gap = 2.0
icon_size = 16.0
icon_action_size = 34.0
border_stroke = 1.0
bevel_stroke = 1.0
separator_stroke = 1.0
"##
    .to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn unique_temp_dir() -> PathBuf {
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("system clock should be after UNIX epoch")
            .as_nanos();
        std::env::temp_dir().join(format!("jpeg-viewer-theme-editor-{nonce}"))
    }

    #[test]
    fn new_template_validates_as_a_dual_mode_theme() {
        let definition = ThemeRegistry::validate_source(&new_theme_template(), None)
            .expect("new template should be valid");
        assert_eq!(definition.metadata.id, "my-theme");
        assert!(definition.supports(ThemeMode::Light));
        assert!(definition.supports(ThemeMode::Dark));
    }

    #[test]
    fn modified_theme_detection_only_marks_overrides_that_differ_from_theme_defaults() {
        let source = new_theme_template();
        let definition =
            ThemeRegistry::validate_source(&source, None).expect("new template should validate");
        let mut settings = AppSettings::default();
        let defaults = AppSettings::default();

        assert!(!theme_settings_are_modified(
            &definition,
            &settings,
            ThemeMode::Light
        ));

        settings.navigation_ui_show_metadata_preference_configured = true;
        settings.navigation_ui_show_metadata = !defaults.navigation_ui_show_metadata;
        assert!(theme_settings_are_modified(
            &definition,
            &settings,
            ThemeMode::Light
        ));

        settings.navigation_ui_show_metadata = defaults.navigation_ui_show_metadata;
        assert!(!theme_settings_are_modified(
            &definition,
            &settings,
            ThemeMode::Light
        ));

        settings.theme_corner_radius_subtle_override = Some(7);
        assert!(theme_settings_are_modified(
            &definition,
            &settings,
            ThemeMode::Light
        ));
        settings.theme_corner_radius_subtle_override = None;
        assert!(!theme_settings_are_modified(
            &definition,
            &settings,
            ThemeMode::Light
        ));
    }

    #[test]
    fn saving_modified_preferences_creates_valid_theme_defaults_and_switch_styles() {
        let source = new_theme_template();
        let definition =
            ThemeRegistry::validate_source(&source, None).expect("new template should validate");
        let mut settings = AppSettings::default();
        settings.navigation_ui_show_metadata_preference_configured = true;
        settings.navigation_ui_show_metadata = false;
        settings.navigation_ui_show_image_counter_preference_configured = true;
        settings.navigation_ui_show_image_counter = false;
        settings.os_background_blur_preference_configured = true;
        settings.os_background_blur = true;
        settings.workspace_tabs_in_titlebar_preference_configured = true;
        settings.workspace_tabs_in_titlebar = false;
        settings.center_custom_window_title_preference_configured = true;
        settings.center_custom_window_title = false;
        settings.native_window_rounding_preference_configured = true;
        settings.native_window_rounding = false;
        settings.custom_titlebar_navigation_preference_configured = true;
        settings.custom_titlebar_navigation = true;
        settings.title_bar_color_mode_preference_configured = true;
        settings.title_bar_color_mode = "main_view".to_owned();
        settings.theme_corner_radius_subtle_override = Some(7);
        settings.theme_corner_radius_rounded_override = Some(18);
        settings.main_view_background_opacity_preference_configured = true;
        settings.main_view_background_opacity = 0.63;
        settings.switch_style_preference = "japanese".to_owned();

        let updated = build_theme_source_with_settings(&definition, &source, &settings)
            .expect("modified settings should be written into theme TOML");
        let validated = ThemeRegistry::validate_source(&updated, None)
            .expect("saved theme preferences should pass theme validation");
        assert!(
            validated
                .capabilities
                .features
                .contains("window_transparency")
        );

        let parsed: toml::Value = toml::from_str(&updated).expect("updated TOML should parse");
        assert_eq!(
            parsed["preferences"]["navigation_ui_show_metadata"].as_bool(),
            Some(false)
        );
        assert_eq!(
            parsed["preferences"]["navigation_ui_show_image_counter"].as_bool(),
            Some(false)
        );
        assert_eq!(
            parsed["preferences"]["main_view_background_opacity"].as_float(),
            Some(0.63)
        );
        assert_eq!(
            parsed["preferences"]["title_bar_color_mode"].as_str(),
            Some("main_view")
        );
        assert_eq!(
            parsed["light"]["widgets"]["switch_style"].as_str(),
            Some("japanese")
        );
        assert_eq!(
            parsed["dark"]["widgets"]["switch_style"].as_str(),
            Some("japanese")
        );
        assert_eq!(
            parsed["light"]["geometry"]["corner_radii"]["subtle"].as_integer(),
            Some(7)
        );
        assert_eq!(
            parsed["light"]["geometry"]["corner_radii"]["rounded"].as_integer(),
            Some(18)
        );
        assert_eq!(
            parsed["dark"]["geometry"]["corner_radii"]["subtle"].as_integer(),
            Some(7)
        );
        assert_eq!(
            parsed["dark"]["geometry"]["corner_radii"]["rounded"].as_integer(),
            Some(18)
        );
        let saved_preferences = validated.feature_preferences();
        assert_eq!(
            saved_preferences.title_bar_color_mode.as_deref(),
            Some("main_view")
        );

        let mut blur_only_settings = AppSettings::default();
        blur_only_settings.os_background_blur_preference_configured = true;
        blur_only_settings.os_background_blur = true;
        let blur_only_source =
            build_theme_source_with_settings(&definition, &source, &blur_only_settings)
                .expect("OS/DE blur preference should be written");
        let blur_only_definition = ThemeRegistry::validate_source(&blur_only_source, None)
            .expect("OS/DE blur preference should be valid");
        assert!(
            blur_only_definition
                .capabilities
                .features
                .contains("window_transparency")
        );
    }

    #[test]
    fn saving_corner_radius_overrides_upgrades_legacy_theme_before_writing_v2_keys() {
        let source = r##"[theme]
id = "legacy-corners"
name = "Legacy Corners"
version = "1.0.0"
schema_version = 1

[light.colors]
window = "#FFFFFF"
panel = "#F0F0F0"
surface = "#FFFFFF"
text = "#111111"
accent = "#00857B"
"##;
        let definition = ThemeRegistry::validate_source(&source, None)
            .expect("minimal legacy theme should validate before modification");
        let mut settings = AppSettings::default();
        settings.theme_corner_radius_subtle_override = Some(7);
        settings.theme_corner_radius_rounded_override = Some(18);

        let updated = build_theme_source_with_settings(&definition, source, &settings)
            .expect("saving corner-radius overrides should upgrade the legacy theme");
        let validated = ThemeRegistry::validate_source(&updated, None)
            .expect("upgraded theme with corner radii should pass runtime validation");
        assert_eq!(validated.metadata.schema_version, 2);

        let parsed: toml::Value = toml::from_str(&updated).expect("updated TOML should parse");
        assert_eq!(
            parsed["light"]["geometry"]["corner_radii"]["square"].as_integer(),
            Some(0)
        );
        assert_eq!(
            parsed["light"]["geometry"]["corner_radii"]["subtle"].as_integer(),
            Some(7)
        );
        assert_eq!(
            parsed["light"]["geometry"]["corner_radii"]["rounded"].as_integer(),
            Some(18)
        );
    }

    #[test]
    fn color_parser_accepts_rgb_and_rgba() {
        assert_eq!(
            parse_theme_color("#112233"),
            Some(egui::Color32::from_rgb(0x11, 0x22, 0x33))
        );
        assert_eq!(
            parse_theme_color("#11223344"),
            Some(egui::Color32::from_rgba_unmultiplied(
                0x11, 0x22, 0x33, 0x44
            ))
        );
        assert!(parse_theme_color("#12345").is_none());
    }

    #[test]
    fn export_writes_the_working_copy_and_refuses_existing_destinations() {
        let source = new_theme_template();
        let definition =
            ThemeRegistry::validate_source(&source, None).expect("new template should validate");
        let parent = unique_temp_dir();
        let destination = parent.join(&definition.metadata.id);

        write_working_copy_bundle(&destination, &definition, &source)
            .expect("working copy should export");
        assert_eq!(
            fs::read_to_string(destination.join("theme.toml")).expect("exported TOML"),
            source
        );

        let error = write_working_copy_bundle(&destination, &definition, &source)
            .expect_err("existing directory must not be overwritten");
        assert!(error.contains("cannot create new export directory"));
        assert_eq!(
            fs::read_to_string(destination.join("theme.toml")).expect("original export remains"),
            source
        );

        let _ = fs::remove_dir_all(parent);
    }

    #[test]
    fn export_rejects_traversal_asset_paths() {
        assert!(validate_relative_path(Path::new("../outside.png")).is_err());
        assert!(validate_relative_path(Path::new("nested/../../outside.png")).is_err());
    }

    #[test]
    fn structured_value_edit_preserves_comments_and_updates_only_the_requested_field() {
        let source = "[theme]\nid = \"test\"\nname = \"Test\"\nversion = \"1.0.0\"\nschema_version = 2 # keep this note\n\n[light.geometry.corner_radii]\nsquare = 0\nsubtle = 4 # subtle radius\nrounded = 10\n";
        let updated = set_theme_editor_value(
            source,
            "light.geometry.corner_radii",
            "subtle",
            ThemeEditorValue::Integer(6),
        )
        .expect("structured field update should succeed");
        assert!(updated.contains("schema_version = 2 # keep this note"));
        assert!(updated.contains("subtle = 6 # subtle radius"));
        let parsed: toml::Value =
            toml::from_str(&updated).expect("updated source remains valid TOML");
        assert_eq!(
            parsed["light"]["geometry"]["corner_radii"]["subtle"].as_integer(),
            Some(6)
        );
    }

    #[test]
    fn legacy_upgrade_adds_required_v2_geometry_and_menu_defaults() {
        let source = r##"[theme]
id = "legacy"
name = "Legacy"
version = "1.0.0"
schema_version = 1

[light.colors]
window = "#ffffff"
panel = "#eeeeee"
surface = "#ffffff"
text = "#202020"
accent = "#00857b"

[dark.colors]
window = "#202124"
panel = "#292a2d"
surface = "#303134"
text = "#f1f3f4"
accent = "#71cfc3"
"##;
        let upgraded = upgrade_legacy_theme_to_v2(source).expect("legacy theme should upgrade");
        let definition = ThemeRegistry::validate_source(&upgraded, None)
            .expect("upgraded theme should pass the runtime schema");
        assert_eq!(definition.metadata.schema_version, 2);
        let parsed: toml::Value = toml::from_str(&upgraded).expect("upgraded TOML parses");
        assert_eq!(
            parsed["light"]["geometry"]["corner_radii"]["rounded"].as_integer(),
            Some(10)
        );
        assert_eq!(
            parsed["dark"]["menus"]["icon_action_size"].as_float(),
            Some(34.0)
        );
    }
}
