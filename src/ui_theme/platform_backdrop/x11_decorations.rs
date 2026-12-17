//! X11 window-manager decoration hints for frame-only native chrome.
//!
//! Motif's `_MOTIF_WM_HINTS` lets the application request a resizeable border
//! without a native title bar. The application still paints its own title bar.

use std::sync::atomic::{AtomicU32, Ordering};

use x11rb::connection::Connection;
use x11rb::protocol::xproto::{ConnectionExt as XprotoConnectionExt, PropMode};
use x11rb::wrapper::ConnectionExt as WrapperConnectionExt;

static MAIN_WINDOW: AtomicU32 = AtomicU32::new(0);

const MWM_HINTS_DECORATIONS: u32 = 1 << 1;
const MWM_DECOR_BORDER: u32 = 1 << 1;
const MWM_DECOR_RESIZEH: u32 = 1 << 2;

pub(super) fn initialize(window: u32) {
    MAIN_WINDOW.store(window, Ordering::Relaxed);
}

pub(super) fn is_available() -> bool {
    MAIN_WINDOW.load(Ordering::Relaxed) != 0
}

pub(super) fn set_frame_only(enabled: bool) -> bool {
    let window = MAIN_WINDOW.load(Ordering::Relaxed);
    if window == 0 {
        return false;
    }

    let Ok((connection, _screen)) = x11rb::connect(None) else {
        return false;
    };
    let Ok(cookie) = connection.intern_atom(false, b"_MOTIF_WM_HINTS") else {
        return false;
    };
    let Ok(reply) = cookie.reply() else {
        return false;
    };

    // MotifHints is five 32-bit CARDINAL values: flags, functions,
    // decorations, input mode, and status. Keep only the resize border.
    let decorations = if enabled {
        MWM_DECOR_BORDER | MWM_DECOR_RESIZEH
    } else {
        0
    };
    if connection
        .change_property32(
            PropMode::REPLACE,
            window,
            reply.atom,
            reply.atom,
            &[MWM_HINTS_DECORATIONS, 0, decorations, 0, 0],
        )
        .is_err()
    {
        return false;
    }
    connection.flush().is_ok()
}

pub(super) fn clear_override() -> bool {
    let window = MAIN_WINDOW.load(Ordering::Relaxed);
    if window == 0 {
        return false;
    }
    let Ok((connection, _screen)) = x11rb::connect(None) else {
        return false;
    };
    let Ok(cookie) = connection.intern_atom(false, b"_MOTIF_WM_HINTS") else {
        return false;
    };
    let Ok(reply) = cookie.reply() else {
        return false;
    };
    if connection.delete_property(window, reply.atom).is_err() {
        return false;
    }
    connection.flush().is_ok()
}
