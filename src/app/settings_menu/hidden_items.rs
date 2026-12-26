//! "Manage hidden items": what is hidden, why, and how to get it back.

use crate::imaging::visibility::{self, HeaderEdit, HiddenItem, Reason, Rule};
use eframe::egui;
use std::path::{Path, PathBuf};

type Outcome = Option<Result<(), String>>;
type Scan = (PathBuf, Vec<HiddenItem>, bool);

/// Removes the saved file, folder or keyword rule behind a match.
fn remove_rule(header_id: &str, rule: &Rule) -> Result<(), String> {
    let (list, text) = match rule {
        Rule::File(path) => ("files", path.display().to_string()),
        Rule::Folder(path) => ("folders", path.display().to_string()),
        Rule::Keyword(text) => ("keywords", text.clone()),
        Rule::MetadataTag { .. } => return Err("edit metadata rules in visibility.json".into()),
    };
    let index = visibility::saved_rules(header_id)
        .into_iter()
        .find(|(kind, _, saved)| *kind == list && saved.to_lowercase() == text.to_lowercase())
        .map(|(_, index, _)| index)
        .ok_or("rule not found")?;
    visibility::edit_header(header_id, HeaderEdit::RemoveRule { list, index })
}

fn open_folder(ui: &mut egui::Ui, path: &Path) {
    if ui.button("Show in file manager").clicked()
        && let Err(error) = crate::app::external_open::reveal_in_file_manager(path)
    {
        eprintln!("Could not open the folder: {error}");
    }
}

fn hidden_item(ui: &mut egui::Ui, path: &Path, reasons: &[Reason]) -> Outcome {
    let mut outcome = None;
    ui.label(egui::RichText::new(path.file_name().unwrap_or_default().to_string_lossy()).strong());
    ui.weak(path.display().to_string());
    let headers = visibility::saved_headers();
    for reason in reasons {
        ui.horizontal_wrapped(|ui| {
            let Reason::List { header_id, rule, .. } = reason else {
                ui.label(reason.to_string());
                return;
            };
            if let Some((_, _, color, _)) = headers.iter().find(|h| h.0 == *header_id) {
                let color = egui::Color32::from_hex(color).unwrap_or(egui::Color32::GRAY);
                ui.colored_label(color, "●");
            }
            ui.label(reason.to_string());
            if !matches!(rule, Rule::MetadataTag { .. }) && ui.button("Remove rule").clicked() {
                outcome = Some(remove_rule(header_id, rule));
            }
            if ui.button("Disable header").clicked() {
                outcome = Some(visibility::set_header(header_id, false));
            }
        });
    }
    ui.horizontal(|ui| {
        // "Always show" overrides only the exclusion list.
        let listed = reasons.iter().all(|r| matches!(r, Reason::List { .. }));
        if ui.add_enabled(listed, egui::Button::new("Always show")).clicked() {
            outcome = Some(visibility::set_always_show(path, true));
        }
        open_folder(ui, path);
    });
    ui.separator();
    outcome
}

pub(super) fn render(ui: &mut egui::Ui) -> Outcome {
    let mut outcome = None;
    let id = egui::Id::unique("jpeg_viewer_hidden_scan");
    let mut scan = ui.data(|d| d.get_temp::<Scan>(id));

    if visibility::can_undo() && ui.button("Undo last hide").clicked() {
        outcome = Some(visibility::undo_hide());
    }
    if ui.button("Search a folder for hidden items…").clicked()
        && let Some(root) = rfd::FileDialog::new().pick_folder()
    {
        let (items, truncated) = visibility::find_hidden(&root);
        scan = Some((root, items, truncated));
    }
    if let Some((root, items, truncated)) = &scan {
        ui.label(format!("{} hidden item(s) in {}", items.len(), root.display()));
        if *truncated {
            ui.weak("The search stopped early. Choose a smaller folder to see the rest.");
        }
        egui::ScrollArea::vertical()
            .id_salt("hidden_results")
            .max_height(320.0)
            .show(ui, |ui| {
                for (path, reasons) in items {
                    ui.push_id(path, |ui| {
                        if let Some(result) = hidden_item(ui, path, reasons) {
                            outcome = Some(result);
                        }
                    });
                }
            });
    }

    ui.label(egui::RichText::new("Always shown").strong());
    for path in visibility::always_show() {
        ui.horizontal_wrapped(|ui| {
            if ui.button("Remove").clicked() {
                outcome = Some(visibility::set_always_show(&path, false));
            }
            ui.label(path.display().to_string());
        });
    }

    ui.label(egui::RichText::new("Rules pointing to missing items").strong());
    for (header_id, name, _, _) in visibility::saved_headers() {
        for (list, index, text) in visibility::saved_rules(&header_id) {
            if list == "keywords" || Path::new(&text).exists() {
                continue;
            }
            ui.horizontal_wrapped(|ui| {
                if ui.button("Remove").clicked() {
                    let edit = HeaderEdit::RemoveRule { list, index };
                    outcome = Some(visibility::edit_header(&header_id, edit));
                }
                ui.label(format!("{name}: {text}"));
            });
        }
    }

    // Rescan after a successful change so the results are current.
    if matches!(outcome, Some(Ok(())))
        && let Some((root, items, truncated)) = &mut scan
    {
        (*items, *truncated) = visibility::find_hidden(root);
    }
    if let Some(scan) = scan {
        ui.data_mut(|d| d.insert_temp(id, scan));
    }
    outcome
}
