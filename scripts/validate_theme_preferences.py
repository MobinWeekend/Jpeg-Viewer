#!/usr/bin/env python3
"""Static guardrails for theme preference ownership and override precedence."""

from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]


def read(relative: str) -> str:
    return (ROOT / relative).read_text(encoding="utf-8")


def require(condition: bool, message: str) -> None:
    if not condition:
        raise SystemExit(f"FAIL: {message}")
    print(f"PASS: {message}")


look_ui = read("src/app/settings_menu/look.rs")
preferences = read("src/ui_theme/preferences.rs")
external_preferences = read("src/ui_theme/external/preferences.rs")
profiles = read("src/ui_theme/profiles.rs")
backdrop = read("src/ui_theme/backdrop.rs")
update = read("src/app/update.rs")
window_ui = read("src/app/settings_menu/advanced/window.rs")
settings_load = read("src/settings/load.rs")
settings_save = read("src/settings/save.rs")
settings_model = read("src/settings/mod.rs")

require(
    "set_look_preference(settings, &selected)" in look_ui
    and 'settings.theme_preference = "light"' not in look_ui,
    "Look selection changes the selected profile without forcing Light mode",
)
require(
    "custom_titlebar_navigation_preference_configured = true" not in look_ui
    and "custom_titlebar_navigation =" not in look_ui,
    "Look selection does not rewrite titlebar-navigation settings or override markers",
)
require(
    "pub fn set_look_preference(settings: &mut AppSettings, selection: &str)" in preferences
    and "settings.look_preference = selection.to_owned();" in preferences,
    "The profile-setting helper mutates only look_preference",
)
require(
    "application_constraint" in preferences
    and "user_override" in preferences
    and "theme_preference" in preferences
    and "application_default" in preferences,
    "A common resolver implements constraint > user > theme > default precedence",
)
require(
    "custom_titlebar_navigation_enabled" in read("src/app/ui/overlay/title_bar.rs")
    and "custom_titlebar_navigation_enabled" in read("src/app/ui/overlay/toolbar.rs")
    and "custom_titlebar_navigation_enabled" in read("src/app/ui/overlay/mod.rs"),
    "All titlebar-navigation runtime consumers use the preference resolver",
)
require(
    "dialup_reveal_enabled" in read("src/app/navigation.rs")
    and "dialup_reveal_enabled" in read("src/app/ui/central_panel.rs")
    and "dialup_reveal_enabled" in preferences,
    "Dial-up runtime behavior is resolved through its capability-aware preference helper",
)
require(
    "supports_window_transparency" in external_preferences
    and "active_theme_feature_preferences(ctx).supports_window_transparency" in backdrop,
    "Transparency support is checked from theme capabilities, independently of paint tokens",
)
require(
    "os_background_blur_preference_configured" in settings_model
    and "os_background_blur_preference_configured" in settings_load
    and '"os_background_blur_preference_configured"' in settings_save,
    "OS/DE blur override state is modeled and persisted",
)
require(
    "custom_titlebar_navigation_preference_configured" in settings_load
    and "Older releases stored this value before an explicit override marker" in settings_load,
    "Legacy titlebar-navigation values are preserved when the marker is absent",
)
require(
    "win98_dialup_preference_configured" in settings_load
    and "if !dialup_override_marker_present" in settings_load,
    "Dial-up migration runs only for settings files predating its override marker",
)
require(
    "loaded_schema_version == PROFILE_DERIVED_OVERRIDE_MARKERS_SCHEMA" in settings_load
    and "PROFILE_DERIVED_OVERRIDE_MARKERS_SCHEMA: u32 = 15" in settings_model,
    "Stage 6 marker cleanup is restricted to schema 15 and cannot reclassify older explicit choices",
)
require(
    "platform_backdrop::is_active()" in update
    and "settings_manager.get().os_background_blur" not in update,
    "Window clear-color selection follows the active backdrop, not the stored fallback bool",
)
require(
    "custom_titlebar_navigation_preference_configured = true" in window_ui
    and "custom_titlebar_navigation_preference_configured = false" in window_ui,
    "Settings can explicitly override and restore the titlebar theme default",
)
require(
    "egui" not in external_preferences and "eframe" not in external_preferences,
    "The typed external preference model remains GUI-framework independent",
)

print("All theme preference migration guardrails passed.")
