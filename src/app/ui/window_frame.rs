//! Root surface for the main application window.
//!
//! This module owns the custom window frame, its geometry cache, and the
//! platform-specific spacing/shadow policy around the root surface.

use eframe::egui;

use crate::settings::AppSettings;

/// Minimum native client size for the main application window, in logical points.
pub(crate) const MAIN_WINDOW_MIN_INNER_SIZE: [f32; 2] = [512.0, 512.0];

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
/// Multiplier applied to shadow opacity while the main window is unfocused.
/// Lower values make the inactive window's shadow less prominent.
const WINDOW_FRAME_UNFOCUSED_SHADOW_OPACITY: f32 = 0.55;
/// Caption-control corner radius while the custom window frame is active.
const WINDOW_FRAME_CAPTION_BUTTON_RADIUS: u8 = 8;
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
    let custom_window_surface = custom_window_surface
        && window_frame_enabled_on_current_desktop()
        && !maximized
        && !fullscreen;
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
    let corner_radii = [
        corner_radius.nw,
        corner_radius.ne,
        corner_radius.sw,
        corner_radius.se,
    ];
    let visuals = ctx.global_style().visuals.clone();
    let mut configured_shadow = if WINDOW_FRAME_USE_THEME_SHADOW {
        visuals.window_shadow
    } else {
        egui::epaint::Shadow {
            offset: WINDOW_FRAME_SHADOW_OFFSET,
            blur: WINDOW_FRAME_SHADOW_BLUR,
            spread: WINDOW_FRAME_SHADOW_SPREAD,
            color: WINDOW_FRAME_SHADOW_COLOR,
        }
    };
    let window_focused = ctx.input(|input| input.viewport().focused.unwrap_or(true));
    if !window_focused {
        let [red, green, blue, alpha] = configured_shadow.color.to_srgba_unmultiplied();
        let faded_alpha = (f32::from(alpha) * WINDOW_FRAME_UNFOCUSED_SHADOW_OPACITY)
            .round()
            .clamp(0.0, 255.0) as u8;
        configured_shadow.color = egui::Color32::from_rgba_unmultiplied(
            red,
            green,
            blue,
            faded_alpha,
        );
    }
    let shadow_color = configured_shadow.color.to_srgba_unmultiplied();
    let native_shadow_style = crate::ui_theme::platform_backdrop::NativeWindowShadowStyle {
        offset: configured_shadow.offset,
        blur: configured_shadow.blur,
        spread: configured_shadow.spread,
        color: shadow_color,
    };
    // On Wayland, use a compositor-owned shadow. It is not part of the client
    // surface geometry, so KWin can snap and tile using the visible frame bounds.
    // If the compositor has no native-shadow protocol, omit the client-painted
    // shadow rather than reintroducing a shadow-sized client surface margin.
    let _ = crate::ui_theme::platform_backdrop::set_native_window_shadow(
        custom_window_surface && WINDOW_FRAME_SHADOW_ENABLED && shadow_color[3] > 0,
        corner_radii,
        native_shadow_style,
    );
    let native_shadow_active =
        crate::ui_theme::platform_backdrop::native_window_shadow_active();
    let is_wayland_window = crate::ui_theme::platform_backdrop::is_wayland_window();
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
        WINDOW_FRAME_CONTENT_INSET
            .round()
            .clamp(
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
    );

    if custom_window_surface {
        let border_color = crate::ui_theme::active_theme_paint_tokens(ctx)
            .map(|tokens| tokens.palette_border)
            .unwrap_or(visuals.window_stroke.color);
        let surface_fill = crate::ui_theme::main_view_surface_color(
            ctx,
            &settings.main_view_background,
            settings.main_view_background_opacity,
        );
        let shadow = if native_shadow_active
            || is_wayland_window
            || !WINDOW_FRAME_SHADOW_ENABLED
            || shadow_color[3] == 0
        {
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

/// Return the configured transparent gap around the rounded surface on
/// platforms using a client-side shadow. Wayland keeps the full surface bounds
/// aligned with the visible frame and delegates shadows to the compositor.
pub(crate) fn main_window_surface_inset(_ctx: &egui::Context) -> f32 {
    if crate::ui_theme::platform_backdrop::is_wayland_window() {
        0.0
    } else {
        WINDOW_FRAME_WINDOW_GAP.max(0.0)
    }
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
pub(crate) fn main_window_frame_corner_radius(ctx: &egui::Context) -> egui::CornerRadius {
    limit_corner_radius(crate::ui_theme::window_corner_radius(ctx))
}

/// Rounded control corners used while the custom window frame is active.
pub(crate) fn main_window_caption_button_corner_radius() -> egui::CornerRadius {
    egui::CornerRadius::same(WINDOW_FRAME_CAPTION_BUTTON_RADIUS)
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
