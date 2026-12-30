use crate::app::types::ViewerApp;
use eframe::egui;

pub fn rename_warning(app: &mut ViewerApp, ctx: &egui::Context) {
    // Dismissal lasts only while the same image stays open.
    let id = egui::Id::unique("rename_warning_dismissed");
    if let Some(path) = ctx.data(|d| d.get_temp::<std::path::PathBuf>(id)) {
        if app.current_image_path.as_ref() == Some(&path) {
            return;
        }
        ctx.data_mut(|d| d.remove::<std::path::PathBuf>(id));
    }

    let Some((current, suggested)) = app.get_rename_suggestion() else {
        return;
    };

    super::overlay_area(
        "rename_warning",
        egui::Align2::CENTER_TOP,
        egui::vec2(0.0, 42.0),
        ctx,
    )
    .show(ctx, |ui| {
        egui::Frame::new()
            .fill(ctx.global_style().visuals.panel_fill)
            .inner_margin(egui::Margin::symmetric(8, 4))
            .corner_radius(crate::ui_theme::widget_corner_radius(ctx))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label(
                        egui::RichText::new("⚠")
                            .color(ui.visuals().error_fg_color)
                            .size(24.0),
                    );

                    ui.label(format!("Detected .{} (current: .{})", suggested, current));

                    let rename_btn = crate::app::ui::button(
                        ui,
                        egui::RichText::new(" Rename ")
                            .color(ui.visuals().hyperlink_color)
                            .size(14.0),
                    );

                    if rename_btn.clicked() {
                        app.apply_rename_suggestion();
                    }
                    if crate::app::ui::button(ui, "✕")
                        .on_hover_text("Dismiss until you come back to this image")
                        .clicked()
                        && let Some(path) = app.current_image_path.clone()
                    {
                        ctx.data_mut(|d| d.insert_temp(id, path));
                    }
                });
            });
    });
}
