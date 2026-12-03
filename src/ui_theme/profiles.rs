//! Appearance-profile selection and navigation placement policy.

use eframe::egui;

pub fn resolve_look_profile(preference: &str) -> &'static str {
    match preference {
        "native" => "native",
        "cosmic" => "cosmic",
        "gnome" => "gnome",
        "win98" => "win98",
        _ => super::platform::detect_desktop_look(),
    }
}

/// Resolve the saved appearance-mode choice independently from the active Look profile.
/// Themes never force Light or Dark; only the user's application setting selects the mode.
pub fn effective_theme_preference(
    theme_preference: &str,
    _look_preference: &str,
) -> egui::ThemePreference {
    match theme_preference {
        "light" => egui::ThemePreference::Light,
        "dark" => egui::ThemePreference::Dark,
        _ => egui::ThemePreference::System,
    }
}

pub fn current_look_profile(ctx: &egui::Context) -> &'static str {
    // Resolve to static labels so overlay toolbars can query this every frame without
    // allocating a new String in the viewer's rendering path.
    ctx.data(|data| {
        match data
            .get_temp::<String>(egui::Id::unique("jpeg_viewer_look_profile"))
            .as_deref()
        {
            Some("cosmic") => "cosmic",
            Some("gnome") => "gnome",
            Some("win98") => "win98",
            _ => "native",
        }
    })
}

/// Resolve toolbar/navigation placement with application constraints and overrides.
/// Automatic placement first follows the active theme request, then the active look.
pub fn resolve_main_ui_placement(preference: &str, ctx: &egui::Context) -> &'static str {
    // The Win98 profile includes a fixed menu bar with its toolbar directly below;
    // separate placement preferences apply again when switching to another profile.
    // The Win98 profile requires its classic full-width toolbar. This is an
    // application constraint and therefore outranks both saved and theme preferences.
    if current_look_profile(ctx) == "win98" {
        return "win98";
    }
    let theme = super::preferences::active_theme_feature_preferences(ctx);
    let preference = super::preferences::resolve_choice_preference(
        preference,
        theme.main_ui_placement.as_deref(),
    );
    match preference {
        "native" => "native",
        "cosmic" => "cosmic",
        "gnome" => "gnome",
        "win98" => "win98",
        _ => current_look_profile(ctx),
    }
}

/// Resolve the three-state auto-hide preference. In Automatic mode, auto-hide is
/// deliberately disabled for COSMIC/GNOME-style toolbar placements so controls do
/// not disappear from their desktop-style header/footer positions.
pub fn navigation_auto_hide_enabled(
    settings: &crate::settings::AppSettings,
    ctx: &egui::Context,
) -> bool {
    // Fullscreen temporarily overrides the saved preference for every look/placement.
    // Leaving fullscreen restores the user's normal Auto/On/Off choice automatically.
    if ctx.input(|input| input.viewport().fullscreen.unwrap_or(false)) {
        return true;
    }
    let theme = super::preferences::active_theme_feature_preferences(ctx);
    let theme_preference = theme
        .navigation_auto_hide
        .as_deref()
        .and_then(|value| match value {
            "on" => Some(true),
            "off" => Some(false),
            _ => None,
        });
    let user_override = match settings.navigation_ui_auto_hide_preference.as_str() {
        "on" => Some(true),
        "off" => Some(false),
        _ => None,
    };
    let application_default =
        resolve_main_ui_placement(&settings.main_ui_placement_preference, ctx) == "native";
    super::preferences::resolve_preference(
        None,
        user_override,
        theme_preference,
        application_default,
    )
    .value
}

/// Store the resolved profile in egui context data so style refreshes retain it.
pub fn set_look_profile(ctx: &egui::Context, preference: &str) {
    let profile = resolve_look_profile(preference);
    // When an external theme is active, its feature defaults remain the source
    // of appearance preferences. Changing the legacy layout profile must not
    // silently replace those preferences with the built-in profile's defaults.
    if super::external::active_resolved_theme(ctx).is_none() {
        super::preferences::set_theme_feature_preferences(
            ctx,
            super::external::builtin_theme_feature_preferences(profile),
        );
    }
    let cosmic_frosted = if profile == "cosmic" {
        super::platform::detect_cosmic_frosted(ctx.global_style().visuals.dark_mode).unwrap_or(true)
    } else {
        false
    };
    ctx.data_mut(|data| {
        data.insert_temp(
            egui::Id::unique("jpeg_viewer_look_profile"),
            profile.to_string(),
        );
        // Cache this desktop preference rather than reading a config file in every frame.
        data.insert_temp(
            egui::Id::unique("jpeg_viewer_cosmic_frosted"),
            cosmic_frosted,
        );
    });
    let effective_blur = super::backdrop::os_background_blur_enabled(ctx);
    crate::ui_theme::platform_backdrop::set_enabled(effective_blur);
}

/// Whether the active COSMIC theme allows frosted window surfaces. When the
/// setting is absent (older COSMIC versions), preserve the app's normal preference.
pub fn cosmic_frosted_preference(ctx: &egui::Context) -> bool {
    ctx.data(|data| data.get_temp::<bool>(egui::Id::unique("jpeg_viewer_cosmic_frosted")))
        .unwrap_or(true)
}

#[cfg(test)]
mod navigation_tests {
    use super::*;

    #[test]
    fn automatic_navigation_auto_hide_respects_toolbar_placement() {
        let ctx = egui::Context::default();
        set_look_profile(&ctx, "native");
        let mut settings = crate::settings::AppSettings::default();
        settings.navigation_ui_auto_hide_preference = "auto".to_owned();
        settings.main_ui_placement_preference = "native".to_owned();
        assert!(navigation_auto_hide_enabled(&settings, &ctx));

        settings.main_ui_placement_preference = "cosmic".to_owned();
        assert!(!navigation_auto_hide_enabled(&settings, &ctx));
        settings.main_ui_placement_preference = "gnome".to_owned();
        assert!(!navigation_auto_hide_enabled(&settings, &ctx));

        settings.navigation_ui_auto_hide_preference = "on".to_owned();
        assert!(navigation_auto_hide_enabled(&settings, &ctx));
        settings.navigation_ui_auto_hide_preference = "off".to_owned();
        settings.main_ui_placement_preference = "native".to_owned();
        assert!(!navigation_auto_hide_enabled(&settings, &ctx));
    }
    #[test]
    fn theme_main_placement_applies_only_when_saved_choice_is_auto() {
        let ctx = egui::Context::default();
        set_look_profile(&ctx, "native");
        super::super::preferences::set_theme_feature_preferences(
            &ctx,
            super::super::external::ThemeFeaturePreferences {
                main_ui_placement: Some("cosmic".to_owned()),
                ..Default::default()
            },
        );
        assert_eq!(resolve_main_ui_placement("auto", &ctx), "cosmic");
        assert_eq!(resolve_main_ui_placement("native", &ctx), "native");
    }

    #[test]
    fn win98_toolbar_placement_is_an_application_constraint() {
        let ctx = egui::Context::default();
        set_look_profile(&ctx, "win98");
        super::super::preferences::set_theme_feature_preferences(
            &ctx,
            super::super::external::ThemeFeaturePreferences {
                main_ui_placement: Some("native".to_owned()),
                ..Default::default()
            },
        );
        assert_eq!(resolve_main_ui_placement("native", &ctx), "win98");
    }

    #[test]
    fn theme_navigation_auto_hide_is_used_when_saved_choice_is_auto() {
        let ctx = egui::Context::default();
        set_look_profile(&ctx, "cosmic");
        super::super::preferences::set_theme_feature_preferences(
            &ctx,
            super::super::external::ThemeFeaturePreferences {
                navigation_auto_hide: Some("on".to_owned()),
                ..Default::default()
            },
        );
        let mut settings = crate::settings::AppSettings::default();
        settings.navigation_ui_auto_hide_preference = "auto".to_owned();
        assert!(navigation_auto_hide_enabled(&settings, &ctx));
        settings.navigation_ui_auto_hide_preference = "off".to_owned();
        assert!(!navigation_auto_hide_enabled(&settings, &ctx));
    }

    #[test]
    fn win98_does_not_change_the_users_appearance_mode() {
        assert_eq!(
            effective_theme_preference("system", "win98"),
            egui::ThemePreference::System
        );
        assert_eq!(
            effective_theme_preference("dark", "win98"),
            egui::ThemePreference::Dark
        );
    }
}
