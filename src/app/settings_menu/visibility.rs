//! Saved visibility switches. They are written to `visibility.json` at once,
//! independently of the Settings window's Save button.

use crate::app::types::ViewerApp;
use crate::imaging::visibility;
use eframe::egui;

pub fn render(app: &mut ViewerApp, ui: &mut egui::Ui, ctx: &egui::Context) {
    let error_id = egui::Id::unique("jpeg_viewer_visibility_settings_error");
    let mut outcome: Option<Result<(), String>> = None;

    ui.label(
        "Changes here apply immediately and are kept even if you close Settings without saving. \
         No file is deleted or moved.",
    );
    if let Some(problem) = visibility::problem() {
        ui.colored_label(
            ui.visuals().error_fg_color,
            format!("visibility.json could not be loaded: {problem}"),
        );
    }
    if visibility::session().show_all {
        ui.colored_label(
            ui.visuals().warn_fg_color,
            "\"Show all hidden items\" is on, so nothing is hidden right now.",
        );
    }
    ui.add_space(8.0);

    for (switch, mut value) in visibility::saved_switches() {
        ui.add_enabled_ui(switch.applies_here(), |ui| {
            if crate::ui_theme::switch(ui, &mut value, switch.label()) {
                outcome = Some(visibility::set_switch(switch, value));
            }
        });
    }

    ui.add_space(8.0);
    ui.label(egui::RichText::new("Exclusion list headers").strong());
    for (id, name, color, mut value) in visibility::saved_headers() {
        let color = egui::Color32::from_hex(&color).unwrap_or(egui::Color32::GRAY);
        ui.horizontal(|ui| {
            ui.colored_label(color, "●");
            if crate::ui_theme::switch(ui, &mut value, name.as_str()) {
                outcome = Some(visibility::set_header(&id, value));
            }
        });
    }

    match outcome {
        Some(Ok(())) => {
            ctx.data_mut(|data| data.remove::<String>(error_id));
            app.apply_visibility_change();
            ctx.request_repaint_of(egui::ViewportId::ROOT);
            ctx.request_repaint();
        }
        Some(Err(error)) => {
            ctx.data_mut(|data| data.insert_temp(error_id, error));
        }
        None => {}
    }
    if let Some(error) = ctx.data(|data| data.get_temp::<String>(error_id)) {
        ui.colored_label(ui.visuals().error_fg_color, format!("Could not save: {error}"));
    }
}
