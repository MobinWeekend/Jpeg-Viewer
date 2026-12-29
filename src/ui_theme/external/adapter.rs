//! Translation from the framework-independent theme model into egui styling.
//!
//! Theme files and the resolved model remain free of egui types. This module is
//! the only boundary that converts semantic values into egui visuals. It runs
//! when a theme is applied, never during a frame.

use std::sync::Arc;

use eframe::egui;
use toml::{Table, Value};

use super::assets::ResolvedThemeAsset;
use super::model::{ResolvedThemeVariant, ThemeMode};
use crate::ui_theme::colors::MAIN_ACCENT_COLOR_ID;

const PAINT_TOKENS_ID: &str = "jpeg_viewer_external_theme_paint_tokens";
const ACTIVE_RESOLVED_THEME_ID: &str = "jpeg_viewer_active_resolved_theme";

#[derive(Debug, thiserror::Error)]
pub enum ThemeAdapterError {
    #[error("theme '{theme_id}' is missing required color role '{role}'")]
    MissingRequiredColor {
        theme_id: String,
        role: &'static str,
    },
    #[error("theme '{theme_id}' has an invalid color at '{path}': '{value}'")]
    InvalidColor {
        theme_id: String,
        path: String,
        value: String,
    },
}

/// Host-owned gates for optional theme effects.
///
/// `allow_surface_opacity` must only be true after the application has checked
/// the user's backdrop preference and platform support. A theme cannot enable
/// compositor blur or transparency on its own.
#[derive(Clone, Copy, Debug, Default)]
pub struct ThemeApplyOptions {
    pub allow_surface_opacity: bool,
    /// A separately configured user/desktop accent takes precedence over the
    /// theme's preferred accent. `None` uses the theme palette.
    pub accent_override: Option<egui::Color32>,
    /// Per-user corner presets override the active theme without changing the
    /// theme file. `None` for each entry preserves that theme's value.
    pub corner_radius_overrides: ThemeCornerRadiusOverrides,
}

/// Optional user overrides for the theme-defined Subtle and Rounded presets. Square remains fixed at zero.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ThemeCornerRadiusOverrides {
    /// User override for the theme's subtle preset. Square remains fixed at zero.
    pub subtle: Option<u8>,
    /// User override for the theme's rounded preset.
    pub rounded: Option<u8>,
}

impl ThemeCornerRadiusOverrides {
    fn apply(self, theme: ThemeCornerRadii) -> ThemeCornerRadii {
        // Preserve the semantic ordering even if an old or hand-edited INI file
        // contains inconsistent values. The user-facing controls also enforce it.
        let rounded = self.rounded.unwrap_or(theme.rounded).clamp(0, 64);
        let subtle = self.subtle.unwrap_or(theme.subtle).clamp(0, rounded);
        ThemeCornerRadii {
            square: 0,
            subtle,
            rounded,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ThemeDensity {
    Compact,
    Normal,
    Comfortable,
}

/// Numeric corner presets supplied by the active theme variant.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ThemeCornerRadii {
    pub square: u8,
    pub subtle: u8,
    pub rounded: u8,
}

/// Semantic corner behavior. Pill is resolved from the actual control height,
/// rather than represented by an arbitrary oversized fixed radius.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ThemeCornerShape {
    Square,
    Subtle,
    Rounded,
    Pill,
}

impl ThemeCornerShape {
    pub fn resolve(self, radii: ThemeCornerRadii, height: f32) -> egui::CornerRadius {
        let radius = match self {
            Self::Square => radii.square,
            Self::Subtle => radii.subtle,
            Self::Rounded => radii.rounded,
            Self::Pill => {
                let safe_height = if height.is_finite() {
                    height.max(0.0)
                } else {
                    0.0
                };
                (safe_height * 0.5).round().clamp(0.0, u8::MAX as f32) as u8
            }
        };
        egui::CornerRadius::same(radius)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ThemeSliderStyle {
    Standard,
    Bordered,
    Classic,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ThemeSwitchStyle {
    Standard,
    Square,
    Japanese,
    Checkbox,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ThemeButtonStyle {
    Standard,
    Flat,
    Outlined,
    Raised,
    Classic,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ThemeBorderStyle {
    None,
    Solid,
    Beveled,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ThemeSidebarBackground {
    MainView,
    Panel,
}

/// How the image viewport's theme padding is reduced while fitting the window.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ThemeFitWindowPadding {
    None,
    TopOnly,
    All,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ThemeCaptionButtonStyle {
    Integrated,
    Classic,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ThemeTitlebarStyle {
    Standard,
    Flat,
    Classic,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ThemeToolbarShadowStyle {
    None,
    Soft,
    Raised,
    System,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ThemeToolbarSlideshowPosition {
    BeforePrimary,
    AfterPrimary,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ThemeMenuBarStyle {
    Standard,
    Flat,
    Classic,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ThemeTabStyle {
    Standard,
    Flat,
    Classic,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ThemeToolbarStyle {
    Floating,
    Flat,
    Classic,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ThemeContextMenuStyle {
    Standard,
    Flat,
    Classic,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ThemeContextMenuBorderStyle {
    Inherit,
    None,
    Solid,
    Beveled,
}

#[derive(Clone, Copy, Debug)]
pub struct ThemeBevelPalette {
    pub highlight_outer: egui::Color32,
    pub highlight_inner: egui::Color32,
    pub shadow_inner: egui::Color32,
    pub shadow_outer: egui::Color32,
    pub stroke: f32,
}

/// Resolved physical metrics for native egui menus. These values are parsed
/// and validated with the theme, then cached alongside the other paint tokens.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ThemeMenuMetrics {
    pub item_min_height: f32,
    pub horizontal_padding: f32,
    pub item_spacing: f32,
    pub popup_margin: i8,
    pub submenu_gap: f32,
    pub icon_size: f32,
    pub icon_action_size: f32,
    pub border_stroke: f32,
    pub bevel_stroke: f32,
    pub separator_stroke: f32,
}

impl Default for ThemeMenuMetrics {
    fn default() -> Self {
        Self {
            item_min_height: 24.0,
            horizontal_padding: 8.0,
            item_spacing: 0.0,
            popup_margin: 5,
            submenu_gap: 2.0,
            icon_size: 16.0,
            icon_action_size: 34.0,
            border_stroke: 1.0,
            bevel_stroke: 1.0,
            separator_stroke: 1.0,
        }
    }
}

/// Small, already-decoded set of values needed by custom-painted controls.
/// Stored in egui context data as an Arc so controls do not repeatedly walk
/// TOML tables or parse color strings while rendering.
#[derive(Clone, Debug)]
pub struct ThemePaintTokens {
    pub theme_id: String,
    pub mode: ThemeMode,
    pub density: ThemeDensity,
    pub widget_corner_radius: egui::CornerRadius,
    pub window_corner_radius: egui::CornerRadius,
    pub titlebar_corner_radius: egui::CornerRadius,
    /// Numeric values defined by the active theme before user overrides.
    pub theme_corner_radii: ThemeCornerRadii,
    /// Effective values after applying user overrides.
    pub corner_radii: ThemeCornerRadii,
    pub corner_radius_overrides: ThemeCornerRadiusOverrides,
    /// Default image viewport padding in top, right, bottom, left order.
    pub image_viewport_padding: [f32; 4],
    /// Generic fit-window padding behavior; no theme ID is consulted by renderers.
    pub fit_window_padding: ThemeFitWindowPadding,
    pub button_corner_shape: ThemeCornerShape,
    pub context_menu_corner_radius: egui::CornerRadius,
    pub menu_metrics: ThemeMenuMetrics,
    pub context_menu_style: ThemeContextMenuStyle,
    pub context_menu_border_style: ThemeContextMenuBorderStyle,
    pub context_menu_background: Option<egui::Color32>,
    pub context_menu_foreground: Option<egui::Color32>,
    pub context_menu_border: Option<egui::Color32>,
    pub context_menu_separator: Option<egui::Color32>,
    pub context_menu_item_hover: Option<egui::Color32>,
    pub context_menu_item_hover_foreground: Option<egui::Color32>,
    pub context_menu_item_selected: Option<egui::Color32>,
    pub context_menu_item_selected_foreground: Option<egui::Color32>,
    pub context_menu_disabled_foreground: Option<egui::Color32>,
    pub context_menu_shortcut_foreground: Option<egui::Color32>,
    pub tab_corner_radius: egui::CornerRadius,
    pub tab_style: ThemeTabStyle,
    pub tab_strip_background: Option<egui::Color32>,
    pub tab_active_background: Option<egui::Color32>,
    pub tab_active_foreground: Option<egui::Color32>,
    pub tab_inactive_background: Option<egui::Color32>,
    pub tab_inactive_foreground: Option<egui::Color32>,
    pub tab_hover_background: Option<egui::Color32>,
    pub tab_border: Option<egui::Color32>,
    pub toolbar_corner_radius: egui::CornerRadius,
    pub dock_corner_radius: egui::CornerRadius,
    pub slider_style: ThemeSliderStyle,
    pub slider_rail_border: Option<egui::Color32>,
    pub switch_style: ThemeSwitchStyle,
    /// Fraction of the accent color blended into toolbar/titlebar action text on hover.
    pub accent_hover_mix: f32,
    /// Stronger accent blend used while a chrome action button is pressed.
    pub accent_pressed_mix: f32,
    /// Active variant's generic button style. Classic buttons keep their regular
    /// themed surfaces; other styles use the transparent accent-only chrome treatment.
    pub button_style: ThemeButtonStyle,
    // Part of the theme file format; no painter reads it at present.
    #[allow(dead_code)]
    pub widget_border_style: ThemeBorderStyle,
    pub button_border_style: ThemeBorderStyle,
    pub bevel: Option<ThemeBevelPalette>,
    pub palette_window: egui::Color32,
    pub palette_panel: egui::Color32,
    pub palette_surface_alt: egui::Color32,
    pub palette_surface_sunken: egui::Color32,
    pub palette_border: egui::Color32,
    pub palette_text: egui::Color32,
    pub palette_accent: egui::Color32,
    pub caption_button_style: ThemeCaptionButtonStyle,
    pub titlebar_style: ThemeTitlebarStyle,
    pub titlebar_navigation_slot_width: f32,
    pub titlebar_opacity: Option<f32>,
    pub toolbar_opacity: Option<f32>,
    pub toolbar_opacity_compact: Option<f32>,
    pub desktop_menu_bar_style: ThemeMenuBarStyle,
    pub menu_bar_background: Option<egui::Color32>,
    pub menu_bar_foreground: Option<egui::Color32>,
    pub menu_bar_border: Option<egui::Color32>,
    pub menu_bar_item_hover: Option<egui::Color32>,
    pub menu_bar_item_open: Option<egui::Color32>,
    pub menu_bar_disabled_foreground: Option<egui::Color32>,
    pub menu_bar_shortcut_foreground: Option<egui::Color32>,
    pub toolbar_style: ThemeToolbarStyle,
    pub toolbar_border_style: ThemeBorderStyle,
    pub toolbar_shadow_style: ThemeToolbarShadowStyle,
    pub toolbar_padding_x: f32,
    pub toolbar_padding_y: f32,
    pub toolbar_compact_padding_x: f32,
    pub toolbar_compact_padding_y: f32,
    pub toolbar_content_margin_x: f32,
    pub toolbar_compact_content_margin_x: f32,
    pub toolbar_slideshow_position: ThemeToolbarSlideshowPosition,
    pub dock_border_style: ThemeBorderStyle,
    pub desktop_menu_bar_horizontal_padding: f32,
    pub desktop_menu_bar_item_spacing: f32,
    pub desktop_menu_bar_compact_item_spacing: f32,
    pub desktop_menu_bar_button_padding_x: f32,
    pub desktop_menu_bar_compact_button_padding_x: f32,
    pub titlebar_background: Option<egui::Color32>,
    pub titlebar_foreground: Option<egui::Color32>,
    pub titlebar_border: Option<egui::Color32>,
    pub caption_close_hover: Option<egui::Color32>,
    pub toolbar_background: Option<egui::Color32>,
    pub toolbar_foreground: Option<egui::Color32>,
    pub toolbar_border: Option<egui::Color32>,
    pub sidebar_background: ThemeSidebarBackground,
}

/// Apply one fully resolved theme variant to egui in one style replacement.
///
/// No TOML parsing, disk access, font decoding, or sizing calculation occurs
/// while rendering. The application's spacing and sizing system remains the
/// owner of all physical dimensions; this adapter only applies colors, visual
/// states, semantic corner tokens, and cached painter tokens.
pub fn apply_resolved_theme(
    ctx: &egui::Context,
    theme: &ResolvedThemeVariant,
    options: ThemeApplyOptions,
) -> Result<(), ThemeAdapterError> {
    let (style, paint_tokens) = build_style(theme, options, current_text_scale(ctx))?;

    // Resolve the complete style/token set before changing any context state.
    // Keep the accent cache synchronized for custom painters that use the shared
    // application accent accessor rather than reading egui visuals directly.
    let accent = paint_tokens.palette_accent;
    ctx.set_global_style(style);
    ctx.data_mut(|data| {
        data.insert_temp(egui::Id::unique(MAIN_ACCENT_COLOR_ID), accent);
        data.insert_temp(egui::Id::unique(PAINT_TOKENS_ID), Arc::new(paint_tokens));
        data.insert_temp(
            egui::Id::unique(ACTIVE_RESOLVED_THEME_ID),
            Arc::new(theme.clone()),
        );
    });
    Ok(())
}

/// Return the active immutable variant so later application style refreshes
/// can reapply it instead of rebuilding a legacy hard-coded profile.
pub fn active_resolved_theme(ctx: &egui::Context) -> Option<Arc<ResolvedThemeVariant>> {
    ctx.data(|data| {
        data.get_temp::<Arc<ResolvedThemeVariant>>(egui::Id::unique(ACTIVE_RESOLVED_THEME_ID))
    })
}

/// Return the cached paint tokens for a control without parsing theme data.
pub fn active_theme_paint_tokens(ctx: &egui::Context) -> Option<Arc<ThemePaintTokens>> {
    ctx.data(|data| data.get_temp::<Arc<ThemePaintTokens>>(egui::Id::unique(PAINT_TOKENS_ID)))
}

/// Keep a theme-provided foreground readable when used on a user-selected
/// surface (for example, a custom titlebar or desktop-menu background).
pub fn ensure_theme_text_contrast(
    preferred: egui::Color32,
    background: egui::Color32,
) -> egui::Color32 {
    contrast_foreground(preferred, background)
}

/// Merge theme-provided font files into an existing application font set.
///
/// The caller supplies the baseline definitions so the app retains its existing
/// system-font and emoji fallbacks. Files are already path-checked and cached by
/// the loader. Theme font names are namespaced to avoid collisions between themes.
pub fn merge_theme_font_assets(
    mut definitions: egui::FontDefinitions,
    theme: &ResolvedThemeVariant,
) -> egui::FontDefinitions {
    if theme.assets.fonts.is_empty() {
        return definitions;
    }

    for role in ["ui_regular", "ui_bold", "monospace", "emoji"] {
        let Some(asset) = theme.assets.font(theme.mode, role) else {
            continue;
        };
        register_font(&mut definitions, theme, role, asset);
    }

    definitions
}

/// Deterministic name for a registered theme font family.
///
/// The returned names are suitable for `egui::FontFamily::Name` when a caller
/// wants to use a theme's bold face explicitly. Ordinary proportional and
/// monospace fonts are also prepended to their respective fallback families.
pub fn theme_font_family_name(theme_id: &str, role: &str) -> String {
    let safe_id = theme_id
        .chars()
        .map(|ch| if ch.is_ascii_alphanumeric() { ch } else { '_' })
        .collect::<String>();
    format!("jpeg_viewer_theme_{safe_id}_{role}")
}

fn register_font(
    definitions: &mut egui::FontDefinitions,
    theme: &ResolvedThemeVariant,
    role: &str,
    asset: &ResolvedThemeAsset,
) {
    // The loader already rejects TTC/WOFF/WOFF2. Keep this final extension
    // guard at the framework boundary so only standalone TTF/OTF files reach
    // egui's font ingestion path.
    let supported = asset
        .relative_path
        .extension()
        .and_then(std::ffi::OsStr::to_str)
        .map(|extension| matches!(extension.to_ascii_lowercase().as_str(), "ttf" | "otf"))
        .unwrap_or(false);
    if !supported {
        return;
    }

    let font_name = theme_font_family_name(&theme.theme_id, role);
    definitions.font_data.insert(
        font_name.clone(),
        egui::FontData::from_owned(asset.bytes().to_vec()).into(),
    );

    let family = match role {
        "ui_regular" => Some(egui::FontFamily::Proportional),
        "monospace" => Some(egui::FontFamily::Monospace),
        "emoji" => {
            for family in [egui::FontFamily::Proportional, egui::FontFamily::Monospace] {
                let names = definitions.families.entry(family).or_default();
                if !names.iter().any(|name| name == &font_name) {
                    names.push(font_name.clone());
                }
            }
            None
        }
        "ui_bold" => {
            definitions.families.insert(
                egui::FontFamily::Name(font_name.clone().into()),
                vec![font_name.clone()],
            );
            None
        }
        _ => None,
    };

    if let Some(family) = family {
        let names = definitions.families.entry(family).or_default();
        names.retain(|name| name != &font_name);
        names.insert(0, font_name);
    }
}

fn current_text_scale(ctx: &egui::Context) -> f32 {
    ctx.data(|data| {
        data.get_temp::<f32>(egui::Id::unique("ui_text_scale_factor"))
            .unwrap_or(1.0)
            .clamp(0.80, 1.40)
    })
}

fn build_style(
    theme: &ResolvedThemeVariant,
    options: ThemeApplyOptions,
    text_scale: f32,
) -> Result<(egui::Style, ThemePaintTokens), ThemeAdapterError> {
    let dark = theme.mode == ThemeMode::Dark;
    let palette = ThemePalette::from_variant(theme, options.accent_override)?;
    let geometry = theme.table("geometry");
    let widgets = theme.table("widgets");
    let widget_colors = nested_table(theme, "widgets", "colors");
    let widget_foregrounds = nested_table(theme, "widgets", "foregrounds");
    let button_colors = nested_table(theme, "buttons", "colors");
    let theme_corner_radii = theme_corner_radii(theme);
    let corner_radius_overrides = options.corner_radius_overrides;
    let corner_radii = corner_radius_overrides.apply(theme_corner_radii);
    let default_interact_height = egui::Style::default().spacing.interact_size.y;

    let widget_radius = resolve_corner_radius(
        geometry.and_then(|table| string_value(table, "corner_style")),
        "rounded",
        corner_radii,
        default_interact_height,
    );
    let window_radius = resolve_corner_radius(
        geometry.and_then(|table| string_value(table, "window_corner_style")),
        "rounded",
        corner_radii,
        default_interact_height,
    );
    let menu_radius = resolve_corner_radius(
        theme.string("context_menus", "corner_style"),
        geometry
            .and_then(|table| string_value(table, "window_corner_style"))
            .unwrap_or("rounded"),
        corner_radii,
        default_interact_height,
    );

    let widget_border_style = widgets
        .and_then(|table| string_value(table, "border_style"))
        .unwrap_or("solid");
    let button_border_style = theme.string("buttons", "border_style").unwrap_or("inherit");
    let button_style = theme.string("buttons", "style").unwrap_or("standard");

    let mut visuals = if dark {
        egui::Visuals::dark()
    } else {
        egui::Visuals::light()
    };
    visuals.dark_mode = dark;
    visuals.panel_fill = palette.panel;
    visuals.window_fill = palette.window;
    visuals.extreme_bg_color = palette.surface_sunken;
    visuals.faint_bg_color = palette.surface_alt;
    visuals.code.bg_color = palette.code_background;
    visuals.text_edit_bg_color = Some(palette.surface_sunken);
    visuals.override_text_color = None;

    let noninteractive_border = border_stroke(widget_border_style, palette.border);
    let button_stroke = border_stroke(button_border_style, palette.border);
    let selection_fill = if button_style == "classic" && !dark {
        palette.accent
    } else {
        palette.selection
    };
    visuals.selection.bg_fill = selection_fill;
    visuals.selection.stroke =
        egui::Stroke::new(1.0, contrast_foreground(palette.text, selection_fill));
    visuals.hyperlink_color = accessible_text_color(palette.link, palette.panel);
    visuals.window_stroke = border_stroke(
        theme.string("windows", "border_style").unwrap_or("solid"),
        palette.border,
    );
    visuals.window_corner_radius = window_radius;
    visuals.menu_corner_radius = menu_radius;

    let states = [
        &mut visuals.widgets.noninteractive,
        &mut visuals.widgets.inactive,
        &mut visuals.widgets.hovered,
        &mut visuals.widgets.active,
        &mut visuals.widgets.open,
    ];
    for (index, widget) in states.into_iter().enumerate() {
        widget.corner_radius = widget_radius;
        widget.expansion = 0.0;
        widget.bg_stroke = noninteractive_border;
        widget.fg_stroke = egui::Stroke::new(1.0, palette.text);
        if index == 0 {
            widget.bg_fill = palette.panel;
            widget.weak_bg_fill = palette.panel;
        }
    }

    // Derive conventional state fills from semantic roles. Component-specific
    // state values override these defaults without leaking framework structs into
    // the external theme format.
    let mut inactive_fill = palette.surface;
    let mut hovered_fill = mix(
        palette.surface,
        palette.accent,
        if dark { 0.18 } else { 0.10 },
    );
    let mut active_fill = mix(
        palette.surface,
        palette.accent,
        if dark { 0.32 } else { 0.18 },
    );
    let mut open_fill = palette.selection;

    if button_style == "classic" {
        hovered_fill = if dark {
            mix(palette.accent, palette.surface, 0.52)
        } else {
            palette.accent
        };
        active_fill = palette.surface_alt;
        open_fill = palette.surface_alt;
    }

    inactive_fill = color_override(
        theme,
        "widgets.colors",
        "inactive",
        widget_colors,
        inactive_fill,
    )?;
    hovered_fill = color_override(
        theme,
        "widgets.colors",
        "hovered",
        widget_colors,
        hovered_fill,
    )?;
    active_fill = color_override(
        theme,
        "widgets.colors",
        "active",
        widget_colors,
        active_fill,
    )?;
    open_fill = color_override(theme, "widgets.colors", "open", widget_colors, open_fill)?;

    // Buttons are a more specific semantic surface than generic widgets.
    inactive_fill = color_override(
        theme,
        "buttons.colors",
        "background",
        button_colors,
        inactive_fill,
    )?;
    hovered_fill = color_override(
        theme,
        "buttons.colors",
        "hovered_background",
        button_colors,
        hovered_fill,
    )?;
    active_fill = color_override(
        theme,
        "buttons.colors",
        "pressed_background",
        button_colors,
        active_fill,
    )?;
    open_fill = color_override(
        theme,
        "buttons.colors",
        "selected_background",
        button_colors,
        open_fill,
    )?;

    visuals.widgets.inactive.bg_fill = inactive_fill;
    visuals.widgets.inactive.weak_bg_fill = palette.panel;
    visuals.widgets.inactive.bg_stroke = button_stroke;
    visuals.widgets.hovered.bg_fill = hovered_fill;
    visuals.widgets.hovered.weak_bg_fill = hovered_fill;
    visuals.widgets.hovered.bg_stroke = if widget_border_style == "none" {
        egui::Stroke::new(0.0, egui::Color32::TRANSPARENT)
    } else {
        egui::Stroke::new(1.0, palette.accent)
    };
    visuals.widgets.active.bg_fill = active_fill;
    visuals.widgets.active.weak_bg_fill = active_fill;
    visuals.widgets.active.bg_stroke = button_stroke;
    visuals.widgets.open.bg_fill = open_fill;
    visuals.widgets.open.weak_bg_fill = open_fill;
    visuals.widgets.open.bg_stroke = button_stroke;

    // Optional explicit text colors are contrast-checked before applying.
    let inactive_foreground = color_override(
        theme,
        "widgets.foregrounds",
        "inactive",
        widget_foregrounds,
        palette.text,
    )?;
    visuals.widgets.noninteractive.fg_stroke =
        egui::Stroke::new(1.0, contrast_foreground(inactive_foreground, palette.panel));
    visuals.widgets.inactive.fg_stroke =
        egui::Stroke::new(1.0, contrast_foreground(inactive_foreground, inactive_fill));
    visuals.widgets.hovered.fg_stroke = egui::Stroke::new(
        1.0,
        contrast_foreground(
            color_override(
                theme,
                "widgets.foregrounds",
                "hovered",
                widget_foregrounds,
                palette.text,
            )?,
            hovered_fill,
        ),
    );
    visuals.widgets.active.fg_stroke = egui::Stroke::new(
        1.0,
        contrast_foreground(
            color_override(
                theme,
                "widgets.foregrounds",
                "active",
                widget_foregrounds,
                palette.text,
            )?,
            active_fill,
        ),
    );
    visuals.widgets.open.fg_stroke = egui::Stroke::new(
        1.0,
        contrast_foreground(
            color_override(
                theme,
                "widgets.foregrounds",
                "open",
                widget_foregrounds,
                palette.text,
            )?,
            open_fill,
        ),
    );

    // Theme button foregrounds take precedence for the button states that egui
    // exposes globally. Disabled foreground remains available to custom controls.
    if let Some(button_foreground) =
        optional_color(theme, "buttons.colors", "foreground", button_colors)?
    {
        let foreground = contrast_foreground(button_foreground, inactive_fill);
        visuals.widgets.inactive.fg_stroke = egui::Stroke::new(1.0, foreground);
        visuals.widgets.noninteractive.fg_stroke = egui::Stroke::new(1.0, foreground);
    }
    // Weak text is for captions and hints that must stay readable. Disabled
    // widgets are faded by egui, so their color is not used here.
    visuals.weak_text_color = Some(contrast_foreground(palette.text_muted, palette.panel));
    visuals.weak_text_alpha = 1.0;

    let window_shadow = theme_shadow(theme, "window")?;
    let popup_shadow = theme_shadow(theme, "popup")?;
    visuals.window_shadow = window_shadow;
    visuals.popup_shadow = popup_shadow;

    let theme_allows_opacity = theme.capabilities.features.contains("window_transparency");
    let opacity_allowed = options.allow_surface_opacity && theme_allows_opacity;
    let popup_opacity = if opacity_allowed {
        theme.number("effects", "popup_opacity").map(clamp_opacity)
    } else {
        None
    };
    let panel_opacity = if opacity_allowed {
        theme.number("effects", "panel_opacity").map(clamp_opacity)
    } else {
        None
    };
    let window_opacity = if opacity_allowed {
        theme.number("effects", "window_opacity").map(clamp_opacity)
    } else {
        None
    };
    if let Some(opacity) = panel_opacity {
        visuals.panel_fill = multiply_alpha(visuals.panel_fill, opacity);
        visuals.widgets.noninteractive.bg_fill =
            multiply_alpha(visuals.widgets.noninteractive.bg_fill, opacity);
        visuals.widgets.noninteractive.weak_bg_fill =
            multiply_alpha(visuals.widgets.noninteractive.weak_bg_fill, opacity);
    }
    if let Some(opacity) = window_opacity {
        visuals.window_fill = multiply_alpha(visuals.window_fill, opacity);
        visuals.extreme_bg_color = multiply_alpha(visuals.extreme_bg_color, opacity);
        visuals.text_edit_bg_color = visuals
            .text_edit_bg_color
            .map(|color| multiply_alpha(color, opacity));
    }
    if let Some(opacity) = popup_opacity {
        visuals.widgets.open.bg_fill = multiply_alpha(visuals.widgets.open.bg_fill, opacity);
        visuals.widgets.open.weak_bg_fill =
            multiply_alpha(visuals.widgets.open.weak_bg_fill, opacity);
    }

    visuals.text_options.font_hinting = true;
    visuals.text_options.subpixel_binning = false;

    let mut style = egui::Style::default();
    style.visuals = visuals;
    for (text_style, font_id) in style.text_styles.iter_mut() {
        let base_size = if *text_style == egui::TextStyle::Small {
            10.0
        } else if *text_style == egui::TextStyle::Body
            || *text_style == egui::TextStyle::Button
            || *text_style == egui::TextStyle::Monospace
        {
            14.0
        } else if *text_style == egui::TextStyle::Heading {
            18.0
        } else {
            font_id.size
        };
        font_id.size = base_size * text_scale;
    }

    let tokens = build_paint_tokens(
        theme,
        palette,
        widget_radius,
        window_radius,
        theme_corner_radii,
        corner_radii,
        corner_radius_overrides,
        default_interact_height,
    )?;
    Ok((style, tokens))
}

#[derive(Clone, Copy)]
struct ThemePalette {
    window: egui::Color32,
    panel: egui::Color32,
    surface: egui::Color32,
    surface_alt: egui::Color32,
    surface_sunken: egui::Color32,
    code_background: egui::Color32,
    text: egui::Color32,
    text_muted: egui::Color32,
    border: egui::Color32,
    accent: egui::Color32,
    link: egui::Color32,
    selection: egui::Color32,
}

impl ThemePalette {
    fn from_variant(
        theme: &ResolvedThemeVariant,
        accent_override: Option<egui::Color32>,
    ) -> Result<Self, ThemeAdapterError> {
        let required = |role| {
            optional_color(theme, "colors", role, theme.table("colors"))?.ok_or_else(|| {
                ThemeAdapterError::MissingRequiredColor {
                    theme_id: theme.theme_id.clone(),
                    role,
                }
            })
        };
        let window = required("window")?;
        let panel = required("panel")?;
        let surface = required("surface")?;
        let text = required("text")?;
        let theme_accent = required("accent")?;
        let accent = accent_override.unwrap_or(theme_accent);
        let dark = theme.mode == ThemeMode::Dark;
        let surface_alt = optional_color(theme, "colors", "surface_alt", theme.table("colors"))?
            .unwrap_or_else(|| mix(panel, text, 0.06));
        let surface_sunken =
            optional_color(theme, "colors", "surface_sunken", theme.table("colors"))?
                .unwrap_or(window);
        let code_background =
            optional_color(theme, "colors", "code_background", theme.table("colors"))?
                .unwrap_or(surface_sunken);
        let text_muted = optional_color(theme, "colors", "text_muted", theme.table("colors"))?
            .unwrap_or_else(|| mix(text, panel, 0.35));
        let border = optional_color(theme, "colors", "border", theme.table("colors"))?
            .unwrap_or_else(|| mix(panel, text, if dark { 0.26 } else { 0.16 }));
        let link =
            optional_color(theme, "colors", "link", theme.table("colors"))?.unwrap_or(accent);
        let selection = optional_color(theme, "colors", "selection", theme.table("colors"))?
            .unwrap_or_else(|| mix(panel, accent, if dark { 0.36 } else { 0.14 }));

        Ok(Self {
            window,
            panel,
            surface,
            surface_alt,
            surface_sunken,
            code_background,
            text,
            text_muted,
            border,
            accent,
            link,
            selection,
        })
    }
}

fn build_paint_tokens(
    theme: &ResolvedThemeVariant,
    palette: ThemePalette,
    widget_corner_radius: egui::CornerRadius,
    window_corner_radius: egui::CornerRadius,
    theme_corner_radii: ThemeCornerRadii,
    corner_radii: ThemeCornerRadii,
    corner_radius_overrides: ThemeCornerRadiusOverrides,
    default_interact_height: f32,
) -> Result<ThemePaintTokens, ThemeAdapterError> {
    let widgets = theme.table("widgets");
    let menu_radius = resolve_corner_radius(
        theme.string("context_menus", "corner_style"),
        theme
            .string("geometry", "window_corner_style")
            .unwrap_or("rounded"),
        corner_radii,
        default_interact_height,
    );
    let slider_style = match widgets.and_then(|table| string_value(table, "slider_style")) {
        Some("bordered") => ThemeSliderStyle::Bordered,
        Some("classic") => ThemeSliderStyle::Classic,
        _ => ThemeSliderStyle::Standard,
    };
    let switch_style = match widgets.and_then(|table| string_value(table, "switch_style")) {
        Some("square" | "classic") => ThemeSwitchStyle::Square,
        Some("japanese") => ThemeSwitchStyle::Japanese,
        Some("checkbox") => ThemeSwitchStyle::Checkbox,
        _ => ThemeSwitchStyle::Standard,
    };
    let button_style = match theme.string("buttons", "style").unwrap_or("standard") {
        "flat" => ThemeButtonStyle::Flat,
        "outlined" => ThemeButtonStyle::Outlined,
        "raised" => ThemeButtonStyle::Raised,
        "classic" => ThemeButtonStyle::Classic,
        _ => ThemeButtonStyle::Standard,
    };
    let parse_border_style = |value: &str| match value {
        "none" => ThemeBorderStyle::None,
        "beveled" => ThemeBorderStyle::Beveled,
        _ => ThemeBorderStyle::Solid,
    };
    let widget_border_style = parse_border_style(
        widgets
            .and_then(|table| string_value(table, "border_style"))
            .unwrap_or("solid"),
    );
    let button_border_setting = theme.string("buttons", "border_style").unwrap_or("inherit");
    let button_border_style = if button_border_setting == "inherit" {
        widget_border_style
    } else {
        parse_border_style(button_border_setting)
    };
    let toolbar_border_setting = theme.string("toolbar", "border_style").unwrap_or("inherit");
    let toolbar_border_style = if toolbar_border_setting == "inherit" {
        widget_border_style
    } else {
        parse_border_style(toolbar_border_setting)
    };
    let dock_border_setting = theme
        .string("masonry_dock", "border_style")
        .unwrap_or("inherit");
    let dock_border_style = if dock_border_setting == "inherit" {
        widget_border_style
    } else {
        parse_border_style(dock_border_setting)
    };
    let bevel = if let Some(table) = theme.table("bevel") {
        Some(ThemeBevelPalette {
            highlight_outer: color_from_table(theme, "bevel", table, "highlight_outer")?,
            highlight_inner: color_from_table(theme, "bevel", table, "highlight_inner")?,
            shadow_inner: color_from_table(theme, "bevel", table, "shadow_inner")?,
            shadow_outer: color_from_table(theme, "bevel", table, "shadow_outer")?,
            stroke: theme
                .number("bevel", "stroke")
                .unwrap_or(1.0)
                .clamp(0.0, 8.0) as f32,
        })
    } else {
        None
    };
    let titlebar_colors = nested_table(theme, "titlebar", "colors");
    let toolbar_colors = nested_table(theme, "toolbar", "colors");
    let menu_bar_colors = nested_table(theme, "desktop_menu_bar", "colors");
    let context_menu_colors = nested_table(theme, "context_menus", "colors");
    let tab_colors = nested_table(theme, "tabs", "colors");
    let context_menu_style = match theme.string("context_menus", "style").unwrap_or("standard") {
        "classic" => ThemeContextMenuStyle::Classic,
        "flat" => ThemeContextMenuStyle::Flat,
        _ => ThemeContextMenuStyle::Standard,
    };
    let context_menu_separator = optional_color(
        theme,
        "context_menus.colors",
        "separator",
        context_menu_colors,
    )?
    .or_else(|| {
        // Non-classic themes should never inherit egui's nearly invisible
        // default separator. Blend a modest amount of text into the border
        // color to preserve contrast on both light and dark surfaces.
        (context_menu_style != ThemeContextMenuStyle::Classic)
            .then(|| mix_color(palette.border, palette.text, 0.30))
    });
    let sidebar_background = match theme
        .string("sidebar", "background_source")
        .unwrap_or("main_view")
    {
        "panel" => ThemeSidebarBackground::Panel,
        _ => ThemeSidebarBackground::MainView,
    };

    Ok(ThemePaintTokens {
        theme_id: theme.theme_id.clone(),
        mode: theme.mode,
        density: match theme.string("geometry", "density").unwrap_or("normal") {
            "compact" => ThemeDensity::Compact,
            "comfortable" => ThemeDensity::Comfortable,
            _ => ThemeDensity::Normal,
        },
        widget_corner_radius,
        window_corner_radius,
        titlebar_corner_radius: resolve_corner_radius(
            theme.string("titlebar", "corner_style"),
            theme
                .string("geometry", "corner_style")
                .unwrap_or("rounded"),
            corner_radii,
            default_interact_height,
        ),
        theme_corner_radii,
        corner_radii,
        corner_radius_overrides,
        image_viewport_padding: theme_quad(theme, "geometry", "image_viewport_padding", [0.0; 4]),
        fit_window_padding: match theme
            .string("geometry", "fit_window_padding")
            .unwrap_or("none")
        {
            "top_only" => ThemeFitWindowPadding::TopOnly,
            "all" => ThemeFitWindowPadding::All,
            _ => ThemeFitWindowPadding::None,
        },
        button_corner_shape: corner_shape(
            theme.string("buttons", "shape"),
            theme
                .string("geometry", "corner_style")
                .unwrap_or("rounded"),
        ),
        context_menu_corner_radius: menu_radius,
        menu_metrics: theme_menu_metrics(theme),
        context_menu_style,
        context_menu_border_style: match theme
            .string("context_menus", "border_style")
            .unwrap_or("inherit")
        {
            "none" => ThemeContextMenuBorderStyle::None,
            "solid" => ThemeContextMenuBorderStyle::Solid,
            "beveled" => ThemeContextMenuBorderStyle::Beveled,
            _ => ThemeContextMenuBorderStyle::Inherit,
        },
        context_menu_background: optional_color(
            theme,
            "context_menus.colors",
            "background",
            context_menu_colors,
        )?,
        context_menu_foreground: optional_color(
            theme,
            "context_menus.colors",
            "foreground",
            context_menu_colors,
        )?,
        context_menu_border: optional_color(
            theme,
            "context_menus.colors",
            "border",
            context_menu_colors,
        )?,
        context_menu_separator,
        context_menu_item_hover: optional_color(
            theme,
            "context_menus.colors",
            "item_hover",
            context_menu_colors,
        )?,
        context_menu_item_hover_foreground: optional_color(
            theme,
            "context_menus.colors",
            "item_hover_foreground",
            context_menu_colors,
        )?,
        context_menu_item_selected: optional_color(
            theme,
            "context_menus.colors",
            "item_selected",
            context_menu_colors,
        )?,
        context_menu_item_selected_foreground: optional_color(
            theme,
            "context_menus.colors",
            "item_selected_foreground",
            context_menu_colors,
        )?,
        context_menu_disabled_foreground: optional_color(
            theme,
            "context_menus.colors",
            "disabled_foreground",
            context_menu_colors,
        )?,
        context_menu_shortcut_foreground: optional_color(
            theme,
            "context_menus.colors",
            "shortcut_foreground",
            context_menu_colors,
        )?,
        tab_corner_radius: resolve_corner_radius(
            theme.string("tabs", "shape"),
            theme
                .string("geometry", "corner_style")
                .unwrap_or("rounded"),
            corner_radii,
            default_interact_height,
        ),
        tab_style: match theme.string("tabs", "style").unwrap_or("standard") {
            "flat" => ThemeTabStyle::Flat,
            "classic" => ThemeTabStyle::Classic,
            _ => ThemeTabStyle::Standard,
        },
        tab_strip_background: optional_color(theme, "tabs.colors", "strip_background", tab_colors)?,
        tab_active_background: optional_color(
            theme,
            "tabs.colors",
            "active_background",
            tab_colors,
        )?,
        tab_active_foreground: optional_color(
            theme,
            "tabs.colors",
            "active_foreground",
            tab_colors,
        )?,
        tab_inactive_background: optional_color(
            theme,
            "tabs.colors",
            "inactive_background",
            tab_colors,
        )?,
        tab_inactive_foreground: optional_color(
            theme,
            "tabs.colors",
            "inactive_foreground",
            tab_colors,
        )?,
        tab_hover_background: optional_color(theme, "tabs.colors", "hover_background", tab_colors)?,
        tab_border: optional_color(theme, "tabs.colors", "border", tab_colors)?,
        toolbar_corner_radius: resolve_corner_radius(
            theme.string("toolbar", "corner_style"),
            theme
                .string("geometry", "corner_style")
                .unwrap_or("rounded"),
            corner_radii,
            default_interact_height,
        ),
        dock_corner_radius: resolve_corner_radius(
            theme.string("masonry_dock", "corner_style"),
            theme
                .string("geometry", "corner_style")
                .unwrap_or("rounded"),
            corner_radii,
            default_interact_height,
        ),
        slider_style,
        slider_rail_border: optional_color(
            theme,
            "widgets.colors",
            "slider_rail_border",
            nested_table(theme, "widgets", "colors"),
        )?,
        switch_style,
        accent_hover_mix: theme
            .number("widgets", "accent_hover_mix")
            .unwrap_or(0.38)
            .clamp(0.0, 1.0) as f32,
        accent_pressed_mix: theme
            .number("widgets", "accent_pressed_mix")
            .unwrap_or(0.72)
            .clamp(0.0, 1.0) as f32,
        button_style,
        widget_border_style,
        button_border_style,
        bevel,
        palette_window: palette.window,
        palette_panel: palette.panel,
        palette_surface_alt: palette.surface_alt,
        palette_surface_sunken: palette.surface_sunken,
        palette_border: palette.border,
        palette_text: palette.text,
        palette_accent: palette.accent,
        caption_button_style: match theme
            .string("titlebar", "caption_button_style")
            .unwrap_or("integrated")
        {
            "classic" => ThemeCaptionButtonStyle::Classic,
            _ => ThemeCaptionButtonStyle::Integrated,
        },
        titlebar_style: match theme.string("titlebar", "style").unwrap_or("standard") {
            "classic" => ThemeTitlebarStyle::Classic,
            "flat" => ThemeTitlebarStyle::Flat,
            _ => ThemeTitlebarStyle::Standard,
        },
        titlebar_navigation_slot_width: theme
            .number("titlebar", "navigation_slot_width")
            .unwrap_or(28.0)
            .clamp(0.0, 160.0) as f32,
        titlebar_opacity: theme
            .number("effects", "titlebar_opacity")
            .map(clamp_opacity),
        toolbar_opacity: theme
            .number("effects", "toolbar_opacity")
            .map(clamp_opacity),
        toolbar_opacity_compact: theme
            .number("effects", "toolbar_opacity_compact")
            .map(clamp_opacity),
        desktop_menu_bar_style: match theme
            .string("desktop_menu_bar", "style")
            .unwrap_or("standard")
        {
            "classic" => ThemeMenuBarStyle::Classic,
            "flat" => ThemeMenuBarStyle::Flat,
            _ => ThemeMenuBarStyle::Standard,
        },
        menu_bar_background: optional_color(
            theme,
            "desktop_menu_bar.colors",
            "background",
            menu_bar_colors,
        )?,
        menu_bar_foreground: optional_color(
            theme,
            "desktop_menu_bar.colors",
            "foreground",
            menu_bar_colors,
        )?,
        menu_bar_border: optional_color(
            theme,
            "desktop_menu_bar.colors",
            "border",
            menu_bar_colors,
        )?,
        menu_bar_item_hover: optional_color(
            theme,
            "desktop_menu_bar.colors",
            "item_hover",
            menu_bar_colors,
        )?,
        menu_bar_item_open: optional_color(
            theme,
            "desktop_menu_bar.colors",
            "item_open",
            menu_bar_colors,
        )?,
        menu_bar_disabled_foreground: optional_color(
            theme,
            "desktop_menu_bar.colors",
            "disabled_foreground",
            menu_bar_colors,
        )?,
        menu_bar_shortcut_foreground: optional_color(
            theme,
            "desktop_menu_bar.colors",
            "shortcut_foreground",
            menu_bar_colors,
        )?,
        toolbar_style: match theme.string("toolbar", "style").unwrap_or("floating") {
            "classic" => ThemeToolbarStyle::Classic,
            "flat" => ThemeToolbarStyle::Flat,
            _ => ThemeToolbarStyle::Floating,
        },
        toolbar_border_style,
        toolbar_shadow_style: match theme.string("toolbar", "shadow_style").unwrap_or("soft") {
            "none" => ThemeToolbarShadowStyle::None,
            "raised" => ThemeToolbarShadowStyle::Raised,
            "system" => ThemeToolbarShadowStyle::System,
            _ => ThemeToolbarShadowStyle::Soft,
        },
        toolbar_padding_x: theme
            .number("toolbar", "padding_x")
            .unwrap_or(6.0)
            .clamp(0.0, 40.0) as f32,
        toolbar_padding_y: theme
            .number("toolbar", "padding_y")
            .unwrap_or(3.0)
            .clamp(-8.0, 40.0) as f32,
        toolbar_compact_padding_x: theme
            .number("toolbar", "compact_padding_x")
            .unwrap_or(4.0)
            .clamp(0.0, 40.0) as f32,
        toolbar_compact_padding_y: theme
            .number("toolbar", "compact_padding_y")
            .unwrap_or(-4.0)
            .clamp(-8.0, 40.0) as f32,
        toolbar_content_margin_x: theme
            .number("toolbar", "content_margin_x")
            .unwrap_or(6.0)
            .clamp(0.0, 40.0) as f32,
        toolbar_compact_content_margin_x: theme
            .number("toolbar", "compact_content_margin_x")
            .unwrap_or(4.0)
            .clamp(0.0, 40.0) as f32,
        toolbar_slideshow_position: match theme
            .string("toolbar", "slideshow_options_position")
            .unwrap_or("after_primary")
        {
            "before_primary" => ThemeToolbarSlideshowPosition::BeforePrimary,
            _ => ThemeToolbarSlideshowPosition::AfterPrimary,
        },
        dock_border_style,
        desktop_menu_bar_horizontal_padding: theme
            .number("desktop_menu_bar", "horizontal_padding")
            .unwrap_or(8.0)
            .clamp(0.0, 40.0) as f32,
        desktop_menu_bar_item_spacing: theme
            .number("desktop_menu_bar", "item_spacing")
            .unwrap_or(18.0)
            .clamp(0.0, 40.0) as f32,
        desktop_menu_bar_compact_item_spacing: theme
            .number("desktop_menu_bar", "compact_item_spacing")
            .unwrap_or(6.0)
            .clamp(0.0, 40.0) as f32,
        desktop_menu_bar_button_padding_x: theme
            .number("desktop_menu_bar", "button_padding_x")
            .unwrap_or(12.0)
            .clamp(0.0, 40.0) as f32,
        desktop_menu_bar_compact_button_padding_x: theme
            .number("desktop_menu_bar", "compact_button_padding_x")
            .unwrap_or(8.0)
            .clamp(0.0, 40.0) as f32,
        titlebar_background: optional_color(
            theme,
            "titlebar.colors",
            "background",
            titlebar_colors,
        )?,
        titlebar_foreground: optional_color(
            theme,
            "titlebar.colors",
            "foreground",
            titlebar_colors,
        )?,
        titlebar_border: optional_color(theme, "titlebar.colors", "border", titlebar_colors)?,
        caption_close_hover: optional_color(
            theme,
            "titlebar.colors",
            "caption_close_hover",
            titlebar_colors,
        )?,
        toolbar_background: optional_color(theme, "toolbar.colors", "background", toolbar_colors)?,
        toolbar_foreground: optional_color(theme, "toolbar.colors", "foreground", toolbar_colors)?,
        toolbar_border: optional_color(theme, "toolbar.colors", "border", toolbar_colors)?,
        sidebar_background,
    })
}

fn optional_color(
    theme: &ResolvedThemeVariant,
    table_path: &str,
    key: &str,
    table: Option<&Table>,
) -> Result<Option<egui::Color32>, ThemeAdapterError> {
    let Some(table) = table else {
        return Ok(None);
    };
    let Some(value) = table.get(key) else {
        return Ok(None);
    };
    let Some(hex) = value.as_str() else {
        return Err(ThemeAdapterError::InvalidColor {
            theme_id: theme.theme_id.clone(),
            path: format!("{table_path}.{key}"),
            value: value.to_string(),
        });
    };
    parse_color(hex)
        .map(Some)
        .ok_or_else(|| ThemeAdapterError::InvalidColor {
            theme_id: theme.theme_id.clone(),
            path: format!("{table_path}.{key}"),
            value: hex.to_owned(),
        })
}

fn color_from_table(
    theme: &ResolvedThemeVariant,
    table_path: &str,
    table: &Table,
    key: &str,
) -> Result<egui::Color32, ThemeAdapterError> {
    optional_color(theme, table_path, key, Some(table))?.ok_or_else(|| {
        ThemeAdapterError::MissingRequiredColor {
            theme_id: theme.theme_id.clone(),
            role: match key {
                "highlight_outer" => "bevel.highlight_outer",
                "highlight_inner" => "bevel.highlight_inner",
                "shadow_inner" => "bevel.shadow_inner",
                "shadow_outer" => "bevel.shadow_outer",
                _ => "bevel",
            },
        }
    })
}

fn color_override(
    theme: &ResolvedThemeVariant,
    table_path: &str,
    key: &str,
    table: Option<&Table>,
    fallback: egui::Color32,
) -> Result<egui::Color32, ThemeAdapterError> {
    Ok(optional_color(theme, table_path, key, table)?.unwrap_or(fallback))
}

fn nested_table<'a>(
    theme: &'a ResolvedThemeVariant,
    parent: &str,
    child: &str,
) -> Option<&'a Table> {
    theme.table(parent)?.get(child)?.as_table()
}

fn string_value<'a>(table: &'a Table, key: &str) -> Option<&'a str> {
    table.get(key)?.as_str()
}

fn corner_shape(value: Option<&str>, fallback: &str) -> ThemeCornerShape {
    let token = match value {
        Some("inherit") | None => fallback,
        Some(value) => value,
    };
    match token {
        "square" => ThemeCornerShape::Square,
        "subtle" => ThemeCornerShape::Subtle,
        "pill" => ThemeCornerShape::Pill,
        _ => ThemeCornerShape::Rounded,
    }
}

fn resolve_corner_radius(
    value: Option<&str>,
    fallback: &str,
    radii: ThemeCornerRadii,
    height: f32,
) -> egui::CornerRadius {
    corner_shape(value, fallback).resolve(radii, height)
}

fn theme_menu_metrics(theme: &ResolvedThemeVariant) -> ThemeMenuMetrics {
    let defaults = ThemeMenuMetrics::default();
    let number = |key: &str, fallback: f32| {
        theme
            .number("menus", key)
            .filter(|value| value.is_finite())
            .map(|value| value as f32)
            .unwrap_or(fallback)
    };
    ThemeMenuMetrics {
        item_min_height: number("item_min_height", defaults.item_min_height),
        horizontal_padding: number("horizontal_padding", defaults.horizontal_padding),
        item_spacing: number("item_spacing", defaults.item_spacing),
        popup_margin: number("popup_margin", f32::from(defaults.popup_margin))
            .round()
            .clamp(0.0, i8::MAX as f32) as i8,
        submenu_gap: number("submenu_gap", defaults.submenu_gap),
        icon_size: number("icon_size", defaults.icon_size),
        icon_action_size: number("icon_action_size", defaults.icon_action_size),
        border_stroke: number("border_stroke", defaults.border_stroke),
        bevel_stroke: number("bevel_stroke", defaults.bevel_stroke),
        separator_stroke: number("separator_stroke", defaults.separator_stroke),
    }
}

fn theme_quad(
    theme: &ResolvedThemeVariant,
    table_name: &str,
    key: &str,
    fallback: [f32; 4],
) -> [f32; 4] {
    let Some(values) = theme
        .table(table_name)
        .and_then(|table| table.get(key))
        .and_then(Value::as_array)
        .filter(|values| values.len() == 4)
    else {
        return fallback;
    };
    let mut result = fallback;
    for (index, value) in values.iter().enumerate() {
        let number = value
            .as_float()
            .or_else(|| value.as_integer().map(|number| number as f64));
        let Some(number) =
            number.filter(|number| number.is_finite() && (0.0..=400.0).contains(number))
        else {
            return fallback;
        };
        result[index] = number as f32;
    }
    result
}

fn theme_corner_radii(theme: &ResolvedThemeVariant) -> ThemeCornerRadii {
    let table = nested_table(theme, "geometry", "corner_radii");
    let radius = |key: &str, fallback: u8| {
        table
            .and_then(|table| table.get(key))
            .and_then(Value::as_integer)
            .and_then(|value| u8::try_from(value).ok())
            .unwrap_or(fallback)
    };
    ThemeCornerRadii {
        square: radius("square", 0),
        subtle: radius("subtle", 4),
        rounded: radius("rounded", 10),
    }
}

fn border_stroke(style: &str, color: egui::Color32) -> egui::Stroke {
    match style {
        "none" => egui::Stroke::new(0.0, egui::Color32::TRANSPARENT),
        _ => egui::Stroke::new(1.0, color),
    }
}

fn theme_shadow(
    theme: &ResolvedThemeVariant,
    surface: &str,
) -> Result<egui::epaint::Shadow, ThemeAdapterError> {
    let shadow_style = theme.string("windows", "shadow_style").unwrap_or("soft");
    if shadow_style == "none" {
        return Ok(egui::epaint::Shadow {
            offset: [0, 0],
            blur: 0,
            spread: 0,
            color: egui::Color32::TRANSPARENT,
        });
    }
    if shadow_style == "system" {
        return Ok(egui::epaint::Shadow::default());
    }

    let Some(table) = nested_table(theme, "shadows", surface) else {
        return Ok(egui::epaint::Shadow::default());
    };
    let number = |key: &str, fallback: f64| {
        table
            .get(key)
            .and_then(Value::as_float)
            .or_else(|| table.get(key).and_then(Value::as_integer).map(|v| v as f64))
            .unwrap_or(fallback)
    };
    let color = optional_color(theme, &format!("shadows.{surface}"), "color", Some(table))?
        .unwrap_or(egui::Color32::from_black_alpha(24));
    Ok(egui::epaint::Shadow {
        offset: [
            number("offset_x", 0.0).round().clamp(-64.0, 64.0) as i8,
            number("offset_y", 4.0).round().clamp(-64.0, 64.0) as i8,
        ],
        blur: number("blur", 12.0).round().clamp(0.0, 128.0) as u8,
        spread: number("spread", 0.0).round().clamp(0.0, 64.0) as u8,
        color,
    })
}

fn parse_color(value: &str) -> Option<egui::Color32> {
    let hex = value.strip_prefix('#')?;
    if !hex.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return None;
    }
    match hex.len() {
        6 => Some(egui::Color32::from_rgb(
            u8::from_str_radix(&hex[0..2], 16).ok()?,
            u8::from_str_radix(&hex[2..4], 16).ok()?,
            u8::from_str_radix(&hex[4..6], 16).ok()?,
        )),
        8 => Some(egui::Color32::from_rgba_unmultiplied(
            u8::from_str_radix(&hex[0..2], 16).ok()?,
            u8::from_str_radix(&hex[2..4], 16).ok()?,
            u8::from_str_radix(&hex[4..6], 16).ok()?,
            u8::from_str_radix(&hex[6..8], 16).ok()?,
        )),
        _ => None,
    }
}

fn mix(a: egui::Color32, b: egui::Color32, amount: f32) -> egui::Color32 {
    let amount = amount.clamp(0.0, 1.0);
    let a = a.to_srgba_unmultiplied();
    let b = b.to_srgba_unmultiplied();
    let lerp = |left: u8, right: u8| {
        (left as f32 + (right as f32 - left as f32) * amount)
            .round()
            .clamp(0.0, 255.0) as u8
    };
    egui::Color32::from_rgba_unmultiplied(
        lerp(a[0], b[0]),
        lerp(a[1], b[1]),
        lerp(a[2], b[2]),
        lerp(a[3], b[3]),
    )
}

fn relative_luminance(color: egui::Color32) -> f32 {
    let [red, green, blue, _] = color.to_srgba_unmultiplied();
    let linear = |channel: u8| {
        let value = channel as f32 / 255.0;
        if value <= 0.04045 {
            value / 12.92
        } else {
            ((value + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * linear(red) + 0.7152 * linear(green) + 0.0722 * linear(blue)
}

fn contrast_ratio(foreground: egui::Color32, background: egui::Color32) -> f32 {
    let foreground = relative_luminance(foreground);
    let background = relative_luminance(background);
    (foreground.max(background) + 0.05) / (foreground.min(background) + 0.05)
}

fn contrast_foreground(preferred: egui::Color32, background: egui::Color32) -> egui::Color32 {
    if contrast_ratio(preferred, background) >= 4.5 {
        return preferred;
    }
    let black = egui::Color32::BLACK;
    let white = egui::Color32::WHITE;
    if contrast_ratio(white, background) >= contrast_ratio(black, background) {
        white
    } else {
        black
    }
}

fn accessible_text_color(preferred: egui::Color32, background: egui::Color32) -> egui::Color32 {
    contrast_foreground(preferred, background)
}

fn clamp_opacity(value: f64) -> f32 {
    value.clamp(0.0, 1.0) as f32
}

fn mix_color(base: egui::Color32, tint: egui::Color32, amount: f32) -> egui::Color32 {
    let amount = amount.clamp(0.0, 1.0);
    let [br, bg, bb, ba] = base.to_srgba_unmultiplied();
    let [tr, tg, tb, ta] = tint.to_srgba_unmultiplied();
    let mix = |left: u8, right: u8| {
        (left as f32 + (right as f32 - left as f32) * amount)
            .round()
            .clamp(0.0, 255.0) as u8
    };
    egui::Color32::from_rgba_unmultiplied(mix(br, tr), mix(bg, tg), mix(bb, tb), mix(ba, ta))
}

fn multiply_alpha(color: egui::Color32, opacity: f32) -> egui::Color32 {
    let [red, green, blue, alpha] = color.to_srgba_unmultiplied();
    egui::Color32::from_rgba_unmultiplied(
        red,
        green,
        blue,
        (alpha as f32 * opacity.clamp(0.0, 1.0)).round() as u8,
    )
}

#[cfg(test)]
mod tests {
    use super::super::assets::ThemeAssets;
    use super::*;

    fn variant(source: &str, mode: ThemeMode) -> ResolvedThemeVariant {
        let data = toml::from_str::<Table>(source).expect("theme variant TOML should parse");
        ResolvedThemeVariant {
            theme_id: "adapter-test".to_owned(),
            theme_name: "Adapter Test".to_owned(),
            mode,
            capabilities: Default::default(),
            data,
            assets: Arc::new(ThemeAssets::default()),
        }
    }

    #[test]
    fn all_bundled_themes_build_for_both_appearance_modes() {
        let bundled = [
            (
                "jpeg-viewer",
                include_str!("../../../themes/jpeg-viewer/theme.toml"),
            ),
            ("cosmic", include_str!("../../../themes/cosmic/theme.toml")),
            ("gnome", include_str!("../../../themes/gnome/theme.toml")),
            ("win98", include_str!("../../../themes/win98/theme.toml")),
        ];

        for (name, source) in bundled {
            let loaded = super::super::loader::load_embedded_theme(name, source)
                .unwrap_or_else(|error| panic!("{name} should load: {error}"));
            for mode in [ThemeMode::Light, ThemeMode::Dark] {
                let variant = loaded
                    .definition
                    .resolve_variant(mode)
                    .unwrap_or_else(|error| panic!("{name} {mode:?} should resolve: {error}"));
                let (_, tokens) = build_style(&variant, ThemeApplyOptions::default(), 1.0)
                    .unwrap_or_else(|error| panic!("{name} {mode:?} should adapt: {error}"));
                if name == "win98" {
                    assert_eq!(tokens.corner_radii.square, 0);
                    assert_eq!(tokens.corner_radii.subtle, 0);
                    assert_eq!(tokens.corner_radii.rounded, 0);
                }
            }
        }
    }

    #[test]
    fn parses_rgb_and_rgba_colors() {
        assert_eq!(
            parse_color("#123456"),
            Some(egui::Color32::from_rgb(0x12, 0x34, 0x56))
        );
        assert_eq!(
            parse_color("#12345678"),
            Some(egui::Color32::from_rgba_unmultiplied(
                0x12, 0x34, 0x56, 0x78
            ))
        );
        assert!(parse_color("123456").is_none());
        assert!(parse_color("#12GG56").is_none());
        assert!(parse_color("#12345").is_none());
    }

    #[test]
    fn maps_semantic_palette_and_corner_tokens_to_visuals() {
        let theme = variant(
            r##"
                [colors]
                window = "#101112"
                panel = "#202122"
                surface = "#303132"
                text = "#F0F1F2"
                accent = "#55AA99"
                border = "#444546"

                [geometry]
                density = "compact"
                corner_style = "square"
                window_corner_style = "subtle"
                image_viewport_padding = [11.0, 12.0, 13.0, 14.0]
                fit_window_padding = "top_only"

                [geometry.corner_radii]
                square = 0
                subtle = 6
                rounded = 13

                [widgets]
                border_style = "beveled"
                slider_style = "bordered"
                switch_style = "classic"

                [widgets.colors]
                slider_rail_border = "#707172"

                [buttons]
                style = "classic"
                shape = "pill"
                border_style = "beveled"

                [bevel]
                stroke = 2.0
                highlight_outer = "#FFFFFF"
                highlight_inner = "#DFDFDF"
                shadow_inner = "#808080"
                shadow_outer = "#000000"

                [context_menus]
                style = "classic"
                corner_style = "square"
                border_style = "beveled"

                [context_menus.colors]
                background = "#303132"
                foreground = "#F0F1F2"
                item_hover = "#404142"
                item_hover_foreground = "#FFFFFF"

                [titlebar]
                corner_style = "rounded"

                [titlebar.colors]
                border = "#334455"

                [toolbar.colors]
                foreground = "#AABBCC"

                [tabs]
                shape = "subtle"

                [toolbar]
                corner_style = "square"

                [masonry_dock]
                corner_style = "rounded"
            "##,
            ThemeMode::Dark,
        );
        let (style, tokens) = build_style(&theme, ThemeApplyOptions::default(), 1.0).unwrap();
        assert!(style.visuals.dark_mode);
        assert_eq!(
            style.visuals.window_fill,
            egui::Color32::from_rgb(0x10, 0x11, 0x12)
        );
        assert_eq!(tokens.density, ThemeDensity::Compact);
        assert_eq!(tokens.switch_style, ThemeSwitchStyle::Square);
        assert_eq!(tokens.slider_style, ThemeSliderStyle::Bordered);
        assert_eq!(tokens.widget_border_style, ThemeBorderStyle::Beveled);
        assert_eq!(tokens.button_border_style, ThemeBorderStyle::Beveled);
        assert_eq!(
            tokens.bevel.expect("bevel palette should resolve").stroke,
            2.0
        );
        assert_eq!(tokens.widget_corner_radius, egui::CornerRadius::ZERO);
        assert_eq!(tokens.button_corner_shape, ThemeCornerShape::Pill);
        assert_eq!(tokens.corner_radii.square, 0);
        assert_eq!(tokens.corner_radii.subtle, 6);
        assert_eq!(tokens.corner_radii.rounded, 13);
        assert_eq!(tokens.image_viewport_padding, [11.0, 12.0, 13.0, 14.0]);
        assert_eq!(tokens.fit_window_padding, ThemeFitWindowPadding::TopOnly);
        assert_eq!(tokens.window_corner_radius, egui::CornerRadius::same(6));
        assert_eq!(tokens.titlebar_corner_radius, egui::CornerRadius::same(13));
        assert_eq!(
            tokens.titlebar_border,
            Some(egui::Color32::from_rgb(0x33, 0x44, 0x55))
        );
        assert_eq!(
            tokens.toolbar_foreground,
            Some(egui::Color32::from_rgb(0xAA, 0xBB, 0xCC))
        );
        assert_eq!(
            tokens
                .button_corner_shape
                .resolve(tokens.corner_radii, 30.0),
            egui::CornerRadius::same(15)
        );
        assert_eq!(tokens.context_menu_corner_radius, egui::CornerRadius::ZERO);
        assert_eq!(tokens.context_menu_style, ThemeContextMenuStyle::Classic);
        assert_eq!(
            tokens.context_menu_border_style,
            ThemeContextMenuBorderStyle::Beveled
        );
        assert_eq!(
            tokens.context_menu_background,
            Some(egui::Color32::from_rgb(0x30, 0x31, 0x32))
        );
        assert_eq!(
            tokens.context_menu_foreground,
            Some(egui::Color32::from_rgb(0xF0, 0xF1, 0xF2))
        );
        assert_eq!(
            tokens.context_menu_item_hover_foreground,
            Some(egui::Color32::WHITE)
        );
        assert_eq!(tokens.tab_corner_radius, egui::CornerRadius::same(6));
        assert_eq!(tokens.toolbar_corner_radius, egui::CornerRadius::ZERO);
        assert_eq!(tokens.dock_corner_radius, egui::CornerRadius::same(13));
        assert_eq!(
            tokens.slider_rail_border,
            Some(egui::Color32::from_rgb(0x70, 0x71, 0x72))
        );
    }

    #[test]
    fn resolves_theme_owned_titlebar_toolbar_and_desktop_menu_metrics() {
        let theme = variant(
            r##"
                [colors]
                window = "#101112"
                panel = "#202122"
                surface = "#303132"
                text = "#F0F1F2"
                accent = "#55AA99"

                [widgets]
                border_style = "beveled"

                [titlebar]
                style = "flat"
                navigation_slot_width = 72.0

                [desktop_menu_bar]
                style = "flat"
                horizontal_padding = 9.0
                item_spacing = 17.0
                compact_item_spacing = 5.0
                button_padding_x = 11.0
                compact_button_padding_x = 7.0

                [toolbar]
                style = "classic"
                border_style = "beveled"
                shadow_style = "raised"
                padding_x = 12.0
                padding_y = 5.0
                compact_padding_x = 6.0
                compact_padding_y = -2.0
                content_margin_x = 10.0
                compact_content_margin_x = 4.0
                slideshow_options_position = "before_primary"

                [masonry_dock]
                border_style = "none"
            "##,
            ThemeMode::Light,
        );
        let (_, tokens) = build_style(&theme, ThemeApplyOptions::default(), 1.0).unwrap();

        assert_eq!(tokens.titlebar_style, ThemeTitlebarStyle::Flat);
        assert_eq!(tokens.titlebar_navigation_slot_width, 72.0);
        assert_eq!(tokens.desktop_menu_bar_style, ThemeMenuBarStyle::Flat);
        assert_eq!(tokens.desktop_menu_bar_horizontal_padding, 9.0);
        assert_eq!(tokens.desktop_menu_bar_item_spacing, 17.0);
        assert_eq!(tokens.desktop_menu_bar_compact_item_spacing, 5.0);
        assert_eq!(tokens.desktop_menu_bar_button_padding_x, 11.0);
        assert_eq!(tokens.desktop_menu_bar_compact_button_padding_x, 7.0);
        assert_eq!(tokens.toolbar_style, ThemeToolbarStyle::Classic);
        assert_eq!(tokens.toolbar_border_style, ThemeBorderStyle::Beveled);
        assert_eq!(tokens.toolbar_shadow_style, ThemeToolbarShadowStyle::Raised);
        assert_eq!(tokens.toolbar_padding_x, 12.0);
        assert_eq!(tokens.toolbar_padding_y, 5.0);
        assert_eq!(tokens.toolbar_compact_padding_x, 6.0);
        assert_eq!(tokens.toolbar_compact_padding_y, -2.0);
        assert_eq!(tokens.toolbar_content_margin_x, 10.0);
        assert_eq!(tokens.toolbar_compact_content_margin_x, 4.0);
        assert_eq!(
            tokens.toolbar_slideshow_position,
            ThemeToolbarSlideshowPosition::BeforePrimary
        );
        assert_eq!(tokens.dock_border_style, ThemeBorderStyle::None);
    }

    #[test]
    fn resolves_theme_owned_menu_metrics_and_legacy_defaults() {
        let themed = variant(
            r##"
                [colors]
                window = "#101112"
                panel = "#202122"
                surface = "#303132"
                text = "#F0F1F2"
                accent = "#55AA99"

                [menus]
                item_min_height = 28.0
                horizontal_padding = 10.0
                item_spacing = 1.5
                popup_margin = 7
                submenu_gap = 3.0
                icon_size = 18.0
                icon_action_size = 36.0
                border_stroke = 1.5
                bevel_stroke = 2.0
                separator_stroke = 0.75
            "##,
            ThemeMode::Dark,
        );
        let (_, tokens) = build_style(&themed, ThemeApplyOptions::default(), 1.0).unwrap();
        assert_eq!(
            tokens.menu_metrics,
            ThemeMenuMetrics {
                item_min_height: 28.0,
                horizontal_padding: 10.0,
                item_spacing: 1.5,
                popup_margin: 7,
                submenu_gap: 3.0,
                icon_size: 18.0,
                icon_action_size: 36.0,
                border_stroke: 1.5,
                bevel_stroke: 2.0,
                separator_stroke: 0.75,
            }
        );

        let legacy = variant(
            r##"
                [colors]
                window = "#101112"
                panel = "#202122"
                surface = "#303132"
                text = "#F0F1F2"
                accent = "#55AA99"
            "##,
            ThemeMode::Dark,
        );
        let (_, tokens) = build_style(&legacy, ThemeApplyOptions::default(), 1.0).unwrap();
        assert_eq!(tokens.menu_metrics, ThemeMenuMetrics::default());
    }

    #[test]
    fn explicit_accent_override_takes_precedence_over_theme_accent() {
        let theme = variant(
            r##"
                [colors]
                window = "#101112"
                panel = "#202122"
                surface = "#303132"
                text = "#F0F1F2"
                accent = "#55AA99"
            "##,
            ThemeMode::Dark,
        );
        let override_color = egui::Color32::from_rgb(0xAB, 0xCD, 0xEF);
        let (_, tokens) = build_style(
            &theme,
            ThemeApplyOptions {
                accent_override: Some(override_color),
                ..Default::default()
            },
            1.0,
        )
        .unwrap();
        assert_eq!(tokens.palette_accent, override_color);
    }

    #[test]
    fn user_corner_radius_overrides_replace_only_the_effective_theme_values() {
        let theme = variant(
            r##"
                [colors]
                window = "#101112"
                panel = "#202122"
                surface = "#303132"
                text = "#F0F1F2"
                accent = "#55AA99"

                [geometry]
                corner_style = "subtle"
                window_corner_style = "rounded"

                [geometry.corner_radii]
                square = 0
                subtle = 5
                rounded = 12

                [tabs]
                style = "flat"
                shape = "rounded"

                [tabs.colors]
                active_foreground = "#FFFFFF"

                [widgets]
                accent_hover_mix = 0.62
                accent_pressed_mix = 0.84
            "##,
            ThemeMode::Dark,
        );
        let (_, tokens) = build_style(
            &theme,
            ThemeApplyOptions {
                corner_radius_overrides: ThemeCornerRadiusOverrides {
                    subtle: Some(8),
                    rounded: Some(16),
                },
                ..Default::default()
            },
            1.0,
        )
        .unwrap();
        assert_eq!(tokens.theme_corner_radii.square, 0);
        assert_eq!(tokens.theme_corner_radii.subtle, 5);
        assert_eq!(tokens.theme_corner_radii.rounded, 12);
        assert_eq!(tokens.corner_radii.square, 0);
        assert_eq!(tokens.corner_radii.subtle, 8);
        assert_eq!(tokens.corner_radii.rounded, 16);
        assert_eq!(tokens.tab_style, ThemeTabStyle::Flat);
        assert_eq!(tokens.accent_hover_mix, 0.62);
        assert_eq!(tokens.accent_pressed_mix, 0.84);
        assert_eq!(tokens.button_style, ThemeButtonStyle::Standard);
        assert_eq!(tokens.tab_active_foreground, Some(egui::Color32::WHITE));
    }

    #[test]
    fn user_corner_radius_overrides_preserve_square_and_semantic_order() {
        let resolved = ThemeCornerRadiusOverrides {
            subtle: Some(20),
            rounded: Some(15),
        }
        .apply(ThemeCornerRadii {
            square: 0,
            subtle: 6,
            rounded: 12,
        });
        assert_eq!(resolved.square, 0);
        assert_eq!(resolved.subtle, 15);
        assert_eq!(resolved.rounded, 15);
    }

    #[test]
    fn rejects_invalid_required_colors_before_application() {
        let theme = variant(
            r##"
                [colors]
                window = "#FFFFFF"
                panel = "#EEEEEE"
                surface = "#FFFFFF"
                text = "#202020"
                accent = "invalid"
            "##,
            ThemeMode::Light,
        );
        assert!(build_style(&theme, ThemeApplyOptions::default(), 1.0).is_err());
    }

    #[test]
    fn theme_foreground_falls_back_when_contrast_is_insufficient() {
        let background = egui::Color32::from_rgb(0xF0, 0xF0, 0xF0);
        let preferred = background;
        let resolved = ensure_theme_text_contrast(preferred, background);
        assert_ne!(resolved, preferred);
        assert!(contrast_ratio(resolved, background) >= 4.5);
    }

    #[test]
    fn opacity_is_applied_only_when_host_allows_it() {
        let mut theme = variant(
            r##"
                [colors]
                window = "#FFFFFFFF"
                panel = "#EEEEEEFF"
                surface = "#FFFFFF"
                text = "#202020"
                accent = "#00857B"

                [effects]
                panel_opacity = 0.5
            "##,
            ThemeMode::Light,
        );
        theme
            .capabilities
            .features
            .insert("window_transparency".to_owned());
        let (opaque, _) = build_style(&theme, ThemeApplyOptions::default(), 1.0).unwrap();
        let (glass, _) = build_style(
            &theme,
            ThemeApplyOptions {
                allow_surface_opacity: true,
                ..Default::default()
            },
            1.0,
        )
        .unwrap();
        assert_eq!(opaque.visuals.panel_fill.a(), 255);
        assert_eq!(glass.visuals.panel_fill.a(), 128);
    }

    #[test]
    fn bundled_theme_muted_text_is_readable_on_every_surface() {
        for source in [
            include_str!("../../../themes/jpeg-viewer/theme.toml"),
            include_str!("../../../themes/cosmic/theme.toml"),
            include_str!("../../../themes/gnome/theme.toml"),
            include_str!("../../../themes/win98/theme.toml"),
        ] {
            let theme: Table = toml::from_str(source).unwrap();
            for mode in ["light", "dark"] {
                let color = |role: &str| {
                    egui::Color32::from_hex(theme[mode]["colors"][role].as_str().unwrap()).unwrap()
                };
                for surface in ["window", "panel", "surface", "surface_alt"] {
                    assert!(
                        contrast_ratio(color("text_muted"), color(surface)) >= 4.5,
                        "{mode} muted text on {surface}:\n{source}"
                    );
                }
            }
        }
    }
}
