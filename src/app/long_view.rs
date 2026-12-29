//! Scrolling for very long (or very wide) images such as comic strips and
//! page captures: wheel and keys scroll, and a scrollbar shows the position.

use crate::app::edge_button::{self, EDGE_GAP};
use crate::app::ui::SvgIcon;
use crate::app::ui::overlay::apply_toolbar_foreground;
use eframe::egui;
use std::path::PathBuf;
use std::sync::Mutex;

/// Fraction of the viewport moved by a wheel notch or PageUp/PageDown.
const PAGE: f32 = 0.8;

/// Where the top of the view was, as a fraction of the long side.
struct Reading {
    path: Option<PathBuf>,
    texture: egui::Vec2,
    view: egui::Vec2,
    top: f32,
}
static READING: Mutex<Option<Reading>> = Mutex::new(None);

impl crate::app::types::ViewerApp {
    /// Replace the long-axis pan of a Fit/1:1/fill transition so that the same
    /// part of the image stays at the top of the view.
    pub(crate) fn keep_reading_position(&self, zoom: f32, mut pan: egui::Vec2) -> egui::Vec2 {
        if let Ok(reading) = READING.lock()
            && let Some(r) = reading.as_ref()
            && r.path == self.current_image_path
        {
            let axis = usize::from(r.texture.y >= r.texture.x);
            let visible = r.view[axis] / zoom;
            let limit = (r.texture[axis] - visible) * 0.5;
            if limit > 0.0 {
                pan[axis] = (limit - r.top * r.texture[axis]).clamp(-limit, limit);
            }
        }
        pan
    }

    /// Returns true when the wheel should scroll instead of changing files.
    pub(crate) fn handle_long_view(
        &mut self,
        ctx: &egui::Context,
        texture: egui::Vec2,
        view: egui::Rect,
        hovered: bool,
    ) -> bool {
        if texture.max_elem()
            < texture.min_elem().max(1.0) * self.settings_manager.get().tall_image_ratio
        {
            return false;
        }
        let axis = usize::from(texture.y >= texture.x); // 0 = x, 1 = y
        let length = texture[axis] * self.zoom;
        let limit = (length - view.size()[axis]) * 0.5;
        let scrollable = limit > 0.5;

        let marker = (ctx.cumulative_pass_nr(), axis == 1);
        ctx.data_mut(|d| d.insert_temp(edge_button::long_view_marker(), marker));
        let mut offset = self.pan[axis] * self.zoom; // +limit = start
        let mut moved = 0.0;
        let bar_id = egui::Id::unique("long_view_bar");
        // Where an animated scroll is heading, per file and zoom level.
        let target_id = egui::Id::unique(("long_view_target", &self.current_image_path));
        // The bar follows the navigation overlay's auto-hide.
        let show_bar = self.overlay_visible;
        let step_ids = [
            egui::Id::unique("long_view_back"),
            egui::Id::unique("long_view_forward"),
        ];
        let on_bar = show_bar
            && ctx.input(|i| i.pointer.hover_pos()).is_some_and(|pointer| {
                ctx.memory(|m| {
                    [bar_id, step_ids[0], step_ids[1]]
                        .iter()
                        .any(|id| m.area_rect(*id).is_some_and(|rect| rect.contains(pointer)))
                })
            });

        let settled = self.zoom_animation.is_none()
            && self.view_transform_animation.is_none()
            && !self.pending_fit_animation;
        if scrollable
            && settled
            && let Ok(mut reading) = READING.lock()
        {
            *reading = Some(Reading {
                path: self.current_image_path.clone(),
                texture,
                view: view.size(),
                top: ((limit - offset) / length).clamp(0.0, 1.0),
            });
        }

        let mut leaving = false;
        // With plain-wheel navigation, a further notch past either end changes
        // file. Touchpads must pause first so momentum doesn't skip files.
        if scrollable && hovered && !self.b_ctrl_invert {
            let wheel_id = egui::Id::unique("long_view_last_wheel");
            let (now, wheel) = ctx.input(|input| {
                let wheel = input.events.iter().find_map(|event| match event {
                    egui::Event::MouseWheel {
                        unit,
                        delta,
                        modifiers,
                        ..
                    } if !modifiers.ctrl && delta.y != 0.0 => Some((*unit, delta.y)),
                    _ => None,
                });
                (input.time, wheel)
            });
            if let Some((unit, delta)) = wheel {
                let last = ctx.data(|d| d.get_temp::<f64>(wheel_id));
                ctx.data_mut(|d| d.insert_temp(wheel_id, now));
                let paused = last.is_none_or(|last| now - last > 0.25);
                let at_end = if delta > 0.0 {
                    offset >= limit - 1.0
                } else {
                    offset <= 1.0 - limit
                };
                if at_end && (unit != egui::MouseWheelUnit::Point || paused) {
                    leaving = true;
                }
            }
        }
        if scrollable {
            let page = view.size()[axis] * PAGE;
            if hovered || on_bar {
                ctx.input(|input| {
                    for event in &input.events {
                        if let egui::Event::MouseWheel {
                            unit,
                            delta,
                            modifiers,
                            ..
                        } = event
                            && modifiers.ctrl == self.b_ctrl_invert
                        {
                            let step = match unit {
                                egui::MouseWheelUnit::Point => 2.5,
                                egui::MouseWheelUnit::Line => page,
                                egui::MouseWheelUnit::Page => page,
                            };
                            moved += match unit {
                                egui::MouseWheelUnit::Point => delta.y * step,
                                _ => delta.y.clamp(-1.0, 1.0) * step,
                            };
                        }
                    }
                });
            }
            if !ctx.egui_wants_keyboard_input() {
                ctx.input_mut(|input| {
                    use egui::{Key, Modifiers};
                    if input.consume_key(Modifiers::NONE, Key::PageDown) {
                        moved -= page;
                    }
                    if input.consume_key(Modifiers::NONE, Key::PageUp) {
                        moved += page;
                    }
                    if input.consume_key(Modifiers::CTRL, Key::ArrowUp) {
                        moved += length;
                    }
                    if input.consume_key(Modifiers::CTRL, Key::ArrowDown) {
                        moved -= length;
                    }
                });
            }
        }
        // Slim floating scrollbar on the edge parallel to the long axis.
        let vertical = axis == 1;
        let safe = edge_button::safe_view(ctx, view);
        let (anchor, shift) = if vertical {
            (egui::Align2::RIGHT_CENTER, egui::vec2(-EDGE_GAP, 0.0))
        } else {
            (egui::Align2::CENTER_BOTTOM, egui::vec2(0.0, -EDGE_GAP))
        };
        let mut fit_width = false;
        let mut jump = None;
        let bar_area = egui::Area::new(bar_id)
            .pivot(anchor)
            .fixed_pos(anchor.pos_in_rect(&safe) + shift);
        if show_bar {
            bar_area.show(ctx, |ui| {
                edge_button::themed_frame(ctx)
                    .inner_margin(4.0)
                    .show(ui, |ui| {
                        apply_toolbar_foreground(ui, ctx);
                        let ink = ui.visuals().widgets.inactive.fg_stroke.color;
                        let layout = if vertical {
                            egui::Layout::top_down(egui::Align::Center)
                        } else {
                            egui::Layout::left_to_right(egui::Align::Center)
                        };
                        ui.with_layout(layout, |ui| {
                            ui.spacing_mut().item_spacing = egui::vec2(4.0, 4.0);
                            // Icons are drawn for vertical scrolling and turned
                            // a quarter for wide images.
                            let button = |ui: &mut egui::Ui, icon: SvgIcon, hint: &str| {
                                let (rect, response) = ui.allocate_exact_size(
                                    egui::vec2(20.0, 20.0),
                                    egui::Sense::click(),
                                );
                                let angle = if vertical {
                                    0.0
                                } else {
                                    -std::f32::consts::FRAC_PI_2
                                };
                                edge_button::paint_icon(ui, &response, rect, icon, angle, 18.0);
                                response
                                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                                    .on_hover_text(hint)
                                    .clicked()
                            };
                            if button(ui, SvgIcon::ScrollStart, "Start (Ctrl+Up)") {
                                jump = Some((0.0, true));
                            }
                            if scrollable {
                                let track = (view.size()[axis] * 0.6)
                                    .min(safe.size()[axis] - 110.0)
                                    .max(40.0);
                                let size = if vertical {
                                    egui::vec2(20.0, track)
                                } else {
                                    egui::vec2(track, 20.0)
                                };
                                let (rect, bar) =
                                    ui.allocate_exact_size(size, egui::Sense::click_and_drag());
                                let shown = (view.size()[axis] / length).min(1.0);
                                let thumb = (track * shown).max(36.0).min(track);
                                let travel = (track - thumb).max(1.0);
                                if let Some(pointer) = bar.interact_pointer_pos() {
                                    let at = pointer[axis] - rect.min[axis] - thumb * 0.5;
                                    jump = Some(((at / travel).clamp(0.0, 1.0), false));
                                }
                                let progress = ((limit - offset) / (2.0 * limit)).clamp(0.0, 1.0);
                                let active = bar.hovered() || bar.dragged();
                                let width = if active { 10.0 } else { 6.0 };
                                let cross = 1 - axis;
                                let mut line = rect;
                                line.min[cross] = rect.center()[cross] - 2.0;
                                line.max[cross] = rect.center()[cross] + 2.0;
                                ui.painter()
                                    .rect_filled(line, 2.0, ink.gamma_multiply(0.25));
                                let mut handle = rect;
                                handle.min[axis] += travel * progress;
                                handle.max[axis] = handle.min[axis] + thumb;
                                handle.min[cross] = rect.center()[cross] - width * 0.5;
                                handle.max[cross] = rect.center()[cross] + width * 0.5;
                                let strength = if active { 1.0 } else { 0.7 };
                                ui.painter().rect_filled(
                                    handle,
                                    width * 0.5,
                                    ink.gamma_multiply(strength),
                                );
                                bar.on_hover_cursor(egui::CursorIcon::PointingHand)
                                    .on_hover_text(format!("{:.0}%", progress * 100.0));
                            }
                            if button(ui, SvgIcon::ScrollEnd, "End (Ctrl+Down)") {
                                jump = Some((1.0, true));
                            }
                            fit_width = button(ui, SvgIcon::FillWidth, "Fill and read");
                        });
                    });
            });
        }

        // Page buttons at both ends of the view; each hides once it is useless.
        if show_bar && scrollable {
            let turn = if vertical {
                0.0
            } else {
                -std::f32::consts::FRAC_PI_2
            };
            let ends = if vertical {
                [egui::Align2::CENTER_TOP, egui::Align2::CENTER_BOTTOM]
            } else {
                [egui::Align2::LEFT_CENTER, egui::Align2::RIGHT_CENTER]
            };
            for (index, id) in step_ids.into_iter().enumerate() {
                let forward = index == 1;
                let at_end = if forward {
                    offset <= 1.0 - limit
                } else {
                    offset >= limit - 1.0
                };
                if at_end {
                    continue;
                }
                let mut position = ends[index].pos_in_rect(&safe);
                position[axis] += if forward { -EDGE_GAP } else { EDGE_GAP };
                let (icon, hint) = if forward {
                    (SvgIcon::ScrollDown, "Scroll forward")
                } else {
                    (SvgIcon::ScrollUp, "Scroll back")
                };
                if edge_button::show(
                    ctx,
                    id,
                    ends[index],
                    position,
                    !vertical,
                    edge_button::THICKNESS,
                    icon,
                    turn,
                    hint,
                ) {
                    let page = view.size()[axis] * PAGE;
                    moved += if forward { -page } else { page };
                }
            }
        }

        if fit_width {
            let cross = 1 - axis;
            let zoom = (view.size()[cross] / texture[cross].max(1.0)).min(1.0);
            // Starts at the top unless there is a reading position to keep.
            let mut pan = egui::Vec2::ZERO;
            pan[axis] = ((texture[axis] - view.size()[axis] / zoom) * 0.5).max(0.0);
            self.zoom_animation = None;
            self.b_fit_to_window = false;
            self.start_view_transform_animation(zoom, pan);
            ctx.request_repaint();
        } else if scrollable {
            let zoom = self.zoom;
            let mut target = ctx
                .data(|d| d.get_temp::<(f32, f32)>(target_id))
                .filter(|(at_zoom, _)| *at_zoom == zoom)
                .map(|(_, target)| target);
            // Keys, wheel and buttons glide; dragging the thumb follows directly.
            if moved != 0.0 {
                target = Some((target.unwrap_or(offset) + moved).clamp(-limit, limit));
            }
            let mut direct = false;
            if let Some((progress, glide)) = jump {
                let to = limit - progress * 2.0 * limit;
                if glide {
                    target = Some(to);
                } else {
                    (offset, target, direct) = (to, None, true);
                }
            }
            // A drag on the image itself takes over from an animation.
            if self.main_view_pan_drag_active && ctx.input(|i| i.pointer.primary_down()) {
                target = None;
            }
            if let Some(to) = target {
                let step = 1.0 - (-18.0 * ctx.input(|i| i.stable_dt).min(0.05)).exp();
                offset += (to - offset) * step;
                if (to - offset).abs() < 0.5 {
                    offset = to;
                    target = None;
                }
                direct = true;
            }
            ctx.data_mut(|d| {
                if let Some(to) = target {
                    d.insert_temp(target_id, (zoom, to));
                } else {
                    d.remove_temp::<(f32, f32)>(target_id);
                }
            });
            if direct {
                self.view_transform_animation = None;
                self.pan[axis] = offset.clamp(-limit, limit) / zoom.max(0.000001);
                ctx.request_repaint();
            }
        }
        scrollable && !leaving
    }
}
