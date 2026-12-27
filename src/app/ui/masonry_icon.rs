//! Shared custom Masonry mark and buttons.
//!
//! The mark is an editable SVG asset rather than a font glyph, so it remains
//! consistent across platforms and font configurations.
use super::svg_icons::{SvgIcon, paint_svg_icon};
use eframe::egui;

pub(crate) fn draw_masonry_icon(ui: &egui::Ui, rect: egui::Rect, color: egui::Color32) {
    paint_svg_icon(ui, rect, SvgIcon::Masonry, color);
}

/// Draw the application's Home mark from its editable SVG asset.
pub(crate) fn draw_home_icon(ui: &egui::Ui, rect: egui::Rect, color: egui::Color32) {
    paint_svg_icon(ui, rect, SvgIcon::Home, color);
}

/// Render a compact button that carries the shared Masonry icon.
/// `flat` is used for menu rows and title-bar chrome; ordinary buttons retain
/// the current Look profile's standard widget surface.
pub(crate) fn masonry_button(
    ui: &mut egui::Ui,
    label: &str,
    enabled: bool,
    min_width: f32,
    flat: bool,
    hover_highlight: bool,
) -> egui::Response {
    masonry_button_impl(ui, label, enabled, min_width, flat, hover_highlight)
}

fn masonry_button_impl(
    ui: &mut egui::Ui,
    label: &str,
    enabled: bool,
    min_width: f32,
    flat: bool,
    hover_highlight: bool,
) -> egui::Response {
    let font_id = egui::TextStyle::Button.resolve(ui.style());
    let text_color = if enabled {
        ui.visuals().text_color()
    } else {
        ui.visuals().weak_text_color()
    };
    let galley = if label.is_empty() {
        None
    } else {
        Some(
            ui.painter()
                .layout_no_wrap(label.to_owned(), font_id, text_color),
        )
    };
    let icon_size = 16.0;
    let content_width = galley.as_ref().map_or(0.0, |galley| galley.size().x);
    let desired_width = (content_width + icon_size + 25.0).max(min_width.max(28.0));
    let width = desired_width.min(ui.available_width().max(1.0));
    let height = if flat {
        ui.available_height().min(32.0).max(30.0)
    } else {
        ui.available_height().min(38.0).max(30.0)
    };
    let sense = if enabled {
        egui::Sense::click()
    } else {
        egui::Sense::hover()
    };
    let (rect, response) = ui.allocate_exact_size(egui::vec2(width, height), sense);

    let visuals = if !enabled {
        &ui.visuals().widgets.noninteractive
    } else if response.is_pointer_button_down_on() {
        &ui.visuals().widgets.active
    } else if response.hovered() && hover_highlight {
        &ui.visuals().widgets.hovered
    } else {
        &ui.visuals().widgets.inactive
    };
    let show_surface =
        !flat || (hover_highlight && response.hovered()) || response.is_pointer_button_down_on();
    if show_surface && visuals.bg_fill != egui::Color32::TRANSPARENT {
        ui.painter().rect_filled(
            rect,
            crate::ui_theme::widget_corner_radius(ui.ctx()),
            visuals.bg_fill,
        );
    }
    if !flat {
        ui.painter().rect_stroke(
            rect,
            crate::ui_theme::widget_corner_radius(ui.ctx()),
            visuals.bg_stroke,
            egui::StrokeKind::Inside,
        );
    }

    let icon_rect = egui::Rect::from_center_size(
        egui::pos2(rect.left() + 16.0, rect.center().y),
        egui::vec2(icon_size, icon_size),
    );
    let icon_color = if enabled {
        visuals.fg_stroke.color
    } else {
        text_color
    };
    draw_masonry_icon(ui, icon_rect.intersect(rect), icon_color);
    if let Some(galley) = galley {
        ui.painter().galley(
            egui::pos2(
                icon_rect.right() + 7.0,
                rect.center().y - galley.size().y * 0.5,
            ),
            galley,
            text_color,
        );
    }
    response
}

/// Render a compact Masonry mode toggle using the same custom glyph as the
/// larger Masonry actions. The selected state remains visible while Masonry is
/// active, without representing Masonry as a separate workspace tab.
pub(crate) fn masonry_toggle_button(
    ui: &mut egui::Ui,
    active: bool,
    enabled: bool,
    size: f32,
) -> egui::Response {
    let size = size.max(24.0);
    let accent_only = !crate::ui_theme::chrome_actions_use_theme_button_style(ui.ctx());

    // Classic is a generic button style selected by the theme, not a theme-ID
    // exception. In that case use an actual themed selectable button so its
    // fill, border and optional bevel match every other application button.
    let response = if accent_only {
        ui.scope(|ui| {
            let base = ui.visuals().text_color();
            let accent = crate::ui_theme::main_accent_color(ui.ctx());
            let mix = crate::ui_theme::active_theme_paint_tokens(ui.ctx())
                .map(|tokens| tokens.accent_hover_mix)
                .unwrap_or(0.38);
            crate::ui_theme::apply_accent_foreground_hover(ui, base, accent, mix);
            ui.add_enabled(
                enabled,
                egui::Button::new("")
                    .frame(false)
                    .min_size(egui::vec2(size, size)),
            )
        })
        .inner
    } else {
        let response = ui.add_enabled(
            enabled,
            // Selectable buttons have no face until hovered; keep one so the
            // dark icon stays visible on a dark title bar.
            egui::Button::selectable(active, "")
                .frame_when_inactive(true)
                .min_size(egui::vec2(size, size)),
        );
        if crate::ui_theme::button_uses_bevel(ui.ctx()) && !response.hovered() {
            crate::ui_theme::paint_theme_bevel(
                ui,
                response.rect,
                response.is_pointer_button_down_on(),
            );
        }
        response
    };

    let pressed = response.is_pointer_button_down_on();
    let icon_color = if !enabled {
        ui.visuals().weak_text_color()
    } else if accent_only {
        crate::ui_theme::chrome_action_foreground(
            ui.ctx(),
            ui.visuals().text_color(),
            response.hovered(),
            pressed,
        )
    } else if pressed {
        ui.visuals().widgets.active.fg_stroke.color
    } else if response.hovered() {
        ui.visuals().widgets.hovered.fg_stroke.color
    } else if active {
        ui.visuals().selection.stroke.color
    } else {
        ui.visuals().text_color()
    };
    let icon_rect = egui::Rect::from_center_size(response.rect.center(), egui::vec2(19.0, 19.0));
    // While Masonry is active the button leads back, so it shows a return arrow.
    let icon = if active {
        SvgIcon::ReturnToViewer
    } else {
        SvgIcon::Masonry
    };
    paint_svg_icon(ui, icon_rect.intersect(response.rect), icon, icon_color);
    response
}
