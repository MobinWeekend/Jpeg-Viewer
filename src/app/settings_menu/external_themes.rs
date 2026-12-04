//! Settings controls and safe import/export helpers for external themes.

use std::collections::BTreeSet;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Write};
use std::path::{Component, Path, PathBuf};

use eframe::egui;

use crate::app::types::ViewerApp;
use crate::ui_theme::external::{ThemeDefinition, ThemeMode, ThemeOrigin};

const MAX_THEME_BUNDLE_FILES: usize = 1024;
const MAX_THEME_BUNDLE_BYTES: u64 = 64 * 1024 * 1024;
const DELETE_THEME_CONFIRMATION_ID: &str = "jpeg_viewer_delete_user_theme_confirmation";
const DELETE_THEME_SELECTION_ID: &str = "jpeg_viewer_delete_user_theme_selection";

pub(crate) fn render(app: &mut ViewerApp, ui: &mut egui::Ui, ctx: &egui::Context) {
    crate::app::settings_menu::section(
        ui,
        "external_themes",
        crate::app::ui::SvgIcon::Palette,
        "External themes",
        true,
        |ui| {
            ui.add_space(4.0);
            ui.label(
                egui::RichText::new(
                    "Choose installed theme files independently from the application layout profile.",
                )
                .small()
                .weak(),
            );

            let settings = app.settings_manager.get().clone();
            let mut changed = false;
            let mut separate = settings.external_theme_use_separate_modes;
            if ui
                .checkbox(&mut separate, "Use different themes for Light and Dark")
                .on_hover_text("When disabled, one theme must provide both appearance variants.")
                .changed()
            {
                let active_shared = app
                    .theme_registry
                    .active_selection()
                    .map(|selection| selection.active.theme_id.clone())
                    .filter(|id| {
                        app.theme_registry.get(id).is_some_and(|definition| {
                            definition.supports(ThemeMode::Light)
                                && definition.supports(ThemeMode::Dark)
                        })
                    })
                    .unwrap_or_else(|| look_profile_theme_id(&settings.look_preference).to_owned());
                let _ = app.settings_manager.update(|current| {
                    if separate && !current.external_theme_use_separate_modes {
                        current.external_theme_light_id = current.external_theme_id.clone();
                        current.external_theme_dark_id = current.external_theme_id.clone();
                    } else if !separate && current.external_theme_use_separate_modes {
                        current.external_theme_id = active_shared.clone();
                    }
                    current.external_theme_use_separate_modes = separate;
                });
                changed = true;
            }

            let settings = app.settings_manager.get().clone();
            if settings.external_theme_use_separate_modes {
                let mut light_id = settings.external_theme_light_id.clone();
                let mut dark_id = settings.external_theme_dark_id.clone();
                render_theme_combo(
                    ui,
                    "Light theme",
                    "external_theme_light",
                    &mut light_id,
                    Some(ThemeMode::Light),
                    &app.theme_registry,
                );
                render_theme_combo(
                    ui,
                    "Dark theme",
                    "external_theme_dark",
                    &mut dark_id,
                    Some(ThemeMode::Dark),
                    &app.theme_registry,
                );
                if light_id != settings.external_theme_light_id
                    || dark_id != settings.external_theme_dark_id
                {
                    let _ = app.settings_manager.update(|current| {
                        current.external_theme_light_id = light_id;
                        current.external_theme_dark_id = dark_id;
                    });
                    changed = true;
                }
            } else {
                let mut theme_id = settings.external_theme_id.clone();
                render_theme_combo(
                    ui,
                    "Theme for both modes",
                    "external_theme_both",
                    &mut theme_id,
                    None,
                    &app.theme_registry,
                );
                if theme_id != settings.external_theme_id {
                    let _ = app.settings_manager.update(|current| {
                        current.external_theme_id = theme_id;
                    });
                    changed = true;
                }
            }

            if changed {
                app.theme_management_status = None;
                let settings = app.settings_manager.get().clone();
                app.apply_external_theme_from_settings(ctx, &settings);
            }

            ui.add_space(6.0);
            ui.separator();
            render_active_theme_information(app, ui, ctx);
            super::theme_editor::render_user_theme_changes(app, ui, ctx);
            render_delete_user_theme_control(app, ui, ctx);

            ui.add_space(6.0);
            ui.separator();
            ui.label(egui::RichText::new("Theme files").strong());
            ui.horizontal_wrapped(|ui| {
                if ui
                    .add(crate::app::ui::AppButton::new("Import theme…"))
                    .on_hover_text("Copy a validated theme.toml and its referenced assets into your user theme directory")
                    .clicked()
                {
                    import_theme(app, ctx);
                }

                let can_reload = active_theme_ids(app)
                    .iter()
                    .any(|id| app.theme_registry.get(id).is_some_and(|definition| matches!(&definition.origin, ThemeOrigin::File(_))));
                if ui
                    .add(crate::app::ui::AppButton::new("Reload selected").enabled(can_reload))
                    .on_hover_text("Reload selected user themes from their original files")
                    .clicked()
                {
                    reload_selected_themes(app, ctx);
                }

                if ui
                    .add(crate::app::ui::AppButton::new("Export selected…"))
                    .on_hover_text("Copy the selected theme definitions and referenced assets to a folder")
                    .clicked()
                {
                    export_selected_themes(app);
                }
            });

            render_delete_theme_confirmation(app, ctx);

            let mut auto_reload = settings.auto_reload_external_themes;
            if ui
                .checkbox(&mut auto_reload, "Automatically reload selected theme files")
                .on_hover_text(
                    "Use native filesystem notifications to reload selected external theme files after they are saved. Bundled themes are already embedded and are not watched.",
                )
                .changed()
            {
                let _ = app.settings_manager.update(|current| {
                    current.auto_reload_external_themes = auto_reload;
                });
                app.refresh_theme_auto_reload_watchers(ctx);
            }
            if let Some(status) = &app.theme_auto_reload_status {
                ui.label(egui::RichText::new(status).small().weak());
            } else if auto_reload {
                let watched = app.theme_auto_reload.watched_count();
                ui.label(
                    egui::RichText::new(if watched == 0 {
                        "Automatic reload is enabled; the selected themes are bundled or no external theme file is active.".to_owned()
                    } else {
                        format!("Automatic reload is watching {watched} selected theme file(s).")
                    })
                    .small()
                    .weak(),
                );
            }

            ui.horizontal_wrapped(|ui| {
                if ui
                    .add(crate::app::ui::AppButton::new("Open user theme folder"))
                    .clicked()
                {
                    open_user_theme_folder(app);
                }
                if ui
                    .add(crate::app::ui::AppButton::new("Restore theme defaults"))
                    .on_hover_text("Follow the legacy Look profile again; does not change Light/Dark/System mode")
                    .clicked()
                {
                    let _ = app.settings_manager.update(|settings| {
                        settings.external_theme_id = "auto".to_owned();
                        settings.external_theme_light_id = "auto".to_owned();
                        settings.external_theme_dark_id = "auto".to_owned();
                        settings.external_theme_use_separate_modes = false;
                    });
                    let settings = app.settings_manager.get().clone();
                    app.apply_external_theme_from_settings(ctx, &settings);
                    app.theme_management_status = if app.theme_selection_error.is_none() {
                        Some("Theme selection now follows the current Look profile.".to_owned())
                    } else {
                        None
                    };
                }
            });

            if let Some(status) = &app.theme_management_status {
                ui.add_space(4.0);
                ui.label(egui::RichText::new(status).small().weak());
            }
            if let Some(error) = &app.theme_selection_error {
                ui.add_space(4.0);
                ui.colored_label(ui.visuals().error_fg_color, error);
            }

            ui.add_space(5.0);
            ui.separator();
            super::theme_editor::render(app, ui, ctx);

            let diagnostics = app.theme_registry.diagnostics();
            if !diagnostics.is_empty() {
                ui.add_space(4.0);
                egui::CollapsingHeader::new(format!(
                    "Theme discovery warnings ({})",
                    diagnostics.len()
                ))
                .id_salt("theme_discovery_warnings")
                .show(ui, |ui| {
                    for diagnostic in diagnostics {
                        ui.label(
                            egui::RichText::new(format!(
                                "{}: {}",
                                diagnostic.source, diagnostic.message
                            ))
                            .small()
                            .weak(),
                        );
                    }
                });
            }
        },
    );
}

fn look_profile_theme_id(look_preference: &str) -> &'static str {
    match crate::ui_theme::resolve_look_profile(look_preference) {
        "cosmic" => "cosmic",
        "gnome" => "gnome",
        "win98" => "win98",
        _ => "jpeg-viewer",
    }
}

fn render_theme_combo(
    ui: &mut egui::Ui,
    label: &str,
    id_salt: &'static str,
    selected: &mut String,
    required_mode: Option<ThemeMode>,
    registry: &crate::ui_theme::external::ThemeRegistry,
) {
    ui.horizontal(|ui| {
        ui.label(egui::RichText::new(label).strong());
        egui::ComboBox::from_id_salt(id_salt)
            .selected_text(theme_label(selected, registry))
            .width((ui.available_width() - 8.0).max(170.0))
            .show_ui(ui, |ui| {
                ui.selectable_value(selected, "auto".to_owned(), "Follow Look profile");
                for (id, definition) in registry.iter() {
                    let supported = match required_mode {
                        Some(mode) => definition.supports(mode),
                        None => {
                            definition.supports(ThemeMode::Light)
                                && definition.supports(ThemeMode::Dark)
                        }
                    };
                    if supported {
                        ui.selectable_value(
                            selected,
                            id.to_owned(),
                            format!("{} · {}", definition.metadata.name, id),
                        );
                    }
                }
            });
    });
}

fn theme_label(selected: &str, registry: &crate::ui_theme::external::ThemeRegistry) -> String {
    if selected == "auto" {
        "Follow Look profile".to_owned()
    } else {
        registry
            .get(selected)
            .map(|definition| format!("{} · {}", definition.metadata.name, selected))
            .unwrap_or_else(|| format!("Unavailable theme · {selected}"))
    }
}

fn active_theme_ids(app: &ViewerApp) -> Vec<String> {
    let Some(selection) = app.theme_registry.active_selection() else {
        return Vec::new();
    };
    let mut ids = BTreeSet::new();
    ids.insert(selection.light_theme_id.clone());
    ids.insert(selection.dark_theme_id.clone());
    ids.into_iter().collect()
}

fn render_active_theme_information(app: &ViewerApp, ui: &mut egui::Ui, ctx: &egui::Context) {
    let Some(selection) = app.theme_registry.active_selection() else {
        ui.label("No external theme is active.");
        return;
    };

    let dark = ctx.global_style().visuals.dark_mode;
    let mode_label = if dark { "Dark" } else { "Light" };
    let active = if dark {
        &selection.dark_theme_id
    } else {
        &selection.light_theme_id
    };
    let inactive = if dark {
        &selection.light_theme_id
    } else {
        &selection.dark_theme_id
    };

    ui.label(egui::RichText::new(format!("Active {mode_label} theme")).strong());
    if let Some(definition) = app.theme_registry.get(active) {
        let modified = super::theme_editor::active_user_theme_is_modified(app);
        let active_name = if modified {
            format!("{} (modified)", definition.metadata.name)
        } else {
            definition.metadata.name.clone()
        };
        ui.label(egui::RichText::new(active_name).size(16.0).strong());
        ui.label(
            egui::RichText::new(format!(
                "{} · v{}",
                definition.metadata.id, definition.metadata.version
            ))
            .small()
            .weak(),
        );
        if let Some(author) = &definition.metadata.author {
            ui.label(egui::RichText::new(format!("By {author}")).small().weak());
        }
        if let Some(description) = &definition.metadata.description {
            ui.label(egui::RichText::new(description).small());
        }
        if let Some(license) = &definition.metadata.license {
            ui.label(
                egui::RichText::new(format!("License: {license}"))
                    .small()
                    .weak(),
            );
        }
        render_theme_preview_image(ui, ctx);
        render_palette_preview(ui, ctx);
    } else {
        ui.label(format!(
            "Selected theme '{active}' is unavailable; the fallback remains active."
        ));
    }

    let inactive_label = app
        .theme_registry
        .get(inactive)
        .map(|definition| format!("{} · {}", definition.metadata.name, inactive))
        .unwrap_or_else(|| inactive.clone());
    ui.label(
        egui::RichText::new(format!("Other appearance: {inactive_label}"))
            .small()
            .weak(),
    );
}

fn render_theme_preview_image(ui: &mut egui::Ui, ctx: &egui::Context) {
    let Some(texture) = crate::ui_theme::active_theme_preview_texture(ctx) else {
        return;
    };
    let source_size = texture.resolution_vec2();
    if source_size.x <= 0.0 || source_size.y <= 0.0 {
        return;
    }
    const PREVIEW_MAX_WIDTH: f32 = 320.0;
    const PREVIEW_MAX_HEIGHT: f32 = 150.0;
    let scale = (PREVIEW_MAX_WIDTH / source_size.x)
        .min(PREVIEW_MAX_HEIGHT / source_size.y)
        .min(1.0);
    let display_size = source_size * scale;
    ui.add_space(6.0);
    ui.label(egui::RichText::new("Theme preview").small().weak());
    ui.add(egui::Image::from_texture((texture.id(), display_size)).fit_to_exact_size(display_size));
}

fn render_palette_preview(ui: &mut egui::Ui, ctx: &egui::Context) {
    let Some(tokens) = crate::ui_theme::active_theme_paint_tokens(ctx) else {
        return;
    };
    ui.add_space(6.0);
    ui.horizontal(|ui| {
        for (label, color) in [
            ("Window", tokens.palette_window),
            ("Panel", tokens.palette_panel),
            ("Surface", tokens.palette_surface_alt),
            ("Accent", tokens.palette_accent),
        ] {
            ui.vertical(|ui| {
                let (rect, _) =
                    ui.allocate_exact_size(egui::vec2(48.0, 24.0), egui::Sense::hover());
                ui.painter()
                    .rect_filled(rect, tokens.widget_corner_radius, color);
                ui.painter().rect_stroke(
                    rect,
                    tokens.widget_corner_radius,
                    egui::Stroke::new(1.0, tokens.palette_border),
                    egui::StrokeKind::Inside,
                );
                ui.label(egui::RichText::new(label).small().weak());
            });
        }
    });
}

fn import_theme(app: &mut ViewerApp, ctx: &egui::Context) {
    app.theme_selection_error = None;
    app.theme_management_status = None;
    let Some(source_file) = rfd::FileDialog::new()
        .add_filter("JPEG Viewer theme", &["toml"])
        .pick_file()
    else {
        return;
    };
    if source_file.file_name().and_then(|name| name.to_str()) != Some("theme.toml") {
        app.theme_selection_error = Some("Choose a theme definition named theme.toml.".to_owned());
        return;
    }

    let mut validator = crate::ui_theme::external::ThemeRegistry::default();
    let definition = match validator.load_file(&source_file) {
        Ok(definition) => definition,
        Err(error) => {
            app.theme_selection_error = Some(format!("Theme import failed: {error}"));
            return;
        }
    };
    let id = definition.metadata.id.clone();
    if app.theme_registry.get(&id).is_some() {
        app.theme_selection_error = Some(format!(
            "Theme ID '{id}' is already installed. Use Reload selected to refresh it."
        ));
        return;
    }

    let Some(source_root) = source_file.parent() else {
        app.theme_selection_error =
            Some("The selected theme file has no parent directory.".to_owned());
        return;
    };
    let destination_root = user_theme_directory();
    let destination = destination_root.join(&id);
    match path_entry_exists(&destination) {
        Ok(true) => {
            app.theme_selection_error = Some(format!(
                "The destination for theme '{id}' already exists: {}",
                destination.display()
            ));
            return;
        }
        Ok(false) => {}
        Err(error) => {
            app.theme_selection_error =
                Some(format!("Could not inspect import destination: {error}"));
            return;
        }
    }

    if let Err(error) = copy_theme_bundle(source_root, &destination, &definition) {
        app.theme_selection_error = Some(format!("Theme import failed: {error}"));
        return;
    }

    let imported_file = destination.join("theme.toml");
    let imported = match app.theme_registry.load_file(&imported_file) {
        Ok(definition) => definition,
        Err(error) => {
            let _ = fs::remove_dir_all(&destination);
            app.theme_selection_error = Some(format!(
                "Theme could not be registered after import: {error}"
            ));
            return;
        }
    };

    let _ = app.settings_manager.update(|settings| {
        if imported.supports(ThemeMode::Light) && imported.supports(ThemeMode::Dark) {
            settings.external_theme_use_separate_modes = false;
            settings.external_theme_id = id.clone();
        } else {
            settings.external_theme_use_separate_modes = true;
            if imported.supports(ThemeMode::Light) {
                settings.external_theme_light_id = id.clone();
            }
            if imported.supports(ThemeMode::Dark) {
                settings.external_theme_dark_id = id.clone();
            }
        }
    });
    let settings = app.settings_manager.get().clone();
    app.apply_external_theme_from_settings(ctx, &settings);
    app.theme_management_status = Some(format!(
        "Imported theme '{id}' into the user theme directory."
    ));
}

fn reload_selected_themes(app: &mut ViewerApp, ctx: &egui::Context) {
    app.theme_selection_error = None;
    app.theme_management_status = None;
    let ids = active_theme_ids(app);
    let mut reloaded = 0usize;
    let mut errors = Vec::new();
    for id in ids {
        let path = app
            .theme_registry
            .get(&id)
            .and_then(|definition| match &definition.origin {
                ThemeOrigin::File(path) => Some(path.clone()),
                ThemeOrigin::Embedded(_) => None,
            });
        if let Some(path) = path {
            match app.reload_theme_file(ctx, &path) {
                Ok(_) => reloaded += 1,
                Err(error) => errors.push(error),
            }
        }
    }

    app.theme_selection_error = if errors.is_empty() {
        None
    } else {
        Some(errors.join("; "))
    };
    app.theme_management_status = Some(if reloaded == 0 && errors.is_empty() {
        "The selected themes are bundled and do not need reloading.".to_owned()
    } else {
        format!("Reloaded {reloaded} selected theme file(s).")
    });
    if !errors.is_empty() && reloaded == 0 {
        app.theme_management_status = None;
    }
}

fn export_selected_themes(app: &mut ViewerApp) {
    let Some(destination_root) = rfd::FileDialog::new().pick_folder() else {
        return;
    };
    app.theme_selection_error = None;
    app.theme_management_status = None;
    let ids = active_theme_ids(app);
    if ids.is_empty() {
        app.theme_selection_error = Some("There is no active theme to export.".to_owned());
        return;
    }

    let mut exported = 0usize;
    let mut errors = Vec::new();
    for id in ids {
        let Some(definition) = app.theme_registry.get(&id).cloned() else {
            errors.push(format!("Theme '{id}' is no longer registered."));
            continue;
        };
        let destination = destination_root.join(&id);
        match path_entry_exists(&destination) {
            Ok(true) => {
                errors.push(format!(
                    "{} already exists; it was not overwritten.",
                    destination.display()
                ));
                continue;
            }
            Ok(false) => {}
            Err(error) => {
                errors.push(format!(
                    "Could not inspect export destination for '{id}': {error}"
                ));
                continue;
            }
        }
        let result = match &definition.origin {
            ThemeOrigin::File(path) => path
                .parent()
                .ok_or_else(|| "theme file has no parent directory".to_owned())
                .and_then(|root| copy_theme_bundle(root, &destination, &definition)),
            ThemeOrigin::Embedded(_) => write_embedded_theme_bundle(&destination, &definition),
        };
        match result {
            Ok(()) => exported += 1,
            Err(error) => errors.push(format!("Could not export '{id}': {error}")),
        }
    }

    app.theme_selection_error = if errors.is_empty() {
        None
    } else {
        Some(errors.join("; "))
    };
    app.theme_management_status = if exported > 0 {
        Some(format!("Exported {exported} theme folder(s)."))
    } else {
        None
    };
}

fn open_user_theme_folder(app: &mut ViewerApp) {
    app.theme_selection_error = None;
    app.theme_management_status = None;
    let folder = user_theme_directory();
    if let Err(error) = fs::create_dir_all(&folder) {
        app.theme_selection_error = Some(format!("Could not create theme directory: {error}"));
        return;
    }
    if let Err(error) = open::that(&folder) {
        app.theme_selection_error = Some(format!("Could not open {}: {error}", folder.display()));
        app.theme_management_status = None;
    } else {
        app.theme_selection_error = None;
        app.theme_management_status = Some("Opened the user theme directory.".to_owned());
    }
}

pub(super) fn user_theme_directory() -> PathBuf {
    let root = dirs::data_local_dir()
        .or_else(dirs::config_dir)
        .or_else(dirs::home_dir)
        .unwrap_or_else(|| std::env::current_dir().unwrap_or_else(|_| PathBuf::from(".")));
    root.join("JPEG Viewer").join("themes")
}

pub(super) fn is_user_theme_file(path: &Path) -> bool {
    let Ok(root) = fs::canonicalize(user_theme_directory()) else {
        return false;
    };
    let Ok(file) = fs::canonicalize(path) else {
        return false;
    };
    file.file_name().and_then(|name| name.to_str()) == Some("theme.toml")
        && file
            .parent()
            .and_then(Path::parent)
            .is_some_and(|parent| parent == root.as_path())
}

fn active_theme_id(app: &ViewerApp) -> Option<String> {
    app.theme_registry
        .active_selection()
        .map(|selection| selection.active.theme_id.clone())
}

fn render_delete_user_theme_control(
    app: &mut ViewerApp,
    ui: &mut egui::Ui,
    ctx: &egui::Context,
) {
    let user_themes: Vec<(String, String, PathBuf)> = app
        .theme_registry
        .iter()
        .filter_map(|(id, definition)| match &definition.origin {
            ThemeOrigin::File(path) if is_user_theme_file(path) => Some((
                id.to_owned(),
                definition.metadata.name.clone(),
                path.clone(),
            )),
            _ => None,
        })
        .collect();
    if user_themes.is_empty() {
        return;
    }

    let selection_id = egui::Id::unique(DELETE_THEME_SELECTION_ID);
    let stored_selection = ctx.data(|data| data.get_temp::<String>(selection_id));
    let active_id = active_theme_id(app);
    let mut selected_id = stored_selection
        .filter(|id| user_themes.iter().any(|(candidate, _, _)| candidate == id))
        .or_else(|| {
            active_id.filter(|id| {
                user_themes
                    .iter()
                    .any(|(candidate, _, _)| candidate == id)
            })
        })
        .unwrap_or_else(|| user_themes[0].0.clone());

    ui.horizontal_wrapped(|ui| {
        ui.label(egui::RichText::new("User theme").strong());
        egui::ComboBox::from_id_salt("delete_user_theme_selection")
            .selected_text(
                user_themes
                    .iter()
                    .find(|(id, _, _)| id == &selected_id)
                    .map(|(_, name, _)| name.as_str())
                    .unwrap_or("Select theme"),
            )
            .show_ui(ui, |ui| {
                for (id, name, _) in &user_themes {
                    ui.selectable_value(&mut selected_id, id.clone(), format!("{name} ({id})"));
                }
            });
        if ui
            .add(crate::app::ui::AppButton::new("Delete user theme…"))
            .on_hover_text("Remove the selected user-created theme folder and its assets. Bundled and system themes cannot be deleted here.")
            .clicked()
        {
            ctx.data_mut(|data| {
                data.insert_temp(
                    egui::Id::unique(DELETE_THEME_CONFIRMATION_ID),
                    selected_id.clone(),
                );
            });
        }
    });
    ctx.data_mut(|data| data.insert_temp(selection_id, selected_id));

    ui.label(
        egui::RichText::new(format!(
            "Only themes stored in your per-user theme folder are listed here ({} installed).",
            user_themes.len()
        ))
        .small()
        .weak(),
    );
}

fn render_delete_theme_confirmation(app: &mut ViewerApp, ctx: &egui::Context) {
    let confirmation_id = egui::Id::unique(DELETE_THEME_CONFIRMATION_ID);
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
    egui::Window::new("Delete user theme?")
        .id(egui::Id::unique("jpeg_viewer_delete_user_theme_dialog"))
        .collapsible(false)
        .resizable(false)
        .show(ctx, |ui| {
            ui.label(format!("Delete '{name}' and its theme assets from the user theme folder?"));
            ui.label(
                egui::RichText::new("This cannot be undone. Any Light/Dark selection using this theme will fall back to the Look profile.")
                    .small()
                    .weak(),
            );
            ui.horizontal(|ui| {
                if ui.button("Delete theme").clicked() {
                    confirm = true;
                }
                if ui.button("Cancel").clicked() {
                    cancel = true;
                }
            });
        });

    if confirm {
        ctx.data_mut(|data| data.remove_temp::<String>(confirmation_id));
        delete_user_theme(app, ctx, &id);
    } else if cancel {
        ctx.data_mut(|data| data.remove_temp::<String>(confirmation_id));
    }
}

fn delete_user_theme(app: &mut ViewerApp, ctx: &egui::Context, id: &str) {
    let Some(path) = app.theme_registry.get(id).and_then(|definition| {
        match &definition.origin {
            ThemeOrigin::File(path) if is_user_theme_file(path) => Some(path.clone()),
            _ => None,
        }
    }) else {
        app.theme_selection_error = Some("Only themes in the user theme directory can be deleted here.".to_owned());
        return;
    };
    let Some(theme_directory) = path.parent() else {
        app.theme_selection_error = Some("The theme file has no parent directory.".to_owned());
        return;
    };
    if let Err(error) = fs::remove_dir_all(theme_directory) {
        app.theme_selection_error = Some(format!("Could not delete user theme '{id}': {error}"));
        return;
    }
    if let Err(error) = app.theme_registry.remove_file_theme(id) {
        app.theme_selection_error = Some(format!("The theme files were deleted, but the cached theme could not be removed: {error}"));
        return;
    }

    if app.theme_editor.target_file.as_deref() == Some(path.as_path()) {
        app.theme_editor.clear();
    }
    let _ = app.settings_manager.update(|settings| {
        if settings.external_theme_use_separate_modes {
            if settings.external_theme_light_id == id {
                settings.external_theme_light_id = "auto".to_owned();
            }
            if settings.external_theme_dark_id == id {
                settings.external_theme_dark_id = "auto".to_owned();
            }
        } else if settings.external_theme_id == id {
            settings.external_theme_id = "auto".to_owned();
        }
    });
    let settings = app.settings_manager.get().clone();
    app.apply_external_theme_from_settings(ctx, &settings);
    app.theme_selection_error = None;
    app.theme_management_status = Some(format!(
        "Deleted user theme '{id}'. Any appearance mode that used it now follows the Look profile."
    ));
    ctx.request_repaint();
}

fn path_entry_exists(path: &Path) -> Result<bool, String> {
    match fs::symlink_metadata(path) {
        Ok(_) => Ok(true),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(false),
        Err(error) => Err(error.to_string()),
    }
}

fn copy_theme_bundle(
    source_root: &Path,
    destination_root: &Path,
    definition: &ThemeDefinition,
) -> Result<(), String> {
    let source_root = fs::canonicalize(source_root)
        .map_err(|error| format!("cannot resolve source directory: {error}"))?;

    // create_dir (not create_dir_all) deliberately refuses existing directories
    // and symlinks, including dangling symlinks. We only remove a directory we
    // successfully created ourselves if a later copy fails.
    if let Some(parent) = destination_root.parent() {
        fs::create_dir_all(parent)
            .map_err(|error| format!("cannot create destination parent: {error}"))?;
    }
    fs::create_dir(destination_root)
        .map_err(|error| format!("cannot create new destination directory: {error}"))?;

    let result = (|| {
        let mut paths = BTreeSet::new();
        paths.insert(std::path::PathBuf::from("theme.toml"));
        if let Some(asset) = &definition.assets.preview {
            paths.insert(asset.relative_path.clone());
        }
        for asset in definition.assets.fonts.values() {
            paths.insert(asset.relative_path.clone());
        }
        for asset in definition.assets.icons.values() {
            paths.insert(asset.relative_path.clone());
        }
        for asset in definition.assets.textures.values() {
            paths.insert(asset.relative_path.clone());
        }

        if paths.len() > MAX_THEME_BUNDLE_FILES {
            return Err("theme references too many files".to_owned());
        }

        let mut total_bytes = 0u64;
        for relative in paths {
            validate_relative_path(&relative)?;
            let source = fs::canonicalize(source_root.join(&relative))
                .map_err(|error| format!("cannot resolve '{}': {error}", relative.display()))?;
            if !source.starts_with(&source_root) {
                return Err(format!(
                    "'{}' resolves outside the theme directory",
                    relative.display()
                ));
            }
            let metadata = fs::metadata(&source)
                .map_err(|error| format!("cannot inspect '{}': {error}", relative.display()))?;
            if !metadata.is_file() {
                return Err(format!("'{}' is not a regular file", relative.display()));
            }

            let remaining = MAX_THEME_BUNDLE_BYTES.saturating_sub(total_bytes);
            if metadata.len() > remaining {
                return Err("theme bundle exceeds the 64 MiB import/export limit".to_owned());
            }

            let destination = destination_root.join(&relative);
            if let Some(parent) = destination.parent() {
                fs::create_dir_all(parent)
                    .map_err(|error| format!("cannot create asset directory: {error}"))?;
            }

            // Enforce the aggregate size while copying too. A source may grow
            // after metadata inspection; reading at most remaining + 1 bytes
            // detects that without allowing an unbounded write.
            let source_file = File::open(&source)
                .map_err(|error| format!("cannot open '{}': {error}", relative.display()))?;
            let mut bounded_source = source_file.take(remaining.saturating_add(1));
            let mut destination_file = OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&destination)
                .map_err(|error| format!("cannot create '{}': {error}", relative.display()))?;
            let copied = io::copy(&mut bounded_source, &mut destination_file)
                .map_err(|error| format!("cannot copy '{}': {error}", relative.display()))?;
            if copied > remaining {
                return Err("theme bundle exceeds the 64 MiB import/export limit".to_owned());
            }
            total_bytes = total_bytes.saturating_add(copied);
            destination_file
                .flush()
                .map_err(|error| format!("cannot flush '{}': {error}", relative.display()))?;
        }
        Ok(())
    })();

    if result.is_err() {
        let _ = fs::remove_dir_all(destination_root);
    }
    result
}

fn write_embedded_theme_bundle(
    destination_root: &Path,
    definition: &ThemeDefinition,
) -> Result<(), String> {
    if definition.assets.preview.is_some()
        || !definition.assets.fonts.is_empty()
        || !definition.assets.icons.is_empty()
        || !definition.assets.textures.is_empty()
    {
        return Err("this embedded theme references external assets that are not embedded in the executable".to_owned());
    }

    let source = crate::ui_theme::external::embedded_theme_source(&definition.metadata.id)
        .ok_or_else(|| {
            format!(
                "embedded source for '{}' is unavailable",
                definition.metadata.id
            )
        })?;
    if source.is_empty() || source.len() as u64 > MAX_THEME_BUNDLE_BYTES {
        return Err("embedded theme definition exceeds the export size limit".to_owned());
    }

    if let Some(parent) = destination_root.parent() {
        fs::create_dir_all(parent)
            .map_err(|error| format!("cannot create destination parent: {error}"))?;
    }
    fs::create_dir(destination_root)
        .map_err(|error| format!("cannot create new destination directory: {error}"))?;
    let result = (|| {
        let destination = destination_root.join("theme.toml");
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&destination)
            .map_err(|error| format!("cannot create theme.toml: {error}"))?;
        file.write_all(source.as_bytes())
            .map_err(|error| format!("cannot write theme.toml: {error}"))?;
        file.flush()
            .map_err(|error| format!("cannot flush theme.toml: {error}"))?;
        Ok(())
    })();
    if result.is_err() {
        let _ = fs::remove_dir_all(destination_root);
    }
    result
}

fn validate_relative_path(path: &Path) -> Result<(), String> {
    if path.as_os_str().is_empty() || path.is_absolute() {
        return Err("theme bundle contains an empty or absolute asset path".to_owned());
    }
    for component in path.components() {
        match component {
            Component::Normal(_) => {}
            _ => return Err("theme bundle contains an unsafe asset path".to_owned()),
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui_theme::external::{ThemeRegistry, ThemeSearchRoots};
    use std::time::{SystemTime, UNIX_EPOCH};

    fn unique_temp_dir(label: &str) -> PathBuf {
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("system clock should be after UNIX epoch")
            .as_nanos();
        std::env::temp_dir().join(format!("jpeg-viewer-theme-{label}-{nonce}"))
    }

    #[test]
    fn embedded_theme_export_uses_embedded_source_without_checkout_paths() {
        let registry = ThemeRegistry::discover(&ThemeSearchRoots::new(Vec::<PathBuf>::new())).0;
        let definition = registry.get("win98").expect("embedded Win98 theme");
        let source =
            crate::ui_theme::external::embedded_theme_source("win98").expect("embedded source");
        let root = unique_temp_dir("embedded-export");
        let destination = root.join("win98");

        write_embedded_theme_bundle(&destination, definition)
            .expect("embedded theme should export");
        let exported = fs::read_to_string(destination.join("theme.toml"))
            .expect("exported definition should exist");
        assert_eq!(exported, source);

        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn embedded_theme_export_does_not_overwrite_existing_destinations() {
        let registry = ThemeRegistry::discover(&ThemeSearchRoots::new(Vec::<PathBuf>::new())).0;
        let definition = registry.get("jpeg-viewer").expect("embedded default theme");
        let root = unique_temp_dir("existing-export");
        let destination = root.join("jpeg-viewer");
        fs::create_dir_all(&destination).expect("create existing destination");
        fs::write(destination.join("keep.txt"), "keep").expect("write sentinel");

        assert!(write_embedded_theme_bundle(&destination, definition).is_err());
        assert_eq!(
            fs::read_to_string(destination.join("keep.txt")).unwrap(),
            "keep"
        );

        let _ = fs::remove_dir_all(root);
    }

    #[cfg(unix)]
    #[test]
    fn path_entry_check_detects_dangling_symlinks() {
        use std::os::unix::fs::symlink;

        let root = unique_temp_dir("dangling-symlink");
        fs::create_dir_all(&root).expect("create temp root");
        let link = root.join("destination");
        symlink(root.join("missing-target"), &link).expect("create dangling symlink");
        assert!(path_entry_exists(&link).expect("inspect symlink"));
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn bundle_path_validation_rejects_parent_and_root_components() {
        assert!(validate_relative_path(Path::new("../escape.png")).is_err());
        assert!(validate_relative_path(Path::new("/absolute.png")).is_err());
        assert!(validate_relative_path(Path::new("assets/icon.svg")).is_ok());
    }
}
