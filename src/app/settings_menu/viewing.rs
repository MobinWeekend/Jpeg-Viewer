//! Main-view appearance, navigation, zoom, padding, and image-aware window sizing settings.
use crate::app::types::ViewerApp;
use crate::settings::AppSettings;
use eframe::egui;

/// Resolve theme-owned image viewport geometry and its stable theme ID.
pub(crate) fn theme_viewport_geometry(
    ctx: &egui::Context,
) -> (String, [f32; 4], crate::ui_theme::ThemeFitWindowPadding) {
    let tokens = crate::ui_theme::active_theme_paint_tokens(ctx);
    let theme_id = tokens
        .as_ref()
        .map(|tokens| tokens.theme_id.clone())
        .unwrap_or_else(|| "jpeg-viewer".to_owned());
    let default_padding = tokens
        .as_ref()
        .map(|tokens| tokens.image_viewport_padding)
        .unwrap_or([0.0; 4]);
    let fit_mode = tokens
        .as_ref()
        .map(|tokens| tokens.fit_window_padding)
        .unwrap_or(crate::ui_theme::ThemeFitWindowPadding::None);
    (theme_id, default_padding, fit_mode)
}

/// Resolve the user's padding mode over the active theme's declared defaults.
pub(crate) fn effective_padding(
    settings: &AppSettings,
    theme_id: &str,
    theme_default: [f32; 4],
) -> [f32; 4] {
    match settings.view_padding_mode.as_str() {
        "custom" => settings
            .view_padding_custom
            .map(|value| value.clamp(0.0, 400.0)),
        "fine_tune" => {
            let adjustment = settings
                .view_padding_fine_tune
                .get(theme_id)
                .copied()
                .unwrap_or([0.0; 4]);
            std::array::from_fn(|index| {
                (theme_default[index] + adjustment[index]).clamp(0.0, 400.0)
            })
        }
        _ => theme_default.map(|value| value.clamp(0.0, 400.0)),
    }
}

/// Apply the active theme's generic fit-window padding policy.
pub(crate) fn apply_fit_window_padding(
    padding: [f32; 4],
    mode: crate::ui_theme::ThemeFitWindowPadding,
    at_fit_zoom: bool,
) -> [f32; 4] {
    match mode {
        crate::ui_theme::ThemeFitWindowPadding::None if at_fit_zoom => [0.0; 4],
        crate::ui_theme::ThemeFitWindowPadding::None
        | crate::ui_theme::ThemeFitWindowPadding::All => padding,
        crate::ui_theme::ThemeFitWindowPadding::TopOnly => [padding[0], 0.0, 0.0, 0.0],
    }
}

fn render_list_end(app: &mut ViewerApp, ui: &mut egui::Ui) {
    let settings = app.settings_manager.get();
    let (mut repeat, mut sound) = (settings.browse_repeat, settings.list_end_sound);
    let before = (repeat, sound);
    ui.horizontal_wrapped(|ui| {
        ui.label("At the end of the Browse list");
        ui.selectable_value(&mut repeat, true, "Repeat the list");
        ui.selectable_value(&mut repeat, false, "Do nothing");
    });
    ui.checkbox(&mut sound, "Play a notice sound when navigating past either end");
    if (repeat, sound) != before {
        let _ = app.settings_manager.update(|settings| {
            settings.browse_repeat = repeat;
            settings.list_end_sound = sound;
        });
    }
}

pub fn render(app: &mut ViewerApp, ui: &mut egui::Ui, ctx: &egui::Context) {
    ui.add_space(4.0);
    render_main_view_background(app, ui);
    ui.separator();
    render_navigation_options(app, ui, ctx);
    render_list_end(app, ui);
    ui.separator();
    render_image_fit_mode(app, ui, ctx);
    ui.separator();
    crate::app::settings_menu::section(
        ui,
        "viewing_transparency",
        crate::app::ui::SvgIcon::Image,
        "Transparency",
        true,
        |ui| render_transparency(app, ui),
    );
    ui.separator();
    crate::app::settings_menu::settings_search_anchor(ui, "viewing_zoom_sensitivity", |ui| {
        crate::app::settings_menu::section(
            ui,
            "viewing_zoom_sensitivity",
            crate::app::ui::SvgIcon::Input,
            "Zoom sensitivity",
            true,
            |ui| render_zoom_step(app, ui),
        );
    });
    ui.separator();
    crate::app::settings_menu::section(
        ui,
        "viewing_image_navigation",
        crate::app::ui::SvgIcon::NavigationNext,
        "Image navigation",
        true,
        |ui| render_image_navigation(app, ui),
    );
    ui.separator();
    crate::app::settings_menu::section(
        ui,
        "viewing_padding",
        crate::app::ui::SvgIcon::Layout,
        "Padding",
        true,
        |ui| render_padding(app, ui, ctx),
    );
    ui.separator();
    crate::app::settings_menu::section(
        ui,
        "viewing_window_sizing",
        crate::app::ui::SvgIcon::WindowFrame,
        "Window sizing",
        true,
        |ui| render_window_sizing(app, ui, ctx),
    );
}

fn render_main_view_background(app: &mut ViewerApp, ui: &mut egui::Ui) {
    crate::app::settings_menu::section(
        ui,
        "viewing_main_view",
        crate::app::ui::SvgIcon::Viewing,
        "Main view",
        true,
        |ui| {
            ui.add_space(4.0);
            let settings = app.settings_manager.get().clone();
            let mut background = settings.main_view_background.clone();
            ui.horizontal(|ui| {
                ui.label(egui::RichText::new("Background").strong());
                // The colour box shares this row, so keep room for it.
                let is_custom = background.starts_with("custom:#");
                let color_box = if is_custom {
                    ui.spacing().interact_size.x + ui.spacing().item_spacing.x
                } else {
                    0.0
                };
                let custom_value = if is_custom {
                    background.clone()
                } else {
                    "custom:#202020".to_owned()
                };
                egui::ComboBox::from_id_salt("main_view_background")
                    .selected_text(if background.starts_with("custom:#") {
                        "Custom"
                    } else if background == "light" {
                        "Light"
                    } else if background == "theme" {
                        "Follow theme"
                    } else {
                        "Dark"
                    })
                    .width((ui.available_width() - 8.0 - color_box).max(80.0))
                    .show_ui(ui, |ui| {
                        ui.selectable_value(&mut background, "theme".to_string(), "Follow theme");
                        ui.selectable_value(&mut background, "dark".to_string(), "Dark");
                        ui.selectable_value(&mut background, "light".to_string(), "Light");
                        ui.selectable_value(&mut background, custom_value, "Custom");
                    });
                if background.starts_with("custom:#") {
                    let mut color = super::general::parse_setting_color(&background);
                    if ui.color_edit_button_srgba(&mut color).changed() {
                        background = format!(
                            "custom:#{:02X}{:02X}{:02X}",
                            color.r(),
                            color.g(),
                            color.b()
                        );
                    }
                }
            });
            if background != settings.main_view_background {
                let _ = app.settings_manager.update(|settings| {
                    settings.main_view_background = background;
                });
            }
        },
    );
}

fn render_navigation_options(app: &mut ViewerApp, ui: &mut egui::Ui, ctx: &egui::Context) {
    crate::app::settings_menu::section(
        ui,
        "viewing_navigation",
        crate::app::ui::SvgIcon::Viewing,
        "Navigation",
        true,
        |ui| {
            ui.add_space(4.0);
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

            ui.add_space(6.0);
            ui.separator();
            ui.label(egui::RichText::new("Navigation UI elements").strong());
            let settings = app.settings_manager.get().clone();
            let mut show_side_buttons =
                crate::ui_theme::side_navigation_buttons_enabled(&settings, ctx);
            ui.horizontal(|ui| {
                if crate::ui_theme::switch(
                    ui,
                    &mut show_side_buttons,
                    "Previous / next side buttons",
                ) {
                    let _ = app.settings_manager.update(|settings| {
                        settings.show_side_navigation_buttons = show_side_buttons;
                        settings.show_side_navigation_buttons_preference_configured = true;
                    });
                    ctx.request_repaint();
                }
                if settings.show_side_navigation_buttons_preference_configured
                    && crate::app::ui::small_button(ui, "Use theme default").clicked()
                {
                    let _ = app.settings_manager.update(|settings| {
                        settings.show_side_navigation_buttons_preference_configured = false;
                    });
                    ctx.request_repaint();
                }
            });
            let mut show_slideshow_navigation =
                crate::ui_theme::slideshow_navigation_buttons_enabled(&settings, ctx);
            ui.horizontal(|ui| {
                if crate::ui_theme::switch(
                    ui,
                    &mut show_slideshow_navigation,
                    "Previous / next beside slideshow",
                ) {
                    let _ = app.settings_manager.update(|settings| {
                        settings.show_slideshow_navigation_buttons = show_slideshow_navigation;
                        settings.show_slideshow_navigation_buttons_preference_configured = true;
                    });
                    ctx.request_repaint();
                }
                if settings.show_slideshow_navigation_buttons_preference_configured
                    && crate::app::ui::small_button(ui, "Use theme default").clicked()
                {
                    let _ = app.settings_manager.update(|settings| {
                        settings.show_slideshow_navigation_buttons_preference_configured = false;
                    });
                    ctx.request_repaint();
                }
            });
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
                    if !crate::ui_theme::navigation_metadata_enabled(
                        app.settings_manager.get(),
                        ctx,
                    ) {
                        app.file_metadata_open = false;
                    }
                    ctx.request_repaint();
                }
            });

            let settings = app.settings_manager.get().clone();
            let mut show_counter =
                crate::ui_theme::navigation_image_counter_enabled(&settings, ctx);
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
            ui.label(
                egui::RichText::new(
                    "These options independently control the metadata button and the current/total image counter in the navigation UI. The active theme supplies their defaults until you change them.",
                )
                .small()
                .weak(),
            );
        },
    );
}

fn render_transparency(app: &mut ViewerApp, ui: &mut egui::Ui) {
    let settings = app.settings_manager.get().clone();
    let mut checker = settings.show_alpha_checkerboard;
    if crate::ui_theme::switch(ui, &mut checker, "Show transparency checkerboard") {
        let _ = app
            .settings_manager
            .update(|value| value.show_alpha_checkerboard = checker);
    }

    let settings = app.settings_manager.get().clone();
    let mut checker_size = settings.alpha_checkerboard_size;
    crate::ui_theme::labeled_slider(ui, "Checker size", |ui| {
        ui.add(crate::ui_theme::BorderedSlider::new(
            egui::Slider::new(&mut checker_size, 12.0..=64.0).step_by(2.0),
        ))
    });
    let mut checker_brightness = settings.alpha_checkerboard_brightness;
    crate::ui_theme::labeled_slider(ui, "Checker brightness", |ui| {
        ui.add(crate::ui_theme::BorderedSlider::new(
            egui::Slider::new(&mut checker_brightness, 0.25..=1.5).step_by(0.05),
        ))
    });
    if checker_size != settings.alpha_checkerboard_size
        || checker_brightness != settings.alpha_checkerboard_brightness
    {
        let _ = app.settings_manager.update(|value| {
            value.alpha_checkerboard_size = checker_size;
            value.alpha_checkerboard_brightness = checker_brightness;
        });
    }
    ui.label(
        egui::RichText::new("The checkerboard is drawn behind images with transparent pixels. Size controls the square dimensions; brightness adjusts the contrast between the two shades.")
            .small()
            .weak(),
    );
}

fn render_image_fit_mode(app: &mut ViewerApp, ui: &mut egui::Ui, ctx: &egui::Context) {
    crate::app::settings_menu::settings_search_anchor(ui, "viewing_fit_mode", |ui| {
        crate::app::settings_menu::subsection_heading(
            ui,
            crate::app::ui::SvgIcon::Fit,
            "Image fit",
        );
        let settings = app.settings_manager.get().clone();
        let mut mode = settings.image_fit_mode.clone();
        ui.vertical(|ui| {
            ui.radio_value(&mut mode, "all".to_owned(), "Fit images to Window");
            ui.label(
                egui::RichText::new("Scales both large and small images to fit the available window area.")
                    .small()
                    .weak(),
            );
            ui.add_space(4.0);
            ui.radio_value(
                &mut mode,
                "big_only".to_owned(),
                "Fit only big images to Window",
            );
            ui.label(
                egui::RichText::new("Only shrinks images that are larger than the available area. Smaller images stay at their original size. This is the default behavior.")
                    .small()
                    .weak(),
            );
        });
        if mode != settings.image_fit_mode {
            let _ = app
                .settings_manager
                .update(|value| value.image_fit_mode = mode.clone());
            if !app.image_entries.is_empty() {
                app.b_fit_to_window = true;
            }
            ctx.request_repaint();
        }
    });
}

fn render_zoom_step(app: &mut ViewerApp, ui: &mut egui::Ui) {
    let mut step_mouse_right_button = app
        .settings_manager
        .get()
        .zoom_step_mouse_right_button
        .clamp(1.05, 2.0);
    let step_label = format!(
        "Right mouse button · Change per step (+{:.0}%)",
        (step_mouse_right_button - 1.0) * 100.0
    );
    crate::ui_theme::labeled_slider(ui, step_label, |ui| {
        ui.add(crate::ui_theme::BorderedSlider::new(
            egui::Slider::new(&mut step_mouse_right_button, 1.05..=2.0).step_by(0.05),
        ))
    });
    if (step_mouse_right_button - app.settings_manager.get().zoom_step_mouse_right_button).abs()
        > f32::EPSILON
    {
        let _ = app
            .settings_manager
            .update(|settings| settings.zoom_step_mouse_right_button = step_mouse_right_button);
    }

    let mut step_mouse_wheel = app
        .settings_manager
        .get()
        .zoom_step_mouse_wheel
        .clamp(1.05, 2.0);
    let step_label = format!(
        "Mouse wheel · Change per step (+{:.0}%)",
        (step_mouse_wheel - 1.0) * 100.0
    );
    crate::ui_theme::labeled_slider(ui, step_label, |ui| {
        ui.add(crate::ui_theme::BorderedSlider::new(
            egui::Slider::new(&mut step_mouse_wheel, 1.05..=2.0).step_by(0.05),
        ))
    });
    if (step_mouse_wheel - app.settings_manager.get().zoom_step_mouse_wheel).abs() > f32::EPSILON {
        let _ = app
            .settings_manager
            .update(|settings| settings.zoom_step_mouse_wheel = step_mouse_wheel);
    }

    let mut step_keyboard = app
        .settings_manager
        .get()
        .zoom_step_keyboard
        .clamp(1.05, 2.0);
    let step_label = format!(
        "Keyboard · Change per step (+{:.0}%)",
        (step_keyboard - 1.0) * 100.0
    );
    crate::ui_theme::labeled_slider(ui, step_label, |ui| {
        ui.add(crate::ui_theme::BorderedSlider::new(
            egui::Slider::new(&mut step_keyboard, 1.05..=2.0).step_by(0.05),
        ))
    });
    if (step_keyboard - app.settings_manager.get().zoom_step_keyboard).abs() > f32::EPSILON {
        let _ = app
            .settings_manager
            .update(|settings| settings.zoom_step_keyboard = step_keyboard);
    }

    ui.label(
        egui::RichText::new(
            "Used by keyboard zoom, mouse-wheel zoom, and right-button drag sensitivity.",
        )
        .small()
        .weak(),
    );
}

fn render_image_navigation(app: &mut ViewerApp, ui: &mut egui::Ui) {
    crate::app::settings_menu::subsection_heading(
        ui,
        crate::app::ui::SvgIcon::FillWidth,
        "Tall images",
    );
    let mut tall_ratio = app.settings_manager.get().tall_image_ratio;
    let tall_label = format!("Tall image · Height at least {tall_ratio:.1}× the width");
    crate::ui_theme::labeled_slider(ui, tall_label, |ui| {
        ui.add(crate::ui_theme::BorderedSlider::new(
            egui::Slider::new(&mut tall_ratio, 1.5..=10.0).step_by(0.1),
        ))
    });
    if (tall_ratio - app.settings_manager.get().tall_image_ratio).abs() > f32::EPSILON {
        let _ = app
            .settings_manager
            .update(|settings| settings.tall_image_ratio = tall_ratio);
    }

    let mut percent = (app.settings_manager.get().long_scroll_fraction * 100.0).round();
    let before = percent;
    let step_label = format!("Scroll step · {percent:.0}% of the window per wheel notch");
    crate::ui_theme::labeled_slider(ui, step_label, |ui| {
        ui.add(crate::ui_theme::BorderedSlider::new(
            egui::Slider::new(&mut percent, 10.0..=100.0)
                .step_by(1.0)
                .show_value(false),
        ))
    });
    if percent != before {
        let _ = app
            .settings_manager
            .update(|settings| settings.long_scroll_fraction = percent / 100.0);
    }
    ui.label(
        egui::RichText::new(
            "Tall images get scrolling controls and a top preview in Masonry. \
             Very wide images use the same ratio.",
        )
        .small()
        .weak(),
    );
}

fn render_padding(app: &mut ViewerApp, ui: &mut egui::Ui, ctx: &egui::Context) {
    ui.label(egui::RichText::new("Padding").strong());
    let settings = app.settings_manager.get().clone();
    let (theme_id, defaults, _) = theme_viewport_geometry(ctx);
    ui.label(
        egui::RichText::new(format!(
            "Theme defaults — Top: {:.0}, Right: {:.0}, Bottom: {:.0}, Left: {:.0} pt",
            defaults[0], defaults[1], defaults[2], defaults[3]
        ))
        .small()
        .weak(),
    );
    let effective = effective_padding(&settings, &theme_id, defaults);
    ui.label(
        egui::RichText::new(format!(
            "Current padding — Top: {:.0}, Right: {:.0}, Bottom: {:.0}, Left: {:.0} pt",
            effective[0], effective[1], effective[2], effective[3]
        ))
        .small()
        .strong(),
    );

    let mut mode = settings.view_padding_mode.clone();
    egui::ComboBox::from_id_salt("view_padding_mode")
        .selected_text(match mode.as_str() {
            "fine_tune" => "Fine-tune current theme",
            "custom" => "Use custom padding",
            _ => "Use theme defaults",
        })
        .width((ui.available_width() - 8.0).max(80.0))
        .show_ui(ui, |ui| {
            ui.selectable_value(&mut mode, "look".to_owned(), "Use theme defaults");
            ui.selectable_value(&mut mode, "fine_tune".to_owned(), "Fine-tune current theme");
            ui.selectable_value(&mut mode, "custom".to_owned(), "Use custom padding");
        });
    if mode != settings.view_padding_mode {
        let _ = app
            .settings_manager
            .update(|value| value.view_padding_mode = mode.clone());
    }

    let current = app.settings_manager.get().clone();
    match current.view_padding_mode.as_str() {
        "fine_tune" => {
            let mut values = current
                .view_padding_fine_tune
                .get(&theme_id)
                .copied()
                .unwrap_or([0.0; 4]);
            ui.label(
                egui::RichText::new("Adjustments are saved separately for each theme.")
                    .small()
                    .weak(),
            );
            let labels = ["Top", "Right", "Bottom", "Left"];
            let mut changed = false;
            for index in 0..4 {
                // Build the label before borrowing this element mutably for the slider.
                let label = format!("{} ({:+.0} pt)", labels[index], values[index]);
                crate::ui_theme::labeled_slider(ui, label, |ui| {
                    ui.add(crate::ui_theme::BorderedSlider::new(
                        egui::Slider::new(&mut values[index], -100.0..=100.0).step_by(1.0),
                    ))
                });
                changed |= (values[index]
                    - current
                        .view_padding_fine_tune
                        .get(&theme_id)
                        .copied()
                        .unwrap_or([0.0; 4])[index])
                    .abs()
                    > f32::EPSILON;
            }
            if changed {
                let _ = app.settings_manager.update(|settings| {
                    settings
                        .view_padding_fine_tune
                        .insert(theme_id.clone(), values);
                });
            }
        }
        "custom" => {
            let mut values = current.view_padding_custom;
            let labels = ["Top", "Right", "Bottom", "Left"];
            let mut changed = false;
            for index in 0..4 {
                // Avoid reading `values[index]` while the slider holds its mutable borrow.
                let label = format!("{} ({:.0} pt)", labels[index], values[index]);
                changed |= crate::ui_theme::labeled_slider(ui, label, |ui| {
                    ui.add(crate::ui_theme::BorderedSlider::new(
                        egui::Slider::new(&mut values[index], 0.0..=300.0).step_by(1.0),
                    ))
                })
                .changed();
            }
            if changed {
                let _ = app
                    .settings_manager
                    .update(|settings| settings.view_padding_custom = values);
            }
        }
        _ => {
            ui.label(egui::RichText::new("Padding follows the active theme. Navigation controls float above the image and do not reserve viewport space.").small().weak());
        }
    }
}

fn render_window_sizing(app: &mut ViewerApp, ui: &mut egui::Ui, ctx: &egui::Context) {
    ui.label(egui::RichText::new("Window sizing").strong());
    let settings = app.settings_manager.get().clone();
    let mut enabled = settings.fit_window_to_image;
    if crate::ui_theme::switch(ui, &mut enabled, "Automatically fit window to each image") {
        let _ = app
            .settings_manager
            .update(|value| value.fit_window_to_image = enabled);
        if enabled {
            app.request_wrap_window_around_image(ctx);
        }
    }
    ui.label(
        egui::RichText::new(
            "The window resizes when a new image is displayed. This only applies in windowed mode.",
        )
        .small()
        .weak(),
    );

    let monitors = crate::platform::monitors::available_monitors();
    let current_window_rect =
        ctx.input_for(egui::ViewportId::ROOT, |input| input.viewport().outer_rect);
    let current_monitor = crate::platform::monitors::resolve_default_monitor_at(
        &monitors,
        crate::platform::monitors::CURRENT_WINDOW_MONITOR,
        current_window_rect,
    );
    let fallback_monitor = crate::platform::monitors::resolve_default_monitor(&monitors, "primary");
    let preferred_monitor_available = crate::platform::monitors::preferred_monitor_is_available(
        &monitors,
        &settings.window_default_monitor,
    );
    let monitor_label = match settings.window_default_monitor.as_str() {
        crate::platform::monitors::CURRENT_WINDOW_MONITOR => current_monitor
            .map(|monitor| format!("Current window position · {}", monitor.display_label()))
            .unwrap_or_else(|| "Current window position".to_owned()),
        "primary" => fallback_monitor
            .map(|monitor| {
                if monitor.is_primary {
                    monitor.display_label()
                } else {
                    format!("System default · {}", monitor.display_label())
                }
            })
            .unwrap_or_else(|| "Primary monitor (system default)".to_owned()),
        _ => monitors
            .iter()
            .find(|monitor| monitor.id == settings.window_default_monitor)
            .map(|monitor| monitor.display_label())
            .unwrap_or_else(|| {
                let fallback_name = fallback_monitor
                    .map(|monitor| monitor.name.as_str())
                    .unwrap_or("system default");
                format!("Saved monitor unavailable · using {fallback_name}")
            }),
    };
    ui.label(egui::RichText::new("Default monitor").strong());
    let mut default_monitor = settings.window_default_monitor.clone();
    egui::ComboBox::from_id_salt("window_default_monitor")
        .selected_text(monitor_label)
        .width((ui.available_width() - 8.0).max(80.0))
        .show_ui(ui, |ui| {
            let current_label = current_monitor
                .map(|monitor| format!("Current window position · {}", monitor.display_label()))
                .unwrap_or_else(|| "Current window position".to_owned());
            ui.selectable_value(
                &mut default_monitor,
                crate::platform::monitors::CURRENT_WINDOW_MONITOR.to_owned(),
                current_label,
            );
            ui.selectable_value(
                &mut default_monitor,
                "primary".to_owned(),
                "Primary monitor (system default)",
            );
            for monitor in &monitors {
                ui.selectable_value(
                    &mut default_monitor,
                    monitor.id.clone(),
                    monitor.display_label(),
                );
            }
            if !preferred_monitor_available {
                ui.selectable_value(
                    &mut default_monitor,
                    settings.window_default_monitor.clone(),
                    format!("Unavailable · {}", settings.window_default_monitor),
                );
            }
        });
    if default_monitor != settings.window_default_monitor {
        let _ = app
            .settings_manager
            .update(|value| value.window_default_monitor = default_monitor.clone());
    }
    ui.label(
        egui::RichText::new(
            "Current window position selects the monitor with the largest overlap with this window. If no overlap can be determined, the primary monitor is used, then the first available display. A specifically selected disconnected monitor also falls back to the primary display until it reconnects.",
        )
        .small()
        .weak(),
    );

    let mut limit = settings.fit_window_limit.clone();
    egui::ComboBox::from_id_salt("fit_window_limit")
        .selected_text(if limit == "custom" {
            "Custom minimum and maximum"
        } else {
            "Monitor size"
        })
        .width((ui.available_width() - 8.0).max(80.0))
        .show_ui(ui, |ui| {
            ui.selectable_value(&mut limit, "monitor".to_owned(), "Monitor size");
            ui.selectable_value(
                &mut limit,
                "custom".to_owned(),
                "Custom minimum and maximum",
            );
        });
    if limit != settings.fit_window_limit {
        let _ = app
            .settings_manager
            .update(|value| value.fit_window_limit = limit.clone());
    }

    if limit == "custom" {
        let mut min_width = settings.fit_window_min_width.max(512.0);
        let mut max_width = settings.fit_window_max_width.max(min_width);
        let mut min_height = settings.fit_window_min_height.max(512.0);
        let mut max_height = settings.fit_window_max_height.max(min_height);
        ui.label("Window width (logical points)");
        let min_width_changed = ui
            .horizontal(|ui| {
                ui.label("Min");
                ui.add(
                    egui::DragValue::new(&mut min_width)
                        .range(512.0..=8192.0)
                        .speed(8.0),
                )
                .changed()
            })
            .inner;
        ui.horizontal(|ui| {
            ui.label("Max");
            ui.add(
                egui::DragValue::new(&mut max_width)
                    .range(512.0..=16384.0)
                    .speed(8.0),
            );
        });
        ui.label("Window height (logical points)");
        let min_height_changed = ui
            .horizontal(|ui| {
                ui.label("Min");
                ui.add(
                    egui::DragValue::new(&mut min_height)
                        .range(512.0..=8192.0)
                        .speed(8.0),
                )
                .changed()
            })
            .inner;
        ui.horizontal(|ui| {
            ui.label("Max");
            ui.add(
                egui::DragValue::new(&mut max_height)
                    .range(512.0..=16384.0)
                    .speed(8.0),
            );
        });
        if min_width > max_width {
            if min_width_changed {
                max_width = min_width;
            } else {
                min_width = max_width;
            }
        }
        if min_height > max_height {
            if min_height_changed {
                max_height = min_height;
            } else {
                min_height = max_height;
            }
        }
        if min_width != settings.fit_window_min_width
            || max_width != settings.fit_window_max_width
            || min_height != settings.fit_window_min_height
            || max_height != settings.fit_window_max_height
        {
            let _ = app.settings_manager.update(|value| {
                value.fit_window_min_width = min_width;
                value.fit_window_max_width = max_width;
                value.fit_window_min_height = min_height;
                value.fit_window_max_height = max_height;
            });
        }
    } else {
        let mut offset = settings.fit_window_monitor_offset.clamp(0.0, 4096.0);
        let changed = ui
            .horizontal(|ui| {
                ui.label("Monitor edge padding");
                ui.add(
                    egui::DragValue::new(&mut offset)
                        .range(0.0..=4096.0)
                        .speed(4.0)
                        .fixed_decimals(0)
                        .suffix(" pt"),
                )
                .changed()
            })
            .inner;
        if changed || offset != settings.fit_window_monitor_offset {
            let _ = app
                .settings_manager
                .update(|value| value.fit_window_monitor_offset = offset);
        }
        ui.label(
            egui::RichText::new(
                "Padding is applied equally to all four edges of the selected monitor. For example, 100 pt leaves a usable area inset by 100 pt on every side. The minimum window size remains 512 × 512 pt.",
            )
            .small()
            .weak(),
        );
    }

    let mut preserve = settings.fit_window_preserve_aspect;
    if crate::ui_theme::switch(
        ui,
        &mut preserve,
        "Preserve image aspect ratio when constrained",
    ) {
        let _ = app
            .settings_manager
            .update(|value| value.fit_window_preserve_aspect = preserve);
    }
    let mut centered = settings.fit_window_center;
    if crate::ui_theme::switch(ui, &mut centered, "Keep window centered after resizing") {
        let _ = app
            .settings_manager
            .update(|value| value.fit_window_center = centered);
    }
    ui.label(
        egui::RichText::new("Quick command: View → Wrap Window Around Image · Ctrl + Alt + W")
            .small()
            .weak(),
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn theme_padding_defaults_and_fine_tuning_are_independent_per_theme() {
        let mut settings = AppSettings::default();
        settings.view_padding_mode = "fine_tune".to_owned();
        settings
            .view_padding_fine_tune
            .insert("custom-theme".to_owned(), [2.0, -3.0, 4.0, -5.0]);
        let actual = effective_padding(&settings, "custom-theme", [20.0, 30.0, 40.0, 50.0]);
        assert_eq!(actual, [22.0, 27.0, 44.0, 45.0]);
        let other = effective_padding(&settings, "another-theme", [1.0, 2.0, 3.0, 4.0]);
        assert_eq!(other, [1.0, 2.0, 3.0, 4.0]);
    }

    #[test]
    fn custom_padding_overrides_theme_defaults() {
        let mut settings = AppSettings::default();
        settings.view_padding_mode = "custom".to_owned();
        settings.view_padding_custom = [9.0, 8.0, 7.0, 6.0];
        assert_eq!(
            effective_padding(&settings, "cosmic", [64.0, 12.0, 12.0, 12.0]),
            [9.0, 8.0, 7.0, 6.0]
        );
    }

    #[test]
    fn fit_window_padding_policies_are_generic() {
        let padding = [64.0, 12.0, 12.0, 12.0];
        assert_eq!(
            apply_fit_window_padding(padding, crate::ui_theme::ThemeFitWindowPadding::None, true),
            [0.0; 4],
        );
        assert_eq!(
            apply_fit_window_padding(padding, crate::ui_theme::ThemeFitWindowPadding::None, false),
            padding,
        );
        assert_eq!(
            apply_fit_window_padding(
                padding,
                crate::ui_theme::ThemeFitWindowPadding::TopOnly,
                false
            ),
            [64.0, 0.0, 0.0, 0.0],
        );
        assert_eq!(
            apply_fit_window_padding(padding, crate::ui_theme::ThemeFitWindowPadding::All, true),
            padding,
        );
    }
}
