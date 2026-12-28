//! Toolbar popover with temporary visibility switches.
use crate::app::types::ViewerApp;
use crate::imaging::visibility;
use crate::input::shortcuts::{InputBindings, KeyBinding, ViewerCommand};
use eframe::egui;
use std::sync::atomic::{AtomicBool, Ordering};

static WINDOW_OPEN: AtomicBool = AtomicBool::new(false);
/// Frames left in which to centre the window. The first is egui's sizing pass,
/// so the position has to be applied again once the size is known.
static CENTER_FRAMES: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);
/// Set by the menu, which has no access to the app; handled on the next frame.
static SETTINGS_REQUESTED: AtomicBool = AtomicBool::new(false);
static LAST_COMPLETED_TAG_GENERATION: std::sync::atomic::AtomicU64 =
    std::sync::atomic::AtomicU64::new(0);

/// A persistent warning for Home and the main Viewer when the saved visibility
/// file cannot be read. The toolbar also has its compact warning indicator.
pub(crate) fn render_problem_banner(ui: &mut egui::Ui) {
    let Some(problem) = visibility::problem() else {
        return;
    };
    egui::Frame::group(ui.style())
        .stroke(egui::Stroke::new(1.0, ui.visuals().warn_fg_color))
        .show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.label(egui::RichText::new("Visibility rules could not be loaded").strong());
                if ui.small_button("Manage visibility…").clicked() {
                    SETTINGS_REQUESTED.store(true, Ordering::Relaxed);
                    ui.ctx().request_repaint();
                }
            });
            ui.label(format!(
                "{problem}. Image loading is paused until you continue with the last known-good rules or reset the damaged file from the recovery prompt."
            ));
        });
    ui.add_space(6.0);
}

/// Small Home status indicator showing the color-coded exclusion headers
/// currently contributing to visibility filtering.
pub(crate) fn render_home_indicators(ctx: &egui::Context) {
    let indicators = visibility::home_indicators();
    if !visibility::engine_enabled() || !visibility::home_indicator_enabled() {
        return;
    }
    egui::Area::new(egui::Id::unique("jpeg_viewer_home_visibility_status"))
        .order(egui::Order::Foreground)
        .anchor(egui::Align2::RIGHT_BOTTOM, egui::vec2(-16.0, -14.0))
        .interactable(true)
        .show(ctx, |ui| {
            ui.horizontal(|ui| {
                for indicator in &indicators {
                    let color =
                        egui::Color32::from_hex(&indicator.color).unwrap_or(egui::Color32::GRAY);
                    let (rect, response) =
                        ui.allocate_exact_size(egui::vec2(12.0, 12.0), egui::Sense::hover());
                    if indicator.hollow {
                        ui.painter().circle_stroke(
                            rect.center(),
                            4.5,
                            egui::Stroke::new(1.5, color),
                        );
                    } else {
                        ui.painter().circle_filled(rect.center(), 5.0, color);
                    }
                    response.on_hover_text(format!("{}: {}", indicator.name, indicator.state));
                }
            });
        });
}

/// Reads text such as "Ctrl+Shift+H". A modifier or a function key is required,
/// so that typing a letter cannot open the window.
pub(crate) fn parse_shortcut(text: &str) -> Option<KeyBinding> {
    let (mut ctrl, mut shift, mut alt, mut key) = (false, false, false, None);
    for part in text.split('+').map(str::trim) {
        match part.to_ascii_lowercase().as_str() {
            "ctrl" => ctrl = true,
            "shift" => shift = true,
            "alt" => alt = true,
            _ if key.is_none() => {
                key = Some(
                    egui::Key::from_name(part)
                        .or_else(|| egui::Key::from_name(&part.to_ascii_uppercase()))?,
                )
            }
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

/// Returns a reason when a visibility shortcut overlaps an existing application
/// shortcut. Desktop-environment shortcuts cannot be enumerated portably, so the
/// Settings UI also asks users to check those separately.
pub(crate) fn shortcut_conflict(
    candidate: &KeyBinding,
    bindings: &InputBindings,
) -> Option<String> {
    for (command, alternatives) in &bindings.keyboard {
        if alternatives
            .iter()
            .any(|existing| bindings_overlap(candidate, existing))
        {
            return Some(format!(
                "This conflicts with the application shortcut for {}.",
                command_label(*command)
            ));
        }
    }

    hardcoded_shortcut_conflict(candidate)
        .map(|name| format!("This conflicts with the application's {name} shortcut."))
}

fn bindings_overlap(left: &KeyBinding, right: &KeyBinding) -> bool {
    left.key == right.key
        && modifiers_overlap(left.ctrl, right.ctrl)
        && modifiers_overlap(left.shift, right.shift)
        && modifiers_overlap(left.alt, right.alt)
}

fn modifiers_overlap(left: Option<bool>, right: Option<bool>) -> bool {
    !matches!((left, right), (Some(left), Some(right)) if left != right)
}

fn command_label(command: ViewerCommand) -> &'static str {
    match command {
        ViewerCommand::NextImage => "Next image",
        ViewerCommand::PreviousImage => "Previous image",
        ViewerCommand::ZoomIn => "Zoom in",
        ViewerCommand::ZoomOut => "Zoom out",
        ViewerCommand::ResetZoom => "Reset zoom",
        ViewerCommand::MakeFit => "Fit image",
        ViewerCommand::WrapWindowToImage => "Wrap window to image",
        ViewerCommand::OpenFile => "Open file",
        ViewerCommand::Print => "Print",
        ViewerCommand::OpenFolder => "Open folder",
        ViewerCommand::OpenFolderTree => "Open folder recursively",
        ViewerCommand::ToggleFullscreen => "Toggle fullscreen",
        ViewerCommand::JumpToFirst => "Jump to first image",
        ViewerCommand::JumpToLast => "Jump to last image",
        ViewerCommand::ToggleGifPlay => "Play or pause animation",
        ViewerCommand::GifSpeedHalf => "Slow animation",
        ViewerCommand::GifSpeedUp => "Speed up animation",
        ViewerCommand::GifSpeedReset => "Reset animation speed",
        ViewerCommand::Settings => "Open Settings",
        ViewerCommand::HelpWindow => "Open Help",
        ViewerCommand::CopyPath => "Copy path",
        ViewerCommand::CopyImage => "Copy image",
        ViewerCommand::ToggleSlideshow => "Toggle slideshow",
        ViewerCommand::SlideshowSpeedUp => "Increase slideshow speed",
        ViewerCommand::SlideshowSpeedDown => "Decrease slideshow speed",
        ViewerCommand::ShowFileSidebar => "Toggle file sidebar",
        ViewerCommand::ToggleCompact => "Toggle compact mode",
    }
}

fn hardcoded_shortcut_conflict(candidate: &KeyBinding) -> Option<&'static str> {
    let any_modifiers = |key| KeyBinding {
        key,
        ctrl: None,
        shift: None,
        alt: None,
    };
    let ctrl_any = |key| KeyBinding {
        key,
        ctrl: Some(true),
        shift: None,
        alt: None,
    };
    let ctrl_shift_any = |key| KeyBinding {
        key,
        ctrl: Some(true),
        shift: Some(true),
        alt: None,
    };
    let ctrl_no_alt_any_shift = |key| KeyBinding {
        key,
        ctrl: Some(true),
        shift: None,
        alt: Some(false),
    };

    let reserved = vec![
        (any_modifiers(egui::Key::Escape), "Escape handling"),
        (any_modifiers(egui::Key::F2), "Rename"),
        (any_modifiers(egui::Key::Delete), "Delete handling"),
        (KeyBinding::ctrl(egui::Key::F), "Search"),
        (ctrl_any(egui::Key::A), "Masonry select all"),
        (ctrl_any(egui::Key::I), "Masonry invert selection"),
        (ctrl_no_alt_any_shift(egui::Key::Z), "Edit undo/redo"),
        (ctrl_any(egui::Key::PageUp), "Workspace tab navigation"),
        (ctrl_any(egui::Key::PageDown), "Workspace tab navigation"),
        (
            ctrl_shift_any(egui::Key::ArrowLeft),
            "Workspace tab reordering",
        ),
        (
            ctrl_shift_any(egui::Key::ArrowRight),
            "Workspace tab reordering",
        ),
    ];
    #[cfg(debug_assertions)]
    let reserved = {
        let mut reserved = reserved;
        reserved.push((any_modifiers(egui::Key::F12), "Debug window"));
        reserved
    };

    reserved
        .into_iter()
        .find(|(existing, _)| bindings_overlap(candidate, existing))
        .map(|(_, label)| label)
}

impl ViewerApp {
    /// Runs every frame, whatever has focus or is open, so a change made
    /// anywhere reaches every view.
    pub(crate) fn process_visibility(&mut self, ctx: &egui::Context) {
        // Metadata rules may have caused background tag reads from any view.
        // Once the index queue drains, rebuild source-filtered folder lists and
        // Home previews so late metadata matches are applied by the same loader
        // path as every other visibility rule.
        let completed_tags = super::tag_index::completed_generation();
        let previous_tags = LAST_COMPLETED_TAG_GENERATION.swap(completed_tags, Ordering::Relaxed);
        if completed_tags != previous_tags && visibility::needs_tag_index() {
            self.apply_visibility_change();
            ctx.request_repaint();
        }
        if let Some(targets) = crate::app::blocked::take_refresh() {
            self.drop_hidden_entries(&targets);
            self.apply_visibility_change();
        }
        self.apply_relisted_tabs(ctx);
        if self.visibility_shortcut_pressed(ctx, visibility::Shortcut::HideAll) {
            match visibility::hide_all_headers() {
                Ok(()) => {
                    self.apply_visibility_change();
                    ctx.request_repaint();
                }
                Err(error) => eprintln!("Could not hide everything: {error}"),
            }
        }
        if self.visibility_shortcut_pressed(ctx, visibility::Shortcut::ShowAll) {
            visibility::toggle_show_all_headers();
            self.apply_visibility_change();
            ctx.request_repaint();
        }
        if SETTINGS_REQUESTED.swap(false, Ordering::Relaxed) {
            crate::app::settings_menu::open_visibility_page(self, ctx);
        }
        // A refused file that is now allowed opens by itself.
        if let Some(path) = crate::app::blocked::current()
            && self.current_image_path.is_none()
            && visibility::is_path_visible(&path)
        {
            if crate::imaging::helpers::is_supported_archive(&path) {
                self.open_path(path);
            } else {
                self.load_image(path, self.sort_method);
            }
        }
    }

    fn visibility_shortcut_pressed(
        &self,
        ctx: &egui::Context,
        action: visibility::Shortcut,
    ) -> bool {
        visibility::engine_enabled()
            && !ctx.egui_wants_keyboard_input()
            && parse_shortcut(&visibility::shortcut(action)).is_some_and(|binding| {
                shortcut_conflict(&binding, &self.input_bindings).is_none()
                    && ctx.input(|input| binding.matches(input))
            })
    }

    pub(crate) fn visibility_window(&mut self, ctx: &egui::Context) {
        // Do not open or cover modal workflows. The quick-controls window remains
        // logically open and is shown again after the dialog is dismissed.
        let modal_dialog_open = self.dialog_open
            || self.confirm_pending_edit_change
            || self.confirm_overwrite_path.is_some()
            || self.confirm_discard_edits
            || self.rename_dialog.is_some()
            || self.sidebar_number_edit.is_some()
            || self.workspace.batch_convert_dialog.is_some()
            || self.workspace.batch_rename_dialog.is_some();
        if modal_dialog_open {
            return;
        }

        if !visibility::engine_enabled() {
            WINDOW_OPEN.store(false, Ordering::Relaxed);
            return;
        }
        if self.visibility_shortcut_pressed(ctx, visibility::Shortcut::QuickControls) {
            if !WINDOW_OPEN.fetch_xor(true, Ordering::Relaxed) {
                CENTER_FRAMES.store(2, Ordering::Relaxed);
            }
        }
        let mut open = WINDOW_OPEN.load(Ordering::Relaxed);
        if !open {
            return;
        }
        let mut changed = false;
        let surface = crate::app::ui::main_window_surface_rect(ctx);
        let mut window = egui::Window::new("Visibility")
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .pivot(egui::Align2::CENTER_CENTER)
            .default_pos(surface.center())
            .constrain_to(surface);
        let centering = CENTER_FRAMES.load(Ordering::Relaxed);
        if centering > 0 {
            // Every opening starts in the middle; it can be dragged afterwards.
            window = window.current_pos(surface.center());
            CENTER_FRAMES.store(centering - 1, Ordering::Relaxed);
            ctx.request_repaint();
        }
        window.show(ctx, |ui| {
            let folders = match self.workspace.active_tab() {
                Some(tab) => tab_folders(tab),
                None => self
                    .current_directory
                    .iter()
                    .map(|d| (d.clone(), false))
                    .collect(),
            };
            changed = contents(ui, &folders);
        });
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
    use crate::input::shortcuts::KeyBinding;
    use eframe::egui;

    #[test]
    fn shortcuts_need_a_modifier_or_function_key() {
        assert!(parse_shortcut("Ctrl+Shift+H").is_some());
        assert!(parse_shortcut("F9").is_some());
        assert!(parse_shortcut("H").is_none());
        assert!(parse_shortcut("Ctrl+Nope").is_none());
    }

    #[test]
    fn default_visibility_shortcut_does_not_conflict_with_application_bindings() {
        let binding = parse_shortcut("Ctrl+Shift+H").unwrap();
        assert_eq!(
            super::shortcut_conflict(&binding, &Default::default()),
            None
        );
    }

    #[test]
    fn visibility_shortcut_conflicts_with_existing_copy_binding() {
        let binding = parse_shortcut("Ctrl+Shift+C").unwrap();
        let conflict = super::shortcut_conflict(&binding, &Default::default());
        assert!(conflict.is_some_and(|message| message.contains("Copy path")));
    }

    #[test]
    fn visibility_shortcut_conflicts_with_hardcoded_masonry_bindings() {
        let select_all = parse_shortcut("Ctrl+Shift+A").unwrap();
        assert!(
            super::shortcut_conflict(&select_all, &Default::default())
                .is_some_and(|message| message.contains("select all"))
        );

        let escape = parse_shortcut("Ctrl+Escape").unwrap();
        assert!(
            super::shortcut_conflict(&escape, &Default::default())
                .is_some_and(|message| message.contains("Escape"))
        );
    }

    #[test]
    fn shortcuts_with_distinct_modifier_states_do_not_conflict() {
        let candidate = parse_shortcut("Ctrl+Shift+H").unwrap();
        let existing = KeyBinding::ctrl(egui::Key::H);
        assert!(!super::bindings_overlap(&candidate, &existing));
    }

    #[test]
    fn hardcoded_rename_and_escape_shortcuts_are_reserved() {
        for shortcut in ["Ctrl+F2", "Alt+Escape", "Ctrl+Delete"] {
            let binding = parse_shortcut(shortcut).unwrap();
            assert!(super::shortcut_conflict(&binding, &Default::default()).is_some());
        }
    }

    #[test]
    fn masonry_search_shortcut_is_reserved_without_overblocking_shifted_variant() {
        let search = parse_shortcut("Ctrl+F").unwrap();
        assert!(
            super::shortcut_conflict(&search, &Default::default())
                .is_some_and(|message| message.contains("Search"))
        );

        let shifted = parse_shortcut("Ctrl+Shift+F").unwrap();
        assert_eq!(
            super::shortcut_conflict(&shifted, &Default::default()),
            None
        );
    }

    #[test]
    fn workspace_tab_shortcuts_are_reserved() {
        for shortcut in ["Ctrl+PageUp", "Ctrl+Shift+PageDown", "Ctrl+Shift+ArrowLeft"] {
            let binding = parse_shortcut(shortcut).unwrap();
            assert!(super::shortcut_conflict(&binding, &Default::default()).is_some());
        }
    }

    #[cfg(debug_assertions)]
    #[test]
    fn debug_build_shortcut_is_reserved() {
        let binding = parse_shortcut("Shift+F12").unwrap();
        assert!(
            super::shortcut_conflict(&binding, &Default::default())
                .is_some_and(|message| message.contains("Debug window"))
        );
    }
}

/// Returns true when a switch changed and the folder should be reloaded.
pub(super) fn show(ui: &mut egui::Ui, tab: &super::WorkspaceTab) -> bool {
    if !visibility::engine_enabled() {
        return false;
    }
    let problem = visibility::problem();
    let text = if problem.is_some() {
        "Visibility ⚠"
    } else {
        "Visibility"
    };
    let label = (
        crate::app::ui::icon_atom(crate::app::ui::SvgIcon::Eye),
        text,
    );
    let mut changed = false;
    // Stays open while switches are changed; the action buttons close it themselves.
    let config = egui::containers::menu::MenuConfig::new()
        .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside);
    egui::containers::menu::MenuButton::new(label)
        .config(config)
        .ui(ui, |ui| changed = contents(ui, &tab_folders(tab)));
    changed
}

/// The switches shared by the toolbar menu and the shortcut window.
/// The folders a tab shows, and whether their subfolders are included.
fn tab_folders(tab: &super::WorkspaceTab) -> Vec<(std::path::PathBuf, bool)> {
    let recursive = tab.masonry_source_recursive || (tab.folder_masonry && tab.recursive);
    let mut folders: Vec<_> = tab
        .masonry_source_directories
        .iter()
        .map(|d| (d.clone(), recursive))
        .collect();
    if folders.is_empty() {
        folders = tab
            .entries
            .iter()
            .filter_map(|e| e.visibility_path().parent())
            .collect::<std::collections::BTreeSet<_>>()
            .into_iter()
            .map(|d| (d.to_path_buf(), false))
            .collect();
    }
    folders
}

fn contents(ui: &mut egui::Ui, folders: &[(std::path::PathBuf, bool)]) -> bool {
    let mut changed = false;
    {
        if let Some(problem) = &visibility::problem() {
            ui.set_max_width(320.0);
            ui.colored_label(
                ui.visuals().warn_fg_color,
                format!(
                    "visibility.json could not be loaded: {problem}\n\
                     Image loading is paused until the damaged settings file is resolved."
                ),
            );
            ui.separator();
        }
        let mut session = visibility::session();
        let (list, headers) = visibility::header_states();
        changed |= crate::ui_theme::switch(ui, &mut session.show_all, "Show all hidden items");
        ui.separator();
        ui.add_enabled_ui(!session.show_all, |ui| {
            changed |= crate::ui_theme::switch(ui, &mut session.show_os, "Show OS-hidden items");
            changed |= crate::ui_theme::switch(
                ui,
                &mut session.show_markers,
                "Show marker-file exclusions",
            );
            let mut show_tags = !list;
            if crate::ui_theme::switch(ui, &mut show_tags, "Show all exclusion headers") {
                session.list = Some(!show_tags);
                changed = true;
            }
            ui.add_enabled_ui(!show_tags, |ui| {
                for (id, name, color, hiding) in headers {
                    let mut show = !hiding;
                    let color = egui::Color32::from_hex(&color).unwrap_or(egui::Color32::GRAY);
                    ui.horizontal(|ui| {
                        ui.colored_label(color, "●");
                        if crate::ui_theme::switch(ui, &mut show, format!("Show {name}")) {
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
        let mut rules = visibility::hidden_rules();
        rules.retain(|rule| {
            let path = std::path::Path::new(&rule.path);
            folders.iter().any(|(folder, recursive)| {
                path.parent() == Some(folder.as_path())
                    || (rule.list == "folders" && folder.starts_with(path))
                    || (*recursive && path.starts_with(folder))
            })
        });
        if !rules.is_empty() {
            ui.separator();
            ui.label("Hidden in this folder");
            egui::ScrollArea::vertical()
                .max_height(220.0)
                .show(ui, |ui| {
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
            visibility::set_session_and_remember(session);
        }
    }
    changed
}
