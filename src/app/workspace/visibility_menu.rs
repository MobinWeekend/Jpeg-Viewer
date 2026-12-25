//! Toolbar popover with temporary visibility switches.
use crate::imaging::visibility;
use eframe::egui;

/// Returns true when a switch changed and the folder should be reloaded.
pub(super) fn show(ui: &mut egui::Ui) -> bool {
    let mut changed = false;
    ui.menu_button("Visibility", |ui| {
        let mut session = visibility::session();
        let (mut list, headers) = visibility::header_states();
        changed |= ui.checkbox(&mut session.show_all, "Show all hidden items").changed();
        ui.separator();
        ui.add_enabled_ui(!session.show_all, |ui| {
            changed |= ui.checkbox(&mut session.show_os, "Show OS-hidden items").changed();
            changed |= ui
                .checkbox(&mut session.show_markers, "Show marker-file exclusions")
                .changed();
            if ui.checkbox(&mut list, "Apply exclusion list").changed() {
                session.list = Some(list);
                changed = true;
            }
            ui.add_enabled_ui(list, |ui| {
                for (name, color, mut enabled) in headers {
                    let color = egui::Color32::from_hex(&color).unwrap_or(egui::Color32::GRAY);
                    ui.horizontal(|ui| {
                        ui.colored_label(color, "●");
                        if ui.checkbox(&mut enabled, name.as_str()).changed() {
                            session.headers.insert(name.clone(), enabled);
                            changed = true;
                        }
                    });
                }
            });
        });
        if visibility::can_undo() && ui.button("Undo last hide").clicked() {
            match visibility::undo_hide() {
                Ok(()) => changed = true,
                Err(error) => eprintln!("Could not undo: {error}"),
            }
            ui.close();
        }
        if changed {
            visibility::set_session(session);
        }
    });
    changed
}
