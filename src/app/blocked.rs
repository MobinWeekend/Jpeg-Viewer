//! The single gate for opening a hidden file directly, and the page shown instead.

use crate::app::types::ViewerApp;
use crate::imaging::entry::ImageEntry;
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
    if visibility::opens_directly(path) {
        // Keeps the file in the list when the viewer is rebuilt around it.
        gate.allowed_once = Some(path.to_path_buf());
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
    gate()
        .refresh
        .get_or_insert_default()
        .extend_from_slice(targets);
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
    pub(crate) fn render_blocked_page(
        &mut self,
        ctx: &egui::Context,
        ui: &mut egui::Ui,
        path: &Path,
    ) {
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
    pub(crate) fn reindex_viewer(&mut self, ctx: &egui::Context) {
        // Queue playback is its own saved collection, not a folder listing.
        // Rebuild it from the persisted queue paths so newly hidden items are
        // skipped and newly revealed items can return without reopening Queue.
        if self.queue_mode {
            self.refresh_queue_playback(ctx);
            return;
        }
        let Some(directory) = self.current_directory.clone() else {
            return;
        };
        let Some(current) = self.current_image_path.clone() else {
            return;
        };
        let shown =
            |p: &Path| visibility::is_path_visible(p) || gate().allowed_once.as_deref() == Some(p);
        if !shown(&current) {
            // The current file was just hidden. Drop what is now hidden and go
            // to the next image of the same collection, without reloading it
            // from a folder.
            let kept = |entry: &ImageEntry| !matches!(entry, ImageEntry::File(p) if !shown(p));
            let before = self
                .image_entries
                .iter()
                .take(self.current_index)
                .filter(|entry| kept(entry))
                .count();
            let remaining: Vec<ImageEntry> = self
                .image_entries
                .iter()
                .filter(|entry| kept(entry))
                .cloned()
                .collect();
            if remaining.is_empty() {
                // Nothing left to show: the not-allowed page appears.
                self.load_image(current, self.sort_method);
                return;
            }
            let index = before % remaining.len();
            self.set_image_entries(remaining, index);
            self.sync_current_entry_after_collection_change(ctx);
            return;
        }
        // Queues and other collections are not a folder listing.
        if !crate::app::workspace::masonry::is_folder_listing(&self.image_entries, &directory) {
            return;
        }
        // List the folder again in the background. The image on screen, its
        // zoom and its position in the session are left as they are.
        let (sender, receiver) = std::sync::mpsc::channel();
        let sort = self.sort_method;
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let mut paths = crate::imaging::loader::load_directory_images(&directory, sort);
            if !paths.contains(&current) {
                paths.push(current.clone());
            }
            let _ = sender.send((paths, Some(current)));
            ctx.request_repaint();
        });
        self.indexing_receiver = Some(receiver);
    }
}
