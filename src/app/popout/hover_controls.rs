use super::*;
use crate::app::ui::SvgIcon;

const BUTTON: f32 = 30.0;
const BUTTON_GAP: f32 = 2.0;

impl PopoutWindow {
    pub(super) fn control_bar_rect(viewport_rect: egui::Rect) -> egui::Rect {
        let corner = RESIZE_CORNER
            .min(viewport_rect.width() * 0.25)
            .min(viewport_rect.height() * 0.25);
        // Keep the controls between the corner-resize hotspots. Compact windows
        // show fewer buttons rather than squeezing them.
        let available = viewport_rect.width() - corner * 2.0;
        let count = Self::control_count(available);
        let width = count as f32 * (BUTTON + BUTTON_GAP) - BUTTON_GAP + 8.0;
        egui::Rect::from_center_size(
            egui::pos2(
                viewport_rect.center().x,
                viewport_rect.top() + corner + 16.0,
            ),
            egui::vec2(width, 36.0),
        )
    }

    fn control_count(available: f32) -> usize {
        match available {
            w if w >= 134.0 => 4,
            w if w >= 70.0 => 2,
            _ => 1,
        }
    }

    pub(super) fn render_hover_controls(
        &mut self,
        ui: &mut egui::Ui,
        viewport_rect: egui::Rect,
        tab_id: u64,
        show_buttons: bool,
    ) {
        let ctx = ui.ctx().clone();
        let painter = ui.painter().clone();
        if show_buttons && viewport_rect.height() >= 48.0 {
            let bar = Self::control_bar_rect(viewport_rect);
            let radius = egui::CornerRadius::same(10);
            painter.rect_filled(bar, radius, egui::Color32::from_black_alpha(190));
            painter.rect_stroke(
                bar,
                radius,
                egui::Stroke::new(1.0_f32, egui::Color32::from_white_alpha(40)),
                egui::StrokeKind::Inside,
            );
            let count = ((bar.width() - 8.0 + BUTTON_GAP) / (BUTTON + BUTTON_GAP)).round() as usize;
            let slot = |index: usize| {
                egui::Rect::from_min_size(
                    bar.min + egui::vec2(4.0 + index as f32 * (BUTTON + BUTTON_GAP), 3.0),
                    egui::vec2(BUTTON, BUTTON),
                )
            };
            // Close is always last and always present; pin comes next.
            if count >= 2
                && Self::hover_button(
                    ui,
                    tab_id,
                    slot(0),
                    SvgIcon::Pin,
                    if self.stay_on_top {
                        "Stop keeping on top"
                    } else {
                        "Keep on top"
                    },
                    self.stay_on_top,
                )
            {
                self.stay_on_top = !self.stay_on_top;
                self.stay_on_bottom &= !self.stay_on_top;
            }
            if count >= 4 {
                if Self::hover_button(
                    ui,
                    tab_id,
                    slot(1),
                    SvgIcon::ScrollDown,
                    if self.stay_on_bottom {
                        "Stop keeping on bottom"
                    } else {
                        "Keep on bottom"
                    },
                    self.stay_on_bottom,
                ) {
                    self.stay_on_bottom = !self.stay_on_bottom;
                    self.stay_on_top &= !self.stay_on_bottom;
                }
                if Self::hover_button(ui, tab_id, slot(2), SvgIcon::OneToOne, "Reset size", false) {
                    if self.maximized {
                        ctx.send_viewport_cmd(egui::ViewportCommand::Maximized(false));
                        self.maximized = false;
                    }
                    let size = self.size_for_scale(1.0);
                    let position = self.position + (self.size - size) * 0.5;
                    self.size_scale = 1.0;
                    self.pending_size_scale = 1.0;
                    self.request_geometry(&ctx, size, position);
                }
            }
            if Self::hover_button(
                ui,
                tab_id,
                slot(count.saturating_sub(1)),
                SvgIcon::CaptionClose,
                "Close pop-out",
                false,
            ) {
                // Tell the root manager first, or it keeps treating the
                // pop-out as open and it cannot be reopened.
                self.close_requested = true;
            }
        }

        // Corner marks show that the window can be resized from its corners.
        if show_buttons
            && !self.maximized
            && viewport_rect.width() >= 80.0
            && viewport_rect.height() >= 80.0
        {
            let inner = viewport_rect.shrink(5.0);
            for (point, x, y) in [
                (inner.left_top(), 1.0, 1.0),
                (inner.right_top(), -1.0, 1.0),
                (inner.left_bottom(), 1.0, -1.0),
                (inner.right_bottom(), -1.0, -1.0),
            ] {
                // Dark under light keeps the marks visible on any image.
                for (width, color) in [
                    (4.0_f32, egui::Color32::from_black_alpha(140)),
                    (2.0, egui::Color32::WHITE),
                ] {
                    let stroke = egui::Stroke::new(width, color);
                    painter.line_segment([point, point + egui::vec2(12.0 * x, 0.0)], stroke);
                    painter.line_segment([point, point + egui::vec2(0.0, 12.0 * y)], stroke);
                }
            }
        }

        // Full four-edge resize strips and larger diagonal corner hit zones.
        // The top strip remains usable because the floating toolbar is inset
        // well below it; corner handles win over the generic move surface.
        let corner = RESIZE_CORNER
            .min(viewport_rect.width() * 0.25)
            .min(viewport_rect.height() * 0.25);
        let edge = RESIZE_EDGE.min(corner);
        let left = viewport_rect.left();
        let right = viewport_rect.right();
        let top = viewport_rect.top();
        let bottom = viewport_rect.bottom();
        let zones = [
            (
                "north",
                egui::Rect::from_min_max(
                    egui::pos2(left + corner, top),
                    egui::pos2(right - corner, top + edge),
                ),
                0.0,
                -1.0,
                egui::CursorIcon::ResizeVertical,
            ),
            (
                "south",
                egui::Rect::from_min_max(
                    egui::pos2(left + corner, bottom - edge),
                    egui::pos2(right - corner, bottom),
                ),
                0.0,
                1.0,
                egui::CursorIcon::ResizeVertical,
            ),
            (
                "west",
                egui::Rect::from_min_max(
                    egui::pos2(left, top + corner),
                    egui::pos2(left + edge, bottom - corner),
                ),
                -1.0,
                0.0,
                egui::CursorIcon::ResizeHorizontal,
            ),
            (
                "east",
                egui::Rect::from_min_max(
                    egui::pos2(right - edge, top + corner),
                    egui::pos2(right, bottom - corner),
                ),
                1.0,
                0.0,
                egui::CursorIcon::ResizeHorizontal,
            ),
            (
                "north_west",
                egui::Rect::from_min_size(viewport_rect.min, egui::vec2(corner, corner)),
                -1.0,
                -1.0,
                egui::CursorIcon::ResizeNorthWest,
            ),
            (
                "north_east",
                egui::Rect::from_min_size(
                    egui::pos2(right - corner, top),
                    egui::vec2(corner, corner),
                ),
                1.0,
                -1.0,
                egui::CursorIcon::ResizeNorthEast,
            ),
            (
                "south_west",
                egui::Rect::from_min_size(
                    egui::pos2(left, bottom - corner),
                    egui::vec2(corner, corner),
                ),
                -1.0,
                1.0,
                egui::CursorIcon::ResizeSouthWest,
            ),
            (
                "south_east",
                egui::Rect::from_min_size(
                    viewport_rect.right_bottom() - egui::vec2(corner, corner),
                    egui::vec2(corner, corner),
                ),
                1.0,
                1.0,
                egui::CursorIcon::ResizeSouthEast,
            ),
        ];
        if self.maximized {
            return;
        }
        for (name, rect, horizontal, vertical, cursor) in zones {
            let response = ui.interact(
                rect,
                egui::Id::unique(("jpeg_viewer_popout_resize", tab_id, name)),
                egui::Sense::drag(),
            );
            if response.hovered() {
                ctx.set_cursor_icon(cursor);
            }
            // Local coordinates are the fallback where the desktop pointer is
            // unavailable (Wayland), where windows cannot be repositioned.
            let pointer = crate::platform::pointer::global_position_in_window_points(&ctx)
                .or_else(|| ctx.input(|input| input.pointer.latest_pos()));
            if response.drag_started_by(egui::PointerButton::Primary)
                && let Some(pointer) = pointer
            {
                self.resize_gesture = Some(ResizeGesture {
                    start_size: self.size,
                    start_position: self.position,
                    horizontal,
                    vertical,
                    // Include the movement that happened before the drag was recognised.
                    start_pointer: pointer - response.total_drag_delta().unwrap_or_default(),
                });
            }
            if response.dragged_by(egui::PointerButton::Primary) {
                if let Some(gesture) = self.resize_gesture
                    && let Some(pointer) = pointer
                {
                    let delta = pointer - gesture.start_pointer;
                    let horizontal_scale = if gesture.horizontal != 0.0 {
                        (gesture.start_size.x + delta.x * gesture.horizontal)
                            / gesture.start_size.x.max(1.0)
                    } else {
                        1.0
                    };
                    let vertical_scale = if gesture.vertical != 0.0 {
                        (gesture.start_size.y + delta.y * gesture.vertical)
                            / gesture.start_size.y.max(1.0)
                    } else {
                        1.0
                    };
                    let scale = match (gesture.horizontal != 0.0, gesture.vertical != 0.0) {
                        (true, true) => {
                            if (horizontal_scale - 1.0).abs() >= (vertical_scale - 1.0).abs() {
                                horizontal_scale
                            } else {
                                vertical_scale
                            }
                        }
                        (true, false) => horizontal_scale,
                        (false, true) => vertical_scale,
                        (false, false) => 1.0,
                    };
                    let new_size = self.size_for_width(gesture.start_size.x * scale);
                    let mut new_position = gesture.start_position;
                    if gesture.horizontal < 0.0 {
                        new_position.x += gesture.start_size.x - new_size.x;
                    } else if gesture.horizontal == 0.0 {
                        new_position.x += (gesture.start_size.x - new_size.x) * 0.5;
                    }
                    if gesture.vertical < 0.0 {
                        new_position.y += gesture.start_size.y - new_size.y;
                    } else if gesture.vertical == 0.0 {
                        new_position.y += (gesture.start_size.y - new_size.y) * 0.5;
                    }
                    self.request_geometry(&ctx, new_size, new_position);
                }
            }
            if response.drag_stopped_by(egui::PointerButton::Primary) {
                self.resize_gesture = None;
            }
        }
        if self.resize_gesture.is_some()
            && !ctx.input(|input| input.pointer.button_down(egui::PointerButton::Primary))
        {
            // A release outside the pop-out may not reach the originating resize
            // response. Global button state prevents a permanently latched resize.
            self.resize_gesture = None;
        }
    }

    fn hover_button(
        ui: &mut egui::Ui,
        tab_id: u64,
        rect: egui::Rect,
        icon: SvgIcon,
        name: &str,
        active: bool,
    ) -> bool {
        let is_close = matches!(icon, SvgIcon::CaptionClose);
        let response = ui.interact(
            rect,
            egui::Id::unique(("jpeg_viewer_popout_button", tab_id, icon as u32)),
            egui::Sense::click(),
        );
        let fill = if response.hovered() && is_close {
            egui::Color32::from_rgb(175, 55, 60)
        } else if active {
            crate::ui_theme::main_accent_color(ui.ctx())
        } else if response.hovered() {
            egui::Color32::from_white_alpha(45)
        } else {
            egui::Color32::TRANSPARENT
        };
        ui.painter()
            .rect_filled(rect, egui::CornerRadius::same(7), fill);
        crate::app::ui::paint_svg_icon(ui, rect.shrink(7.0), icon, egui::Color32::WHITE);
        response
            .accessible_name(name)
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .on_hover_text(name)
            .clicked()
    }
}
