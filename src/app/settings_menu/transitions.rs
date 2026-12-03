//! Independent transition-effect settings for manual viewer navigation and slideshow playback.

use crate::app::types::ViewerApp;
use eframe::egui;

const EFFECTS: [(&str, &str); 8] = [
    ("none", "Instant"),
    ("fade", "Fade"),
    ("slide", "Slide"),
    ("dial-up", "Dial-up"),
    ("cyberpunk-glitch", "Cyberpunk glitch"),
    ("dissolve-blocks", "Dissolve to blocks"),
    ("dither-gradient", "Dithering gradient fade"),
    ("random", "Random"),
];

fn effect_label(effect: &str) -> &'static str {
    EFFECTS
        .iter()
        .find_map(|(key, label)| (*key == effect).then_some(*label))
        .unwrap_or("Instant")
}

fn render_effect_parameters(
    ui: &mut egui::Ui,
    id: &'static str,
    effect: &str,
    duration_ms: &mut u64,
    direction: &mut String,
    dither_direction: &mut String,
    glitch_strength: &mut f32,
    block_size: &mut u32,
    dither_size: &mut u32,
    dialup_kbps: &mut u32,
) -> bool {
    let mut changed = false;
    if effect == "none" {
        ui.label(
            egui::RichText::new("The next or previous image appears immediately.")
                .small()
                .weak(),
        );
        return false;
    }

    if effect == "dial-up" {
        changed |= crate::ui_theme::labeled_slider(ui, "Connection speed", |ui| {
            ui.add(crate::ui_theme::BorderedSlider::new(
                egui::Slider::new(dialup_kbps, 1..=56).suffix(" kbps"),
            ))
        })
        .changed();
        ui.label(
            egui::RichText::new(
                "Reveals the incoming image in horizontal strips. Lower speeds take longer.",
            )
            .small()
            .weak(),
        );
        return changed;
    }

    changed |= crate::ui_theme::labeled_slider(ui, "Duration", |ui| {
        ui.add(crate::ui_theme::BorderedSlider::new(
            egui::Slider::new(duration_ms, 100..=3000).suffix(" ms"),
        ))
    })
    .changed();

    match effect {
        "slide" => {
            ui.horizontal(|ui| {
                ui.label("Movement axis:");
                egui::ComboBox::from_id_salt((id, "slide_direction"))
                    .selected_text(direction_label(direction))
                    .show_ui(ui, |ui| {
                        changed |= ui
                            .selectable_value(direction, "horizontal".to_owned(), "Horizontal")
                            .changed();
                        changed |= ui
                            .selectable_value(direction, "vertical".to_owned(), "Vertical")
                            .changed();
                    });
            });
            ui.label(
                egui::RichText::new(
                    "Next enters from the right or bottom; previous enters from the left or top.",
                )
                .small()
                .weak(),
            );
        }
        "cyberpunk-glitch" => {
            changed |= crate::ui_theme::labeled_slider(ui, "Glitch intensity", |ui| {
                ui.add(crate::ui_theme::BorderedSlider::new(
                    egui::Slider::new(glitch_strength, 10.0..=100.0).suffix("%"),
                ))
            })
            .changed();
        }
        "dissolve-blocks" => {
            changed |= crate::ui_theme::labeled_slider(ui, "Largest block size", |ui| {
                ui.add(crate::ui_theme::BorderedSlider::new(
                    egui::Slider::new(block_size, 8..=160),
                ))
            })
            .changed();
            ui.label(
                egui::RichText::new(
                    "Reveals nested large, medium and small squares. Higher values allow a wider range of larger outer blocks while retaining fine square details.",
                )
                .small()
                .weak(),
            );
        }
        "dither-gradient" => {
            changed |= crate::ui_theme::labeled_slider(ui, "Circle size", |ui| {
                ui.add(crate::ui_theme::BorderedSlider::new(
                    egui::Slider::new(dither_size, 4..=32),
                ))
            })
            .changed();
            ui.label(
                egui::RichText::new(
                    "Reveals the incoming image through circular dither cells. Smaller values create finer circles; larger values create larger circles.",
                )
                .small()
                .weak(),
            );
            ui.horizontal(|ui| {
                ui.label("Forward reveal direction:");
                egui::ComboBox::from_id_salt((id, "dither_direction"))
                    .selected_text(if dither_direction == "right" {
                        "Right to left on Next"
                    } else {
                        "Left to right on Next"
                    })
                    .show_ui(ui, |ui| {
                        changed |= ui
                            .selectable_value(
                                dither_direction,
                                "left".to_owned(),
                                "Left to right on Next",
                            )
                            .changed();
                        changed |= ui
                            .selectable_value(
                                dither_direction,
                                "right".to_owned(),
                                "Right to left on Next",
                            )
                            .changed();
                    });
            });
            ui.label(
                egui::RichText::new(
                    "Previous navigation automatically reverses the reveal direction.",
                )
                    .small()
                    .weak(),
            );
        }
        // Fade and Random use the duration control. Random chooses a stable
        // effect for each image, so its specific controls are shared with the
        // individual effect options rather than introducing a second profile.
        _ => {}
    }

    changed
}

fn direction_label(direction: &str) -> &'static str {
    match direction {
        "vertical" => "Vertical",
        _ => "Horizontal",
    }
}

fn render_transition_profile(app: &mut ViewerApp, ui: &mut egui::Ui, slideshow: bool) {
    let snapshot = app.settings_manager.get().clone();
    let (
        mut effect,
        mut duration,
        mut direction,
        mut dither_direction,
        mut glitch,
        mut block,
        mut dither,
        mut dialup,
    ) =
        if slideshow {
            (
                app.slideshow_transition.clone(),
                snapshot.slideshow_transition_duration_ms,
                snapshot.slideshow_transition_direction.clone(),
                snapshot.slideshow_transition_dither_direction.clone(),
                snapshot.slideshow_transition_glitch_strength,
                snapshot.slideshow_transition_block_size,
                snapshot.slideshow_transition_dither_size,
                snapshot.slideshow_transition_dialup_kbps,
            )
        } else {
            (
                app.main_view_transition.clone(),
                snapshot.main_view_transition_duration_ms,
                snapshot.main_view_transition_direction.clone(),
                snapshot.main_view_transition_dither_direction.clone(),
                snapshot.main_view_transition_glitch_strength,
                snapshot.main_view_transition_block_size,
                snapshot.main_view_transition_dither_size,
                snapshot.main_view_transition_dialup_kbps,
            )
        };

    let mut changed = false;
    ui.horizontal(|ui| {
        ui.label("Transition effect:");
        egui::ComboBox::from_id_salt(if slideshow {
            "slideshow_navigation_transition_effect"
        } else {
            "main_view_navigation_transition_effect"
        })
        .selected_text(effect_label(&effect))
        .width(190.0)
        .show_ui(ui, |ui| {
            for (key, label) in EFFECTS {
                changed |= ui.selectable_value(&mut effect, key.to_owned(), label).changed();
            }
        });
    });

    changed |= render_effect_parameters(
        ui,
        if slideshow {
            "slideshow_transition_profile"
        } else {
            "main_view_transition_profile"
        },
        &effect,
        &mut duration,
        &mut direction,
        &mut dither_direction,
        &mut glitch,
        &mut block,
        &mut dither,
        &mut dialup,
    );

    if changed {
        let _ = app.settings_manager.update(|settings| {
            if slideshow {
                settings.slideshow_transition = effect.clone();
                settings.slideshow_transition_duration_ms = duration.clamp(100, 3000);
                settings.slideshow_transition_direction = direction.clone();
                settings.slideshow_transition_dither_direction = dither_direction.clone();
                settings.slideshow_transition_glitch_strength = glitch.clamp(10.0, 100.0);
                settings.slideshow_transition_block_size = block.clamp(8, 160);
                settings.slideshow_transition_dither_size = dither.clamp(4, 32);
                settings.slideshow_transition_dialup_kbps = dialup.clamp(1, 56);
            } else {
                settings.main_view_transition = effect.clone();
                settings.main_view_transition_duration_ms = duration.clamp(100, 3000);
                settings.main_view_transition_direction = direction.clone();
                settings.main_view_transition_dither_direction = dither_direction.clone();
                settings.main_view_transition_glitch_strength = glitch.clamp(10.0, 100.0);
                settings.main_view_transition_block_size = block.clamp(8, 160);
                settings.main_view_transition_dither_size = dither.clamp(4, 32);
                settings.main_view_transition_dialup_kbps = dialup.clamp(1, 56);
            }
        });
        if slideshow {
            app.slideshow_transition = effect;
        } else {
            app.main_view_transition = effect;
        }
    }
}

pub fn render(app: &mut ViewerApp, ui: &mut egui::Ui, _ctx: &egui::Context) {
    ui.vertical(|ui| {
        ui.add_space(4.0);
        crate::app::settings_menu::section(
            ui,
            "navigation_main_view_transition",
            crate::app::ui::SvgIcon::Transition,
            "Main view",
            true,
            |ui| {
                render_transition_profile(app, ui, false);
                ui.label(
                    egui::RichText::new(
                        "Used for manual next/previous navigation in the main image viewer.",
                    )
                    .small()
                    .weak(),
                );
            },
        );
        ui.separator();
        crate::app::settings_menu::section(
            ui,
            "navigation_slideshow_transition",
            crate::app::ui::SvgIcon::Slideshow,
            "Slideshow",
            true,
            |ui| {
                render_transition_profile(app, ui, true);
                ui.label(
                    egui::RichText::new(
                        "Used only when the slideshow automatically advances to another image.",
                    )
                    .small()
                    .weak(),
                );
            },
        );
    });
}
