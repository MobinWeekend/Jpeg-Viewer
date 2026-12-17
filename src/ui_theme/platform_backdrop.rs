//! Best-effort native window backdrop effects.
//!
//! On Windows 11 this requests the DWM transient-window backdrop (the acrylic-like
//! system material). On macOS it wraps the eframe content view in an AppKit
//! `NSVisualEffectView`. On Wayland it requests compositor blur through
//! `ext-background-effect-v1` when the compositor advertises that protocol.

use raw_window_handle::{RawDisplayHandle, RawWindowHandle};

#[cfg(any(target_os = "windows", target_os = "macos", target_os = "linux"))]
use std::sync::atomic::AtomicBool;
#[cfg(any(target_os = "windows", target_os = "macos"))]
use std::sync::atomic::AtomicUsize;
use std::sync::atomic::{AtomicU8, Ordering};

#[cfg(target_os = "linux")]
#[path = "platform_backdrop/wayland_shadow.rs"]
mod wayland_shadow;
#[cfg(target_os = "linux")]
#[path = "platform_backdrop/x11_decorations.rs"]
mod x11_decorations;

/// Which layer owns the native window's outer frame decoration.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NativeWindowDecorationMode {
    /// Restore the platform's ordinary decoration behavior.
    Default,
    /// Ask X11/Win32 for a resize border without a native caption/title bar.
    FrameOnly,
    /// Remove native decoration; the application draws its own frame.
    None,
}


/// Visual parameters shared by the client-side and compositor-managed window shadows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NativeWindowShadowStyle {
    pub offset: [i8; 2],
    pub blur: u8,
    pub spread: u8,
    /// Unmultiplied sRGBA bytes.
    pub color: [u8; 4],
}

#[cfg(target_os = "windows")]
static MAIN_HWND: AtomicUsize = AtomicUsize::new(0);
#[cfg(target_os = "macos")]
static MAIN_NS_VIEW: AtomicUsize = AtomicUsize::new(0);
#[cfg(any(target_os = "windows", target_os = "macos", target_os = "linux"))]
static NATIVE_BACKDROP_ACTIVE: AtomicBool = AtomicBool::new(false);
// 0 = OS corners disabled, 1 = enabled, 2 = not yet applied.
static LAST_NATIVE_WINDOW_SHAPE: AtomicU8 = AtomicU8::new(2);

/// Retain the root OS view handle so the preference can be changed at runtime.
pub fn initialize(handle: Option<RawWindowHandle>, display: Option<RawDisplayHandle>) {
    #[cfg(target_os = "windows")]
    if let Some(RawWindowHandle::Win32(handle)) = handle {
        MAIN_HWND.store(handle.hwnd.get() as usize, Ordering::Relaxed);
    }

    #[cfg(target_os = "macos")]
    if let Some(RawWindowHandle::AppKit(handle)) = handle {
        MAIN_NS_VIEW.store(handle.ns_view.as_ptr() as usize, Ordering::Relaxed);
    }

    #[cfg(target_os = "linux")]
    match (handle, display) {
        (Some(RawWindowHandle::Wayland(window)), Some(RawDisplayHandle::Wayland(display))) => {
            wayland_backdrop::initialize(display.display.as_ptr(), window.surface.as_ptr());
            wayland_shadow::initialize(display.display.as_ptr(), window.surface.as_ptr());
        }
        (Some(RawWindowHandle::Xlib(window)), Some(RawDisplayHandle::Xlib(_))) => {
            x11_decorations::initialize(window.window as u32);
        }
        (Some(RawWindowHandle::Xcb(window)), Some(RawDisplayHandle::Xcb(_))) => {
            x11_decorations::initialize(window.window.get());
        }
        _ => {}
    }

    #[cfg(not(target_os = "linux"))]
    let _ = display;

    #[cfg(not(any(target_os = "windows", target_os = "macos", target_os = "linux")))]
    let _ = handle;
}

/// Update the native compositor blur area in window-local egui points.
/// `points_to_surface` converts egui points to native surface coordinates.
pub fn set_blur_region(
    rect: eframe::egui::Rect,
    corner_radius: eframe::egui::CornerRadius,
    points_to_surface: f32,
) {
    #[cfg(target_os = "linux")]
    wayland_backdrop::set_blur_region(
        rect.min.x,
        rect.min.y,
        rect.width(),
        rect.height(),
        [
            corner_radius.nw as f32,
            corner_radius.ne as f32,
            corner_radius.sw as f32,
            corner_radius.se as f32,
        ],
        points_to_surface,
    );

    #[cfg(not(target_os = "linux"))]
    let _ = (rect, corner_radius, points_to_surface);
}

/// Request a compositor-managed shadow around the main window surface.
///
/// On Wayland, the compositor paints this outside the client surface, so it
/// does not enlarge the geometry used for snapping. If the compositor does not
/// advertise the required protocol version, the caller suppresses client-side
/// shadows to preserve the same frame-aligned snapping behavior.
pub fn set_native_window_shadow(
    enabled: bool,
    corner_radii: [u8; 4],
    style: NativeWindowShadowStyle,
) -> bool {
    #[cfg(target_os = "linux")]
    {
        return wayland_shadow::set_enabled(enabled, corner_radii, style);
    }

    #[cfg(not(target_os = "linux"))]
    {
        let _ = (enabled, corner_radii, style);
        false
    }
}

/// Whether a compositor-managed shadow is currently attached to the main
/// Wayland surface. The custom frame uses this to remove its in-surface shadow
/// margin, making the visible border coincide with the native window geometry.
pub fn native_window_shadow_active() -> bool {
    #[cfg(target_os = "linux")]
    {
        return wayland_shadow::is_active();
    }

    #[cfg(not(target_os = "linux"))]
    {
        false
    }
}

/// Whether the main native window is backed by a Wayland surface.
/// Wayland does not use a client-painted shadow fallback because that shadow
/// becomes part of the surface bounds used by compositors for snapping.
pub fn is_wayland_window() -> bool {
    #[cfg(target_os = "linux")]
    {
        return wayland_shadow::is_wayland_window();
    }

    #[cfg(not(target_os = "linux"))]
    {
        false
    }
}

/// Whether the active native backend supports a resize-border-only decoration.
/// X11 Motif hints and Win32 non-client styles support this; standard Wayland
/// xdg-decoration offers only client-side or server-side decorations, not a
/// border-only mode.
pub fn supports_frame_only_window_decorations() -> bool {
    #[cfg(target_os = "windows")]
    {
        return MAIN_HWND.load(Ordering::Relaxed) != 0;
    }
    #[cfg(target_os = "linux")]
    {
        return x11_decorations::is_available();
    }
    #[cfg(not(any(target_os = "windows", target_os = "linux")))]
    {
        false
    }
}

/// Apply the native-decoration policy after eframe has processed the matching
/// `ViewportCommand::Decorations` request.
pub fn set_native_window_decoration_mode(mode: NativeWindowDecorationMode) {
    #[cfg(target_os = "windows")]
    match mode {
        NativeWindowDecorationMode::Default => windows_backdrop::restore_default_decorations(),
        NativeWindowDecorationMode::FrameOnly => windows_backdrop::set_frame_only_decorations(),
        NativeWindowDecorationMode::None => {},
    }

    #[cfg(target_os = "linux")]
    match mode {
        NativeWindowDecorationMode::Default => {
            // Remove our Motif override so the window manager follows Winit's
            // normal decorated/undecorated request.
            let _ = x11_decorations::clear_override();
        }
        NativeWindowDecorationMode::FrameOnly => {
            let _ = x11_decorations::set_frame_only(true);
        }
        NativeWindowDecorationMode::None => {
            let _ = x11_decorations::set_frame_only(false);
        }
    }

    #[cfg(not(any(target_os = "windows", target_os = "linux")))]
    let _ = mode;
}

/// Apply or remove the native effect. Failure is deliberately non-fatal: the UI
/// keeps its translucent fallback when the OS/compositor does not support blur.
pub fn set_enabled(enabled: bool) {
    #[cfg(target_os = "windows")]
    {
        let active = enabled && windows_backdrop::set_enabled(true);
        if !enabled {
            let _ = windows_backdrop::set_enabled(false);
        }
        NATIVE_BACKDROP_ACTIVE.store(active, Ordering::Relaxed);
    }

    #[cfg(target_os = "macos")]
    {
        let active = macos_backdrop::set_enabled(enabled, MAIN_NS_VIEW.load(Ordering::Relaxed));
        NATIVE_BACKDROP_ACTIVE.store(active, Ordering::Relaxed);
    }

    #[cfg(target_os = "linux")]
    {
        let active = enabled && wayland_backdrop::set_enabled(true);
        if !enabled {
            let _ = wayland_backdrop::set_enabled(false);
        }
        NATIVE_BACKDROP_ACTIVE.store(active, Ordering::Relaxed);
    }

    #[cfg(not(any(target_os = "windows", target_os = "macos", target_os = "linux")))]
    let _ = enabled;
}

/// Release any native backdrop resources while the native window/display is still alive.
pub fn shutdown() {
    set_enabled(false);

    #[cfg(target_os = "linux")]
    {
        wayland_shadow::shutdown();
        wayland_backdrop::shutdown();
    }
}

/// Best-effort native caption-color override. Passing `None` restores the OS default.
/// Windows 11 exposes the caption-color API; other native window managers retain
/// their system-controlled decoration colors.
pub fn set_native_titlebar_color(color: Option<[u8; 3]>) {
    #[cfg(target_os = "windows")]
    windows_backdrop::set_caption_color(color);

    #[cfg(not(target_os = "windows"))]
    let _ = color;
}

/// Request OS-native window corner treatment. Windows 11 exposes a DWM corner
/// preference; macOS can provide native NSWindow shadow with rounded content
/// clipping. Linux window managers/compositors own this policy and cannot be
/// reliably overridden by an application, especially under Wayland.
pub fn set_native_window_shape(enabled: bool) {
    let requested = u8::from(enabled);
    if LAST_NATIVE_WINDOW_SHAPE.swap(requested, Ordering::Relaxed) == requested {
        return;
    }

    #[cfg(target_os = "windows")]
    windows_backdrop::set_window_shape(enabled);

    #[cfg(target_os = "macos")]
    macos_backdrop::set_window_shape(enabled, MAIN_NS_VIEW.load(Ordering::Relaxed));

    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    let _ = enabled;
}

/// Whether the native system/compositor backdrop was successfully requested and is enabled.
/// Unsupported Linux compositors and non-native desktop environments retain an opaque window.
pub fn is_active() -> bool {
    #[cfg(any(target_os = "windows", target_os = "macos", target_os = "linux"))]
    {
        NATIVE_BACKDROP_ACTIVE.load(Ordering::Relaxed)
    }
    #[cfg(not(any(target_os = "windows", target_os = "macos", target_os = "linux")))]
    {
        false
    }
}

#[cfg(target_os = "windows")]
mod windows_backdrop {
    use super::MAIN_HWND;
    use std::ffi::c_void;
    use std::sync::atomic::{AtomicU32, Ordering};

    const DWM_COLOR_DEFAULT: u32 = u32::MAX;
    static LAST_CAPTION_COLOR: AtomicU32 = AtomicU32::new(u32::MAX - 1);

    // DWMWA_SYSTEMBACKDROP_TYPE (Windows 11 22H2+). Values mirror Microsoft's
    // DWMSYSTEMBACKDROP_TYPE: NONE = 1, TRANSIENTWINDOW (Acrylic-like) = 3.
    const DWMWA_CAPTION_COLOR: u32 = 35;
    const DWMWA_TEXT_COLOR: u32 = 36;
    const DWMWA_SYSTEMBACKDROP_TYPE: u32 = 38;
    const DWMWA_WINDOW_CORNER_PREFERENCE: u32 = 33;
    const DWMSBT_NONE: u32 = 1;
    const DWMSBT_TRANSIENTWINDOW: u32 = 3;

    #[link(name = "dwmapi")]
    unsafe extern "system" {
        fn DwmSetWindowAttribute(
            hwnd: *mut c_void,
            dw_attribute: u32,
            pv_attribute: *const c_void,
            cb_attribute: u32,
        ) -> i32;
    }

    pub(super) fn set_enabled(enabled: bool) -> bool {
        let hwnd = MAIN_HWND.load(Ordering::Relaxed);
        if hwnd == 0 {
            return false;
        }
        let backdrop = if enabled {
            DWMSBT_TRANSIENTWINDOW
        } else {
            DWMSBT_NONE
        };
        // Windows versions without this DWM attribute return an error. That is a
        // supported fallback condition, not an application error.
        let result = unsafe {
            DwmSetWindowAttribute(
                hwnd as *mut c_void,
                DWMWA_SYSTEMBACKDROP_TYPE,
                &backdrop as *const u32 as *const c_void,
                std::mem::size_of::<u32>() as u32,
            )
        };
        result >= 0
    }

    pub(super) fn set_window_shape(enabled: bool) {
        let hwnd = MAIN_HWND.load(Ordering::Relaxed);
        if hwnd == 0 {
            return;
        }
        // DWMWCP_ROUND = 2, DWMWCP_DONOTROUND = 1. DWM retains ownership
        // of the actual non-client shadow; this attribute requests its corner shape.
        let preference: u32 = if enabled { 2 } else { 1 };
        unsafe {
            let _ = DwmSetWindowAttribute(
                hwnd as *mut c_void,
                DWMWA_WINDOW_CORNER_PREFERENCE,
                &preference as *const u32 as *const c_void,
                std::mem::size_of::<u32>() as u32,
            );
        }
    }

    pub(super) fn set_caption_color(color: Option<[u8; 3]>) {
        let hwnd = MAIN_HWND.load(Ordering::Relaxed);
        if hwnd == 0 {
            return;
        }

        // DWM expects COLORREF byte order: 0x00BBGGRR.
        let caption_color = match color {
            Some([r, g, b]) => (r as u32) | ((g as u32) << 8) | ((b as u32) << 16),
            None => DWM_COLOR_DEFAULT,
        };
        if LAST_CAPTION_COLOR.swap(caption_color, Ordering::Relaxed) == caption_color {
            return;
        }

        let text_color = match color {
            Some([r, g, b]) => {
                let luminance = 0.299 * r as f32 + 0.587 * g as f32 + 0.114 * b as f32;
                if luminance < 145.0 {
                    0x00FF_FFFF
                } else {
                    0x0000_0000
                }
            }
            None => DWM_COLOR_DEFAULT,
        };

        // Unsupported Windows versions return a failure HRESULT; system-native
        // decorations remain in control when these attributes are unavailable.
        unsafe {
            let _ = DwmSetWindowAttribute(
                hwnd as *mut c_void,
                DWMWA_CAPTION_COLOR,
                &caption_color as *const u32 as *const c_void,
                std::mem::size_of::<u32>() as u32,
            );
            let _ = DwmSetWindowAttribute(
                hwnd as *mut c_void,
                DWMWA_TEXT_COLOR,
                &text_color as *const u32 as *const c_void,
                std::mem::size_of::<u32>() as u32,
            );
        }
    }

    const GWL_STYLE: i32 = -16;
    const WS_BORDER: isize = 0x0080_0000;
    const WS_CAPTION: isize = 0x00C0_0000;
    const WS_THICKFRAME: isize = 0x0004_0000;
    const WS_SYSMENU: isize = 0x0008_0000;
    const WS_MINIMIZEBOX: isize = 0x0002_0000;
    const WS_MAXIMIZEBOX: isize = 0x0001_0000;
    const SWP_NOSIZE: u32 = 0x0001;
    const SWP_NOMOVE: u32 = 0x0002;
    const SWP_NOZORDER: u32 = 0x0004;
    const SWP_NOACTIVATE: u32 = 0x0010;
    const SWP_FRAMECHANGED: u32 = 0x0020;

    #[cfg(target_pointer_width = "64")]
    #[link(name = "user32")]
    unsafe extern "system" {
        fn GetWindowLongPtrW(hwnd: *mut c_void, index: i32) -> isize;
        fn SetWindowLongPtrW(hwnd: *mut c_void, index: i32, value: isize) -> isize;
        fn SetWindowPos(
            hwnd: *mut c_void,
            insert_after: *mut c_void,
            x: i32,
            y: i32,
            width: i32,
            height: i32,
            flags: u32,
        ) -> i32;
    }

    #[cfg(target_pointer_width = "32")]
    #[link(name = "user32")]
    unsafe extern "system" {
        #[link_name = "GetWindowLongW"]
        fn GetWindowLongPtrW(hwnd: *mut c_void, index: i32) -> isize;
        #[link_name = "SetWindowLongW"]
        fn SetWindowLongPtrW(hwnd: *mut c_void, index: i32, value: isize) -> isize;
        fn SetWindowPos(
            hwnd: *mut c_void,
            insert_after: *mut c_void,
            x: i32,
            y: i32,
            width: i32,
            height: i32,
            flags: u32,
        ) -> i32;
    }

    pub(super) fn set_frame_only_decorations() {
        let hwnd = MAIN_HWND.load(Ordering::Relaxed) as *mut c_void;
        if hwnd.is_null() {
            return;
        }
        unsafe {
            let current = GetWindowLongPtrW(hwnd, GWL_STYLE);
            let frame_only = (current
                & !(WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX | WS_MAXIMIZEBOX))
                | WS_BORDER
                | WS_THICKFRAME;
            if frame_only != current {
                let _ = SetWindowLongPtrW(hwnd, GWL_STYLE, frame_only);
                let _ = SetWindowPos(
                    hwnd,
                    std::ptr::null_mut(),
                    0,
                    0,
                    0,
                    0,
                    SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED,
                );
            }
        }
    }

    pub(super) fn restore_default_decorations() {
        let hwnd = MAIN_HWND.load(Ordering::Relaxed) as *mut c_void;
        if hwnd.is_null() {
            return;
        }
        unsafe {
            // Restore the standard overlapped-window caption controls that the
            // frame-only mode removes. This is necessary because Winit may see
            // Decorations(true) both before and after the Motif/Win32-style
            // override and therefore have no state change to reapply itself.
            let current = GetWindowLongPtrW(hwnd, GWL_STYLE);
            let decorated = current
                | WS_CAPTION
                | WS_SYSMENU
                | WS_MINIMIZEBOX
                | WS_MAXIMIZEBOX
                | WS_BORDER
                | WS_THICKFRAME;
            if decorated != current {
                let _ = SetWindowLongPtrW(hwnd, GWL_STYLE, decorated);
                let _ = SetWindowPos(
                    hwnd,
                    std::ptr::null_mut(),
                    0,
                    0,
                    0,
                    0,
                    SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED,
                );
            }
        }
    }
}

#[cfg(target_os = "macos")]
mod macos_backdrop {
    use super::MAIN_NS_VIEW;
    use std::ffi::{c_char, c_void};
    use std::mem;
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

    type Obj = *mut c_void;
    type Sel = *mut c_void;

    static CONTENT_VIEW: AtomicUsize = AtomicUsize::new(0);
    static EFFECT_VIEW: AtomicUsize = AtomicUsize::new(0);
    static NATIVE_WINDOW_ROUNDING: AtomicBool = AtomicBool::new(true);

    #[repr(C)]
    #[derive(Clone, Copy)]
    struct NsPoint {
        x: f64,
        y: f64,
    }
    #[repr(C)]
    #[derive(Clone, Copy)]
    struct NsSize {
        width: f64,
        height: f64,
    }
    #[repr(C)]
    #[derive(Clone, Copy)]
    struct NsRect {
        origin: NsPoint,
        size: NsSize,
    }

    #[link(name = "objc")]
    unsafe extern "C" {
        fn objc_getClass(name: *const c_char) -> Obj;
        fn sel_registerName(name: *const c_char) -> Sel;
        fn objc_msgSend();
    }

    unsafe fn selector(name: &'static [u8]) -> Sel {
        // All selector byte strings below are statically NUL-terminated.
        unsafe { sel_registerName(name.as_ptr().cast()) }
    }

    unsafe fn send_object(receiver: Obj, name: &'static [u8]) -> Obj {
        if receiver.is_null() {
            return std::ptr::null_mut();
        }
        let function: unsafe extern "C" fn(Obj, Sel) -> Obj =
            unsafe { mem::transmute(objc_msgSend as *const ()) };
        unsafe { function(receiver, selector(name)) }
    }

    unsafe fn send_object_rect(receiver: Obj, name: &'static [u8], rect: NsRect) -> Obj {
        let function: unsafe extern "C" fn(Obj, Sel, NsRect) -> Obj =
            unsafe { mem::transmute(objc_msgSend as *const ()) };
        unsafe { function(receiver, selector(name), rect) }
    }

    unsafe fn send_void_object(receiver: Obj, name: &'static [u8], value: Obj) {
        let function: unsafe extern "C" fn(Obj, Sel, Obj) =
            unsafe { mem::transmute(objc_msgSend as *const ()) };
        unsafe { function(receiver, selector(name), value) }
    }

    unsafe fn send_void_bool(receiver: Obj, name: &'static [u8], value: bool) {
        let function: unsafe extern "C" fn(Obj, Sel, i8) =
            unsafe { mem::transmute(objc_msgSend as *const ()) };
        unsafe { function(receiver, selector(name), i8::from(value)) }
    }

    unsafe fn send_void_usize(receiver: Obj, name: &'static [u8], value: usize) {
        let function: unsafe extern "C" fn(Obj, Sel, usize) =
            unsafe { mem::transmute(objc_msgSend as *const ()) };
        unsafe { function(receiver, selector(name), value) }
    }

    unsafe fn color(class_name: &'static [u8], method: &'static [u8]) -> Obj {
        let cls = unsafe { objc_getClass(class_name.as_ptr().cast()) };
        unsafe { send_object(cls, method) }
    }

    unsafe fn attach_effect(window: Obj) -> Obj {
        let existing = EFFECT_VIEW.load(Ordering::Relaxed) as Obj;
        if !existing.is_null() {
            return existing;
        }

        let content = unsafe { send_object(window, b"contentView\0") };
        if content.is_null() {
            return std::ptr::null_mut();
        }
        let cls = unsafe { objc_getClass(b"NSVisualEffectView\0".as_ptr().cast()) };
        if cls.is_null() {
            return std::ptr::null_mut();
        }
        let allocated = unsafe { send_object(cls, b"alloc\0") };
        let frame = NsRect {
            origin: NsPoint { x: 0.0, y: 0.0 },
            // The window resizes its root content view to the actual content bounds.
            // A large initial view avoids calling an NSRect-returning method through
            // objc_msgSend (whose ABI differs between Intel and Apple Silicon).
            size: NsSize {
                width: 32768.0,
                height: 32768.0,
            },
        };
        let effect = unsafe { send_object_rect(allocated, b"initWithFrame:\0", frame) };
        if effect.is_null() {
            return std::ptr::null_mut();
        }

        // Keep the existing eframe/Winit content view alive while replacing the
        // NSWindow's root content view with a material-bearing wrapper.
        unsafe {
            let _ = send_object(content, b"retain\0");
            send_void_usize(effect, b"setAutoresizingMask:\0", 18); // width + height sizable
            send_void_usize(effect, b"setMaterial:\0", 21); // UnderWindowBackground
            send_void_usize(effect, b"setBlendingMode:\0", 0); // BehindWindow
            send_void_usize(effect, b"setState:\0", 1); // Active
            send_void_object(window, b"setContentView:\0", effect);
            send_void_usize(content, b"setAutoresizingMask:\0", 18);
            send_void_object(effect, b"addSubview:\0", content);
            let _ = send_object(content, b"release\0");
            send_void_bool(content, b"setWantsLayer:\0", true);
            let layer = send_object(content, b"layer\0");
            if !layer.is_null() {
                send_void_bool(layer, b"setOpaque:\0", false);
            }
        }

        CONTENT_VIEW.store(content as usize, Ordering::Relaxed);
        EFFECT_VIEW.store(effect as usize, Ordering::Relaxed);
        effect
    }

    pub(super) fn set_enabled(enabled: bool, view_handle: usize) -> bool {
        let view = if view_handle != 0 {
            view_handle as Obj
        } else {
            MAIN_NS_VIEW.load(Ordering::Relaxed) as Obj
        };
        if view.is_null() {
            return false;
        }
        // Do not alter the native view hierarchy merely to disable an effect that
        // has never been created. Attach it lazily when the user enables the option.
        if !enabled && EFFECT_VIEW.load(Ordering::Relaxed) == 0 {
            return false;
        }

        unsafe {
            let window = send_object(view, b"window\0");
            if window.is_null() {
                return false;
            }
            let effect = attach_effect(window);
            if effect.is_null() {
                return false;
            }
            apply_window_shape(effect, NATIVE_WINDOW_ROUNDING.load(Ordering::Relaxed));

            let content = CONTENT_VIEW.load(Ordering::Relaxed) as Obj;
            let layer = if content.is_null() {
                std::ptr::null_mut()
            } else {
                send_object(content, b"layer\0")
            };
            if enabled {
                send_void_usize(effect, b"setMaterial:\0", 21);
                send_void_usize(effect, b"setBlendingMode:\0", 0);
                send_void_usize(effect, b"setState:\0", 1);
                send_void_bool(window, b"setOpaque:\0", false);
                let clear = color(b"NSColor\0", b"clearColor\0");
                send_void_object(window, b"setBackgroundColor:\0", clear);
                if !layer.is_null() {
                    send_void_bool(layer, b"setOpaque:\0", false);
                }
            } else {
                // Switch the effect view to a within-window appearance material; it
                // remains as the wrapper so the child renderer is never hidden.
                send_void_usize(effect, b"setMaterial:\0", 0); // AppearanceBased
                send_void_usize(effect, b"setBlendingMode:\0", 1); // WithinWindow
                send_void_bool(window, b"setOpaque:\0", true);
                let background = color(b"NSColor\0", b"windowBackgroundColor\0");
                send_void_object(window, b"setBackgroundColor:\0", background);
                if !layer.is_null() {
                    send_void_bool(layer, b"setOpaque:\0", true);
                }
            }
        }
        enabled
    }

    fn apply_window_shape(view: Obj, enabled: bool) {
        if view.is_null() {
            return;
        }
        unsafe {
            // NSView.window -> NSWindow; its shadow is rendered by WindowServer.
            let window = send_object(view, b"window\0");
            if window.is_null() {
                return;
            }
            send_void_bool(window, b"setHasShadow:\0", true);
            send_void_bool(view, b"setWantsLayer:\0", true);
            let layer = send_object(view, b"layer\0");
            if !layer.is_null() {
                send_void_bool(layer, b"setMasksToBounds:\0", enabled);
                let function: unsafe extern "C" fn(Obj, Sel, f64) =
                    mem::transmute(objc_msgSend as *const ());
                function(
                    layer,
                    selector(b"setCornerRadius:\0"),
                    if enabled { 10.0 } else { 0.0 },
                );
            }
        }
    }

    pub(super) fn set_window_shape(enabled: bool, view_handle: usize) {
        NATIVE_WINDOW_ROUNDING.store(enabled, Ordering::Relaxed);
        if view_handle == 0 {
            return;
        }
        apply_window_shape(view_handle as Obj, enabled);
    }
}

#[cfg(target_os = "linux")]
mod wayland_backdrop;
