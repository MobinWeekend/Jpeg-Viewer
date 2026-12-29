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

/// Resolve toolbar/navigation placement from the user's override and the active
/// theme's generic layout preference. Legacy profile names are accepted only as
/// compatibility aliases for old INI files and third-party themes.
pub fn resolve_main_ui_placement(preference: &str, ctx: &egui::Context) -> &'static str {
    let theme = super::preferences::active_theme_feature_preferences(ctx);
    let requested = super::preferences::resolve_choice_preference(
        preference,
        theme.main_ui_placement.as_deref(),
    );
    match requested {
        "floating_bottom" | "cosmic" => "floating_bottom",
        "floating_top" | "gnome" => "floating_top",
        "full_width_top" | "classic_full_width" | "win98" => "full_width_top",
        "native" => "native",
        _ => "native",
    }
}

/// Whether the user, or failing that the theme, explicitly keeps navigation on
/// screen. "Automatic" is not a request to keep it.
pub fn navigation_kept_on_screen(
    settings: &crate::settings::AppSettings,
    ctx: &egui::Context,
) -> bool {
    match settings.navigation_ui_auto_hide_preference.as_str() {
        "off" => true,
        "on" => false,
        _ => {
            super::preferences::active_theme_feature_preferences(ctx)
                .navigation_auto_hide
                .as_deref()
                == Some("off")
        }
    }
}

/// Resolve the three-state auto-hide preference. In Automatic mode, auto-hide is
/// disabled for non-native toolbar placements so controls remain available in
/// their theme-selected header/footer position.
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
    // Keep platform integration separate from theme rendering. The platform
    // detector reads the compositor's own setting once here; frame-time code only
    // consumes the resulting generic capability flag.
    let desktop_allows_frosted =
        super::platform::detect_platform_frosted_windows(ctx.global_style().visuals.dark_mode)
            .unwrap_or(true);
    ctx.data_mut(|data| {
        data.insert_temp(
            egui::Id::unique("jpeg_viewer_look_profile"),
            profile.to_string(),
        );
        data.insert_temp(
            egui::Id::unique("jpeg_viewer_desktop_allows_frosted"),
            desktop_allows_frosted,
        );
    });
    let effective_blur = super::backdrop::os_background_blur_enabled(ctx);
    crate::ui_theme::platform_backdrop::set_enabled(effective_blur);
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
                main_ui_placement: Some("floating_bottom".to_owned()),
                ..Default::default()
            },
        );
        assert_eq!(resolve_main_ui_placement("auto", &ctx), "floating_bottom");
        assert_eq!(resolve_main_ui_placement("native", &ctx), "native");
        assert_eq!(resolve_main_ui_placement("cosmic", &ctx), "floating_bottom");
        assert_eq!(resolve_main_ui_placement("gnome", &ctx), "floating_top");
        assert_eq!(resolve_main_ui_placement("win98", &ctx), "full_width_top");
    }

    #[test]
    fn look_identity_does_not_override_explicit_or_theme_toolbar_placement() {
        let ctx = egui::Context::default();
        set_look_profile(&ctx, "win98");
        super::super::preferences::set_theme_feature_preferences(
            &ctx,
            super::super::external::ThemeFeaturePreferences {
                main_ui_placement: Some("floating_top".to_owned()),
                ..Default::default()
            },
        );
        assert_eq!(resolve_main_ui_placement("auto", &ctx), "floating_top");
        assert_eq!(resolve_main_ui_placement("native", &ctx), "native");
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
