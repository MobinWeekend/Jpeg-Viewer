//! Cross-platform appearance profiles, theme colors, and reusable UI styling.
//!
//! The module is split by responsibility while re-exporting the previous public
//! surface so existing application code can continue using `crate::ui_theme::…`.

use eframe::egui;
mod backdrop;
mod colors;
mod controls;
mod desktop_accent;
pub(crate) use desktop_accent::poll_desktop_accent;
pub(crate) mod external;
pub(crate) use external::{
    ThemeBorderStyle, ThemeCaptionButtonStyle, ThemeCornerRadiusOverrides, ThemeFitWindowPadding,
    ThemeMenuBarStyle, ThemeTabStyle, ThemeTitlebarStyle, ThemeToolbarShadowStyle,
    active_theme_icon_texture, active_theme_paint_tokens,
    active_theme_preview_texture, apply_resolved_theme, ensure_theme_text_contrast,
    merge_theme_font_assets, paint_theme_surface_texture,
};
/// Resolve common semantic radii from the active external theme. The legacy
/// fallback uses egui's standard visual radii rather than inferring appearance
/// from a theme/profile identifier.
pub(crate) fn square_corner_radius(ctx: &egui::Context) -> egui::CornerRadius {
    active_theme_paint_tokens(ctx)
        .map(|tokens| egui::CornerRadius::same(tokens.corner_radii.square))
        .unwrap_or(egui::CornerRadius::ZERO)
}

pub(crate) fn widget_corner_radius(ctx: &egui::Context) -> egui::CornerRadius {
    active_theme_paint_tokens(ctx)
        .map(|tokens| tokens.widget_corner_radius)
        .unwrap_or_else(|| ctx.global_style().visuals.widgets.inactive.corner_radius)
}

pub(crate) fn window_corner_radius(ctx: &egui::Context) -> egui::CornerRadius {
    active_theme_paint_tokens(ctx)
        .map(|tokens| tokens.window_corner_radius)
        .unwrap_or_else(|| ctx.global_style().visuals.window_corner_radius)
}

pub(crate) fn titlebar_corner_radius(ctx: &egui::Context) -> egui::CornerRadius {
    active_theme_paint_tokens(ctx)
        .map(|tokens| tokens.titlebar_corner_radius)
        .unwrap_or_else(|| window_corner_radius(ctx))
}

pub(crate) fn tab_corner_radius(ctx: &egui::Context) -> egui::CornerRadius {
    active_theme_paint_tokens(ctx)
        .map(|tokens| tokens.tab_corner_radius)
        .unwrap_or_else(|| widget_corner_radius(ctx))
}

pub(crate) fn toolbar_corner_radius(ctx: &egui::Context) -> egui::CornerRadius {
    active_theme_paint_tokens(ctx)
        .map(|tokens| tokens.toolbar_corner_radius)
        .unwrap_or_else(|| window_corner_radius(ctx))
}

pub(crate) fn dock_corner_radius(ctx: &egui::Context) -> egui::CornerRadius {
    active_theme_paint_tokens(ctx)
        .map(|tokens| tokens.dock_corner_radius)
        .unwrap_or_else(|| window_corner_radius(ctx))
}

pub(crate) fn button_uses_bevel(ctx: &egui::Context) -> bool {
    external::active_theme_paint_tokens(ctx).is_some_and(|tokens| {
        tokens.button_border_style == external::ThemeBorderStyle::Beveled && tokens.bevel.is_some()
    })
}

/// Resolve the sidebar fill selected by the active theme. A panel-backed sidebar
/// uses the theme panel surface; a main-view-backed sidebar follows the user's
/// canvas background and its opacity preference.
pub(crate) fn sidebar_background_color(
    ctx: &egui::Context,
    main_view_background: &str,
    opacity: f32,
) -> egui::Color32 {
    match external::active_theme_paint_tokens(ctx).map(|tokens| tokens.sidebar_background) {
        Some(external::ThemeSidebarBackground::Panel) => ctx.global_style().visuals.panel_fill,
        Some(external::ThemeSidebarBackground::MainView) | None => {
            // In the custom window shell the parent frame owns the one main-view
            // glass layer. Main-view-backed sidebars should reveal that layer
            // instead of applying the same translucent color a second time.
            if crate::app::ui::main_window_custom_surface_active(ctx) {
                egui::Color32::TRANSPARENT
            } else {
                main_view_surface_color(ctx, main_view_background, opacity)
            }
        }
    }
}

pub(crate) fn subtle_corner_radius(ctx: &egui::Context) -> u8 {
    active_theme_paint_tokens(ctx)
        .map(|tokens| tokens.corner_radii.subtle)
        .unwrap_or_else(|| {
            egui::Style::default()
                .visuals
                .widgets
                .inactive
                .corner_radius
                .nw
        })
}

#[cfg(test)]
pub(crate) use external::ThemeFeaturePreferences;
mod platform;
pub(crate) mod platform_backdrop;
mod preferences;
mod profiles;
mod style;

pub use backdrop::{
    disable_os_background_blur_in_fullscreen_preference,
    disable_os_background_blur_when_tiled_preference, effective_main_view_opacity,
    effective_title_bar_color_mode, main_view_surface_color, native_title_bar_color,
    os_background_blur_enabled, os_background_blur_preference, os_background_blur_settings_match,
    set_disable_os_background_blur_in_fullscreen, set_disable_os_background_blur_when_tiled,
    set_os_background_blur_preference, sync_os_background_blur, title_bar_surface_color,
    title_bar_surface_color_for_settings,
};
pub(crate) use backdrop::{paint_theme_bevel, paint_theme_bevel_rounded};
pub(crate) use colors::{
    accent_override_from_name, contrast_foreground, contrast_prefers_light_text, with_alpha,
};
pub use colors::{main_accent_color, main_view_background_color};
pub use controls::{BorderedSlider, scaled_text_size, switch};
pub use platform::{
    fallback_appearance, font_definitions_for_platform, font_definitions_for_theme,
};
pub use preferences::{
    PreferenceSource, active_theme_feature_preferences, center_custom_window_title_enabled,
    custom_titlebar_navigation_enabled, main_view_background_opacity,
    native_window_rounding_enabled, navigation_image_counter_enabled, navigation_metadata_enabled,
    resolve_choice_preference, resolve_custom_titlebar_navigation, set_switch_style_preference,
    set_theme_feature_preferences, side_navigation_buttons_enabled,
    slideshow_navigation_buttons_enabled, switch_style_override, title_bar_color_mode,
    workspace_tabs_in_titlebar_enabled,
};
pub use profiles::{
    current_look_profile, effective_theme_preference, navigation_auto_hide_enabled, navigation_kept_on_screen,
    resolve_look_profile, resolve_main_ui_placement, set_look_profile,
};
pub use style::apply_polished_style_with_options;

/// Whether the active theme wants ordinary themed buttons for chrome actions.
/// This is driven by the generic button style, not by a theme ID or platform.
pub(crate) fn chrome_actions_use_theme_button_style(ctx: &egui::Context) -> bool {
    active_theme_paint_tokens(ctx)
        .is_some_and(|tokens| tokens.button_style == external::ThemeButtonStyle::Classic)
}

fn blend_toward_accent(
    base_foreground: egui::Color32,
    accent: egui::Color32,
    mix: f32,
) -> egui::Color32 {
    let mix = mix.clamp(0.0, 1.0);
    let [br, bg, bb, ba] = base_foreground.to_srgba_unmultiplied();
    let [ar, ag, ab, aa] = accent.to_srgba_unmultiplied();
    let blend = |base: u8, accent: u8| {
        (base as f32 + (accent as f32 - base as f32) * mix)
            .round()
            .clamp(0.0, 255.0) as u8
    };
    egui::Color32::from_rgba_unmultiplied(
        blend(br, ar),
        blend(bg, ag),
        blend(bb, ab),
        blend(ba, aa),
    )
}

/// Resolve the foreground for a navigation/toolbar/titlebar action. The pressed
/// state uses a stronger accent blend than hover; classic themes retain their
/// regular button foreground and surfaces.
pub(crate) fn chrome_action_foreground(
    ctx: &egui::Context,
    base_foreground: egui::Color32,
    hovered: bool,
    pressed: bool,
) -> egui::Color32 {
    let Some(tokens) = active_theme_paint_tokens(ctx) else {
        return base_foreground;
    };
    if tokens.button_style == external::ThemeButtonStyle::Classic {
        return base_foreground;
    }
    let mix = if pressed {
        tokens.accent_pressed_mix
    } else if hovered {
        tokens.accent_hover_mix
    } else {
        0.0
    };
    blend_toward_accent(base_foreground, tokens.palette_accent, mix)
}

/// Apply the transparent chrome-action treatment to one local UI scope. The
/// normal state stays borderless/transparent; hover tints only the foreground;
/// press uses a stronger accent blend. Classic is a generic button style, so
/// classic themes automatically keep their ordinary themed button appearance.
pub(crate) fn apply_accent_foreground_hover(
    ui: &mut egui::Ui,
    base_foreground: egui::Color32,
    accent: egui::Color32,
    accent_mix: f32,
) {
    if chrome_actions_use_theme_button_style(ui.ctx()) {
        return;
    }
    let pressed_mix = active_theme_paint_tokens(ui.ctx())
        .map(|tokens| tokens.accent_pressed_mix)
        .unwrap_or(0.72);
    let hover_foreground = blend_toward_accent(base_foreground, accent, accent_mix);
    let pressed_foreground = blend_toward_accent(base_foreground, accent, pressed_mix);
    let visuals = ui.visuals_mut();
    visuals.override_text_color = Some(base_foreground);
    visuals.button_frame = false;

    let widgets = &mut visuals.widgets;
    widgets.noninteractive.bg_fill = egui::Color32::TRANSPARENT;
    widgets.noninteractive.weak_bg_fill = egui::Color32::TRANSPARENT;
    widgets.noninteractive.bg_stroke = egui::Stroke::NONE;
    widgets.noninteractive.fg_stroke.color = base_foreground;

    widgets.inactive.bg_fill = egui::Color32::TRANSPARENT;
    widgets.inactive.weak_bg_fill = egui::Color32::TRANSPARENT;
    widgets.inactive.bg_stroke = egui::Stroke::NONE;
    widgets.inactive.fg_stroke.color = base_foreground;

    widgets.hovered.bg_fill = egui::Color32::TRANSPARENT;
    widgets.hovered.weak_bg_fill = egui::Color32::TRANSPARENT;
    widgets.hovered.bg_stroke = egui::Stroke::NONE;
    widgets.hovered.fg_stroke.color = hover_foreground;

    widgets.active.bg_fill = egui::Color32::TRANSPARENT;
    widgets.active.weak_bg_fill = egui::Color32::TRANSPARENT;
    widgets.active.bg_stroke = egui::Stroke::NONE;
    widgets.active.fg_stroke.color = pressed_foreground;

    widgets.open.bg_fill = egui::Color32::TRANSPARENT;
    widgets.open.weak_bg_fill = egui::Color32::TRANSPARENT;
    widgets.open.bg_stroke = egui::Stroke::NONE;
    widgets.open.fg_stroke.color = pressed_foreground;
}

/// Resolve the foreground used by the shared theme tab components.
fn tab_foreground(ui: &egui::Ui, selected: bool, hovered: bool) -> egui::Color32 {
    if let Some(tokens) = active_theme_paint_tokens(ui.ctx()) {
        if selected {
            return tokens
                .tab_active_foreground
                .unwrap_or_else(|| ui.visuals().text_color());
        }
        if hovered {
            return ui.visuals().widgets.hovered.fg_stroke.color;
        }
        return tokens
            .tab_inactive_foreground
            .unwrap_or(ui.visuals().widgets.inactive.fg_stroke.color);
    }
    if selected {
        ui.visuals().text_color()
    } else if hovered {
        ui.visuals().widgets.hovered.fg_stroke.color
    } else {
        ui.visuals().widgets.inactive.fg_stroke.color
    }
}

/// Paint the optional strip surface behind a group of tabs.
pub(crate) fn paint_tab_strip_background(ui: &egui::Ui) {
    if let Some(tokens) = active_theme_paint_tokens(ui.ctx()) {
        if let Some(background) = tokens.tab_strip_background {
            ui.painter()
                .rect_filled(ui.max_rect(), tokens.tab_corner_radius, background);
        }
    }
}

fn paint_tab_surface(
    ui: &egui::Ui,
    rect: egui::Rect,
    selected: bool,
    hovered: bool,
    pressed: bool,
) {
    let tokens = active_theme_paint_tokens(ui.ctx());
    let style = tokens
        .as_ref()
        .map(|tokens| tokens.tab_style)
        .unwrap_or(ThemeTabStyle::Standard);
    let visuals = ui.visuals();
    let fill = if pressed {
        visuals.widgets.active.bg_fill
    } else if selected {
        tokens
            .as_ref()
            .and_then(|tokens| tokens.tab_active_background)
            .unwrap_or_else(|| match style {
                ThemeTabStyle::Flat => egui::Color32::TRANSPARENT,
                ThemeTabStyle::Classic => visuals.widgets.inactive.bg_fill,
                ThemeTabStyle::Standard => visuals.selection.bg_fill,
            })
    } else if hovered {
        tokens
            .as_ref()
            .and_then(|tokens| tokens.tab_hover_background)
            .unwrap_or_else(|| match style {
                ThemeTabStyle::Flat => egui::Color32::TRANSPARENT,
                _ if visuals.widgets.hovered.bg_fill == egui::Color32::TRANSPARENT => {
                    with_alpha(visuals.selection.bg_fill, 56)
                }
                _ => visuals.widgets.hovered.bg_fill,
            })
    } else {
        tokens
            .as_ref()
            .and_then(|tokens| tokens.tab_inactive_background)
            .unwrap_or_else(|| {
                if style == ThemeTabStyle::Classic {
                    visuals.widgets.noninteractive.bg_fill
                } else {
                    egui::Color32::TRANSPARENT
                }
            })
    };
    if fill != egui::Color32::TRANSPARENT {
        let radius = tokens
            .as_ref()
            .map(|tokens| tokens.tab_corner_radius)
            .unwrap_or_else(|| widget_corner_radius(ui.ctx()));
        ui.painter().rect_filled(rect, radius, fill);
    }

    let border = tokens.as_ref().and_then(|tokens| {
        tokens
            .tab_border
            .or_else(|| (style == ThemeTabStyle::Classic).then_some(tokens.palette_border))
    });
    if let Some(border) = border {
        let radius = tokens
            .as_ref()
            .map(|tokens| tokens.tab_corner_radius)
            .unwrap_or_else(|| widget_corner_radius(ui.ctx()));
        ui.painter().rect_stroke(
            rect.shrink(0.5),
            radius,
            egui::Stroke::new(1.0, border),
            egui::StrokeKind::Inside,
        );
    }
}

/// Shared vertical navigation tab used by Help and Settings. Selection is marked
/// on the left; horizontal sidebar tabs use the same style tokens with a bottom marker.
pub(crate) fn vertical_tab(
    ui: &mut egui::Ui,
    label: &str,
    selected: bool,
    paint_icon: impl FnOnce(&mut egui::Ui, egui::Rect, egui::Color32),
) -> egui::Response {
    let font_id = egui::FontId::proportional(12.5);
    let measured_color = tab_foreground(ui, selected, false);
    let galley = ui
        .painter()
        .layout_no_wrap(label.to_owned(), font_id, measured_color);
    let width = ui.available_width().max(galley.size().x + 43.0);
    let (rect, response) = ui.allocate_exact_size(egui::vec2(width, 36.0), egui::Sense::click());
    paint_tab_surface(
        ui,
        rect,
        selected,
        response.hovered(),
        response.is_pointer_button_down_on(),
    );

    if selected {
        let marker = egui::Rect::from_min_size(
            egui::pos2(rect.left() + 2.0, rect.top() + 7.0),
            egui::vec2(2.0, (rect.height() - 14.0).max(0.0)),
        );
        // The narrow selection marker is decorative geometry, not a component surface.
        let marker_radius = egui::CornerRadius::same(1);
        ui.painter()
            .rect_filled(marker, marker_radius, ui.visuals().selection.stroke.color);
    }

    let foreground = tab_foreground(ui, selected, response.hovered());
    let icon_rect = egui::Rect::from_center_size(
        egui::pos2(rect.left() + 16.0, rect.center().y),
        egui::vec2(16.0, 16.0),
    );
    paint_icon(ui, icon_rect, foreground);
    let galley = ui.painter().layout_no_wrap(
        label.to_owned(),
        egui::FontId::proportional(12.5),
        foreground,
    );
    ui.painter().galley(
        egui::pos2(
            icon_rect.right() + 7.0,
            rect.center().y - galley.size().y * 0.5,
        ),
        galley,
        foreground,
    );
    response
}

/// Horizontal counterpart for the file sidebar. It shares tab styles, colors,
/// corner radius and SVG foreground with Settings/Help, but marks selection below.
pub(crate) fn horizontal_tab(
    ui: &mut egui::Ui,
    label: &str,
    width: f32,
    selected: bool,
    paint_icon: impl FnOnce(&mut egui::Ui, egui::Rect, egui::Color32),
) -> egui::Response {
    let (rect, response) =
        ui.allocate_exact_size(egui::vec2(width.max(0.0), 30.0), egui::Sense::click());
    paint_tab_surface(
        ui,
        rect,
        selected,
        response.hovered(),
        response.is_pointer_button_down_on(),
    );

    let show_label = !label.is_empty() && width >= 56.0;
    let icon_center_x = if show_label {
        rect.left() + 15.0
    } else {
        rect.center().x
    };
    let icon_rect = egui::Rect::from_center_size(
        egui::pos2(
            icon_center_x,
            rect.center().y - if selected { 0.0 } else { 1.0 },
        ),
        egui::vec2(16.0, 16.0),
    );
    let foreground = tab_foreground(ui, selected, response.hovered());
    paint_icon(ui, icon_rect, foreground);

    if show_label {
        let galley = ui.painter().layout_no_wrap(
            label.to_owned(),
            egui::FontId::proportional(11.5),
            foreground,
        );
        let text_left = icon_rect.right() + 3.0;
        let text_right = rect.right() - 3.0;
        if text_right > text_left {
            ui.painter().with_clip_rect(rect).galley(
                egui::pos2(text_left, rect.center().y - galley.size().y * 0.5),
                galley,
                foreground,
            );
        }
    }

    if selected {
        let marker_width = (rect.width() - 12.0).max(4.0);
        let marker = egui::Rect::from_center_size(
            egui::pos2(rect.center().x, rect.bottom() - 1.5),
            egui::vec2(marker_width, 2.0),
        );
        ui.painter().rect_filled(
            marker,
            egui::CornerRadius::same(1),
            ui.visuals().selection.stroke.color,
        );
    }
    response
}

/// Render a settings slider using the shared label-above-slider layout.
/// Keeping layout here ensures all Settings pages use the same typography and spacing.
pub(crate) fn labeled_slider(
    ui: &mut egui::Ui,
    label: impl Into<String>,
    add_slider: impl FnOnce(&mut egui::Ui) -> egui::Response,
) -> egui::Response {
    ui.vertical(|ui| {
        ui.label(egui::RichText::new(label.into()).strong());
        ui.add_space(2.0);
        add_slider(ui)
    })
    .inner
}
