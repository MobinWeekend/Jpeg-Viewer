use crate::app::types::ViewerApp;
use eframe::egui;

pub fn render(app: &mut ViewerApp, ui: &mut egui::Ui, ctx: &egui::Context) {
    crate::app::settings_menu::section(
        ui,
        "window_frame",
        crate::app::ui::SvgIcon::WindowFrame,
        "Window frame",
        true,
        |ui| {
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                ui.add_space(8.0);
                let mut show_titlebar = app.settings_manager.get().show_titlebar;
                if crate::ui_theme::switch(ui, &mut show_titlebar, "Use native window title bar") {
                    let _ = app.settings_manager.update(|settings| {
                        settings.show_titlebar = show_titlebar;
                    });
                    ctx.send_viewport_cmd_to(
                        egui::ViewportId::ROOT,
                        egui::ViewportCommand::Decorations(show_titlebar),
                    );
                    ctx.request_repaint();
                }
            });

            let current = app.settings_manager.get().custom_window_frame_thickness;
            let mut thickness = current;
            ui.add_enabled_ui(!app.settings_manager.get().show_titlebar, |ui| {
                let response =
                    crate::ui_theme::labeled_slider(ui, "Custom frame thickness", |ui| {
                        ui.add(crate::ui_theme::BorderedSlider::new(
                            egui::Slider::new(&mut thickness, 2.0..=8.0)
                                .step_by(1.0)
                                .suffix(" px"),
                        ))
                    });
                if response.changed() {
                    let _ = app.settings_manager.update(|settings| {
                        settings.custom_window_frame_thickness = thickness.clamp(4.0, 16.0);
                    });
                    ctx.request_repaint();
                }
            });
            ui.label(egui::RichText::new("The invisible custom frame spans the full window edge and provides the resize hit area when native window decorations are disabled. Thickness: 2–8 px.").small().weak());

            let settings = app.settings_manager.get().clone();
            let mut tabs_in_titlebar =
                crate::ui_theme::workspace_tabs_in_titlebar_enabled(&settings, ctx);
            ui.horizontal(|ui| {
                ui.add_enabled_ui(!settings.show_titlebar, |ui| {
                    if crate::ui_theme::switch(
                        ui,
                        &mut tabs_in_titlebar,
                        "Show workspace tabs in custom title bar",
                    ) {
                        let _ = app.settings_manager.update(|settings| {
                            settings.workspace_tabs_in_titlebar = tabs_in_titlebar;
                            settings.workspace_tabs_in_titlebar_preference_configured = true;
                        });
                        ctx.request_repaint();
                    }
                });
                if settings.workspace_tabs_in_titlebar_preference_configured
                    && crate::app::ui::small_button(ui, "Use theme default").clicked()
                {
                    let _ = app.settings_manager.update(|settings| {
                        settings.workspace_tabs_in_titlebar_preference_configured = false;
                    });
                    ctx.request_repaint();
                }
            });
            ui.label(egui::RichText::new("When enabled, workspace tabs share the custom title bar row. Native window decorations keep tabs in the main content area. The active theme supplies the default.").small().weak());

            let settings = app.settings_manager.get().clone();
            let mut center_title =
                crate::ui_theme::center_custom_window_title_enabled(&settings, ctx);
            ui.horizontal(|ui| {
                if crate::ui_theme::switch(
                    ui,
                    &mut center_title,
                    "Center window title in available space",
                ) {
                    let _ = app.settings_manager.update(|settings| {
                        settings.center_custom_window_title = center_title;
                        settings.center_custom_window_title_preference_configured = true;
                    });
                    ctx.request_repaint();
                }
                if settings.center_custom_window_title_preference_configured
                    && crate::app::ui::small_button(ui, "Use theme default").clicked()
                {
                    let _ = app.settings_manager.update(|settings| {
                        settings.center_custom_window_title_preference_configured = false;
                    });
                    ctx.request_repaint();
                }
            });
            let mut rename_from_title = app.settings_manager.get().rename_file_from_titlebar;
            if crate::ui_theme::switch(
                ui,
                &mut rename_from_title,
                "Click window title to rename current file",
            ) {
                let _ = app
                    .settings_manager
                    .update(|settings| settings.rename_file_from_titlebar = rename_from_title);
                ctx.request_repaint();
            }
            ui.label(egui::RichText::new("Title clicking uses the existing rename dialog and only works for ordinary filesystem images.").small().weak());

            let maximized_or_fullscreen = ctx.input(|input| {
                input.viewport().maximized.unwrap_or(false)
                    || input.viewport().fullscreen.unwrap_or(false)
            });
            let settings = app.settings_manager.get().clone();
            let mut native_rounding =
                crate::ui_theme::native_window_rounding_enabled(&settings, ctx);
            ui.horizontal(|ui| {
                if crate::ui_theme::switch(
                    ui,
                    &mut native_rounding,
                    "OS-managed rounded window corners",
                ) {
                    let _ = app.settings_manager.update(|settings| {
                        settings.native_window_rounding = native_rounding;
                        settings.native_window_rounding_preference_configured = true;
                    });
                    crate::ui_theme::platform_backdrop::set_native_window_shape(
                        native_rounding && !maximized_or_fullscreen,
                    );
                    ctx.request_repaint();
                }
                if settings.native_window_rounding_preference_configured
                    && crate::app::ui::small_button(ui, "Use theme default").clicked()
                {
                    let _ = app.settings_manager.update(|settings| {
                        settings.native_window_rounding_preference_configured = false;
                    });
                    let enabled = crate::ui_theme::native_window_rounding_enabled(
                        app.settings_manager.get(),
                        ctx,
                    );
                    crate::ui_theme::platform_backdrop::set_native_window_shape(
                        enabled && !maximized_or_fullscreen,
                    );
                    ctx.request_repaint();
                }
            });
            ui.label(egui::RichText::new("Requests native corner rounding where the OS exposes it. The OS shadow is retained where supported. Linux compositors, especially under Wayland, own window shape and shadow policy and may ignore application requests.").small().weak());

            let titlebar_settings = app.settings_manager.get().clone();
            let mut integrated =
                crate::ui_theme::custom_titlebar_navigation_enabled(&titlebar_settings, ctx);
            ui.horizontal(|ui| {
                ui.add_enabled_ui(!titlebar_settings.show_titlebar, |ui| {
                    if crate::ui_theme::switch(
                        ui,
                        &mut integrated,
                        "Integrate navigation into custom title bar",
                    ) {
                        let _ = app.settings_manager.update(|settings| {
                            settings.custom_titlebar_navigation = integrated;
                            settings.custom_titlebar_navigation_preference_configured = true;
                        });
                        ctx.request_repaint();
                    }
                });
                if titlebar_settings.custom_titlebar_navigation_preference_configured
                    && crate::app::ui::small_button(ui, "Use theme default").clicked()
                {
                    let _ = app.settings_manager.update(|settings| {
                        settings.custom_titlebar_navigation_preference_configured = false;
                    });
                    ctx.request_repaint();
                }
            });
            let titlebar_source =
                crate::ui_theme::resolve_custom_titlebar_navigation(&titlebar_settings, ctx);
            let preference_note = match titlebar_source.source {
                crate::ui_theme::PreferenceSource::UserOverride => {
                    "Your saved choice overrides the theme default."
                }
                crate::ui_theme::PreferenceSource::ThemePreference => {
                    "Using the active theme's default. You can override it here or restore the theme default later."
                }
                _ => "Using the application default.",
            };
            ui.label(egui::RichText::new(format!("When enabled, the sidebar, menu, image navigation, slideshow start, and zoom controls move into the custom title bar. {preference_note}")).small().weak());

            let settings = app.settings_manager.get().clone();
            let current_mode = crate::ui_theme::title_bar_color_mode(&settings, ctx);
            let mut title_bar_color_mode = current_mode.clone();
            let mut restored_title_bar_theme_default = false;
            ui.horizontal(|ui| {
                ui.label("Title bar color");
                egui::ComboBox::from_id_salt("title_bar_color_mode")
                    .selected_text(match title_bar_color_mode.as_str() {
                        "main_view" => "Follow main view background",
                        "main_color" => "Main color",
                        _ => "System default",
                    })
                    .show_ui(ui, |ui| {
                        ui.selectable_value(
                            &mut title_bar_color_mode,
                            "system".to_string(),
                            "System default",
                        );
                        ui.selectable_value(
                            &mut title_bar_color_mode,
                            "main_view".to_string(),
                            "Follow main view background",
                        );
                        ui.selectable_value(
                            &mut title_bar_color_mode,
                            "main_color".to_string(),
                            "Main color",
                        );
                    });
                if settings.title_bar_color_mode_preference_configured
                    && crate::app::ui::small_button(ui, "Use theme default").clicked()
                {
                    let _ = app.settings_manager.update(|settings| {
                        settings.title_bar_color_mode_preference_configured = false;
                    });
                    let updated = app.settings_manager.get().clone();
                    crate::ui_theme::set_os_background_blur_preference(ctx, &updated);
                    restored_title_bar_theme_default = true;
                    ctx.request_repaint();
                }
            });
            if !restored_title_bar_theme_default && title_bar_color_mode != current_mode {
                let _ = app.settings_manager.update(|settings| {
                    settings.title_bar_color_mode = title_bar_color_mode;
                    settings.title_bar_color_mode_preference_configured = true;
                });
                let updated = app.settings_manager.get().clone();
                crate::ui_theme::set_os_background_blur_preference(ctx, &updated);
                ctx.request_repaint();
            }
            ui.label(
            egui::RichText::new(
                "For custom title bars, System default uses the active UI profile's neutral surface. Native caption colors use the OS default unless an override is supported (Windows 11 build 22000+); other window managers keep their own title-bar colors.",
            )
            .small()
            .weak(),
        );

            ui.horizontal_wrapped(|ui| {
                ui.add_space(8.0);
                let (position_icon, _) =
                    ui.allocate_exact_size(egui::vec2(16.0, 16.0), egui::Sense::hover());
                crate::app::ui::paint_svg_icon(
                    ui,
                    position_icon,
                    crate::app::ui::SvgIcon::Reset,
                    ui.visuals().text_color(),
                );
                if ui
                    .add(
                        crate::app::ui::AppButton::new(
                            egui::RichText::new("Reset Window Position").size(13.0),
                        )
                        .min_size(egui::vec2(150.0, 28.0)),
                    )
                    .clicked()
                {
                    let _ = app.settings_manager.update(|settings| {
                        settings.window_pos = None;
                    });
                }
                let (size_icon, _) =
                    ui.allocate_exact_size(egui::vec2(16.0, 16.0), egui::Sense::hover());
                crate::app::ui::paint_svg_icon(
                    ui,
                    size_icon,
                    crate::app::ui::SvgIcon::WindowFrame,
                    ui.visuals().text_color(),
                );
                if ui
                    .add(
                        crate::app::ui::AppButton::new(
                            egui::RichText::new("Reset Window Size").size(13.0),
                        )
                        .min_size(egui::vec2(150.0, 28.0)),
                    )
                    .clicked()
                {
                    let _ = app.settings_manager.update(|settings| {
                        settings.window_size = None;
                        settings.window_maximized = false;
                    });
                }
            });
            ui.add_space(4.0);
        },
    );
}
