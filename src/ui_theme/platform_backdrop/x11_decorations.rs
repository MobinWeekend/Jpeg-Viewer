//! X11 window-manager decoration hints for frame-only native chrome.
//!
//! Motif's `_MOTIF_WM_HINTS` lets the application request a resizeable border
//! without a native title bar. The application still paints its own title bar.

use std::sync::OnceLock;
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

/// Whether the window manager reports the window as vertically maximized or
/// tiled against a screen edge.
pub(super) fn is_tiled() -> bool {
    use x11rb::protocol::xproto::{Atom, AtomEnum};
    use x11rb::rust_connection::RustConnection;

    // One connection and one atom lookup: this runs on every repaint.
    static STATE: OnceLock<Option<(RustConnection, [Atom; 3])>> = OnceLock::new();
    let window = MAIN_WINDOW.load(Ordering::Relaxed);
    if window == 0 {
        return false;
    }
    let Some((connection, [state, vertical, edges])) = STATE.get_or_init(|| {
        let (connection, _screen) = x11rb::connect(None).ok()?;
        let atom = |name: &[u8]| Some(connection.intern_atom(false, name).ok()?.reply().ok()?.atom);
        let atoms = [
            atom(b"_NET_WM_STATE")?,
            atom(b"_NET_WM_STATE_MAXIMIZED_VERT")?,
            atom(b"_GTK_EDGE_CONSTRAINTS")?,
        ];
        Some((connection, atoms))
    }) else {
        return false;
    };
    let read = |property: Atom, kind: AtomEnum| -> Vec<u32> {
        connection
            .get_property(false, window, property, kind, 0, 64)
            .ok()
            .and_then(|cookie| cookie.reply().ok())
            .and_then(|reply| reply.value32().map(Iterator::collect))
            .unwrap_or_default()
    };
    read(*state, AtomEnum::ATOM).contains(vertical)
        || read(*edges, AtomEnum::CARDINAL)
            .first()
            .is_some_and(|&bits| edge_constraints_tiled(bits))
}

/// `_GTK_EDGE_CONSTRAINTS` alternates "tiled" and "resizable" bits for the
/// top, right, bottom and left edges.
fn edge_constraints_tiled(bits: u32) -> bool {
    bits & 0b0101_0101 != 0
}

#[cfg(test)]
mod tests {
    use super::edge_constraints_tiled;

    #[test]
    fn only_tiled_bits_count() {
        assert!(!edge_constraints_tiled(0b1010_1010));
        assert!(edge_constraints_tiled(0b0000_0100));
    }
}
