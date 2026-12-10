//! Pointer handling and painting for rectangular and perspective crop widgets.
use super::crop_geometry::*;
use crate::app::edit::crop::{
    CropDragMode, CropDragState, CropSpec, PerspectiveDragState, PerspectiveQuad,
};
use crate::app::edit::session::EditSession;
use crate::app::types::ViewerApp;
use eframe::egui;

impl ViewerApp {
    /// Handle moving, resizing and rotating the crop rectangle in source-image pixels.
    pub fn handle_crop_mouse_input(
        &mut self,
        ctx: &egui::Context,
        response: &egui::Response,
        image_rect: egui::Rect,
    ) {
        if self.window_mouse_operation_active || self.perspective_tool_active {
            return;
        }
        let Some((image_width, image_height)) = self
            .edit_session
            .as_ref()
            .map(EditSession::crop_source_dimensions)
        else {
            return;
        };
        if response.drag_started_by(egui::PointerButton::Primary) {
            let press_origin = ctx
                .input(|input| input.pointer.press_origin())
                .or_else(|| response.interact_pointer_pos());
            if let Some(pos) = press_origin.filter(|pos| response.rect.contains(*pos)) {
                let original = self.crop_selection.map(|[x, y, width, height]| {
                    CropSpec::new(x, y, width, height, self.crop_rotation_deg)
                });
                let mode = original
                    .map(|spec| crop_drag_mode(pos, spec, image_rect, image_width, image_height))
                    .unwrap_or(CropDragMode::Draw);
                // With out-of-bounds cropping enabled, new selections and all
                // handles can be manipulated throughout the visible canvas.
                if response.rect.contains(pos)
                    && (image_rect.contains(pos)
                        || matches!(mode, CropDragMode::Rotate)
                        || self.crop_allow_out_of_bounds)
                {
                    let pointer =
                        if matches!(mode, CropDragMode::Rotate) || self.crop_allow_out_of_bounds {
                            screen_to_image_unclamped(pos, image_rect, image_width, image_height)
                        } else {
                            screen_to_image(pos, image_rect, image_width, image_height)
                        };
                    self.crop_drag_state = Some(CropDragState {
                        start_pointer: [pointer.x, pointer.y],
                        original,
                        mode,
                    });
                    self.crop_drag_start_image = Some(pointer);
                    if matches!(mode, CropDragMode::Draw) {
                        self.crop_selection = None;
                        self.perspective_corners = None;
                    }
                }
            }
        }

        if (response.dragged_by(egui::PointerButton::Primary)
            || response.drag_stopped_by(egui::PointerButton::Primary))
            && let (Some(state), Some(pos)) =
                (self.crop_drag_state, response.interact_pointer_pos())
        {
            let current =
                if matches!(state.mode, CropDragMode::Rotate) || self.crop_allow_out_of_bounds {
                    screen_to_image_unclamped(pos, image_rect, image_width, image_height)
                } else {
                    screen_to_image(pos, image_rect, image_width, image_height)
                };
            let start = egui::pos2(state.start_pointer[0], state.start_pointer[1]);
            let next = match state.mode {
                CropDragMode::Draw => {
                    let selection = if self.crop_allow_out_of_bounds {
                        if self.crop_aspect_locked {
                            self.crop_aspect_ratio
                                .map(|ratio| {
                                    image_selection_with_ratio_unbounded(start, current, ratio)
                                })
                                .unwrap_or_else(|| image_selection_unbounded(start, current))
                        } else {
                            image_selection_unbounded(start, current)
                        }
                    } else if self.crop_aspect_locked {
                        self.crop_aspect_ratio
                            .map(|ratio| {
                                image_selection_with_ratio(
                                    start,
                                    current,
                                    image_width,
                                    image_height,
                                    ratio,
                                )
                            })
                            .unwrap_or_else(|| {
                                image_selection(start, current, image_width, image_height)
                            })
                    } else {
                        image_selection(start, current, image_width, image_height)
                    };
                    if selection[2] > 1.0 && selection[3] > 1.0 {
                        Some(CropSpec::new(
                            selection[0],
                            selection[1],
                            selection[2],
                            selection[3],
                            0.0,
                        ))
                    } else {
                        None
                    }
                }
                CropDragMode::Move => state.original.map(|original| {
                    constrain_crop_spec(
                        CropSpec {
                            x: original.x + current.x - start.x,
                            y: original.y + current.y - start.y,
                            ..original
                        },
                        image_width,
                        image_height,
                        self.crop_allow_out_of_bounds,
                    )
                }),
                CropDragMode::Resize(handle) => state.original.map(|original| {
                    if self.crop_resize_from_center {
                        resize_crop_spec_from_center(
                            original,
                            current,
                            start,
                            handle,
                            image_width,
                            image_height,
                            self.crop_allow_out_of_bounds,
                        )
                    } else {
                        let ratio = if ctx.input(|input| input.modifiers.ctrl) {
                            Some(original.width / original.height.max(1.0))
                        } else if self.crop_aspect_locked {
                            self.crop_aspect_ratio
                        } else {
                            None
                        };
                        resize_crop_spec(
                            original,
                            current,
                            start,
                            handle,
                            ratio,
                            image_width,
                            image_height,
                            self.crop_allow_out_of_bounds,
                        )
                    }
                }),
                CropDragMode::Rotate => state.original.map(|original| {
                    let center = original.center();
                    let start_angle = (start.y - center[1]).atan2(start.x - center[0]);
                    let current_angle = (current.y - center[1]).atan2(current.x - center[0]);
                    let mut angle =
                        original.rotation_deg + (current_angle - start_angle).to_degrees();
                    if ctx.input(|input| input.modifiers.ctrl || input.modifiers.shift) {
                        angle = (angle / 15.0).round() * 15.0;
                    }
                    constrain_crop_spec(
                        CropSpec {
                            rotation_deg: angle,
                            ..original
                        },
                        image_width,
                        image_height,
                        self.crop_allow_out_of_bounds,
                    )
                }),
            };
            if let Some(spec) = next {
                self.set_crop_spec_on_ui(spec);
            }
        }
        if response.drag_stopped() {
            self.crop_drag_state = None;
            self.crop_drag_start_image = None;
        }
        if let Some(pos) = response.hover_pos() {
            let cursor = if let Some(spec) = self.crop_selection.map(|[x, y, width, height]| {
                CropSpec::new(x, y, width, height, self.crop_rotation_deg)
            }) {
                match crop_drag_mode(pos, spec, image_rect, image_width, image_height) {
                    CropDragMode::Move => egui::CursorIcon::Move,
                    CropDragMode::Rotate => egui::CursorIcon::Grab,
                    CropDragMode::Resize(handle) => crop_resize_cursor(spec, handle),
                    CropDragMode::Draw => egui::CursorIcon::Crosshair,
                }
            } else {
                egui::CursorIcon::Crosshair
            };
            ctx.set_cursor_icon(if response.dragged() {
                egui::CursorIcon::Grabbing
            } else {
                cursor
            });
        }
    }

    pub(super) fn set_crop_spec_on_ui(&mut self, spec: CropSpec) {
        self.perspective_corners = None;
        self.crop_x = spec.x;
        self.crop_y = spec.y;
        self.crop_width = spec.width.max(1.0);
        self.crop_height = spec.height.max(1.0);
        self.crop_rotation_deg = spec.rotation_deg;
        self.crop_selection = Some([spec.x, spec.y, spec.width.max(1.0), spec.height.max(1.0)]);
    }

    /// Apply the image editor's Ctrl+Z / Ctrl+Shift+Z history commands.
    /// This lives with the edit UI so keyboard and button actions share the same
    /// cleanup, crop-state synchronization, and texture refresh behavior.
    pub(crate) fn handle_edit_history_shortcut(&mut self, ctx: &egui::Context, redo: bool) {
        let changed = self
            .edit_session
            .as_mut()
            .is_some_and(|session| if redo { session.redo() } else { session.undo() });
        if changed {
            self.crop_tool_active = false;
            self.crop_drag_start_image = None;
            self.crop_drag_state = None;
            self.perspective_tool_active = false;
            self.perspective_drag_state = None;
            self.sync_crop_ui_from_session();
            self.edit_status = Some(if redo {
                "Redo applied to the working copy.".into()
            } else {
                "Undo applied to the working copy.".into()
            });
            self.refresh_edit_texture(ctx);
            ctx.request_repaint();
        }
    }

    /// Drag one of the four quadrilateral corners to define a document warp.
    pub fn handle_perspective_mouse_input(
        &mut self,
        ctx: &egui::Context,
        response: &egui::Response,
        image_rect: egui::Rect,
    ) {
        if self.window_mouse_operation_active || !self.perspective_tool_active {
            return;
        }
        let Some((image_width, image_height)) = self
            .edit_session
            .as_ref()
            .map(EditSession::crop_source_dimensions)
        else {
            return;
        };
        if self.perspective_corners.is_none() {
            self.perspective_corners = Some(PerspectiveQuad::default_for_image(
                image_width,
                image_height,
            ));
        }
        if response.drag_started_by(egui::PointerButton::Primary) {
            let press_origin = ctx
                .input(|input| input.pointer.press_origin())
                .or_else(|| response.interact_pointer_pos());
            let start_bounds = if self.crop_allow_out_of_bounds {
                // Perspective handles may already be outside the source image;
                // keep them interactive anywhere in the visible crop viewport.
                response.rect
            } else {
                image_rect
            };
            if let (Some(pos), Some(quad)) = (
                press_origin.filter(|pos| start_bounds.contains(*pos)),
                self.perspective_corners,
            ) {
                let nearest = quad
                    .points
                    .iter()
                    .enumerate()
                    .map(|(index, point)| {
                        let point = image_to_screen(*point, image_rect, image_width, image_height);
                        (index, point.distance(pos))
                    })
                    .filter(|(_, distance)| *distance <= 22.0)
                    .min_by(|a, b| a.1.total_cmp(&b.1));
                if let Some((corner_index, _)) = nearest {
                    let image_pos = if self.crop_allow_out_of_bounds {
                        screen_to_image_unclamped(pos, image_rect, image_width, image_height)
                    } else {
                        screen_to_image(pos, image_rect, image_width, image_height)
                    };
                    self.perspective_drag_state = Some(PerspectiveDragState {
                        start_pointer: [image_pos.x, image_pos.y],
                        corner_index,
                        original_points: quad.points,
                    });
                }
            }
        }
        if (response.dragged_by(egui::PointerButton::Primary)
            || response.drag_stopped_by(egui::PointerButton::Primary))
            && let (Some(state), Some(pos)) =
                (self.perspective_drag_state, response.interact_pointer_pos())
        {
            let current = if self.crop_allow_out_of_bounds {
                screen_to_image_unclamped(pos, image_rect, image_width, image_height)
            } else {
                screen_to_image(pos, image_rect, image_width, image_height)
            };
            let mut points = state.original_points;
            let start = state.start_pointer;
            let (min_x, max_x, min_y, max_y) = if self.crop_allow_out_of_bounds {
                (
                    -(image_width as f32) * 2.0,
                    image_width as f32 * 3.0,
                    -(image_height as f32) * 2.0,
                    image_height as f32 * 3.0,
                )
            } else {
                (0.0, image_width as f32, 0.0, image_height as f32)
            };
            points[state.corner_index] = [
                (points[state.corner_index][0] + current.x - start[0]).clamp(min_x, max_x),
                (points[state.corner_index][1] + current.y - start[1]).clamp(min_y, max_y),
            ];
            let candidate = PerspectiveQuad { points };
            if candidate
                .validate_with_bounds(image_width, image_height, self.crop_allow_out_of_bounds)
                .is_ok()
            {
                self.perspective_corners = Some(candidate);
            }
        }
        if response.drag_stopped() {
            self.perspective_drag_state = None;
        }
        if let Some(pos) = response.hover_pos() {
            let over_corner = self.perspective_corners.is_some_and(|quad| {
                quad.points.iter().any(|point| {
                    image_to_screen(*point, image_rect, image_width, image_height).distance(pos)
                        <= 22.0
                })
            });
            ctx.set_cursor_icon(if response.dragged() {
                egui::CursorIcon::Grabbing
            } else if over_corner {
                egui::CursorIcon::Grab
            } else {
                egui::CursorIcon::Crosshair
            });
        }
    }

    /// Draw crop and perspective overlays on top of the image canvas.
    pub fn paint_crop_selection(&self, painter: &egui::Painter, image_rect: egui::Rect) {
        let Some((image_width, image_height)) = self
            .edit_session
            .as_ref()
            .map(EditSession::crop_source_dimensions)
        else {
            return;
        };
        if image_width == 0 || image_height == 0 {
            return;
        }

        if self.perspective_tool_active {
            if let Some(quad) = self.perspective_corners {
                let points = quad
                    .points
                    .map(|point| image_to_screen(point, image_rect, image_width, image_height));
                let stroke = egui::Stroke::new(1.8, egui::Color32::from_rgb(70, 165, 255));
                for index in 0..4 {
                    painter.line_segment([points[index], points[(index + 1) % 4]], stroke);
                }
                for point in points {
                    painter.circle_filled(point, 6.0, egui::Color32::from_rgb(70, 165, 255));
                    painter.circle_stroke(point, 6.0, egui::Stroke::new(1.0, egui::Color32::WHITE));
                }
            }
            return;
        }

        let Some([x, y, width, height]) = self.crop_selection else {
            return;
        };
        let spec = CropSpec::new(x, y, width, height, self.crop_rotation_deg);
        let points = spec
            .corners()
            .map(|point| image_to_screen(point, image_rect, image_width, image_height));
        let bounds = egui::Rect::from_min_max(
            egui::pos2(
                points.iter().map(|p| p.x).fold(f32::INFINITY, f32::min),
                points.iter().map(|p| p.y).fold(f32::INFINITY, f32::min),
            ),
            egui::pos2(
                points.iter().map(|p| p.x).fold(f32::NEG_INFINITY, f32::max),
                points.iter().map(|p| p.y).fold(f32::NEG_INFINITY, f32::max),
            ),
        );
        // Dim the areas outside the crop's rotated bounding box. The border and
        // rule-of-thirds guides still follow the true rotated quadrilateral.
        let shade = egui::Color32::from_black_alpha(115);
        if bounds.min.y > image_rect.min.y {
            painter.rect_filled(
                egui::Rect::from_min_max(
                    image_rect.min,
                    egui::pos2(image_rect.max.x, bounds.min.y),
                ),
                0.0,
                shade,
            );
        }
        if bounds.max.y < image_rect.max.y {
            painter.rect_filled(
                egui::Rect::from_min_max(
                    egui::pos2(image_rect.min.x, bounds.max.y),
                    image_rect.max,
                ),
                0.0,
                shade,
            );
        }
        if bounds.min.x > image_rect.min.x {
            painter.rect_filled(
                egui::Rect::from_min_max(
                    egui::pos2(image_rect.min.x, bounds.min.y),
                    egui::pos2(bounds.min.x, bounds.max.y),
                ),
                0.0,
                shade,
            );
        }
        if bounds.max.x < image_rect.max.x {
            painter.rect_filled(
                egui::Rect::from_min_max(
                    egui::pos2(bounds.max.x, bounds.min.y),
                    egui::pos2(image_rect.max.x, bounds.max.y),
                ),
                0.0,
                shade,
            );
        }

        let border = egui::Color32::from_rgb(245, 245, 245);
        let accent = egui::Color32::from_rgb(70, 165, 255);
        let stroke = egui::Stroke::new(1.5, border);
        for index in 0..4 {
            painter.line_segment([points[index], points[(index + 1) % 4]], stroke);
        }
        // Rule-of-thirds guides, clipped only visually to the crop quadrilateral.
        let center = image_to_screen(spec.center(), image_rect, image_width, image_height);
        let horizontal_a = lerp_pos(points[0], points[3], 1.0 / 3.0);
        let horizontal_b = lerp_pos(points[1], points[2], 1.0 / 3.0);
        let horizontal_c = lerp_pos(points[0], points[3], 2.0 / 3.0);
        let horizontal_d = lerp_pos(points[1], points[2], 2.0 / 3.0);
        let vertical_a = lerp_pos(points[0], points[1], 1.0 / 3.0);
        let vertical_b = lerp_pos(points[3], points[2], 1.0 / 3.0);
        let vertical_c = lerp_pos(points[0], points[1], 2.0 / 3.0);
        let vertical_d = lerp_pos(points[3], points[2], 2.0 / 3.0);
        let guide = egui::Stroke::new(0.8, egui::Color32::from_white_alpha(110));
        painter.line_segment([horizontal_a, horizontal_b], guide);
        painter.line_segment([horizontal_c, horizontal_d], guide);
        painter.line_segment([vertical_a, vertical_b], guide);
        painter.line_segment([vertical_c, vertical_d], guide);

        for point in points {
            painter.rect_filled(
                egui::Rect::from_center_size(point, egui::vec2(8.0, 8.0)),
                1.0,
                accent,
            );
            painter.rect_stroke(
                egui::Rect::from_center_size(point, egui::vec2(8.0, 8.0)),
                1.0,
                egui::Stroke::new(1.0, egui::Color32::WHITE),
                egui::StrokeKind::Inside,
            );
        }
        for index in 0..4 {
            let edge_mid = points[index] + (points[(index + 1) % 4] - points[index]) * 0.5;
            painter.rect_filled(
                egui::Rect::from_center_size(edge_mid, egui::vec2(7.0, 7.0)),
                1.0,
                accent,
            );
        }
        let top_mid = lerp_pos(points[0], points[1], 0.5);
        let direction = (top_mid - center).normalized();
        let rotate_handle = top_mid + direction * 26.0;
        painter.line_segment([top_mid, rotate_handle], egui::Stroke::new(1.2, accent));
        painter.circle_filled(rotate_handle, 6.0, accent);
        painter.circle_stroke(
            rotate_handle,
            6.0,
            egui::Stroke::new(1.0, egui::Color32::WHITE),
        );
    }
}
