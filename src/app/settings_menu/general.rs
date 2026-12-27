//! General settings:
//! - Invert scroll zoom
//! - Texture filter
//! - Startup fullscreen
//! - Sorting method

use crate::app::types::ViewerApp;
use eframe::egui;

pub fn render(app: &mut ViewerApp, ui: &mut egui::Ui, ctx: &egui::Context) {
    ui.vertical(|ui| {
        ui.add_space(4.0);

        crate::app::settings_menu::settings_search_anchor(ui, "general_interface", |ui| {
            crate::app::settings_menu::subsection_heading(
                ui,
                crate::app::ui::SvgIcon::Interface,
                "Interface",
            );
            render_toggle_compactui(app, ui);
        });

        ui.add_space(6.0);
        ui.separator();
        crate::app::settings_menu::settings_search_anchor(ui, "general_input", |ui| {
            crate::app::settings_menu::subsection_heading(
                ui,
                crate::app::ui::SvgIcon::Input,
                "Input",
            );
            render_invert_scroll_zoom(app, ui);
            render_window_mouse_shortcuts(app, ui);
            render_recursive_folder_drop(app, ui);
        });

        ui.add_space(6.0);
        ui.separator();
        crate::app::settings_menu::settings_search_anchor(ui, "general_masonry", |ui| {
            crate::app::settings_menu::subsection_heading(
                ui,
                crate::app::ui::SvgIcon::MasonryFolder,
                "Masonry browsing",
            );
            render_masonry_folder_headers(app, ui);
        });

        ui.add_space(6.0);
        ui.separator();
        crate::app::settings_menu::settings_search_anchor(ui, "general_home", |ui| {
            crate::app::settings_menu::subsection_heading(
                ui,
                crate::app::ui::SvgIcon::HomeStart,
                "Home",
            );
            render_new_tab_recent_options(app, ui);
        });

        ui.add_space(6.0);
        ui.separator();
        crate::app::settings_menu::settings_search_anchor(ui, "general_image_rendering", |ui| {
            crate::app::settings_menu::subsection_heading(
                ui,
                crate::app::ui::SvgIcon::Image,
                "Image rendering",
            );
            render_texture_filter(app, ui, ctx);
        });

        ui.add_space(6.0);
        ui.separator();
        crate::app::settings_menu::settings_search_anchor(ui, "general_file_icons", |ui| {
            crate::app::settings_menu::subsection_heading(
                ui,
                crate::app::ui::SvgIcon::Image,
                "File icons",
            );
            render_file_icons(app, ui);
        });

        ui.add_space(6.0);
        ui.separator();
        crate::app::settings_menu::settings_search_anchor(ui, "general_startup", |ui| {
            crate::app::settings_menu::subsection_heading(
                ui,
                crate::app::ui::SvgIcon::Startup,
                "Startup",
            );
            render_startup_fullscreen(app, ui);
            render_start_centered(app, ui);
            render_session_restore(app, ui);
            render_single_instance(app, ui);
        });
    });
}

/// The file-icon preferences as the platform layer consumes them.
pub(crate) fn file_icon_policy(
    settings: &crate::settings::AppSettings,
) -> crate::platform::file_icons::IconPolicy {
    crate::platform::file_icons::IconPolicy {
        enabled: settings.file_icons_enabled,
        prefer_system: settings.file_icons_prefer_system,
        only_associated: settings.file_icons_only_associated,
    }
}

fn render_file_icons(app: &mut ViewerApp, ui: &mut egui::Ui) {
    let note = |ui: &mut egui::Ui, text: &str| {
        ui.label(egui::RichText::new(text).small().weak());
    };
    if cfg!(target_os = "macos") {
        note(
            ui,
            "macOS takes file icons from the app bundle. JPEG Viewer icons appear only for formats that open with it by default, and cannot be changed here.",
        );
        return;
    }
    if cfg!(target_os = "linux") && std::path::Path::new("/.flatpak-info").exists() {
        note(
            ui,
            "The Flatpak sandbox cannot change the system's file icons.",
        );
        return;
    }

    let settings = app.settings_manager.get();
    let mut enabled = settings.file_icons_enabled;
    let mut prefer_system = settings.file_icons_prefer_system;
    let mut only_associated = settings.file_icons_only_associated;

    let mut changed = crate::ui_theme::switch(ui, &mut enabled, "Use JPEG Viewer file icons");
    if enabled {
        changed |= crate::ui_theme::switch(ui, &mut prefer_system, "Prefer system icons");
        note(
            ui,
            "If the OS or icon theme has its own icon for a format, show that one.",
        );
        if cfg!(windows) {
            note(
                ui,
                "Windows shows JPEG Viewer icons only for formats that open with it by default.",
            );
        } else {
            changed |=
                crate::ui_theme::switch(ui, &mut only_associated, "Only for associated formats");
            note(
                ui,
                "Use JPEG Viewer icons only for formats it is the default app for.",
            );
        }
    }
    // Default apps and icon themes can change outside JPEG Viewer.
    let refresh = ui.button("Refresh file icons").clicked();

    if changed {
        let _ = app.settings_manager.update(|settings| {
            settings.file_icons_enabled = enabled;
            settings.file_icons_prefer_system = prefer_system;
            settings.file_icons_only_associated = only_associated;
        });
    }
    if changed || refresh {
        crate::platform::file_icons::apply_in_background(file_icon_policy(
            app.settings_manager.get(),
        ));
    }
}

fn render_masonry_folder_headers(app: &mut ViewerApp, ui: &mut egui::Ui) {
    let mut show_headers = app.settings_manager.get().masonry_show_folder_headers;
    if crate::ui_theme::switch(ui, &mut show_headers, "Show folder headers") {
        let _ = app.settings_manager.update(|settings| {
            settings.masonry_show_folder_headers = show_headers;
        });
    }
    ui.label(
        egui::RichText::new("When entries come from multiple folders, or Folder Masonry includes subfolders, start each folder group with a heading.")
            .small()
            .weak(),
    );
}

fn render_new_tab_recent_options(app: &mut ViewerApp, ui: &mut egui::Ui) {
    let mut rows = app.settings_manager.get().new_tab_recent_rows.clamp(0, 2);
    ui.horizontal_wrapped(|ui| {
        ui.label("Recently opened");
        egui::ComboBox::from_id_salt("home_recent_rows")
            .selected_text(match rows {
                0 => "Disable",
                1 => "1 row",
                _ => "2 rows",
            })
            .show_ui(ui, |ui| {
                ui.selectable_value(&mut rows, 0, "Disable");
                ui.selectable_value(&mut rows, 1, "1 row");
                ui.selectable_value(&mut rows, 2, "2 rows");
            });
    });
    if rows != app.settings_manager.get().new_tab_recent_rows {
        let _ = app.settings_manager.update(|settings| {
            settings.new_tab_recent_rows = rows;
        });
    }
    ui.label(
        egui::RichText::new(
            "Home keeps up to 8 recently opened folders, saved queues, and archives.",
        )
        .small()
        .weak(),
    );
}

fn render_start_centered(app: &mut ViewerApp, ui: &mut egui::Ui) {
    let mut centered = app.settings_manager.get().start_centered;
    if crate::ui_theme::switch(ui, &mut centered, "Start centered on screen") {
        let _ = app
            .settings_manager
            .update(|settings| settings.start_centered = centered);
    }
}

pub(crate) fn render_thumbnail_workers(app: &mut ViewerApp, ui: &mut egui::Ui) {
    let current = app.settings_manager.get().thumbnail_workers;
    let mut workers = current as u32;
    crate::ui_theme::labeled_slider(ui, "Thumbnail worker multiplier", |ui| {
        ui.add(crate::ui_theme::BorderedSlider::new(
            egui::Slider::new(&mut workers, 1..=8).show_value(true),
        ))
    });
    if workers as usize != current {
        let _ = app
            .settings_manager
            .update(|settings| settings.thumbnail_workers = workers as usize);
    }
    ui.label("Default: 3. Each multiplier adds 3 dimension workers, 2 OS/DE thumbnail workers, and 1 Jpeg-Viewer decoder worker (18 total at the default). Dimensions run first, native thumbnails second, and Jpeg-Viewer decoding last. Idle workers sleep and wake when needed; timed-out or cancelled work is skipped. Restart to apply changes.");
}

// Invert Scroll Zoom
fn render_invert_scroll_zoom(app: &mut ViewerApp, ui: &mut egui::Ui) {
    ui.horizontal_wrapped(|ui| {
        if crate::ui_theme::switch(ui, &mut app.b_ctrl_invert, "Invert scroll zoom") {
            let value = app.b_ctrl_invert;
            let _ = app
                .settings_manager
                .update(|settings| settings.b_ctrl_invert = value);
        }
        ui.label(
            egui::RichText::new(if app.b_ctrl_invert {
                "Ctrl + scroll navigates"
            } else {
                "Ctrl + scroll zooms"
            })
            .small()
            .weak(),
        );
    });
}

fn render_window_mouse_shortcuts(app: &mut ViewerApp, ui: &mut egui::Ui) {
    let mut move_enabled = app
        .settings_manager
        .get()
        .window_move_mouse_shortcut_enabled;
    if crate::ui_theme::switch(ui, &mut move_enabled, "Alt + left-drag moves window") {
        let _ = app.settings_manager.update(|settings| {
            settings.window_move_mouse_shortcut_enabled = move_enabled;
        });
    }

    let mut resize_enabled = app
        .settings_manager
        .get()
        .window_resize_mouse_shortcut_enabled;
    if crate::ui_theme::switch(ui, &mut resize_enabled, "Shift + left-drag resizes window") {
        let _ = app.settings_manager.update(|settings| {
            settings.window_resize_mouse_shortcut_enabled = resize_enabled;
        });
    }
    ui.label(
        egui::RichText::new("Both shortcuts work across the application. Shift-drag resizes toward the nearest window corner.")
            .small()
            .weak(),
    );
}

fn render_toggle_compactui(app: &mut ViewerApp, ui: &mut egui::Ui) {
    ui.horizontal_wrapped(|ui| {
        if crate::ui_theme::switch(ui, &mut app.compactui, "Compact mode") {
            let value = app.compactui;
            let _ = app
                .settings_manager
                .update(|settings| settings.compact_mode = value);
        }
        ui.label(egui::RichText::new("F4").small().weak().monospace());
    });
}

// Texture Filter
fn render_texture_filter(app: &mut ViewerApp, ui: &mut egui::Ui, ctx: &egui::Context) {
    let current_filter = app.settings_manager.get().texture_filter.clone();
    let mut filter = current_filter.clone();
    ui.horizontal(|ui| {
        ui.label("Texture filter");
        egui::ComboBox::from_id_salt("texture_filter")
            .selected_text(texture_filter_label(&filter))
            .show_ui(ui, |ui| {
                ui.selectable_value(&mut filter, "nearest".to_string(), "Nearest (fast)");
                ui.selectable_value(&mut filter, "linear".to_string(), "Linear (smooth)");
                ui.selectable_value(&mut filter, "mipmap".to_string(), "Mipmap (best)");
            });
    });
    if filter != current_filter {
        let _ = app
            .settings_manager
            .update(|settings| settings.texture_filter = filter);
        reload_current_image_for_filter(app, ctx);
    }
}

fn texture_filter_label(filter: &str) -> &'static str {
    match filter {
        "nearest" => "Nearest (fast)",
        "linear" => "Linear (smooth)",
        "mipmap" => "Mipmap (best)",
        _ => "Unknown",
    }
}

pub(crate) fn reload_current_image_for_filter(app: &mut ViewerApp, ctx: &egui::Context) {
    if app.image_entries.is_empty() {
        return;
    }

    if app.settings_manager.get().texture_filter != "mipmap" {
        // The old filtering configuration is no longer usable. Drop pending
        // mip receivers so their workers stop at the next streamed level instead
        // of remaining blocked while no mip upload callbacks are scheduled.
        app.current_mipmap_state = None;
        app.inspect_mipmap_state = None;
        for (_, cached) in app.image_cache.iter_mut() {
            cached.mipmap_state = None;
        }
    }

    app.virtual_texture = None;
    app.vt_progress = None;
    app.vt_total_tiles = 0;
    app.virtual_texture_thread = None;
    app.invalidate_compare_textures();
    if app.inspect_mode {
        app.refresh_inspect_texture(ctx);
    }

    if app.load_from_cache(app.current_index) {
        app.set_loading_state(crate::app::types::LoadingState::Idle);
        app.image_error = None;
    } else {
        // Preserve other LRU entries. Their texture_filter tag makes them
        // ineligible under the new setting and they will be lazily discarded
        // when encountered, without flushing the entire image cache here.
        app.load_current_image_preserving_cache();
    }
}

// Theme
pub(crate) fn render_theme(app: &mut ViewerApp, ui: &mut egui::Ui, ctx: &egui::Context) {
    let current_theme = app.settings_manager.get().theme_preference.clone();
    let mut theme = current_theme.clone();
    ui.horizontal(|ui| {
        ui.label(egui::RichText::new("Appearance mode").strong());
        egui::ComboBox::from_id_salt("theme")
            .selected_text(theme_label_str(&theme))
            .width((ui.available_width() - 8.0).max(80.0))
            .show_ui(ui, |ui| {
                ui.selectable_value(&mut theme, "system".to_string(), "Follow System");
                ui.selectable_value(&mut theme, "light".to_string(), "Light");
                ui.selectable_value(&mut theme, "dark".to_string(), "Dark");
            });
    });
    ui.label(
        egui::RichText::new(
            "Choose whether JPEG Viewer uses the system, Light, or Dark appearance. The selected theme supplies both color variants.",
        )
        .small()
        .weak(),
    );

    if theme != current_theme {
        apply_appearance_mode(app, ctx, &theme);
    }
}

/// Save the appearance mode ("system", "light" or "dark") and restyle the app.
pub(crate) fn apply_appearance_mode(app: &mut ViewerApp, ctx: &egui::Context, theme: &str) {
    let _ = app.settings_manager.update(|settings| {
        settings.theme_preference = theme.to_owned();
    });

    let settings = app.settings_manager.get().clone();
    let theme_pref = crate::ui_theme::effective_theme_preference(theme, &settings.look_preference);
    ctx.set_theme(theme_pref);
    crate::ui_theme::set_look_profile(ctx, &settings.look_preference);
    app.sync_external_theme_mode(ctx);
    crate::ui_theme::apply_polished_style_with_options(
        ctx,
        &settings.ui_accent_color,
        settings.ui_scale,
        settings.ui_text_scale,
    );
}

/// UI density and typography controls, shown after the three primary appearance choices.
pub(crate) fn render_ui_scale_and_text(
    app: &mut ViewerApp,
    ui: &mut egui::Ui,
    ctx: &egui::Context,
) {
    ui.separator();
    crate::app::settings_menu::subsection_heading(
        ui,
        crate::app::ui::SvgIcon::Interface,
        "UI appearance",
    );
    let current = app.settings_manager.get().clone();

    // Keep the UI-scale draft in egui temporary data while the slider is being dragged.
    let scale_id = egui::Id::unique("ui_scale_draft");
    let mut scale = ctx
        .data(|d| d.get_temp::<f32>(scale_id))
        .unwrap_or(current.ui_scale);
    let response = crate::ui_theme::labeled_slider(ui, "UI scale", |ui| {
        ui.add(crate::ui_theme::BorderedSlider::new(
            egui::Slider::new(&mut scale, 0.75..=1.50)
                .step_by(0.05)
                .suffix("×"),
        ))
    });
    ctx.data_mut(|d| d.insert_temp(scale_id, scale));
    if response.drag_stopped() || (response.changed() && !response.dragged()) {
        let _ = app.settings_manager.update(|s| s.ui_scale = scale);
        let s = app.settings_manager.get().clone();
        crate::ui_theme::apply_polished_style_with_options(
            ctx,
            &s.ui_accent_color,
            s.ui_scale,
            s.ui_text_scale,
        );
        ctx.data_mut(|d| d.remove::<f32>(scale_id));
    }

    let saved_text_scale = app.settings_manager.get().ui_text_scale;
    let text_scale_id = egui::Id::unique("ui_text_scale_draft");
    let mut text_scale = ctx
        .data(|d| d.get_temp::<f32>(text_scale_id))
        .unwrap_or(saved_text_scale);
    let response = crate::ui_theme::labeled_slider(ui, "Text size", |ui| {
        ui.add(crate::ui_theme::BorderedSlider::new(
            egui::Slider::new(&mut text_scale, 0.80..=1.40)
                .step_by(0.05)
                .suffix("×"),
        ))
    });
    ctx.data_mut(|d| d.insert_temp(text_scale_id, text_scale));
    if response.drag_stopped() || (response.changed() && !response.dragged()) {
        let _ = app
            .settings_manager
            .update(|s| s.ui_text_scale = text_scale);
        let s = app.settings_manager.get().clone();
        crate::ui_theme::apply_polished_style_with_options(
            ctx,
            &s.ui_accent_color,
            s.ui_scale,
            s.ui_text_scale,
        );
        ctx.data_mut(|d| d.remove::<f32>(text_scale_id));
    }
}

/// Main accent selection is intentionally separate so it can be the third
/// control after Appearance mode and the shared Light/Dark theme selector.
pub(crate) fn render_main_color(app: &mut ViewerApp, ui: &mut egui::Ui, ctx: &egui::Context) {
    let current_accent = app.settings_manager.get().ui_accent_color.clone();
    let mut accent = current_accent.clone();
    ui.horizontal(|ui| {
        ui.label(egui::RichText::new("Main color").strong());
        egui::ComboBox::from_id_salt("ui_accent_color")
            .selected_text(if accent.starts_with("custom:#") {
                "Custom"
            } else {
                match accent.as_str() {
                    "auto" => "Automatic (theme / desktop)",
                    "win98blue" => "Classic Windows 98 blue",
                    "blue" => "Blue",
                    "purple" => "Purple",
                    "orange" => "Orange",
                    "rose" => "Rose",
                    "green" => "Green",
                    "yellow" => "Yellow",
                    "red" => "Red",
                    _ => "Teal",
                }
            })
            .width((ui.available_width() - 8.0).max(80.0))
            .show_ui(ui, |ui| {
                ui.selectable_value(
                    &mut accent,
                    "auto".to_string(),
                    "Automatic (theme / desktop)",
                );
                ui.selectable_value(
                    &mut accent,
                    "win98blue".to_string(),
                    "Classic Windows 98 blue",
                );
                ui.selectable_value(&mut accent, "teal".to_string(), "Teal");
                ui.selectable_value(&mut accent, "blue".to_string(), "Blue");
                ui.selectable_value(&mut accent, "purple".to_string(), "Purple");
                ui.selectable_value(&mut accent, "orange".to_string(), "Orange");
                ui.selectable_value(&mut accent, "rose".to_string(), "Rose");
                ui.selectable_value(&mut accent, "green".to_string(), "Green");
                ui.selectable_value(&mut accent, "yellow".to_string(), "Yellow");
                ui.selectable_value(&mut accent, "red".to_string(), "Red");
                let custom_value = if current_accent.starts_with("custom:#") {
                    current_accent.clone()
                } else {
                    "custom:#00857B".to_string()
                };
                ui.selectable_value(&mut accent, custom_value, "Custom");
            });
    });
    if accent.starts_with("custom:#") {
        let mut color = parse_setting_color(&accent);
        ui.horizontal(|ui| {
            ui.label("Custom accent");
            if ui.color_edit_button_srgba(&mut color).changed() {
                accent = format!(
                    "custom:#{:02X}{:02X}{:02X}",
                    color.r(),
                    color.g(),
                    color.b()
                );
            }
        });
    }
    if accent != current_accent {
        let _ = app.settings_manager.update(|s| s.ui_accent_color = accent);
        let s = app.settings_manager.get().clone();
        crate::ui_theme::apply_polished_style_with_options(
            ctx,
            &s.ui_accent_color,
            s.ui_scale,
            s.ui_text_scale,
        );
    }
}

pub(super) fn parse_setting_color(value: &str) -> egui::Color32 {
    let hex = value.split_once('#').map(|(_, h)| h).unwrap_or("00857B");
    if hex.len() == 6 {
        egui::Color32::from_rgb(
            u8::from_str_radix(&hex[0..2], 16).unwrap_or(0),
            u8::from_str_radix(&hex[2..4], 16).unwrap_or(133),
            u8::from_str_radix(&hex[4..6], 16).unwrap_or(123),
        )
    } else {
        egui::Color32::from_rgb(0, 133, 123)
    }
}

fn theme_label_str(theme: &str) -> &'static str {
    match theme {
        "system" => "Follow System",
        "light" => "Light",
        "dark" => "Dark",
        _ => "Unknown",
    }
}

// Startup Fullscreen

fn render_session_restore(app: &mut ViewerApp, ui: &mut egui::Ui) {
    let current = app
        .settings_manager
        .get()
        .session_restore_preference
        .clone();
    let mut selected = current.clone();
    ui.horizontal(|ui| {
        ui.label("Restore workspace session");
        egui::ComboBox::from_id_salt("session_restore_preference")
            .selected_text(match selected.as_str() {
                "automatic" => "Restore automatically",
                "ask" => "Ask every startup",
                "never" => "Never restore",
                _ => "Restore automatically",
            })
            .show_ui(ui, |ui| {
                ui.selectable_value(
                    &mut selected,
                    "automatic".to_owned(),
                    "Restore automatically",
                );
                ui.selectable_value(&mut selected, "ask".to_owned(), "Ask every startup");
                ui.selectable_value(&mut selected, "never".to_owned(), "Never restore");
            });
    });
    if selected != current {
        let _ = app
            .settings_manager
            .update(|settings| settings.session_restore_preference = selected);
    }
    ui.label(egui::RichText::new("Controls whether open Viewer, Masonry, Image, and Compare tabs are restored when JPEG Viewer starts.").small().weak());
}

fn render_startup_fullscreen(app: &mut ViewerApp, ui: &mut egui::Ui) {
    let mut start_fs = app.settings_manager.get().start_fullscreen;
    if crate::ui_theme::switch(ui, &mut start_fs, "Start in fullscreen mode") {
        let _ = app
            .settings_manager
            .update(|settings| settings.start_fullscreen = start_fs);
    }
    ui.label(
        egui::RichText::new("Escape exits fullscreen.")
            .small()
            .weak(),
    );
}

fn render_single_instance(app: &mut ViewerApp, ui: &mut egui::Ui) {
    let mut enabled = app.settings_manager.get().single_instance_enabled;
    if crate::ui_theme::switch(ui, &mut enabled, "Run only one instance") {
        let _ = app
            .settings_manager
            .update(|settings| settings.single_instance_enabled = enabled);
    }
    ui.label(egui::RichText::new("When enabled, later launches send their selected files to the running window. Restart the app to apply changes.").small().weak());
}

fn render_recursive_folder_drop(app: &mut ViewerApp, ui: &mut egui::Ui) {
    let mut enabled = app.settings_manager.get().drag_drop_folders_recursive;
    if crate::ui_theme::switch(ui, &mut enabled, "Open dropped folders with all subfolders") {
        let _ = app.settings_manager.update(|settings| {
            settings.drag_drop_folders_recursive = enabled;
        });
    }
    ui.label(egui::RichText::new("When enabled, dropping a folder opens all supported images found inside it and its nested folders.").small().weak());
}
