//! Toolbar popover with temporary visibility switches.
use crate::imaging::visibility;
use crate::app::types::ViewerApp;
use crate::input::shortcuts::KeyBinding;
use eframe::egui;
use std::sync::atomic::{AtomicBool, Ordering};

static WINDOW_OPEN: AtomicBool = AtomicBool::new(false);
/// Set by the menu, which has no access to the app; handled on the next frame.
static SETTINGS_REQUESTED: AtomicBool = AtomicBool::new(false);

/// Reads text such as "Ctrl+Shift+H". A modifier or a function key is required,
/// so that typing a letter cannot open the window.
pub(crate) fn parse_shortcut(text: &str) -> Option<KeyBinding> {
    let (mut ctrl, mut shift, mut alt, mut key) = (false, false, false, None);
    for part in text.split('+').map(str::trim) {
        match part.to_ascii_lowercase().as_str() {
            "ctrl" => ctrl = true,
            "shift" => shift = true,
            "alt" => alt = true,
            _ if key.is_none() => key = Some(egui::Key::from_name(&part.to_ascii_uppercase())?),
            _ => return None,
        }
    }
    let key = key?;
    let function_key = key.name().len() > 1 && key.name().starts_with('F');
    (ctrl || alt || function_key).then_some(KeyBinding {
        key,
        ctrl: Some(ctrl),
        shift: Some(shift),
        alt: Some(alt),
    })
}

impl ViewerApp {
    /// Runs every frame, whatever has focus or is open, so a change made
    /// anywhere reaches every view.
    pub(crate) fn process_visibility(&mut self, ctx: &egui::Context) {
        if let Some(targets) = crate::app::blocked::take_refresh() {
            self.drop_hidden_entries(&targets);
            self.apply_visibility_change();
        }
        self.apply_relisted_tabs(ctx);
        if SETTINGS_REQUESTED.swap(false, Ordering::Relaxed) {
            crate::app::settings_menu::open_visibility_page(self, ctx);
        }
        // A refused file that is now allowed opens by itself.
        if let Some(path) = crate::app::blocked::current()
            && self.current_image_path.is_none()
            && visibility::is_path_visible(&path)
        {
            self.load_image(path, self.sort_method);
        }
    }

    pub(crate) fn visibility_window(&mut self, ctx: &egui::Context) {
        if !ctx.egui_wants_keyboard_input()
            && parse_shortcut(&visibility::shortcut())
                .is_some_and(|binding| ctx.input(|input| binding.matches(input)))
        {
            WINDOW_OPEN.fetch_xor(true, Ordering::Relaxed);
        }
        let mut open = WINDOW_OPEN.load(Ordering::Relaxed);
        if !open {
            return;
        }
        let mut changed = false;
        egui::Window::new("Visibility")
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .show(ctx, |ui| changed = contents(ui));
        WINDOW_OPEN.store(open, Ordering::Relaxed);
        if changed {
            self.apply_visibility_change();
            ctx.request_repaint();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::parse_shortcut;

    #[test]
    fn shortcuts_need_a_modifier_or_function_key() {
        assert!(parse_shortcut("Ctrl+Shift+H").is_some());
        assert!(parse_shortcut("F9").is_some());
        assert!(parse_shortcut("H").is_none());
        assert!(parse_shortcut("Ctrl+Nope").is_none());
    }
}

/// Returns true when a switch changed and the folder should be reloaded.
pub(super) fn show(ui: &mut egui::Ui) -> bool {
    let problem = visibility::problem();
    let label = if problem.is_some() { "Visibility ⚠" } else { "Visibility" };
    let mut changed = false;
    // Stays open while boxes are ticked; the action buttons close it themselves.
    let config = egui::containers::menu::MenuConfig::new()
        .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside);
    egui::containers::menu::MenuButton::new(label)
        .config(config)
        .ui(ui, |ui| changed = contents(ui));
    changed
}

/// The switches shared by the toolbar menu and the shortcut window.
fn contents(ui: &mut egui::Ui) -> bool {
    let mut changed = false;
    {
        if let Some(problem) = &visibility::problem() {
            ui.set_max_width(320.0);
            ui.colored_label(
                ui.visuals().warn_fg_color,
                format!(
                    "visibility.json could not be loaded: {problem}\n\
                     Using the last valid rules (none if this happened at startup)."
                ),
            );
            ui.separator();
        }
        let mut session = visibility::session();
        let (list, headers) = visibility::header_states();
        changed |= ui.checkbox(&mut session.show_all, "Show all hidden items").changed();
        ui.separator();
        ui.add_enabled_ui(!session.show_all, |ui| {
            changed |= ui.checkbox(&mut session.show_os, "Show OS-hidden items").changed();
            changed |= ui
                .checkbox(&mut session.show_markers, "Show marker-file exclusions")
                .changed();
            let mut show_tags = !list;
            if ui.checkbox(&mut show_tags, "Show all exclusion tags").changed() {
                session.list = Some(!show_tags);
                changed = true;
            }
            ui.add_enabled_ui(!show_tags, |ui| {
                for (id, name, color, hiding) in headers {
                    let mut show = !hiding;
                    let color = egui::Color32::from_hex(&color).unwrap_or(egui::Color32::GRAY);
                    ui.horizontal(|ui| {
                        ui.colored_label(color, "●");
                        if ui.checkbox(&mut show, format!("Show {name}")).changed() {
                            session.headers.insert(id, !show);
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
        let rules = visibility::hidden_rules();
        if !rules.is_empty() {
            ui.separator();
            ui.label("Hidden files and folders");
            egui::ScrollArea::vertical().max_height(220.0).show(ui, |ui| {
                for rule in &rules {
                    ui.horizontal(|ui| {
                        if ui.button("Unhide").clicked() {
                            match visibility::unhide(rule) {
                                Ok(()) => changed = true,
                                Err(error) => eprintln!("Could not unhide: {error}"),
                            }
                            ui.close();
                        }
                        let name = std::path::Path::new(&rule.path)
                            .file_name()
                            .map_or(rule.path.clone(), |n| n.to_string_lossy().into_owned());
                        ui.label(format!("{name} ({})", rule.header))
                            .on_hover_text(&rule.path);
                    });
                }
            });
        }
        ui.separator();
        if ui.button("Manage visibility…").clicked() {
            SETTINGS_REQUESTED.store(true, Ordering::Relaxed);
            ui.ctx().request_repaint();
            ui.close();
        }
        if changed {
            visibility::set_session(session);
        }
    }
    changed
}
