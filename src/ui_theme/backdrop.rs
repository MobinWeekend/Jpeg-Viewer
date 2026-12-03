//! Native backdrop effects and title-bar surface integration.

use super::colors::{main_accent_color, main_view_background_color, with_alpha};
use super::external::active_theme_paint_tokens;
use super::profiles::current_look_profile;
use eframe::egui;

const OS_BACKGROUND_BLUR_ID: &str = "jpeg_viewer_os_background_blur_preference";
const OS_BACKGROUND_BLUR_CONFIGURED_ID: &str =
    "jpeg_viewer_os_background_blur_preference_configured";
const OS_BACKGROUND_BLUR_FULLSCREEN_DISABLE_ID: &str =
    "jpeg_viewer_os_background_blur_fullscreen_disable";
const OS_BACKGROUND_BLUR_APPLIED_ID: &str = "jpeg_viewer_os_background_blur_applied";
const OS_BACKGROUND_BLUR_LAST_EFFECTIVE_ID: &str = "jpeg_viewer_os_background_blur_last_effective";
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
        with_alpha(color, (opacity.clamp(0.15, 1.0) * 255.0).round() as u8)
    } else {
        color
    }
}

/// Resolve the custom title-bar surface from the selected color source.
/// `system` follows the active UI profile's neutral surface, `main_view` uses
/// the exact canvas background, and `main_color` uses the selected accent.
pub fn title_bar_surface_color(
    ctx: &egui::Context,
    opacity: u8,
    color_mode: &str,
    main_view_background: &str,
) -> egui::Color32 {
    let visuals = &ctx.global_style().visuals;
    let color = match color_mode {
        "main_view" => main_view_background_color(main_view_background, visuals.dark_mode),
        "main_color" => main_accent_color(ctx),
        _ => active_theme_paint_tokens(ctx)
            .and_then(|tokens| tokens.titlebar_background)
            .unwrap_or_else(|| {
                if current_look_profile(ctx) == "win98" {
                    egui::Color32::from_rgb(0, 0, 128)
                } else {
                    visuals.panel_fill
                }
            }),
    };
    with_alpha(color, opacity)
}

/// Return a solid RGB caption override for native window decorations. `None`
/// means the operating system should restore its own title-bar color.
pub fn native_title_bar_color(
    ctx: &egui::Context,
    color_mode: &str,
    main_view_background: &str,
) -> Option<[u8; 3]> {
    let visuals = &ctx.global_style().visuals;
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
    });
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
/// when the preference is off, the Win98 profile is selected, or fullscreen suppression
/// is enabled while the native viewport is fullscreen.
pub fn os_background_blur_enabled(ctx: &egui::Context) -> bool {
    let requested = os_background_blur_preference(ctx);
    let fullscreen = ctx.input(|input| input.viewport().fullscreen.unwrap_or(false));
    let suppressed_in_fullscreen =
        fullscreen && disable_os_background_blur_in_fullscreen_preference(ctx);
    let cosmic_allows_frosted =
        current_look_profile(ctx) != "cosmic" || super::profiles::cosmic_frosted_preference(ctx);
    // Resolve capability from the active theme definition, not the paint adapter.
    // This makes the constraint switch atomically with the theme preference cache
    // and avoids consulting stale painter tokens during a profile transition.
    let theme_allows_transparency =
        super::preferences::active_theme_feature_preferences(ctx).supports_window_transparency;
    requested && cosmic_allows_frosted && theme_allows_transparency && !suppressed_in_fullscreen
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

/// Paint the classic Windows 98 two-pixel raised/sunken bevel around a control.
pub(crate) fn paint_win98_bevel(ui: &egui::Ui, rect: egui::Rect, pressed: bool) {
    let painter = ui.painter();
    let dark_mode = ui.visuals().dark_mode;
    let theme_bevel = active_theme_paint_tokens(ui.ctx()).and_then(|tokens| tokens.bevel);
    let (white, light, gray, black) = if let Some(bevel) = theme_bevel {
        (
            bevel.highlight_outer,
            bevel.highlight_inner,
            bevel.shadow_inner,
            bevel.shadow_outer,
        )
    } else {
        (
            if dark_mode {
                egui::Color32::from_rgb(83, 86, 91)
            } else {
                egui::Color32::WHITE
            },
            if dark_mode {
                egui::Color32::from_rgb(62, 65, 70)
            } else {
                egui::Color32::from_rgb(223, 223, 223)
            },
            if dark_mode {
                egui::Color32::from_rgb(25, 27, 30)
            } else {
                egui::Color32::from_rgb(128, 128, 128)
            },
            if dark_mode {
                egui::Color32::from_rgb(8, 9, 10)
            } else {
                egui::Color32::BLACK
            },
        )
    };
    let (tl_outer, tl_inner, br_inner, br_outer) = if pressed {
        (black, gray, light, white)
    } else {
        (white, light, gray, black)
    };
    for (offset, color) in [(0.5, tl_outer), (1.5, tl_inner)] {
        let stroke = egui::Stroke::new(1.0_f32, color);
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
    for (offset, color) in [(0.5, br_outer), (1.5, br_inner)] {
        let stroke = egui::Stroke::new(1.0_f32, color);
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
