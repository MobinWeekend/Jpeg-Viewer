//! Tag markers on thumbnails and the Hide / Unhide menu shared by every view.

use crate::imaging::visibility::{self, ItemTag};
use eframe::egui;
use std::path::{Path, PathBuf};

const DOTS: usize = 4;

fn color(tag: &ItemTag) -> egui::Color32 {
    egui::Color32::from_hex(&tag.color).unwrap_or(egui::Color32::GRAY)
}

/// Splits the left edge of a thumbnail into one segment per tag.
pub(crate) fn paint_bar(painter: &egui::Painter, rect: egui::Rect, path: &Path) {
    let tags = visibility::item_tags(path);
    let height = rect.height() / tags.len().max(1) as f32;
    for (index, tag) in tags.iter().enumerate() {
        let top = rect.top() + height * index as f32;
        let segment = egui::Rect::from_min_size(egui::pos2(rect.left(), top), egui::vec2(4.0, height));
        painter.rect_filled(segment, 0.0, color(tag));
    }
}

/// Dots at the bottom left; past four, a "+" that lists every tag on hover.
pub(crate) fn paint_dots(ui: &egui::Ui, rect: egui::Rect, path: &Path) {
    let tags = visibility::item_tags(path);
    let mut center = rect.left_bottom() + egui::vec2(10.0, -10.0);
    let painter = ui.painter();
    for tag in tags.iter().take(DOTS) {
        painter.circle(center, 5.0, color(tag), egui::Stroke::new(1.0, egui::Color32::WHITE));
        center.x += 13.0;
    }
    if tags.len() > DOTS {
        let area = egui::Rect::from_center_size(center, egui::Vec2::splat(14.0));
        painter.circle_filled(center, 7.0, egui::Color32::from_black_alpha(200));
        painter.text(
            center,
            egui::Align2::CENTER_CENTER,
            "+",
            egui::FontId::proportional(13.0),
            egui::Color32::WHITE,
        );
        ui.interact(area, ui.scope_id().with(("tags", path)), egui::Sense::hover())
            .on_hover_ui(|ui| {
                for tag in tags.iter() {
                    ui.colored_label(color(tag), format!("● {}", tag.name));
                }
            });
    }
}

/// "Hide under" and "Unhide" for the given files.
pub(crate) fn menu(ui: &mut egui::Ui, paths: &[PathBuf]) {
    menu_with_title(ui, "Hide under", paths);
}

/// The same controls with a context-specific label, such as an archive action.
pub(crate) fn menu_with_title(ui: &mut egui::Ui, title: &str, paths: &[PathBuf]) {
    toggles(ui, title, paths);
    let mut result = None;
    let tagged = paths
        .iter()
        .any(|path| visibility::item_tags(path).iter().any(|tag| tag.from_list));
    if ui.add_enabled(tagged, egui::Button::new("Unhide")).clicked() {
        result = Some(visibility::unhide_paths(paths));
        ui.close();
    }
    finish(ui, result, paths);
}

/// A submenu with one tick box per tag; ticking adds the rule, unticking removes it.
pub(crate) fn toggles(ui: &mut egui::Ui, title: &str, paths: &[PathBuf]) {
    let mut result = None;
    let mut undo_requested = false;
    crate::app::ui::AppMenu::toggle_submenu(ui, title, |ui| {
        for (id, name, _, _) in visibility::header_states().1 {
            let state = visibility::rule_state(&id, paths);
            let mut ticked = state != visibility::RuleState::Off;
            let changeable = state != visibility::RuleState::Inherited;
            let response = ui
                .add_enabled(changeable, egui::Checkbox::new(&mut ticked, name))
                .on_disabled_hover_text("Tagged by a folder or keyword rule");
            if response.changed() {
                result = Some(if ticked {
                    visibility::hide(&id, paths)
                } else {
                    visibility::remove_rules(&id, paths)
                });
            }
        }
        if visibility::can_undo() {
            ui.separator();
            if ui.button("Undo last hide").clicked() {
                result = Some(visibility::undo_hide());
                undo_requested = true;
                ui.close();
            }
        }
    });
    // Undo restores a whole previous configuration snapshot, not only the
    // item under this context menu. An empty refresh target tells the shared
    // visibility pipeline to rebuild all source-backed collections without
    // trying to drop entries based on this menu's unrelated paths.
    finish(ui, result, if undo_requested { &[] } else { paths });
}

fn finish(ui: &egui::Ui, result: Option<Result<(), String>>, paths: &[PathBuf]) {
    match result {
        Some(Ok(())) => {
            crate::app::blocked::request_refresh(paths);
            ui.ctx().request_repaint();
        }
        Some(Err(error)) => eprintln!("Could not change visibility: {error}"),
        None => {}
    }
}
