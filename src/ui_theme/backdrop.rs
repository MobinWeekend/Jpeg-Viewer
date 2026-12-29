//! Native backdrop effects and title-bar surface integration.

use super::colors::{main_accent_color, main_view_background_color, with_alpha};
use super::external::active_theme_paint_tokens;
use eframe::egui;

const OS_BACKGROUND_BLUR_ID: &str = "jpeg_viewer_os_background_blur_preference";
const OS_BACKGROUND_BLUR_CONFIGURED_ID: &str =
    "jpeg_viewer_os_background_blur_preference_configured";
const OS_BACKGROUND_BLUR_FULLSCREEN_DISABLE_ID: &str =
    "jpeg_viewer_os_background_blur_fullscreen_disable";
const OS_BACKGROUND_BLUR_TILED_DISABLE_ID: &str = "jpeg_viewer_os_background_blur_tiled_disable";
const OS_BACKGROUND_BLUR_APPLIED_ID: &str = "jpeg_viewer_os_background_blur_applied";
const OS_BACKGROUND_BLUR_STYLED_ID: &str = "jpeg_viewer_os_background_blur_styled";
const OS_BACKGROUND_BLUR_CHECKED_ID: &str = "jpeg_viewer_os_background_blur_checked";
/// Seconds between checks for desktop or compositor changes.
const OS_BACKGROUND_BLUR_CHECK_INTERVAL: f64 = 1.0;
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
    let effective_mode = effective_title_bar_color_mode(ctx, color_mode);
    title_bar_surface_color_resolved(ctx, opacity, &effective_mode, main_view_background)
}

fn title_bar_surface_color_resolved(
    ctx: &egui::Context,
    opacity: u8,
    effective_mode: &str,
    main_view_background: &str,
) -> egui::Color32 {
    let visuals = &ctx.global_style().visuals;
    let color = match effective_mode {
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

/// Resolve the title-bar surface using the user's saved choice and the active theme.
/// The `main_view` path intentionally delegates to `main_view_surface_color` so it
/// remains pixel-identical to the title bar's previous appearance.
pub fn title_bar_surface_color_for_settings(
    ctx: &egui::Context,
    settings: &crate::settings::AppSettings,
) -> egui::Color32 {
    let mode = super::preferences::title_bar_color_mode(settings, ctx);
    if mode == "main_view" {
        return main_view_surface_color(
            ctx,
            &settings.main_view_background,
            settings.main_view_background_opacity,
        );
    }

    let opacity = if os_background_blur_enabled(ctx) {
        active_theme_paint_tokens(ctx)
            .and_then(|tokens| tokens.titlebar_opacity)
            .map(|value| (value.clamp(0.0, 1.0) * 255.0).round() as u8)
            .unwrap_or(198)
    } else {
        255
    };
    title_bar_surface_color_resolved(ctx, opacity, &mode, &settings.main_view_background)
}

/// Return a solid RGB caption override for native window decorations.
/// `color_mode` must already be resolved against saved settings and the active
/// theme. `None` restores the operating system's own title-bar color.
pub fn native_title_bar_color(
    ctx: &egui::Context,
    color_mode: &str,
    main_view_background: &str,
) -> Option<[u8; 3]> {
    let visuals = &ctx.global_style().visuals;
    // Callers pass the mode resolved from the user's saved choice and active
    // theme. Do not resolve it again from the context cache: on the first frame,
    // the persisted settings may be available before that cache is initialized.
    let color = match color_mode {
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

/// Control whether an OS-reported snapped/arranged window suppresses the glass effect.
pub fn set_disable_os_background_blur_when_tiled(ctx: &egui::Context, disabled: bool) {
    ctx.data_mut(|data| {
        data.insert_temp(
            egui::Id::unique(OS_BACKGROUND_BLUR_TILED_DISABLE_ID),
            disabled,
        );
    });
    sync_os_background_blur(ctx);
}

pub fn disable_os_background_blur_when_tiled_preference(ctx: &egui::Context) -> bool {
    ctx.data(|data| {
        data.get_temp::<bool>(egui::Id::unique(OS_BACKGROUND_BLUR_TILED_DISABLE_ID))
            .unwrap_or(true)
    })
}

/// Query the platform's explicit native snapped/arranged state. Do not infer
/// tiling from monitor edges or window dimensions: those heuristics misclassify
/// intentionally sized windows and cannot reliably distinguish compositor state.
fn native_window_is_arranged(ctx: &egui::Context) -> bool {
    let (fullscreen, maximized) = ctx.input(|input| {
        let viewport = input.viewport();
        (
            viewport.fullscreen.unwrap_or(false),
            viewport.maximized.unwrap_or(false),
        )
    });

    // Fullscreen and ordinary full-window maximize keep their separate behavior.
    if fullscreen || maximized {
        return false;
    }

    crate::ui_theme::platform_backdrop::is_native_window_arranged()
}

/// Whether surfaces may be drawn see-through: glass is wanted and the native
/// effect is really running. Otherwise every glass surface must be opaque.
pub fn os_background_blur_enabled(ctx: &egui::Context) -> bool {
    os_background_blur_requested(ctx) && super::platform_backdrop::is_active()
}

/// Whether the native effect should be asked for. This returns false when the
/// preference is off, the active theme or desktop does not permit the effect,
/// or the configured fullscreen/native-arrangement suppression is active.
fn os_background_blur_requested(ctx: &egui::Context) -> bool {
    let requested = os_background_blur_preference(ctx);
    if !requested || !super::platform_backdrop::surface_can_be_translucent() {
        return false;
    }

    // The compositor's own frosted-window setting is cached as a platform
    // capability. Rendering only consumes this generic allow/deny value; it does
    // not inspect a theme or desktop identity.
    let desktop_allows_frosted = ctx
        .data(|data| data.get_temp::<bool>(egui::Id::unique("jpeg_viewer_desktop_allows_frosted")))
        .unwrap_or(true);
    let theme_allows_transparency =
        super::preferences::active_theme_feature_preferences(ctx).supports_window_transparency;
    if !desktop_allows_frosted || !theme_allows_transparency {
        return false;
    }

    let (fullscreen, maximized) = ctx.input(|input| {
        let viewport = input.viewport();
        (
            viewport.fullscreen.unwrap_or(false),
            viewport.maximized.unwrap_or(false),
        )
    });
    // Some desktops frost floating windows but not maximized ones.
    let desktop_allows_maximized = ctx
        .data(|data| {
            data.get_temp::<bool>(egui::Id::unique(
                "jpeg_viewer_desktop_allows_frosted_maximized",
            ))
        })
        .unwrap_or(true);
    if (maximized || fullscreen) && !desktop_allows_maximized {
        return false;
    }

    let suppressed_in_fullscreen =
        fullscreen && disable_os_background_blur_in_fullscreen_preference(ctx);
    let suppressed_when_tiled = !fullscreen
        && disable_os_background_blur_when_tiled_preference(ctx)
        && native_window_is_arranged(ctx);

    !suppressed_in_fullscreen && !suppressed_when_tiled
}

/// Read the desktop's own frosted-window settings into the context.
pub(super) fn update_desktop_frosted_settings(ctx: &egui::Context) {
    let dark = ctx.global_style().visuals.dark_mode;
    let windows = super::platform::detect_platform_frosted_windows(dark).unwrap_or(true);
    let maximized = super::platform::detect_platform_frosted_maximized(dark).unwrap_or(true);
    ctx.data_mut(|data| {
        data.insert_temp(
            egui::Id::unique("jpeg_viewer_desktop_allows_frosted"),
            windows,
        );
        data.insert_temp(
            egui::Id::unique("jpeg_viewer_desktop_allows_frosted_maximized"),
            maximized,
        );
    });
}

/// Record which backdrop state the current widget style was built for.
pub(super) fn mark_style_backdrop(ctx: &egui::Context) {
    let effective = os_background_blur_enabled(ctx);
    ctx.data_mut(|data| {
        data.insert_temp(egui::Id::unique(OS_BACKGROUND_BLUR_STYLED_ID), effective);
    });
}

/// Synchronize the native backdrop with the effective UI preference. Returns true if
/// the widget style no longer matches, so the caller can rebuild opacity-sensitive visuals.
pub fn sync_os_background_blur(ctx: &egui::Context) -> bool {
    let now = ctx.input(|input| input.time);
    let checked_id = egui::Id::unique(OS_BACKGROUND_BLUR_CHECKED_ID);
    let check_due = ctx
        .data(|data| data.get_temp::<f64>(checked_id))
        .is_none_or(|last| now - last >= OS_BACKGROUND_BLUR_CHECK_INTERVAL);
    if check_due {
        ctx.data_mut(|data| data.insert_temp(checked_id, now));
        update_desktop_frosted_settings(ctx);
    }

    let requested = os_background_blur_requested(ctx);
    let applied_id = egui::Id::unique(OS_BACKGROUND_BLUR_APPLIED_ID);
    let was_active = super::platform_backdrop::is_active();
    if ctx.data(|data| data.get_temp::<bool>(applied_id)) != Some(requested) {
        // The native module safely handles unsupported versions and desktops.
        super::platform_backdrop::set_enabled(requested);
        ctx.data_mut(|data| data.insert_temp(applied_id, requested));
        ctx.request_repaint();
    } else if requested && check_due {
        super::platform_backdrop::refresh();
    }
    if was_active != super::platform_backdrop::is_active() {
        ctx.request_repaint();
    }
    // Wake an idle window so that changes made in system settings are noticed.
    if os_background_blur_preference(ctx) {
        ctx.request_repaint_after(std::time::Duration::from_secs_f64(
            OS_BACKGROUND_BLUR_CHECK_INTERVAL,
        ));
    }

    ctx.data(|data| data.get_temp::<bool>(egui::Id::unique(OS_BACKGROUND_BLUR_STYLED_ID)))
        != Some(os_background_blur_enabled(ctx))
}

/// Paint a theme-declared bevel while respecting a rounded custom-frame control.
pub(crate) fn paint_theme_bevel_rounded(
    ui: &egui::Ui,
    rect: egui::Rect,
    radius: egui::CornerRadius,
    pressed: bool,
) {
    let Some(bevel) = active_theme_paint_tokens(ui.ctx()).and_then(|tokens| tokens.bevel) else {
        return;
    };
    let stroke_width = bevel.stroke;
    if stroke_width <= 0.0 || !stroke_width.is_finite() {
        return;
    }
    let (top_left_outer, top_left_inner, bottom_right_inner, bottom_right_outer) = if pressed {
        (
            bevel.shadow_outer,
            bevel.shadow_inner,
            bevel.highlight_inner,
            bevel.highlight_outer,
        )
    } else {
        (
            bevel.highlight_outer,
            bevel.highlight_inner,
            bevel.shadow_inner,
            bevel.shadow_outer,
        )
    };

    for (inset, color, top_left) in [
        (stroke_width * 0.5, top_left_outer, true),
        (stroke_width * 1.5, top_left_inner, true),
        (stroke_width * 0.5, bottom_right_outer, false),
        (stroke_width * 1.5, bottom_right_inner, false),
    ] {
        let bounds = rect.shrink(inset);
        if bounds.width() <= 0.0 || bounds.height() <= 0.0 {
            continue;
        }
        let radius = inset_corner_radius(radius, inset);
        let points = rounded_bevel_side_points(bounds, radius, top_left);
        ui.painter().add(egui::Shape::line(
            points,
            egui::Stroke::new(stroke_width, color),
        ));
    }
}

fn inset_corner_radius(radius: egui::CornerRadius, inset: f32) -> egui::CornerRadius {
    let inset = inset.ceil().clamp(0.0, u8::MAX as f32) as u8;
    egui::CornerRadius {
        nw: radius.nw.saturating_sub(inset),
        ne: radius.ne.saturating_sub(inset),
        sw: radius.sw.saturating_sub(inset),
        se: radius.se.saturating_sub(inset),
    }
}

fn push_rounded_arc(
    points: &mut Vec<egui::Pos2>,
    center: egui::Pos2,
    radius: f32,
    start: f32,
    end: f32,
) {
    if radius <= 0.0 {
        return;
    }
    const ARC_SEGMENTS: usize = 6;
    for step in 0..=ARC_SEGMENTS {
        let angle = start + (end - start) * step as f32 / ARC_SEGMENTS as f32;
        points.push(egui::pos2(
            center.x + radius * angle.cos(),
            center.y + radius * angle.sin(),
        ));
    }
}

fn rounded_bevel_side_points(
    rect: egui::Rect,
    radius: egui::CornerRadius,
    top_left: bool,
) -> Vec<egui::Pos2> {
    const ARC_SEGMENTS: usize = 6;
    let mut points = Vec::with_capacity(3 * ARC_SEGMENTS + 8);

    let nw = f32::from(radius.nw)
        .min(rect.width() * 0.5)
        .min(rect.height() * 0.5);
    let ne = f32::from(radius.ne)
        .min(rect.width() * 0.5)
        .min(rect.height() * 0.5);
    let sw = f32::from(radius.sw)
        .min(rect.width() * 0.5)
        .min(rect.height() * 0.5);
    let se = f32::from(radius.se)
        .min(rect.width() * 0.5)
        .min(rect.height() * 0.5);

    if top_left {
        // Highlight path: left edge, upper-left arc, top edge, upper-right arc.
        points.push(egui::pos2(rect.left(), rect.bottom() - sw));
        points.push(egui::pos2(rect.left(), rect.top() + nw));
        push_rounded_arc(
            &mut points,
            egui::pos2(rect.left() + nw, rect.top() + nw),
            nw,
            std::f32::consts::PI,
            std::f32::consts::PI * 1.5,
        );
        points.push(egui::pos2(rect.right() - ne, rect.top()));
        push_rounded_arc(
            &mut points,
            egui::pos2(rect.right() - ne, rect.top() + ne),
            ne,
            -std::f32::consts::FRAC_PI_2,
            0.0,
        );
    } else {
        // Shadow path: right edge, lower-right arc, bottom edge, lower-left arc.
        points.push(egui::pos2(rect.right(), rect.top() + ne));
        push_rounded_arc(
            &mut points,
            egui::pos2(rect.right() - ne, rect.top() + ne),
            ne,
            -std::f32::consts::FRAC_PI_2,
            0.0,
        );
        points.push(egui::pos2(rect.right(), rect.bottom() - se));
        push_rounded_arc(
            &mut points,
            egui::pos2(rect.right() - se, rect.bottom() - se),
            se,
            0.0,
            std::f32::consts::FRAC_PI_2,
        );
        points.push(egui::pos2(rect.left() + sw, rect.bottom()));
        push_rounded_arc(
            &mut points,
            egui::pos2(rect.left() + sw, rect.bottom() - sw),
            sw,
            std::f32::consts::FRAC_PI_2,
            std::f32::consts::PI,
        );
        points.push(egui::pos2(rect.left(), rect.bottom() - sw));
    }
    points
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

#[cfg(test)]
mod tests {
    use super::{main_view_surface_color, title_bar_surface_color_for_settings};
    use crate::settings::AppSettings;
    use eframe::egui;

    #[test]
    fn follow_main_view_uses_the_exact_main_view_surface_color() {
        let ctx = egui::Context::default();
        let mut settings = AppSettings::default();
        settings.title_bar_color_mode = "main_view".to_owned();
        settings.title_bar_color_mode_preference_configured = true;
        let expected = main_view_surface_color(
            &ctx,
            &settings.main_view_background,
            settings.main_view_background_opacity,
        );
        let actual = title_bar_surface_color_for_settings(&ctx, &settings);
        assert_eq!(actual, expected);
    }

    #[test]
    fn main_color_mode_uses_the_selected_accent_color() {
        let ctx = egui::Context::default();
        let mut settings = AppSettings::default();
        settings.title_bar_color_mode = "main_color".to_owned();
        settings.title_bar_color_mode_preference_configured = true;
        let actual = title_bar_surface_color_for_settings(&ctx, &settings);
        let [actual_red, actual_green, actual_blue, _] = actual.to_srgba_unmultiplied();
        let [expected_red, expected_green, expected_blue, _] =
            super::main_accent_color(&ctx).to_srgba_unmultiplied();
        assert_eq!(
            [actual_red, actual_green, actual_blue],
            [expected_red, expected_green, expected_blue],
        );
    }
}
