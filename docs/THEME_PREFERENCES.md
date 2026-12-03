# Theme Feature Preferences and User Overrides

## Purpose

Theme files may request defaults for application features, but they never mutate `AppSettings`. JPEG Viewer owns feature implementation, platform checks, persistence, and precedence resolution.

## Precedence

Resolve every supported feature in this order:

1. **Mandatory application/platform constraint** — the feature cannot be used in the current layout, platform, or state.
2. **Explicit user override** — a value the user deliberately saved.
3. **Theme preference** — the active theme's declared non-binding preference.
4. **Application default** — the safe fallback when no earlier source supplies a value.

A theme preference is not an override. Selecting another theme changes only the active theme/profile; it does not rewrite saved settings or their override markers.

## Preference ownership

| Feature | Theme capability / preference | Explicit user override | Application constraint / fallback |
|---|---|---|---|
| Main toolbar placement | `main_ui_placement` (`auto`, `native`, `floating_bottom`, `floating_top`, `full_width_top`) | `main_ui_placement_preference`; `auto` releases to theme | Application default is `native`. Legacy values `cosmic`, `gnome`, and `win98` remain accepted as compatibility aliases and resolve to generic placements. |
| Desktop menu bar | `desktop_menu_bar` (`auto`, `on`, `off`) | `desktop_menu_bar_preference`; `auto` releases to theme | Hidden in fullscreen; unresolved `auto` uses the safe application default (`off`). |
| Navigation auto-hide | `navigation_auto_hide` (`auto`, `on`, `off`) | `navigation_ui_auto_hide_preference`; `auto` releases to theme | Fullscreen temporarily enables auto-hide; unresolved `auto` is disabled for non-native placements and enabled for native placement. |
| Custom-titlebar navigation | `custom_titlebar_navigation` (boolean) | `custom_titlebar_navigation` when `custom_titlebar_navigation_preference_configured=true` | Hidden/disabled when native decorations are enabled; absent theme value falls back to `AppSettings::default()`. |
| Dial-up reveal | `dialup_reveal` boolean plus the `dialup_reveal` capability | `win98_dialup_enabled` when `win98_dialup_preference_configured=true` | Unsupported themes force the feature off, even if an old user override is stored. |
| OS/DE background blur | `os_background_blur` boolean plus `window_transparency` capability | `os_background_blur` when `os_background_blur_preference_configured=true` | Capability, compositor/platform support, user preference, and fullscreen suppression can prevent the effect. Theme identity does not grant platform capabilities. |
| Button animations | `button_animations` plus `button_animations` capability | Not implemented yet | Reserved for the future button animation API; not currently consumed by UI code. |

## Theme definition contract

The loader extracts a feature value only when its key is declared in `[capabilities].preferences`. A feature that requires implementation support must also appear in `[capabilities].features`. Missing preferences remain `None`; they do not silently become theme defaults. The extracted `ThemeFeaturePreferences` model is framework-independent and contains no `egui` types.

`set_theme_feature_preferences` stores an immutable preference snapshot in egui context data when a theme/profile is activated. It performs no file access and does not run TOML parsing during rendering. Built-in profile defaults are read once from the bundled TOML files, not duplicated in Rust string branches.

## Restoring defaults

- Main placement, desktop menu bar, and navigation auto-hide use `auto` to release the user choice and resume theme/default resolution.
- Custom-titlebar navigation, dial-up reveal, and OS/DE blur have explicit **Use theme default** actions. These clear only the corresponding override marker; the stored fallback value is retained.
- Resetting a theme preference never resets unrelated settings.
- User choices are stored in the application's INI configuration. Theme files are never modified by settings changes.

## Legacy configuration migration

- Existing `os_background_blur` values without the new override marker are preserved as explicit user overrides. This is conservative because older files cannot distinguish a saved default from a deliberate choice.
- Existing `custom_titlebar_navigation` values without an override marker are likewise preserved as explicit user choices. New/current files persist the marker separately, so a `false` marker remains theme-controlled.
- Stage 6 persisted some profile-derived titlebar values and the default-on dial-up value with their markers set to true. Only files at schema version 15 (the Stage 6 schema) receive the one-time Stage 7 cleanup. Markers are cleared only when the stored value matches the old profile-derived default (titlebar) or default-on dial-up value. Older schema versions are left alone so legitimate pre-Stage-6 user overrides are not reclassified. A value equal to the old default cannot be distinguished from a deliberate choice of the same value; releasing it does not change the current built-in appearance, and allows future theme defaults to apply.
- The dial-up migration for files predating its marker retains the pre-existing migration to the enabled fallback, but leaves the marker false. Current files with an explicit false marker are not migrated or rewritten.
- The old startup migration that promoted a profile-derived titlebar-navigation value to an explicit override has been removed. A one-time schema migration also releases Stage 6's already-persisted profile-derived markers where the value matches the old default. This prevents a theme default from becoming a user setting merely because the application started.

## Implemented resolver API

`src/ui_theme/preferences.rs` provides:

- `resolve_preference` and `ResolvedPreference<T>` for the common precedence order, including a `PreferenceSource` for Settings descriptions.
- `resolve_custom_titlebar_navigation` / `custom_titlebar_navigation_enabled`.
- `resolve_dialup_reveal` / `dialup_reveal_enabled` / `dialup_reveal_supported`.
- `resolve_choice_preference` for string preferences that use `auto` as “release this override”.
- `set_look_preference`, which changes only `look_preference`.

`src/ui_theme/profiles.rs` resolves layout defaults and application constraints. `src/ui_theme/backdrop.rs` resolves the background-blur request and separately applies transparency/platform/fullscreen capability gates.

## Current integration note

The application retains the Look selector for choosing among bundled appearance families. Theme preferences are loaded from the bundled/external TOML definitions and cached as a resolved preference snapshot. Legacy placement names remain accepted only for compatibility; new theme files should use the generic placement values. Ordinary egui rendering must not infer appearance or layout from the theme ID.
