//! Settings file location, open-folder action, and read/write error status.

use crate::app::types::ViewerApp;
use eframe::egui;

pub fn render(app: &mut ViewerApp, ui: &mut egui::Ui, _ctx: &egui::Context) {
    ui.vertical(|ui| {
        ui.add_space(4.0);

        let path = app.settings_manager.path();
        let folder = path.parent().unwrap_or(path);

        ui.label(egui::RichText::new("INI file").strong());
        ui.add(
            egui::Label::new(
                egui::RichText::new(path.display().to_string())
                    .color(ui.visuals().weak_text_color())
                    .monospace(),
            )
            .wrap(),
        );
        ui.add_space(6.0);

        ui.horizontal(|ui| {
            let (icon_rect, _) =
                ui.allocate_exact_size(egui::vec2(18.0, 18.0), egui::Sense::hover());
            crate::app::ui::paint_svg_icon(
                ui,
                icon_rect,
                crate::app::ui::SvgIcon::OpenFolder,
                ui.visuals().text_color(),
            );
            if ui
                .add(
                    crate::app::ui::AppButton::new(
                        egui::RichText::new("Open Settings Folder").size(13.0),
                    )
                    .min_size(egui::vec2(190.0, 28.0)),
                )
                .on_hover_text("Open the folder containing settings.ini in your file manager")
                .clicked()
                && let Err(error) = open::that(folder)
            {
                eprintln!(
                    "Could not open settings folder {}: {error}",
                    folder.display()
                );
            }
        });
        ui.add_space(6.0);
        render_location(app, ui);
        ui.add_space(6.0);

        if let Some(err) = app.settings_manager.last_error() {
            ui.horizontal_wrapped(|ui| {
                ui.label(
                    egui::RichText::new(format!("⚠ {err}")).color(ui.visuals().error_fg_color),
                );
            });
        } else {
            ui.label(egui::RichText::new("✓ Settings loaded successfully").weak());
        }
    });
}

/// Moves settings and data between the user folder and the program folder.
fn render_location(app: &mut ViewerApp, ui: &mut egui::Ui) {
    let portable = crate::settings::location::is_portable();
    let result_id = egui::Id::unique("data_move_result");
    let confirm_id = egui::Id::unique("data_move_confirm");
    ui.label(egui::RichText::new("Data location").strong());
    ui.label(if portable {
        "Settings and data are kept beside the program (portable)."
    } else {
        "Settings and data are kept in your user folder."
    });
    let mut confirm = ui.data(|d| d.get_temp::<bool>(confirm_id).unwrap_or(false));
    if !confirm {
        let label = if portable {
            "Move to my user folder…"
        } else {
            "Move beside the program…"
        };
        confirm = ui.add(crate::app::ui::AppButton::new(label)).clicked();
    } else {
        ui.weak(if portable {
            "Your current user folder is backed up first. The portable folder is renamed, not deleted."
        } else {
            "Settings, queues, caches and themes are copied. The originals stay as a backup."
        });
        ui.horizontal(|ui| {
            if ui.add(crate::app::ui::AppButton::new("Move")).clicked() {
                let message = match app.settings_manager.move_data(!portable) {
                    Ok(()) => "Done. Restart JPEG Viewer to finish.".to_owned(),
                    Err(error) => error,
                };
                ui.data_mut(|d| d.insert_temp(result_id, message));
                confirm = false;
            }
            if ui.add(crate::app::ui::AppButton::new("Cancel")).clicked() {
                confirm = false;
            }
        });
    }
    ui.data_mut(|d| d.insert_temp(confirm_id, confirm));
    if let Some(message) = ui.data(|d| d.get_temp::<String>(result_id)) {
        ui.label(message);
    }
}
