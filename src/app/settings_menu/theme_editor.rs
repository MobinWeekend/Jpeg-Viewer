//! Optional TOML working-copy editor for external JPEG Viewer themes.
//!
//! The editor is intentionally source-oriented: the complete v1 schema remains
//! editable without maintaining a second GUI schema. Validation and preview use
//! the same loader/model path as installed themes. Export always creates a new
//! directory and never overwrites an installed theme.

use std::collections::BTreeMap;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Write};
use std::path::{Component, Path, PathBuf};
use std::sync::Arc;

use eframe::egui;

use crate::app::theme_editor::{MAX_THEME_EDITOR_SOURCE_BYTES, ThemeEditorState};
use crate::app::types::ViewerApp;
use crate::ui_theme::external::{
    ResolvedThemeAsset, ResolvedThemeVariant, ThemeDefinition, ThemeMode, ThemeOrigin,
    ThemeRegistry,
};

const MAX_THEME_BUNDLE_FILES: usize = 1024;
const MAX_THEME_BUNDLE_BYTES: u64 = 64 * 1024 * 1024;

pub(crate) fn render(app: &mut ViewerApp, ui: &mut egui::Ui) {
    egui::CollapsingHeader::new("Optional theme editor")
        .id_salt("optional_external_theme_editor")
        .default_open(false)
        .show(ui, |ui| {
            ui.label(
                egui::RichText::new(
                    "Edit a private TOML working copy. Installed themes are never edited in place. Validate the file to preview both appearance variants, then export it as a new theme folder.",
                )
                .small()
                .weak(),
            );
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
                if ui
                    .add_enabled(
                        can_export,
                        crate::app::ui::AppButton::new("Export working copy…"),
                    )
                    .on_hover_text("Create a new theme folder; existing folders are never overwritten")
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
            (source, root, path.display().to_string())
        }
        ThemeOrigin::Embedded(name) => {
            let Some(source) = crate::ui_theme::external::embedded_theme_source(&id) else {
                app.theme_selection_error =
                    Some(format!("Embedded source for '{name}' is unavailable."));
                return;
            };
            (source.to_owned(), None, format!("bundled theme '{id}'"))
        }
    };

    match app
        .theme_editor
        .set_working_copy(loaded.0, loaded.1, loaded.2)
    {
        Ok(()) => {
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
                    ui.painter()
                        .rect_filled(rect, egui::CornerRadius::same(3), color);
                    ui.painter().rect_stroke(
                        rect,
                        egui::CornerRadius::same(3),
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
        ui.painter()
            .rect_filled(rect, egui::CornerRadius::same(5), background);
        ui.painter().rect_stroke(
            rect,
            egui::CornerRadius::same(5),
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
    r##"# JPEG Viewer theme v1
# Edit this working copy, validate it, then export it as a new theme folder.

[theme]
id = "my-theme"
name = "My Theme"
author = ""
version = "1.0.0"
schema_version = 1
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

[dark.colors]
window = "#202124"
panel = "#292A2D"
surface = "#303134"
text = "#F1F3F4"
accent = "#71CFC3"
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
}
