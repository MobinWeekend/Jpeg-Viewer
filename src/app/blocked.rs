//! The single gate for opening a hidden file directly, and the page shown instead.

use crate::app::types::ViewerApp;
use crate::imaging::visibility::{self, Reason};
use eframe::egui;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

#[derive(Default)]
struct Gate {
    blocked: Option<PathBuf>,
    allowed_once: Option<PathBuf>,
    relist: bool,
    refresh: Option<Vec<PathBuf>>,
}

static GATE: Mutex<Gate> = Mutex::new(Gate {
    blocked: None,
    allowed_once: None,
    relist: false,
    refresh: None,
});

fn gate() -> std::sync::MutexGuard<'static, Gate> {
    GATE.lock().unwrap_or_else(|p| p.into_inner())
}

/// Returns false, and remembers the file for the page, when it must not load.
pub(crate) fn admit(path: &Path) -> bool {
    let mut gate = gate();
    gate.blocked = None;
    if gate.allowed_once.as_deref() == Some(path) {
        return true;
    }
    gate.allowed_once = None;
    if visibility::is_path_visible(path) {
        return true;
    }
    gate.blocked = Some(path.to_path_buf());
    false
}

pub(crate) fn clear() {
    gate().blocked = None;
}

pub(crate) fn current() -> Option<PathBuf> {
    gate().blocked.clone()
}

/// Asks for the viewer's list to be rebuilt the next time the viewer is drawn,
/// so another tab's entries are never overwritten.
/// `targets` are the items just changed by a right-click menu.
pub(crate) fn request_refresh(targets: &[PathBuf]) {
    gate().refresh.get_or_insert_default().extend_from_slice(targets);
}

pub(crate) fn take_refresh() -> Option<Vec<PathBuf>> {
    gate().refresh.take()
}

pub(crate) fn request_relist() {
    gate().relist = true;
}

pub(crate) fn take_relist() -> bool {
    std::mem::take(&mut gate().relist)
}

/// Turns off, for this session only, everything that hides `reasons`.
fn show_for_session(reasons: &[Reason]) {
    let mut session = visibility::session();
    for reason in reasons {
        match reason {
            Reason::OsHidden => session.show_os = true,
            Reason::HiddenFile | Reason::NoMedia => session.show_markers = true,
            Reason::List { header_id, .. } => {
                session.headers.insert(header_id.clone(), false);
            }
        }
    }
    visibility::set_session(session);
}

impl ViewerApp {
    pub(crate) fn render_blocked_page(&mut self, ctx: &egui::Context, ui: &mut egui::Ui, path: &Path) {
        let reasons = visibility::path_reasons(path);
        let mut tags = Vec::new();
        for reason in &reasons {
            let tag = match reason {
                Reason::List { header, .. } => header.clone(),
                Reason::OsHidden => "OS hidden".to_owned(),
                Reason::HiddenFile => ".hidden".to_owned(),
                Reason::NoMedia => ".nomedia".to_owned(),
            };
            if !tags.contains(&tag) {
                tags.push(tag);
            }
        }
        let tags = tags.join(", ");
        ui.vertical_centered(|ui| {
            ui.add_space(ui.available_height() / 3.0);
            ui.heading("This file is hidden");
            ui.label(format!("Hidden by: {tags}"));
            ui.add_space(12.0);
            if ui.button("Back to Home").clicked() {
                clear();
                self.workspace.home_page_visible = true;
            }
            ui.menu_button("More", |ui| {
                let once = ui.button("Show once").clicked();
                let session = ui.button(format!("Show {tags} for this session")).clicked();
                if once {
                    gate().allowed_once = Some(path.to_path_buf());
                }
                if session {
                    show_for_session(&reasons);
                    self.apply_visibility_change();
                }
                if once || session {
                    self.load_image(path.to_path_buf(), self.sort_method);
                    ui.close();
                }
            });
        });
        ctx.request_repaint_after(std::time::Duration::from_millis(250));
    }

    /// Lists the viewer's folder again so it holds exactly the files that are
    /// now allowed, in the current sort order.
    pub(crate) fn reindex_viewer(&mut self) {
        let Some(directory) = self.current_directory.clone() else { return };
        let Some(current) = self.current_image_path.clone() else { return };
        let shown = |p: &Path| {
            visibility::is_path_visible(p) || gate().allowed_once.as_deref() == Some(p)
        };
        if self.queue_mode {
            return;
        }
        if !shown(&current) {
            // The current file was just hidden: move on to the next one that
            // is not. With none left, the not-allowed page appears.
            let count = self.image_entries.len();
            let next = (1..count)
                .map(|step| &self.image_entries[(self.current_index + step) % count])
                .find_map(|entry| match entry {
                    crate::imaging::entry::ImageEntry::File(p) if shown(p) => Some(p.clone()),
                    _ => None,
                });
            self.load_image(next.unwrap_or(current), self.sort_method);
            return;
        }
        // Queues and other collections are not a folder listing.
        let is_folder_list = self.image_entries.iter().all(|entry| {
            matches!(entry, crate::imaging::entry::ImageEntry::File(p)
                if p.parent() == Some(directory.as_path()))
        });
        if is_folder_list {
            self.load_image(current, self.sort_method);
        }
    }
}
