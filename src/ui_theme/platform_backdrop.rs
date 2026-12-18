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
#[cfg(target_os = "linux")]
#[path = "platform_backdrop/x11_effects.rs"]
mod x11_effects;

/// Which layer owns the native window's outer frame decoration.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NativeWindowDecorationMode {
    /// Restore the platform's ordinary decoration behavior.
    Default,
    /// Ask X11 for a resize border without a native caption/title bar.
    /// Windows deliberately does not use this mode: WS_THICKFRAME without a
    /// caption produces a legacy non-client frame on current Windows builds.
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
        let hwnd = handle.hwnd.get() as usize;
        let previous = MAIN_HWND.swap(hwnd, Ordering::Relaxed);
        if previous != hwnd {
            windows_backdrop::reset_cached_window_state();
        }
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
            let window_id = window.window as u32;
            x11_decorations::initialize(window_id);
            x11_effects::initialize(window_id);
        }
        (Some(RawWindowHandle::Xcb(window)), Some(RawDisplayHandle::Xcb(_))) => {
            let window_id = window.window.get();
            x11_decorations::initialize(window_id);
            x11_effects::initialize(window_id);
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
    custom_frame_active: bool,
) {
    #[cfg(target_os = "linux")]
    {
        let radii = [
            corner_radius.nw as f32,
            corner_radius.ne as f32,
            corner_radius.sw as f32,
            corner_radius.se as f32,
        ];
        if wayland_shadow::is_wayland_window() {
            wayland_backdrop::set_blur_region(
                rect.min.x,
                rect.min.y,
                rect.width(),
                rect.height(),
                radii,
                points_to_surface,
            );
        } else {
            x11_effects::set_blur_region(
                rect,
                corner_radius,
                points_to_surface,
                custom_frame_active,
            );
        }
    }

    #[cfg(target_os = "windows")]
    {
        let _ = (rect, points_to_surface);
        windows_backdrop::set_frame_corner_radius(
            custom_frame_active,
            max_corner_radius(corner_radius),
        );
    }

    #[cfg(target_os = "macos")]
    {
        let _ = (rect, points_to_surface);
        macos_backdrop::set_frame_corner_radius(
            custom_frame_active,
            max_corner_radius(corner_radius),
        );
    }

    #[cfg(not(any(target_os = "linux", target_os = "windows", target_os = "macos")))]
    let _ = (rect, corner_radius, points_to_surface, custom_frame_active);
}

/// Request a compositor-managed shadow around the main window surface.
///
/// Linux compositors, DWM, and WindowServer own these shadows outside the
/// client surface. KWin additionally accepts explicit rounded shadow tiles.
/// Other compositors retain their native shadow when they do not expose a
/// custom-shadow protocol; no client-side margin is added to the window.
pub fn set_native_window_shadow(
    enabled: bool,
    corner_radii: [u8; 4],
    style: NativeWindowShadowStyle,
) -> bool {
    #[cfg(target_os = "linux")]
    {
        let active = if wayland_shadow::is_wayland_window() {
            wayland_shadow::set_enabled(enabled, corner_radii, style)
        } else {
            x11_effects::set_shadow_enabled(enabled, corner_radii, style)
        };
        return active;
    }

    #[cfg(target_os = "windows")]
    {
        let _ = style;
        let active = windows_backdrop::set_shadow_enabled(enabled, max_corner_radius_u8(corner_radii));
        return active;
    }

    #[cfg(target_os = "macos")]
    {
        let _ = (corner_radii, style);
        let active = macos_backdrop::set_shadow_enabled(enabled, MAIN_NS_VIEW.load(Ordering::Relaxed));
        return active;
    }

    #[cfg(not(any(target_os = "linux", target_os = "windows", target_os = "macos")))]
    {
        let _ = (enabled, corner_radii, style);
        false
    }
}

/// These native backends provide shadows outside the client surface. Never
/// reserve egui shadow padding in the native window geometry on these systems.
pub fn uses_external_window_shadow() -> bool {
    cfg!(any(target_os = "linux", target_os = "windows", target_os = "macos"))
}

#[cfg(any(target_os = "windows", target_os = "macos"))]
fn max_corner_radius(radius: eframe::egui::CornerRadius) -> f64 {
    f64::from(radius.nw.max(radius.ne).max(radius.sw).max(radius.se))
}

#[cfg(target_os = "windows")]
fn max_corner_radius_u8(radii: [u8; 4]) -> u8 {
    radii.into_iter().max().unwrap_or(0)
}

/// Whether the active native backend supports a resize-border-only decoration.
/// X11 Motif hints can request this. Windows' WS_THICKFRAME is not treated as a
/// border-only decoration: on modern Windows it creates a legacy non-client
/// frame when the caption renderer is suppressed. Standard Wayland decoration
/// offers only client-side or server-side decorations.
pub fn supports_frame_only_window_decorations() -> bool {
    #[cfg(target_os = "windows")]
    {
        false
    }
    #[cfg(target_os = "linux")]
    {
        x11_decorations::is_available()
    }
    #[cfg(not(any(target_os = "windows", target_os = "linux")))]
    {
        false
    }
}

/// Apply the native-decoration policy after eframe has processed the matching
/// `ViewportCommand::Decorations` request.
pub fn set_native_window_decoration_mode(
    mode: NativeWindowDecorationMode,
    winit_style_changed: bool,
    native_decorations_enabled: bool,
) {
    #[cfg(target_os = "windows")]
    {
        match mode {
            NativeWindowDecorationMode::Default => {
                windows_backdrop::restore_default_decorations(
                    winit_style_changed,
                    native_decorations_enabled,
                )
            }
            // Windows does not have a stable native border-only style. If a
            // FrameOnly request ever reaches this backend, prefer the normal
            // OS decoration over manufacturing a captionless WS_THICKFRAME
            // window (which produces the classic Windows 7-style frame).
            NativeWindowDecorationMode::FrameOnly => {
                windows_backdrop::restore_default_decorations(winit_style_changed, true)
            }
            NativeWindowDecorationMode::None => {
                windows_backdrop::set_application_frame_decorations()
            }
        }
        // Winit's decoration command and SetWindowLongPtr/FrameChanged can
        // invalidate DWM composition state. Reapply the user's requested glass
        // material only after the final native style has been installed.
        let backdrop_active = windows_backdrop::refresh_backdrop_after_decoration_change();
        NATIVE_BACKDROP_ACTIVE.store(backdrop_active, Ordering::Relaxed);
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

    #[cfg(target_os = "linux")]
    let _ = (winit_style_changed, native_decorations_enabled);

    #[cfg(not(any(target_os = "windows", target_os = "linux")))]
    let _ = (mode, winit_style_changed, native_decorations_enabled);

}

/// Apply or remove the native effect. Failure is deliberately non-fatal: the UI
/// keeps its translucent fallback when the OS/compositor does not support blur.
pub fn set_enabled(enabled: bool) {
    #[cfg(target_os = "windows")]
    {
        let active = windows_backdrop::set_enabled(enabled);
        NATIVE_BACKDROP_ACTIVE.store(active, Ordering::Relaxed);
    }

    #[cfg(target_os = "macos")]
    {
        let active = macos_backdrop::set_enabled(enabled, MAIN_NS_VIEW.load(Ordering::Relaxed));
        NATIVE_BACKDROP_ACTIVE.store(active, Ordering::Relaxed);
    }

    #[cfg(target_os = "linux")]
    {
        let active = if wayland_shadow::is_wayland_window() {
            wayland_backdrop::set_enabled(enabled)
        } else {
            x11_effects::set_blur_enabled(enabled)
        };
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
        x11_effects::shutdown();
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
    use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicU32, AtomicU64, AtomicU8, Ordering};

    const DWM_COLOR_DEFAULT: u32 = u32::MAX;
    static LAST_CAPTION_COLOR: AtomicU32 = AtomicU32::new(u32::MAX - 1);

    // DWMWA_SYSTEMBACKDROP_TYPE (Windows 11 22H2+). Values mirror Microsoft's
    // DWMSYSTEMBACKDROP_TYPE: NONE = 1, TRANSIENTWINDOW (Acrylic-like) = 3.
    const DWMWA_CAPTION_COLOR: u32 = 35;
    const DWMWA_TEXT_COLOR: u32 = 36;
    const DWMWA_SYSTEMBACKDROP_TYPE: u32 = 38;
    const DWMWA_WINDOW_CORNER_PREFERENCE: u32 = 33;
    const DWMWA_NCRENDERING_POLICY: u32 = 2;
    const DWMWA_TRANSITIONS_FORCEDISABLED: u32 = 3;
    const DWMWA_BORDER_COLOR: u32 = 34;
    const DWMSBT_NONE: u32 = 1;
    const DWMSBT_TRANSIENTWINDOW: u32 = 3;
    const DWMNCRP_USEWINDOWSTYLE: u32 = 0;
    const DWMNCRP_DISABLED: u32 = 1;
    const DWM_COLOR_NONE: u32 = u32::MAX - 1;

    const WCA_ACCENT_POLICY: u32 = 19;
    const ACCENT_DISABLED: u32 = 0;
    const ACCENT_ENABLE_BLURBEHIND: u32 = 3;
    const ACCENT_ENABLE_ACRYLICBLURBEHIND: u32 = 4;

    #[repr(C)]
    struct DwmMargins {
        left: i32,
        right: i32,
        top: i32,
        bottom: i32,
    }

    #[repr(C)]
    struct AccentPolicy {
        state: u32,
        flags: u32,
        gradient_color: u32,
        animation_id: u32,
    }

    #[repr(C)]
    struct WindowCompositionAttributeData {
        attribute: u32,
        data: *mut c_void,
        size: usize,
    }

    type SetWindowCompositionAttributeFn = unsafe extern "system" fn(
        *mut c_void,
        *mut WindowCompositionAttributeData,
    ) -> i32;
    type FarProc = unsafe extern "system" fn() -> isize;

    static NATIVE_FRAME_ACTIVE: AtomicBool = AtomicBool::new(false);
    // Native non-client rendering must follow decoration ownership, not the
    // decorative egui frame. An undecorated window still needs resize styles,
    // but DWM must not paint a native border/caption beneath its client surface.
    static NATIVE_DECORATIONS_ENABLED: AtomicBool = AtomicBool::new(false);
    // DWM non-client painting follows the actual decoration owner. Windows
    // OS-managed mode uses the complete native frame; application-managed
    // mode suppresses native rendering for its transparent client surface.
    static DWM_NONCLIENT_RENDERING_ALLOWED: AtomicBool = AtomicBool::new(false);
    // Keep the requested backdrop separate from whether the last API call
    // succeeded, so mode transitions can retry/reapply the material.
    static BACKDROP_REQUESTED: AtomicBool = AtomicBool::new(false);
    // Do not guess the startup decoration state from a default bool. The first
    // shadow refresh can happen before the deferred Winit decoration command is
    // applied; changing DWM policy in that gap causes a one-frame frame flash.
    static NATIVE_DECORATIONS_INITIALIZED: AtomicBool = AtomicBool::new(false);
    static NATIVE_FRAME_CORNER_RADIUS: AtomicU32 = AtomicU32::new(0);
    static NATIVE_ROUNDING_PREFERENCE: AtomicBool = AtomicBool::new(false);
    // Native DWM/HRGN state is updated from the frame renderer. Cache every
    // applied value so we never reconfigure the HWND on every egui frame; doing
    // so can make DWM briefly show the old non-client frame behind the client.
    // 0 = DWM corner API not tested, 1 = supported, 2 = unavailable.
    static DWM_CORNER_API_STATE: AtomicU8 = AtomicU8::new(0);
    static LAST_DWM_CORNER_PREFERENCE: AtomicU8 = AtomicU8::new(u8::MAX);
    static LAST_WINDOW_REGION_KEY: AtomicU64 = AtomicU64::new(u64::MAX);
    static LAST_WINDOW_REGION_RADIUS: AtomicU32 = AtomicU32::new(u32::MAX);
    static LAST_SHADOW_STATE_KEY: AtomicU64 = AtomicU64::new(u64::MAX);
    static LAST_SHADOW_ACTIVE: AtomicBool = AtomicBool::new(false);
    // 0 = DWM transitions enabled, 1 = forced disabled, u8::MAX = unknown.
    static LAST_DWM_TRANSITION_POLICY: AtomicU8 = AtomicU8::new(u8::MAX);
    // Snapshot only the style bits this backend overrides. Restoring those bits
    // is safer than OR-ing caption styles into a WS_POPUP window, which can
    // produce a hybrid overlapped/popup HWND after switching ownership modes.
    static WINIT_STYLE_BASELINE: AtomicIsize = AtomicIsize::new(isize::MIN);

    #[link(name = "dwmapi")]
    unsafe extern "system" {
        fn DwmSetWindowAttribute(
            hwnd: *mut c_void,
            dw_attribute: u32,
            pv_attribute: *const c_void,
            cb_attribute: u32,
        ) -> i32;
        fn DwmExtendFrameIntoClientArea(hwnd: *mut c_void, margins: *const DwmMargins) -> i32;
    }

    #[repr(C)]
    struct WinRect {
        left: i32,
        top: i32,
        right: i32,
        bottom: i32,
    }

    #[link(name = "user32")]
    unsafe extern "system" {
        fn GetWindowRect(hwnd: *mut c_void, rect: *mut WinRect) -> i32;
        fn SetWindowRgn(hwnd: *mut c_void, region: *mut c_void, redraw: i32) -> i32;
    }

    // SetWindowCompositionAttribute is an undocumented User32 export and is
    // intentionally resolved at runtime. Some MSVC import libraries do not
    // provide an import thunk for it, which otherwise causes LNK2019.
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetModuleHandleW(module_name: *const u16) -> *mut c_void;
        fn GetProcAddress(
            module: *mut c_void,
            proc_name: *const u8,
        ) -> Option<FarProc>;
    }

    #[link(name = "gdi32")]
    unsafe extern "system" {
        fn CreateRoundRectRgn(left: i32, top: i32, right: i32, bottom: i32, ellipse_width: i32, ellipse_height: i32) -> *mut c_void;
        fn DeleteObject(object: *mut c_void) -> i32;
    }

    fn set_accent_state(hwnd: *mut c_void, state: u32) -> bool {
        let mut policy = AccentPolicy {
            state,
            flags: 2,
            // Subtle neutral acrylic tint. The egui frame retains control of
            // its visible RGB/alpha; this tint only seeds the DWM material.
            gradient_color: 0xCC20_2020,
            animation_id: 0,
        };
        let mut data = WindowCompositionAttributeData {
            attribute: WCA_ACCENT_POLICY,
            data: (&mut policy as *mut AccentPolicy).cast(),
            size: std::mem::size_of::<AccentPolicy>(),
        };
        // SAFETY: user32.dll is loaded in every normal Windows GUI process.
        // The symbol is optional and is only called when GetProcAddress finds it.
        let user32_name: [u16; 11] = [
            b'u' as u16, b's' as u16, b'e' as u16, b'r' as u16,
            b'3' as u16, b'2' as u16, b'.' as u16, b'd' as u16,
            b'l' as u16, b'l' as u16, 0,
        ];
        let set_attribute = unsafe {
            let module = GetModuleHandleW(user32_name.as_ptr());
            if module.is_null() {
                return false;
            }
            GetProcAddress(module, b"SetWindowCompositionAttribute\0".as_ptr())
        };
        let Some(proc) = set_attribute else {
            return false;
        };
        // GetProcAddress returns FARPROC (a generic function pointer); the
        // exported symbol's actual signature is declared above.
        let set_attribute: SetWindowCompositionAttributeFn = unsafe {
            std::mem::transmute(proc)
        };
        unsafe { set_attribute(hwnd, &mut data) != 0 }
    }

    fn extend_dwm_frame(hwnd: *mut c_void, enabled: bool) -> bool {
        let margins = if enabled {
            DwmMargins { left: -1, right: -1, top: -1, bottom: -1 }
        } else {
            DwmMargins { left: 0, right: 0, top: 0, bottom: 0 }
        };
        unsafe { DwmExtendFrameIntoClientArea(hwnd, &margins) >= 0 }
    }

    pub(super) fn set_enabled(enabled: bool) -> bool {
        BACKDROP_REQUESTED.store(enabled, Ordering::Relaxed);
        let hwnd = MAIN_HWND.load(Ordering::Relaxed) as *mut c_void;
        if hwnd.is_null() {
            return false;
        }

        if !enabled {
            let backdrop = DWMSBT_NONE;
            unsafe {
                let _ = DwmSetWindowAttribute(
                    hwnd,
                    DWMWA_SYSTEMBACKDROP_TYPE,
                    &backdrop as *const u32 as *const c_void,
                    std::mem::size_of::<u32>() as u32,
                );
            }
            let _ = set_accent_state(hwnd, ACCENT_DISABLED);
            set_dwm_border_for_current_mode(hwnd);
            return false;
        }

        // Use the supported DWM system backdrop in both decoration modes.
        // DWMSBT_TRANSIENTWINDOW is Desktop Acrylic and covers the entire HWND,
        // including the client area. Do not set DWMSBT_NONE for a borderless
        // HWND and then rely on the legacy Accent API: Windows 11 can cancel
        // that legacy Acrylic during DirectComposition presentation, leaving
        // the transparent client with no frost effect.
        let backdrop = DWMSBT_TRANSIENTWINDOW;
        let dwm_result = unsafe {
            DwmSetWindowAttribute(
                hwnd,
                DWMWA_SYSTEMBACKDROP_TYPE,
                &backdrop as *const u32 as *const c_void,
                std::mem::size_of::<u32>() as u32,
            )
        };
        if dwm_result >= 0 {
            // Avoid two independent material providers fighting over the same
            // redirected surface. DWM owns the material on Windows 11.
            let _ = set_accent_state(hwnd, ACCENT_DISABLED);
            set_dwm_border_for_current_mode(hwnd);
            return true;
        }

        // Windows 10 and Windows 11 builds predating DWMSBT_TRANSIENTWINDOW
        // fall back to the legacy Accent Acrylic API. This branch is reached
        // only when the supported DWM system-backdrop attribute is unavailable.
        let active = set_accent_state(hwnd, ACCENT_ENABLE_ACRYLICBLURBEHIND)
            || set_accent_state(hwnd, ACCENT_ENABLE_BLURBEHIND);
        set_dwm_border_for_current_mode(hwnd);
        active
    }

    fn set_window_transitions_for_decoration_mode(hwnd: *mut c_void, native_decorations: bool) {
        // DWM's activation transition can flash a borderless transparent HWND
        // while it changes its active/inactive visual state. The application
        // keeps a stable client surface, so disable those transitions only
        // while it owns the window frame. Restore the OS default when Windows
        // owns the complete native frame.
        let policy = u8::from(!native_decorations);
        if LAST_DWM_TRANSITION_POLICY.load(Ordering::Relaxed) == policy {
            return;
        }
        let forced_disabled = if native_decorations { 0_i32 } else { 1_i32 };
        let applied = unsafe {
            DwmSetWindowAttribute(
                hwnd,
                DWMWA_TRANSITIONS_FORCEDISABLED,
                &forced_disabled as *const i32 as *const c_void,
                std::mem::size_of::<i32>() as u32,
            ) >= 0
        };
        if applied {
            LAST_DWM_TRANSITION_POLICY.store(policy, Ordering::Relaxed);
        }
    }

    /// Decoration/style changes can reset composition attributes. Reapply the
    /// user's current backdrop request after Winit and our native style updates
    /// have both completed.
    pub(super) fn refresh_backdrop_after_decoration_change() -> bool {
        let requested = BACKDROP_REQUESTED.load(Ordering::Relaxed);
        let active = set_enabled(requested);
        let hwnd = MAIN_HWND.load(Ordering::Relaxed) as *mut c_void;
        if !hwnd.is_null() {
            // Some Windows builds restore the accent border when the backdrop
            // is re-applied. Reassert the border policy for the current owner:
            // native Windows border for OS-managed mode, no border for app mode.
            set_dwm_border_for_current_mode(hwnd);
        }
        active
    }

    fn set_dwm_border_for_current_mode(hwnd: *mut c_void) {
        // Preserve Windows' own border when it owns window decorations. Only
        // suppress the DWM outline for application-managed, borderless windows.
        // Before the first decoration transition, leave the OS default alone
        // rather than briefly hiding the border of an initially decorated HWND.
        if !NATIVE_DECORATIONS_INITIALIZED.load(Ordering::Relaxed) {
            return;
        }
        let border_color = if NATIVE_DECORATIONS_ENABLED.load(Ordering::Relaxed) {
            DWM_COLOR_DEFAULT
        } else {
            DWM_COLOR_NONE
        };
        unsafe {
            let _ = DwmSetWindowAttribute(
                hwnd,
                DWMWA_BORDER_COLOR,
                &border_color as *const u32 as *const c_void,
                std::mem::size_of::<u32>() as u32,
            );
        }
    }

    pub(super) fn set_window_shape(enabled: bool) {
        NATIVE_ROUNDING_PREFERENCE.store(enabled, Ordering::Relaxed);
        apply_effective_window_shape(enabled);
    }

    fn apply_effective_window_shape(enabled: bool) {
        let hwnd = MAIN_HWND.load(Ordering::Relaxed) as *mut c_void;
        if hwnd.is_null() {
            return;
        }

        // DWMWCP_ROUND = 2, DWMWCP_DONOTROUND = 1. Probe the DWM API once,
        // then only send an attribute when its requested value changes. On
        // Windows 11 DWM owns the corner clipping, so do not repeatedly call
        // SetWindowRgn(hwnd, NULL): that resets the window region and can cause
        // a visible rectangular frame to flash behind the rounded client.
        // Let DWM choose its normal Windows 11 corner treatment whenever the
        // OS owns decorations. Explicit round/square preferences are only for
        // the application's borderless surface.
        let native_decorations = NATIVE_DECORATIONS_ENABLED.load(Ordering::Relaxed);
        let preference = if native_decorations {
            0_u8 // DWMWCP_DEFAULT
        } else if enabled {
            2_u8 // DWMWCP_ROUND
        } else {
            1_u8 // DWMWCP_DONOTROUND
        };
        let api_state = DWM_CORNER_API_STATE.load(Ordering::Relaxed);
        if api_state != 2 {
            let previous = LAST_DWM_CORNER_PREFERENCE.load(Ordering::Relaxed);
            if api_state == 0 || previous != preference {
                let native_preference = u32::from(preference);
                let result = unsafe {
                    DwmSetWindowAttribute(
                        hwnd,
                        DWMWA_WINDOW_CORNER_PREFERENCE,
                        &native_preference as *const u32 as *const c_void,
                        std::mem::size_of::<u32>() as u32,
                    )
                };
                if result >= 0 {
                    DWM_CORNER_API_STATE.store(1, Ordering::Relaxed);
                    LAST_DWM_CORNER_PREFERENCE.store(preference, Ordering::Relaxed);
                    // DWM's transparent border is disabled once, alongside the
                    // first successful corner request. The compositor shadow
                    // remains owned by DWM and stays outside the HWND.
                    set_dwm_border_for_current_mode(hwnd);
                    return;
                }
                DWM_CORNER_API_STATE.store(2, Ordering::Relaxed);
            } else if api_state == 1 {
                return;
            }
        } else if DWM_CORNER_API_STATE.load(Ordering::Relaxed) == 1 {
            return;
        }

        // Windows 8/10 fallback. HRGN is only replaced when the effective
        // radius or outer window dimensions change; it is not recreated every
        // frame. This also keeps the resize-time region matched to the HWND.
        let radius = if NATIVE_DECORATIONS_ENABLED.load(Ordering::Relaxed) {
            0
        } else if NATIVE_FRAME_ACTIVE.load(Ordering::Relaxed) {
            NATIVE_FRAME_CORNER_RADIUS.load(Ordering::Relaxed)
        } else if NATIVE_ROUNDING_PREFERENCE.load(Ordering::Relaxed) {
            8
        } else {
            0
        };
        let _ = apply_native_window_region(hwnd, radius);
    }

    fn apply_native_window_region(hwnd: *mut c_void, radius: u32) -> bool {
        let mut rect = WinRect { left: 0, top: 0, right: 0, bottom: 0 };
        if unsafe { GetWindowRect(hwnd, &mut rect) } == 0 {
            return false;
        }
        let width = (rect.right - rect.left).max(0) as u32;
        let height = (rect.bottom - rect.top).max(0) as u32;
        if width == 0 || height == 0 {
            return false;
        }
        let radius = radius.min(width.min(height) / 2);
        let key = (u64::from(width) << 32)
            | (u64::from(height.min(u16::MAX as u32)) << 16)
            | u64::from(radius.min(u16::MAX as u32));
        if LAST_WINDOW_REGION_KEY.load(Ordering::Relaxed) == key {
            return true;
        }

        // A zero-radius fallback needs no HRGN when the window was already
        // rectangular. Just update the geometry cache while resizing.
        let previous_radius = LAST_WINDOW_REGION_RADIUS.load(Ordering::Relaxed);
        if radius == 0 && previous_radius == 0 {
            LAST_WINDOW_REGION_KEY.store(key, Ordering::Relaxed);
            return true;
        }

        let region = if radius == 0 {
            std::ptr::null_mut()
        } else {
            unsafe {
                CreateRoundRectRgn(
                    0,
                    0,
                    width.min(i32::MAX as u32) as i32 + 1,
                    height.min(i32::MAX as u32) as i32 + 1,
                    (radius.saturating_mul(2)).min(i32::MAX as u32) as i32,
                    (radius.saturating_mul(2)).min(i32::MAX as u32) as i32,
                )
            }
        };
        if radius > 0 && region.is_null() {
            return false;
        }
        let applied = unsafe { SetWindowRgn(hwnd, region, 1) != 0 };
        if !applied && !region.is_null() {
            unsafe { let _ = DeleteObject(region); }
        }
        if applied {
            LAST_WINDOW_REGION_KEY.store(key, Ordering::Relaxed);
            LAST_WINDOW_REGION_RADIUS.store(radius, Ordering::Relaxed);
        }
        applied
    }

    pub(super) fn set_frame_corner_radius(frame_active: bool, radius: f64) {
        NATIVE_FRAME_ACTIVE.store(frame_active, Ordering::Relaxed);
        let radius = radius.max(0.0).round() as u32;
        NATIVE_FRAME_CORNER_RADIUS.store(radius, Ordering::Relaxed);
        let rounded = if frame_active {
            radius > 0
        } else {
            NATIVE_ROUNDING_PREFERENCE.load(Ordering::Relaxed)
        };
        // This is called from the per-frame UI pass. The shape function caches
        // DWM state and only updates an HRGN when size/radius actually changes.
        apply_effective_window_shape(rounded);
    }

    pub(super) fn set_shadow_enabled(enabled: bool, corner_radius: u8) -> bool {
        let hwnd = MAIN_HWND.load(Ordering::Relaxed) as *mut c_void;
        if hwnd.is_null() {
            return false;
        }

        // Winit creates the HWND before our runtime decoration policy is applied.
        // Leave DWM's initial style untouched until the matching decoration mode
        // has completed its deferred application on the next UI frame.
        if !NATIVE_DECORATIONS_INITIALIZED.load(Ordering::Relaxed) {
            return false;
        }

        let frame_active = NATIVE_FRAME_ACTIVE.load(Ordering::Relaxed);
        let native_decorations_enabled =
            NATIVE_DECORATIONS_ENABLED.load(Ordering::Relaxed);
        let allow_nonclient_rendering =
            DWM_NONCLIENT_RENDERING_ALLOWED.load(Ordering::Relaxed);
        let state_key = ((if frame_active { 1_u64 } else { 0 }) << 42)
            | ((if native_decorations_enabled { 1_u64 } else { 0 }) << 41)
            | ((if allow_nonclient_rendering { 1_u64 } else { 0 }) << 40)
            | ((if enabled { 1_u64 } else { 0 }) << 32)
            | u64::from(corner_radius);
        if LAST_SHADOW_STATE_KEY.load(Ordering::Relaxed) == state_key {
            return LAST_SHADOW_ACTIVE.load(Ordering::Relaxed);
        }

        // A transparent custom client must not have DWM paint the native
        // non-client frame underneath it. In particular, DWMNCRP_ENABLED was
        // forcing the caption/frame renderer back on, which is visible through
        // this application's transparent client surface and looks like a
        // second window behind the real one. Keep WS_THICKFRAME for native
        // resize/Aero Snap behavior, but suppress non-client rendering whenever
        // the application owns the undecorated client surface—even if its
        // optional decorative parent frame is currently disabled.
        let policy = if allow_nonclient_rendering {
            DWMNCRP_USEWINDOWSTYLE
        } else {
            DWMNCRP_DISABLED
        };
        let policy_applied = unsafe {
            DwmSetWindowAttribute(
                hwnd,
                DWMWA_NCRENDERING_POLICY,
                &policy as *const u32 as *const c_void,
                std::mem::size_of::<u32>() as u32,
            ) >= 0
        };

        // DwmExtendFrameIntoClientArea is deliberately not used for the
        // application-managed surface: Microsoft's DWM documentation states
        // that disabling non-client rendering also disables this extension.
        // The Windows 10 accent policy / Windows 11 system-backdrop attribute
        // provide the client-area material without exposing a native frame.
        let _ = extend_dwm_frame(hwnd, false);
        set_dwm_border_for_current_mode(hwnd);
        apply_effective_window_shape(if frame_active {
            corner_radius > 0
        } else {
            NATIVE_ROUNDING_PREFERENCE.load(Ordering::Relaxed)
        });

        // `enabled` records the desired outer shadow state. DWM decides whether
        // a shadow is available for the current frame policy; importantly, we
        // do not re-enable non-client rendering merely to force a shadow,
        // because doing so reintroduces the duplicate frame beneath the client.
        let active = enabled && policy_applied && native_decorations_enabled;
        LAST_SHADOW_ACTIVE.store(active, Ordering::Relaxed);
        LAST_SHADOW_STATE_KEY.store(state_key, Ordering::Relaxed);
        active
    }

    pub(super) fn reset_cached_window_state() {
        LAST_DWM_CORNER_PREFERENCE.store(u8::MAX, Ordering::Relaxed);
        LAST_WINDOW_REGION_KEY.store(u64::MAX, Ordering::Relaxed);
        LAST_WINDOW_REGION_RADIUS.store(u32::MAX, Ordering::Relaxed);
        LAST_SHADOW_STATE_KEY.store(u64::MAX, Ordering::Relaxed);
        LAST_SHADOW_ACTIVE.store(false, Ordering::Relaxed);
        LAST_DWM_TRANSITION_POLICY.store(u8::MAX, Ordering::Relaxed);
        NATIVE_DECORATIONS_ENABLED.store(false, Ordering::Relaxed);
        DWM_NONCLIENT_RENDERING_ALLOWED.store(false, Ordering::Relaxed);
        NATIVE_DECORATIONS_INITIALIZED.store(false, Ordering::Relaxed);
        WINIT_STYLE_BASELINE.store(isize::MIN, Ordering::Relaxed);
    }

    pub(super) fn set_application_frame_decorations() {
        NATIVE_DECORATIONS_ENABLED.store(false, Ordering::Relaxed);
        DWM_NONCLIENT_RENDERING_ALLOWED.store(false, Ordering::Relaxed);
        NATIVE_DECORATIONS_INITIALIZED.store(true, Ordering::Relaxed);
        let hwnd = MAIN_HWND.load(Ordering::Relaxed) as *mut c_void;
        if hwnd.is_null() {
            return;
        }
        // Application-managed mode intentionally removes the complete native
        // caption/border. Keep WS_THICKFRAME for Win32 resize tracking and Aero
        // Snap; suppress DWM non-client rendering so it cannot paint a legacy
        // frame underneath the transparent egui client surface.
        capture_winit_style(hwnd);
        unsafe {
            let current = GetWindowLongPtrW(hwnd, GWL_STYLE);
            let application_managed = (current
                & !(WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX | WS_MAXIMIZEBOX | WS_BORDER))
                | WS_THICKFRAME;
            if application_managed != current {
                let _ = SetWindowLongPtrW(hwnd, GWL_STYLE, application_managed);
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

            let policy = DWMNCRP_DISABLED;
            let _ = DwmSetWindowAttribute(
                hwnd,
                DWMWA_NCRENDERING_POLICY,
                &policy as *const u32 as *const c_void,
                std::mem::size_of::<u32>() as u32,
            );
            let no_border = DWM_COLOR_NONE;
            let _ = DwmSetWindowAttribute(
                hwnd,
                DWMWA_BORDER_COLOR,
                &no_border as *const u32 as *const c_void,
                std::mem::size_of::<u32>() as u32,
            );
        }

        // Do not extend DWM's native frame into the client. The app supplies
        // its own glass/acrylic material through set_enabled().
        let _ = extend_dwm_frame(hwnd, false);
        set_window_transitions_for_decoration_mode(hwnd, false);
        LAST_SHADOW_STATE_KEY.store(u64::MAX, Ordering::Relaxed);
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

    const WINDOW_STYLE_OVERRIDE_MASK: isize =
        WS_BORDER | WS_CAPTION | WS_THICKFRAME | WS_SYSMENU | WS_MINIMIZEBOX | WS_MAXIMIZEBOX;

    fn capture_winit_style(hwnd: *mut c_void) {
        let style = unsafe { GetWindowLongPtrW(hwnd, GWL_STYLE) };
        WINIT_STYLE_BASELINE.store(style & WINDOW_STYLE_OVERRIDE_MASK, Ordering::Relaxed);
    }

    fn restore_winit_style(hwnd: *mut c_void) {
        let baseline = WINIT_STYLE_BASELINE.swap(isize::MIN, Ordering::Relaxed);
        if baseline == isize::MIN {
            return;
        }
        unsafe {
            let current = GetWindowLongPtrW(hwnd, GWL_STYLE);
            let restored = (current & !WINDOW_STYLE_OVERRIDE_MASK) | baseline;
            if restored != current {
                let _ = SetWindowLongPtrW(hwnd, GWL_STYLE, restored);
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

    pub(super) fn restore_default_decorations(
        winit_style_changed: bool,
        native_decorations_enabled: bool,
    ) {
        NATIVE_DECORATIONS_ENABLED.store(native_decorations_enabled, Ordering::Relaxed);
        DWM_NONCLIENT_RENDERING_ALLOWED.store(native_decorations_enabled, Ordering::Relaxed);
        NATIVE_DECORATIONS_INITIALIZED.store(true, Ordering::Relaxed);
        let hwnd = MAIN_HWND.load(Ordering::Relaxed) as *mut c_void;
        if hwnd.is_null() {
            return;
        }
        // Winit owns style changes whenever the Decorations boolean changed.
        // If the boolean did not change, restore the saved Winit style bits from
        // an earlier application-managed transition, if one exists.
        if winit_style_changed {
            WINIT_STYLE_BASELINE.store(isize::MIN, Ordering::Relaxed);
        } else {
            restore_winit_style(hwnd);
        }
        let _ = extend_dwm_frame(hwnd, false);
        unsafe {
            // Native-decorated windows use the complete Windows non-client
            // frame. Borderless application-managed windows keep DWM's
            // non-client renderer disabled so no legacy frame can appear under
            // the transparent client surface.
            let policy = if native_decorations_enabled {
                DWMNCRP_USEWINDOWSTYLE
            } else {
                DWMNCRP_DISABLED
            };
            let _ = DwmSetWindowAttribute(
                hwnd,
                DWMWA_NCRENDERING_POLICY,
                &policy as *const u32 as *const c_void,
                std::mem::size_of::<u32>() as u32,
            );
        }
        set_dwm_border_for_current_mode(hwnd);
        apply_effective_window_shape(false);
        set_window_transitions_for_decoration_mode(hwnd, native_decorations_enabled);
        LAST_SHADOW_STATE_KEY.store(u64::MAX, Ordering::Relaxed);
    }
}

#[cfg(target_os = "macos")]
mod macos_backdrop {
    use super::MAIN_NS_VIEW;
    use std::ffi::{c_char, c_void};
    use std::mem;
    use std::sync::atomic::{AtomicBool, AtomicU32, AtomicUsize, Ordering};

    type Obj = *mut c_void;
    type Sel = *mut c_void;

    static CONTENT_VIEW: AtomicUsize = AtomicUsize::new(0);
    static EFFECT_VIEW: AtomicUsize = AtomicUsize::new(0);
    static NATIVE_WINDOW_ROUNDING: AtomicBool = AtomicBool::new(true);
    static NATIVE_FRAME_ACTIVE: AtomicBool = AtomicBool::new(false);
    static NATIVE_FRAME_CORNER_RADIUS: AtomicU32 = AtomicU32::new(0);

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

    unsafe fn send_void(receiver: Obj, name: &'static [u8]) {
        if receiver.is_null() {
            return;
        }
        let function: unsafe extern "C" fn(Obj, Sel) =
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
            send_void_bool(effect, b"setWantsLayer:\0", true);
            // FullScreenUI is AppKit's least-tinted semantic backdrop material.
            // BehindWindow is necessary to blur the desktop behind this view;
            // the effect view itself remains clipped to the app's rounded client
            // surface, while NSWindow renders its shadow outside that surface.
            send_void_usize(effect, b"setMaterial:\0", 15); // FullScreenUI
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
            apply_current_window_shape(effect);

            let content = CONTENT_VIEW.load(Ordering::Relaxed) as Obj;
            let layer = if content.is_null() {
                std::ptr::null_mut()
            } else {
                send_object(content, b"layer\0")
            };
            if enabled {
                send_void_usize(effect, b"setMaterial:\0", 15); // FullScreenUI
                send_void_usize(effect, b"setBlendingMode:\0", 0); // BehindWindow
                send_void_usize(effect, b"setState:\0", 1);
                send_void_bool(window, b"setOpaque:\0", false);
                let clear = color(b"NSColor\0", b"clearColor\0");
                send_void_object(window, b"setBackgroundColor:\0", clear);
                if !layer.is_null() {
                    send_void_bool(layer, b"setOpaque:\0", false);
                }
            } else {
                // Keep the wrapper in the hierarchy but stop drawing a desktop
                // backdrop. The ordinary opaque window background is restored.
                send_void_usize(effect, b"setMaterial:\0", 0); // AppearanceBased
                send_void_usize(effect, b"setBlendingMode:\0", 0); // BehindWindow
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

    fn current_window_corner_radius() -> f64 {
        if NATIVE_FRAME_ACTIVE.load(Ordering::Relaxed) {
            f64::from(NATIVE_FRAME_CORNER_RADIUS.load(Ordering::Relaxed))
        } else if NATIVE_WINDOW_ROUNDING.load(Ordering::Relaxed) {
            10.0
        } else {
            0.0
        }
    }

    fn apply_current_window_shape(view: Obj) {
        if view.is_null() {
            return;
        }
        unsafe {
            // The NSWindow shadow is rendered by WindowServer outside the
            // client surface. Its enabled state is owned by set_shadow_enabled;
            // do not force it on here, or a later radius update could undo the
            // user's shadow preference.
            let window = send_object(view, b"window\0");
            send_void_bool(view, b"setWantsLayer:\0", true);
            let layer = send_object(view, b"layer\0");
            if !layer.is_null() {
                let radius = current_window_corner_radius();
                send_void_bool(layer, b"setMasksToBounds:\0", radius > 0.0);
                let function: unsafe extern "C" fn(Obj, Sel, f64) =
                    mem::transmute(objc_msgSend as *const ());
                function(layer, selector(b"setCornerRadius:\0"), radius);
            }
            // AppKit caches the native shadow; explicitly refresh it after the
            // layer mask changes so its contour follows the current frame radius.
            send_void(window, b"invalidateShadow\0");
        }
    }

    pub(super) fn set_frame_corner_radius(frame_active: bool, radius: f64) {
        let radius = radius.max(0.0).round() as u32;
        let previous_active = NATIVE_FRAME_ACTIVE.swap(frame_active, Ordering::Relaxed);
        let previous_radius = NATIVE_FRAME_CORNER_RADIUS.swap(radius, Ordering::Relaxed);
        if previous_active == frame_active && previous_radius == radius {
            return;
        }
        let effect = EFFECT_VIEW.load(Ordering::Relaxed) as Obj;
        let view = if effect.is_null() {
            MAIN_NS_VIEW.load(Ordering::Relaxed) as Obj
        } else {
            effect
        };
        if !view.is_null() {
            // Apply the radius even when native blur is disabled. The root
            // NSView's alpha/layer mask then gives WindowServer a rounded
            // content silhouette for its independently rendered window shadow.
            apply_current_window_shape(view);
        }
    }

    pub(super) fn set_shadow_enabled(enabled: bool, view_handle: usize) -> bool {
        let view = if view_handle != 0 {
            view_handle as Obj
        } else {
            MAIN_NS_VIEW.load(Ordering::Relaxed) as Obj
        };
        if view.is_null() {
            return false;
        }
        unsafe {
            let window = send_object(view, b"window\0");
            if window.is_null() {
                return false;
            }
            // Keep the OS's normal shadow for native-decorated windows. For a
            // custom frame, enable/disable the external WindowServer shadow.
            let frame_active = NATIVE_FRAME_ACTIVE.load(Ordering::Relaxed);
            send_void_bool(window, b"setHasShadow:\0", !frame_active || enabled);
        }
        NATIVE_FRAME_ACTIVE.load(Ordering::Relaxed) && enabled
    }

    pub(super) fn set_window_shape(enabled: bool, view_handle: usize) {
        NATIVE_WINDOW_ROUNDING.store(enabled, Ordering::Relaxed);
        if view_handle == 0 {
            return;
        }
        if !NATIVE_FRAME_ACTIVE.load(Ordering::Relaxed) {
            apply_current_window_shape(view_handle as Obj);
        }
    }
}

#[cfg(target_os = "linux")]
mod wayland_backdrop;

#[cfg(all(test, target_os = "windows"))]
mod windows_decoration_tests {
    #[test]
    fn windows_uses_full_native_decorations_in_os_managed_mode() {
        // A captionless WS_THICKFRAME window produces a legacy frame on current
        // Windows releases, so the app must use the normal native decoration.
        assert!(!super::supports_frame_only_window_decorations());
    }
}
