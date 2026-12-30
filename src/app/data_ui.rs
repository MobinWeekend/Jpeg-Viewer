//! Data location, backup and restore controls, and the startup prompt shown
//! when data is in both folders or not where this build keeps it.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock};

use crate::app::types::ViewerApp;
use crate::app::ui::AppButton;
use crate::settings::location::{self, Issue, Job, Place};

/// The last error or backup result.
static MESSAGE: Mutex<Option<String>> = Mutex::new(None);
/// The result of the background startup check.
static FOUND: OnceLock<Option<Issue>> = OnceLock::new();
static SHOW: AtomicBool = AtomicBool::new(true);

fn set_message(message: Option<String>) {
    *MESSAGE
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner) = message;
}

fn message() -> Option<String> {
    MESSAGE
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .clone()
        .or_else(location::last_job_message)
}

fn start(app: &mut ViewerApp, job: Job) {
    // Keep pending setting changes before the data is touched.
    let result = app
        .settings_manager
        .save_if_dirty()
        .and_then(|()| location::request(job));
    set_message(result.err());
}

/// Shows the scheduled job, if any, with restart and cancel buttons.
fn render_pending(ui: &mut egui::Ui) -> bool {
    let Some(job) = location::pending_job() else {
        return false;
    };
    ui.label(match job {
        Job::Restore(_) => "The backup will be restored when JPEG Viewer closes.",
        _ => "Your data will be changed when JPEG Viewer closes.",
    });
    ui.horizontal_wrapped(|ui| {
        if ui.add(AppButton::new("Restart now")).clicked() {
            location::request_restart();
            ui.ctx()
                .send_viewport_cmd_to(egui::ViewportId::ROOT, egui::ViewportCommand::Close);
        }
        if ui.add(AppButton::new("Cancel")).clicked() {
            location::cancel_job();
        }
    });
    true
}

/// The choices for data found in both folders.
fn render_both(app: &mut ViewerApp, ui: &mut egui::Ui) {
    let home = location::preferred();
    ui.label("Settings and data exist in both your user folder and the program folder.");
    ui.horizontal_wrapped(|ui| {
        for (job, label) in [
            (Job::Keep(Place::User), "Keep user folder data"),
            (Job::Keep(Place::Beside), "Keep program folder data"),
            (Job::Merge(home), "Merge both"),
        ] {
            if ui.add(AppButton::new(label)).clicked() {
                start(app, job);
            }
        }
    });
    ui.weak(format!(
        "Merging puts the result in {}, keeping the newer copy of each file and \
         the favorites and recent files of both. A safety backup is saved to your \
         documents first.",
        home.label()
    ));
}

pub(crate) fn render_section(app: &mut ViewerApp, ui: &mut egui::Ui) {
    let active = location::active();
    ui.label(egui::RichText::new("Data location").strong());
    ui.label(format!("Settings and data are kept in {}.", active.label()));
    if !render_pending(ui) {
        if FOUND.get() == Some(&Some(Issue::Both)) {
            render_both(app, ui);
        } else {
            ui.horizontal_wrapped(|ui| {
                for (place, label) in [
                    (Place::User, "Move to my user folder"),
                    (Place::Beside, "Move beside the program"),
                ] {
                    if ui
                        .add(AppButton::new(label).enabled(place != active))
                        .clicked()
                    {
                        start(app, Job::Move(place));
                    }
                }
            });
        }
        ui.add_space(6.0);
        ui.label(egui::RichText::new("Backup").strong());
        ui.horizontal_wrapped(|ui| {
            if ui.add(AppButton::new("Back up all data…")).clicked()
                && let Some(path) = rfd::FileDialog::new()
                    .add_filter("ZIP", &["zip"])
                    .set_file_name("JPEG Viewer backup.zip")
                    .save_file()
            {
                let saved = app.settings_manager.save_if_dirty();
                set_message(Some("Backing up…".to_owned()));
                let ctx = ui.ctx().clone();
                std::thread::spawn(move || {
                    let result =
                        saved.and_then(|()| crate::settings::backup::create_current(&path));
                    set_message(Some(match result {
                        Ok(()) => format!("Backup saved to {}", path.display()),
                        Err(error) => error,
                    }));
                    ctx.request_repaint();
                });
            }
            if ui.add(AppButton::new("Restore from backup…")).clicked()
                && let Some(path) = rfd::FileDialog::new()
                    .add_filter("ZIP", &["zip"])
                    .pick_file()
            {
                start(app, Job::Restore(path));
            }
        });
        ui.weak("Restoring replaces your current data, after saving a safety backup.");
    }
    if let Some(message) = message() {
        ui.label(message);
    }
}

/// Checks in the background once, then asks what to do if something is off.
pub(crate) fn render_prompt(app: &mut ViewerApp, ctx: &egui::Context) {
    static STARTED: AtomicBool = AtomicBool::new(false);
    if !STARTED.swap(true, Ordering::Relaxed) {
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let _ = FOUND.set(location::check());
            ctx.request_repaint();
        });
    }
    let Some(found) = FOUND.get() else {
        return;
    };
    // A message from the job before the restart is worth showing too.
    let report = location::last_job_message();
    if !SHOW.load(Ordering::Relaxed) || (found.is_none() && report.is_none()) {
        return;
    }
    let mut close = false;
    egui::Window::new("Your settings and data")
        .collapsible(false)
        .resizable(false)
        .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
        .show(ctx, |ui| {
            ui.set_max_width(420.0);
            if !render_pending(ui) {
                match *found {
                    Some(Issue::Both) => render_both(app, ui),
                    Some(Issue::Misplaced(place)) => {
                        let home = location::preferred();
                        ui.label(format!(
                            "Your data is in {}, but this version normally keeps it in {}.",
                            place.label(),
                            home.label()
                        ));
                        ui.horizontal_wrapped(|ui| {
                            if ui.add(AppButton::new("Move it")).clicked() {
                                start(app, Job::Move(home));
                            }
                            if ui.add(AppButton::new("Keep it there")).clicked() {
                                location::confirm(place);
                                close = true;
                            }
                        });
                    }
                    None => {}
                }
            }
            if let Some(message) = message() {
                ui.label(message);
            }
            if ui.add(AppButton::new("Not now")).clicked() {
                close = true;
            }
        });
    if close {
        SHOW.store(false, Ordering::Relaxed);
    }
}
