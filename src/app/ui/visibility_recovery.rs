//! Blocks the main application until a damaged visibility configuration is resolved.

use crate::app::types::ViewerApp;
use crate::imaging::visibility;
use eframe::egui;

pub(crate) fn render(app: &mut ViewerApp, ctx: &egui::Context) {
    let Some(problem) = visibility::problem() else {
        return;
    };
    let can_keep = visibility::recovery_has_last_good_config();
    let error_id = egui::Id::unique("jpeg_viewer_visibility_recovery_error");
    let mut error = ctx.data(|data| data.get_temp::<String>(error_id));
    let mut keep = false;
    let mut discard = false;
    let mut exit = false;

    let screen = ctx.content_rect();
    let overlay_id = egui::Id::unique("jpeg_viewer_visibility_recovery_overlay");
    egui::Area::new(overlay_id)
        .order(egui::Order::Tooltip)
        .fixed_pos(screen.min)
        .interactable(true)
        .movable(false)
        .show(ctx, |ui| {
            ui.set_min_size(screen.size());
            ui.set_max_size(screen.size());
            let (_, overlay_rect) = ui.allocate_space(screen.size());
            ui.painter().rect_filled(
                overlay_rect,
                0.0,
                egui::Color32::from_black_alpha(190),
            );
            // Catch pointer input across the entire root window so controls behind
            // the recovery dialog cannot be activated while the rules are unresolved.
            ui.interact(
                overlay_rect,
                ui.scope_id().with("visibility_recovery_input_shield"),
                egui::Sense::click_and_drag(),
            )
            .request_focus();

            let dialog_size = egui::vec2(
                (overlay_rect.width() - 32.0).clamp(340.0, 500.0),
                (overlay_rect.height() - 32.0).clamp(250.0, 310.0),
            );
            let dialog_rect = egui::Rect::from_center_size(overlay_rect.center(), dialog_size);
            ui.scope_builder(egui::UiBuilder::new().max_rect(dialog_rect), |ui| {
                egui::Frame::popup(ui.style())
                    .inner_margin(egui::Margin::same(18))
                    .show(ui, |ui| {
                        ui.set_min_width(dialog_size.x - 36.0);
                        ui.set_max_width(dialog_size.x - 36.0);
                        ui.vertical_centered(|ui| {
                            ui.heading("visibility.json damaged");
                            ui.add_space(8.0);
                            ui.label(if can_keep {
                                "JPEG Viewer could not read its visibility settings. Image loading is paused. A last known-good configuration is available; choose whether to continue with it or reset the visibility settings."
                            } else {
                                "JPEG Viewer could not read its visibility settings. Image loading is blocked because no valid last-good configuration is available."
                            });
                            ui.add_space(6.0);
                            egui::Frame::group(ui.style()).show(ui, |ui| {
                                ui.set_max_height(72.0);
                                egui::ScrollArea::vertical().show(ui, |ui| {
                                    ui.label(&problem);
                                });
                            });
                            ui.add_space(8.0);
                            if !can_keep {
                                ui.colored_label(
                                    ui.visuals().warn_fg_color,
                                    "No valid last-good backup or in-memory copy is available. Image loading remains blocked until you reset the damaged settings.",
                                );
                            }
                            ui.add_space(8.0);
                            ui.horizontal_wrapped(|ui| {
                                if ui.button("Exit program").clicked() {
                                    exit = true;
                                }
                                if ui
                                    .add_enabled(can_keep, egui::Button::new("Continue with last-good filtering"))
                                    .clicked()
                                {
                                    keep = true;
                                }
                                if ui.button("Discard settings and show all images").clicked() {
                                    discard = true;
                                }
                            });
                            if let Some(message) = &error {
                                ui.add_space(6.0);
                                ui.colored_label(ui.visuals().error_fg_color, message);
                            }
                        });
                    });
            });
        });

    if exit {
        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
    } else if keep {
        match visibility::keep_last_good_config() {
            Ok(()) => {
                app.apply_visibility_change();
                error = None;
                ctx.data_mut(|data| data.remove::<String>(error_id));
                ctx.request_repaint();
            }
            Err(message) => error = Some(message),
        }
    } else if discard {
        match visibility::discard_damaged_config_and_show_all() {
            Ok(()) => {
                app.apply_visibility_change();
                error = None;
                ctx.data_mut(|data| data.remove::<String>(error_id));
                ctx.request_repaint();
            }
            Err(message) => error = Some(message),
        }
    }

    if let Some(message) = error {
        ctx.data_mut(|data| data.insert_temp(error_id, message));
    }
}


/// Dim secondary native viewports while the main recovery decision is pending.
/// The recovery actions live in the main window; child windows only explain
/// where the user must resolve the damaged settings file.
pub(crate) fn render_secondary_viewport_shield(ctx: &egui::Context) {
    if visibility::problem().is_none() {
        return;
    }

    let screen = ctx.content_rect();
    egui::Area::new(egui::Id::unique("jpeg_viewer_visibility_recovery_secondary_overlay"))
        .order(egui::Order::Tooltip)
        .fixed_pos(screen.min)
        .interactable(true)
        .movable(false)
        .show(ctx, |ui| {
            ui.set_min_size(screen.size());
            ui.set_max_size(screen.size());
            let (_, overlay_rect) = ui.allocate_space(screen.size());
            ui.painter().rect_filled(
                overlay_rect,
                0.0,
                egui::Color32::from_black_alpha(190),
            );
            ui.interact(
                overlay_rect,
                ui.scope_id().with("visibility_recovery_secondary_input_shield"),
                egui::Sense::click_and_drag(),
            )
            .request_focus();

            let dialog_size = egui::vec2(
                (overlay_rect.width() - 32.0).clamp(280.0, 440.0),
                112.0,
            );
            let dialog_rect = egui::Rect::from_center_size(overlay_rect.center(), dialog_size);
            ui.scope_builder(egui::UiBuilder::new().max_rect(dialog_rect), |ui| {
                egui::Frame::popup(ui.style())
                    .inner_margin(egui::Margin::same(16))
                    .show(ui, |ui| {
                        ui.set_min_width(dialog_size.x - 32.0);
                        ui.set_max_width(dialog_size.x - 32.0);
                        ui.vertical_centered(|ui| {
                            ui.heading("Visibility settings recovery");
                            ui.add_space(6.0);
                            ui.label(
                                "This window is paused. Resolve visibility.json in the main JPEG Viewer window to continue.",
                            );
                        });
                    });
            });
        });
}
