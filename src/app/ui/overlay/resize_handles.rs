// Custom window border and resize hit areas used when native decorations are disabled.
use eframe::egui;

const MIN_RESIZE_HANDLE_SIZE: f32 = 2.0;
const MAX_RESIZE_HANDLE_SIZE: f32 = 8.0;
pub(super) const CORNER_RESIZE_HIT_SIZE: f32 = 26.0;
const FRAME_STROKE_ALPHA: u8 = 0; // fully transparent frame; resize hit areas remain active

pub fn render_resize_handles(
    ctx: &egui::Context,
    thickness: f32,
    border_color: egui::Color32,
    custom_titlebar: bool,
) {
    let viewport = ctx.input(|input| input.viewport().clone());
    if viewport.fullscreen.unwrap_or(false)
        || viewport.maximized.unwrap_or(false)
        || viewport.minimized.unwrap_or(false)
    {
        return;
    }

    // With a decorative parent frame, resize over its border + content gap.
    // Without that frame, anchor the hit areas directly to the live native client
    // viewport: a cached CentralPanel rect can be inset or stale after switching
    // frame modes, leaving the true window edge outside every resize target.
    let custom_surface_active = crate::app::ui::main_window_custom_surface_active(ctx);
    let (rect, content_rect) = if custom_surface_active {
        let frame = crate::app::ui::main_window_frame_rect(ctx);
        let content = crate::app::ui::main_window_surface_rect(ctx).intersect(frame);
        (frame, content)
    } else {
        let viewport = ctx.input(|input| input.viewport_rect());
        (viewport, viewport)
    };
    let s = if thickness.is_finite() {
        thickness.clamp(MIN_RESIZE_HANDLE_SIZE, MAX_RESIZE_HANDLE_SIZE)
    } else {
        6.0
    };
    if rect.width() < s * 2.0 || rect.height() < s * 2.0 {
        return;
    }

    // Child panels begin at `content_rect`; the band between their bounds and
    // `rect` is the frame's border + internal gap. Include that entire band in
    // the resize target, while retaining the user's configured minimum width.
    let gap_left = (content_rect.left() - rect.left()).max(0.0);
    let gap_right = (rect.right() - content_rect.right()).max(0.0);
    let gap_top = (content_rect.top() - rect.top()).max(0.0);
    let gap_bottom = (rect.bottom() - content_rect.bottom()).max(0.0);
    let edge_x = effective_edge_width(gap_left.max(gap_right), s, rect.width());
    let edge_y = effective_edge_width(gap_top.max(gap_bottom), s, rect.height());

    // Keep generous resize targets at the bottom corners, but do not let the
    // top-left resize target cover the first title-bar control. The top edge is
    // only the visible frame strip; title-bar controls start flush at the left.
    let corner = CORNER_RESIZE_HIT_SIZE
        .min(rect.width() * 0.5)
        .min(rect.height() * 0.5);
    let top_corner = s.max(6.0).min(corner);
    // Exclude the entire three-button caption cluster from the top-edge resize
    // target, not only Close: all custom caption controls begin at the top edge.
    let top_right_exclusion = if custom_titlebar {
        (3.0_f32 * 46.0 + 4.0).min((rect.width() - top_corner).max(0.0))
    } else {
        top_corner
    };
    // On a custom-titlebar window, the caption buttons own the top/right corner.
    // Keep resize hitboxes out of their enlarged hit areas, especially Close.
    let right_edge_corner = if custom_titlebar {
        40.0_f32.min(rect.height() * 0.5)
    } else {
        corner
    };
    // The handle areas initiate native resize gestures; render them after other overlay
    // controls so their edge/corner input can win over the custom title-bar drag region.
    render_handle(
        ctx,
        "resize_top",
        top_edge_rect(&rect, top_corner, top_right_exclusion, edge_y),
        egui::ResizeDirection::North,
        egui::CursorIcon::ResizeVertical,
    );
    render_handle(
        ctx,
        "resize_bottom",
        bottom_edge_rect(&rect, corner, edge_y),
        egui::ResizeDirection::South,
        egui::CursorIcon::ResizeVertical,
    );
    render_handle(
        ctx,
        "resize_left",
        left_edge_rect(&rect, corner, edge_x),
        egui::ResizeDirection::West,
        egui::CursorIcon::ResizeHorizontal,
    );
    render_handle(
        ctx,
        "resize_right",
        right_edge_rect(&rect, right_edge_corner, edge_x),
        egui::ResizeDirection::East,
        egui::CursorIcon::ResizeHorizontal,
    );
    render_handle(
        ctx,
        "resize_top_left",
        top_left_rect(&rect, top_corner),
        egui::ResizeDirection::NorthWest,
        egui::CursorIcon::ResizeNorthWest,
    );
    if !custom_titlebar {
        render_handle(
            ctx,
            "resize_top_right",
            top_right_rect(&rect, corner),
            egui::ResizeDirection::NorthEast,
            egui::CursorIcon::ResizeNorthEast,
        );
    }
    render_handle(
        ctx,
        "resize_bottom_left",
        bottom_left_rect(&rect, corner),
        egui::ResizeDirection::SouthWest,
        egui::CursorIcon::ResizeSouthWest,
    );
    render_handle(
        ctx,
        "resize_bottom_right",
        bottom_right_rect(&rect, corner),
        egui::ResizeDirection::SouthEast,
        egui::CursorIcon::ResizeSouthEast,
    );

    let radius = crate::app::ui::main_window_frame_corner_radius(ctx);
    ctx.layer_painter(egui::LayerId::new(
        egui::Order::Foreground,
        egui::Id::unique("jpeg_viewer_custom_window_frame"),
    ))
    .rect_stroke(
        rect.shrink(s * 0.5),
        radius,
        egui::Stroke::new(
            s,
            crate::ui_theme::with_alpha(border_color, FRAME_STROKE_ALPHA),
        ),
        egui::StrokeKind::Inside,
    );
}

fn effective_edge_width(gap: f32, configured_minimum: f32, dimension: f32) -> f32 {
    configured_minimum.max(gap).min(dimension.max(0.0) * 0.25)
}

fn render_handle(
    ctx: &egui::Context,
    id: &'static str,
    rect: egui::Rect,
    direction: egui::ResizeDirection,
    cursor: egui::CursorIcon,
) {
    // Reuse one stable root ID for both the layer and Area so the z-order
    // operation and the interactive hit target always refer to the same layer.
    let area_id = egui::Id::unique(("jpeg_viewer_resize_handle", id));
    let layer_id = egui::LayerId::new(egui::Order::Foreground, area_id);
    // Areas can retain a prior z-order from interaction history; explicitly raise
    // the resize hitbox so title-bar controls cannot swallow corner/edge drags.
    ctx.move_to_top(layer_id);
    egui::Area::new(area_id)
        .order(egui::Order::Foreground)
        .interactable(true)
        .movable(false)
        .fixed_pos(rect.min)
        .show(ctx, |ui| {
            let size = rect.size();
            ui.set_min_size(size);
            ui.set_max_size(size);
            let (_id, rect) = ui.allocate_space(size);
            let response = ui.interact(
                rect,
                ui.scope_id().with("resize_handle"),
                egui::Sense::click_and_drag(),
            );
            if response.hovered() {
                ctx.set_cursor_icon(cursor);
            }
            if response.drag_started_by(egui::PointerButton::Primary) {
                ctx.send_viewport_cmd(egui::ViewportCommand::BeginResize(direction));
                #[cfg(target_os = "linux")]
                crate::platform::linux_pointer_recovery::after_native_window_operation(ctx);
            }
        });
}

fn top_edge_rect(rect: &egui::Rect, left_inset: f32, right_inset: f32, edge: f32) -> egui::Rect {
    egui::Rect::from_min_max(
        egui::pos2(rect.left() + left_inset, rect.top()),
        egui::pos2(rect.right() - right_inset, rect.top() + edge),
    )
}
fn bottom_edge_rect(rect: &egui::Rect, corner: f32, edge: f32) -> egui::Rect {
    egui::Rect::from_min_max(
        egui::pos2(rect.left() + corner, rect.bottom() - edge),
        egui::pos2(rect.right() - corner, rect.bottom()),
    )
}
fn left_edge_rect(rect: &egui::Rect, corner: f32, edge: f32) -> egui::Rect {
    egui::Rect::from_min_max(
        egui::pos2(rect.left(), rect.top() + corner),
        egui::pos2(rect.left() + edge, rect.bottom() - corner),
    )
}
fn right_edge_rect(rect: &egui::Rect, corner: f32, edge: f32) -> egui::Rect {
    egui::Rect::from_min_max(
        egui::pos2(rect.right() - edge, rect.top() + corner),
        egui::pos2(rect.right(), rect.bottom() - corner),
    )
}
fn top_left_rect(rect: &egui::Rect, size: f32) -> egui::Rect {
    egui::Rect::from_min_size(rect.min, egui::vec2(size, size))
}
fn top_right_rect(rect: &egui::Rect, size: f32) -> egui::Rect {
    // Keep the top-right resize affordance inside the final two-pixel frame strip.
    // This leaves the caption buttons almost flush with the right window edge.
    let width = 2.0_f32.min(size).min(rect.width());
    egui::Rect::from_min_max(
        egui::pos2(rect.right() - width, rect.top()),
        egui::pos2(rect.right(), rect.top() + size),
    )
}
fn bottom_left_rect(rect: &egui::Rect, size: f32) -> egui::Rect {
    egui::Rect::from_min_max(
        egui::pos2(rect.left(), rect.bottom() - size),
        egui::pos2(rect.left() + size, rect.bottom()),
    )
}
fn bottom_right_rect(rect: &egui::Rect, size: f32) -> egui::Rect {
    egui::Rect::from_min_max(
        egui::pos2(rect.right() - size, rect.bottom() - size),
        rect.max,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resize_band_covers_frame_to_content_gap() {
        let frame = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(800.0, 600.0));
        let content = frame.shrink2(egui::vec2(13.0, 11.0));
        let edge_x = effective_edge_width(
            (content.left() - frame.left()).max(frame.right() - content.right()),
            4.0,
            frame.width(),
        );
        let edge_y = effective_edge_width(
            (content.top() - frame.top()).max(frame.bottom() - content.bottom()),
            4.0,
            frame.height(),
        );

        assert_eq!(edge_x, 13.0);
        assert_eq!(edge_y, 11.0);
    }

    #[test]
    fn configured_resize_thickness_is_a_minimum() {
        assert_eq!(effective_edge_width(3.0, 8.0, 100.0), 8.0);
        assert_eq!(effective_edge_width(10.0, 6.0, 100.0), 10.0);
    }
}
