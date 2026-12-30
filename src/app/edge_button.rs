//! Pill buttons floating at the edges of the view: page scrolling for tall
//! images, and previous/next image navigation.

use crate::app::types::ViewerApp;
use crate::app::ui::overlay::{apply_toolbar_foreground, toolbar_frame};
use crate::app::ui::{SvgIcon, svg_icon_texture};
use crate::input::shortcuts::ViewerCommand;
use eframe::egui;

/// Gap between a button and the edge of the view.
pub(crate) const EDGE_GAP: f32 = 6.0;
pub(crate) const THICKNESS: f32 = 32.0;
/// The previous/next image buttons are slimmer and sit near the view edges.
pub(crate) const SIDE_THICKNESS: f32 = 22.0;
pub(crate) const SIDE_GAP: f32 = 8.0;
/// Width a fitted image leaves free on each side for those buttons: the gap,
/// the button with its border, and a little breathing room.
pub(crate) const SIDE_RESERVE: f32 = SIDE_GAP + SIDE_THICKNESS + 8.0;
const LENGTH: f32 = 72.0;
/// Room taken along an edge by the scrollbar or a scroll button.
const LANE: f32 = 36.0;

/// Shows one button and returns true when it was clicked. `upright` buttons sit
/// on the left or right edge; `turn` rotates the icon.
#[allow(clippy::too_many_arguments)]
pub(crate) fn show(
    ctx: &egui::Context,
    id: egui::Id,
    align: egui::Align2,
    position: egui::Pos2,
    upright: bool,
    thickness: f32,
    icon: SvgIcon,
    turn: f32,
    hint: &str,
) -> bool {
    let mut clicked = false;
    egui::Area::new(id)
        .order(egui::Order::Foreground)
        .pivot(align)
        .fixed_pos(position)
        .show(ctx, |ui| {
            themed_frame(ctx).show(ui, |ui| {
                apply_toolbar_foreground(ui, ctx);
                let size = if upright {
                    egui::vec2(thickness, LENGTH)
                } else {
                    egui::vec2(LENGTH, thickness)
                };
                let (rect, response) = ui.allocate_exact_size(size, egui::Sense::click());
                paint_icon(ui, &response, rect, icon, turn, 18.0);
                clicked = response
                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                    .on_hover_text(hint)
                    .clicked();
            });
        });
    clicked
}

/// The part of the view not covered by the viewer's own bars (toolbars, info
/// line, counter, corner controls), so floating controls can be placed in it.
pub(crate) fn safe_view(ctx: &egui::Context, view: egui::Rect) -> egui::Rect {
    let own = [
        "long_view_bar",
        "long_view_back",
        "long_view_forward",
        "side_previous_image",
        "side_next_image",
    ]
    .map(egui::Id::unique);
    let obstacles: Vec<egui::Rect> = ctx.memory(|memory| {
        memory
            .areas()
            .visible_layer_ids()
            .into_iter()
            .filter(|layer| layer.order == egui::Order::Foreground && !own.contains(&layer.id))
            .filter_map(|layer| memory.area_rect(layer.id))
            .collect()
    });

    let mut safe = view;
    for rect in obstacles {
        let size = rect.size();
        // Skip resize grips, and menus or dialogs, which are meant to cover.
        if !rect.intersects(view) || size.min_elem() < 16.0 || size.min_elem() > 120.0 {
            continue;
        }
        if size.y > size.x * 1.5 {
            // A vertical toolbar.
            if rect.center().x < view.center().x {
                safe.min.x = safe.min.x.max(rect.right());
            } else {
                safe.max.x = safe.max.x.min(rect.left());
            }
        } else if rect.top() < view.top() + 80.0 {
            safe.min.y = safe.min.y.max(rect.bottom());
        } else if rect.bottom() > view.bottom() - 80.0 {
            safe.max.y = safe.max.y.min(rect.top());
        }
    }
    // A very small window has no free room; overlapping beats vanishing.
    if safe.width() < 160.0 || safe.height() < 200.0 {
        view
    } else {
        safe
    }
}

/// Toolbar colours for a floating control, so it follows the active theme.
pub(crate) fn themed_frame(ctx: &egui::Context) -> egui::Frame {
    toolbar_frame(ctx).inner_margin(0.0).corner_radius(16.0)
}

/// Draws an icon in the foreground colour that matches the response state.
pub(crate) fn paint_icon(
    ui: &egui::Ui,
    response: &egui::Response,
    rect: egui::Rect,
    icon: SvgIcon,
    turn: f32,
    side: f32,
) {
    if response.hovered() {
        ui.painter()
            .rect_filled(rect, 12.0, ui.visuals().widgets.hovered.weak_bg_fill);
    }
    if let Some(texture) = svg_icon_texture(ui.ctx(), icon, side) {
        let side = egui::Vec2::splat(side);
        egui::Image::from_texture((texture.id(), side))
            .tint(ui.style().interact(response).fg_stroke.color)
            .rotate(turn, egui::Vec2::splat(0.5))
            .paint_at(ui, egui::Rect::from_center_size(rect.center(), side));
    }
}

/// Set each frame by the tall-image view so these buttons can move out of the
/// way of its scrollbar (and, for wide images, its scroll buttons).
pub(crate) fn long_view_marker() -> egui::Id {
    egui::Id::unique("long_view_marker")
}

pub(crate) fn show_image_navigation(app: &mut ViewerApp, ctx: &egui::Context) {
    if !crate::ui_theme::side_navigation_buttons_enabled(app.settings_manager.get(), ctx)
        || app.image_entries.len() < 2
    {
        return;
    }
    // Centred on the view itself. Following the other floating bars made the
    // buttons jump during a resize, as those bars settle a frame later.
    let view = app.main_view_rect(ctx);
    let pass = ctx.cumulative_pass_nr();
    let long = ctx
        .data(|d| d.get_temp::<(u64, bool)>(long_view_marker()))
        .filter(|(at, _)| at + 1 >= pass)
        .map(|(_, vertical)| vertical);
    let left = SIDE_GAP + if long == Some(false) { LANE } else { 0.0 };
    let right = SIDE_GAP
        + match long {
            // Outside the button: the tall image's slim scrollbar.
            Some(true) => crate::app::long_view::BAR_LANE,
            Some(false) => LANE,
            None => 0.0,
        };

    let previous = show(
        ctx,
        egui::Id::unique("side_previous_image"),
        egui::Align2::LEFT_CENTER,
        view.left_center() + egui::vec2(left, 0.0),
        true,
        SIDE_THICKNESS,
        SvgIcon::NavigationPrevious,
        0.0,
        "Previous image",
    );
    let next = show(
        ctx,
        egui::Id::unique("side_next_image"),
        egui::Align2::RIGHT_CENTER,
        view.right_center() - egui::vec2(right, 0.0),
        true,
        SIDE_THICKNESS,
        SvgIcon::NavigationNext,
        0.0,
        "Next image",
    );
    if previous {
        app.handle_command(ctx, ViewerCommand::PreviousImage);
    }
    if next {
        app.handle_command(ctx, ViewerCommand::NextImage);
    }
}
