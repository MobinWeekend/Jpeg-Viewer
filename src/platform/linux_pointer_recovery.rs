//! Temporary workaround for egui's stuck-pointer state after native window operations on Linux desktops.
//!
//! Wayland and KDE X11 can take over pointer gestures without delivering a normal release event.
//! See https://github.com/emilk/egui/issues/7959.
//!
//! This module is intentionally isolated so it can be removed once the upstream
//! egui/winit integration reliably receives pointer-release events after the
//! compositor takes over a window move or resize.

use std::sync::atomic::{AtomicBool, Ordering};

use eframe::egui;
use raw_window_handle::RawDisplayHandle;

static RUNNING_ON_WAYLAND: AtomicBool = AtomicBool::new(false);
static RUNNING_ON_KDE_X11: AtomicBool = AtomicBool::new(false);

/// Record the actual display backend selected for the native window.
///
/// Using the raw display handle is more reliable than checking environment
/// variables: a Wayland desktop can still run the application through XWayland.
pub fn initialize(display: Option<RawDisplayHandle>) {
    let is_wayland = matches!(display.as_ref(), Some(RawDisplayHandle::Wayland(_)));
    let is_x11 = matches!(
        display.as_ref(),
        Some(RawDisplayHandle::Xlib(_) | RawDisplayHandle::Xcb(_))
    );
    let is_kde = std::env::var("XDG_CURRENT_DESKTOP")
        .or_else(|_| std::env::var("XDG_SESSION_DESKTOP"))
        .unwrap_or_default()
        .to_ascii_lowercase()
        .split([':', ';', ','])
        .any(|desktop| desktop.trim().contains("kde") || desktop.trim().contains("plasma"))
        || std::env::var_os("KDE_FULL_SESSION").is_some();

    RUNNING_ON_WAYLAND.store(is_wayland, Ordering::Relaxed);
    RUNNING_ON_KDE_X11.store(is_x11 && is_kde, Ordering::Relaxed);
}

/// Return whether the application is using a native Wayland display backend.
///
/// This is based on the actual display handle, not environment variables, so
/// XWayland sessions are correctly treated as X11 for window-position support.
pub fn is_running_on_wayland() -> bool {
    RUNNING_ON_WAYLAND.load(Ordering::Relaxed)
}

/// Whether native window-manager pointer takeover can leave egui with stale
/// button/drag state. Keep the workaround scoped to Wayland and KDE's X11
/// session; other X11 desktops retain their existing pointer behavior.
pub fn needs_pointer_recovery() -> bool {
    RUNNING_ON_WAYLAND.load(Ordering::Relaxed)
        || RUNNING_ON_KDE_X11.load(Ordering::Relaxed)
}

/// Release egui's stale pointer/drag state after handing a move or resize to
/// the native window manager. KDE X11 can also take over the gesture without
/// egui receiving a normal release event, so it uses the same recovery as
/// Wayland. Other X11 window managers are intentionally unaffected.
pub fn after_native_window_operation(ctx: &egui::Context) {
    if !needs_pointer_recovery() {
        return;
    }

    ctx.input_mut(|input| input.pointer = egui::PointerState::default());
    ctx.stop_dragging();
}
