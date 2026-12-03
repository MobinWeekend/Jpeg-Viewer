//! Typed, non-binding feature preferences extracted from validated theme definitions.
//!
//! This module contains no GUI framework types. Theme preferences describe defaults;
//! application constraints and explicit user overrides are resolved elsewhere.

use std::collections::BTreeMap;
use std::sync::OnceLock;

use super::loader::load_embedded_theme;
use super::model::ThemeDefinition;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ThemeFeaturePreferences {
    pub main_ui_placement: Option<String>,
    pub desktop_menu_bar: Option<String>,
    pub navigation_auto_hide: Option<String>,
    pub custom_titlebar_navigation: Option<bool>,
    pub dialup_reveal: Option<bool>,
    pub os_background_blur: Option<bool>,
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

        let cosmic = builtin_theme_feature_preferences("cosmic");
        assert_eq!(cosmic.custom_titlebar_navigation, Some(false));

        let gnome = builtin_theme_feature_preferences("gnome");
        assert_eq!(gnome.custom_titlebar_navigation, Some(false));

        let win98 = builtin_theme_feature_preferences("win98");
        assert_eq!(win98.custom_titlebar_navigation, Some(false));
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
