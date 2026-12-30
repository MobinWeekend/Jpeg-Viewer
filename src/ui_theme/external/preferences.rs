//! Typed, non-binding feature preferences extracted from validated theme definitions.
//!
//! This module contains no GUI framework types. Theme preferences describe defaults;
//! application constraints and explicit user overrides are resolved elsewhere.

use std::collections::BTreeMap;
use std::sync::OnceLock;

use super::loader::load_embedded_theme;
use super::model::ThemeDefinition;

#[derive(Debug, Clone, Default, PartialEq)]
pub struct ThemeFeaturePreferences {
    pub main_ui_placement: Option<String>,
    pub desktop_menu_bar: Option<String>,
    pub navigation_auto_hide: Option<String>,
    pub custom_titlebar_navigation: Option<bool>,
    pub dialup_reveal: Option<bool>,
    pub os_background_blur: Option<bool>,
    pub navigation_ui_show_metadata: Option<bool>,
    pub navigation_ui_show_image_counter: Option<bool>,
    pub show_side_navigation_buttons: Option<bool>,
    pub show_slideshow_navigation_buttons: Option<bool>,
    pub navigation_ui_show_fullscreen_button: Option<bool>,
    pub main_view_background_opacity: Option<f32>,
    pub workspace_tabs_in_titlebar: Option<bool>,
    pub center_custom_window_title: Option<bool>,
    pub native_window_rounding: Option<bool>,
    pub title_bar_color_mode: Option<String>,
    /// Retained for the future button-animation implementation. The current
    /// reusable button system does not yet expose an animation enable/disable API.
    pub button_animations: Option<bool>,
    pub supports_dialup_reveal: bool,
    pub supports_window_transparency: bool,
    pub supports_button_animations: bool,
}

impl ThemeDefinition {
    /// Extract only preferences explicitly declared as supported by this theme.
    /// Missing values remain `None`; they do not silently become theme defaults.
    pub fn feature_preferences(&self) -> ThemeFeaturePreferences {
        let declared = |key: &str| self.capabilities.preferences.contains(key);
        let string = |key: &str| {
            declared(key)
                .then(|| self.preferences.get(key).and_then(toml::Value::as_str))
                .flatten()
                .map(str::to_owned)
        };
        let boolean = |key: &str| {
            declared(key)
                .then(|| self.preferences.get(key).and_then(toml::Value::as_bool))
                .flatten()
        };

        ThemeFeaturePreferences {
            main_ui_placement: string("main_ui_placement"),
            desktop_menu_bar: string("desktop_menu_bar"),
            navigation_auto_hide: string("navigation_auto_hide"),
            custom_titlebar_navigation: boolean("custom_titlebar_navigation"),
            dialup_reveal: boolean("dialup_reveal"),
            os_background_blur: boolean("os_background_blur"),
            navigation_ui_show_metadata: boolean("navigation_ui_show_metadata"),
            navigation_ui_show_image_counter: boolean("navigation_ui_show_image_counter"),
            show_side_navigation_buttons: boolean("show_side_navigation_buttons"),
            show_slideshow_navigation_buttons: boolean("show_slideshow_navigation_buttons"),
            navigation_ui_show_fullscreen_button: boolean("navigation_ui_show_fullscreen_button"),
            main_view_background_opacity: declared("main_view_background_opacity")
                .then(|| {
                    self.preferences
                        .get("main_view_background_opacity")
                        .and_then(|value| {
                            value
                                .as_float()
                                .or_else(|| value.as_integer().map(|number| number as f64))
                        })
                })
                .flatten()
                .map(|value| value as f32),
            workspace_tabs_in_titlebar: boolean("workspace_tabs_in_titlebar"),
            center_custom_window_title: boolean("center_custom_window_title"),
            native_window_rounding: boolean("native_window_rounding"),
            title_bar_color_mode: string("title_bar_color_mode"),
            button_animations: boolean("button_animations"),
            supports_dialup_reveal: self.capabilities.features.contains("dialup_reveal"),
            supports_window_transparency: self
                .capabilities
                .features
                .contains("window_transparency"),
            supports_button_animations: self.capabilities.features.contains("button_animations"),
        }
    }
}

impl ThemeFeaturePreferences {
    /// Keep this theme's visual preferences and take placement and behavior
    /// from `layout`.
    pub fn with_layout_of(self, layout: Self) -> Self {
        Self {
            main_ui_placement: layout.main_ui_placement,
            desktop_menu_bar: layout.desktop_menu_bar,
            navigation_auto_hide: layout.navigation_auto_hide,
            custom_titlebar_navigation: layout.custom_titlebar_navigation,
            navigation_ui_show_metadata: layout.navigation_ui_show_metadata,
            navigation_ui_show_image_counter: layout.navigation_ui_show_image_counter,
            show_side_navigation_buttons: layout.show_side_navigation_buttons,
            show_slideshow_navigation_buttons: layout.show_slideshow_navigation_buttons,
            navigation_ui_show_fullscreen_button: layout.navigation_ui_show_fullscreen_button,
            workspace_tabs_in_titlebar: layout.workspace_tabs_in_titlebar,
            center_custom_window_title: layout.center_custom_window_title,
            ..self
        }
    }
}

/// The bundled JPEG Viewer theme, the reference for the intended layout.
pub fn viewer_layout_theme() -> Option<&'static ThemeDefinition> {
    static THEME: OnceLock<Option<ThemeDefinition>> = OnceLock::new();
    THEME
        .get_or_init(|| {
            load_embedded_theme(
                "jpeg-viewer",
                include_str!("../../../themes/jpeg-viewer/theme.toml"),
            )
            .ok()
            .map(|loaded| loaded.definition)
        })
        .as_ref()
}

/// Resolve the feature defaults shipped with the legacy Look profiles from the
/// same TOML files used by the external loader. Parsing is performed once; no
/// palette or feature-default copy is maintained in Rust source.
pub fn builtin_theme_feature_preferences(profile: &str) -> ThemeFeaturePreferences {
    static BUILTIN: OnceLock<BTreeMap<String, ThemeFeaturePreferences>> = OnceLock::new();
    let theme_id = match profile {
        "cosmic" => "cosmic",
        "gnome" => "gnome",
        "win98" => "win98",
        _ => "jpeg-viewer",
    };

    let preferences = BUILTIN.get_or_init(|| {
        let sources = [
            (
                "jpeg-viewer",
                include_str!("../../../themes/jpeg-viewer/theme.toml"),
            ),
            ("cosmic", include_str!("../../../themes/cosmic/theme.toml")),
            ("gnome", include_str!("../../../themes/gnome/theme.toml")),
            ("win98", include_str!("../../../themes/win98/theme.toml")),
        ];
        let mut result = BTreeMap::new();
        for (id, source) in sources {
            if let Ok(loaded) = load_embedded_theme(id, source) {
                result.insert(id.to_owned(), loaded.definition.feature_preferences());
            }
        }
        result
    });

    preferences.get(theme_id).cloned().unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bundled_theme_preferences_are_read_from_toml() {
        let native = builtin_theme_feature_preferences("native");
        assert_eq!(native.custom_titlebar_navigation, Some(true));
        assert_eq!(native.os_background_blur, Some(true));
        assert_eq!(native.navigation_ui_show_metadata, Some(true));
        assert_eq!(native.navigation_ui_show_image_counter, Some(true));
        assert_eq!(native.workspace_tabs_in_titlebar, Some(true));
        assert_eq!(native.center_custom_window_title, Some(true));
        assert_eq!(native.native_window_rounding, Some(true));
        assert_eq!(native.title_bar_color_mode.as_deref(), Some("main_view"));
        assert_eq!(native.main_view_background_opacity, Some(0.35));

        let cosmic = builtin_theme_feature_preferences("cosmic");
        assert_eq!(cosmic.custom_titlebar_navigation, Some(false));
        assert_eq!(cosmic.workspace_tabs_in_titlebar, Some(false));
        assert_eq!(cosmic.main_view_background_opacity, Some(0.42));
        assert_eq!(cosmic.title_bar_color_mode.as_deref(), Some("system"));

        let gnome = builtin_theme_feature_preferences("gnome");
        assert_eq!(gnome.custom_titlebar_navigation, Some(false));
        assert_eq!(gnome.workspace_tabs_in_titlebar, Some(false));
        assert_eq!(gnome.main_view_background_opacity, Some(0.40));

        let win98 = builtin_theme_feature_preferences("win98");
        assert_eq!(win98.custom_titlebar_navigation, Some(false));
        assert_eq!(win98.workspace_tabs_in_titlebar, Some(false));
        assert_eq!(win98.native_window_rounding, Some(false));
        assert_eq!(win98.os_background_blur, Some(false));
        assert_eq!(win98.main_view_background_opacity, None);
        assert_eq!(win98.dialup_reveal, Some(true));
        assert!(win98.supports_dialup_reveal);
        assert!(!win98.supports_window_transparency);
        assert_eq!(native.main_ui_placement.as_deref(), Some("native"));
        assert_eq!(native.desktop_menu_bar.as_deref(), Some("off"));
        assert_eq!(cosmic.main_ui_placement.as_deref(), Some("floating_bottom"));
        assert_eq!(cosmic.desktop_menu_bar.as_deref(), Some("on"));
        assert_eq!(gnome.main_ui_placement.as_deref(), Some("floating_top"));
        assert_eq!(win98.main_ui_placement.as_deref(), Some("full_width_top"));
    }

    #[test]
    fn desktop_themes_request_their_navigation_layout() {
        for profile in ["cosmic", "gnome"] {
            let theme = builtin_theme_feature_preferences(profile);
            assert_eq!(theme.navigation_ui_show_metadata, Some(false));
            assert_eq!(theme.navigation_ui_show_image_counter, Some(false));
            assert_eq!(theme.show_slideshow_navigation_buttons, Some(false));
            assert_eq!(theme.show_side_navigation_buttons, Some(true));
            assert_eq!(theme.navigation_ui_show_fullscreen_button, Some(true));
        }
    }

    #[test]
    fn capability_without_preference_does_not_invent_a_default() {
        let theme = load_embedded_theme(
            "native",
            include_str!("../../../themes/jpeg-viewer/theme.toml"),
        )
        .unwrap()
        .definition;
        let preferences = theme.feature_preferences();
        assert_eq!(preferences.button_animations, None);
    }
}

#[cfg(test)]
mod layout_tests {
    use super::*;
    use crate::ui_theme::external::ThemeMode;

    #[test]
    fn keeping_the_viewer_look_borrows_layout_but_not_styling() {
        let viewer = viewer_layout_theme().unwrap();
        let win98 = load_embedded_theme("win98", include_str!("../../../themes/win98/theme.toml"))
            .unwrap()
            .definition;

        let preferences = win98
            .feature_preferences()
            .with_layout_of(viewer.feature_preferences());
        assert_eq!(preferences.main_ui_placement.as_deref(), Some("native"));
        assert_eq!(preferences.desktop_menu_bar.as_deref(), Some("off"));
        assert_eq!(preferences.dialup_reveal, Some(true));
        assert_eq!(preferences.title_bar_color_mode.as_deref(), Some("system"));

        for mode in [ThemeMode::Light, ThemeMode::Dark] {
            let theme = win98.resolve_variant(mode).unwrap();
            let layout = viewer.resolve_variant(mode).unwrap();
            let merged = theme.with_layout_of(&layout);
            let token = |variant: &crate::ui_theme::external::ResolvedThemeVariant,
                         section: &str,
                         key: &str| variant.data[section].get(key).cloned();
            for (section, key) in [("geometry", "density"), ("toolbar", "padding_x")] {
                assert_eq!(token(&merged, section, key), token(&layout, section, key));
            }
            for (section, key) in [("geometry", "corner_style"), ("buttons", "style")] {
                assert_eq!(token(&merged, section, key), token(&theme, section, key));
            }
            assert_eq!(merged.data["colors"], theme.data["colors"]);
        }
    }
}
