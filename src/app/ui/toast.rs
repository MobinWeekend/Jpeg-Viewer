//! Short-lived notifications shown over the main window.
use crate::app::types::ViewerApp;
use eframe::egui;
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

const LIFETIME: Duration = Duration::from_millis(3_500);
const MAX_VISIBLE: usize = 4;

struct Toast {
    message: String,
    is_error: bool,
    expires: Instant,
}

// Global so that background threads can report their results too.
static TOASTS: Mutex<Vec<Toast>> = Mutex::new(Vec::new());
static CONTEXT: OnceLock<egui::Context> = OnceLock::new();

/// Queue a notification. Repeating a visible message restarts its timer.
pub(crate) fn notify(message: impl Into<String>) {
    let message = message.into();
    let lower = message.to_lowercase();
    let is_error = ["could not", "failed", "cannot", "error"]
        .iter()
        .any(|word| lower.contains(word));
    if let Ok(mut toasts) = TOASTS.lock() {
        toasts.retain(|toast| toast.message != message);
        toasts.push(Toast {
            message,
            is_error,
            expires: Instant::now() + LIFETIME,
        });
        if toasts.len() > MAX_VISIBLE {
            toasts.remove(0);
        }
    }
    if let Some(ctx) = CONTEXT.get() {
        ctx.request_repaint();
    }
}

/// Collect the app's status message and draw the active notifications.
pub(crate) fn show_toasts(app: &mut ViewerApp, ctx: &egui::Context) {
    CONTEXT.get_or_init(|| ctx.clone());
    if let Some(status) = app.queue_status.take() {
        notify(status);
    }

    let Ok(mut toasts) = TOASTS.lock() else {
        return;
    };
    let now = Instant::now();
    toasts.retain(|toast| toast.expires > now);
    let Some(next_expiry) = toasts.iter().map(|toast| toast.expires).min() else {
        return;
    };

    egui::Area::new(egui::Id::unique("toast_notifications"))
        .order(egui::Order::Tooltip)
        .anchor(egui::Align2::CENTER_BOTTOM, egui::vec2(0.0, -96.0))
        .interactable(false)
        .show(ctx, |ui| {
            ui.vertical_centered(|ui| {
                for toast in toasts.iter() {
                    let color = if toast.is_error {
                        ui.visuals().error_fg_color
                    } else {
                        ui.visuals().strong_text_color()
                    };
                    egui::Frame::popup(ui.style())
                        .inner_margin(egui::Margin::symmetric(14, 9))
                        .show(ui, |ui| {
                            ui.set_max_width(420.0);
                            ui.add(
                                egui::Label::new(
                                    egui::RichText::new(&toast.message).color(color),
                                )
                                .wrap()
                                .selectable(false),
                            );
                        });
                    ui.add_space(6.0);
                }
            });
        });
    ctx.request_repaint_after(next_expiry - now);
}
