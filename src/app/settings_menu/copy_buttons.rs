//! Copy image and path actions shown at the top of Settings.

use crate::app::constants::{
    BTN_SETTINGS_COPY_HEIGHT_MULTIPLIER, BTN_SETTINGS_COPY_MAX_WIDTH, BTN_SETTINGS_COPY_MIN_WIDTH,
};
use crate::app::types::ViewerApp;
use crate::app::ui::{AppButton, SvgIcon};
use crate::ui_theme::scaled_text_size;
use eframe::egui;

pub fn render(app: &mut ViewerApp, ui: &mut egui::Ui) {
    ui.horizontal(|ui| {
        ui.add_space(8.0);
        if settings_action_button(ui, SvgIcon::ContextCopy, "Copy Image")
            .on_hover_text("Shortcut: Ctrl+C")
            .clicked()
        {
            app.copy_image_to_clipboard();
        }
        ui.add_space(8.0);
        if settings_action_button(ui, SvgIcon::ContextCopyPath, "Copy Path")
            .on_hover_text("Shortcut: Ctrl+Shift+C")
            .clicked()
        {
            app.copy_path_to_clipboard();
        }
    });
    ui.add_space(4.0);
}

fn settings_action_button(ui: &mut egui::Ui, icon: SvgIcon, label: &str) -> egui::Response {
    let width = ((ui.available_width() - 16.0) * 0.5)
        .clamp(BTN_SETTINGS_COPY_MIN_WIDTH, BTN_SETTINGS_COPY_MAX_WIDTH);
    let text_size = scaled_text_size(ui.ctx(), 13.0);
    ui.add(
        AppButton::new(egui::RichText::new(label).size(text_size))
            .icon(icon)
            .accessible_name(label)
            .min_size(egui::vec2(width, 0.0))
            .height_multiplier(BTN_SETTINGS_COPY_HEIGHT_MULTIPLIER),
    )
}
