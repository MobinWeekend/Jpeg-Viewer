//! Application-owned preference precedence for theme-requested feature defaults.
//!
//! A theme preference is a request, never a write to `AppSettings`. The order is
//! mandatory application constraint, explicit user override, theme preference,
//! then the safe application default.

use std::sync::Arc;

use eframe::egui;

use crate::settings::AppSettings;

use super::external::{ThemeFeaturePreferences, builtin_theme_feature_preferences};

const THEME_FEATURE_PREFERENCES_ID: &str = "jpeg_viewer_theme_feature_preferences";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PreferenceSource {
    ApplicationConstraint,
    UserOverride,
    ThemePreference,
    ApplicationDefault,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolvedPreference<T> {
    pub value: T,
    pub source: PreferenceSource,
}

/// Resolve one preference using the documented application precedence.
pub fn resolve_preference<T>(
    application_constraint: Option<T>,
    user_override: Option<T>,
    theme_preference: Option<T>,
    application_default: T,
) -> ResolvedPreference<T> {
    if let Some(value) = application_constraint {
        ResolvedPreference {
            value,
            source: PreferenceSource::ApplicationConstraint,
        }
    } else if let Some(value) = user_override {
        ResolvedPreference {
            value,
            source: PreferenceSource::UserOverride,
        }
    } else if let Some(value) = theme_preference {
        ResolvedPreference {
            value,
            source: PreferenceSource::ThemePreference,
        }
    } else {
        ResolvedPreference {
            value: application_default,
            source: PreferenceSource::ApplicationDefault,
        }
    }
}

/// Cache active theme feature defaults in egui context data. The resolved theme
/// is immutable, and this replaces the previous Arc in one operation on theme
/// selection. No parsing or disk IO occurs during rendering.
pub fn set_theme_feature_preferences(ctx: &egui::Context, preferences: ThemeFeaturePreferences) {
    ctx.data_mut(|data| {
        data.insert_temp(
            egui::Id::unique(THEME_FEATURE_PREFERENCES_ID),
            Arc::new(preferences),
        );
    });
}

pub fn active_theme_feature_preferences(ctx: &egui::Context) -> Arc<ThemeFeaturePreferences> {
    if let Some(preferences) = ctx.data(|data| {
        data.get_temp::<Arc<ThemeFeaturePreferences>>(egui::Id::unique(
            THEME_FEATURE_PREFERENCES_ID,
        ))
    }) {
        return preferences;
    }
    Arc::new(builtin_theme_feature_preferences(
        super::current_look_profile(ctx),
    ))
}

/// Resolve the active custom-titlebar navigation value without modifying the
/// saved setting. The stored bool is meaningful only when its override marker
/// was explicitly set by the user.
pub fn resolve_custom_titlebar_navigation(
    settings: &AppSettings,
    ctx: &egui::Context,
) -> ResolvedPreference<bool> {
    let theme = active_theme_feature_preferences(ctx);
    resolve_preference(
        None,
        settings
            .custom_titlebar_navigation_preference_configured
            .then_some(settings.custom_titlebar_navigation),
        theme.custom_titlebar_navigation,
        AppSettings::default().custom_titlebar_navigation,
    )
}

pub fn custom_titlebar_navigation_enabled(settings: &AppSettings, ctx: &egui::Context) -> bool {
    resolve_custom_titlebar_navigation(settings, ctx).value
}

/// Whether the active theme actually advertises the existing dial-up reveal
/// feature. A theme cannot activate an application feature it does not support.
pub fn dialup_reveal_supported(ctx: &egui::Context) -> bool {
    active_theme_feature_preferences(ctx).supports_dialup_reveal
}

pub fn resolve_dialup_reveal(
    settings: &AppSettings,
    ctx: &egui::Context,
) -> ResolvedPreference<bool> {
    let theme = active_theme_feature_preferences(ctx);
    let application_constraint = (!theme.supports_dialup_reveal).then_some(false);
    let user_override = settings
        .win98_dialup_preference_configured
        .then_some(settings.win98_dialup_enabled);
    let theme_preference = if theme.supports_dialup_reveal {
        theme.dialup_reveal
    } else {
        None
    };
    resolve_preference(
        application_constraint,
        user_override,
        theme_preference,
        AppSettings::default().win98_dialup_enabled,
    )
}

pub fn dialup_reveal_enabled(settings: &AppSettings, ctx: &egui::Context) -> bool {
    resolve_dialup_reveal(settings, ctx).value
}

/// Resolve a three-state string setting. `auto` releases the user override and
/// allows the theme's non-auto request to apply; missing or auto theme values
/// fall through to the existing application behavior.
pub fn resolve_choice_preference<'a>(
    user_preference: &'a str,
    theme_preference: Option<&'a str>,
) -> &'a str {
    if user_preference != "auto" {
        user_preference
    } else {
        theme_preference
            .filter(|value| *value != "auto")
            .unwrap_or("auto")
    }
}

/// Theme selection must mutate only the selected look. Independent user
/// settings and their override markers are intentionally left untouched.
pub fn set_look_preference(settings: &mut AppSettings, selection: &str) {
    settings.look_preference = selection.to_owned();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preference_precedence_is_constraint_then_user_then_theme_then_default() {
        assert_eq!(
            resolve_preference(Some(false), Some(true), Some(true), true),
            ResolvedPreference {
                value: false,
                source: PreferenceSource::ApplicationConstraint,
            }
        );
        assert_eq!(
            resolve_preference(None, Some(false), Some(true), true),
            ResolvedPreference {
                value: false,
                source: PreferenceSource::UserOverride,
            }
        );
        assert_eq!(
            resolve_preference(None, None, Some(false), true),
            ResolvedPreference {
                value: false,
                source: PreferenceSource::ThemePreference,
            }
        );
        assert_eq!(
            resolve_preference(None, None, None, true),
            ResolvedPreference {
                value: true,
                source: PreferenceSource::ApplicationDefault,
            }
        );
    }

    #[test]
    fn switching_look_does_not_change_independent_settings_or_overrides() {
        let mut settings = AppSettings::default();
        settings.theme_preference = "dark".to_owned();
        settings.custom_titlebar_navigation = false;
        settings.custom_titlebar_navigation_preference_configured = true;
        settings.os_background_blur = false;
        settings.os_background_blur_preference_configured = true;

        set_look_preference(&mut settings, "win98");

        assert_eq!(settings.look_preference, "win98");
        assert_eq!(settings.theme_preference, "dark");
        assert!(!settings.custom_titlebar_navigation);
        assert!(settings.custom_titlebar_navigation_preference_configured);
        assert!(!settings.os_background_blur);
        assert!(settings.os_background_blur_preference_configured);
    }

    #[test]
    fn titlebar_theme_default_applies_until_user_override_exists() {
        let ctx = egui::Context::default();
        set_theme_feature_preferences(
            &ctx,
            ThemeFeaturePreferences {
                custom_titlebar_navigation: Some(false),
                ..Default::default()
            },
        );
        let mut settings = AppSettings::default();
        assert!(!resolve_custom_titlebar_navigation(&settings, &ctx).value);
        assert_eq!(
            resolve_custom_titlebar_navigation(&settings, &ctx).source,
            PreferenceSource::ThemePreference
        );

        settings.custom_titlebar_navigation = true;
        settings.custom_titlebar_navigation_preference_configured = true;
        assert!(resolve_custom_titlebar_navigation(&settings, &ctx).value);
        assert_eq!(
            resolve_custom_titlebar_navigation(&settings, &ctx).source,
            PreferenceSource::UserOverride
        );
    }

    #[test]
    fn blur_theme_default_applies_until_user_override_exists() {
        let ctx = egui::Context::default();
        set_theme_feature_preferences(
            &ctx,
            ThemeFeaturePreferences {
                os_background_blur: Some(true),
                ..Default::default()
            },
        );
        let mut settings = AppSettings::default();
        settings.os_background_blur = false;
        settings.os_background_blur_preference_configured = false;
        super::super::backdrop::set_os_background_blur_preference(&ctx, &settings);
        assert!(super::super::backdrop::os_background_blur_preference(&ctx));

        settings.os_background_blur_preference_configured = true;
        super::super::backdrop::set_os_background_blur_preference(&ctx, &settings);
        assert!(!super::super::backdrop::os_background_blur_preference(&ctx));
    }

    #[test]
    fn dialup_theme_default_is_used_when_supported_and_unconfigured() {
        let ctx = egui::Context::default();
        set_theme_feature_preferences(
            &ctx,
            ThemeFeaturePreferences {
                dialup_reveal: Some(true),
                supports_dialup_reveal: true,
                ..Default::default()
            },
        );
        let mut settings = AppSettings::default();
        settings.win98_dialup_enabled = false;
        settings.win98_dialup_preference_configured = false;
        assert!(dialup_reveal_enabled(&settings, &ctx));

        settings.win98_dialup_preference_configured = true;
        assert!(!dialup_reveal_enabled(&settings, &ctx));
    }

    #[test]
    fn unsupported_transparency_capability_overrides_theme_and_user_requests() {
        let ctx = egui::Context::default();
        set_theme_feature_preferences(
            &ctx,
            ThemeFeaturePreferences {
                os_background_blur: Some(true),
                supports_window_transparency: false,
                ..Default::default()
            },
        );
        let mut settings = AppSettings::default();
        settings.os_background_blur = true;
        settings.os_background_blur_preference_configured = true;
        super::super::backdrop::set_os_background_blur_preference(&ctx, &settings);
        assert!(!super::super::backdrop::os_background_blur_enabled(&ctx));
    }

    #[test]
    fn unsupported_dialup_feature_is_forced_off_even_with_a_saved_override() {
        let ctx = egui::Context::default();
        set_theme_feature_preferences(&ctx, ThemeFeaturePreferences::default());
        let mut settings = AppSettings::default();
        settings.win98_dialup_enabled = true;
        settings.win98_dialup_preference_configured = true;
        assert!(!dialup_reveal_enabled(&settings, &ctx));
        assert_eq!(
            resolve_dialup_reveal(&settings, &ctx).source,
            PreferenceSource::ApplicationConstraint
        );
    }
}
