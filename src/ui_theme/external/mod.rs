//! External, TOML-based theme loading and immutable runtime caching.
//!
//! This subsystem parses and validates theme files outside rendering, resolves
//! their assets once, and exposes immutable resolved variants. `adapter` is the
//! explicit framework boundary; the rest of the model remains egui-independent.

mod adapter;
pub use adapter::{
    ThemeApplyOptions, ThemeBevelPalette, ThemeBorderStyle, ThemeButtonStyle,
    ThemeCaptionButtonStyle, ThemeContextMenuBorderStyle, ThemeContextMenuStyle,
    ThemeCornerRadiusOverrides, ThemeCornerRadii,
    ThemeDensity, ThemeFitWindowPadding, ThemeMenuBarStyle, ThemeMenuMetrics, ThemeSidebarBackground,
    ThemeSliderStyle, ThemeSwitchStyle, ThemeTitlebarStyle, ThemeToolbarShadowStyle,
    ThemeTabStyle, ThemeToolbarSlideshowPosition, ThemeToolbarStyle, active_resolved_theme,
    active_theme_paint_tokens, apply_resolved_theme, ensure_theme_text_contrast,
    merge_theme_font_assets,
};
mod assets;
pub use assets::ResolvedThemeAsset;
mod cache;
mod error;
mod loader;
mod model;
mod preferences;
mod renderer;
mod validation;

pub use cache::{PreparedThemeSelection, ThemeRegistry, embedded_theme_source};
#[cfg(test)]
pub use cache::ThemeSearchRoots;
pub use error::ThemeError;
pub use model::{
    ResolvedThemeVariant, ThemeCapabilities, ThemeDefinition, ThemeMetadata, ThemeMode,
    ThemeOrigin,
};
pub use preferences::{ThemeFeaturePreferences, builtin_theme_feature_preferences};
pub use renderer::{
    active_theme_icon_texture, active_theme_preview_texture,
    paint_theme_surface_texture,
};
