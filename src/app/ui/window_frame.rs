//! Root surface for the main application window.
//!
//! This module owns the custom window frame, its geometry cache, and the
//! platform-specific spacing/shadow policy around the root surface.

use eframe::egui;

use crate::settings::AppSettings;
use crate::ui_theme::platform_backdrop::NativeWindowDecorationMode;
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};

/// Initial native client size for a fresh installation, in logical points.
pub(crate) const MAIN_WINDOW_DEFAULT_INNER_SIZE: [f32; 2] = [800.0, 600.0];
/// Minimum native client size for the main application window, in logical points.
pub(crate) const MAIN_WINDOW_MIN_INNER_SIZE: [f32; 2] = [620.0, 512.0];

/// Fixed transparent gap between the native window edge and the custom frame, in logical points.
/// This is independent of the active theme and the frame corner radius.
/// Reduce it to bring the visible frame closer to the native window bounds.
const WINDOW_FRAME_WINDOW_GAP: f32 = 8.0;

/// When enabled, derive the content padding from the active theme's largest window corner radius.
/// Disable this to use `WINDOW_FRAME_CONTENT_INSET` regardless of theme geometry.
const WINDOW_FRAME_USE_THEME_CORNER_INSET: bool = false;
/// Fixed padding between the parent frame's inner edge and its child panels, in logical points.
/// Used when `WINDOW_FRAME_USE_THEME_CORNER_INSET` is false.
const WINDOW_FRAME_CONTENT_INSET: f32 = 8.0;

/// Enable a shadow around the custom frame.
const WINDOW_FRAME_SHADOW_ENABLED: bool = true;
/// Use the active theme's `window_shadow` instead of the custom values below.
const WINDOW_FRAME_USE_THEME_SHADOW: bool = false;
/// Custom shadow offset in logical points: positive X moves right, positive Y moves down.
const WINDOW_FRAME_SHADOW_OFFSET: [i8; 2] = [0, 2];
/// Custom shadow blur radius in logical points.
const WINDOW_FRAME_SHADOW_BLUR: u8 = 12;
/// Custom shadow expansion in logical points.
const WINDOW_FRAME_SHADOW_SPREAD: u8 = 0;
/// Custom shadow color and opacity.
const WINDOW_FRAME_SHADOW_COLOR: egui::Color32 = egui::Color32::from_black_alpha(88);
/// Extra client space for antialiasing and fractional-scale rasterization of fallback shadows.
const WINDOW_FRAME_CLIENT_SHADOW_SAFETY_MARGIN: f32 = 2.0;
/// Multiplier applied to shadow opacity while the main window is unfocused.
/// Lower values make the inactive window's shadow less prominent.
const WINDOW_FRAME_UNFOCUSED_SHADOW_OPACITY: f32 = 0.55;
/// Maximum caption-control corner radius while the custom window frame is active.
/// The active theme may request anything from square (0) up to this limit.
const WINDOW_FRAME_MAX_CAPTION_BUTTON_RADIUS: u8 = 8;
/// Minimum inner padding that keeps rectangular child panels away from rounded corners.
const WINDOW_FRAME_MIN_CONTENT_INSET: i8 = 1;
/// Maximum corner-derived content inset, in logical points.
const WINDOW_FRAME_MAX_CORNER_INSET: u8 = 4;
/// Maximum corner radius allowed on the custom root frame, regardless of theme geometry.
const WINDOW_FRAME_MAX_CORNER_RADIUS: u8 = 12;
/// Keep the frame border visible even when a theme supplies a zero-width stroke.
const WINDOW_FRAME_MIN_BORDER_WIDTH: f32 = 1.0;

// Desktop support switches. Set an entry to `false` to disable the custom frame
// on that desktop/OS family without changing the rendering implementation.
#[allow(dead_code)]
const WINDOW_FRAME_ON_KDE: bool = true;
#[allow(dead_code)]
const WINDOW_FRAME_ON_COSMIC: bool = false;
#[allow(dead_code)]
const WINDOW_FRAME_ON_GNOME_COMPATIBLE: bool = true; // GNOME, Cinnamon, MATE, Budgie.
#[allow(dead_code)]
const WINDOW_FRAME_ON_XFCE: bool = true;
#[allow(dead_code)]
const WINDOW_FRAME_ON_OTHER_LINUX_DESKTOPS: bool = true;
#[allow(dead_code)]
const WINDOW_FRAME_ON_WINDOWS_8: bool = true; // Includes Windows 8.1.
#[allow(dead_code)]
const WINDOW_FRAME_ON_WINDOWS_10: bool = true;
#[allow(dead_code)]
const WINDOW_FRAME_ON_WINDOWS_11: bool = false;
#[allow(dead_code)]
const WINDOW_FRAME_ON_OTHER_WINDOWS_VERSIONS: bool = false;
#[allow(dead_code)]
const WINDOW_FRAME_ON_MACOS_AND_OTHER_PLATFORMS: bool = true;

const MAIN_WINDOW_FRAME_RECT_ID: &str = "jpeg_viewer_main_window_frame_rect";
const MAIN_WINDOW_SURFACE_RECT_ID: &str = "jpeg_viewer_main_window_surface_rect";
const MAIN_WINDOW_CUSTOM_SURFACE_ACTIVE_ID: &str = "jpeg_viewer_main_window_custom_surface_active";

const DECORATION_STATE_UNINITIALIZED: u8 = u8::MAX;
static LAST_NATIVE_DECORATION_STATE: AtomicU8 = AtomicU8::new(DECORATION_STATE_UNINITIALIZED);
static NATIVE_DECORATION_APPLY_PENDING: AtomicBool = AtomicBool::new(false);
static NATIVE_DECORATION_STYLE_CHANGED: AtomicBool = AtomicBool::new(false);

/// Render the root surface around all main-window panels.
///
/// When `custom_window_surface` is false, this simply renders the contents
/// without adding a frame, preserving the native-title-bar layout.
pub(crate) fn show_main_window_frame(
    ui: &mut egui::Ui,
    ctx: &egui::Context,
    settings: &AppSettings,
    custom_window_surface: bool,
    add_contents: impl FnOnce(&mut egui::Ui),
) {
    let maximized = ctx.input(|input| input.viewport().maximized.unwrap_or(false));
    let fullscreen = ctx.input(|input| input.viewport().fullscreen.unwrap_or(false));
    // The custom frame is intentionally absent while maximized or fullscreen.
    let custom_window_surface = custom_window_surface && !maximized && !fullscreen;
    ctx.data_mut(|data| {
        data.insert_temp(
            egui::Id::unique(MAIN_WINDOW_CUSTOM_SURFACE_ACTIVE_ID),
            custom_window_surface,
        );
    });

    let corner_radius = if custom_window_surface {
        main_window_frame_corner_radius(ctx)
    } else {
        egui::CornerRadius::ZERO
    };
    let visuals = ctx.global_style().visuals.clone();
    let external_shadow_backend = crate::ui_theme::platform_backdrop::uses_external_window_shadow();
    let configured_shadow = effective_window_frame_shadow(ctx);
    let shadow_color = configured_shadow.color.to_srgba_unmultiplied();
    let surface_inset = if custom_window_surface {
        main_window_surface_inset(ctx)
    } else {
        0.0
    };
    let frame_rect = ui.max_rect().shrink(surface_inset);

    // Child panels have rectangular backgrounds. Inset them slightly so they do
    // not paint over the curved outline of the parent surface.
    let theme_corner_inset = [
        corner_radius.nw,
        corner_radius.ne,
        corner_radius.sw,
        corner_radius.se,
    ]
    .into_iter()
    .max()
    .unwrap_or(0)
    .min(WINDOW_FRAME_MAX_CORNER_INSET) as i8;
    let inner_margin = if WINDOW_FRAME_USE_THEME_CORNER_INSET {
        theme_corner_inset.max(WINDOW_FRAME_MIN_CONTENT_INSET)
    } else {
        WINDOW_FRAME_CONTENT_INSET.round().clamp(
            WINDOW_FRAME_MIN_CONTENT_INSET as f32,
            WINDOW_FRAME_MAX_CORNER_INSET as f32,
        ) as i8
    };
    let stroke_width = ctx
        .global_style()
        .visuals
        .window_stroke
        .width
        .max(WINDOW_FRAME_MIN_BORDER_WIDTH);
    let content_inset = if custom_window_surface {
        stroke_width.ceil() + inner_margin as f32
    } else {
        0.0
    };

    set_main_window_frame_rect(ctx, frame_rect);
    set_main_window_surface_rect(ctx, frame_rect.shrink(content_inset));

    // KDE/KWin and compatible Wayland compositors apply blur only to the
    // rounded main surface. Wayland has no client-side shadow margin.
    let native_pixels_per_point = ctx
        .input(|input| input.viewport().native_pixels_per_point)
        .unwrap_or_else(|| ctx.pixels_per_point());
    let points_to_surface = ctx.pixels_per_point() / native_pixels_per_point.max(0.01);
    crate::ui_theme::platform_backdrop::set_blur_region(
        frame_rect,
        corner_radius,
        points_to_surface,
        ctx.pixels_per_point(),
        custom_window_surface,
        maximized || fullscreen,
    );
    // Update native shadow geometry only after the platform backend received
    // this frame's active flag and effective corner radius.
    refresh_main_window_shadow(ctx);

    if custom_window_surface {
        let border_color = crate::ui_theme::active_theme_paint_tokens(ctx)
            .map(|tokens| tokens.palette_border)
            .unwrap_or(visuals.window_stroke.color);
        let surface_fill = crate::ui_theme::main_view_surface_color(
            ctx,
            &settings.main_view_background,
            settings.main_view_background_opacity,
        );
        let shadow =
            if external_shadow_backend || !WINDOW_FRAME_SHADOW_ENABLED || shadow_color[3] == 0 {
                egui::epaint::Shadow::NONE
            } else {
                configured_shadow
            };

        egui::Frame::new()
            .fill(surface_fill)
            .stroke(egui::Stroke::new(stroke_width, border_color))
            .corner_radius(corner_radius)
            .inner_margin(egui::Margin::same(inner_margin))
            .outer_margin(egui::Margin::same(surface_inset as i8))
            .shadow(shadow)
            .show(ui, add_contents);
    } else {
        add_contents(ui);
    }
}

/// Resolve the opt-in table above against the current desktop/OS family.
/// KDE is detected from the standard XDG desktop/session environment values;
/// Windows versions are read through RtlGetVersion so application manifests do
/// not cause GetVersionEx-style compatibility misreporting.
fn window_frame_enabled_on_current_desktop() -> bool {
    static ENABLED: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ENABLED.get_or_init(detect_window_frame_environment)
}

fn detect_window_frame_environment() -> bool {
    #[cfg(target_os = "linux")]
    {
        let desktop = std::env::var("XDG_CURRENT_DESKTOP").unwrap_or_default();
        let session = std::env::var("XDG_SESSION_DESKTOP").unwrap_or_default();
        let values = desktop
            .split([':', ';'])
            .chain(session.split([':', ';']))
            .map(|value| value.trim().to_ascii_lowercase())
            .collect::<Vec<_>>();
        let has = |needle: &str| values.iter().any(|value| value.contains(needle));
        if has("cosmic") {
            WINDOW_FRAME_ON_COSMIC
        } else if has("kde") || has("plasma") {
            WINDOW_FRAME_ON_KDE
        } else if has("xfce") {
            WINDOW_FRAME_ON_XFCE
        } else if has("gnome") || has("cinnamon") || has("mate") || has("budgie") {
            WINDOW_FRAME_ON_GNOME_COMPATIBLE
        } else {
            WINDOW_FRAME_ON_OTHER_LINUX_DESKTOPS
        }
    }

    #[cfg(target_os = "windows")]
    {
        match windows_version_family() {
            WindowsVersionFamily::Windows8 => WINDOW_FRAME_ON_WINDOWS_8,
            WindowsVersionFamily::Windows10 => WINDOW_FRAME_ON_WINDOWS_10,
            WindowsVersionFamily::Windows11 => WINDOW_FRAME_ON_WINDOWS_11,
            WindowsVersionFamily::Other => WINDOW_FRAME_ON_OTHER_WINDOWS_VERSIONS,
        }
    }

    #[cfg(not(any(target_os = "linux", target_os = "windows")))]
    {
        WINDOW_FRAME_ON_MACOS_AND_OTHER_PLATFORMS
    }
}

#[cfg(target_os = "windows")]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum WindowsVersionFamily {
    Windows8,
    Windows10,
    Windows11,
    Other,
}

#[cfg(target_os = "windows")]
#[repr(C)]
struct RtlOsVersionInfoW {
    size: u32,
    major: u32,
    minor: u32,
    build: u32,
    platform_id: u32,
    service_pack: [u16; 128],
}

#[cfg(target_os = "windows")]
#[link(name = "ntdll")]
unsafe extern "system" {
    fn RtlGetVersion(version_information: *mut RtlOsVersionInfoW) -> i32;
}

#[cfg(target_os = "windows")]
fn windows_version_family() -> WindowsVersionFamily {
    let mut version = RtlOsVersionInfoW {
        size: std::mem::size_of::<RtlOsVersionInfoW>() as u32,
        major: 0,
        minor: 0,
        build: 0,
        platform_id: 0,
        service_pack: [0; 128],
    };

    // SAFETY: the structure matches RTL_OSVERSIONINFOW and its size field is set.
    let status = unsafe { RtlGetVersion(&mut version) };
    if status != 0 {
        return WindowsVersionFamily::Other;
    }

    match (version.major, version.minor, version.build) {
        (6, 2 | 3, _) => WindowsVersionFamily::Windows8,
        (10, 0, 0..22_000) => WindowsVersionFamily::Windows10,
        (10, 0, 22_000..) => WindowsVersionFamily::Windows11,
        _ => WindowsVersionFamily::Other,
    }
}

/// Return the transparent native-client margin around the rounded surface.
///
/// Native window managers/compositors own shadows outside the client surface
/// on Wayland, X11, Windows, and macOS. Those platforms never reserve a client
/// shadow margin, so the visible frame does not change window geometry. Only
/// unsupported platforms use the in-surface egui shadow fallback.
pub(crate) fn main_window_surface_inset(ctx: &egui::Context) -> f32 {
    if crate::ui_theme::platform_backdrop::uses_external_window_shadow() {
        return 0.0;
    }

    let shadow = configured_window_frame_shadow(ctx);
    let shadow_visible = WINDOW_FRAME_SHADOW_ENABLED && shadow.color.to_srgba_unmultiplied()[3] > 0;
    let shadow_inset = if shadow_visible {
        client_shadow_inset(shadow)
    } else {
        0.0
    };

    WINDOW_FRAME_WINDOW_GAP.max(shadow_inset).clamp(0.0, 120.0)
}

/// The same style is used for the Wayland compositor shadow and the egui
/// fallback, keeping color, blur, spread, and offset consistent across systems.
fn configured_window_frame_shadow(ctx: &egui::Context) -> egui::epaint::Shadow {
    if WINDOW_FRAME_USE_THEME_SHADOW {
        ctx.global_style().visuals.window_shadow
    } else {
        egui::epaint::Shadow {
            offset: WINDOW_FRAME_SHADOW_OFFSET,
            blur: WINDOW_FRAME_SHADOW_BLUR,
            spread: WINDOW_FRAME_SHADOW_SPREAD,
            color: WINDOW_FRAME_SHADOW_COLOR,
        }
    }
}

/// Apply the same focus-dependent opacity to compositor and client-side shadows.
fn effective_window_frame_shadow(ctx: &egui::Context) -> egui::epaint::Shadow {
    let mut shadow = configured_window_frame_shadow(ctx);
    if !ctx.input(|input| input.viewport().focused.unwrap_or(true)) {
        let [red, green, blue, alpha] = shadow.color.to_srgba_unmultiplied();
        let faded_alpha = (f32::from(alpha) * WINDOW_FRAME_UNFOCUSED_SHADOW_OPACITY)
            .round()
            .clamp(0.0, 255.0) as u8;
        shadow.color = egui::Color32::from_rgba_unmultiplied(red, green, blue, faded_alpha);
    }
    shadow
}

/// Outer extent required by egui's client-side shadow, in logical points.
/// Use egui's own margin calculation so blur, spread, and directional offsets
/// stay in sync with the renderer; add a small rasterization safety margin.
fn client_shadow_inset(shadow: egui::epaint::Shadow) -> f32 {
    let margin = shadow.margin();
    (margin
        .left
        .max(margin.right)
        .max(margin.top)
        .max(margin.bottom)
        .max(0.0)
        + WINDOW_FRAME_CLIENT_SHADOW_SAFETY_MARGIN)
        .ceil()
}

fn limit_corner_radius(radius: egui::CornerRadius) -> egui::CornerRadius {
    egui::CornerRadius {
        nw: radius.nw.min(WINDOW_FRAME_MAX_CORNER_RADIUS),
        ne: radius.ne.min(WINDOW_FRAME_MAX_CORNER_RADIUS),
        sw: radius.sw.min(WINDOW_FRAME_MAX_CORNER_RADIUS),
        se: radius.se.min(WINDOW_FRAME_MAX_CORNER_RADIUS),
    }
}

/// Return the theme's root-frame corner radii after applying the frame's hard limit.
/// A tiled, snapped or vertically maximized window meets a screen edge or a
/// neighbor, so it is square.
pub(crate) fn main_window_frame_corner_radius(ctx: &egui::Context) -> egui::CornerRadius {
    if crate::ui_theme::platform_backdrop::window_is_tiled() {
        return egui::CornerRadius::ZERO;
    }
    limit_corner_radius(crate::ui_theme::window_corner_radius(ctx))
}

/// Resolve caption-button rounding from the theme's semantic Subtle preset.
/// Zero is a valid radius; larger theme values are capped by the constant above.
fn caption_button_corner_radius(subtle_radius: u8) -> egui::CornerRadius {
    egui::CornerRadius::same(subtle_radius.min(WINDOW_FRAME_MAX_CAPTION_BUTTON_RADIUS))
}

pub(crate) fn main_window_caption_button_corner_radius(ctx: &egui::Context) -> egui::CornerRadius {
    // In the application-managed shell, caption controls follow the theme's
    // semantic Subtle preset rather than its title-bar/window outer radius.
    // This lets square/classic themes (including Win98) keep square controls.
    caption_button_corner_radius(crate::ui_theme::subtle_corner_radius(ctx))
}

/// The native title bar is independent of root-frame ownership in Default mode.
/// Application managed always uses the application's title bar. OS/DE managed
/// uses a native title bar on Windows and on backends without border-only
/// decoration support; X11 can retain the application's title bar with a
/// compositor-managed resize border.
pub(crate) fn uses_native_titlebar(settings: &AppSettings) -> bool {
    match settings.window_frame_mode.as_str() {
        "application_managed" => false,
        "os_managed" => {
            !crate::ui_theme::platform_backdrop::supports_frame_only_window_decorations()
        }
        _ => settings.show_titlebar,
    }
}

/// Whether the decorative root frame should be rendered before maximize/fullscreen checks.
pub(crate) fn window_frame_active_for_settings(settings: &AppSettings) -> bool {
    match settings.window_frame_mode.as_str() {
        "os_managed" => false,
        "application_managed" => true,
        _ => !settings.show_titlebar && window_frame_enabled_on_current_desktop(),
    }
}

/// Initial and runtime native decoration request corresponding to the selected ownership mode.
pub(crate) fn native_decorations_enabled(settings: &AppSettings) -> bool {
    match settings.window_frame_mode.as_str() {
        "application_managed" => false,
        "os_managed" => true,
        _ => settings.show_titlebar,
    }
}

fn os_managed_decoration_mode(frame_only_supported: bool) -> NativeWindowDecorationMode {
    if frame_only_supported {
        NativeWindowDecorationMode::FrameOnly
    } else {
        // On Windows, border-only WS_THICKFRAME styling produces a legacy
        // native frame. Use the normal OS decoration instead. This is also
        // the only supported mode on standard Wayland.
        NativeWindowDecorationMode::Default
    }
}

fn native_decoration_mode(settings: &AppSettings) -> NativeWindowDecorationMode {
    match settings.window_frame_mode.as_str() {
        "os_managed" => os_managed_decoration_mode(
            crate::ui_theme::platform_backdrop::supports_frame_only_window_decorations(),
        ),
        "application_managed" => NativeWindowDecorationMode::None,
        "default" | "" => {
            if settings.show_titlebar {
                NativeWindowDecorationMode::Default
            } else {
                NativeWindowDecorationMode::None
            }
        }
        _ => {
            if settings.show_titlebar {
                NativeWindowDecorationMode::Default
            } else {
                NativeWindowDecorationMode::None
            }
        }
    }
}

/// Keep Winit's decoration request and native X11 frame-only override in sync.
/// The native override is applied one frame after sending Decorations so Winit
/// cannot immediately overwrite the platform-specific hint.
pub(crate) fn sync_native_window_decorations(ctx: &egui::Context, settings: &AppSettings) {
    let decorations_enabled = native_decorations_enabled(settings);
    let mode = native_decoration_mode(settings);
    let mode_code = match mode {
        NativeWindowDecorationMode::Default => 0,
        NativeWindowDecorationMode::FrameOnly => 1,
        NativeWindowDecorationMode::None => 2,
    } | (u8::from(decorations_enabled) << 2);

    let previous = LAST_NATIVE_DECORATION_STATE.swap(mode_code, Ordering::Relaxed);
    if previous != mode_code {
        // The first value is already reflected in NativeOptions. On subsequent
        // changes, tell the backend whether Winit will actually rewrite the
        // Win32 style; if the decoration boolean stays the same, the backend
        // must restore its saved pre-override style itself.
        let winit_style_changed =
            previous != DECORATION_STATE_UNINITIALIZED && (previous & 0b100) != (mode_code & 0b100);
        NATIVE_DECORATION_STYLE_CHANGED.store(winit_style_changed, Ordering::Relaxed);
        crate::ui_theme::platform_backdrop::prepare_native_window_decoration_mode(
            mode,
            decorations_enabled,
        );
        ctx.send_viewport_cmd_to(
            egui::ViewportId::ROOT,
            egui::ViewportCommand::Decorations(decorations_enabled),
        );
        NATIVE_DECORATION_APPLY_PENDING.store(true, Ordering::Relaxed);
        ctx.request_repaint();
        return;
    }

    if NATIVE_DECORATION_APPLY_PENDING.swap(false, Ordering::Relaxed) {
        let winit_style_changed = NATIVE_DECORATION_STYLE_CHANGED.swap(false, Ordering::Relaxed);
        crate::ui_theme::platform_backdrop::set_native_window_decoration_mode(
            mode,
            winit_style_changed,
            native_decorations_enabled(settings),
        );
    }
}

/// Rebuild the compositor shadow from the current effective frame radius.
/// Settings live in a separate viewport and can change after the main frame's
/// normal update pass, so the Settings UI calls this immediately after applying
/// a corner-radius override as well.
pub(crate) fn refresh_main_window_shadow(ctx: &egui::Context) {
    let maximized = ctx.input(|input| input.viewport().maximized.unwrap_or(false));
    let fullscreen = ctx.input(|input| input.viewport().fullscreen.unwrap_or(false));
    let custom_window_surface = main_window_custom_surface_active(ctx) && !maximized && !fullscreen;
    let corner_radius = if custom_window_surface {
        main_window_frame_corner_radius(ctx)
    } else {
        egui::CornerRadius::ZERO
    };
    let corner_radii = [
        corner_radius.nw,
        corner_radius.ne,
        corner_radius.sw,
        corner_radius.se,
    ];

    let shadow = effective_window_frame_shadow(ctx);
    let color = shadow.color.to_srgba_unmultiplied();
    let style = crate::ui_theme::platform_backdrop::NativeWindowShadowStyle {
        offset: shadow.offset,
        blur: shadow.blur,
        spread: shadow.spread,
        color,
    };

    // A native Wayland shadow remains outside the client surface, so it cannot
    // affect KWin's snap geometry. On unsupported compositors, do not add a
    // client-painted shadow that would enlarge the client surface geometry.
    let _ = crate::ui_theme::platform_backdrop::set_native_window_shadow(
        custom_window_surface && WINDOW_FRAME_SHADOW_ENABLED && color[3] > 0,
        corner_radii,
        style,
    );
}

/// Whether the current frame pass is drawing the undecorated custom window shell.
/// Child surfaces use this to avoid painting a second translucent backdrop over
/// the parent frame's single glass/background layer.
pub(crate) fn main_window_custom_surface_active(ctx: &egui::Context) -> bool {
    ctx.data(|data| {
        data.get_temp::<bool>(egui::Id::unique(MAIN_WINDOW_CUSTOM_SURFACE_ACTIVE_ID))
            .unwrap_or(false)
    })
}

/// Cache the outer frame bounds for resize hit areas.
fn set_main_window_frame_rect(ctx: &egui::Context, rect: egui::Rect) {
    ctx.data_mut(|data| {
        data.insert_temp(egui::Id::unique(MAIN_WINDOW_FRAME_RECT_ID), rect);
    });
}

pub(crate) fn main_window_frame_rect(ctx: &egui::Context) -> egui::Rect {
    ctx.data(|data| data.get_temp::<egui::Rect>(egui::Id::unique(MAIN_WINDOW_FRAME_RECT_ID)))
        .unwrap_or_else(|| ctx.input(|input| input.viewport_rect()))
}

/// Cache the child-content bounds for controls and dialogs that must stay inside
/// the rounded shell, clear of its border and corner padding.
fn set_main_window_surface_rect(ctx: &egui::Context, rect: egui::Rect) {
    ctx.data_mut(|data| {
        data.insert_temp(egui::Id::unique(MAIN_WINDOW_SURFACE_RECT_ID), rect);
    });
}

pub(crate) fn main_window_surface_rect(ctx: &egui::Context) -> egui::Rect {
    ctx.data(|data| data.get_temp::<egui::Rect>(egui::Id::unique(MAIN_WINDOW_SURFACE_RECT_ID)))
        .unwrap_or_else(|| ctx.input(|input| input.viewport_rect()))
}

pub(crate) fn main_window_surface_top_inset(ctx: &egui::Context) -> f32 {
    let viewport = ctx.input(|input| input.viewport_rect());
    (main_window_surface_rect(ctx).top() - viewport.top()).max(0.0)
}

pub(crate) fn main_window_surface_bottom_inset(ctx: &egui::Context) -> f32 {
    let viewport = ctx.input(|input| input.viewport_rect());
    (viewport.bottom() - main_window_surface_rect(ctx).bottom()).max(0.0)
}

#[cfg(test)]
mod shadow_margin_tests {
    use super::*;

    #[test]
    fn os_managed_uses_frame_only_when_the_backend_supports_it() {
        assert_eq!(
            os_managed_decoration_mode(true),
            NativeWindowDecorationMode::FrameOnly,
        );
        assert_eq!(
            os_managed_decoration_mode(false),
            NativeWindowDecorationMode::Default,
        );
    }

    #[test]
    fn caption_button_subtle_radius_allows_square_themes() {
        assert_eq!(caption_button_corner_radius(0), egui::CornerRadius::ZERO);
    }

    #[test]
    fn caption_button_subtle_radius_is_applied_symmetrically() {
        assert_eq!(caption_button_corner_radius(4), egui::CornerRadius::same(4));
    }

    #[test]
    fn caption_button_subtle_radius_respects_maximum() {
        assert_eq!(
            caption_button_corner_radius(u8::MAX),
            egui::CornerRadius::same(WINDOW_FRAME_MAX_CAPTION_BUTTON_RADIUS),
        );
    }

    #[test]
    fn caption_button_radius_uses_the_subtle_preset_and_allows_zero() {
        assert_eq!(
            egui::CornerRadius::same(0.min(WINDOW_FRAME_MAX_CAPTION_BUTTON_RADIUS)),
            egui::CornerRadius::ZERO,
        );
        assert_eq!(
            egui::CornerRadius::same(4.min(WINDOW_FRAME_MAX_CAPTION_BUTTON_RADIUS)),
            egui::CornerRadius::same(4),
        );
    }

    #[test]
    fn client_shadow_inset_uses_egui_shadow_margin_and_safety_padding() {
        let shadow = egui::epaint::Shadow {
            offset: [0, 2],
            blur: 12,
            spread: 0,
            color: egui::Color32::from_black_alpha(88),
        };

        // egui's shadow margin is blur / 2 plus the greatest positive offset:
        // 6 + 2, followed by the two-point clipping safety margin.
        assert_eq!(client_shadow_inset(shadow), 10.0);
    }

    #[test]
    fn client_shadow_inset_accounts_for_negative_offsets_and_spread() {
        let shadow = egui::epaint::Shadow {
            offset: [-5, -3],
            blur: 10,
            spread: 4,
            color: egui::Color32::from_black_alpha(88),
        };

        // The largest side is 4 + 5 + 5 + 2.0 safety points.
        assert_eq!(client_shadow_inset(shadow), 16.0);
    }
}
