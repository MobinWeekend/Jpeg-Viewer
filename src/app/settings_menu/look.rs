//! Appearance, layout, and window-specific settings.
//!
//! These groups are separated so the former, oversized Look section is easier to scan.

use crate::app::types::ViewerApp;
use eframe::egui;

pub fn render(app: &mut ViewerApp, ui: &mut egui::Ui, ctx: &egui::Context) {
    render_appearance(app, ui, ctx);
    render_layout(app, ui, ctx);
    render_window(app, ui, ctx);
}

fn render_appearance(app: &mut ViewerApp, ui: &mut egui::Ui, ctx: &egui::Context) {
    crate::app::settings_menu::section(
        ui,
        "look_appearance",
        crate::app::ui::SvgIcon::Palette,
        "Appearance",
        true,
        |ui| {
            ui.add_space(4.0);
            let settings = app.settings_manager.get().clone();
            let current = settings.look_preference.clone();
            let mut selected = current.clone();

            ui.horizontal(|ui| {
                ui.label("Look profile");
                egui::ComboBox::from_id_salt("look_profile")
                    .selected_text(profile_label(&selected))
                    .width((ui.available_width() - 8.0).max(150.0))
                    .show_ui(ui, |ui| {
                        ui.selectable_value(
                            &mut selected,
                            "auto".to_owned(),
                            "Automatic (detect desktop)",
                        );
                        ui.selectable_value(&mut selected, "native".to_owned(), "JPEG Viewer");
                        ui.selectable_value(&mut selected, "cosmic".to_owned(), "COSMIC design");
                        ui.selectable_value(
                            &mut selected,
                            "gnome".to_owned(),
                            "GNOME / Adwaita design",
                        );
                        ui.selectable_value(
                            &mut selected,
                            "win98".to_owned(),
                            "Windows 98 classic",
                        );
                    });
            });

            if selected != current {
                let _ = app.settings_manager.update(|settings| {
                    crate::ui_theme::set_look_preference(settings, &selected);
                });
                crate::ui_theme::set_look_profile(ctx, &selected);
                let settings = app.settings_manager.get().clone();
                ctx.set_theme(crate::ui_theme::effective_theme_preference(
                    &settings.theme_preference,
                    &selected,
                ));
                ctx.set_fonts(crate::ui_theme::font_definitions_for_platform());
                crate::ui_theme::apply_polished_style_with_options(
                    ctx,
                    &settings.ui_accent_color,
                    settings.ui_scale,
                    settings.ui_text_scale,
                );
                app.apply_external_theme_from_settings(ctx, &settings);
            }

            let effective = crate::ui_theme::resolve_look_profile(&selected);
            ui.label(
                egui::RichText::new(format!("Active profile: {}", effective_label(effective)))
                    .small()
                    .weak(),
            );
            let description = match effective {
                "cosmic" => {
                    "COSMIC-style surfaces, rounded controls, desktop spacing, and Open Sans when installed."
                }
                "gnome" => {
                    "Adwaita-style surfaces, control states, desktop accent color, and Adwaita Sans when available."
                }
                "win98" => {
                    "Classic gray surfaces, square controls, raised/sunken borders, and the Windows 98 menu layout."
                }
                _ => "The original JPEG Viewer visual design.",
            };
            ui.label(egui::RichText::new(description).small().weak());
            ui.label(
            egui::RichText::new(
                "The Look profile selects a bundled appearance preset. The active theme can also provide layout defaults; explicit settings override them.",
            )
            .small()
            .weak(),
        );

            super::external_themes::render(app, ui, ctx);

            if crate::ui_theme::dialup_reveal_supported(ctx) {
                ui.add_space(6.0);
                ui.separator();
                crate::app::settings_menu::subsection_heading(
                    ui,
                    crate::app::ui::SvgIcon::General,
                    "Windows 98 dial-up effect",
                );
                let settings = app.settings_manager.get().clone();
                let mut enabled = crate::ui_theme::dialup_reveal_enabled(&settings, ctx);
                if crate::ui_theme::switch(
                    ui,
                    &mut enabled,
                    "Reveal images like a dial-up download",
                ) {
                    let _ = app.settings_manager.update(|s| {
                        s.win98_dialup_enabled = enabled;
                        s.win98_dialup_preference_configured = true;
                    });
                    if !enabled {
                        app.win98_dialup_reveal_started = None;
                        app.win98_dialup_reveal_pending = false;
                    }
                    ctx.request_repaint();
                }
                if settings.win98_dialup_preference_configured
                    && crate::app::ui::small_button(ui, "Use theme default").clicked()
                {
                    let _ = app.settings_manager.update(|s| {
                        s.win98_dialup_preference_configured = false;
                    });
                    ctx.request_repaint();
                }
                let mut connection = settings.win98_dialup_connection_kbps;
                ui.add_enabled_ui(enabled, |ui| {
                    let response = crate::ui_theme::labeled_slider(ui, "Connection", |ui| {
                        ui.add(crate::ui_theme::BorderedSlider::new(
                            egui::Slider::new(&mut connection, 1..=56).suffix(" kbps"),
                        ))
                    });
                    if response.changed() {
                        let _ = app.settings_manager.update(|s| {
                            s.win98_dialup_connection_kbps = connection.clamp(1, 56);
                        });
                    }
                });
                ui.label(egui::RichText::new("Slow connections reveal horizontal image strips with small timing jitters. Higher kbps is faster.").small().weak());
            }

            ui.separator();
            crate::app::settings_menu::general::render_theme(app, ui, ctx);
            crate::app::settings_menu::general::render_ui_appearance(app, ui, ctx);

            render_switch_appearance(app, ui, ctx);

            ui.add_space(6.0);
            ui.separator();
            ui.horizontal(|ui| {
                let current = app.settings_manager.get().favorite_icon_style.clone();
                let (icon_rect, _) =
                    ui.allocate_exact_size(egui::vec2(18.0, 18.0), egui::Sense::hover());
                crate::app::ui::paint_svg_icon(
                    ui,
                    icon_rect,
                    crate::app::ui::favorite_svg_icon(&current, true),
                    egui::Color32::WHITE,
                );
                ui.label(egui::RichText::new("Favorites icon").strong());
                let mut selected = current.clone();
                egui::ComboBox::from_id_salt("favorite_icon_style")
                    .selected_text(if selected == "heart" {
                        "Colored heart"
                    } else {
                        "Colored star"
                    })
                    .show_ui(ui, |ui| {
                        ui.selectable_value(&mut selected, "star".to_owned(), "Colored star");
                        ui.selectable_value(&mut selected, "heart".to_owned(), "Colored heart");
                    });
                if selected != current {
                    let _ = app
                        .settings_manager
                        .update(|settings| settings.favorite_icon_style = selected);
                }
            });
            ui.label(
                egui::RichText::new(
                    "Favorites use an outlined icon when adding and a filled icon when removing.",
                )
                .small()
                .weak(),
            );
            render_corner_radius_overrides(app, ui, ctx);
        },
    );
}

fn render_corner_radius_overrides(app: &mut ViewerApp, ui: &mut egui::Ui, ctx: &egui::Context) {
    ui.add_space(8.0);
    ui.separator();
    crate::app::settings_menu::subsection_heading(
        ui,
        crate::app::ui::SvgIcon::Layout,
        "Corner radius",
    );
    ui.label(
        egui::RichText::new(
            "The active theme supplies all three semantic radii. Square is always 0; Subtle and Rounded can be overridden here. Use theme restores the active theme's value.",
        )
        .small()
        .weak(),
    );

    let settings = app.settings_manager.get().clone();
    let theme_radii = crate::ui_theme::active_theme_paint_tokens(ctx)
        .map(|tokens| tokens.theme_corner_radii)
        .unwrap_or(crate::ui_theme::external::ThemeCornerRadii {
            square: 0,
            subtle: 4,
            rounded: 10,
        });
    let mut subtle = settings.theme_corner_radius_subtle_override;
    let mut rounded = settings.theme_corner_radius_rounded_override;
    let mut changed = false;

    ui.horizontal(|ui| {
        ui.label(egui::RichText::new("Square").strong());
        ui.label("0 · fixed square geometry");
    });

    let effective_rounded = rounded.unwrap_or(theme_radii.rounded).clamp(0, 64);
    let effective_theme_subtle = theme_radii.subtle.min(effective_rounded);
    changed |= corner_radius_override_row(
        ui,
        "Subtle",
        effective_theme_subtle,
        0..=effective_rounded,
        &mut subtle,
    );
    let effective_subtle = subtle.unwrap_or(effective_theme_subtle).min(effective_rounded);
    changed |= corner_radius_override_row(
        ui,
        "Rounded",
        theme_radii.rounded,
        effective_subtle..=64,
        &mut rounded,
    );

    if changed {
        let _ = app.settings_manager.update(|settings| {
            settings.theme_corner_radius_subtle_override = subtle;
            settings.theme_corner_radius_rounded_override = rounded;
        });
        let updated = app.settings_manager.get().clone();
        app.apply_external_theme_from_settings(ctx, &updated);
    }
}

fn corner_radius_override_row(
    ui: &mut egui::Ui,
    label: &str,
    theme_value: u8,
    range: std::ops::RangeInclusive<u8>,
    override_value: &mut Option<u8>,
) -> bool {
    let minimum = *range.start();
    let maximum = *range.end();
    let initial = (*override_value).unwrap_or(theme_value).clamp(minimum, maximum);
    let mut value = u32::from(initial);
    let mut changed = override_value.is_some_and(|value| value != initial);
    if changed {
        *override_value = Some(initial);
    }
    ui.horizontal(|ui| {
        ui.set_min_width(0.0);
        ui.label(egui::RichText::new(label).strong());
        let slider_width = (ui.available_width() - 112.0).clamp(72.0, 170.0);
        if ui
            .add_sized(
                [slider_width, ui.spacing().interact_size.y],
                egui::Slider::new(&mut value, u32::from(*range.start())..=u32::from(*range.end()))
                    .show_value(true),
            )
            .changed()
        {
            *override_value = Some(value as u8);
            changed = true;
        }
        if override_value.is_some() {
            if crate::app::ui::small_button(ui, "Use theme").clicked() {
                *override_value = None;
                changed = true;
            }
        } else {
            ui.label(egui::RichText::new(format!("Theme: {theme_value}")).small().weak());
        }
    });
    changed
}

fn render_layout(app: &mut ViewerApp, ui: &mut egui::Ui, ctx: &egui::Context) {
    crate::app::settings_menu::section(
        ui,
        "look_layout",
        crate::app::ui::SvgIcon::Layout,
        "Layout & Navigation",
        true,
        |ui| {
            ui.add_space(4.0);
            ui.label(egui::RichText::new("Main toolbar and navigation placement").strong());
            let current = app
                .settings_manager
                .get()
                .main_ui_placement_preference
                .clone();
            let mut selected = current.clone();
            egui::ComboBox::from_id_salt("main_ui_placement_profile")
                .selected_text(placement_label(&selected))
                .width(ui.available_width().max(150.0) - 8.0)
                .show_ui(ui, |ui| {
                    ui.selectable_value(&mut selected, "auto".to_owned(), "Automatic (follow theme)");
                    ui.selectable_value(&mut selected, "native".to_owned(), "Original viewer positions");
                    ui.selectable_value(
                        &mut selected,
                        "floating_bottom".to_owned(),
                        "Floating toolbar — bottom center",
                    );
                    ui.selectable_value(
                        &mut selected,
                        "floating_top".to_owned(),
                        "Floating toolbar — top center",
                    );
                    ui.selectable_value(
                        &mut selected,
                        "full_width_top".to_owned(),
                        "Full-width toolbar — top",
                    );
                });
            if selected != current {
                let _ = app.settings_manager.update(|settings| {
                    settings.main_ui_placement_preference = selected;
                });
            }
            let placement_note =
                "Automatic follows the active theme's layout preference. Explicit choices are independent of the selected visual theme.";
            ui.label(egui::RichText::new(placement_note).small().weak());

            ui.add_space(6.0);
            ui.separator();
            ui.label(egui::RichText::new("Desktop menu bar").strong());
            let current = app
                .settings_manager
                .get()
                .desktop_menu_bar_preference
                .clone();
            let mut selected = current.clone();
            egui::ComboBox::from_id_salt("desktop_menu_bar_preference")
                .selected_text(menu_bar_label(&selected))
                .width(ui.available_width().max(150.0) - 8.0)
                .show_ui(ui, |ui| {
                    ui.selectable_value(&mut selected, "auto".to_owned(), "Automatic (follow theme)");
                    ui.selectable_value(&mut selected, "on".to_owned(), "On");
                    ui.selectable_value(&mut selected, "off".to_owned(), "Off");
                });
            if selected != current {
                let _ = app.settings_manager.update(|settings| {
                    settings.desktop_menu_bar_preference = selected.clone();
                });
                crate::app::ui::set_desktop_menu_bar_preference(ctx, &selected);
                ctx.request_repaint();
            }
            let menu_bar_note =
                "Automatic follows the active theme's request. On and Off always override the theme.";
            ui.label(egui::RichText::new(menu_bar_note).small().weak());

            ui.add_space(6.0);
            ui.separator();
            ui.label(egui::RichText::new("Navigation UI auto-hide").strong());
            let settings = app.settings_manager.get().clone();
            let current = settings.navigation_ui_auto_hide_preference.clone();
            let mut selected = current.clone();
            egui::ComboBox::from_id_salt("navigation_ui_auto_hide_preference")
                .selected_text(auto_hide_label(&selected))
                .width(ui.available_width().max(150.0) - 8.0)
                .show_ui(ui, |ui| {
                    ui.selectable_value(&mut selected, "auto".to_owned(), "Automatic");
                    ui.selectable_value(&mut selected, "on".to_owned(), "On");
                    ui.selectable_value(&mut selected, "off".to_owned(), "Off");
                });
            if selected != current {
                let _ = app.settings_manager.update(|settings| {
                    settings.navigation_ui_auto_hide_preference = selected;
                });
                ctx.request_repaint();
            }
            let settings = app.settings_manager.get().clone();
            let auto_hide_enabled = crate::ui_theme::navigation_auto_hide_enabled(&settings, ctx);
            let mut hide_delay_ms = settings.navigation_ui_auto_hide_ms;
            ui.add_enabled_ui(auto_hide_enabled, |ui| {
                let response = crate::ui_theme::labeled_slider(ui, "Hide after", |ui| {
                    ui.add(crate::ui_theme::BorderedSlider::new(
                        egui::Slider::new(&mut hide_delay_ms, 500..=5000)
                            .step_by(100.0)
                            .suffix(" ms"),
                    ))
                });
                if response.changed() {
                    let _ = app.settings_manager.update(|settings| {
                        settings.navigation_ui_auto_hide_ms = hide_delay_ms.clamp(500, 5000);
                    });
                }
            });
            let note = match settings.navigation_ui_auto_hide_preference.as_str() {
                "on" => "Auto-hide is forced on for every toolbar placement.",
                "off" => {
                    "Auto-hide is disabled in windowed view; fullscreen temporarily enables it."
                }
                _ if crate::ui_theme::resolve_main_ui_placement(
                    &settings.main_ui_placement_preference,
                    ctx,
                ) == "native" =>
                {
                    "Automatic is enabled for native toolbar placement and disabled for floating or full-width placement. Fullscreen always enables auto-hide."
                }
                _ => {
                    "Automatic is disabled for this desktop-style placement. Select On to force auto-hide; fullscreen enables it temporarily."
                }
            };
            ui.label(egui::RichText::new(note).small().weak());

            ui.add_space(6.0);
            ui.separator();
            ui.label(egui::RichText::new("Navigation UI elements").strong());
            let settings = app.settings_manager.get().clone();
            let mut show_metadata = crate::ui_theme::navigation_metadata_enabled(&settings, ctx);
            ui.horizontal(|ui| {
                if crate::ui_theme::switch(ui, &mut show_metadata, "Show image metadata") {
                    let _ = app.settings_manager.update(|settings| {
                        settings.navigation_ui_show_metadata = show_metadata;
                        settings.navigation_ui_show_metadata_preference_configured = true;
                    });
                    if !show_metadata {
                        app.file_metadata_open = false;
                    }
                    ctx.request_repaint();
                }
                if settings.navigation_ui_show_metadata_preference_configured
                    && crate::app::ui::small_button(ui, "Use theme default").clicked()
                {
                    let _ = app.settings_manager.update(|settings| {
                        settings.navigation_ui_show_metadata_preference_configured = false;
                    });
                    if !crate::ui_theme::navigation_metadata_enabled(app.settings_manager.get(), ctx) {
                        app.file_metadata_open = false;
                    }
                    ctx.request_repaint();
                }
            });

            let settings = app.settings_manager.get().clone();
            let mut show_counter = crate::ui_theme::navigation_image_counter_enabled(&settings, ctx);
            ui.horizontal(|ui| {
                if crate::ui_theme::switch(ui, &mut show_counter, "Show image counter") {
                    let _ = app.settings_manager.update(|settings| {
                        settings.navigation_ui_show_image_counter = show_counter;
                        settings.navigation_ui_show_image_counter_preference_configured = true;
                    });
                    ctx.request_repaint();
                }
                if settings.navigation_ui_show_image_counter_preference_configured
                    && crate::app::ui::small_button(ui, "Use theme default").clicked()
                {
                    let _ = app.settings_manager.update(|settings| {
                        settings.navigation_ui_show_image_counter_preference_configured = false;
                    });
                    ctx.request_repaint();
                }
            });
            ui.label(egui::RichText::new("These options independently control the metadata button and the current/total image counter in the navigation UI. The active theme supplies their defaults until you change them.").small().weak());

        },
    );
}


fn render_switch_appearance(app: &mut ViewerApp, ui: &mut egui::Ui, ctx: &egui::Context) {
    ui.add_space(6.0);
    ui.separator();
    crate::app::settings_menu::subsection_heading(
        ui,
        crate::app::ui::SvgIcon::Interface,
        "Switch appearance",
    );
    let current_switch_style = app.settings_manager.get().switch_style_preference.clone();
    let theme_switch_style = crate::ui_theme::active_theme_paint_tokens(ctx)
        .map(|tokens| match tokens.switch_style {
            crate::ui_theme::external::ThemeSwitchStyle::Standard => "Standard round",
            crate::ui_theme::external::ThemeSwitchStyle::Square => "Blocky square",
            crate::ui_theme::external::ThemeSwitchStyle::Japanese => "Japanese O / X",
            crate::ui_theme::external::ThemeSwitchStyle::Checkbox => "Old checkbox",
        })
        .unwrap_or("Standard round");
    let mut switch_style = current_switch_style.clone();
    ui.horizontal(|ui| {
        ui.label("Style");
        egui::ComboBox::from_id_salt("switch_style_preference")
            .selected_text(match switch_style.as_str() {
                "standard" => "Standard round",
                "square" => "Blocky square",
                "japanese" => "Japanese O / X",
                "checkbox" => "Old checkbox",
                _ => "Theme default",
            })
            .show_ui(ui, |ui| {
                ui.selectable_value(&mut switch_style, "auto".to_owned(), "Theme default");
                ui.selectable_value(&mut switch_style, "standard".to_owned(), "Standard round");
                ui.selectable_value(&mut switch_style, "square".to_owned(), "Blocky square");
                ui.selectable_value(&mut switch_style, "japanese".to_owned(), "Japanese O / X");
                ui.selectable_value(&mut switch_style, "checkbox".to_owned(), "Old checkbox");
            });
    });
    if switch_style != current_switch_style {
        let _ = app.settings_manager.update(|settings| {
            settings.switch_style_preference = switch_style.clone();
        });
        crate::ui_theme::set_switch_style_preference(ctx, &switch_style);
        ctx.request_repaint();
    }
    ui.label(
        egui::RichText::new(format!(
            "Theme default: {theme_switch_style}. The Japanese style uses green O / red X status colors; other styles use the theme accent where appropriate."
        ))
        .small()
        .weak(),
    );
}

fn render_window(app: &mut ViewerApp, ui: &mut egui::Ui, ctx: &egui::Context) {
    crate::app::settings_menu::section(
        ui,
        "look_window",
        crate::app::ui::SvgIcon::WindowFrame,
        "Window & Backdrop",
        true,
        |ui| {
            ui.add_space(4.0);
            crate::app::settings_menu::subsection_heading(
                ui,
                crate::app::ui::SvgIcon::WindowFrame,
                "OS/DE glass",
            );
            let mut background_blur = crate::ui_theme::os_background_blur_preference(ctx);
            ui.horizontal(|ui| {
                if crate::ui_theme::switch(
                    ui,
                    &mut background_blur,
                    "Use OS/DE blur or glass when available",
                ) {
                    let _ = app.settings_manager.update(|settings| {
                        settings.os_background_blur = background_blur;
                        settings.os_background_blur_preference_configured = true;
                    });
                    let settings = app.settings_manager.get().clone();
                    crate::ui_theme::set_os_background_blur_preference(ctx, &settings);
                    crate::ui_theme::apply_polished_style_with_options(
                        ctx,
                        &settings.ui_accent_color,
                        settings.ui_scale,
                        settings.ui_text_scale,
                    );
                    ctx.request_repaint();
                }
                if app
                    .settings_manager
                    .get()
                    .os_background_blur_preference_configured
                    && crate::app::ui::small_button(ui, "Use theme default").clicked()
                {
                    let _ = app.settings_manager.update(|settings| {
                        settings.os_background_blur_preference_configured = false;
                    });
                    let settings = app.settings_manager.get().clone();
                    crate::ui_theme::set_os_background_blur_preference(ctx, &settings);
                    crate::ui_theme::apply_polished_style_with_options(
                        ctx,
                        &settings.ui_accent_color,
                        settings.ui_scale,
                        settings.ui_text_scale,
                    );
                    ctx.request_repaint();
                }
            });
            ui.label(egui::RichText::new("Requests native backdrop effects where supported. Elsewhere, translucent surfaces depend on desktop-compositor support.").small().weak());

            let mut disable_blur_fullscreen = app
                .settings_manager
                .get()
                .disable_os_background_blur_in_fullscreen;
            if crate::ui_theme::switch(
                ui,
                &mut disable_blur_fullscreen,
                "Disable OS/DE blur or glass in fullscreen",
            ) {
                let _ = app.settings_manager.update(|settings| {
                    settings.disable_os_background_blur_in_fullscreen = disable_blur_fullscreen
                });
                crate::ui_theme::set_disable_os_background_blur_in_fullscreen(
                    ctx,
                    disable_blur_fullscreen,
                );
                let settings = app.settings_manager.get().clone();
                crate::ui_theme::apply_polished_style_with_options(
                    ctx,
                    &settings.ui_accent_color,
                    settings.ui_scale,
                    settings.ui_text_scale,
                );
                ctx.request_repaint();
            }
            ui.label(egui::RichText::new("Fullscreen uses the opaque fallback when enabled; the normal backdrop preference is restored on exit.").small().weak());

            let settings = app.settings_manager.get().clone();
            let effective_opacity = crate::ui_theme::main_view_background_opacity(&settings, ctx);
            let mut opacity_percent = (effective_opacity * 100.0).round() as i32;
            ui.horizontal(|ui| {
                ui.add_enabled_ui(crate::ui_theme::os_background_blur_enabled(ctx), |ui| {
                    let response = crate::ui_theme::labeled_slider(ui, "Main view opacity", |ui| {
                        ui.add(crate::ui_theme::BorderedSlider::new(
                            egui::Slider::new(&mut opacity_percent, 15..=100)
                                .step_by(5.0)
                                .suffix("%"),
                        ))
                    });
                    if response.changed() {
                        let opacity = (opacity_percent as f32 / 100.0).clamp(0.15, 1.0);
                        let _ = app.settings_manager.update(|settings| {
                            settings.main_view_background_opacity = opacity;
                            settings.main_view_background_opacity_preference_configured = true;
                        });
                        let updated = app.settings_manager.get().clone();
                        crate::ui_theme::set_os_background_blur_preference(ctx, &updated);
                        crate::ui_theme::apply_polished_style_with_options(
                            ctx,
                            &updated.ui_accent_color,
                            updated.ui_scale,
                            updated.ui_text_scale,
                        );
                        ctx.request_repaint();
                    }
                });
                if settings.main_view_background_opacity_preference_configured
                    && crate::app::ui::small_button(ui, "Use theme default").clicked()
                {
                    let _ = app.settings_manager.update(|settings| {
                        settings.main_view_background_opacity_preference_configured = false;
                    });
                    let updated = app.settings_manager.get().clone();
                    crate::ui_theme::set_os_background_blur_preference(ctx, &updated);
                    crate::ui_theme::apply_polished_style_with_options(
                        ctx,
                        &updated.ui_accent_color,
                        updated.ui_scale,
                        updated.ui_text_scale,
                    );
                    ctx.request_repaint();
                }
            });
            ui.label(egui::RichText::new("Lower values reveal more of the available OS/DE backdrop behind the main-view background. The active theme supplies the opacity until you override it.").small().weak());

            ui.add_space(6.0);
            ui.separator();
            super::advanced::window::render(app, ui, ctx);
        },
    );
}

fn profile_label(profile: &str) -> &'static str {
    match profile {
        "native" => "JPEG Viewer",
        "cosmic" => "COSMIC design",
        "gnome" => "GNOME / Adwaita design",
        "win98" => "Windows 98 classic",
        _ => "Automatic (detect desktop)",
    }
}

fn effective_label(profile: &str) -> &'static str {
    match profile {
        "cosmic" => "COSMIC design",
        "gnome" => "GNOME / Adwaita design",
        "win98" => "Windows 98 classic",
        _ => "JPEG Viewer",
    }
}

fn auto_hide_label(preference: &str) -> &'static str {
    match preference {
        "on" => "On",
        "off" => "Off",
        _ => "Automatic",
    }
}

fn placement_label(placement: &str) -> &'static str {
    match placement {
        "native" => "Original viewer positions",
        "floating_bottom" | "cosmic" => "Floating toolbar — bottom center",
        "floating_top" | "gnome" => "Floating toolbar — top center",
        "full_width_top" | "win98" => "Full-width toolbar — top",
        _ => "Automatic (follow theme)",
    }
}

fn menu_bar_label(preference: &str) -> &'static str {
    match preference {
        "on" => "On",
        "off" => "Off",
        _ => "Automatic (follow theme)",
    }
}
