use crate::app::constants::BTN_GSIZE;
use crate::app::types::ViewerApp;
use crate::app::ui::{SvgIcon, paint_svg_icon};
use crate::ui_theme::scaled_text_size;
use eframe::egui;

impl ViewerApp {
    ///returns text scale/size in the scaling options
    fn text_size(&self) -> f32 {
        self.settings_manager.get().ui_text_scale
    }

    /// Calculate the fit zoom for the image
    pub fn calculate_fit_zoom(&mut self, texture_size: egui::Vec2, available: egui::Vec2) -> bool {
        // Check if we should actually apply fit
        let should_fit = {
            let width = texture_size.x;
            let height = texture_size.y;
            let ratio = if width > height {
                height / width
            } else {
                width / height
            };
            // Only apply fit if ratio is >= 0.1 (not extreme aspect ratio)
            ratio >= 0.1
        };
        let zoom_x = available.x / texture_size.x;
        let zoom_y = available.y / texture_size.y;
        let allow_upscale = self.settings_manager.get().image_fit_mode == "all";

        // The all-images policy always contains the complete image in the
        // available area, including panoramas and very tall images, and may
        // enlarge small images. The default big-only policy keeps the prior
        // 1.0 zoom ceiling and the existing extreme-aspect-ratio behavior.
        if allow_upscale {
            self.zoom = zoom_x.min(zoom_y);
            self.pan = egui::Vec2::ZERO;
            true
        } else if should_fit {
            self.zoom = zoom_x.min(zoom_y).min(1.0);
            self.pan = egui::Vec2::ZERO;
            true // Applied fit all sides without enlarging small images.
        } else {
            let max_fit_zoom = zoom_x.max(zoom_y).min(1.0);
            self.zoom = max_fit_zoom;
            let snap_to_top = (texture_size.y / 2.0) - (available.y / 2.0) / max_fit_zoom;
            self.pan = egui::Vec2::new(0.0, snap_to_top);
            false // Preserve the existing one-axis fit for extreme ratios.
        }
    }

    /// Keep a useful portion of the image inside the viewport without trapping
    /// large, zoomed-in images inside the viewport. The minimum visible amount
    /// is 20% of the smaller of the image and viewport dimensions, independently
    /// on each axis. This keeps the bound valid even when the image is much larger
    /// than the viewport.
    pub fn clamp_pan_to_viewport(&mut self, viewport: egui::Rect, texture_size: egui::Vec2) {
        let zoom = self.zoom.max(0.001);
        let image_size = texture_size * zoom;
        let image_center = viewport.center() + self.pan * zoom;

        let min_visible_x = image_size.x.min(viewport.width()).max(0.0) * 0.20;
        let min_visible_y = image_size.y.min(viewport.height()).max(0.0) * 0.20;
        let min_center_x = viewport.left() + min_visible_x - image_size.x * 0.5;
        let max_center_x = viewport.right() - min_visible_x + image_size.x * 0.5;
        let min_center_y = viewport.top() + min_visible_y - image_size.y * 0.5;
        let max_center_y = viewport.bottom() - min_visible_y + image_size.y * 0.5;

        let clamped_center = egui::pos2(
            image_center.x.clamp(min_center_x, max_center_x),
            image_center.y.clamp(min_center_y, max_center_y),
        );
        self.pan += (clamped_center - image_center) / zoom;
    }

    /// Get the image rectangle centered in available space
    pub fn get_image_rect(&self, texture_size: egui::Vec2, center: egui::Pos2) -> egui::Rect {
        let display_size = texture_size * self.zoom;
        egui::Rect::from_center_size(center + self.pan * self.zoom, display_size)
    }

    /// button based on BTN_GSIZE value
    pub fn button_icon(
        &self,
        ui: &mut egui::Ui,
        icon: SvgIcon,
        label: &str,
        enabled: bool,
        tooltip: &str,
        size: egui::Vec2,
    ) -> bool {
        let text_dpp = self.text_size();
        let (rect, response) = ui.allocate_exact_size(
            egui::vec2(
                (BTN_GSIZE * size.x * text_dpp).max(BTN_GSIZE),
                (BTN_GSIZE * size.y * text_dpp).max(BTN_GSIZE),
            ),
            if enabled {
                egui::Sense::click()
            } else {
                egui::Sense::hover()
            },
        );

        let pressed = response.is_pointer_button_down_on();
        let hovered = response.hovered() && !pressed;

        // Animate the hover state 0..1 over ~120ms. Use the response id so
        // multiple buttons don't share animation state.
        let hover_t = ui.ctx().animate_bool_with_time(
            response.id.with("button_icon_hover"),
            hovered && enabled,
            0.12,
        );

        let platform_profile = crate::ui_theme::current_look_profile(ui.ctx());
        let win98 = platform_profile == "win98";
        let corner_radius = if win98 { 0 } else { 10 };

        // Idle / hover / pressed colors, resolved per state.
        let idle_fill = egui::Color32::TRANSPARENT;
        let hover_fill = {
            let v = &ui.visuals().widgets.hovered;
            if v.bg_fill == egui::Color32::TRANSPARENT {
                crate::ui_theme::with_alpha(ui.visuals().selection.bg_fill, 72)
            } else {
                v.bg_fill
            }
        };
        let pressed_fill = {
            let v = &ui.visuals().widgets.active;
            if v.bg_fill == egui::Color32::TRANSPARENT {
                crate::ui_theme::with_alpha(ui.visuals().selection.bg_fill, 120)
            } else {
                v.bg_fill
            }
        };

        let idle_stroke = if enabled {
            ui.visuals().widgets.noninteractive.bg_stroke.color
        } else {
            ui.visuals().widgets.noninteractive.bg_stroke.color
        };
        let hover_stroke = {
            let v = &ui.visuals().widgets.hovered;
            if v.bg_stroke.width > 0.0 {
                v.bg_stroke.color
            } else {
                ui.visuals().selection.stroke.color
            }
        };
        let pressed_stroke = {
            let v = &ui.visuals().widgets.active;
            if v.bg_stroke.width > 0.0 {
                v.bg_stroke.color
            } else {
                ui.visuals().selection.stroke.color
            }
        };

        // Pressed snaps; otherwise lerp idle <-> hover by hover_t.
        let (fill, stroke_color, stroke_width) = if pressed {
            (pressed_fill, pressed_stroke, 2.0)
        } else {
            (
                lerp_color(idle_fill, hover_fill, hover_t),
                lerp_color(idle_stroke, hover_stroke, hover_t),
                1.0,
            )
        };

        if fill != egui::Color32::TRANSPARENT {
            ui.painter()
                .rect_filled(rect, egui::CornerRadius::same(corner_radius), fill);
        }

        ui.painter().rect_stroke(
            rect,
            egui::CornerRadius::same(corner_radius),
            egui::Stroke::new(stroke_width, stroke_color),
            egui::StrokeKind::Inside,
        );

        // Icon + label, centered as a group.
        let icon_size = if size.y < BTN_GSIZE - 1.0 {
            BTN_GSIZE / 1.5
        } else {
            BTN_GSIZE * 1.1
        };
        let icon_label_gap = BTN_GSIZE / 3.0;
        let font = egui::FontId::proportional(scaled_text_size(
            ui.ctx(),
            if size.y < BTN_GSIZE - 1.0 {
                BTN_GSIZE / 1.5
            } else {
                BTN_GSIZE * 0.9
            },
        ));
        let tint = if enabled {
            ui.visuals().text_color()
        } else {
            ui.visuals().weak_text_color()
        };
        let label_galley = ui
            .painter()
            .layout_no_wrap(label.to_owned(), font.clone(), tint);
        let label_size = label_galley.size();

        // Total width of the icon + gap + label.
        let group_width = icon_size + icon_label_gap + label_size.x;

        // Center the group horizontally; keep it vertically centered.
        let group_left = rect.center().x - group_width * 0.5;
        let icon_rect = egui::Rect::from_center_size(
            egui::pos2(group_left + icon_size * 0.5, rect.center().y),
            egui::vec2(icon_size, icon_size),
        );

        paint_svg_icon(ui, icon_rect, icon, tint);

        ui.painter().galley(
            egui::pos2(
                icon_rect.right() + icon_label_gap,
                rect.center().y - label_size.y * 0.5,
            ),
            label_galley,
            tint,
        );
        response.on_hover_text(tooltip).clicked()
    }
}

fn lerp_color(a: egui::Color32, b: egui::Color32, t: f32) -> egui::Color32 {
    let t = t.clamp(0.0, 1.0);
    let a = a.to_srgba_unmultiplied();
    let b = b.to_srgba_unmultiplied();
    let mix = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round() as u8;
    // Interpolate RGB; take the larger alpha so a transparent idle fill
    // still fades toward the hover color correctly.
    egui::Color32::from_rgba_unmultiplied(
        mix(a[0], b[0]),
        mix(a[1], b[1]),
        mix(a[2], b[2]),
        mix(a[3], b[3]),
    )
}

/*
pub fn render_drag_area(ctx: &egui::Context, ui: &mut egui::Ui) {
    let drag_response = ui.interact(
        ui.max_rect(),
        ui.scope_id().with("window_drag"),
        egui::Sense::click_and_drag(),
    );

    if drag_response.double_clicked() {
        let maximized = ctx.input(|i| i.viewport().maximized.unwrap_or(false));
        ctx.send_viewport_cmd(egui::ViewportCommand::Maximized(!maximized));
    } else if drag_response.drag_started() {
        ctx.send_viewport_cmd(egui::ViewportCommand::StartDrag);
    }
}
 */

pub fn format_file_size(bytes: u64) -> String {
    const KB: f64 = 1024.0;
    const MB: f64 = KB * 1024.0;
    const GB: f64 = MB * 1024.0;

    let bytes_f = bytes as f64;

    if bytes_f >= GB {
        format!("{:.2} GB", bytes_f / GB)
    } else if bytes_f >= MB {
        format!("{:.2} MB", bytes_f / MB)
    } else if bytes_f >= KB {
        format!("{:.1} KB", bytes_f / KB)
    } else {
        format!("{} B", bytes)
    }
}

/// Paint the theme-tinted SVG sidebar/drawer icon. `show_sidebar` points the
/// arrow into the window; `false` points it back toward the left edge.
pub fn paint_sidebar_drawer_icon(ui: &egui::Ui, rect: egui::Rect, show_sidebar: bool) {
    let icon = if show_sidebar {
        super::svg_icons::SvgIcon::SidebarShow
    } else {
        super::svg_icons::SvgIcon::SidebarHide
    };
    super::svg_icons::paint_svg_icon(ui, rect, icon, ui.visuals().text_color());
}
