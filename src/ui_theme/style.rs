//! egui visual-style construction and palette application.

use super::backdrop::{mark_style_backdrop, os_background_blur_enabled};
use super::colors::{
    MAIN_ACCENT_COLOR_ID, accessible_accent, darken_surface_for_text, set_widget_foreground,
    tint_with_white, with_alpha,
};
use super::platform::{detect_cosmic_accent, detect_gnome_accent};
use eframe::egui;

pub fn apply_polished_style_with_options(
    ctx: &egui::Context,
    accent_name: &str,
    ui_scale: f32,
    text_scale: f32,
) {
    mark_style_backdrop(ctx);
    ctx.set_zoom_factor(ui_scale.clamp(0.75, 1.50));
    ctx.data_mut(|data| {
        data.insert_temp(
            egui::Id::unique("ui_text_scale_factor"),
            text_scale.clamp(0.80, 1.40),
        )
    });

    // External themes are the authoritative style source once selected. Rebuild
    // their egui adapter output from cached semantic data so changing scale or
    // accent cannot silently revert the interface to a legacy Rust profile.
    if let Some(theme) = super::external::active_resolved_theme(ctx) {
        let dark = ctx.global_style().visuals.dark_mode;
        let corner_radius_overrides = super::external::active_theme_paint_tokens(ctx)
            .map(|tokens| tokens.corner_radius_overrides)
            .unwrap_or_default();
        let options = super::external::ThemeApplyOptions {
            allow_surface_opacity: os_background_blur_enabled(ctx),
            accent_override: super::colors::accent_override_from_name(accent_name, dark),
            corner_radius_overrides,
        };
        let _ = super::external::apply_resolved_theme(ctx, &theme, options);
        return;
    }

    let mut style = (*ctx.global_style()).clone();
    // Preserve the application-selected appearance mode independently from theme identity.
    let dark = style.visuals.dark_mode;
    let visuals = &mut style.visuals;

    // Automatic accent is queried from available desktop integration APIs,
    // independently of the selected theme ID. A missing desktop accent uses the
    // neutral application fallback; bundled themes supply their own palette when
    // the external theme adapter is active.
    let use_desktop_accent = accent_name == "auto";
    let automatic_accent = detect_gnome_accent().unwrap_or("teal");
    let accent_name = if use_desktop_accent {
        automatic_accent
    } else {
        accent_name
    };
    let cosmic_accent = if use_desktop_accent {
        detect_cosmic_accent(dark)
    } else {
        None
    };

    let custom = accent_name.strip_prefix("custom:#").and_then(|hex| {
        if hex.len() != 6 {
            return None;
        }
        let r = u8::from_str_radix(&hex[0..2], 16).ok()?;
        let g = u8::from_str_radix(&hex[2..4], 16).ok()?;
        let b = u8::from_str_radix(&hex[4..6], 16).ok()?;
        Some(egui::Color32::from_rgb(r, g, b))
    });

    let (light_accent, dark_accent) = match accent_name {
        "blue" => (
            egui::Color32::from_rgb(53, 132, 228),
            egui::Color32::from_rgb(120, 174, 245),
        ),
        "win98blue" => (
            egui::Color32::from_rgb(0, 0, 128),
            egui::Color32::from_rgb(46, 107, 189),
        ),
        "purple" => (
            egui::Color32::from_rgb(145, 65, 172),
            egui::Color32::from_rgb(194, 137, 220),
        ),
        "orange" => (
            egui::Color32::from_rgb(237, 91, 0),
            egui::Color32::from_rgb(255, 155, 91),
        ),
        "rose" => (
            egui::Color32::from_rgb(213, 97, 153),
            egui::Color32::from_rgb(241, 151, 194),
        ),
        "green" => (
            egui::Color32::from_rgb(58, 148, 74),
            egui::Color32::from_rgb(120, 205, 132),
        ),
        "yellow" => (
            egui::Color32::from_rgb(200, 136, 0),
            egui::Color32::from_rgb(245, 190, 77),
        ),
        "red" => (
            egui::Color32::from_rgb(230, 45, 66),
            egui::Color32::from_rgb(255, 119, 131),
        ),
        "teal" => (
            egui::Color32::from_rgb(0, 133, 123),
            egui::Color32::from_rgb(93, 220, 202),
        ),
        _ => (
            egui::Color32::from_rgb(0, 133, 123),
            egui::Color32::from_rgb(93, 220, 202),
        ),
    };
    let accent = custom
        .or(cosmic_accent)
        .unwrap_or(if dark { dark_accent } else { light_accent });
    ctx.data_mut(|data| {
        data.insert_temp(egui::Id::unique(MAIN_ACCENT_COLOR_ID), accent);
    });
    let accent_soft = if dark {
        accent.linear_multiply(0.34)
    } else {
        tint_with_white(accent, 0.16)
    };
    let panel = if dark {
        egui::Color32::from_rgb(27, 29, 32)
    } else {
        egui::Color32::from_rgb(244, 245, 247)
    };
    let surface = if dark {
        egui::Color32::from_rgb(36, 38, 42)
    } else {
        egui::Color32::from_rgb(255, 255, 255)
    };
    let hover = if dark {
        accent.linear_multiply(0.24).gamma_multiply(0.8)
    } else {
        tint_with_white(accent, 0.10)
    };
    let active = if dark {
        accent.linear_multiply(0.42)
    } else {
        tint_with_white(accent, 0.22)
    };
    let border = if dark {
        egui::Color32::from_rgb(67, 70, 74)
    } else {
        egui::Color32::from_rgb(214, 216, 219)
    };

    visuals.panel_fill = panel;
    visuals.window_fill = surface;
    visuals.extreme_bg_color = if dark {
        egui::Color32::from_rgb(15, 17, 19)
    } else {
        egui::Color32::from_rgb(255, 255, 255)
    };
    visuals.faint_bg_color = if dark {
        egui::Color32::from_rgb(32, 34, 36)
    } else {
        egui::Color32::from_rgb(238, 238, 238)
    };
    visuals.code.bg_color = if dark {
        egui::Color32::from_rgb(23, 25, 27)
    } else {
        egui::Color32::from_rgb(238, 239, 240)
    };
    // Clear any global text override; foregrounds are derived from each widget state.
    visuals.override_text_color = None;
    visuals.hyperlink_color = accent;
    visuals.selection.bg_fill = accent_soft;
    visuals.selection.stroke = egui::Stroke::new(1.0_f32, accent);
    visuals.window_stroke = egui::Stroke::new(1.0_f32, border);
    visuals.window_shadow = egui::epaint::Shadow {
        offset: [0, 5],
        blur: 18,
        spread: 0,
        color: egui::Color32::from_black_alpha(if dark { 110 } else { 26 }),
    };
    visuals.popup_shadow = egui::epaint::Shadow {
        offset: [0, 4],
        blur: 14,
        spread: 0,
        color: egui::Color32::from_black_alpha(if dark { 100 } else { 22 }),
    };

    let text_color = visuals.text_color();
    visuals.widgets.noninteractive.bg_fill = panel;
    visuals.widgets.noninteractive.bg_stroke = egui::Stroke::new(1.0_f32, border);
    visuals.widgets.inactive.bg_fill = surface;
    visuals.widgets.inactive.weak_bg_fill = panel;
    visuals.widgets.inactive.bg_stroke = egui::Stroke::new(1.0_f32, border);
    visuals.widgets.inactive.expansion = 0.0;
    visuals.widgets.hovered.bg_fill = hover;
    visuals.widgets.hovered.weak_bg_fill = hover;
    visuals.widgets.hovered.bg_stroke = egui::Stroke::new(1.0_f32, accent);
    visuals.widgets.hovered.fg_stroke = egui::Stroke::new(1.5_f32, text_color);
    visuals.widgets.hovered.expansion = 0.0;
    visuals.widgets.active.bg_fill = active;
    visuals.widgets.active.weak_bg_fill = active;
    visuals.widgets.active.bg_stroke = egui::Stroke::new(1.0_f32, accent);
    visuals.widgets.active.expansion = 0.0;
    visuals.widgets.open.expansion = 0.0;
    visuals.widgets.open.bg_fill = accent_soft;
    visuals.widgets.open.weak_bg_fill = accent_soft;
    visuals.widgets.open.bg_stroke = egui::Stroke::new(1.0_f32, accent);

    // When no external theme is active, preserve egui's standard geometry.
    // Bundled and custom theme geometry is resolved by the external adapter above;
    // this fallback must not infer radii from a desktop/theme identity.
    let widget_radius = egui::Style::default()
        .visuals
        .widgets
        .inactive
        .corner_radius;
    let surface_radius = egui::Style::default().visuals.window_corner_radius;
    visuals.widgets.noninteractive.corner_radius = widget_radius;
    visuals.widgets.inactive.corner_radius = widget_radius;
    visuals.widgets.hovered.corner_radius = widget_radius;
    visuals.widgets.active.corner_radius = widget_radius;
    visuals.widgets.open.corner_radius = widget_radius;
    visuals.window_corner_radius = surface_radius;
    visuals.menu_corner_radius = surface_radius;

    // A missing/invalid theme gets a neutral generic fallback. Bundled and
    // custom appearance differences belong in TOML and are applied above by the
    // external theme adapter; this fallback never infers appearance from theme IDs.
    style.spacing.item_spacing = egui::vec2(8.0, 7.0);
    style.spacing.button_padding = egui::vec2(9.0, 6.0);
    style.spacing.interact_size = egui::vec2(30.0, 32.0);
    style.spacing.menu_margin = egui::Margin::same(8);
    style.spacing.window_margin = egui::Margin::same(12);

    // Keep editor/table surfaces in sync with the active palette. These are
    // assigned after the generic fallback so disabling glass always restores the
    // expected opaque surface instead of leaving a stale dark/default fill.
    visuals.text_edit_bg_color = Some(visuals.extreme_bg_color);

    // Give every standard egui surface an opacity appropriate to its role when
    // glass is requested. Text-entry and code surfaces stay denser for legibility;
    // hover/active states are slightly denser than passive surfaces. When glass is
    // disabled, no alpha overrides are applied and the original opaque colors win.
    if os_background_blur_enabled(ctx) {
        visuals.panel_fill = with_alpha(visuals.panel_fill, 192);
        // Popup/window surfaces deliberately stay much more opaque than the main
        // panels: dropdowns and menus must remain readable over arbitrary images.
        visuals.window_fill = with_alpha(visuals.window_fill, 250);
        visuals.extreme_bg_color = with_alpha(visuals.extreme_bg_color, 250);
        visuals.faint_bg_color = with_alpha(visuals.faint_bg_color, 232);
        visuals.code.bg_color = with_alpha(visuals.code.bg_color, 242);
        if let Some(text_edit_bg) = visuals.text_edit_bg_color {
            visuals.text_edit_bg_color = Some(with_alpha(text_edit_bg, 250));
        }
        visuals.selection.bg_fill = with_alpha(visuals.selection.bg_fill, 240);
        visuals.widgets.noninteractive.bg_fill =
            with_alpha(visuals.widgets.noninteractive.bg_fill, 224);
        visuals.widgets.inactive.bg_fill = with_alpha(visuals.widgets.inactive.bg_fill, 244);
        visuals.widgets.inactive.weak_bg_fill =
            with_alpha(visuals.widgets.inactive.weak_bg_fill, 240);
        visuals.widgets.hovered.bg_fill = with_alpha(visuals.widgets.hovered.bg_fill, 248);
        visuals.widgets.hovered.weak_bg_fill =
            with_alpha(visuals.widgets.hovered.weak_bg_fill, 248);
        visuals.widgets.active.bg_fill = with_alpha(visuals.widgets.active.bg_fill, 250);
        visuals.widgets.active.weak_bg_fill = with_alpha(visuals.widgets.active.weak_bg_fill, 250);
        visuals.widgets.open.bg_fill = with_alpha(visuals.widgets.open.bg_fill, 248);
        visuals.widgets.open.weak_bg_fill = with_alpha(visuals.widgets.open.weak_bg_fill, 248);
    }

    // Evaluate links against the effective backdrop-aware panel surface after
    // opacity has been applied, rather than the uncomposited RGB components.
    visuals.hyperlink_color = accessible_accent(accent, visuals.panel_fill);

    // Selected egui widgets render their text using selection.stroke.color rather
    // than WidgetVisuals::fg_stroke. Recompute it against the actual selection fill
    // so light-theme yellow/orange accents do not produce low-contrast selected text.
    // Use one theme-aware foreground family for all standard widget states. The old
    // per-background heuristic could turn button/header text black when an accent
    // hover was bright, even in dark mode. Instead, dark-mode accents are subdued
    // surfaces and all normal widget text stays light; light-mode controls stay dark.
    let body_text = if dark {
        egui::Color32::from_rgb(237, 239, 242)
    } else {
        egui::Color32::from_rgb(32, 34, 37)
    };
    let weak_text = if dark {
        egui::Color32::from_rgb(110, 116, 124)
    } else {
        egui::Color32::from_rgb(82, 86, 92)
    };

    let body_text_hover = if dark {
        mix_color(body_text, accent, 0.25)
    } else {
        mix_color(
            body_text,
            accessible_accent(accent, visuals.panel_fill),
            0.35,
        )
    };

    if dark {
        visuals.selection.bg_fill = darken_surface_for_text(visuals.selection.bg_fill, body_text);
        visuals.widgets.hovered.bg_fill =
            darken_surface_for_text(visuals.widgets.hovered.bg_fill, body_text);
        visuals.widgets.hovered.weak_bg_fill =
            darken_surface_for_text(visuals.widgets.hovered.weak_bg_fill, body_text);
        visuals.widgets.active.bg_fill =
            darken_surface_for_text(visuals.widgets.active.bg_fill, body_text);
        visuals.widgets.active.weak_bg_fill =
            darken_surface_for_text(visuals.widgets.active.weak_bg_fill, body_text);
        visuals.widgets.open.bg_fill =
            darken_surface_for_text(visuals.widgets.open.bg_fill, body_text);
        visuals.widgets.open.weak_bg_fill =
            darken_surface_for_text(visuals.widgets.open.weak_bg_fill, body_text);
    }
    visuals.selection.stroke = egui::Stroke::new(
        visuals.selection.stroke.width,
        if dark {
            body_text
        } else {
            accessible_accent(accent, visuals.selection.bg_fill)
        },
    );
    set_widget_foreground(&mut visuals.widgets.noninteractive, body_text);
    set_widget_foreground(&mut visuals.widgets.inactive, body_text);
    set_widget_foreground(&mut visuals.widgets.hovered, body_text);
    set_widget_foreground(&mut visuals.widgets.active, body_text);
    set_widget_foreground(&mut visuals.widgets.open, body_text);
    visuals.weak_text_color = Some(accessible_accent(weak_text, visuals.panel_fill));
    visuals.weak_text_alpha = 1.0;

    // Widget-level stroke is also visible on the slider handle; BorderedSlider paints
    // the rail outline explicitly because egui's built-in rail ignores this stroke.
    let slider_rail = if dark {
        egui::Color32::from_rgb(112, 117, 124)
    } else {
        egui::Color32::from_rgb(126, 131, 138)
    };
    visuals.widgets.inactive.bg_stroke = egui::Stroke::new(1.0_f32, slider_rail);
    visuals.widgets.inactive.fg_stroke = egui::Stroke::new(1.0_f32, body_text);
    // Preserve denser, near-opaque fill for the slider rail and knob while leaving
    // the main app panels transparent enough to show the OS backdrop.
    visuals.widgets.inactive.bg_fill = with_alpha(visuals.widgets.inactive.bg_fill, 255);
    visuals.widgets.inactive.weak_bg_fill = with_alpha(visuals.widgets.inactive.weak_bg_fill, 255);
    visuals.widgets.hovered.bg_fill = with_alpha(visuals.widgets.hovered.bg_fill, 255);
    visuals.widgets.active.bg_fill = with_alpha(visuals.widgets.active.bg_fill, 255);
    visuals.widgets.open.bg_fill = with_alpha(visuals.widgets.open.bg_fill, 255);
    visuals.selection.bg_fill = with_alpha(visuals.selection.bg_fill, 255);
    let hovered_text = body_text_hover;
    visuals.widgets.hovered.fg_stroke = egui::Stroke::new(1.0_f32, hovered_text);
    visuals.override_text_color = None;

    // egui enables sub-pixel glyph binning by default. It can soften text at
    // common desktop scales; keeping pixel hinting enabled while disabling
    // sub-pixel binning favors crisp UI text over the slightly smoother kerning.
    visuals.text_options.font_hinting = true;
    visuals.text_options.subpixel_binning = false;

    let text_scale = text_scale.clamp(0.80, 1.40);
    for (text_style, font_id) in style.text_styles.iter_mut() {
        let base_size = if *text_style == egui::TextStyle::Small {
            10.0
        } else if *text_style == egui::TextStyle::Body {
            14.0
        } else if *text_style == egui::TextStyle::Button {
            14.0
        } else if *text_style == egui::TextStyle::Heading {
            18.0
        } else if *text_style == egui::TextStyle::Monospace {
            14.0
        } else {
            font_id.size
        };
        font_id.size = base_size * text_scale;
    }

    ctx.set_global_style(style);
}

fn mix_color(a: egui::Color32, b: egui::Color32, t: f32) -> egui::Color32 {
    let t = t.clamp(0.0, 1.0);
    let lerp = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round() as u8;
    egui::Color32::from_rgb(lerp(a.r(), b.r()), lerp(a.g(), b.g()), lerp(a.b(), b.b()))
}
