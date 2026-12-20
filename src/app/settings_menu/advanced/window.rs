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
            let frame_settings = app.settings_manager.get().clone();
            ui.horizontal(|ui| {
                ui.add_space(8.0);
                ui.add_enabled_ui(frame_settings.window_frame_mode == "default", |ui| {
                    let mut show_titlebar = frame_settings.show_titlebar;
                    if crate::ui_theme::switch(
                        ui,
                        &mut show_titlebar,
                        "Use native window title bar",
                    ) {
                        let _ = app.settings_manager.update(|settings| {
                            settings.show_titlebar = show_titlebar;
                        });
                        ctx.request_repaint();
                    }
                });
            });
            if frame_settings.window_frame_mode != "default" {
                ui.label(
                    egui::RichText::new("Overridden by the Window frame setting in Appearance.")
                        .small()
                        .weak(),
                );
            }

            let current = app.settings_manager.get().custom_window_frame_thickness;
            let mut thickness = current;
            ui.add_enabled_ui(
                crate::app::ui::window_frame_active_for_settings(&frame_settings),
                |ui| {
                    let response =
                        crate::ui_theme::labeled_slider(ui, "Resize handle thickness", |ui| {
                            ui.add(crate::ui_theme::BorderedSlider::new(
                                egui::Slider::new(&mut thickness, 2.0..=8.0)
                                    .step_by(1.0)
                                    .suffix(" px"),
                            ))
                        });
                    if response.changed() {
                        let _ = app.settings_manager.update(|settings| {
                            settings.custom_window_frame_thickness = thickness.clamp(2.0, 8.0);
                        });
                        ctx.request_repaint();
                    }
                },
            );
            ui.label(egui::RichText::new("Controls the minimum resize hit-area thickness. The full frame border and the gap between the frame and main view are also included, so the entire surrounding band can resize the window. Available when native decorations are disabled and the custom frame is active. Thickness: 2–8 px.").small().weak());

            let settings = app.settings_manager.get().clone();
            let mut tabs_in_titlebar =
                crate::ui_theme::workspace_tabs_in_titlebar_enabled(&settings, ctx);
            ui.horizontal(|ui| {
                ui.add_enabled_ui(!crate::app::ui::uses_native_titlebar(&settings), |ui| {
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
                        native_rounding,
                        maximized_or_fullscreen,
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
                        enabled,
                        maximized_or_fullscreen,
                    );
                    ctx.request_repaint();
                }
            });
            ui.label(egui::RichText::new("Requests native corner rounding where the OS exposes it. The OS shadow is retained where supported. Linux compositors, especially under Wayland, own window shape and shadow policy and may ignore application requests.").small().weak());

            let titlebar_settings = app.settings_manager.get().clone();
            let mut integrated =
                crate::ui_theme::custom_titlebar_navigation_enabled(&titlebar_settings, ctx);
            ui.horizontal(|ui| {
                ui.add_enabled_ui(
                    !crate::app::ui::uses_native_titlebar(&titlebar_settings),
                    |ui| {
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
                    },
                );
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

            // Title-bar color is part of the Appearance section, alongside the
            // app theme and accent color. Keep window-specific controls here.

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
