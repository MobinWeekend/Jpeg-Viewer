use crate::app::constants::{BTN_GSIZE, BTN_HOME_SHORTCUT_ICON_SIZE_MULTIPLIER};
use crate::app::types::ViewerApp;
use crate::app::ui::SvgIcon;
use crate::ui_theme::scaled_text_size;
use eframe::egui;

impl ViewerApp {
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

    /// Legacy Home shortcut helper retained as a thin adapter to the shared
    /// `AppButton` widget. Its dimensions are expressed as multipliers of
    /// `BTN_GSIZE`, preserving the existing shortcut sizing while gaining
    /// egui keyboard-focus and accessibility behavior.
    pub fn button_icon(
        &self,
        ui: &mut egui::Ui,
        icon: SvgIcon,
        label: &str,
        enabled: bool,
        tooltip: &str,
        size: egui::Vec2,
    ) -> bool {
        let label_size = if size.y < BTN_GSIZE - 1.0 {
            BTN_GSIZE * 0.5
        } else {
            BTN_GSIZE * 0.7
        };
        ui.add(
            crate::app::ui::AppButton::new(
                egui::RichText::new(label).size(scaled_text_size(ui.ctx(), label_size)),
            )
            .icon(icon)
            .enabled(enabled)
            .tooltip(tooltip)
            .size_multiplier(size.x, size.y)
            .icon_size_multiplier(BTN_HOME_SHORTCUT_ICON_SIZE_MULTIPLIER),
        )
        .clicked()
    }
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
