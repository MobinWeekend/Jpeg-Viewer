//! Theme asset helpers for custom-painted application surfaces.

use eframe::egui;

/// Paints a semantic theme texture over the panel's configured base fill.
/// `sidebar` falls back to `panel` so themes can provide one shared surface.
pub(crate) fn paint_sidebar_texture(ui: &egui::Ui) -> bool {
    let rect = ui.clip_rect();
    crate::ui_theme::paint_theme_surface_texture(ui, rect, "sidebar")
        || crate::ui_theme::paint_theme_surface_texture(ui, rect, "panel")
}
