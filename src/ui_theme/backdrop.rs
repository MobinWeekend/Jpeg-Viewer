//! Native backdrop effects and title-bar surface integration.

use super::colors::{main_accent_color, main_view_background_color, with_alpha};
use super::external::active_theme_paint_tokens;
use eframe::egui;

const OS_BACKGROUND_BLUR_ID: &str = "jpeg_viewer_os_background_blur_preference";
const OS_BACKGROUND_BLUR_CONFIGURED_ID: &str =
    "jpeg_viewer_os_background_blur_preference_configured";
const OS_BACKGROUND_BLUR_FULLSCREEN_DISABLE_ID: &str =
    "jpeg_viewer_os_background_blur_fullscreen_disable";
const OS_BACKGROUND_BLUR_APPLIED_ID: &str = "jpeg_viewer_os_background_blur_applied";
const OS_BACKGROUND_BLUR_LAST_EFFECTIVE_ID: &str = "jpeg_viewer_os_background_blur_last_effective";
const MAIN_VIEW_OPACITY_ID: &str = "jpeg_viewer_main_view_opacity";
const MAIN_VIEW_OPACITY_CONFIGURED_ID: &str = "jpeg_viewer_main_view_opacity_configured";
const TITLE_BAR_COLOR_MODE_ID: &str = "jpeg_viewer_title_bar_color_mode";
const TITLE_BAR_COLOR_MODE_CONFIGURED_ID: &str = "jpeg_viewer_title_bar_color_mode_configured";
/// Resolve the solid/transparent surface used by the main view and docked sidebars.
/// Glass opacity is deliberately identical across these regions.
pub fn main_view_surface_color(
    ctx: &egui::Context,
    main_view_background: &str,
    opacity: f32,
) -> egui::Color32 {
    let color =
        main_view_background_color(main_view_background, ctx.global_style().visuals.dark_mode);
    if os_background_blur_enabled(ctx) {
        let effective_opacity = effective_main_view_opacity(ctx, opacity);
        with_alpha(color, (effective_opacity * 255.0).round() as u8)
    } else {
        color
    }
}

/// Resolve the custom title-bar surface from the selected color source.
/// `system` follows the active theme's neutral surface, `main_view` uses
/// the exact canvas background, and `main_color` uses the selected accent.
pub fn title_bar_surface_color(
    ctx: &egui::Context,
    opacity: u8,
    color_mode: &str,
    main_view_background: &str,
) -> egui::Color32 {
    let visuals = &ctx.global_style().visuals;
    let effective_mode = effective_title_bar_color_mode(ctx, color_mode);
    let color = match effective_mode.as_str() {
        "main_view" => main_view_background_color(main_view_background, visuals.dark_mode),
        "main_color" => main_accent_color(ctx),
        _ => active_theme_paint_tokens(ctx)
            .and_then(|tokens| tokens.titlebar_background)
            .unwrap_or_else(|| visuals.panel_fill),
    };
    let effective_opacity = if effective_mode == "main_view" && os_background_blur_enabled(ctx) {
        effective_main_view_opacity(ctx, f32::from(opacity) / 255.0)
    } else {
        f32::from(opacity) / 255.0
    };
    with_alpha(
        color,
        (effective_opacity.clamp(0.0, 1.0) * 255.0).round() as u8,
    )
}

/// Return a solid RGB caption override for native window decorations. `None`
/// means the operating system should restore its own title-bar color.
pub fn native_title_bar_color(
    ctx: &egui::Context,
    color_mode: &str,
    main_view_background: &str,
) -> Option<[u8; 3]> {
    let visuals = &ctx.global_style().visuals;
    let effective_mode = effective_title_bar_color_mode(ctx, color_mode);
    let color = match effective_mode.as_str() {
        "main_view" => main_view_background_color(main_view_background, visuals.dark_mode),
        "main_color" => main_accent_color(ctx),
        _ => return None,
    };
    let [r, g, b, _] = color.to_srgba_unmultiplied();
    Some([r, g, b])
}

/// Store the saved OS/DE backdrop value and its explicit-override marker, then
/// reconcile the effective preference against the active theme's default.
pub fn set_os_background_blur_preference(
    ctx: &egui::Context,
    settings: &crate::settings::AppSettings,
) {
    ctx.data_mut(|data| {
        data.insert_temp(
            egui::Id::unique(OS_BACKGROUND_BLUR_ID),
            settings.os_background_blur,
        );
        data.insert_temp(
            egui::Id::unique(OS_BACKGROUND_BLUR_CONFIGURED_ID),
            settings.os_background_blur_preference_configured,
        );
        data.insert_temp(
            egui::Id::unique(MAIN_VIEW_OPACITY_ID),
            settings.main_view_background_opacity,
        );
        data.insert_temp(
            egui::Id::unique(MAIN_VIEW_OPACITY_CONFIGURED_ID),
            settings.main_view_background_opacity_preference_configured,
        );
        data.insert_temp(
            egui::Id::unique(TITLE_BAR_COLOR_MODE_ID),
            settings.title_bar_color_mode.clone(),
        );
        data.insert_temp(
            egui::Id::unique(TITLE_BAR_COLOR_MODE_CONFIGURED_ID),
            settings.title_bar_color_mode_preference_configured,
        );
    });
    super::preferences::set_switch_style_preference(ctx, &settings.switch_style_preference);
    sync_os_background_blur(ctx);
}

/// Avoid rewriting context state each frame when the persisted setting snapshot
/// has not changed.
pub fn os_background_blur_settings_match(
    ctx: &egui::Context,
    settings: &crate::settings::AppSettings,
) -> bool {
    ctx.data(|data| {
        data.get_temp::<bool>(egui::Id::unique(OS_BACKGROUND_BLUR_ID))
            == Some(settings.os_background_blur)
            && data.get_temp::<bool>(egui::Id::unique(OS_BACKGROUND_BLUR_CONFIGURED_ID))
                == Some(settings.os_background_blur_preference_configured)
    })
}

/// Control whether the backdrop effect is disabled only while fullscreen.
pub fn set_disable_os_background_blur_in_fullscreen(ctx: &egui::Context, disabled: bool) {
    ctx.data_mut(|data| {
        data.insert_temp(
            egui::Id::unique(OS_BACKGROUND_BLUR_FULLSCREEN_DISABLE_ID),
            disabled,
        );
    });
    sync_os_background_blur(ctx);
}

pub fn effective_main_view_opacity(ctx: &egui::Context, fallback: f32) -> f32 {
    let (saved_value, explicitly_configured) = ctx.data(|data| {
        (
            data.get_temp::<f32>(egui::Id::unique(MAIN_VIEW_OPACITY_ID)),
            data.get_temp::<bool>(egui::Id::unique(MAIN_VIEW_OPACITY_CONFIGURED_ID))
                .unwrap_or(false),
        )
    });
    super::preferences::resolve_preference(
        None,
        explicitly_configured.then_some(saved_value.unwrap_or(fallback)),
        super::preferences::active_theme_feature_preferences(ctx).main_view_background_opacity,
        fallback,
    )
    .value
    .clamp(0.15, 1.0)
}

pub fn effective_title_bar_color_mode(ctx: &egui::Context, fallback: &str) -> String {
    let (saved_value, explicitly_configured) = ctx.data(|data| {
        (
            data.get_temp::<String>(egui::Id::unique(TITLE_BAR_COLOR_MODE_ID)),
            data.get_temp::<bool>(egui::Id::unique(TITLE_BAR_COLOR_MODE_CONFIGURED_ID))
                .unwrap_or(false),
        )
    });
    super::preferences::resolve_preference(
        None,
        explicitly_configured.then(|| saved_value.unwrap_or_else(|| fallback.to_owned())),
        super::preferences::active_theme_feature_preferences(ctx)
            .title_bar_color_mode
            .clone(),
        fallback.to_owned(),
    )
    .value
}

pub fn os_background_blur_preference(ctx: &egui::Context) -> bool {
    let (saved_value, explicitly_configured) = ctx.data(|data| {
        (
            data.get_temp::<bool>(egui::Id::unique(OS_BACKGROUND_BLUR_ID)),
            data.get_temp::<bool>(egui::Id::unique(OS_BACKGROUND_BLUR_CONFIGURED_ID))
                .unwrap_or(false),
        )
    });
    let theme_preference =
        super::preferences::active_theme_feature_preferences(ctx).os_background_blur;
    super::preferences::resolve_preference(
        None,
        explicitly_configured.then_some(saved_value.unwrap_or(true)),
        theme_preference,
        crate::settings::AppSettings::default().os_background_blur,
    )
    .value
}

pub fn disable_os_background_blur_in_fullscreen_preference(ctx: &egui::Context) -> bool {
    ctx.data(|data| {
        data.get_temp::<bool>(egui::Id::unique(OS_BACKGROUND_BLUR_FULLSCREEN_DISABLE_ID))
            .unwrap_or(true)
    })
}

/// Whether glass is currently effective for drawing UI surfaces. This returns false
/// when the preference is off, the active theme or desktop does not permit the
/// effect, or fullscreen suppression is enabled while the viewport is fullscreen.
pub fn os_background_blur_enabled(ctx: &egui::Context) -> bool {
    let requested = os_background_blur_preference(ctx);
    let fullscreen = ctx.input(|input| input.viewport().fullscreen.unwrap_or(false));
    let suppressed_in_fullscreen =
        fullscreen && disable_os_background_blur_in_fullscreen_preference(ctx);
    // The compositor's own frosted-window setting is cached as a platform
    // capability. Rendering only consumes this generic allow/deny value; it does
    // not inspect a theme or desktop identity.
    let desktop_allows_frosted = ctx
        .data(|data| data.get_temp::<bool>(egui::Id::unique("jpeg_viewer_desktop_allows_frosted")))
        .unwrap_or(true);
    let theme_allows_transparency =
        super::preferences::active_theme_feature_preferences(ctx).supports_window_transparency;
    requested && desktop_allows_frosted && theme_allows_transparency && !suppressed_in_fullscreen
}

/// Synchronize the native backdrop with the effective UI preference. Returns true if
/// the effective style changed, so the caller can rebuild opacity-sensitive widget visuals.
pub fn sync_os_background_blur(ctx: &egui::Context) -> bool {
    let effective = os_background_blur_enabled(ctx);
    let previous_effective = ctx
        .data(|data| data.get_temp::<bool>(egui::Id::unique(OS_BACKGROUND_BLUR_LAST_EFFECTIVE_ID)));
    let changed = previous_effective != Some(effective);
    if changed {
        ctx.data_mut(|data| {
            data.insert_temp(
                egui::Id::unique(OS_BACKGROUND_BLUR_LAST_EFFECTIVE_ID),
                effective,
            );
        });
    }

    let previous_native_request =
        ctx.data(|data| data.get_temp::<bool>(egui::Id::unique(OS_BACKGROUND_BLUR_APPLIED_ID)));
    if previous_native_request != Some(effective) {
        // The native module safely handles unsupported versions and desktops.
        crate::ui_theme::platform_backdrop::set_enabled(effective);
        ctx.data_mut(|data| {
            data.insert_temp(egui::Id::unique(OS_BACKGROUND_BLUR_APPLIED_ID), effective);
        });
    }
    changed
}

/// Paint a theme-declared raised/sunken bevel around a control.
/// The painter is generic; component style decides whether this should be used.
pub(crate) fn paint_theme_bevel(ui: &egui::Ui, rect: egui::Rect, pressed: bool) {
    let Some(bevel) = active_theme_paint_tokens(ui.ctx()).and_then(|tokens| tokens.bevel) else {
        return;
    };
    let stroke_width = bevel.stroke;
    if stroke_width <= 0.0 || !stroke_width.is_finite() {
        return;
    }
    let painter = ui.painter();
    let white = bevel.highlight_outer;
    let light = bevel.highlight_inner;
    let gray = bevel.shadow_inner;
    let black = bevel.shadow_outer;
    let (tl_outer, tl_inner, br_inner, br_outer) = if pressed {
        (black, gray, light, white)
    } else {
        (white, light, gray, black)
    };
    for (offset, color) in [
        (stroke_width * 0.5, tl_outer),
        (stroke_width * 1.5, tl_inner),
    ] {
        let stroke = egui::Stroke::new(stroke_width, color);
        painter.line_segment(
            [
                egui::pos2(rect.left() + offset, rect.top() + offset),
                egui::pos2(rect.right() - offset, rect.top() + offset),
            ],
            stroke,
        );
        painter.line_segment(
            [
                egui::pos2(rect.left() + offset, rect.top() + offset),
                egui::pos2(rect.left() + offset, rect.bottom() - offset),
            ],
            stroke,
        );
    }
    for (offset, color) in [
        (stroke_width * 0.5, br_outer),
        (stroke_width * 1.5, br_inner),
    ] {
        let stroke = egui::Stroke::new(stroke_width, color);
        painter.line_segment(
            [
                egui::pos2(rect.left() + offset, rect.bottom() - offset),
                egui::pos2(rect.right() - offset, rect.bottom() - offset),
            ],
            stroke,
        );
        painter.line_segment(
            [
                egui::pos2(rect.right() - offset, rect.top() + offset),
                egui::pos2(rect.right() - offset, rect.bottom() - offset),
            ],
            stroke,
        );
    }
}
