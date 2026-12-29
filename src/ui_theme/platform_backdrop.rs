//! Best-effort native window backdrop effects.
//!
//! On Windows 11 this requests the DWM transient-window backdrop (the acrylic-like
//! system material). On macOS it wraps the eframe content view in an AppKit
//! `NSVisualEffectView`. On Wayland it requests compositor blur through
//! `ext-background-effect-v1` when the compositor advertises that protocol.

use raw_window_handle::{RawDisplayHandle, RawWindowHandle};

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
// Encodes requested rounding (bit 0) and maximized/fullscreen state (bit 1).
// u8::MAX means no platform state has been applied yet.
static LAST_NATIVE_WINDOW_SHAPE: AtomicU8 = AtomicU8::new(u8::MAX);

fn native_window_shape_state_key(enabled: bool, maximized_or_fullscreen: bool) -> u8 {
    u8::from(enabled) | (u8::from(maximized_or_fullscreen) << 1)
}

#[cfg(test)]
mod native_window_shape_state_tests {
    use super::native_window_shape_state_key;

    #[test]
    fn shape_cache_distinguishes_maximized_state_from_user_preference() {
        assert_ne!(
            native_window_shape_state_key(true, false),
            native_window_shape_state_key(true, true),
        );
        assert_ne!(
            native_window_shape_state_key(false, false),
            native_window_shape_state_key(false, true),
        );
        assert_ne!(
            native_window_shape_state_key(true, false),
            native_window_shape_state_key(false, false),
        );
    }
}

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

/// Whether see-through pixels are actually blended with what is behind the
/// window. X11 without a compositing manager ignores alpha, so translucent
/// colors would simply come out darker, towards black.
pub fn surface_can_be_translucent() -> bool {
    #[cfg(target_os = "linux")]
    {
        x11_effects::compositor_available()
    }
    #[cfg(not(target_os = "linux"))]
    {
        true
    }
}

/// Update the native compositor blur area in window-local egui points.
/// `points_to_surface` converts egui points to native surface coordinates and
/// `pixels_per_point` to physical pixels, which X11 window shapes are measured in.
pub fn set_blur_region(
    rect: eframe::egui::Rect,
    corner_radius: eframe::egui::CornerRadius,
    points_to_surface: f32,
    pixels_per_point: f32,
    custom_frame_active: bool,
    maximized_or_fullscreen: bool,
) {
    #[cfg(target_os = "linux")]
    {
        let radii = [
            corner_radius.nw as f32,
            corner_radius.ne as f32,
            corner_radius.sw as f32,
            corner_radius.se as f32,
        ];
        let _ = maximized_or_fullscreen;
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
                pixels_per_point,
                custom_frame_active,
            );
        }
    }

    #[cfg(target_os = "windows")]
    {
        let _ = (rect, points_to_surface, pixels_per_point);
        windows_backdrop::set_frame_corner_radius(
            custom_frame_active,
            max_corner_radius(corner_radius),
            maximized_or_fullscreen,
        );
    }

    #[cfg(target_os = "macos")]
    {
        let _ = (
            rect,
            points_to_surface,
            pixels_per_point,
            maximized_or_fullscreen,
        );
        macos_backdrop::set_frame_corner_radius(
            custom_frame_active,
            max_corner_radius(corner_radius),
        );
    }

    #[cfg(not(any(target_os = "linux", target_os = "windows", target_os = "macos")))]
    let _ = (
        rect,
        corner_radius,
        points_to_surface,
        pixels_per_point,
        custom_frame_active,
        maximized_or_fullscreen,
    );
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
        let active =
            windows_backdrop::set_shadow_enabled(enabled, max_corner_radius_u8(corner_radii));
        return active;
    }

    #[cfg(target_os = "macos")]
    {
        let _ = (corner_radii, style);
        let active =
            macos_backdrop::set_shadow_enabled(enabled, MAIN_NS_VIEW.load(Ordering::Relaxed));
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
    cfg!(any(
        target_os = "linux",
        target_os = "windows",
        target_os = "macos"
    ))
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
            NativeWindowDecorationMode::Default => windows_backdrop::restore_default_decorations(
                winit_style_changed,
                native_decorations_enabled,
            ),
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

/// Prepare Windows' native window procedure before Winit applies a decoration
/// transition. This ordering is important: the subclass must be active before
/// Winit changes GWL_STYLE, otherwise Windows can briefly paint the legacy
/// non-client frame during the transition.
pub fn prepare_native_window_decoration_mode(
    mode: NativeWindowDecorationMode,
    native_decorations_enabled: bool,
) {
    #[cfg(target_os = "windows")]
    windows_backdrop::prepare_decoration_mode(mode, native_decorations_enabled);

    #[cfg(not(target_os = "windows"))]
    let _ = (mode, native_decorations_enabled);
}

/// Keep the application-managed Windows non-client subclass installed. The
/// check is cheap and does not recalculate the native frame on each UI pass.
pub fn maintain_native_window_decorations() {
    #[cfg(target_os = "windows")]
    windows_backdrop::maintain_application_frame_decorations();
}

/// Publish the custom title bar's maximize-button bounds to Windows so the
/// native non-client hit test can return HTMAXBUTTON and enable Snap Layouts.
/// The rectangle is in egui points relative to the main client area.
pub fn set_native_maximize_button_hit_rect(
    ctx: &eframe::egui::Context,
    rect: Option<eframe::egui::Rect>,
    native_pixels_per_point: f32,
) {
    #[cfg(target_os = "windows")]
    windows_backdrop::set_maximize_button_hit_rect(ctx, rect, native_pixels_per_point);

    #[cfg(not(target_os = "windows"))]
    let _ = (ctx, rect, native_pixels_per_point);
}

/// Publish the custom title bar's caption-control cluster so resize-border
/// hit testing does not steal clicks from its minimize or close buttons.
pub fn set_native_caption_buttons_hit_rect(
    rect: Option<eframe::egui::Rect>,
    native_pixels_per_point: f32,
) {
    #[cfg(target_os = "windows")]
    windows_backdrop::set_caption_buttons_hit_rect(rect, native_pixels_per_point);

    #[cfg(not(target_os = "windows"))]
    let _ = (rect, native_pixels_per_point);
}

/// Whether Windows currently reports the custom maximize caption button as hovered.
/// The OS sends non-client mouse messages for HTMAXBUTTON, not egui's usual client
/// pointer events, so the Windows backend mirrors that state into the caption UI.
pub fn native_maximize_button_hovered() -> bool {
    #[cfg(target_os = "windows")]
    {
        return windows_backdrop::maximize_button_hovered();
    }

    #[cfg(not(target_os = "windows"))]
    {
        false
    }
}

/// Whether the custom maximize caption button is currently held by a native
/// non-client mouse press.
pub fn native_maximize_button_pressed() -> bool {
    #[cfg(target_os = "windows")]
    {
        return windows_backdrop::maximize_button_pressed();
    }

    #[cfg(not(target_os = "windows"))]
    {
        false
    }
}

/// Apply or remove the native effect. Failure is deliberately non-fatal: the
/// result is recorded in `is_active`, and surfaces stay opaque while it is false.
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

/// Re-check an effect that should be on: retry a failed request and notice the
/// system or compositor switching blur off or back on. Call only while wanted.
pub fn refresh() {
    #[cfg(target_os = "linux")]
    set_enabled(true);

    #[cfg(target_os = "windows")]
    if is_active() != windows_backdrop::transparency_effects_enabled() {
        set_enabled(true);
    }

    #[cfg(target_os = "macos")]
    if !is_active() {
        set_enabled(true);
    }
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
///
/// Tell the Windows backend when the HWND is in true fullscreen mode.
/// Unlike ordinary maximization, borderless fullscreen must explicitly opt out
/// of DWM corner rounding so the top corners cover the entire display.
pub fn set_native_window_fullscreen(fullscreen: bool) {
    #[cfg(target_os = "windows")]
    windows_backdrop::set_fullscreen(fullscreen);

    #[cfg(not(target_os = "windows"))]
    let _ = fullscreen;
}

/// Keep the requested DWM preference stable for ordinary maximization. True
/// fullscreen is tracked separately and explicitly disables DWM corner rounding.
/// Windows 8/10 use a manual region fallback, made rectangular in both states.
pub fn set_native_window_shape(enabled: bool, maximized_or_fullscreen: bool) {
    let requested = native_window_shape_state_key(enabled, maximized_or_fullscreen);
    if LAST_NATIVE_WINDOW_SHAPE.swap(requested, Ordering::Relaxed) == requested {
        return;
    }

    #[cfg(target_os = "windows")]
    windows_backdrop::set_window_shape(enabled, maximized_or_fullscreen);

    #[cfg(target_os = "macos")]
    macos_backdrop::set_window_shape(
        enabled && !maximized_or_fullscreen,
        MAIN_NS_VIEW.load(Ordering::Relaxed),
    );

    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    let _ = (enabled, maximized_or_fullscreen);
}

/// Query an explicit OS-reported snapped/arranged state.
///
/// Windows exposes this through User32's `IsWindowArranged` API. Other platforms
/// return false until their windowing backend exposes a native tiled-state signal;
/// no monitor-edge or viewport-size inference is performed.
pub fn is_native_window_arranged() -> bool {
    #[cfg(target_os = "windows")]
    {
        windows_backdrop::is_native_window_arranged()
    }
    #[cfg(not(target_os = "windows"))]
    {
        false
    }
}

static WINDOW_TILED: AtomicBool = AtomicBool::new(false);

/// Record, once per root frame, whether the window is tiled, snapped or
/// vertically maximized. Always false on Wayland, where winit does not expose
/// the tiled state, and on macOS.
pub fn update_window_tiled() {
    #[cfg(target_os = "linux")]
    let tiled = x11_decorations::is_tiled();
    #[cfg(not(target_os = "linux"))]
    let tiled = is_native_window_arranged();
    WINDOW_TILED.store(tiled, Ordering::Relaxed);
}

/// The state recorded by [`update_window_tiled`].
pub fn window_is_tiled() -> bool {
    WINDOW_TILED.load(Ordering::Relaxed)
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
    use std::sync::OnceLock;
    use std::sync::atomic::{
        AtomicBool, AtomicI32, AtomicIsize, AtomicU8, AtomicU32, AtomicU64, AtomicUsize, Ordering,
    };

    const DWM_COLOR_DEFAULT: u32 = u32::MAX;
    static LAST_CAPTION_COLOR: AtomicU32 = AtomicU32::new(u32::MAX - 1);

    // DWMWA_SYSTEMBACKDROP_TYPE (Windows 11 22H2+). Values mirror Microsoft's
    // DWMSYSTEMBACKDROP_TYPE: NONE = 1, TRANSIENTWINDOW (Acrylic-like) = 3.
    const DWMWA_CAPTION_COLOR: u32 = 35;
    const DWMWA_TEXT_COLOR: u32 = 36;
    const DWMWA_SYSTEMBACKDROP_TYPE: u32 = 38;
    const DWMWA_WINDOW_CORNER_PREFERENCE: u32 = 33;
    const DWMWA_BORDER_COLOR: u32 = 34;
    const DWMSBT_NONE: u32 = 1;
    const DWMSBT_TRANSIENTWINDOW: u32 = 3;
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

    type SetWindowCompositionAttributeFn =
        unsafe extern "system" fn(*mut c_void, *mut WindowCompositionAttributeData) -> i32;
    type FarProc = unsafe extern "system" fn() -> isize;
    type IsWindowArrangedFn = unsafe extern "system" fn(*mut c_void) -> i32;

    static NATIVE_FRAME_ACTIVE: AtomicBool = AtomicBool::new(false);
    // Decoration ownership is independent of the decorative egui frame. In
    // application-managed mode a window subclass consumes native non-client
    // layout/paint messages while retaining the resize style for Win32 sizing.
    static NATIVE_DECORATIONS_ENABLED: AtomicBool = AtomicBool::new(false);
    // Keep DWM's one-pixel border suppressed while maximized/fullscreen, even
    // when a backdrop or decoration-mode refresh reapplies the normal policy.
    static NATIVE_WINDOW_MAXIMIZED_OR_FULLSCREEN: AtomicBool = AtomicBool::new(false);
    // Fullscreen is tracked separately from ordinary maximization because
    // Windows 11 may still round a borderless fullscreen HWND with DWMWCP_ROUND.
    static NATIVE_WINDOW_FULLSCREEN: AtomicBool = AtomicBool::new(false);
    // Keep the requested backdrop separate from whether the last API call
    // succeeded, so mode transitions can retry/reapply the material.
    static BACKDROP_REQUESTED: AtomicBool = AtomicBool::new(false);
    // Do not guess the startup decoration state from a default bool. The first
    // backdrop/border request can happen before the deferred Winit decoration
    // command is applied; changing DWM policy in that gap can flash a stale frame.
    static NATIVE_DECORATIONS_INITIALIZED: AtomicBool = AtomicBool::new(false);
    static NATIVE_FRAME_CORNER_RADIUS: AtomicU32 = AtomicU32::new(0);
    static NATIVE_ROUNDING_PREFERENCE: AtomicBool = AtomicBool::new(false);
    // Native DWM/HRGN corner state is updated from the frame renderer. Cache
    // every applied value so the HWND is not reconfigured on every egui frame.
    // 0 = DWM corner API not tested, 1 = supported, 2 = unavailable.
    static DWM_CORNER_API_STATE: AtomicU8 = AtomicU8::new(0);
    static LAST_DWM_CORNER_PREFERENCE: AtomicU8 = AtomicU8::new(u8::MAX);
    static LAST_WINDOW_REGION_KEY: AtomicU64 = AtomicU64::new(u64::MAX);
    static LAST_WINDOW_REGION_RADIUS: AtomicU32 = AtomicU32::new(u32::MAX);
    // Snapshot the original Winit style bits before applying the frameless
    // window-management styles. Switching back restores this exact baseline
    // instead of leaving the HWND with a hybrid style from both modes.
    static WINIT_STYLE_BASELINE: AtomicIsize = AtomicIsize::new(isize::MIN);
    // SetWindowSubclass is installed on the HWND's owning UI thread. The
    // callback filters Winit style changes, supplies the native sizing-border
    // hit tests for the client-drawn frame, and forwards non-client layout/paint
    // to Winit while correcting its documented one-pixel top inset.
    static APPLICATION_FRAME_SUBCLASS_HWND: AtomicUsize = AtomicUsize::new(0);
    // Set only after the app-managed non-client layout has received one
    // SWP_FRAMECHANGED recalculation. Reset before each decoration transition.
    static APPLICATION_FRAME_LAYOUT_APPLIED: AtomicBool = AtomicBool::new(false);
    // The title bar is rendered in the client area, but Windows needs its
    // maximize button exposed as HTMAXBUTTON for the Windows 11 Snap Layouts
    // flyout. Store the client-relative physical-pixel rectangle atomically:
    // WM_NCHITTEST runs on the window thread while egui publishes each frame.
    static MAXIMIZE_BUTTON_HIT_TEST_ACTIVE: AtomicBool = AtomicBool::new(false);
    static MAXIMIZE_BUTTON_LEFT: AtomicI32 = AtomicI32::new(0);
    static MAXIMIZE_BUTTON_TOP: AtomicI32 = AtomicI32::new(0);
    static MAXIMIZE_BUTTON_RIGHT: AtomicI32 = AtomicI32::new(0);
    static MAXIMIZE_BUTTON_BOTTOM: AtomicI32 = AtomicI32::new(0);
    // Keep the other two custom caption controls in client space so native edge
    // hit testing cannot steal their clicks where they touch the top/right edge.
    static CAPTION_BUTTONS_HIT_TEST_ACTIVE: AtomicBool = AtomicBool::new(false);
    static CAPTION_BUTTONS_LEFT: AtomicI32 = AtomicI32::new(0);
    static CAPTION_BUTTONS_TOP: AtomicI32 = AtomicI32::new(0);
    static CAPTION_BUTTONS_RIGHT: AtomicI32 = AtomicI32::new(0);
    static CAPTION_BUTTONS_BOTTOM: AtomicI32 = AtomicI32::new(0);
    // HTMAXBUTTON converts client mouse input into non-client input. Mirror the
    // resulting native hover/press state back into egui so the custom button can
    // still render its normal interactive states.
    static MAXIMIZE_BUTTON_HOVERED: AtomicBool = AtomicBool::new(false);
    // Context::request_repaint is thread-safe. Retain the root context so the
    // native subclass can repaint immediately when WM_NCMOUSEMOVE/LEAVE changes
    // the mirrored caption-button state.
    static MAXIMIZE_BUTTON_REPAINT_CONTEXT: OnceLock<eframe::egui::Context> = OnceLock::new();
    // HTMAXBUTTON converts the usual client click into non-client input. Track
    // that press ourselves so the native caption button is not painted over the
    // app button, while still performing a normal maximize/restore on release.
    static MAXIMIZE_BUTTON_PRESSED: AtomicBool = AtomicBool::new(false);

    #[link(name = "dwmapi")]
    unsafe extern "system" {
        fn DwmSetWindowAttribute(
            hwnd: *mut c_void,
            dw_attribute: u32,
            pv_attribute: *const c_void,
            cb_attribute: u32,
        ) -> i32;
        fn DwmExtendFrameIntoClientArea(hwnd: *mut c_void, margins: *const DwmMargins) -> i32;
        fn DwmDefWindowProc(
            hwnd: *mut c_void,
            message: u32,
            wparam: usize,
            lparam: isize,
            result: *mut isize,
        ) -> i32;
    }

    #[repr(C)]
    struct WinRect {
        left: i32,
        top: i32,
        right: i32,
        bottom: i32,
    }

    #[repr(C)]
    struct WinPoint {
        x: i32,
        y: i32,
    }

    #[repr(C)]
    struct WinTrackMouseEvent {
        cb_size: u32,
        dw_flags: u32,
        hwnd_track: *mut c_void,
        dw_hover_time: u32,
    }

    #[repr(C)]
    struct WinMinMaxInfo {
        reserved: WinPoint,
        max_size: WinPoint,
        max_position: WinPoint,
        min_track_size: WinPoint,
        max_track_size: WinPoint,
    }

    #[link(name = "user32")]
    unsafe extern "system" {
        fn GetWindowRect(hwnd: *mut c_void, rect: *mut WinRect) -> i32;
        fn ScreenToClient(hwnd: *mut c_void, point: *mut WinPoint) -> i32;
        fn GetDpiForWindow(hwnd: *mut c_void) -> u32;
        fn GetSystemMetricsForDpi(index: i32, dpi: u32) -> i32;
        fn SetWindowRgn(hwnd: *mut c_void, region: *mut c_void, redraw: i32) -> i32;
        fn MonitorFromWindow(hwnd: *mut c_void, flags: u32) -> *mut c_void;
        fn GetMonitorInfoW(
            monitor: *mut c_void,
            info: *mut crate::platform::monitors::WindowsMonitorInfoExW,
        ) -> i32;
        fn IsZoomed(hwnd: *mut c_void) -> i32;
        fn ShowWindow(hwnd: *mut c_void, command: i32) -> i32;
        fn SetCapture(hwnd: *mut c_void) -> *mut c_void;
        fn ReleaseCapture() -> i32;
        fn TrackMouseEvent(event_track: *mut WinTrackMouseEvent) -> i32;
    }

    type SubclassProc = unsafe extern "system" fn(
        hwnd: *mut c_void,
        message: u32,
        wparam: usize,
        lparam: isize,
        subclass_id: usize,
        ref_data: usize,
    ) -> isize;

    #[link(name = "comctl32")]
    unsafe extern "system" {
        fn SetWindowSubclass(
            hwnd: *mut c_void,
            subclass_proc: Option<SubclassProc>,
            subclass_id: usize,
            ref_data: usize,
        ) -> i32;
        fn RemoveWindowSubclass(
            hwnd: *mut c_void,
            subclass_proc: Option<SubclassProc>,
            subclass_id: usize,
        ) -> i32;
        fn DefSubclassProc(hwnd: *mut c_void, message: u32, wparam: usize, lparam: isize) -> isize;
    }

    // SetWindowCompositionAttribute is an undocumented User32 export and is
    // intentionally resolved at runtime. Some MSVC import libraries do not
    // provide an import thunk for it, which otherwise causes LNK2019.
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetModuleHandleW(module_name: *const u16) -> *mut c_void;
        fn GetProcAddress(module: *mut c_void, proc_name: *const u8) -> Option<FarProc>;
    }

    #[link(name = "gdi32")]
    unsafe extern "system" {
        fn CreateRoundRectRgn(
            left: i32,
            top: i32,
            right: i32,
            bottom: i32,
            ellipse_width: i32,
            ellipse_height: i32,
        ) -> *mut c_void;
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
            b'u' as u16,
            b's' as u16,
            b'e' as u16,
            b'r' as u16,
            b'3' as u16,
            b'2' as u16,
            b'.' as u16,
            b'd' as u16,
            b'l' as u16,
            b'l' as u16,
            0,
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
        let set_attribute: SetWindowCompositionAttributeFn = unsafe { std::mem::transmute(proc) };
        unsafe { set_attribute(hwnd, &mut data) != 0 }
    }

    fn extend_dwm_frame(hwnd: *mut c_void, enabled: bool) -> bool {
        let margins = if enabled {
            DwmMargins {
                left: -1,
                right: -1,
                top: -1,
                bottom: -1,
            }
        } else {
            DwmMargins {
                left: 0,
                right: 0,
                top: 0,
                bottom: 0,
            }
        };
        unsafe { DwmExtendFrameIntoClientArea(hwnd, &margins) >= 0 }
    }

    /// The user's Settings > Personalization > Colors > Transparency effects.
    /// A missing value means the Windows default, which is on.
    pub(super) fn transparency_effects_enabled() -> bool {
        #[link(name = "advapi32")]
        unsafe extern "system" {
            fn RegGetValueW(
                key: *mut c_void,
                sub_key: *const u16,
                value: *const u16,
                flags: u32,
                value_type: *mut u32,
                data: *mut c_void,
                data_size: *mut u32,
            ) -> i32;
        }
        const HKEY_CURRENT_USER: isize = 0x8000_0001_u32 as i32 as isize;
        const RRF_RT_REG_DWORD: u32 = 0x10;
        let wide = |text: &str| text.encode_utf16().chain(Some(0)).collect::<Vec<u16>>();
        let sub_key = wide(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize");
        let name = wide("EnableTransparency");
        let mut data = 1_u32;
        let mut size = std::mem::size_of::<u32>() as u32;
        // SAFETY: both strings are NUL-terminated and `data` holds `size` bytes.
        let status = unsafe {
            RegGetValueW(
                HKEY_CURRENT_USER as *mut c_void,
                sub_key.as_ptr(),
                name.as_ptr(),
                RRF_RT_REG_DWORD,
                std::ptr::null_mut(),
                (&mut data as *mut u32).cast(),
                &mut size,
            )
        };
        status != 0 || data != 0
    }

    pub(super) fn set_enabled(enabled: bool) -> bool {
        BACKDROP_REQUESTED.store(enabled, Ordering::Relaxed);
        // With "Transparency effects" off, DWM accepts the request but draws no
        // material, so report the effect as unavailable.
        let enabled = enabled && transparency_effects_enabled();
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

    fn set_dwm_border_color(hwnd: *mut c_void, border_color: u32) {
        unsafe {
            let _ = DwmSetWindowAttribute(
                hwnd,
                DWMWA_BORDER_COLOR,
                &border_color as *const u32 as *const c_void,
                std::mem::size_of::<u32>() as u32,
            );
        }
    }

    fn set_dwm_border_for_current_mode(hwnd: *mut c_void) {
        // Preserve Windows' own border when it owns window decorations. Only
        // suppress the DWM outline for application-managed, borderless windows.
        // Before the first decoration transition, leave the OS default alone
        // rather than briefly hiding the border of an initially decorated HWND.
        if !NATIVE_DECORATIONS_INITIALIZED.load(Ordering::Relaxed) {
            return;
        }
        let border_color = if NATIVE_WINDOW_MAXIMIZED_OR_FULLSCREEN.load(Ordering::Relaxed) {
            DWM_COLOR_NONE
        } else if NATIVE_DECORATIONS_ENABLED.load(Ordering::Relaxed) {
            DWM_COLOR_DEFAULT
        } else {
            DWM_COLOR_NONE
        };
        set_dwm_border_color(hwnd, border_color);
    }

    pub(super) fn set_fullscreen(fullscreen: bool) {
        if NATIVE_WINDOW_FULLSCREEN.swap(fullscreen, Ordering::AcqRel) == fullscreen {
            return;
        }

        let hwnd = MAIN_HWND.load(Ordering::Acquire) as *mut c_void;
        if hwnd.is_null() {
            return;
        }

        // Explicitly opt out while fullscreen, then restore the configured
        // native decoration/corner policy when leaving fullscreen. DWM's
        // DWMWCP_ROUND is only a request to round "if appropriate" and can
        // leave borderless fullscreen windows with rounded display corners.
        apply_effective_window_shape(NATIVE_ROUNDING_PREFERENCE.load(Ordering::Relaxed));
    }

    pub(super) fn set_window_shape(enabled: bool, maximized_or_fullscreen: bool) {
        NATIVE_ROUNDING_PREFERENCE.store(enabled, Ordering::Relaxed);
        NATIVE_WINDOW_MAXIMIZED_OR_FULLSCREEN.store(maximized_or_fullscreen, Ordering::Relaxed);
        let hwnd = MAIN_HWND.load(Ordering::Relaxed) as *mut c_void;
        if !hwnd.is_null() {
            // DWM can retain its one-pixel outline even after Winit switches the
            // HWND to a borderless fullscreen style. Suppress it while maximized
            // or fullscreen; the current-mode helper restores it when returning
            // to windowed mode and also respects this state during theme/mode refreshes.
            set_dwm_border_for_current_mode(hwnd);
        }
        if maximized_or_fullscreen {
            if NATIVE_WINDOW_FULLSCREEN.load(Ordering::Acquire) {
                // Unlike an ordinary maximized window, a borderless fullscreen
                // window needs an explicit DWMWCP_DONOTROUND request.
                apply_effective_window_shape(enabled);
            } else if DWM_CORNER_API_STATE.load(Ordering::Relaxed) == 2 {
                // Windows 8/10 lack the DWM corner-preference API. Keep the
                // fallback region rectangular while ordinarily maximized.
                let hwnd = MAIN_HWND.load(Ordering::Relaxed) as *mut c_void;
                if !hwnd.is_null() {
                    let _ = apply_native_window_region(hwnd, 0);
                }
            }
            return;
        }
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
        // a visible rectangular frame to flash. Let DWM choose its normal
        // policy for OS-owned decorations, except that true fullscreen always
        // opts out of rounding so the HWND fills the display's top corners.
        let native_decorations = NATIVE_DECORATIONS_ENABLED.load(Ordering::Relaxed);
        let preference = if NATIVE_WINDOW_FULLSCREEN.load(Ordering::Acquire) {
            1_u8 // DWMWCP_DONOTROUND while fullscreen
        } else if native_decorations {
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
        let radius = if NATIVE_WINDOW_FULLSCREEN.load(Ordering::Acquire)
            || NATIVE_WINDOW_MAXIMIZED_OR_FULLSCREEN.load(Ordering::Acquire)
            || NATIVE_DECORATIONS_ENABLED.load(Ordering::Relaxed)
        {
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
        let mut rect = WinRect {
            left: 0,
            top: 0,
            right: 0,
            bottom: 0,
        };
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
            unsafe {
                let _ = DeleteObject(region);
            }
        }
        if applied {
            LAST_WINDOW_REGION_KEY.store(key, Ordering::Relaxed);
            LAST_WINDOW_REGION_RADIUS.store(radius, Ordering::Relaxed);
        }
        applied
    }

    pub(super) fn set_frame_corner_radius(
        frame_active: bool,
        radius: f64,
        maximized_or_fullscreen: bool,
    ) {
        NATIVE_FRAME_ACTIVE.store(frame_active, Ordering::Relaxed);
        let radius = radius.max(0.0).round() as u32;
        NATIVE_FRAME_CORNER_RADIUS.store(radius, Ordering::Relaxed);

        // Ordinary maximization keeps the current DWM policy: Windows 11
        // suppresses rounding for maximized windows and restores the requested
        // policy after restore. True fullscreen is handled separately by
        // set_fullscreen(), which explicitly opts out of rounding. On Windows
        // 8/10, clear the fallback HRGN while maximized/fullscreen and recreate
        // it when the window returns to its normal state.
        if maximized_or_fullscreen {
            if DWM_CORNER_API_STATE.load(Ordering::Relaxed) == 2 {
                let hwnd = MAIN_HWND.load(Ordering::Relaxed) as *mut c_void;
                if !hwnd.is_null() {
                    let _ = apply_native_window_region(hwnd, 0);
                }
            }
            return;
        }

        let rounded = if frame_active {
            radius > 0
        } else {
            NATIVE_ROUNDING_PREFERENCE.load(Ordering::Relaxed)
        };
        // DWM state is changed only when the effective corner preference
        // changes. The fallback HRGN is replaced only when its geometry changes.
        apply_effective_window_shape(rounded);
    }

    pub(super) fn set_shadow_enabled(_enabled: bool, _corner_radius: u8) -> bool {
        // Windows owns the window shadow. Decoration mode is configured once
        // by set_native_window_decoration_mode; do not reapply
        // DWMWA_NCRENDERING_POLICY or DwmExtendFrameIntoClientArea from this
        // per-frame shadow refresh. Those are frame-composition operations,
        // not shadow toggles, and reissuing them while maximizing/restoring can
        // force DWM to rebuild the non-client surface and visibly flash it.
        // The HWND's WS_THICKFRAME/DWM settings leave the OS shadow under DWM
        // control; this backend does not create an additional client shadow.
        false
    }

    pub(super) fn reset_cached_window_state() {
        let subclass_hwnd = APPLICATION_FRAME_SUBCLASS_HWND.swap(0, Ordering::AcqRel);
        if subclass_hwnd != 0 {
            unsafe {
                let _ = RemoveWindowSubclass(
                    subclass_hwnd as *mut c_void,
                    Some(application_frame_subclass_proc),
                    APP_FRAME_SUBCLASS_ID,
                );
            }
        }
        APPLICATION_FRAME_LAYOUT_APPLIED.store(false, Ordering::Release);
        MAXIMIZE_BUTTON_HIT_TEST_ACTIVE.store(false, Ordering::Release);
        CAPTION_BUTTONS_HIT_TEST_ACTIVE.store(false, Ordering::Release);
        set_maximize_button_hovered(false);
        MAXIMIZE_BUTTON_PRESSED.store(false, Ordering::Release);
        LAST_DWM_CORNER_PREFERENCE.store(u8::MAX, Ordering::Relaxed);
        LAST_WINDOW_REGION_KEY.store(u64::MAX, Ordering::Relaxed);
        LAST_WINDOW_REGION_RADIUS.store(u32::MAX, Ordering::Relaxed);
        NATIVE_DECORATIONS_ENABLED.store(false, Ordering::Relaxed);
        NATIVE_DECORATIONS_INITIALIZED.store(false, Ordering::Relaxed);
        NATIVE_WINDOW_MAXIMIZED_OR_FULLSCREEN.store(false, Ordering::Relaxed);
        NATIVE_WINDOW_FULLSCREEN.store(false, Ordering::Relaxed);
        WINIT_STYLE_BASELINE.store(isize::MIN, Ordering::Relaxed);
    }

    fn application_managed_style(current: isize) -> isize {
        // Winit uses a frameless WM_NCCALCSIZE layout for Decorations(false),
        // so these styles do not force a second visible title bar. Keep the
        // overlapped-window capabilities that Windows relies on for Aero Snap,
        // the Win+Z Snap Layouts menu, taskbar/window commands, and minimize /
        // maximize animations. WS_MAXIMIZEBOX requires WS_SYSMENU.
        current | WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX | WS_MAXIMIZEBOX | WS_THICKFRAME
    }

    const APP_FRAME_SUBCLASS_ID: usize = 0x4A_56_57_46;
    const WM_GETMINMAXINFO: u32 = 0x0024;
    const WM_CANCELMODE: u32 = 0x001F;
    const WM_NCCALCSIZE: u32 = 0x0083;
    const WM_NCHITTEST: u32 = 0x0084;
    const WM_NCDESTROY: u32 = 0x0082;
    const WM_NCMOUSEMOVE: u32 = 0x00A0;
    const WM_NCMOUSEHOVER: u32 = 0x02A0;
    const WM_NCLBUTTONDOWN: u32 = 0x00A1;
    const WM_NCLBUTTONUP: u32 = 0x00A2;
    const WM_NCLBUTTONDBLCLK: u32 = 0x00A3;
    const WM_NCMOUSELEAVE: u32 = 0x02A2;
    const WM_STYLECHANGING: u32 = 0x007C;
    const WM_MOUSEMOVE: u32 = 0x0200;
    const WM_LBUTTONUP: u32 = 0x0202;
    const WM_CAPTURECHANGED: u32 = 0x0215;
    const HTMAXBUTTON: isize = 9;
    const HTLEFT: isize = 10;
    const HTRIGHT: isize = 11;
    const HTTOP: isize = 12;
    const HTTOPLEFT: isize = 13;
    const HTTOPRIGHT: isize = 14;
    const HTBOTTOM: isize = 15;
    const HTBOTTOMLEFT: isize = 16;
    const HTBOTTOMRIGHT: isize = 17;
    const SM_CXSIZEFRAME: i32 = 32;
    const SM_CYSIZEFRAME: i32 = 33;
    const SM_CXPADDEDBORDER: i32 = 92;
    const TME_HOVER: u32 = 0x0000_0001;
    const TME_LEAVE: u32 = 0x0000_0002;
    const TME_NONCLIENT: u32 = 0x0000_0010;
    const HOVER_DEFAULT: u32 = 0xFFFF_FFFF;
    const SW_MAXIMIZE: i32 = 3;
    const SW_RESTORE: i32 = 9;
    const MONITOR_DEFAULTTONEAREST: u32 = 0x0000_0002;

    #[repr(C)]
    struct Win32StyleStruct {
        style_old: u32,
        style_new: u32,
    }

    fn application_frame_subclass_active() -> bool {
        NATIVE_DECORATIONS_INITIALIZED.load(Ordering::Acquire)
            && !NATIVE_DECORATIONS_ENABLED.load(Ordering::Acquire)
    }

    pub(super) fn set_maximize_button_hit_rect(
        ctx: &eframe::egui::Context,
        rect: Option<eframe::egui::Rect>,
        native_pixels_per_point: f32,
    ) {
        let Some(rect) = rect.filter(|rect| {
            rect.left().is_finite()
                && rect.top().is_finite()
                && rect.right().is_finite()
                && rect.bottom().is_finite()
                && rect.width() > 0.0
                && rect.height() > 0.0
                && native_pixels_per_point.is_finite()
                && native_pixels_per_point > 0.0
        }) else {
            MAXIMIZE_BUTTON_HIT_TEST_ACTIVE.store(false, Ordering::Release);
            set_maximize_button_hovered(false);
            MAXIMIZE_BUTTON_PRESSED.store(false, Ordering::Release);
            return;
        };

        MAXIMIZE_BUTTON_REPAINT_CONTEXT.get_or_init(|| ctx.clone());
        let scale = native_pixels_per_point;
        MAXIMIZE_BUTTON_LEFT.store((rect.left() * scale).floor() as i32, Ordering::Relaxed);
        MAXIMIZE_BUTTON_TOP.store((rect.top() * scale).floor() as i32, Ordering::Relaxed);
        MAXIMIZE_BUTTON_RIGHT.store((rect.right() * scale).ceil() as i32, Ordering::Relaxed);
        MAXIMIZE_BUTTON_BOTTOM.store((rect.bottom() * scale).ceil() as i32, Ordering::Relaxed);
        MAXIMIZE_BUTTON_HIT_TEST_ACTIVE.store(true, Ordering::Release);
    }

    pub(super) fn set_caption_buttons_hit_rect(
        rect: Option<eframe::egui::Rect>,
        native_pixels_per_point: f32,
    ) {
        let Some(rect) = rect.filter(|rect| {
            rect.left().is_finite()
                && rect.top().is_finite()
                && rect.right().is_finite()
                && rect.bottom().is_finite()
                && rect.width() > 0.0
                && rect.height() > 0.0
                && native_pixels_per_point.is_finite()
                && native_pixels_per_point > 0.0
        }) else {
            CAPTION_BUTTONS_HIT_TEST_ACTIVE.store(false, Ordering::Release);
            return;
        };

        let scale = native_pixels_per_point;
        CAPTION_BUTTONS_LEFT.store((rect.left() * scale).floor() as i32, Ordering::Relaxed);
        CAPTION_BUTTONS_TOP.store((rect.top() * scale).floor() as i32, Ordering::Relaxed);
        CAPTION_BUTTONS_RIGHT.store((rect.right() * scale).ceil() as i32, Ordering::Relaxed);
        CAPTION_BUTTONS_BOTTOM.store((rect.bottom() * scale).ceil() as i32, Ordering::Relaxed);
        CAPTION_BUTTONS_HIT_TEST_ACTIVE.store(true, Ordering::Release);
    }

    pub(super) fn maximize_button_hovered() -> bool {
        MAXIMIZE_BUTTON_HOVERED.load(Ordering::Acquire)
    }

    pub(super) fn maximize_button_pressed() -> bool {
        MAXIMIZE_BUTTON_PRESSED.load(Ordering::Acquire)
    }

    fn set_maximize_button_hovered(hovered: bool) {
        if MAXIMIZE_BUTTON_HOVERED.swap(hovered, Ordering::AcqRel) != hovered
            && let Some(ctx) = MAXIMIZE_BUTTON_REPAINT_CONTEXT.get()
        {
            ctx.request_repaint();
        }
    }

    fn track_nonclient_mouse_hover_and_leave(hwnd: *mut c_void) {
        let mut tracking = WinTrackMouseEvent {
            cb_size: std::mem::size_of::<WinTrackMouseEvent>() as u32,
            dw_flags: TME_HOVER | TME_LEAVE | TME_NONCLIENT,
            hwnd_track: hwnd,
            dw_hover_time: HOVER_DEFAULT,
        };
        unsafe {
            let _ = TrackMouseEvent(&mut tracking);
        }
    }

    fn track_nonclient_mouse_leave(hwnd: *mut c_void) {
        let mut tracking = WinTrackMouseEvent {
            cb_size: std::mem::size_of::<WinTrackMouseEvent>() as u32,
            dw_flags: TME_LEAVE | TME_NONCLIENT,
            hwnd_track: hwnd,
            dw_hover_time: 0,
        };
        unsafe {
            let _ = TrackMouseEvent(&mut tracking);
        }
    }

    fn is_maximize_button_client_point(x: i32, y: i32) -> bool {
        MAXIMIZE_BUTTON_HIT_TEST_ACTIVE.load(Ordering::Acquire)
            && x >= MAXIMIZE_BUTTON_LEFT.load(Ordering::Relaxed)
            && x < MAXIMIZE_BUTTON_RIGHT.load(Ordering::Relaxed)
            && y >= MAXIMIZE_BUTTON_TOP.load(Ordering::Relaxed)
            && y < MAXIMIZE_BUTTON_BOTTOM.load(Ordering::Relaxed)
    }

    fn unpack_mouse_point(lparam: isize) -> WinPoint {
        // Mouse coordinates are signed 16-bit values. Preserve negatives for
        // captured drags that move outside the client area.
        let packed = lparam as u32;
        WinPoint {
            x: (packed as u16 as i16) as i32,
            y: ((packed >> 16) as u16 as i16) as i32,
        }
    }

    fn is_maximize_button_hit(hwnd: *mut c_void, lparam: isize) -> bool {
        if !MAXIMIZE_BUTTON_HIT_TEST_ACTIVE.load(Ordering::Acquire) {
            return false;
        }
        let mut point = unpack_mouse_point(lparam);
        if unsafe { ScreenToClient(hwnd, &mut point) } == 0 {
            return false;
        }
        is_maximize_button_client_point(point.x, point.y)
    }

    fn is_caption_buttons_client_point(x: i32, y: i32) -> bool {
        CAPTION_BUTTONS_HIT_TEST_ACTIVE.load(Ordering::Acquire)
            && x >= CAPTION_BUTTONS_LEFT.load(Ordering::Relaxed)
            && x < CAPTION_BUTTONS_RIGHT.load(Ordering::Relaxed)
            && y >= CAPTION_BUTTONS_TOP.load(Ordering::Relaxed)
            && y < CAPTION_BUTTONS_BOTTOM.load(Ordering::Relaxed)
    }

    /// Return the native sizing-border hit test for the custom-framed window.
    ///
    /// Winit keeps the HWND's client surface frameless through WM_NCCALCSIZE.
    /// That means the usual DefWindowProc frame hit test is not sufficient for
    /// every custom-frame configuration, even though WS_THICKFRAME is retained.
    /// Recreate the sizing border using the window's DPI-scaled Win32 metrics so
    /// Windows receives HTTOP/HTBOTTOM/etc. The OS can then handle dragging,
    /// resizing, and its native non-client double-click actions (vertical
    /// maximize on the top/bottom edge) without app-side size calculations.
    fn resize_border_hit_test(hwnd: *mut c_void, lparam: isize) -> Option<isize> {
        if hwnd.is_null()
            || NATIVE_WINDOW_MAXIMIZED_OR_FULLSCREEN.load(Ordering::Acquire)
            || unsafe { IsZoomed(hwnd) } != 0
        {
            return None;
        }

        let mut rect = WinRect {
            left: 0,
            top: 0,
            right: 0,
            bottom: 0,
        };
        if unsafe { GetWindowRect(hwnd, &mut rect) } == 0 {
            return None;
        }

        let point = unpack_mouse_point(lparam);
        if point.x < rect.left
            || point.x >= rect.right
            || point.y < rect.top
            || point.y >= rect.bottom
        {
            return None;
        }

        // The custom minimize/close controls sit against the top/right edges.
        // Keep their whole hit area client-side; the maximize button is handled
        // earlier with HTMAXBUTTON for Windows 11 Snap Layouts.
        if CAPTION_BUTTONS_HIT_TEST_ACTIVE.load(Ordering::Acquire) {
            let mut client_point = WinPoint {
                x: point.x,
                y: point.y,
            };
            if unsafe { ScreenToClient(hwnd, &mut client_point) } != 0
                && is_caption_buttons_client_point(client_point.x, client_point.y)
            {
                return None;
            }
        }

        let dpi = match unsafe { GetDpiForWindow(hwnd) } {
            0 => 96,
            value => value,
        };
        let padded_border = unsafe { GetSystemMetricsForDpi(SM_CXPADDEDBORDER, dpi) }.max(0);
        let border_x = unsafe { GetSystemMetricsForDpi(SM_CXSIZEFRAME, dpi) }
            .max(1)
            .saturating_add(padded_border);
        let border_y = unsafe { GetSystemMetricsForDpi(SM_CYSIZEFRAME, dpi) }
            .max(1)
            .saturating_add(padded_border);

        let on_left = point.x < rect.left.saturating_add(border_x);
        let on_right = point.x >= rect.right.saturating_sub(border_x);
        let on_top = point.y < rect.top.saturating_add(border_y);
        let on_bottom = point.y >= rect.bottom.saturating_sub(border_y);

        match (on_top, on_bottom, on_left, on_right) {
            (true, _, true, _) => Some(HTTOPLEFT),
            (true, _, _, true) => Some(HTTOPRIGHT),
            (_, true, true, _) => Some(HTBOTTOMLEFT),
            (_, true, _, true) => Some(HTBOTTOMRIGHT),
            (true, _, _, _) => Some(HTTOP),
            (_, true, _, _) => Some(HTBOTTOM),
            (_, _, true, _) => Some(HTLEFT),
            (_, _, _, true) => Some(HTRIGHT),
            _ => None,
        }
    }

    fn toggle_native_maximize_state(hwnd: *mut c_void) {
        if hwnd.is_null() {
            return;
        }
        let command = if unsafe { IsZoomed(hwnd) } != 0 {
            SW_RESTORE
        } else {
            SW_MAXIMIZE
        };
        // ShowWindow drives the normal Win32 size/state messages, which Winit
        // observes to keep egui's viewport maximized state synchronized.
        unsafe {
            let _ = ShowWindow(hwnd, command);
        }
    }

    fn apply_monitor_work_area_maximize_bounds(
        hwnd: *mut c_void,
        min_max_info: *mut WinMinMaxInfo,
    ) -> bool {
        if hwnd.is_null() || min_max_info.is_null() {
            return false;
        }

        let monitor = unsafe { MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST) };
        if monitor.is_null() {
            return false;
        }

        let mut info = crate::platform::monitors::WindowsMonitorInfoExW {
            cb_size: std::mem::size_of::<crate::platform::monitors::WindowsMonitorInfoExW>() as u32,
            rc_monitor: crate::platform::monitors::WindowsMonitorRect::default(),
            rc_work: crate::platform::monitors::WindowsMonitorRect::default(),
            dw_flags: 0,
            sz_device: [0; 32],
        };
        if unsafe { GetMonitorInfoW(monitor, &mut info) } == 0 {
            return false;
        }

        // MINMAXINFO uses work-area coordinates relative to the monitor's
        // origin. This also handles monitors positioned left of or above the
        // primary display, where the corresponding coordinates can be negative.
        unsafe {
            (*min_max_info).max_position.x = info.rc_work.left - info.rc_monitor.left;
            (*min_max_info).max_position.y = info.rc_work.top - info.rc_monitor.top;
            (*min_max_info).max_size.x = info.rc_work.right - info.rc_work.left;
            (*min_max_info).max_size.y = info.rc_work.bottom - info.rc_work.top;
        }
        true
    }

    unsafe extern "system" fn application_frame_subclass_proc(
        hwnd: *mut c_void,
        message: u32,
        wparam: usize,
        lparam: isize,
        _subclass_id: usize,
        _ref_data: usize,
    ) -> isize {
        if !application_frame_subclass_active() {
            if message == WM_NCDESTROY {
                let _ = APPLICATION_FRAME_SUBCLASS_HWND.compare_exchange(
                    hwnd as usize,
                    0,
                    Ordering::AcqRel,
                    Ordering::Acquire,
                );
            }
            return unsafe { DefSubclassProc(hwnd, message, wparam, lparam) };
        }

        match message {
            // DWM must receive WM_NCHITTEST first for a custom frame. Its result
            // is retained for native caption areas; our client-side maximize
            // rectangle then overrides the hit test with HTMAXBUTTON so Windows
            // 11 can identify the app-drawn button as the real maximize control.
            WM_NCHITTEST => {
                let mut dwm_result = 0_isize;
                let dwm_handled =
                    unsafe { DwmDefWindowProc(hwnd, message, wparam, lparam, &mut dwm_result) }
                        != 0;

                if is_maximize_button_hit(hwnd, lparam) {
                    // Preserve the app-drawn caption button, even if its visual
                    // bounds approach the top resize strip.
                    HTMAXBUTTON
                } else if dwm_handled {
                    dwm_result
                } else if let Some(resize_hit) = resize_border_hit_test(hwnd, lparam) {
                    resize_hit
                } else {
                    unsafe { DefSubclassProc(hwnd, message, wparam, lparam) }
                }
            }
            WM_NCMOUSEMOVE => {
                // wParam is the hit-test result for this pointer position. It is
                // more reliable here than repeating the screen/client conversion
                // from lParam, and is the same HTMAXBUTTON value DWM sees.
                let over_maximize = wparam as isize == HTMAXBUTTON;
                set_maximize_button_hovered(over_maximize);
                if over_maximize {
                    track_nonclient_mouse_hover_and_leave(hwnd);
                }

                let mut dwm_result = 0_isize;
                if unsafe { DwmDefWindowProc(hwnd, message, wparam, lparam, &mut dwm_result) } != 0
                {
                    dwm_result
                } else {
                    unsafe { DefSubclassProc(hwnd, message, wparam, lparam) }
                }
            }
            WM_NCMOUSEHOVER => {
                if wparam as isize == HTMAXBUTTON {
                    set_maximize_button_hovered(true);
                    // Hover tracking ends when WM_NCMOUSEHOVER is delivered;
                    // keep leave notifications active while the pointer remains
                    // over the custom non-client maximize target.
                    track_nonclient_mouse_leave(hwnd);
                }

                let mut dwm_result = 0_isize;
                if unsafe { DwmDefWindowProc(hwnd, message, wparam, lparam, &mut dwm_result) } != 0
                {
                    dwm_result
                } else {
                    unsafe { DefSubclassProc(hwnd, message, wparam, lparam) }
                }
            }
            WM_NCMOUSELEAVE => {
                set_maximize_button_hovered(false);
                let mut dwm_result = 0_isize;
                if unsafe { DwmDefWindowProc(hwnd, message, wparam, lparam, &mut dwm_result) } != 0
                {
                    dwm_result
                } else {
                    unsafe { DefSubclassProc(hwnd, message, wparam, lparam) }
                }
            }
            WM_NCLBUTTONDOWN | WM_NCLBUTTONDBLCLK if wparam as isize == HTMAXBUTTON => {
                MAXIMIZE_BUTTON_PRESSED.store(true, Ordering::Release);
                if let Some(ctx) = MAXIMIZE_BUTTON_REPAINT_CONTEXT.get() {
                    ctx.request_repaint();
                }
                // Capture converts the eventual release into WM_LBUTTONUP even
                // if the pointer leaves the non-client button while pressed.
                unsafe {
                    let _ = SetCapture(hwnd);
                }
                0
            }
            // Sizing-border presses and double-clicks must continue through
            // Winit to DefWindowProc. In particular, DefWindowProc handles the
            // native HTTOP/HTBOTTOM double-click action that vertically
            // maximizes/restores a resizable window.
            WM_NCLBUTTONDOWN | WM_NCLBUTTONDBLCLK => unsafe {
                DefSubclassProc(hwnd, message, wparam, lparam)
            },
            WM_NCLBUTTONUP if MAXIMIZE_BUTTON_PRESSED.swap(false, Ordering::AcqRel) => {
                let clicked = is_maximize_button_hit(hwnd, lparam);
                if let Some(ctx) = MAXIMIZE_BUTTON_REPAINT_CONTEXT.get() {
                    ctx.request_repaint();
                }
                unsafe {
                    let _ = ReleaseCapture();
                }
                if clicked {
                    toggle_native_maximize_state(hwnd);
                }
                0
            }
            WM_MOUSEMOVE => {
                // The pointer has crossed back into the client area, so it is no
                // longer over the non-client maximize hit target.
                set_maximize_button_hovered(false);
                if MAXIMIZE_BUTTON_PRESSED.load(Ordering::Acquire) {
                    0
                } else {
                    unsafe { DefSubclassProc(hwnd, message, wparam, lparam) }
                }
            }
            WM_LBUTTONUP if MAXIMIZE_BUTTON_PRESSED.swap(false, Ordering::AcqRel) => {
                let point = unpack_mouse_point(lparam);
                unsafe {
                    let _ = ReleaseCapture();
                }
                if is_maximize_button_client_point(point.x, point.y) {
                    toggle_native_maximize_state(hwnd);
                }
                0
            }
            WM_CANCELMODE | WM_CAPTURECHANGED => {
                MAXIMIZE_BUTTON_PRESSED.store(false, Ordering::Release);
                set_maximize_button_hovered(false);
                if let Some(ctx) = MAXIMIZE_BUTTON_REPAINT_CONTEXT.get() {
                    ctx.request_repaint();
                }
                unsafe { DefSubclassProc(hwnd, message, wparam, lparam) }
            }
            // Winit owns WM_NCCALCSIZE and the related non-client messages.
            // Its Windows backend contains important custom-frame handling:
            // it adjusts the client rect for the compositor shadow and clamps
            // maximized bounds to the monitor work area. Delegate first so that
            // logic and its live-resize behavior remain intact. The WM_NCCALCSIZE
            // arm below only removes the specifically documented one-pixel top
            // inset; it does not replace Winit's non-client calculation.
            // In particular, do not draw/extend DWM glass over the whole client
            // surface; Winit documents that this can let DWM get ahead of the
            // rendered surface during interactive resizing.
            //
            // Winit's undecorated-shadow workaround moves the client rect down
            // by exactly one physical pixel, which it documents as a black
            // one-pixel line at the top of the window. Keep Winit's shadow and
            // resize handling, but undo only that exact top-edge adjustment.
            // Comparing before/after is important: WM_NCCALCSIZE is also used
            // for maximize and DPI transitions, where Winit applies other
            // legitimate geometry changes that must remain untouched.
            WM_NCCALCSIZE if wparam != 0 && lparam != 0 => {
                let client_rect = lparam as *mut WinRect;
                let original_top = unsafe { (*client_rect).top };
                let result = unsafe { DefSubclassProc(hwnd, message, wparam, lparam) };
                if unsafe { (*client_rect).top } == original_top.saturating_add(1) {
                    unsafe {
                        (*client_rect).top = original_top;
                    }
                }
                result
            }
            // Let Winit process the maximize request first, then make the
            // work-area bounds authoritative. Custom-framed HWNDs can
            // otherwise be maximized to the full monitor while the taskbar is
            // kept above them, which makes the taskbar appear to be rendered
            // through/under the window on some Windows configurations.
            WM_GETMINMAXINFO if lparam != 0 => {
                let result = unsafe { DefSubclassProc(hwnd, message, wparam, lparam) };
                apply_monitor_work_area_maximize_bounds(hwnd, lparam as *mut WinMinMaxInfo);
                result
            }
            // Winit may change the HWND style while maximizing/restoring. Keep
            // the native window-management capability bits before USER32 applies
            // the style. Winit's frameless WM_NCCALCSIZE still owns the client
            // layout, so the application-drawn title bar remains visible.
            WM_STYLECHANGING if wparam as isize == GWL_STYLE as isize && lparam != 0 => {
                let style = lparam as *mut Win32StyleStruct;
                unsafe {
                    (*style).style_new =
                        application_managed_style((*style).style_new as isize) as u32;
                }
                unsafe { DefSubclassProc(hwnd, message, wparam, lparam) }
            }
            WM_NCDESTROY => {
                let result = unsafe { DefSubclassProc(hwnd, message, wparam, lparam) };
                let _ = APPLICATION_FRAME_SUBCLASS_HWND.compare_exchange(
                    hwnd as usize,
                    0,
                    Ordering::AcqRel,
                    Ordering::Acquire,
                );
                result
            }
            _ => unsafe { DefSubclassProc(hwnd, message, wparam, lparam) },
        }
    }

    fn ensure_application_frame_subclass(hwnd: *mut c_void) -> bool {
        let hwnd_value = hwnd as usize;
        if APPLICATION_FRAME_SUBCLASS_HWND.load(Ordering::Acquire) == hwnd_value {
            return true;
        }

        let previous = APPLICATION_FRAME_SUBCLASS_HWND.load(Ordering::Acquire);
        if previous != 0 && previous != hwnd_value {
            // If the previous HWND has already been destroyed, this call simply
            // fails. If it is still alive, remove our callback before switching.
            unsafe {
                let _ = RemoveWindowSubclass(
                    previous as *mut c_void,
                    Some(application_frame_subclass_proc),
                    APP_FRAME_SUBCLASS_ID,
                );
            }
        }

        let installed = unsafe {
            SetWindowSubclass(
                hwnd,
                Some(application_frame_subclass_proc),
                APP_FRAME_SUBCLASS_ID,
                0,
            ) != 0
        };
        if installed {
            APPLICATION_FRAME_SUBCLASS_HWND.store(hwnd_value, Ordering::Release);
        }
        installed
    }

    fn remove_application_frame_subclass(hwnd: *mut c_void) {
        let hwnd_value = hwnd as usize;
        if APPLICATION_FRAME_SUBCLASS_HWND.load(Ordering::Acquire) != hwnd_value {
            return;
        }
        unsafe {
            let _ = RemoveWindowSubclass(
                hwnd,
                Some(application_frame_subclass_proc),
                APP_FRAME_SUBCLASS_ID,
            );
        }
        let _ = APPLICATION_FRAME_SUBCLASS_HWND.compare_exchange(
            hwnd_value,
            0,
            Ordering::AcqRel,
            Ordering::Acquire,
        );
    }

    /// Winit's style changes are filtered by WM_STYLECHANGING, so this per-loop
    /// check only reinstalls the subclass if the root HWND has been recreated.
    /// Non-client layout/paint messages are delegated to Winit; this subclass
    /// adds DPI-aware resize-edge hit tests and removes only Winit's documented
    /// one-pixel top inset. It never forces a non-client repaint while resizing.
    pub(super) fn maintain_application_frame_decorations() {
        if !application_frame_subclass_active() {
            return;
        }
        let hwnd = MAIN_HWND.load(Ordering::Acquire) as *mut c_void;
        if !hwnd.is_null() {
            let _ = ensure_application_frame_subclass(hwnd);
        }
    }

    pub(super) fn prepare_decoration_mode(
        mode: super::NativeWindowDecorationMode,
        native_decorations_enabled: bool,
    ) {
        let _ = mode;
        NATIVE_DECORATIONS_ENABLED.store(native_decorations_enabled, Ordering::Release);
        NATIVE_DECORATIONS_INITIALIZED.store(true, Ordering::Release);
        APPLICATION_FRAME_LAYOUT_APPLIED.store(false, Ordering::Release);
        set_maximize_button_hovered(false);
        MAXIMIZE_BUTTON_PRESSED.store(false, Ordering::Release);

        if !native_decorations_enabled {
            // Install the style-filtering subclass before sending Decorations(false).
            // Non-client layout and paint messages are forwarded to Winit. This
            // subclass supplies the sizing-border hit tests that the client-drawn
            // frame needs, while Winit retains its compositor-shadow calculation.
            let hwnd = MAIN_HWND.load(Ordering::Acquire) as *mut c_void;
            if !hwnd.is_null() && ensure_application_frame_subclass(hwnd) {
                capture_winit_style(hwnd);
            }
        }
    }

    pub(super) fn set_application_frame_decorations() {
        NATIVE_DECORATIONS_ENABLED.store(false, Ordering::Relaxed);
        NATIVE_DECORATIONS_INITIALIZED.store(true, Ordering::Relaxed);
        let hwnd = MAIN_HWND.load(Ordering::Relaxed) as *mut c_void;
        if hwnd.is_null() {
            return;
        }
        // Install the style filter before changing styles. Winit remains the
        // owner of non-client layout and paint messages; the filter preserves
        // the caption/system-menu/min-max capabilities needed by Windows while
        // Winit's WM_NCCALCSIZE keeps the visible title bar application-drawn.
        if !ensure_application_frame_subclass(hwnd) {
            // Without the subclass, keeping WS_THICKFRAME can expose the legacy
            // non-client border. Do not manufacture a hybrid native frame if
            // the platform helper cannot be installed.
            return;
        }
        capture_winit_style(hwnd);
        let current = unsafe { GetWindowLongPtrW(hwnd, GWL_STYLE) };
        let application_managed = application_managed_style(current);
        if application_managed != current {
            unsafe {
                let _ = SetWindowLongPtrW(hwnd, GWL_STYLE, application_managed);
            }
        }
        let needs_frame_recalculation = application_managed != current
            || !APPLICATION_FRAME_LAYOUT_APPLIED.swap(true, Ordering::AcqRel);
        if needs_frame_recalculation {
            unsafe {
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

        unsafe {
            // Suppress only the accent border. Leave DWM's non-client rendering
            // policy at its system default: Winit owns WM_NCCALCSIZE and keeps
            // its native resize-shadow workaround. Forcing a DWM frame policy
            // or extending the DWM frame across the entire client area causes
            // compositor-ahead resize artifacts on Windows.
            let no_border = DWM_COLOR_NONE;
            let _ = DwmSetWindowAttribute(
                hwnd,
                DWMWA_BORDER_COLOR,
                &no_border as *const u32 as *const c_void,
                std::mem::size_of::<u32>() as u32,
            );
        }

        // Do not call DwmExtendFrameIntoClientArea with negative margins here.
        // Windows 11's DWMWA_SYSTEMBACKDROP_TYPE supplies Desktop Acrylic behind
        // the client surface; Windows 10's Accent Acrylic is also a client-area
        // effect. Extending the DWM frame over the whole client area is known to
        // make interactive resizing janky because DWM can get ahead of the app.
    }

    /// Return the native Snap Assist/Snap Layouts state without guessing from geometry.
    /// IsWindowArranged is an optional User32 export on Windows 10 version 1903+.
    pub(super) fn is_native_window_arranged() -> bool {
        let hwnd = MAIN_HWND.load(Ordering::Acquire) as *mut c_void;
        if hwnd.is_null() {
            return false;
        }

        static IS_WINDOW_ARRANGED_API: OnceLock<Option<IsWindowArrangedFn>> = OnceLock::new();
        let function = IS_WINDOW_ARRANGED_API.get_or_init(|| {
            const USER32_NAME: [u16; 11] = [
                b'u' as u16,
                b's' as u16,
                b'e' as u16,
                b'r' as u16,
                b'3' as u16,
                b'2' as u16,
                b'.' as u16,
                b'd' as u16,
                b'l' as u16,
                b'l' as u16,
                0,
            ];
            // SAFETY: user32.dll is loaded in every normal Windows GUI process.
            let module = unsafe { GetModuleHandleW(USER32_NAME.as_ptr()) };
            if module.is_null() {
                return None;
            }
            // The API is intentionally resolved dynamically because Microsoft
            // does not provide an import-library/header declaration for it.
            let procedure = unsafe { GetProcAddress(module, b"IsWindowArranged\0".as_ptr()) }?;
            // SAFETY: IsWindowArranged has the documented BOOL(HWND) signature.
            Some(unsafe { std::mem::transmute::<FarProc, IsWindowArrangedFn>(procedure) })
        });

        function.as_ref().is_some_and(|is_arranged| {
            // SAFETY: hwnd is the root HWND retained from the live Winit window.
            unsafe { is_arranged(hwnd) != 0 }
        })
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
        let _ = WINIT_STYLE_BASELINE.compare_exchange(
            isize::MIN,
            style & WINDOW_STYLE_OVERRIDE_MASK,
            Ordering::Relaxed,
            Ordering::Relaxed,
        );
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
        NATIVE_DECORATIONS_INITIALIZED.store(true, Ordering::Relaxed);
        APPLICATION_FRAME_LAYOUT_APPLIED.store(false, Ordering::Release);
        MAXIMIZE_BUTTON_HIT_TEST_ACTIVE.store(false, Ordering::Release);
        set_maximize_button_hovered(false);
        MAXIMIZE_BUTTON_PRESSED.store(false, Ordering::Release);
        let hwnd = MAIN_HWND.load(Ordering::Relaxed) as *mut c_void;
        if hwnd.is_null() {
            return;
        }
        remove_application_frame_subclass(hwnd);
        // Winit owns style changes whenever the Decorations boolean changed.
        // If the boolean did not change, restore the saved Winit style bits from
        // an earlier application-managed transition, if one exists.
        if winit_style_changed {
            WINIT_STYLE_BASELINE.store(isize::MIN, Ordering::Relaxed);
        } else {
            restore_winit_style(hwnd);
        }
        let _ = extend_dwm_frame(hwnd, false);
        set_dwm_border_for_current_mode(hwnd);
        apply_effective_window_shape(false);
    }

    #[cfg(test)]
    mod tests {
        use super::{
            WS_CAPTION, WS_MAXIMIZEBOX, WS_MINIMIZEBOX, WS_SYSMENU, WS_THICKFRAME,
            application_managed_style,
        };

        #[test]
        fn application_managed_style_keeps_native_window_management_capabilities() {
            let unrelated = 0x4000_0000_isize;
            let original = unrelated;
            let result = application_managed_style(original);
            let required =
                WS_CAPTION | WS_THICKFRAME | WS_SYSMENU | WS_MINIMIZEBOX | WS_MAXIMIZEBOX;

            assert_eq!(result & required, required);
            assert_eq!(result & unrelated, unrelated);
        }

        #[test]
        fn application_managed_style_is_idempotent() {
            let initial = WS_THICKFRAME | 0x4000_0000_isize;
            let once = application_managed_style(initial);
            assert_eq!(application_managed_style(once), once);
        }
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
