> **Historical implementation record.** This document tracks an earlier, broader external-theme implementation sequence and is retained for architectural history. It is not the active handoff tracker for the current staged geometry/rendering transition. The authoritative current state, completed stages, known limitations, and next actions are recorded in [the current migration progress file](../THEME_MIGRATION_PROGRESS.md).

# JPEG Viewer External Theme Migration

**Current stage:** Stage 12 — full regression and packaging audit  \
**Stage 0 status:** PARTIALLY COMPLETE (Rust checks unavailable)  \
**Stage 1 status:** PARTIALLY COMPLETE (schema and fixture complete; Rust checks unavailable)  \
**Stage 2 status:** PARTIALLY COMPLETE (four theme definitions extracted; runtime migration deferred)  \
**Stage 3 status:** PARTIALLY COMPLETE (loader/cache implementation added; Rust verification unavailable)  \
**Stage 4 status:** PARTIALLY COMPLETE (adapter and selected custom-painter integration added; Rust verification unavailable)  \
**Stage 5 status:** PARTIALLY COMPLETE (shared button component and ordinary-control migration added; Rust verification unavailable)  \
**Stage 6 status:** PARTIALLY COMPLETE (shared menu API and all audited context/desktop dropdowns migrated; Rust verification unavailable)  \
**Stage 7 status:** PARTIALLY COMPLETE (preference precedence and regression coverage added; Rust verification unavailable)  \
**Stage 8 status:** PARTIALLY COMPLETE (Settings integration and safe import/export added; Rust verification unavailable)  \
**Stage 9 status:** PARTIALLY COMPLETE (lazy asset decoding, GPU texture caching, semantic icon overrides, previews, and sidebar textures added; Rust verification unavailable)  \
**Stage 10 status:** PARTIALLY COMPLETE (TOML working-copy editor, shared loader validation, Light/Dark palette preview, and safe directory export added; Rust verification unavailable)  \
**Stage 11 status:** PARTIALLY COMPLETE (opt-in Linux inotify, Windows directory notifications, and macOS kqueue watchers; debounced transactional reload; Rust verification unavailable)  \
**Stage 12 status:** PARTIALLY COMPLETE (release theme staging, package-content verification, and portable updater rollback improvements; native builds and installed runtime verification pending)  \
**Date:** 2026-12-02  \
**Repository:** Supplied `Jpeg-Viewer-main(3).zip` snapshot, version 0.1.13

> Stage 0's source audit and archive were delivered. Rust formatting/build/test checks for Stages 0–10 remain unverified because this environment has no `cargo`, `rustc`, or `rustfmt`. The user explicitly requested that work resume, so subsequent stages proceeded without claiming those checks passed. Stage 1 added the application-owned TOML schema, Stage 2 extracted the four existing profiles, and Stage 3 added the external loader/cache. Stage 4 added the explicit `egui` adapter and connects selected custom-painted consumers to cached paint tokens. Stage 5 adds a reusable `AppButton` component and migrates ordinary action buttons. Stage 6 adds a separate shared menu architecture and migrates all audited context menus and desktop menu-bar dropdowns. Stage 7 separates theme-requested feature defaults from explicit user settings, removes preference mutations from Look selection, and adds conservative settings migrations plus precedence regression tests. Stage 8 connects external theme selection, preview, discovery, import/export, reload, and user theme directory actions to Settings while preserving the existing Save/Discard flow. Stage 9 adds lazy asset decoding, bounded GPU texture caching, semantic icon overrides, preview rendering, and sidebar/panel texture painting. Stage 10 adds an optional TOML working-copy editor that validates through the existing loader, previews available Light/Dark palettes, and exports into a new non-overwriting theme directory. Interactive visual checks and Windows/Linux runtime verification remain outstanding.

## 1. Executive summary

The supplied project already has a substantial `ui_theme` implementation, but it is not an external theme system. It contains four hard-coded Rust appearance profiles — JPEG Viewer/native, COSMIC, GNOME/Adwaita, and Windows 98 — with an automatic desktop-selection mode. Their palettes, widget state visuals, spacing, fonts, and special painting behavior are implemented in Rust and selected through string comparisons. The runtime style is translated directly into `egui` 0.37 types.

The main migration risks are:

1. **Theme selection previously mutated unrelated settings.** Stage 7 removes the Win98 `theme_preference = "light"` write and the per-profile `custom_titlebar_navigation` rewrite. Theme defaults now resolve separately from explicit user overrides; the original behavior and exact locations remain documented in the historical audit below.
2. **Profile selection controls application layout/features.** The active profile influences navigation placement, automatic hiding, desktop menu bar visibility, titlebar integration defaults, dial-up reveal availability, font selection, accent selection, blur policy, control geometry, and multiple workspace/sidebar layouts. Some effects are derived at runtime; others are persisted mutations.
3. **The external theme pipeline is connected to Settings but remains incomplete.** Stages 3–4 add TOML parsing, schema validation, discovery, safe asset resolution, immutable light/dark variant caching, atomic selection APIs, and the explicit `egui` adapter. Stage 8 adds persistent shared or separate Light/Dark theme selection, live preview, import/export/reload, and user theme directory actions. The current `look_preference` field remains a legacy layout/feature profile selector, not an external theme ID.
4. **The asset pipeline now decodes and displays its supported resources.** Stage 9 adds lazy PNG/WebP and SVG decoding, a bounded per-context texture cache, active theme preview rendering, semantic icon overrides with embedded fallbacks, and sidebar/panel texture painting. Only standalone TTF/OTF font files are accepted; schema family-name preferences and global bold-face selection remain future work.
5. **Release packaging still omits themes.** Every inspected release staging/install path is built around the executable and selected branding/desktop assets. No release target stages a `themes/` directory, and `scripts/validate_packaging.py` does not validate theme resources or packaged theme discovery.
6. **The requested centralized sizing baseline is only partially present in this snapshot.** `src/app/constants.rs` contains `BTN_GSIZE` and `ICON_RASTER_SIZE`, but substantial button, menu, popup, sidebar, tab, and window dimensions remain local constants or literals. A complete migration must first reconcile the requirement with the actual source rather than assume all UI sizing has already been centralized.

The safest design is an application-owned, `egui`-independent TOML model plus a cached resolved-theme representation. Rust should continue to own behavior, feature implementations, platform integration, and the adapter that applies a resolved theme to `egui`. A theme file should only describe supported visual properties, capabilities, and non-binding feature preferences.

## 2. Scope and repository baseline

The supplied source is a Rust 2024 desktop application using `eframe = 0.37.0` and `egui = 0.37.0` (`Cargo.toml:15,28`). The version in the supplied manifest is `0.1.13`.

The theme-related source now includes the Stage 3 external loader/cache subsystem:

```text
src/ui_theme/
├── mod.rs
├── backdrop.rs
├── colors.rs
├── controls.rs
├── platform.rs
├── platform_backdrop.rs
├── platform_backdrop/
│   └── wayland_backdrop.rs
├── profiles.rs
├── style.rs
└── external/
    ├── mod.rs
    ├── error.rs
    ├── model.rs
    ├── validation.rs
    ├── assets.rs
    ├── loader.rs
    └── cache.rs
```

The source archive did not contain a `docs/` directory. This audit therefore adds `docs/THEME_MIGRATION.md` as its only project-file change.

### 2.1 Existing theme module responsibilities

| File | Current responsibility | Migration observation |
|---|---|---|
| `src/ui_theme/mod.rs` | Public facade, re-exports, shared vertical tab, labeled slider | Exposes application controls but is still `egui`-dependent. |
| `src/ui_theme/profiles.rs` | String profile resolution, current-profile cache, main toolbar placement, navigation auto-hide, COSMIC frost cache | Central source of profile-dependent behavior; should eventually resolve a theme object and feature preferences instead of returning profile strings. |
| `src/ui_theme/style.rs` | Constructs and applies the global `egui::Style`; palettes, widget states, radii, spacing, text styles | Largest hard-coded visual-data source; should become the `egui` adapter's input rather than the theme definition itself. |
| `src/ui_theme/colors.rs` | Accent cache, main-view background colors, contrast helpers | Mixes user-selected canvas color behavior with visual color utilities; preserve the distinction between theme palette and user canvas/background settings. |
| `src/ui_theme/controls.rs` | `BorderedSlider`, animated `switch`, text-scale helper | Reusable controls with custom geometry and direct profile checks. |
| `src/ui_theme/platform.rs` | Desktop detection, host accent/font lookup, system font loading | Platform services belong in application code, not in external theme data. |
| `src/ui_theme/backdrop.rs` | Main-view/titlebar surfaces, blur preference resolution, Win98 bevel painting | Mixes application preference resolution, visual tokens, and feature implementation. |
| `src/ui_theme/platform_backdrop.rs` | Native Windows/macOS/Wayland backdrop, titlebar-color and window-shape integration | Must remain capability/constraint-aware application code. |
| `src/ui_theme/platform_backdrop/wayland_backdrop.rs` | Wayland compositor blur protocols | Platform capability, not a theme responsibility. |

`mod.rs:1-30` describes the module as cross-platform appearance profiles and re-exports the existing helpers. It does not expose a theme model, schema, loader, or cache.

## 3. Existing appearance profiles and selection flow

### 3.1 Current profiles

`src/ui_theme/profiles.rs:5-13` resolves the saved string:

| Stored `look_preference` | Resolved appearance | Selection behavior |
|---|---|---|
| `native` | JPEG Viewer original design | Explicit profile. |
| `cosmic` | COSMIC-style design | Explicit profile. |
| `gnome` | GNOME / Adwaita-style design | Explicit profile. |
| `win98` | Windows 98 classic design | Explicit profile. |
| `auto` or invalid/default | Platform detector result | Automatic selection; it resolves to COSMIC, GNOME, or native. |

`src/ui_theme/platform.rs:7-33` detects COSMIC first, GNOME second, and otherwise returns native. It reads Linux desktop/session environment variables (`XDG_CURRENT_DESKTOP`, `DESKTOP_SESSION`, `XDG_SESSION_DESKTOP`, `COSMIC_SESSION`, and `COSMIC_DATA_DIR`). Automatic detection does not select Win98.

There are four actual designs. `auto` is a selection policy, not a fifth design. The Win98 design is available only through explicit profile selection.

### 3.2 Startup application call path

The startup sequence is in `src/main.rs:148-215`:

1. Resolve the profile-specific font definitions before entering the event loop.
2. Set fonts on the `egui` context.
3. Initialize native platform backdrop support.
4. Apply saved `theme_preference` as `egui::ThemePreference`.
5. Call `set_look_profile` with the saved profile preference.
6. Apply OS blur and fullscreen-blur settings.
7. Cache the desktop menu-bar preference.
8. Call `apply_polished_style_with_options` with saved accent, UI scale, and text scale.

The effective visual theme therefore depends on multiple settings and host queries, not just `look_preference`.

### 3.3 Runtime profile selection call path

`src/app/settings_menu/look.rs:14-60` renders the Look profile selector. On change it first mutates settings, then calls `set_look_profile`, updates the `egui` light/dark mode, reloads fonts, and rebuilds the global style.

`set_look_profile` in `src/ui_theme/profiles.rs:80-98`:

- resolves and stores the profile string in `egui::Context` temporary data;
- reads/caches the COSMIC frosted-window preference for the current light/dark mode;
- calls the native backdrop layer to synchronize effective blur.

`current_look_profile` reads this cached string (`profiles.rs:28-42`) so downstream UI code can branch without resolving a new `String` on every render. The existing style is not TOML-parsed each frame, but many widgets still read the profile and branch while drawing.

### 3.4 Profile-specific appearance inventory

| Profile | Implementation locations | Current behavior to preserve |
|---|---|---|
| JPEG Viewer/native | `style.rs:423-429`, `platform.rs:159-171`, native/default branches throughout UI | Original surfaces and spacing; default font family; native placement behavior. |
| COSMIC | `style.rs:328-365`, `platform.rs:159-171,198-214,290-355`, `profiles.rs:83-86`, multiple UI consumers | COSMIC surface hierarchy and spacing; Open Sans/Noto Sans Mono preferences; host accent/frost preferences; desktop menu bar and conventional toolbar placement behavior. |
| GNOME/Adwaita | `style.rs:366-422`, `platform.rs:159-195,240-255`, multiple UI consumers | Adwaita-like surfaces/spacing; system accent/font lookup; desktop menu bar and conventional toolbar placement behavior. |
| Win98 | `style.rs:222-327`, `backdrop.rs:140+`, `controls.rs:90-135`, `navigation_ui.rs:10-33`, tabs/titlebar/toolbar/menu/sidebar consumers | Classic gray surfaces, square corners, raised/sunken bevels, conventional menu/toolbar layout, Tahoma/Courier New preference, optional dial-up reveal effect. Must preserve the existing dark variant too. |

Win98 is not intrinsically light-only in the style implementation: `style.rs:227-262` selects different colors according to `visuals.dark_mode`. The current forced-light behavior is caused by the settings mutation described in section 4, not by an inability to represent a dark Win98 palette.

### 3.5 Platform support distinction

- Automatic *appearance* detection currently recognizes COSMIC and GNOME; other desktop environments resolve to native.
- KDE Plasma does not have a dedicated appearance profile in this source.
- Wayland backdrop support is broader than appearance detection: `src/ui_theme/platform_backdrop/wayland_backdrop.rs:1-5,73-138` uses `ext-background-effect-v1` where advertised (including COSMIC and Plasma 6.7+) and falls back to KWin's legacy blur protocol for older Plasma releases.
- Windows and macOS have native backdrop/window-shape integrations in `platform_backdrop.rs`.

Do not infer that KDE is currently a complete theme/profile simply because its Wayland blur protocol is supported.

## 4. Critical preference side effects and other preference ownership

### 4.1 Critical bug: Win98 selection overwrites light/dark mode — FIXED IN STAGE 7

Historical write site: `src/app/settings_menu/look.rs` appearance-profile selection handler. Stage 7 removes this mutation; `effective_theme_preference` now depends only on the independent `theme_preference` setting.

```rust
if selected == "win98" {
    settings.theme_preference = "light".to_owned();
}
```

Consequences:

- Selecting Win98 writes over the separately selected `system`, `light`, or `dark` appearance mode.
- This happens only when the stored selection is explicitly changed to `win98`; `auto` does not resolve to Win98 in the current detector.
- The write is a real settings mutation and will be persisted by the current settings mechanism.
- Switching away from Win98 does not restore the previous appearance mode. The former value has already been lost.
- The Win98 palette code has dark-mode branches, so this mutation is unnecessary for rendering support.

`src/ui_theme/profiles.rs:15-16` contains a misleading/stale comment claiming that selecting Win98 sets Light once and that a later Follow System selection remains system-driven. The actual write is in `look.rs`; `effective_theme_preference` in `profiles.rs:17-25` simply maps the saved `system|light|dark` value and does not itself force Light.

**Required future behavior:** profile/theme selection must never modify the independently selected system/light/dark appearance mode.

### 4.2 Critical bug: every profile selection overwrites titlebar navigation

Exact write site: `src/app/settings_menu/look.rs:41-45`.

```rust
let resolved = crate::ui_theme::resolve_look_profile(&selected);
settings.custom_titlebar_navigation = !matches!(resolved, "win98" | "cosmic" | "gnome");
settings.custom_titlebar_navigation_preference_configured = true;
```

Consequences:

- Every changed profile assigns the profile's default value to the user's `custom_titlebar_navigation` setting.
- The handler sets the configured marker to `true`, so the new value is treated as an explicit user choice afterwards.
- If a user had enabled or disabled integration manually, selecting another profile overwrites that choice.
- Changing profiles repeatedly continues to rewrite the field.

There is a separate one-time settings migration in `src/settings/mod.rs:354-363`. It selects an initial default according to the current profile only when `custom_titlebar_navigation_preference_configured` is false. That is a legacy/default migration, not the same behavior as repeatedly overwriting the user's setting on every profile change.

The actual explicit user control is in `src/app/settings_menu/advanced/window.rs:73-84`; changing it updates both the boolean and the configured marker. The persisted keys are written by `src/settings/save.rs:213-235` and loaded in `src/settings/load.rs:272-286`.

**Required future behavior:** the theme may supply a default for titlebar integration, but an explicit user override must survive all theme changes. A theme switch must not mark an unchosen value as a user override.

### 4.3 Other profile-dependent preferences and feature behavior

The complete write search for profile/theme-related settings found these relevant runtime mutation sites:

| Setting | Mutation site | Finding |
|---|---|---|
| `look_preference` | `settings_menu/look.rs:35-37` | Intended profile selection. |
| `theme_preference` | `settings_menu/look.rs:38-40`; `settings_menu/general.rs:280-284` | Win98 side effect is a bug. The Theme dropdown is the legitimate control for `system|light|dark`. |
| `custom_titlebar_navigation` and configured marker | `settings_menu/look.rs:41-45`; `advanced/window.rs:76-80` | Profile-switch overwrite is a bug. Advanced Window setting is the user control. |
| `main_ui_placement_preference` | `settings_menu/look.rs:140-160` | Separate `auto|native|cosmic|gnome` user preference. The effective placement is still forced to Win98 when that look is active; stored preference is retained. |
| `desktop_menu_bar_preference` | `settings_menu/look.rs:172-195` | Separate `auto|on|off` user preference. Auto mode derives visibility from the active profile. |
| `navigation_ui_auto_hide_preference` | `settings_menu/look.rs:196-225` | Separate `auto|on|off` user preference. Auto mode depends on resolved toolbar placement; fullscreen temporarily forces hiding. |
| `win98_dialup_enabled` | `settings_menu/look.rs:81-92` | User-facing feature toggle, default enabled; feature only acts when Win98 profile is active. Has a separate configured marker and speed setting. Selecting Win98 does not directly rewrite its value. |
| `os_background_blur`, fullscreen blur flag | settings UI and backdrop setters | Explicit settings; effective blur is constrained by profile, host capability/preferences, and fullscreen. Win98 suppresses blur; COSMIC frost setting can suppress it. No direct profile-switch write to these settings was found. |

No other direct mutations of these settings were found in the profile-selection handler. The reset-all flow intentionally restores all settings to defaults and is separate from changing themes.

### 4.4 Indirect behavior changes caused by switching the active profile

These are runtime-derived effects rather than saved preference writes:

- **Toolbar/navigation placement:** `profiles.rs:44-59` forces Win98 placement while Win98 is active. Otherwise `auto` resolves from the active profile; explicit placements remain possible.
- **Auto-hide:** `profiles.rs:61-78` uses the resolved placement for automatic hide behavior. Fullscreen temporarily forces auto-hide without changing the saved preference.
- **Desktop menu bar:** `src/app/ui/desktop_menu_bar.rs:28-45` uses `auto|on|off`; auto enables it for Win98, COSMIC, and GNOME. Fullscreen hides it. Explicit Off/On wins.
- **Titlebar integration and layout:** `src/app/ui/desktop_menu_bar.rs:47-55`, `src/app/ui/overlay/title_bar.rs`, and `src/app/ui/overlay/toolbar.rs` use the profile and saved titlebar setting to choose whether controls/menu content are integrated or placed separately.
- **Dial-up reveal:** `src/app/navigation.rs:87-99` gates the reveal effect on Win98 and `win98_dialup_enabled`. Implementation and runtime state remain application-owned.
- **Font selection:** `src/ui_theme/platform.rs:35-155,158-235` chooses fonts for each look and loads them from system fontconfig or platform font locations. GNOME may use `gsettings`; COSMIC may read its RON configuration. Noto Emoji is embedded with `include_bytes!`.
- **Accent selection:** `src/ui_theme/style.rs:26-110` selects automatic accent defaults based on profile and host desktop accent. Manual accent selection remains a separate setting.
- **Blur/backdrop:** `profiles.rs:80-98`, `backdrop.rs:96-137`, and `platform_backdrop.rs` resolve and apply OS/DE effects. Profile and platform capabilities constrain the user's blur request.
- **Layout and dimensions:** `window_sizing.rs:88-115,208-225`, `settings_menu/viewing.rs:182-185`, `workspace/tabs.rs`, `workspace/masonry.rs`, `ui/central_panel.rs`, `ui/overlay/toolbar.rs`, and other UI files contain profile branches for padding, dimensions, and placement.

The migration must classify each derived behavior as one of: theme appearance token, theme-requested feature preference, explicit user setting/override, or application/platform constraint. Moving profile string branches into TOML without this classification would preserve the coupling rather than remove it.

## 5. Settings and configuration persistence map

### 5.1 Current configuration storage

- `AppSettings` is defined in `src/settings/mod.rs`.
- The settings file is `settings.ini` in `dirs::config_dir()/Jpeg Viewer/`, falling back to the home/current directory if needed (`settings/mod.rs:390-415`).
- Legacy portable settings files next to the executable are copied into the current config directory on first launch when possible (`settings/mod.rs:400-413`).
- The INI schema version in this snapshot is **15** (`settings/mod.rs:6`).
- Loading and validation are in `src/settings/load.rs`; saving is in `src/settings/save.rs`.
- Saving begins from the existing readable INI, preserves unknown keys/sections, writes a non-decreasing schema version, and uses the existing safe-save implementation (`settings/save.rs:8-25` and `settings/mod.rs:434-461`).

### 5.2 Existing appearance-related settings

| Field | Default / accepted values | Ownership today |
|---|---|---|
| `theme_preference` | `system`; `system|light|dark` | Application appearance mode, despite its name. It is not a theme ID. |
| `look_preference` | `auto`; `auto|native|cosmic|gnome|win98` | Appearance profile selection. It is not a file path or stable external theme ID. |
| `main_ui_placement_preference` | `auto`; `auto|native|cosmic|gnome` | User layout preference with profile-derived auto behavior. |
| `desktop_menu_bar_preference` | `auto`; `auto|on|off` | User feature preference/override. |
| `navigation_ui_auto_hide_preference` | `auto`; `auto|on|off` | User feature preference/override. |
| `custom_titlebar_navigation` | `true` | User boolean with `custom_titlebar_navigation_preference_configured` marker. The profile-change handler currently violates this separation. |
| `win98_dialup_enabled` | `true` | User feature toggle with `win98_dialup_preference_configured` marker. |
| `ui_accent_color` | `auto` | User-selected accent; `auto` resolves to profile/desktop color. |
| `ui_scale`, `ui_text_scale` | `1.0`, bounded | Application-wide user size/text-scale settings. |
| `os_background_blur`, `disable_os_background_blur_in_fullscreen` | `true`, `true` | User preferences constrained by platform capability and active look. |
| `main_view_background`, opacity | `dark`, `0.35` | User canvas/background preference, distinct from theme panel surfaces. |

Defaults for key appearance settings are at `src/settings/mod.rs:234-255,281-289`. Load validation for theme/look/menu/navigation/blur settings is at `src/settings/load.rs:671-727`. Save writes titlebar preferences at `src/settings/save.rs:205-235` and theme/look/menu/navigation keys at `save.rs:266-280`.

### 5.3 Save/Cancel and live preview

The existing Settings window has a transactional live-preview model which the new theme controls must reuse:

- Opening Settings snapshots the in-memory `AppSettings` and selected runtime window state (`src/app/settings_menu/mod.rs:803-840`).
- Controls preview changes in memory; `SettingsManager::update` marks changed settings dirty and starts a 750 ms debounce (`src/settings/mod.rs:464-488`).
- The main update loop suppresses automatic persistence while the Settings window is open (`src/app/update.rs:74-83`).
- Save writes dirty settings and closes the Settings window (`src/app/settings_menu/mod.rs:1341-1356`).
- Discard restores the saved settings snapshot and calls `restore_preview_runtime` to restore appearance/runtime state (`settings_menu/mod.rs:970-995,999+`).
- Process teardown also restores an unfinished Settings snapshot before saving (`src/app/update.rs:914-930`).

Theme selection, previews, reload, and theme-default restoration must integrate with this transaction. A theme preview must be reversible on Discard; Save should commit the selected IDs and override state. Editing a theme file itself must be a separate explicit operation and should never be silently committed by Settings Save.

### 5.4 Configuration migration implications

`theme_preference` currently means appearance mode; reusing it for an external theme ID would be a breaking semantic change. Preserve old INI compatibility by introducing separate fields/keys and migrating the old `look_preference` values deterministically to bundled theme IDs. Keep `auto` as a platform-based selection policy only if that behavior remains a deliberate feature.

The titlebar configured marker is the precedent for distinguishing a generated default from a user override. Equivalent per-feature override state or a robust `auto|explicit-value` representation is needed for other settings that currently follow the profile.

## 6. Hard-coded visual data and custom-painted controls

### 6.1 Global style and colors

`src/ui_theme/style.rs` constructs the entire global style in `apply_polished_style_with_options`:

- Light/dark palettes for panel/window/surface/entry/hover/active/selection states.
- Semantic foreground and muted text colors, borders, strokes, and widget states.
- Accent palettes (blue, Win98 blue, purple, orange, rose, green, yellow, red, teal, plus custom hex input).
- Window/popup shadow values and opacity treatment.
- Widget, menu, and window corner radii.
- Profile-specific spacing and control geometry.
- Text style sizes and rendering options.

Important profile layout values in `style.rs`:

| Profile | Item spacing | Button padding | Interact size | Menu margin | Window margin | Widget radius |
|---|---:|---:|---:|---:|---:|---:|
| Win98 | 4 × 4 | 5 × 3 | 22 × 24 | 2 | 4 | 0 |
| COSMIC | 10 × 9 | 13 × 8 | 32 × 34 | 10 | 16 | 10 |
| GNOME | 8 × 6 | 12 × 6 | 30 × 32 | 8 | 12 | 8 |
| Native | 9 × 8 | 12 × 7 | 30 × 32 | 9 | 14 | 10 |

The source is in `style.rs:201-225,222-429` (Win98, COSMIC, GNOME, and native profile branches). Values are `egui` logical points and direct `egui::Style` configuration, not an application-owned external schema.

`src/ui_theme/colors.rs` separately owns main-view background parsing, accent-color cache, contrast/luminance, and accessible foreground calculations. Main-view background is a user setting and should not be absorbed into the theme palette without a defined precedence rule.

### 6.2 Custom-painted or profile-specific control implementations

| Source | Current control/rendering behavior | Migration classification |
|---|---|---|
| `src/ui_theme/controls.rs` | `BorderedSlider` rail/border and `switch`; Win98 flat switch versus spring-driven animated switch for other profiles | Shared control implementations; move their visual tokens to theme resolution while retaining behavior/animation code in Rust. |
| `src/ui_theme/mod.rs:32-112` | Shared custom `vertical_tab` and `labeled_slider` | Useful reusable components, but directly coupled to `egui` and include hard-coded dimensions/colors. |
| `src/ui_theme/backdrop.rs:140+` | Two-pixel Win98 raised/sunken bevel painter | Theme-controlled bevel colors/line style, but paint implementation remains Rust. |
| `src/app/ui/navigation_ui.rs` | Icon, triangle, zoom and button painting; Win98 bevel extension | Reusable navigation-specific button behavior, not a universal button component. |
| `src/app/ui/overlay/title_bar.rs` | Custom titlebar/caption controls, title surfaces and profile-sensitive geometry | Application/window behavior with themeable rendering. |
| `src/app/ui/overlay/toolbar.rs` | Custom toolbar layout, placement, button backgrounds and profile-sensitive width/spacing | Layout/feature orchestration plus themeable visuals. |
| `src/app/ui/overlay/mod.rs` | Overlay and hamburger menu geometry/backgrounds | App-owned interaction and layout; appearance data can be externalized. |
| `src/app/ui/desktop_menu_bar.rs` | Desktop menu bar; local `egui` style cloning and popup adjustments | Distinct menu bar feature, not the same as context-menu entries. |
| `src/app/workspace/tabs.rs` | Custom tab/caption geometry; Win98-specific caption control width and radius | Workspace behavior remains app-owned. |
| `src/app/ui/central_panel.rs` | Central panel/sidebar fill and profile-dependent spacing | Themeable surfaces plus app layout. |
| `src/app/ui/error_ui.rs`, `welcome_ui.rs`, `editing.rs`, `queues/sidebar.rs` | Additional profile-dependent paint/layout branches | Must be included in the visual audit/migration; do not limit it to `ui_theme/`. |

Profile-aware call sites are spread across at least these source files: `src/app/navigation.rs`, `src/app/window_sizing.rs`, `src/app/settings_menu/{look.rs,general.rs,viewing.rs,mod.rs,advanced/reset_all.rs}`, `src/app/ui/{central_panel.rs,desktop_menu_bar.rs,editing.rs,error_ui.rs,hamburger_ui.rs,helpers.rs,navigation_ui.rs,welcome_ui.rs}`, `src/app/ui/overlay/{mod.rs,rename_warning.rs,resize_handles.rs,title_bar.rs,toolbar.rs}`, `src/app/queues/sidebar.rs`, `src/app/workspace/{masonry.rs,tabs.rs}`, `src/ui_theme/{backdrop.rs,controls.rs,platform.rs,profiles.rs,style.rs}`, and `src/main.rs`.

These string-branch locations are not all pure appearance decisions. Each must be reviewed before replacing a profile string with a resolved theme token.

### 6.3 Fonts, icons, and assets

- `src/ui_theme/platform.rs:35-155` embeds Noto Emoji through `include_bytes!` and resolves normal/monospace fonts from the host where available. Linux font discovery can call `fc-match`; GNOME font/accent values can be queried with `gsettings`; COSMIC configuration is read from per-user/system configuration files.
- `src/app/ui/svg_icons.rs` maps UI icons to SVG files and embeds them at compile time with `include_bytes!(concat!(...))`; it uses the existing `resvg` dependency to rasterize SVGs. `ICON_RASTER_SIZE` is sourced from `src/app/constants.rs`.
- App/window branding images are embedded from `assets/icons/icon.png` and `assets/icons/icon.ico` (`src/main.rs`, `src/app/update.rs`).
- `assets/icons/ui/` contains the application's built-in icon collection; those icons are not currently selected from external theme directories.
- There is no current theme-specific asset manifest, external font/icon loader, theme asset cache, import path resolver, or path traversal validator.

External font/icon assets should remain optional. Missing/unavailable assets must fall back safely to app/framework defaults. External paths must be relative to the theme directory and reject traversal/symlink escapes outside the allowed root.

## 7. Button and context-menu migration inventory

### 7.1 Ordinary buttons

A source scan found approximately **266 direct button API matches** (`.button(`, `egui::Button::`, `Button::new`, `Button::image`) across the Rust source. This is a search count, not a count of 266 unique ordinary button widgets; it includes menu items and repeated code paths and must be categorized before migration.

Files with the densest button usage in this snapshot:

| File | Approximate direct button matches |
|---|---:|
| `src/app/ui/desktop_menu_bar.rs` | 61 |
| `src/app/queues/ui/thumbnail_card.rs` | 33 |
| `src/app/workspace/compare.rs` | 29 |
| `src/app/queues/ui/sidebar.rs` | 21 |
| `src/app/workspace/masonry_group.rs` | 20 |
| `src/app/queues/sidebar.rs` | 14 |
| `src/app/ui/editing.rs` | 11 |
| `src/app/ui/navigation_ui.rs` | 10 |
| `src/app/workspace/masonry.rs` | 9 |
| `src/app/ui/debug_window.rs` | 8 |
| `src/app/ui/welcome_ui.rs` | 7 |

Other occurrences include file operations, popout dialogs, titlebar/toolbar, Help, Settings, and updater UI.

Existing helpers/components include:

- `src/app/ui/navigation_ui.rs`: `ProfileToolbarButtonExt::add_profile_button`, which adds an ordinary `egui::Button` and paints the Win98 bevel after interaction. This is profile-specific.
- `src/app/ui/helpers.rs`: `ViewerApp::button_icon` and related icon/button drawing helpers.
- `src/app/ui/masonry_icon.rs`: `masonry_button` and `masonry_toggle_button`.
- `src/app/ui/editing.rs`: `edit_icon_button`.
- `src/app/settings_menu/mod.rs:1378+`: `settings_icon_button`.
- `src/app/workspace/entry_context.rs`: menu-specific item helper.
- `src/app/ui/svg_icons.rs`: shared SVG icon painting.

These are useful partial abstractions, but they do not form one reusable button API with consistent layout/state/accessibility semantics. The future button component should centralize ordinary button styling but should not erase menu-item, toggle, navigation, titlebar, or other specialized semantics.

### 7.2 Context menus and menu bars

There are **10 direct `Response::context_menu` call sites** in this source snapshot:

- `src/app/workspace/entry_context.rs:343` — primary entry context menu.
- `src/app/workspace/compare.rs:535,1011` — compare pane and empty-pane menus.
- `src/app/workspace/masonry_group.rs:424` — masonry tile/group context menu.
- `src/app/ui/welcome_ui.rs:1038` — Welcome/recent-item context menu.
- `src/app/ui/overlay/title_bar.rs:375` — titlebar context menu.
- `src/app/queues/sidebar.rs:576` — queue/sidebar entry context menu.
- `src/app/queues/ui/thumbnail_card.rs:276,448,587` — queue/thumbnail context menus.

`src/app/workspace/entry_context.rs` already defines `EntryContextMenu` and shared menu-item/action helpers. It is the strongest existing foundation for consolidating entry actions, but other surfaces still construct their own menus.

`src/app/ui/desktop_menu_bar.rs` has seven `ui.menu_button` top-level menus (File, Edit, View, Queue, Favorites, Debug, Help). These are a separate desktop menu-bar feature and should not be merged blindly with context-menu entries. `ComboBox`, popup, submenu, and other `egui` menu controls also need their own semantics and keyboard behavior.

A future shared menu architecture must retain: action routing, separators, disabled/selected/toggle entries, submenu structure, keyboard shortcuts/navigation, focus, placement, close behavior, and context-specific item layouts. A shared paint function alone is insufficient.

## 8. Centralized sizing audit — source mismatch to resolve

The prompt requires all application sizing to remain centralized. The supplied source only partially satisfies that requirement:

- `src/app/constants.rs` currently defines `BTN_GSIZE = 25.0`, `ICON_RASTER_SIZE = 30`, and `MAX_TILE_SIZE = 16384`.
- `src/ui_theme/controls.rs::scaled_text_size` applies global zoom and text scale to selected text sizes; `style.rs` sets the global `egui` zoom from `ui_scale` and text styles from `ui_text_scale`.
- `src/app/ui/helpers.rs` computes some button dimensions from `BTN_GSIZE` and text scale.
- Numerous exceptions remain local: `MENU_MAX_WIDTH` in `workspace/entry_context.rs`; `BUTTON_SIZE` in `welcome_ui.rs`; metadata button/popup dimensions in `ui/metainfo.rs`; titlebar/menu offsets and drawer dimensions in overlay modules; tab caption widths in `workspace/tabs.rs`; popout default/min/max sizes and resize hit dimensions; and many inline `vec2`/padding/radius literals.
- `style.rs` directly changes profile-specific `button_padding` and `interact_size`, so the theme currently affects standard widget dimensions as well as color/shape.

**Important conclusion:** do not assume the requested full sizing-token system already exists in this archive. Before button/menu migration is considered complete, inventory remaining dimension literals and consolidate application-wide sizing into the existing `src/app/constants.rs` sizing owner (or the final application-owned sizing module chosen by the user). Theme files should request supported density/shape preferences rather than redefine global sizing constants or duplicate UI-scale multipliers.

Recommended division:

- Central sizing layer owns base button size, widths/multipliers, touch multiplier, icon dimensions, padding/spacing scales, dropdown/menu/desktop-menu sizes, titlebar controls, corner-radius policy, and UI/text-scale application.
- Theme data owns visual roles and supported shape/density choices (e.g. square vs rounded, compact/normal/comfortable) that resolve through the central sizing layer.
- Platform/application constraints cap or override values where necessary.

## 9. Release packaging and updater audit

No packaging file currently refers to a theme directory or validates bundled theme assets. All paths below need an explicit theme-resource addition once external bundled theme files exist.

| Release target | Current staging/install mechanism | Theme omission / required future work |
|---|---|---|
| Windows raw executable | `.github/workflows/release.yml:347-371` copies `jpeg_viewer.exe`; standalone binary also uploaded | A raw executable alone cannot discover external bundled theme files unless distributed with a sibling theme folder or replaced by a self-contained package format. Do not silently keep advertising the raw `.exe` as complete if it requires adjacent resources. |
| Windows portable ZIP | Same workflow stages executable, README, quick-start, LICENSE, VERSION only | Add bundled theme definitions/assets beside the executable and verify extracted layout. |
| Windows setup installer | `packaging/windows/installer.iss:77-81` installs executable, README, quick-start, LICENSE | Add bundled themes under a predictable app-owned install directory. Ensure install/upgrade does not overwrite the user-installed themes directory. |
| Linux portable archive | `.github/workflows/release.yml:492-509` stages executable, docs, icon, desktop entry, install/uninstall scripts, MIME metadata | Include theme tree in archive. `packaging/linux/install-portable.sh:12-22` currently validates/copies only executable/icon/desktop/MIME; it must install bundled themes as well. |
| Debian | `Cargo.toml:101-144` `cargo-deb` assets list installs binary, desktop, MIME, metainfo, icon, copyright/license | Add themes under a stable shared resource path; ensure app discovery works after package install. |
| macOS ZIP/DMG | `.github/workflows/release.yml:614-644` creates `.app`, copies binary/Info.plist/docs/icon, then ZIP/DMG | Add bundled themes to `Contents/Resources` or another defined app-bundle resource location and test lookup inside the bundle. |
| AppImage | `.github/workflows/release.yml:696-725` stages binary, desktop/icon/MIME/license into AppDir | Add themes under AppDir and resolve them relative to the AppImage mount/runtime path. |
| Fedora RPM | `.github/workflows/release.yml:783-808` stages binary, desktop, metainfo, icon, MIME, LICENSE into `rpm-stage` | Add theme directory under a stable shared path and validate RPM contents. |
| Arch Linux | `packaging/arch/PKGBUILD:42-56` installs binary, desktop, icon, metainfo, MIME, LICENSE | Add theme directory and verify `.pkg.tar.zst` contents. |
| Flatpak | `packaging/flatpak/com.jpegviewer.JpegViewer.yml:35-47` installs binary, icon, metadata, desktop, MIME, LICENSE | Add bundled themes under `/app/share/...`; check sandbox visibility/read access and lookup rules. |

### 9.1 Release validation coverage

- `.github/workflows/release.yml` has a validation job (`:309` invokes `python scripts/validate_packaging.py`) and then builds the target packages.
- `scripts/validate_packaging.py:21-154` checks manifest versions, macOS plist, Linux XML/MIME and desktop files, presence of core assets, Windows installer policy/registrations, Rust toolchain, and Flatpak toolchain selection. It has no theme schema validation, no required theme-directory check, and no packaged-theme discovery/content test.
- Some target jobs inspect package contents (e.g. `dpkg-deb --contents`, `rpm -qp --list`), but their filters currently check only the existing executable/desktop/metadata/MIME/license paths. They do not assert theme definitions or assets.
- `scripts/prepare_release.py` prepares release version metadata; it has no theme staging behavior.

A release validation step must inspect the *built artifacts*, not only source files. It should verify expected bundled theme IDs, required assets, installation paths, and the actual resource lookup code for every applicable distribution.

### 9.2 Updater behavior

Updater flows need explicit review because changing packaging alone will not guarantee themes update correctly:

- `src/app/settings_menu/updater/updater_install.rs:136-155` distinguishes Windows setup from portable installs. The portable Windows helper at `:495-511` copies the downloaded update asset to the running executable path; this is an executable replacement path, not a sibling theme-directory update. The installer update relies on the Inno Setup package instead.
- macOS update logic downloads an app ZIP and replaces the `.app` bundle (`updater_install.rs:158-171,529+`); bundled theme files inside the replacement bundle would update together.
- Linux Flatpak, AppImage, Debian, RPM, and Arch update paths invoke the corresponding package updater/install mechanisms (`updater_install.rs:174-234,378-426`). Those packages must contain their bundled themes.
- Linux portable updater extracts the updated tar archive and invokes the included `install.sh` (`updater_install.rs:427-452`); the current install script copies the executable but not a theme tree.

User-installed themes must live outside application-managed package directories so app updates cannot overwrite them. Bundled theme updates must not overwrite arbitrary user-installed files.

## 10. Initial external theme model proposal (Stage 0)

> This section records the Stage 0 design sketch. It has been superseded by the normative v1 schema in `docs/THEME_SCHEMA.md`, completed in Stage 1.

TOML remains the recommended format. `serde` is already a direct dependency, but `Cargo.toml` does not currently declare a direct TOML parser dependency. Do not rely on an incidental transitive dependency; choose and add a direct parser only when implementing the loader.

The external file format should describe JPEG Viewer concepts, not serialize `egui::Style` or expose `egui` types. Proposed conceptual structure (illustrative, not yet a committed schema):

```toml
[theme]
id = "jpeg-viewer"
name = "JPEG Viewer"
author = "JPEG Viewer"
version = "1.0.0"
schema_version = 1
description = "The original JPEG Viewer appearance"
license = "GPL-3.0-only"

[capabilities]
light = true
dark = true
custom_fonts = false
custom_icons = false
custom_titlebar_styling = true
desktop_menu_bar_styling = true
window_transparency = true
button_animation = true

[preferences]
# Optional theme-requested defaults only. These are not persisted user choices.
main_ui_placement = "native"
desktop_menu_bar = "auto"
navigation_auto_hide = "auto"
custom_titlebar_navigation = true

[light.colors]
window = "#F4F4F4"
panel = "#ECECEC"
surface = "#FFFFFF"
surface_hover = "#E7E7E7"
surface_active = "#DCE7E5"
text = "#202020"
text_muted = "#686868"
border = "#C8C8C8"
accent = "#00857B"
selection = "#CFE5E2"
focus = "#007A70"

[light.widgets]
# Application-owned semantic settings, not egui structs.
corner_style = "rounded"
density = "normal"

[light.buttons]
style = "standard"

[light.context_menu]
style = "standard"

[light.fonts]
# Optional relative asset paths.

[light.icons]
# Optional semantic icon overrides.

[dark.colors]
# Dark palette, if this theme supports dark mode.
```

The final schema must be tested against all four existing designs before it is accepted. The Win98 schema must express square geometry, bevel/button appearance, classic palette, fonts, and supported dial-up feature preference without a Rust `if profile == "win98"` branch in the style adapter.

### 10.1 Required model concepts

- Stable theme ID, display name, author, version, schema version, description, license/attribution.
- Optional light and dark variants. A theme may be light-only, dark-only, or dual-variant.
- Semantic color roles with documented defaults and validation.
- Panel/window/widget surfaces and widget states (inactive, hover, pressed, selected, disabled, focus).
- Button appearance and menu/context-menu appearance, while retaining separate runtime components.
- Border/stroke/shadow and corner *style*.
- Font family/optional font assets and semantic text styles.
- Semantic icon mappings and optional SVG/raster assets.
- Optional visual effects and feature capabilities.
- Optional theme-requested preferences for features implemented by the application.

### 10.2 Appearance-mode and theme-selection model

Keep these concepts separate:

- `appearance_mode = system|light|dark` controls which appearance variant is active.
- `light_theme_id` selects the theme used for light appearance.
- `dark_theme_id` selects the theme used for dark appearance.
- When the user chooses the same theme ID in both selectors, one theme is used for both modes. Different IDs support separate light/dark themes.
- A single-file theme can contain both variants, or only one variant.
- If the requested theme does not provide the requested variant, do **not** invert colors. Apply a documented safe fallback (or show a validation error before committing); keep the prior active theme if resolution fails.

The existing `theme_preference` field/key currently stores appearance mode, not theme identity. Preserve its meaning or migrate it additively; do not overload it.

### 10.3 Capability, preference, override, and constraint split

| Layer | Meaning | Example |
|---|---|---|
| Capability | Theme declaration of which supported visual/feature preferences it can describe | Has light and dark variants; provides custom fonts/icons; supports a custom titlebar appearance. |
| Theme preference | Non-binding default request | Prefer a separate desktop menu bar or a conventional toolbar placement. |
| User override | Explicit saved user choice that survives theme changes | User chose to integrate navigation into the custom titlebar. |
| Application/platform constraint | Non-negotiable runtime support/limits | Wayland compositor lacks blur protocol; app is fullscreen; requested feature is unavailable on the current platform. |

Recommended precedence: mandatory application/platform constraint → explicit user override → theme preference → safe application default.

Theme definitions must not contain executable scripts, arbitrary commands, or application logic. A theme cannot introduce application functionality; it can only request a feature that JPEG Viewer already implements and has declared as supported.

### 10.4 Asset and storage model

Proposed directory shape:

```text
themes/
├── jpeg-viewer/
│   ├── theme.toml
│   └── assets/
├── win98/
│   ├── theme.toml
│   └── assets/
├── cosmic/
│   ├── theme.toml
│   └── assets/
└── gnome/
    ├── theme.toml
    └── assets/
```

Bundled themes should be installed in a predictable application-owned resource directory. User-installed themes should be stored separately in the user's configuration/data directory. Arbitrary external theme files may be selected by path; importing should copy the theme folder and its relative assets into the user theme directory. A portable-install user-theme location must not be overwritten by application updates.

Asset paths must be relative to the theme root, normalized, validated against traversal and symlink escapes, and restricted to supported resource types. Cache decoded assets and keep missing/invalid assets on safe fallbacks.

## 11. Proposed module boundary and staged implementation architecture

Adapt names to the existing repository. The desired responsibility split is:

```text
src/ui_theme/
├── mod.rs                 # facade and active-theme API
├── model.rs               # egui-independent resolved theme model
├── schema.rs              # TOML deserialization types
├── validation.rs          # schema/value/capability validation
├── loader.rs              # file discovery and parse orchestration
├── assets.rs              # safe relative path resolution and asset loading
├── resolver.rs            # defaults, light/dark selection, preference resolution
├── cache.rs               # loaded theme and asset cache
├── preferences.rs         # capability / preference / user override resolution
├── adapter.rs             # application model -> egui styles/paint tokens
├── controls.rs             # keep specialized widget implementations
└── platform/               # existing OS/DE integrations, kept app-owned
```

Do not create all modules merely to match this sketch. Keep parsing, validation, resolution, preferences, asset loading, cache, and `egui` adapter distinct even if some remain in fewer files.

The runtime should resolve and validate a theme only on startup, selection, import, explicit reload, or other deliberate theme-management action. Resolve both available variants once. Apply a complete resolved theme atomically. If a load/reload fails, keep the previously active theme. No TOML parsing, repeated asset file reads, or full style reconstruction in the frame loop.

The external model must not depend on `egui`; only the final adapter and custom widget painting layer should know about `egui`.

## 12. Staged migration plan and dependencies

The table below records the migration sequence established during Stage 0. Current completion status and the latest next action are recorded in Sections 16–17.

| Stage | Objective | Key dependency / risk |
|---|---|---|
| 1 — Schema | **COMPLETE:** see `docs/THEME_SCHEMA.md` and `docs/theme-schema/example-dual-mode.toml`. | Validated conceptually against native, COSMIC, GNOME, and Win98. |
| 2 — Theme extraction | Extract native/JPEG Viewer, Win98, COSMIC, and GNOME values into bundled theme files | Do not remove the Rust fallback until every required visual property is represented. |
| 3 — Loader/cache | Theme discovery, parse, validation, defaults, asset paths, variant resolution, cache, atomic switching | Handle arbitrary paths safely; avoid per-frame I/O; preserve previous theme on error. |
| 4 — egui adapter | Apply resolved tokens to `egui::Style` and custom painters | Large call-site surface; preserve exact appearance and platform behavior. |
| 5 — Buttons | Complete sizing ownership audit and migrate ordinary buttons to a unified reusable API | Current source lacks the complete central sizing system described in the requirements; many direct button sites exist. Keep specialized widgets/menu semantics. |
| 6 — Context menus | Consolidate menu construction and styling while retaining menu semantics | Ten direct context-menu call sites plus desktop menu bar and nested controls. |
| 7 — Preferences | Implement capability/preference/override/constraint precedence; fix Win98 light-mode and titlebar override bugs | Must preserve old INI values; test every theme switch and Cancel path. |
| 8 — Settings UI | Theme IDs, light/dark selectors, browse, preview, reload, import/export, restore defaults, open theme folder | Must integrate with current transactional Save/Discard model. |
| 9 — Assets/management | User/bundled theme discovery, import/export, asset caching and safe path handling | Cross-platform resource paths and update survival. |
| 10 — Optional editor | Consider an editor only after external themes are stable | Not a prerequisite for hand-editing TOML. |
| 11 — Optional reload watching | Consider opt-in active-file reload | Avoid continuous file polling and preserve active theme on failure. |
| 12 — Regression/packaging | Full UI/platform tests and real release-artifact content/discovery checks | Windows/Linux/macOS packages and updater variants all need coverage. |

## 13. Behavior-preservation checklist

The implementation must preserve:

- All four existing designs and the current automatic COSMIC/GNOME/native resolution rules unless intentionally redesigned.
- Current light, dark, and Follow System behavior, including a dark Win98 appearance.
- Profile-specific colors, semantic widget states, radii, borders, shadows, text, spacing/density, and panel hierarchy.
- Existing host font/accent integration and safe font fallbacks.
- Win98 bevel drawing and square control presentation.
- COSMIC and GNOME desktop menu-bar behavior and explicit On/Off preferences.
- Main toolbar/navigation placement and the saved explicit placement override.
- Custom titlebar visibility, navigation integration, titlebar color modes, and workspace-tab placement.
- Navigation auto-hide settings and fullscreen behavior.
- Win98 dial-up feature setting, speed, reveal timing, and user opt-out.
- OS/DE backdrop blur and fullscreen suppression on supported platforms, with existing fallback behavior where unsupported.
- Existing Settings Save/Discard preview semantics and INI compatibility.
- Existing application layout, interactions, shortcuts, and specialized widget semantics.
- Central application sizing and text scaling, without theme-specific global multipliers.
- User-installed themes across application upgrades; no writes to bundled theme definitions from settings.
- The existing UI icon and branding fallback if a theme omits an asset.

## 14. Regression test plan

### 14.1 Theme model and loader

- Parse valid themes and reject malformed TOML with a user-readable error.
- Validate required metadata, stable ID, schema version, enum values, color syntax, numeric bounds, and asset declarations.
- Resolve omitted values using documented safe defaults.
- Reject unknown or unsupported capability declarations safely.
- Validate light-only, dark-only, and dual-variant themes.
- Verify selecting a light-only theme for dark mode does not auto-invert colors; use the documented fallback/error path.
- Resolve relative assets; reject `..`, absolute path escapes, symlink escapes, invalid file types, and missing resources.
- Verify missing font/icon/texture assets use safe application defaults.
- Confirm assets are decoded once/cached and no theme file/asset access occurs during ordinary frame rendering.
- Test explicit reload and import/export, including failed reload retaining the active theme.

### 14.2 Preference and override regression

- Change from each profile/theme to every other profile/theme while `appearance_mode` is `system`, `light`, and `dark`; mode must not change.
- Select Win98 while dark and while Follow System is selected; mode setting must remain unchanged and dark palette must be selectable.
- Set titlebar navigation both On and Off, switch themes repeatedly, and confirm the explicit choice survives.
- Test unconfigured/legacy titlebar preference migration once without repeatedly rewriting configured choices.
- Test auto and explicit values for toolbar placement, desktop menu bar, and navigation auto-hide.
- Test fullscreen constraints without changing the saved preference.
- Test Win98 dial-up enabled/disabled setting across theme changes; preserve configured value and connection speed.
- Test user accent choice vs automatic accent resolution.
- Test OS blur user preference against Win98 suppression, COSMIC host frost setting, unsupported compositor/OS, and fullscreen suppression.
- Verify theme-default restoration affects only theme-following fields and never unrelated settings.

### 14.3 Settings UI

- Select a theme and preview it; Save commits IDs/settings.
- Select a theme and preview it; Discard restores the previously active theme, fonts, colors, layout, and override values.
- Close Settings with the native window close control and verify the same discard prompt/rollback behavior.
- Reload invalid theme while another theme is active; old theme remains usable.
- Import/export with duplicate IDs, duplicate names, missing assets, and existing-file overwrite confirmation.
- Ensure editing settings does not modify bundled/user theme TOML files.

### 14.4 UI controls and platform

- Verify ordinary buttons in all states (enabled, disabled, hover, pressed, focused, selected/toggle) across all themes.
- Verify keyboard navigation, shortcuts, focus, accessibility semantics, menu traversal, separators, disabled items, selected/toggle entries, submenus, placement, and close behavior.
- Test tabs, toolbar, desktop menu, hamburger, sidebars, sliders, switches, dialogs, titlebar, overlays, error UI, Welcome, Masonry, Compare, Queue, and popouts.
- Verify global UI scale/text scale/touch sizing and density do not double-scale.
- Test Windows, Linux X11, Wayland with COSMIC/GNOME/KDE Plasma where available, and macOS where supported. Verify unsupported platform effects degrade safely.

### 14.5 Packaging and updater

- Inspect each actual produced artifact (Windows portable ZIP/setup, Linux portable archive, Debian, macOS ZIP/DMG, AppImage, RPM, Arch, Flatpak).
- Assert all four bundled theme definitions and referenced required assets are present.
- Extract/install each artifact in a clean environment and verify the application locates bundled themes without repository-root paths.
- Verify the user theme directory is separate from the bundled path and survives upgrade/uninstall policy as intended.
- Test Windows portable updater theme updates, setup installer upgrades, macOS app replacement, Linux portable install/update script, AppImage replacement, and native package/Flatpak updates.
- Fail CI if any required theme file, asset, or resource directory is absent from the staged package or the installed layout.

## 15. Audit findings: completed vs remaining

### Completed in Stage 0 audit

- Identified the existing `ui_theme` module and all four selectable appearance profiles.
- Traced profile resolution and startup/runtime application flow.
- Verified both known preference mutations at their exact source locations.
- Searched all direct writes to the related profile, appearance, titlebar, placement, desktop menu, navigation auto-hide, and Win98 dial-up settings.
- Traced indirect profile-dependent layout, font, accent, backdrop, navigation, and feature consumers.
- Identified the INI persistence, defaults, migration marker, and Settings Save/Discard behavior.
- Inventoried hard-coded styles, custom controls, SVG/font assets, button helpers, and direct context-menu construction sites.
- Audited all release target staging/install paths and updater branches for missing theme files.
- Proposed the theme model, module boundaries, staged plan, behavior checklist, and test plan.
- Added this audit/progress document.

### Work in progress / not verified

- No implementation work has started, by design.
- At the time of the Stage 0 audit, no TOML schema or external theme file existed. Stage 1 defined the schema in `docs/THEME_SCHEMA.md`; Stage 2 has since created four bundled definitions under `themes/`. They are not loaded by the application yet.
- No packaging changes have been made.
- `cargo fmt --all -- --check` was attempted but could not start because `cargo` is not installed in the execution environment. Therefore `cargo check` and Rust unit tests could not be run either.
- Windows and macOS compilation/package builds were not run in this Linux environment.
- The source review is static; no manual interactive UI testing was possible.

### Files changed

| Change | File | Purpose |
|---|---|---|
| Added | `docs/THEME_MIGRATION.md` | Stage 0 audit, architecture findings, proposed schema, migration plan, test plan, and progress record. |

No implementation source, Cargo manifest/lock, settings, assets, release workflows, or packaging scripts were modified. No files were deleted.

### Verification actually performed

| Command/action | Result |
|---|---|
| Repository archive extraction and source inspection | Completed. |
| `cargo fmt --all -- --check` | Not run successfully: shell reported `cargo: command not found`. |
| `cargo check --locked` | Not run; Cargo is unavailable. |
| Rust unit/integration tests | Not run; Cargo is unavailable. |
| `python scripts/validate_packaging.py` | Passed: `Package metadata validated for JPEG Viewer 0.1.13`. This confirms existing metadata only; it does not prove theme packaging. |
| `python -m unittest discover -s scripts/tests -v` | Passed: 5 release-helper tests. These are version/metadata helper tests, not theme tests. |
| Windows/macOS builds and package inspection | Not run; this environment is Linux and lacks the target build tooling. |
| Actual release artifact theme-content validation | Not run at Stage 0; external theme definitions and packaging support were not yet present. Four definitions now exist, but packaging integration and artifact inspection remain deferred to Stage 12. |

## 16. Stage 0 status and outstanding verification

The Stage 0 source audit and archive were delivered. Stage 0 remains **PARTIALLY COMPLETE** because `cargo fmt --all -- --check`, `cargo check --locked`, and Rust unit tests could not be executed: neither `cargo` nor `rustc` is installed in this execution environment. This limitation has not been reclassified as a pass. Packaging metadata validation and five Python release-helper tests were rerun and passed while resuming this work.

The user explicitly instructed the assistant to resume. Stage 1 therefore proceeded, while the Stage 0 toolchain limitation remains documented. No Rust source or application behavior was modified to work around the missing toolchain.

## 17. Stage 1 — schema design

**Status: PARTIALLY COMPLETE.** The schema design and dual-variant fixture are complete and passed Python/TOML structural validation. The generic Rust verification gate could not be completed because `cargo` and `rustc` are unavailable; no Rust source was changed in this schema-only stage.

### Completed

- Defined required metadata, stable IDs, schema versioning, and top-level structure.
- Defined light-only, dark-only, and dual-variant representation without color inversion or cross-variant inheritance.
- Defined semantic color roles, widget states, window/panel surfaces, custom titlebar and desktop menu bar, toolbar and workspace tabs, classic bevels, buttons, context menus, geometry tokens, shadows, font/icon/texture assets, and optional effects.
- Defined capabilities separately from non-binding feature preferences, with application/platform constraints and explicit user overrides taking precedence.
- Explicitly prohibited themes from setting appearance mode or raw global UI dimensions.
- Defined asset path safety, validation, missing-value defaults, unsupported variant behavior, and atomic-loader expectations for Stage 3.
- Validated the format against the four existing designs and selected stable initial IDs: `jpeg-viewer`, `cosmic`, `gnome`, and `win98`.
- Confirmed that Win98 is represented by both light and dark variants and a classic/square/beveled visual vocabulary; its dark mode is not suppressed by the schema.

### Work in progress / deferred

- No Rust schema structs, parser, loader, cache, theme files under the runtime `themes/` directory, Settings integration, or `egui` adapter were added. Those belong to later stages.
- The v1 schema has one complete dual-variant example fixture; profile-specific values are extracted from Rust in Stage 2.
- Stage 0 Rust formatting/build/test verification remains outstanding due to the unavailable toolchain.
- The current source's incomplete centralized sizing system remains a known prerequisite for exact density mapping. Raw dimensions were intentionally excluded from TOML.

### Files changed across the migration so far

| Change | File | Purpose |
|---|---|---|
| Added in Stage 0; updated in Stage 1 | `docs/THEME_MIGRATION.md` | Repository audit, findings, ownership map, migration plan, and current stage/progress record. |
| Added in Stage 1 | `docs/THEME_SCHEMA.md` | Normative v1 external TOML theme schema and compatibility rules. |
| Added in Stage 1 | `docs/theme-schema/example-dual-mode.toml` | Parseable dual-variant example covering capabilities, preferences, palette, titlebar/menu bar, toolbar/tabs, bevels, controls, typography, shadows, and effects. |

No existing Rust source, Cargo manifest/lock, settings, assets, workflows, or packaging scripts were modified. No files were deleted.

### Stage 1 verification

| Command/action | Result |
|---|---|
| Python `tomllib` parse of example fixture | Passed. |
| Required metadata and dual variant structural assertions | Passed. |
| Required theme color roles and known enum values | Passed. |
| Capability/preference key consistency | Passed. |
| Asset path safety rules and fixture consistency | Passed; the fixture uses no external asset paths, while relative-path rules and allowed asset classes are defined in the schema. |
| `python3 scripts/validate_packaging.py` | Passed: package metadata validated for 0.1.13. |
| `python3 -m unittest discover -s scripts/tests -v` | Passed: 5 tests. |
| Original-vs-output project comparison | Passed: all 292 original project files unchanged; two new Stage 1 schema/fixture files added and the Stage 0 progress document updated. |
| `cargo fmt --all -- --check` | Attempted; exit 127: `cargo: command not found`. |
| `cargo check --locked` | Attempted; exit 127: `cargo: command not found`. |
| `cargo test --locked` | Attempted; exit 127: `cargo: command not found`. |
| Windows/Linux/macOS builds and interactive UI tests | Not run. |

### Remaining work and next stage at Stage 1 delivery

At the time Stage 1 was delivered, Stage 0 and Stage 1 Rust verification limitations remained open because the execution environment had no Rust toolchain. The Stage 1 schema design and fixture were complete, but the stage remained partially complete under the repository verification requirements. Stage 2 was the next objective at that point: extract all four existing appearance profiles into bundled TOML files and compare represented values against the Rust implementation.

**Exact next action at Stage 1 delivery:** finish the four-profile extraction and validate the TOML files. This is the work now recorded in Section 18; Stage 2 remains partially complete until the remaining profile-specific appearance branches have been inventoried and either represented as theme data or explicitly classified as application behavior/layout.


## 18. Stage 2 — extract existing appearance profiles

**Status: PARTIALLY COMPLETE.** Four light/dark TOML definitions now exist and parse successfully. The schema was refined where source inspection identified missing visual surfaces. The runtime still uses the original Rust profile branches; no application code has been switched to external themes.

### Completed

- Added `themes/jpeg-viewer/theme.toml` for the existing `native` profile, using stable external ID `jpeg-viewer`.
- Added `themes/cosmic/theme.toml`, `themes/gnome/theme.toml`, and `themes/win98/theme.toml`.
- Each bundled theme currently defines both light and dark variants. Win98's existing dark appearance is represented; its old Light-mode preference side effect has not been changed in this extraction-only stage.
- Extracted the profile palettes, surface hierarchy, widget/control styles, titlebar and desktop menu appearance, toolbar/tab styling, window and popup shadows, classic bevel palette, profile font hints, opacity values, and non-binding feature preferences where they are source-backed.
- Added explicit schema representation for details discovered during extraction: `code_background`, `caption_close_hover`, compact toolbar opacity, `caption_button_style`, the Win98 system-titlebar fallback color, and the custom slider-rail outline color.
- Extended the schema for Masonry dock styling and sidebar background source. The resize-frame color branch was audited but intentionally not exposed: `FRAME_STROKE_ALPHA = 0` makes the supplied color fully transparent and therefore not a visible theme property.
- Kept accent-dependent hover/selection/pressed colors as application-resolved formulas instead of freezing a default user or host accent into the theme files.
- Added `scripts/validate_themes.py`, a standard-library validator for the four bundled TOML definitions, their IDs, required metadata/palette values, recognized component tables/enums, colors, capabilities/preferences, and effect/shadow values.
- Added `docs/THEME_EXTRACTION.md` with the source-to-file map, extracted/runtime-owned distinction, schema refinements, and known gaps. The tab-corner mapping is source-derived: native 7 px → `subtle`, COSMIC/GNOME 9 px → `rounded`, and Win98 0 px → `square`; the semantic tokens intentionally leave physical radii application-owned.

### Work in progress / deliberately not changed

- **No runtime loading yet.** The application still resolves the `native`, `cosmic`, `gnome`, and `win98` strings in Rust. Stage 3 will provide file discovery, TOML parsing, validation, defaults, caching, and atomic resolution; Stage 4 will connect the resolved model to `egui`.
- **The static profile-branch inventory is now documented.** Remaining branches in window sizing, toolbar content margins/placement, navigation/overlay geometry, and custom UI consumers have been classified as theme tokens already represented, application/platform policy, layout/sizing, feature gates, interaction/painting algorithms, settings logic, or diagnostics. They should not be converted into raw theme dimensions or executable theme behavior.
- Theme font-family values are hints only. Host fontconfig/desktop resolution and platform-specific Windows/macOS loading remain application services.
- No theme assets are currently required by the four extracted designs. The built-in Noto Emoji font remains an application asset.
- No release packaging or updater changes have been made. The themes are present in the repository but are not yet staged or installed by release workflows.
- The known Win98 Light-mode mutation and titlebar-navigation preference mutation remain unfixed; their correction and override-precedence implementation belong to Stage 7.
- Rust formatting, compilation, tests, and interactive visual comparisons remain unverified because this environment has no `cargo` or `rustc`.

### Files changed in Stage 2

| Change | File | Purpose |
|---|---|---|
| Added | `themes/jpeg-viewer/theme.toml` | External dual-variant definition for the native profile. |
| Added | `themes/cosmic/theme.toml` | External dual-variant definition for COSMIC. |
| Added | `themes/gnome/theme.toml` | External dual-variant definition for GNOME/Adwaita. |
| Added | `themes/win98/theme.toml` | External dual-variant definition for Win98, including its dark palette and bevels. |
| Added | `scripts/validate_themes.py` | TOML structure and profile inventory validator. |
| Added | `docs/THEME_EXTRACTION.md` | Extraction map, ownership notes, corrections, and limitations. |
| Modified | `docs/THEME_SCHEMA.md` | Added source-discovered semantic roles/tables and clarified their ownership. |
| Modified | `docs/theme-schema/example-dual-mode.toml` | Updated the v1 fixture for the refined schema. |
| Modified | `docs/THEME_MIGRATION.md` | Updated current status and added this Stage 2 report. |

No existing Rust source, Cargo manifest/lock, INI settings, assets, release workflows, or packaging scripts were modified. No original project files were deleted.

### Stage 2 verification

| Command/action | Result |
|---|---|
| `python3 scripts/validate_themes.py` | Passed: all four expected theme IDs validated. |
| Python `tomllib` parse of four bundled themes and dual-variant fixture | Passed after the Stage 2 schema refinements. |
| Additional extraction assertions | Passed: dual light/dark variants, titlebar caption-button styles, slider-rail colors, effect ranges, Win98 system-titlebar fallback, and source-derived tab-corner tokens. |
| `python3 -m py_compile scripts/validate_themes.py` | Passed. |
| `python3 -m unittest discover -s scripts/tests -v` | Passed: 5 existing release-helper tests. |
| `python3 scripts/validate_packaging.py` | Passed: package metadata validated for JPEG Viewer 0.1.13. This does not test theme packaging. |
| Source-to-file static review | Passed: repository-wide profile consumers were reviewed and classified in the residual branch inventory in `docs/THEME_EXTRACTION.md`. |
| Original-source archive comparison | Passed: all 292 original project files are byte-for-byte unchanged; no original files are missing or modified; 9 migration files were added. |
| `cargo fmt --all -- --check` | Not run: `cargo` is unavailable (`command -v cargo` returned no executable). |
| `cargo check --locked` / `cargo test --locked` | Not run: Rust toolchain unavailable. |
| Windows/Linux runtime builds and interactive screenshot comparisons | Not run. TOML is not yet consumed by the application. |
| Release artifact theme-content validation | Deferred: no packaging changes were made in Stage 2. |

### Remaining work

- Run `cargo fmt --all -- --check`, `cargo check --locked`, and the Rust tests in an environment with the repository's Rust toolchain installed.
- Perform interactive light/dark visual comparison for all four extracted profiles on supported Windows/Linux desktop environments. The current environment cannot perform this because it has no `cargo`/`rustc` toolchain or desktop session.
- Keep release packaging and updater integration for the dedicated packaging stage; this Stage 2 ZIP is a source archive and does not guarantee installed release packages contain themes.
- The current Rust appearance branches remain authoritative until Stage 3 creates the loader/cache and Stage 4 connects the adapter. Do not remove the Rust source palettes during Stage 2.

### Next stage

**Stage 3 — implement the theme loader and cache** is the planned next implementation stage. Do not begin it until this Stage 2 report and ZIP have been delivered, and the outstanding Rust/visual verification has been addressed. Stage 3 must add discovery, TOML parsing, schema validation, deterministic defaults, light/dark variant resolution, safe asset-path validation, cached resolved representations, and atomic switching. It must not yet migrate the entire UI or remove the current Rust appearance adapter.


## 19. Stage 3 — theme loader and cache

**Status: PARTIALLY COMPLETE.** An `egui`-independent Rust loader/cache subsystem has been added. It parses and validates TOML v1, resolves safe asset paths, caches asset bytes and immutable light/dark variants, discovers file themes and embedded bundled themes, and provides prepare/commit APIs for atomic selection. The subsystem is not yet connected to application startup, Settings, or the `egui` adapter.

### Completed

- Added a direct `toml = 0.8.23` dependency. The supplied lockfile already contained this exact version as a transitive dependency, so no new package version was required.
- Added `src/ui_theme/external/` with separate error, application-owned model, validation, asset resolution, file loading, discovery, and cache modules.
- Enforced theme size limit, schema version, stable ID, semantic version, required palette roles, known keys/enums, finite numeric ranges, capability declarations, and preference/capability consistency.
- Kept unknown extension data as inert TOML values. Unknown capability names and unsupported semantic icons produce diagnostics and are ignored.
- Added support for light-only, dark-only, and dual-mode themes without generating/inverting missing variants.
- Implemented search roots for user-local themes, user configuration themes, portable executable-adjacent themes, conventional Linux package data, project/development themes, and current-directory themes.
- Added a built-in fallback using `include_str!` references to the same four TOML theme files. This is a fallback for omitted package directories, not a parallel Rust palette.
- Added canonical path containment checks, symlink escape rejection, supported file extensions/signatures, size bounds enforced during reads, raster dimension limits, SVG active-content checks, and cached asset byte buffers.
- Kept capability checks independent: opacity values require `window_transparency`; button-animation values require `button_animations`. Added regression tests for both paths and for bounded asset reads.
- Added `ThemeRegistry::prepare_selection` and `activate` so both light and dark variants are resolved before one in-memory swap. Failed preparation leaves the previous active selection unchanged.
- Added `set_active_mode` to switch between cached variants without re-reading files, and `reload_file` to prepare a replacement before updating an existing theme/active selection.
- Added Rust unit tests for parsing/validation, unsupported schema versions, light-only behavior, path traversal, active SVG content, embedded discovery, cached mode switching, and failed-selection atomicity.
- Added `docs/THEME_LOADER.md` with module responsibilities, search precedence, asset rules, API usage, and limitations.

### Work in progress / deliberately not changed

- The registry is not constructed by `ViewerApp`; current Rust profile selection remains authoritative.
- No Settings page or persistence keys have been added. Light/dark theme IDs and user override migration remain later work.
- No `egui` adapter or custom painter migration has been started. This is Stage 4.
- No packaging scripts or release workflows have been modified. Theme directory packaging/discovery validation remains a later release-integration stage.
- The embedded fallback currently supports the four shipped TOML files because they contain no external asset references. User themes and future bundled themes with assets must be discovered from their on-disk theme directories.
- Raster/font assets receive bounded signature/header checks and are cached as bytes; full image/font decoding and SVG rasterization are left to the adapter. Decode failure handling must preserve the previous active style.
- The implementation has not been compiled or run because this environment has no Rust toolchain. Stage 3 is therefore explicitly partial.

### Files changed in Stage 3

| Change | File | Purpose |
|---|---|---|
| Modified | `Cargo.toml` | Added direct TOML parser dependency `toml = 0.8.23`. |
| Modified | `Cargo.lock` | Added the already-locked TOML version to the root package dependencies. |
| Modified | `src/ui_theme/mod.rs` | Registered the new internal external-theme subsystem. |
| Added | `src/ui_theme/external/mod.rs` | Exposes loader/cache API within the crate. |
| Added | `src/ui_theme/external/error.rs` | Contextual theme errors. |
| Added | `src/ui_theme/external/model.rs` | Theme metadata, capabilities, variants and resolved representation. |
| Added | `src/ui_theme/external/validation.rs` | Strict v1 schema validation and diagnostics. |
| Added | `src/ui_theme/external/assets.rs` | Safe asset path resolution, bounded reads, type checks and cached byte data. |
| Added | `src/ui_theme/external/loader.rs` | Event-driven TOML parsing, bounded theme-file reads and candidate creation. |
| Added | `src/ui_theme/external/cache.rs` | Discovery, registry, theme pairing, atomic activation and reload. |
| Added | `docs/THEME_LOADER.md` | Loader architecture, security model, API and limitations. |
| Modified | `docs/THEME_MIGRATION.md` | Current stage and Stage 3 progress report. |

No existing Rust appearance profile, settings behavior, theme TOML, asset, release workflow, packaging target, or updater behavior has been removed or changed. The previous profile side effects remain deferred to Stage 7.

### Stage 3 verification

| Command/action | Result |
|---|---|
| `python3 scripts/validate_themes.py` | Passed: all four TOML themes validate. |
| `python3 scripts/validate_packaging.py` | Passed: package metadata validated for 0.1.13. Does not verify theme packaging. |
| `python3 scripts/tests/test_prepare_release.py` | Passed: 5 tests. |
| Python TOML parse of `Cargo.toml` and `Cargo.lock` | Passed: both manifests parse; root package explicitly depends on the already locked `toml 0.8.23`. |
| Rust loader/cache unit tests | 22 tests added, not run: `cargo` unavailable. |
| `cargo fmt --all -- --check` | Not run: `cargo` unavailable. |
| `cargo check --locked` | Not run: `cargo` unavailable. |
| Windows/Linux builds | Not run. |
| Active UI theme comparisons | Not run; the subsystem is not connected to the UI. |

### Remaining work

- Run `cargo fmt --all -- --check`, `cargo check --locked`, and `cargo test --locked` in an environment with the repository's Rust toolchain; 22 focused Rust unit tests have been added but not executed here.
- Review any compiler feedback before integrating the model into the UI.
- Connect the resolved model to the `egui` styling and painting layer in Stage 4, while preserving current profile output.
- Add actual decode tests for every supported asset kind before treating the asset pipeline as production-complete.

### Next stage

**Stage 4 — implement the `egui` adapter.** Convert the resolved application-owned theme representation into framework styling and custom-paint inputs. Start by mapping the existing base style/palette, widget states, window/panel styles, text styles and custom-painted surfaces. Preserve the current Rust appearance behavior as a visual reference; do not migrate buttons/context menus wholesale or fix preference mutation behavior in this stage. Stage 3 remains partially complete until formatting, compilation and Rust unit tests pass.


## 20. Stage 4 — `egui` adapter

**Status: PARTIALLY COMPLETE.** An explicit adapter now translates a validated `ResolvedThemeVariant` into one `egui::Style` plus cached application paint tokens. The framework-independent theme model remains free of `egui`/`eframe` imports. Selected existing custom-painted consumers now read the cache when an external theme is active and retain their legacy profile fallback when it is not. The adapter is not yet called by `ViewerApp` startup or the Settings workflow, so the existing Rust profile style path remains authoritative at runtime.

### Completed

- Added `src/ui_theme/external/adapter.rs` as the only new `egui` boundary for the external theme subsystem.
- Added `ThemeAdapterError` with path-aware invalid-color and missing-required-palette errors.
- Added `ThemeApplyOptions` with a host-owned surface-opacity gate and optional explicit accent override. The explicit user/desktop accent takes precedence over a theme's preferred accent and is synchronized to the existing shared accent cache so custom painters remain consistent.
- Added semantic theme tokens for density, widget/window/button/context-menu/tab/toolbar/dock corner radii, slider and switch style, menu-bar style, caption-button style, toolbar style, sidebar background source, titlebar/toolbar/menu-bar colors and opacity, window-transparency support, and the classic bevel palette.
- Added conversion for the required base palette, generic widget states, button fills/foregrounds, selection/link colors, panel/window/text-edit/code backgrounds, window/popup shadows, and bounded surface opacity.
- Kept physical dimensions and spacing out of TOML. Semantic corner tokens resolve to application-owned constants in `src/app/constants.rs`; density is exposed as a token for the existing application sizing/layout layer instead of introducing per-theme pixel values.
- Added `merge_theme_font_assets` to preserve an existing base `FontDefinitions` and register cached standalone TTF/OTF resources. TTC/WOFF/WOFF2 remain safely cached by the loader but are not passed to egui's TTF/OTF parser. SVG/raster icon and texture decoding remains future work.
- Cached `ThemePaintTokens` in `egui::Context` as an `Arc`; custom controls do not parse TOML or color strings per frame.
- Updated `BorderedSlider`, the shared `switch`, the existing classic bevel painter, titlebar surface/caption treatment, and desktop-menu-bar appearance to use cached tokens when available. Standard, flat, and classic desktop menus now consume configured hover/open/border/foreground tokens; custom titlebar and menu foregrounds are contrast-checked against their active surfaces.
- Preserved the existing Rust profile behavior as fallback until external-theme runtime selection is integrated.
- Added seven adapter tests: all eight bundled theme variants are loaded/resolved/adapted; RGB/RGBA color parsing; semantic palette and component-corner mapping; explicit accent override; malformed required-color rejection; contrast fallback for a foreground against a custom surface; and host/capability-gated opacity.
- Added `docs/THEME_ADAPTER.md` with API usage, ownership boundary, semantic mapping, cached-painter consumers, font-format limits, and deferred work.

### Work in progress / deliberately not changed

- `ViewerApp` does not yet construct a `ThemeRegistry`, restore an active external theme, call `apply_resolved_theme`, or commit separate light/dark theme IDs. The old `apply_polished_style_with_options` and string-based profile selection are still the active runtime path.
- The adapter only prepares the semantic density token. It does not replace the application's scattered physical spacing/dimensions; the audit's sizing-centralization gap remains.
- Toolbar opacity/background/foreground/border/style/corner tokens, titlebar border, and sidebar source are prepared but are not yet consumed by all matching layout/painter sites. Tab/dock/button/context-menu corner tokens are exposed for the dedicated reusable-control and context-menu stages; they are not yet globally migrated.
- The generic egui border stroke maps `solid`/`beveled` to a framework stroke; custom bevel drawing remains available through the classic painter, but a full replacement of every custom-painted border is not complete.
- Font TTF/OTF bytes can be added to a supplied `FontDefinitions`, but the startup font service has not yet been wired to the active external theme. Theme family hints, per-role custom text styles, icon rasterization, raster texture decoding, and SVG rasterization remain incomplete.
- The new app-facing titlebar and desktop menu token consumers use token data only after `apply_resolved_theme` is called; they therefore retain their old fallback appearance today.
- No ordinary button migration or context-menu migration was attempted. Those remain Stages 5 and 6.
- The known Win98 Light-mode mutation and titlebar-navigation preference mutation remain unfixed; override precedence and preference ownership remain Stage 7.
- The Settings page, Save/Cancel preview transaction, import/export, user theme directory UX, release packaging, and updater staging remain later stages.
- Cargo/rustc/rustfmt are unavailable. The 29 Rust tests under `src/ui_theme/external/` (22 loader/cache/model tests plus 7 adapter tests) have been added but not executed. No Windows/Linux compilation or visual comparison is claimed.

### Files changed in Stage 4

| Change | File | Purpose |
|---|---|---|
| Added | `src/ui_theme/external/adapter.rs` | Application-theme to egui style adapter, cached paint tokens, font registration helper, and adapter tests. |
| Modified | `src/ui_theme/external/model.rs` | Carries validated theme capabilities into each resolved variant for safe adapter gating. |
| Modified | `src/ui_theme/external/mod.rs` | Registers and re-exports adapter API/types within the crate. |
| Modified | `src/ui_theme/mod.rs` | Re-exports the internal adapter API and token types needed by application painters/runtime. |
| Modified | `src/app/constants.rs` | Adds centralized semantic corner-radius presets used by the adapter. |
| Modified | `src/ui_theme/controls.rs` | Uses cached slider/switch tokens with the existing profile fallback. |
| Modified | `src/ui_theme/backdrop.rs` | Uses cached titlebar, transparency-capability, and bevel tokens. |
| Modified | `src/app/ui/overlay/title_bar.rs` | Uses cached caption-button, foreground, opacity, and close-hover tokens. |
| Modified | `src/app/ui/desktop_menu_bar.rs` | Uses cached desktop-menu style and color tokens. |
| Added | `docs/THEME_ADAPTER.md` | Adapter boundary, mapping, usage, limitations, and deferred integration. |
| Modified | `docs/THEME_MIGRATION.md` | Updated current stage and added this Stage 4 report. |

No dependency was added or removed. `Cargo.toml` and `Cargo.lock` are unchanged in Stage 4. No existing files were deleted. The four bundled TOML themes and their schema were not modified in this stage.

### Stage 4 verification

| Command/action | Result |
|---|---|
| `python3 scripts/validate_themes.py` | Passed: all four bundled theme definitions. |
| `python3 scripts/validate_packaging.py` | Passed: existing package metadata validation for version 0.1.13. This does not verify that themes are in release packages. |
| `python3 -m unittest discover -s scripts/tests -v` | Passed: 5 existing Python release-helper tests. |
| `python3 -m py_compile scripts/validate_themes.py scripts/validate_packaging.py scripts/prepare_release.py` | Passed. |
| Python TOML parse of `Cargo.toml`, `Cargo.lock`, and four bundled theme files | Passed. This checks TOML syntax only, not Rust dependency resolution or compilation. |
| Source diff against the Stage 3 project tree | 8 existing source files modified and 1 new Rust adapter file added; no Stage 3 files were removed. Documentation adds `THEME_ADAPTER.md` and updates this progress file. |
| `cargo fmt --all -- --check` | Not run: `cargo` is unavailable. |
| `cargo check --locked` | Not run: `cargo` is unavailable. |
| `cargo test --locked` | Not run: `cargo` is unavailable. The 29 theme-subsystem Rust tests remain unexecuted. |
| Windows/Linux builds and interactive visual comparison | Not run: no Rust toolchain or desktop session is available. |
| Release artifact theme-content validation | Not run: Stage 4 does not modify packaging. |

### Remaining work

- Run formatting, compilation, and all Rust tests in an environment with the repository's Rust toolchain. Resolve any compiler or test failures before treating the adapter as verified.
- Connect the registry and adapter to the application runtime without removing the old profile fallback until visual comparisons demonstrate parity.
- Wire the active theme's font resources into the existing startup font definitions, while preserving OS/system font fallbacks.
- Finish mapping the remaining semantic surface tokens to their matching layout/painter consumers and compare all four profiles in light and dark mode.
- Keep button migration, context-menu migration, feature override precedence, Settings UX, asset decoding/management, and packaging in their assigned later stages.

### Next stage

**Stage 5 — reusable button system.** Audit every ordinary button creation site, distinguish ordinary buttons from semantic menu/toggle/slider/checkbox/window-control exceptions, define a reusable button API using cached theme tokens and the centralized sizing system, migrate applicable sites, and document justified exceptions. Do not start context-menu consolidation yet; that is Stage 6. Stage 4 remains partially complete until formatting, compilation, and the Rust test suite pass.


## 21. Stage 5 — reusable button system

**Status: PARTIALLY COMPLETE.** Added a common `AppButton` widget in `src/app/ui/buttons.rs`, based on egui's native Button interaction and rendering. The component centralizes ordinary button interaction, focus/keyboard activation, selected and disabled states, icon rendering, tooltips, accessible names, sizing classes, and active-theme button corner radius. The existing `ViewerApp::button_icon` Home helper is retained as a thin adapter rather than maintaining a second custom button implementation.

### Completed

- Added `AppButton` with text, SVG icon, icon-only, enabled/disabled, selected, accessible-name, tooltip, framed/frameless, compact, explicit minimum size, and width/height multiplier APIs.
- Added `button`, `small_button`, and `small_icon_button` convenience helpers.
- Kept sizing policy in `src/app/constants.rs`: standard/compact heights and compact padding, touch multiplier, icon size, icon-only widths, Home shortcut dimensions, hamburger/edit/settings-copy/Settings icon-action/metadata sizing exceptions.
- Reused the SVG icon texture cache; button painting does not read or decode SVG files at each widget call.
- Connected the active theme's cached `button_corner_radius` token to the common button widget.
- Replaced the custom pointer-interaction implementation of `ViewerApp::button_icon` with the shared component while preserving Home shortcut sizing and text sizing. Added a Home-specific icon multiplier to preserve the original 1.1 × `BTN_GSIZE` icon dimensions. The old 120 ms custom hover-fill interpolation is not yet reproduced; native egui hover/pressed visuals are currently used.
- Migrated ordinary buttons across Settings (including its former hand-painted icon-action helper), editing, errors/recovery, overlays, queues, compare/workspace actions, pop-out settings, update UI, Home, and debug controls.
- Migrated hamburger toolbar actions (share, zoom/fit, fullscreen, and pin) to the shared icon-only API with disabled/selected/accessible states.
- Migrated Browse/Queue/Info sidebar selection and Debug tab selection to AppButton's selected state.
- Preserved specialized behavior and commented-out code. Menu items remain for Stage 6; window/navigation controls, drag cards, overlay controls, accordions, and special tab layouts remain documented exceptions.
- Added two pure unit tests for bounded multiplier/dimension sanitization.
- Added `docs/THEME_BUTTONS.md` with the component API, sizing rules, migration inventory, justified exceptions, and deferred work.

### Work in progress / deliberately not changed

- The external theme registry and adapter are not yet initialized by `ViewerApp`; therefore the button component will use cached external button-corner tokens only after the external theme runtime is activated. Until then, it uses the current egui profile's button visuals.
- The context-menu family is not migrated. `ui.button` calls remaining in `desktop_menu_bar.rs`, `queues/ui/thumbnail_card.rs`, and queue/sidebar menu closures are menu entries, and are reserved for Stage 6.
- Specialized navigation, native window controls, the custom Masonry action family, narrow Favorites strip, Settings accordion/vertical navigation/search-result rows, drag-and-drop cards, pop-out floating overlay controls, and external help links remain as described in `docs/THEME_BUTTONS.md`.
- The centralized button constants introduced here do not finish the repository-wide sizing audit. Existing tab, navigation, menu, popup, and window dimensions still exist in their specialized owners and must be reconciled in a dedicated sizing pass without creating a second theme-owned sizing system.
- Keyboard, focus, accessibility-tree, and visual comparisons have not been exercised interactively.
- The Home shortcut 120 ms custom hover fade was dropped in favor of egui native states and remains an explicit visual-parity item for a future shared animation option.
- Cargo/rustc/rustfmt are unavailable. The two new Rust button tests were added but not executed; no Rust compilation or platform build is claimed.

### Files changed in Stage 5

**Added:**

| File | Purpose |
|---|---|
| `src/app/ui/buttons.rs` | Shared AppButton widget, convenience helpers, sizing sanitizers, and two unit tests. |
| `docs/THEME_BUTTONS.md` | API, sizing, migrated controls, deliberate exceptions, and verification notes. |

**Modified:**

| File | Purpose |
|---|---|
| `src/app/constants.rs` | Adds application-owned shared sizing multipliers and migrated button-class size exceptions. |
| `src/app/popout/dialogs.rs` | Migrates ordinary pop-out dialog actions. |
| `src/app/popout/sidebar.rs` | Migrates ordinary pop-out sidebar actions. |
| `src/app/queues/sidebar.rs` | Migrates ordinary queue actions and Browse/Queue/Info selected buttons; preserves menu/tab-specific controls. |
| `src/app/queues/ui/sidebar.rs` | Migrates ordinary queue/favorite sidebar actions and inline controls. |
| `src/app/settings_menu/advanced/cache.rs` | Migrates cache action buttons. |
| `src/app/settings_menu/advanced/reset_all.rs` | Migrates reset actions. |
| `src/app/settings_menu/advanced/window.rs` | Migrates window reset actions. |
| `src/app/settings_menu/copy_buttons.rs` | Migrates Settings copy-image/copy-path controls. |
| `src/app/settings_menu/mod.rs` | Migrates ordinary Settings actions, the former bespoke Settings icon-action helper, and compact search-clear control. |
| `src/app/settings_menu/settings_file.rs` | Migrates settings-folder action. |
| `src/app/settings_menu/updater/ui.rs` | Migrates updater/download actions. |
| `src/app/ui/debug_window.rs` | Migrates diagnostic actions and selected debug tabs. |
| `src/app/ui/desktop_menu_bar.rs` | Migrates the standalone Compare command; actual menu entries remain for Stage 6. |
| `src/app/ui/editing.rs` | Replaces bespoke icon-button painting with AppButton. |
| `src/app/ui/error_ui.rs` | Migrates recovery/error actions. |
| `src/app/ui/hamburger_ui.rs` | Migrates share/zoom/fullscreen/pin toolbar actions; menu entries remain. |
| `src/app/ui/helpers.rs` | Turns the Home shortcut helper into an AppButton adapter. |
| `src/app/ui/metainfo.rs` | Migrates copy and inline metadata actions. |
| `src/app/ui/mod.rs` | Registers/re-exports the button component. |
| `src/app/ui/overlay/mod.rs` | Migrates ordinary overlay action. |
| `src/app/ui/overlay/rename_warning.rs` | Migrates rename-warning actions. |
| `src/app/ui/overlay/toolbar.rs` | Migrates ordinary toolbar actions. |
| `src/app/ui/svg_icons.rs` | Exposes the existing cached SVG texture lookup to AppButton. |
| `src/app/ui/tricks.rs` | Migrates ordinary trick/action controls. |
| `src/app/ui/welcome_ui.rs` | Uses centralized Home shortcut multipliers through the AppButton adapter. |
| `src/app/update.rs` | Migrates ordinary update actions. |
| `src/app/workspace/compare.rs` | Migrates ordinary Compare pane and action controls; context menus remain. |
| `src/app/workspace/file_operations.rs` | Migrates ordinary file-operation actions. |
| `src/app/workspace/masonry.rs` | Migrates ordinary Masonry selection/action controls; menu and group-disclosure controls remain. |
| `src/app/workspace/session.rs` | Migrates ordinary session actions. |
| `docs/THEME_MIGRATION.md` | Records Stage 5 status, decisions, changed files, verification, limitations, and next stage. |

No dependency was added or removed. `Cargo.toml` and `Cargo.lock` are unchanged. No existing files were deleted.

### Stage 5 verification

| Check | Result |
|---|---|
| `python3 scripts/validate_themes.py` | Passed: all four bundled themes validate. |
| `python3 scripts/validate_packaging.py` | Passed: package metadata validated for 0.1.13. This does not verify packaged theme files. |
| `python3 -m unittest discover -s scripts/tests -v` | Passed: 5 existing Python release-helper tests. |
| `python3 -m py_compile scripts/validate_themes.py scripts/validate_packaging.py scripts/prepare_release.py` | Passed. |
| Python TOML parse of `Cargo.toml`, `Cargo.lock`, all four bundled themes, and the dual-mode example | Passed: all seven files parse. |
| Direct `ui.button` call-site review | Remaining direct calls are in menu-entry implementations listed in `docs/THEME_BUTTONS.md`; the direct call-site scan found no ordinary action buttons left on that API. |
| Rust-source trailing-whitespace scan | Passed: no trailing whitespace in Rust source files. |
| Rust button unit tests | 2 tests added, not run; Cargo unavailable. |
| `cargo fmt --all -- --check` | Not run: Cargo/rustfmt unavailable. |
| `cargo check --locked` | Not run: Cargo unavailable. |
| `cargo test --locked` | Not run: Cargo unavailable. |
| Windows/Linux builds and interactive visual checks | Not run. |

### Remaining work

- Run Rust formatting, compilation, and all Rust tests in a toolchain-equipped environment. Fix any errors before treating Stage 5 as complete.
- Visually compare ordinary buttons across all four legacy profiles and light/dark modes once a desktop build is available.
- Verify keyboard tab focus, activation, disabled behavior, selected-state announcements, and icon-only accessible names with actual input/accessibility tooling.
- Complete Stage 6 context-menu consolidation with menu-specific semantics.
- Continue the later runtime, preference, Settings, asset, and packaging stages. The existing preference bugs remain unresolved.

### Next stage

**Stage 6 — reusable context menu system.** Audit all context-menu construction sites and introduce shared menu architecture/styling while preserving menu semantics, shortcuts, keyboard navigation, disabled/selected/toggle entries, submenus, alignment, and placement. Do not start Stage 7 before Stage 6's report and archive are delivered. Stage 5 remains partially complete pending Rust verification and interactive regression checks.

## Stage 6 — Reusable context menu system

**Status: PARTIALLY COMPLETE.** The shared native menu layer and the audited menu call-site migrations are implemented. The stage is not complete because Rust formatting, compilation, Rust tests, platform builds, and interactive visual/accessibility testing could not be performed without a Rust toolchain and desktop runtime.

### Completed

- Added `src/app/ui/menus.rs` with the reusable `AppMenu` API. It wraps egui's native `Popup::context_menu`, `MenuButton`, and `SubMenuButton` rather than implementing a separate pointer/keyboard menu engine.
- Added shared command helpers for enabled/disabled items, selected items, enabled+selected items, shortcut suffixes, native checkbox toggles, cached-SVG icon items, icon-only context actions, separators, and labels.
- Applied the cached external theme's context-menu style, border policy, palette colors, hover/selected/disabled states, shortcut color, and semantic corner radius. No TOML parsing, asset reads, or per-frame theme file IO was added.
- Added standard, flat, and classic popup treatment. Beveled borders are handled independently from the overall popup style; a missing bevel palette falls back to a solid outline. Flat + inherited border removes the inherited stroke, while classic + inherited border preserves the inherited stroke.
- Centralized menu geometry in `src/app/constants.rs` rather than adding physical dimensions to theme files.
- Migrated all 10 audited context-menu call sites and all 7 desktop menu-bar dropdowns. Existing command dispatch, conditionals, close behavior, shortcuts, and application side effects were retained.
- Kept the custom hamburger command panel as a documented exception because it is a separate anchored overlay with its own outside-click and layout behavior. No existing nested submenus were found; the API supports them for future real hierarchies.
- Added `docs/THEME_MENUS.md` and `scripts/validate_menu_migration.py`.

### Work in progress / deliberately deferred

- External theme runtime initialization and Settings integration remain later-stage work; until then the menu API uses the active cached tokens when present and normal egui visuals as fallback.
- The hamburger command panel is not migrated to `AppMenu`; its custom overlay behavior is intentionally preserved.
- No nested submenu exists in the audited application menus, so only the reusable API was added; no artificial submenu was introduced.
- Interactive checks for keyboard-only navigation, focus return, disabled/toggle state, popup edge placement, and visual parity remain outstanding.
- Cargo/rustc/rustfmt are unavailable. No Rust compilation or platform build is claimed.

### Files changed in Stage 6

**Added:**

| File | Purpose |
|---|---|
| `src/app/ui/menus.rs` | Shared native context-menu, desktop dropdown, submenu, item, toggle, shortcut, icon, separator, and label API; shared theme-aware popup styling. |
| `docs/THEME_MENUS.md` | Menu API, theme integration, geometry, migrated call sites, exceptions, and remaining verification. |
| `scripts/validate_menu_migration.py` | Static guardrail for migrated context menus, desktop dropdowns, and centralized native menu primitives. |

**Modified:**

| File | Purpose |
|---|---|
| `src/app/constants.rs` | Adds centralized menu hitbox, spacing, icon, popup, border, and submenu geometry. |
| `src/app/ui/mod.rs` | Registers and re-exports `AppMenu`. |
| `src/app/ui/desktop_menu_bar.rs` | Migrates File, Edit, View, Queue, Favorites, Debug, and Help dropdowns. |
| `src/app/ui/overlay/title_bar.rs` | Migrates the custom titlebar system/window context menu. |
| `src/app/ui/welcome_ui.rs` | Migrates the Home/recent-item context menu. |
| `src/app/workspace/entry_context.rs` | Migrates the main viewer image context menu and its icon-action strip. |
| `src/app/workspace/masonry_group.rs` | Migrates the Masonry entry context menu. |
| `src/app/workspace/compare.rs` | Migrates Compare-pane and empty-split context menus. |
| `src/app/queues/ui/thumbnail_card.rs` | Migrates the three queue/archive thumbnail context menus. |
| `src/app/queues/sidebar.rs` | Migrates the queue/sidebar item context menu. |
| `src/ui_theme/external/adapter.rs` | Adds resolved context-menu style, border, and semantic color tokens. |
| `src/ui_theme/external/mod.rs` | Exports the resolved menu style enums. |
| `src/ui_theme/mod.rs` | Re-exports the menu style token types for application consumers. |
| `docs/THEME_MIGRATION.md` | Records Stage 6 status, decisions, changed files, verification, limitations, and next stage. |

No dependency was added or removed. `Cargo.toml` and `Cargo.lock` are unchanged. No existing files were deleted.

### Stage 6 verification

| Check | Result |
|---|---|
| `python3 scripts/validate_menu_migration.py` | Passed: 10 context menus and 7 desktop dropdowns use `AppMenu`; native menu primitives remain centralized; no raw button constructors remain in audited menu files. |
| `python3 scripts/validate_themes.py` | Passed: all four bundled themes validate. |
| `python3 scripts/validate_packaging.py` | Passed: package metadata validated for 0.1.13. This does not yet verify theme resources in actual release packages. |
| `python3 -m unittest discover -s scripts/tests -v` | Passed: 5 existing Python release-helper tests. |
| Python syntax checks | Passed for the migration validator and release scripts. |
| TOML parse | Passed for Cargo manifest/lock and all four bundled theme definitions plus the dual-mode example. |
| Rust source whitespace scan | Passed: no trailing whitespace in Rust source files. |
| Rust menu tests | No new Rust tests were added in this stage; the existing adapter and project tests remain unexecuted. |
| `cargo fmt --all -- --check` | Not run: Cargo/rustfmt unavailable. |
| `cargo check --locked` | Not run: Cargo unavailable. |
| `cargo test --locked` | Not run: Cargo unavailable. |
| Windows/Linux builds and interactive visual/accessibility checks | Not run. |

### Remaining work

- Run Rust formatting, compilation, and the full Rust test suite in a Rust-equipped environment; fix compiler or formatting issues before marking Stage 6 complete.
- Visually compare Standard, Flat, Classic, and Win98 beveled menu appearance across all four bundled themes and both appearance variants.
- Test keyboard-only opening/navigation/activation/closing, focus return, disabled and selected states, checkbox toggles, icon-only accessible names, and popup placement near display edges.
- Decide separately whether the hamburger command overlay should share selected presentation tokens while retaining its current overlay geometry.
- Continue with Stage 7 only after the Stage 6 report and ZIP have been delivered.

### Next stage

**Stage 7 — Separate theme feature preferences from user settings.** Implement and document the precedence model (mandatory platform constraints → explicit user overrides → theme preferences → safe application defaults), fix the Win98 Light-mode mutation and titlebar-navigation reset, audit and remove other preference mutations caused by theme selection, and add regression coverage. Settings UI integration remains a later stage.

## Stage 7 — Separate theme feature preferences from user settings

**Status: PARTIALLY COMPLETE.** The preference ownership model, runtime resolvers, Settings override controls, compatibility migrations, and regression tests have been added. Rust formatting, compilation, tests, and interactive platform checks remain unverified because Cargo/rustc/rustfmt are unavailable in this environment.

### Completed

- Added `ThemeFeaturePreferences`, extracted only from validated preferences declared in `[capabilities].preferences`, with feature support represented separately from requested values. The external preference model contains no `egui` types.
- Added the documented precedence model: mandatory application/platform constraint → explicit user override → theme preference → application default.
- Cached the active built-in theme's feature-preference snapshot in egui context data. Bundled defaults are parsed once from the same TOML files as the external loader; no per-frame parsing or disk IO is introduced.
- Removed the Win98 mutation that forced `theme_preference = "light"`. Light/Dark/System remains independent of the Look profile, and Win98 retains both palette variants.
- Removed the per-profile rewrite of `custom_titlebar_navigation` and its marker. Look selection now changes only `look_preference`.
- Added resolution for main toolbar placement, desktop menu bar, navigation auto-hide, custom-titlebar navigation, dial-up reveal, and OS/DE blur. Fullscreen, Win98 layout, missing feature capabilities, and transparency support are treated as application constraints where relevant.
- Updated titlebar, toolbar, overlay, navigation, central-panel, desktop-menu, backdrop, and clear-color consumers to use resolved values or actual active backdrop state instead of raw stored fallback booleans.
- Added explicit override tracking for OS/DE blur. The Settings UI exposes **Use theme default** for blur, titlebar navigation, and dial-up reveal; `auto` releases the saved choice for the string-based placement/menu/auto-hide preferences.
- Removed the startup migration that previously promoted a profile-derived titlebar default to an explicit user override.
- Added conservative INI compatibility behavior: pre-marker blur/titlebar values are preserved as existing user choices; Stage 6's already-persisted profile-derived titlebar and default-on dial-up markers are released only for schema-15 files, and only when their values match the old generated defaults. Older schema versions are left untouched so pre-Stage-6 explicit choices are not reclassified; values that differ remain explicit overrides.
- Added `docs/THEME_PREFERENCES.md` and `scripts/validate_theme_preferences.py`.

### Work in progress / limitations

- External theme selection is not yet wired into Settings. The preference snapshot API currently receives feature preferences from the four legacy Look profiles, using their bundled TOML definitions.
- Button-animation preference data and its capability are modeled but deliberately not applied because the reusable button system has no theme-controlled animation API yet.
- A schema-15 legacy value equal to the previous profile-derived default cannot be distinguished from a deliberate user choice of exactly that same value. The migration releases the marker because current built-in behavior remains unchanged and lets future theme defaults work. The cleanup is deliberately restricted to schema 15; older schemas are not rewritten by this migration.
- No interactive Windows/Linux visual verification was possible. The platform and Rust test suite remain unverified.

### Files changed in Stage 7

**Added:**

| File | Purpose |
|---|---|
| `src/ui_theme/preferences.rs` | Preference precedence, active preference snapshot, feature resolvers, and focused unit tests. |
| `src/ui_theme/external/preferences.rs` | Framework-independent extraction of theme feature capabilities/preferences and bundled TOML defaults. |
| `docs/THEME_PREFERENCES.md` | Preference ownership, precedence, restoration, and migration policy. |
| `scripts/validate_theme_preferences.py` | Static guardrails for preference ownership, precedence, and runtime consumers. |

**Modified:**

| File | Purpose |
|---|---|
| `src/ui_theme/mod.rs` | Registers and re-exports preference APIs. |
| `src/ui_theme/external/mod.rs` | Registers and exports typed feature preferences. |
| `src/ui_theme/profiles.rs` | Resolves placement/auto-hide defaults and caches active profile preferences; removes light/dark coupling. |
| `src/ui_theme/style.rs` | Clarifies that Win98 preserves the application-selected Light/Dark mode. |
| `src/ui_theme/backdrop.rs` | Resolves blur from user/theme defaults and checks transparency capability separately. |
| `src/app/settings_menu/look.rs` | Look selection changes only the Look field; adds theme-default controls for dial-up and blur; clarifies retained choices under Win98. |
| `src/app/settings_menu/advanced/window.rs` | Uses resolved titlebar-navigation defaults, records explicit overrides, and restores the theme default. |
| `src/app/ui/desktop_menu_bar.rs` | Resolves saved user choice, theme request, then profile fallback. |
| `src/app/ui/overlay/title_bar.rs` | Uses the resolved titlebar-navigation value. |
| `src/app/ui/overlay/toolbar.rs` | Uses the resolved titlebar-navigation value. |
| `src/app/ui/overlay/mod.rs` | Uses the resolved titlebar-navigation value. |
| `src/app/navigation.rs` | Uses capability-aware dial-up resolution. |
| `src/app/ui/central_panel.rs` | Uses capability-aware dial-up resolution. |
| `src/app/update.rs` | Synchronizes preference snapshots and uses actual active backdrop state for clear color. |
| `src/settings/mod.rs` | Adds/persists blur override state, updates marker semantics, and names the exact Stage 6 schema for compatibility cleanup; schema version 17 after Stage 8 adds external theme selection keys. |
| `src/settings/load.rs` | Handles legacy blur/titlebar values and Stage 6 marker cleanup. |
| `src/settings/save.rs` | Persists the blur override marker. |
| `src/settings/tests.rs` | Adds override-marker round-trip, legacy migration, Stage 6→7 compatibility, and pre-Stage-6 preservation tests. |
| `docs/THEME_SCHEMA.md` | Updates preference migration status and links the implemented policy. |
| `docs/THEME_MIGRATION.md` | Records Stage 7 work, limitations, and verification. |

No existing feature implementation, user action, or unrelated setting is intentionally removed. No dependencies were added or removed.

### Stage 7 verification

| Check | Result |
|---|---|
| `python3 scripts/validate_theme_preferences.py` | Passed: preference ownership, precedence hooks, capability gates, legacy markers, and runtime consumers validated. |
| `python3 scripts/validate_themes.py` | Passed: all four bundled themes validate. |
| `python3 scripts/validate_packaging.py` | Passed: existing package metadata validator. It does not yet verify actual theme inclusion in release artifacts. |
| `python3 scripts/validate_menu_migration.py` | Passed: 10 context menus and 7 desktop dropdowns remain on `AppMenu`. |
| `python3 -m unittest discover -s scripts/tests -v` | Passed: 5 existing Python release-helper tests. |
| Python syntax checks | Passed for project scripts and validators. |
| TOML parse | Passed for Cargo manifest/lock, four bundled themes, and dual-mode example. |
| Rust whitespace scan | Passed: no trailing whitespace in Rust source. |
| Rust preference/settings unit tests | Written but not executed. |
| `cargo fmt --all -- --check` | Not run: Cargo/rustfmt unavailable. |
| `cargo check --locked` | Not run: Cargo unavailable. |
| `cargo test --locked` | Not run: Cargo unavailable. |
| Windows/Linux builds and interactive checks | Not run. |

### Remaining work

- Run Rust formatting, compilation, and the complete Rust test suite in a Rust-equipped environment. Fix any compiler or test failures before treating Stage 7 as complete.
- Validate that settings Save/Cancel restores the active preference snapshot and native backdrop on both platforms.
- Verify all preference source/override combinations in the Settings UI and check Win98 in both Light and Dark modes.
- Test theme defaults, explicit overrides, restore-default actions, fullscreen constraints, unsupported transparency, and dial-up capability handling interactively.
- External theme selection/browsing remains later Stage 8 work; actual packaged theme discovery remains Stage 12 work.

### Next stage

**Stage 8 — Settings integration for external themes.** Add separate light/dark theme selection, browsing, preview, reload, import/export, restore-theme-defaults, and theme-directory actions while preserving the existing Settings Save/Cancel transaction. Do not start Stage 8 until Stage 7's Rust checks and archive delivery are complete, unless explicitly requested.


## Stage 8 — External theme Settings integration

**Status: PARTIALLY COMPLETE.** External theme selection and management are now connected to the existing Settings window. Persisted shared/separate theme selection, startup application, System Light/Dark switching, palette/live preview, import/export/reload, and user theme directory actions have been added. Rust compilation, formatting, unit tests, and interactive Save/Discard checks remain unverified because this environment has no Cargo toolchain.

### Completed

- Bumped the INI settings schema from 16 to 17 and added `external_theme_id`, `external_theme_light_id`, `external_theme_dark_id`, and `external_theme_use_separate_modes`. IDs are validated as lowercase ASCII slugs; invalid values safely fall back to `auto`.
- Added `ViewerApp::theme_registry` discovery during application construction and applies the saved external theme during startup after the legacy Look profile and appearance mode have been initialized.
- Added shared-theme selection for definitions with both variants and independent Light/Dark selectors for themes that provide the corresponding variant. `auto` follows the active legacy Look profile. Switching from separate to shared mode keeps the current active theme when it is dual-mode, otherwise it falls back to the current Look profile's built-in theme.
- Separated the Light/Dark/System appearance selector label and explanation from external visual theme selection.
- Added active theme metadata and a palette preview (window, panel, surface, accent) in Settings. Theme changes apply live as a preview; the current static preview does not yet render the optional image-preview asset.
- Added explicit System-appearance synchronization in the application frame update. This switches between already-resolved variants and does not parse theme files or read assets per frame.
- Added a one-click restore action that resets only the external theme selectors to `auto`; it does not reset appearance mode or unrelated preferences.
- Connected external theme application to Settings Save/Discard preview handling and Reset All preview restoration. Discard restores the pre-session settings and reapplies the saved external theme and appearance mode.
- Added file browsing/import for `theme.toml`, validates the source before installation, copies only referenced assets into a directory named by the stable ID under the user theme directory, reloads selected file-backed themes, exports selected themes, and opens the user theme directory.
- Import/export refuses existing destinations and does not overwrite existing theme files. Bundle copying checks relative paths, canonical source containment, regular files, dangling symlink destinations, a 1,024-file limit, and a 64 MiB total content limit enforced while copying. Failed partial copies are removed.
- Fixed embedded-theme export so bundled themes export their compiled-in TOML source and do not depend on the original development checkout path. Embedded exports fail explicitly if a future built-in theme references assets that are not embedded with it.
- Added separate success/status messaging and error messaging for theme management operations.
- Added `docs/THEME_SETTINGS.md` and `scripts/validate_theme_settings.py`.

### Work in progress / limitations

- The optional image preview asset is loaded and cached by the theme loader but is not rendered in the Settings window; current preview is live application styling plus semantic palette swatches.
- Theme import, export, and reload are explicit filesystem/cache management actions and are not rolled back by Settings Discard. Discard does restore the previous settings and active theme selection. If a changed file is explicitly reloaded during the Settings session, that installed file/cache version remains current.
- TTF/OTF font assets can be registered by the adapter; other validated font containers remain cached but are not passed to egui.
- Button-animation theme preferences remain modeled but are not applied by the shared button component.
- Settings Save/Discard has been connected to runtime restoration in code, but it has not been exercised interactively.
- Windows and Linux theme discovery, file dialogs, opening the user theme directory, system-appearance changes, native backdrop behavior, and visual parity remain untested.

### Files changed in Stage 8

**Added:**

| File | Purpose |
|---|---|
| `src/app/theme_management.rs` | Application-side theme selection, fallback resolution, atomic application, and System mode switching. |
| `src/app/settings_menu/external_themes.rs` | External theme controls, palette preview, import/export/reload, safe bundle copying, user directory actions, and focused tests. |
| `docs/THEME_SETTINGS.md` | Settings architecture, persistence, transaction behavior, file management safeguards, and limitations. |
| `scripts/validate_theme_settings.py` | Static integration guardrails for persistence, startup, mode switching, Save/Discard, and safe import/export. |

**Modified:**

| File | Purpose |
|---|---|
| `src/app/mod.rs` | Registers the theme-management module. |
| `src/app/types.rs` | Stores the `ThemeRegistry`, selection error, and transient management status. |
| `src/app/settings_menu/mod.rs` | Adds Settings search entry, clears theme status between sessions, and reapplies the saved external theme on Discard. |
| `src/app/settings_menu/look.rs` | Adds the external theme manager under Appearance and reapplies external themes after Look profile preview changes. |
| `src/app/settings_menu/general.rs` | Labels Light/Dark/System independently as Appearance mode. |
| `src/app/settings_menu/advanced/reset_all.rs` | Applies the default external theme during Reset All preview. |
| `src/app/update.rs` | Synchronizes already-resolved theme variants when System appearance changes. |
| `src/main.rs` | Applies the saved external theme during startup. |
| `src/settings/mod.rs` | Adds the four theme selection settings and increments the schema to 17. |
| `src/settings/load.rs` | Loads and validates external theme IDs and the separate-mode flag. |
| `src/settings/save.rs` | Persists external theme selection. |
| `src/settings/tests.rs` | Adds settings round-trip/invalid-ID regression coverage and updates the future-schema preservation test to use version 99. |
| `src/ui_theme/external/cache.rs` | Exposes compiled-in theme TOML for portable built-in theme export. |
| `src/ui_theme/external/mod.rs` | Re-exports embedded theme source access. |
| `src/ui_theme/external/adapter.rs` | Stores the active resolved variant for later style reapplication. |
| `src/ui_theme/mod.rs` | Exposes active resolved theme and accent resolution to the application. |
| `src/ui_theme/colors.rs` | Resolves the saved accent-color choice into an adapter color override. |
| `src/ui_theme/profiles.rs` | Prevents legacy profile selection from overwriting active external theme feature preferences. |
| `src/ui_theme/style.rs` | Reapplies the cached external theme when application scale/accent style refreshes occur. |
| `docs/THEME_MIGRATION.md` | Updates current stage, schema version, and this report. |

No existing project files were deleted. No dependencies were added or removed in Stage 8; the file-dialog, directory, and `open` dependencies already existed.

### Stage 8 verification

| Check | Result |
|---|---|
| `python3 scripts/validate_theme_settings.py` | Passed: settings persistence, startup/mode switching, Save/Discard hooks, Reset All, controls, preview, embedded export, containment, and byte-limit checks. |
| `python3 scripts/validate_themes.py` | Passed: all four bundled themes validated. |
| `python3 scripts/validate_packaging.py` | Passed: existing package metadata validator. It does not yet verify actual theme inclusion in release artifacts. |
| `python3 scripts/validate_menu_migration.py` | Passed: 10 context menus and 7 desktop dropdowns remain on `AppMenu`. |
| `python3 scripts/validate_theme_preferences.py` | Passed: preference ownership, precedence, capability gates, legacy markers, and runtime consumers. |
| `python3 -m unittest discover -s scripts/tests -v` | Passed: 5 existing Python release-helper tests. |
| New Rust tests | 7 focused tests written but not executed: 2 theme-selection tests, 1 settings round-trip/invalid-ID test, and 4 import/export/path-safety tests (dangling symlink test is Unix-only). |
| Python syntax compilation | Passed: `scripts/*.py` and `scripts/tests/*.py` compiled with `py_compile`. |
| TOML parse | Passed: 7 project TOML files parsed with Python `tomllib` (Cargo manifest/lock, four bundled themes, and the schema example). |
| `cargo fmt --all -- --check` | Not run: Cargo/rustfmt unavailable. |
| `cargo check --locked` | Not run: Cargo unavailable. |
| `cargo test --locked` | Not run: Cargo unavailable. |
| Windows/Linux builds and interactive checks | Not run. |

### Remaining work

- Run Rust formatting, compilation, and the complete Rust test suite in a Rust-equipped environment. Fix any compiler or test failures before treating Stage 8 as complete.
- Exercise Settings Save, Discard, close prompts, Reset All, theme selection, import, reload, and export interactively.
- Test file dialogs and opening the user theme directory on Windows and Linux/Wayland.
- Compare all four bundled themes in both appearance modes, including different Light/Dark theme selections.
- Render the optional theme image preview in Settings if a suitable lightweight UI path is chosen.
- Validate that user-installed themes are discovered in an installed release; actual release staging/installer support remains Stage 12 work.

### Next stage

**Stage 9 — Asset and theme management completion.** Review the external asset pipeline end-to-end, add any missing supported asset decoders/renderers, complete installed/user theme discovery and import/export edge cases, and ensure the theme system remains safe and cache-only during rendering. Keep packaging validation for actual release artifacts in Stage 12. Do not start Stage 9 until the Stage 8 report and full-project ZIP have been delivered, unless explicitly requested.


## Stage 9 — Asset and theme management completion

**Status: PARTIALLY COMPLETE.** The theme asset pipeline now lazily decodes and renders PNG/WebP/SVG resources, displays optional theme previews in Settings, uses semantic external icons with embedded fallbacks, and paints theme surface textures behind the file, editing, and pop-out sidebars. Raster processing is bounded to 16 megapixels and a maximum 8192-pixel side; decoded UI textures are downsampled and retained in a 24-entry per-context LRU cache. Standalone TTF/OTF assets are accepted and registered. Rust formatting, compilation, tests, and Windows/Linux runtime verification remain unverified because this environment has no Rust toolchain.

### Completed

- Added `decode_theme_raster` behind the existing `crate::decoder` boundary in `src/decoder/image_rs.rs`. PNG/WebP image decoders receive dimension/allocation limits before decoding; orientation is applied and the RGBA output buffer size is checked before texture upload.
- Added `src/ui_theme/external/renderer.rs` with lazy SVG/raster decoding, aspect-preserving SVG rasterization, a 24-entry LRU-like per-egui-context texture cache, content fingerprints for reload invalidation, and cached failure states.
- Enabled PNG and WebP for theme previews, raster icons, and textures. Raster dimensions are limited to 8192 px per side and 16 MP; decoded previews/surfaces are capped at 512 px and semantic icons at 192 px.
- Restricted font files to standalone TTF/OTF signatures. TTC, WOFF, and WOFF2 are rejected rather than being cached and silently ignored by egui. Supported TTF/OTF font assets are merged into the active egui font definitions while preserving baseline/system fallbacks.
- Added semantic theme-icon overrides for the application toolbar, navigation, titlebar, image-editing controls, file/queue actions, favorites, playback, and Settings/workspace icons. Unspecified or failed theme icons fall back to the original embedded SVG. The application product logo is intentionally not replaceable.
- Fixed SVG-validation edge cases: ordinary SVG documents may declare standard SVG/XLink namespaces; XML attribute checks normalize whitespace around `=`; all event-handler attributes are rejected rather than checking only a short list; external network references and active content remain blocked. WebP validation also checks RIFF and image-chunk lengths before trusting dimensions.
- Added a 64 MiB aggregate budget for unique theme asset files. Repeated references share one cached byte buffer, while each use must still satisfy its own per-kind file limit. The budget is enforced against actual bytes read, not only pre-read file metadata.
- Settings now renders the active theme's optional preview image while preserving aspect ratio.
- Added semantic sidebar/panel texture painting behind the queue/file sidebar, editing sidebar, and pop-out settings sidebar. Transparent image pixels reveal the theme's configured panel fill. Other semantic texture keys remain validated/cached for future painter migrations.
- Added `docs/THEME_ASSETS.md` and `scripts/validate_theme_assets.py`.

### Work in progress / limitations

- Rust compilation and the new/previous Rust unit tests remain unverified because `cargo`, `rustc`, and `rustfmt` are unavailable.
- The current `ui_family`, `monospace_family`, and `fallback_families` schema strings are descriptive preferences; the existing host-font discovery remains the system fallback. This stage registers explicit theme font files. `ui_bold` is registered as a namespaced family but is not yet attached to a separate global strong-text style.
- Raster/icon tinting follows the application's existing icon-tint path. Theme raster icons should use monochrome/alpha art unless the control supplies a neutral tint.
- The optional preview is rendered in Settings, but visual inspection on actual Windows/Linux displays remains outstanding.
- `sidebar`/`panel` textures are painted for the file/queue, editing, and pop-out sidebars. `window`, `surface`, `toolbar`, `titlebar`, and `popup` texture hooks are resolved/cached but do not yet have painter call sites.
- First-use image decoding is synchronous but bounded; background decode is not implemented.
- The theme raster helper keeps new theme decoding behind `src/decoder/image_rs.rs` and `crate::decoder`. The supplied baseline still has older direct `image` imports in TGA, GIF, and editing modules; Stage 9 deliberately did not refactor those unrelated paths.
- Stage 8 Settings import/export and installed/user theme discovery remain connected, but actual release packaging and packaged theme discovery validation are still Stage 12 work.

### Files changed in Stage 9

**Added:**

| File | Purpose |
|---|---|
| `src/ui_theme/external/renderer.rs` | Lazy PNG/WebP/SVG decoding and bounded GPU texture cache. |
| `src/app/ui/theme_assets.rs` | Shared sidebar/panel texture painter. |
| `docs/THEME_ASSETS.md` | Supported formats, limits, caching, semantic icon map, and limitations. |
| `scripts/validate_theme_assets.py` | Static asset-pipeline and semantic-icon guardrails. |

**Modified:**

| File | Purpose |
|---|---|
| `src/decoder/image_rs.rs` | Adds bounded PNG/WebP theme raster decoding. |
| `src/decoder/mod.rs` | Re-exports the theme raster helper behind the decoder boundary. |
| `src/ui_theme/external/assets.rs` | Adds content fingerprints, PNG/WebP previews, 16 MP and 64 MiB aggregate limits, per-resolution path deduplication, standalone TTF/OTF checks, and hardened SVG/WebP validation. |
| `src/ui_theme/external/mod.rs` | Registers and exports the asset renderer. |
| `src/ui_theme/external/renderer.rs` | Adds lazy decoding, texture cache, previews, icons, and surfaces. |
| `src/ui_theme/external/adapter.rs` | Clarifies the TTF/OTF-only font ingestion guard. |
| `src/ui_theme/mod.rs` | Re-exports asset rendering helpers. |
| `src/app/ui/svg_icons.rs` | Maps application icons to stable theme semantic keys with product-logo exclusion. |
| `src/app/settings_menu/external_themes.rs` | Displays the optional image preview in Settings. |
| `src/app/ui/mod.rs` | Registers the shared theme asset painter module. |
| `src/app/queues/sidebar.rs` | Paints the theme sidebar/panel texture behind the file sidebar. |
| `src/app/ui/editing.rs` | Paints the theme sidebar/panel texture behind the editing sidebar. |
| `src/app/ui/central_panel.rs` | Paints the theme sidebar/panel texture behind the pop-out settings sidebar. |
| `docs/THEME_SCHEMA.md` | Documents PNG/WebP assets, standalone font limits, semantic icons, and tint behavior. |
| `docs/THEME_LOADER.md` | Updates runtime status, resource limits, and Stage 9 rendering behavior. |
| `docs/THEME_MIGRATION.md` | Records current stage, Stage 9 status, files, verification, limitations, and next objective. |

No existing application feature or theme definition was intentionally removed. No dependencies were added or removed. The original `validation.rs` schema validator is unchanged from the Stage 8 baseline.

### Stage 9 verification

| Check | Result |
|---|---|
| `python3 scripts/validate_theme_assets.py` | Passed: format/size bounds, decoder boundary, renderer cache, preview, icons, sidebar surfaces, and semantic icon allowlist. |
| `python3 scripts/validate_themes.py` | Passed: all four bundled themes validated. |
| `python3 scripts/validate_packaging.py` | Passed: existing package metadata and executable-script checks. It does not yet verify actual theme inclusion in release artifacts. |
| `python3 scripts/validate_menu_migration.py` | Passed: 10 context menus and 7 desktop dropdowns remain on `AppMenu`. |
| `python3 scripts/validate_theme_preferences.py` | Passed: preference ownership, precedence, capability gates, legacy markers, and runtime consumers. |
| `python3 scripts/validate_theme_settings.py` | Passed: settings persistence, startup/mode switching, Save/Discard hooks, Reset All, import/export, and safe bundle copying. |
| `python3 -m unittest discover -s scripts/tests -v` | Passed: 5 existing Python release-helper tests. |
| Python syntax compilation | Passed for all `scripts/*.py` and `scripts/tests/*.py`, including the Stage 9 validator. |
| TOML parsing | Passed for Cargo manifest/lock, four bundled themes, and the schema example. |
| Rust whitespace scan | Passed: no trailing whitespace in Rust source. |
| New Stage 9 Rust tests | Written but not executed: preview PNG/WebP validation and RIFF length checks, standalone TTF/OTF validation, SVG namespace/attribute security checks, aggregate asset budget and shared-file deduplication, bounded raster decoding/downsampling, SVG aspect-ratio rendering, and texture-cache recency/failure behavior. |
| `cargo fmt --all -- --check` | Not run: Cargo/rustfmt unavailable. |
| `cargo check --locked` | Not run: Cargo unavailable. |
| `cargo test --locked` | Not run: Cargo unavailable. |
| Windows/Linux builds and interactive visual checks | Not run. |

### Remaining work

- Run Rust formatting, compilation, and the complete Rust test suite in a Rust-equipped environment. Fix any compiler/test issues before treating Stage 9 as complete.
- Verify image decoding and texture upload visually with SVG, PNG, and WebP themes on Windows and Linux/Wayland.
- Verify high-DPI scaling, transparent surfaces, sidebar scrolling/clipping, theme reload invalidation, and memory release after cache eviction.
- Implement system font family preference resolution and apply the theme bold face where supported, or explicitly deprecate those optional schema strings in a later schema version.
- Add painter call sites for non-sidebar semantic textures if those surfaces need them.
- Actual packaging of all bundled theme files/assets and validation against installed release artifacts remains Stage 12 work.

### Next stage

**Stage 11 — Optional automatic file reload.** Consider file watching only after the external theme loader, Settings flow, and working-copy editor have been verified with Rust tooling and on supported platforms. Automatic reload must be optional, must not poll continuously, and must preserve the currently active theme if a changed file fails parsing, validation, asset loading, or variant resolution. Stage 11 has not started.

## Stage 10 — Optional theme editor

**Status: PARTIALLY COMPLETE.** Added an optional TOML working-copy editor under Look → External themes. It loads the active theme or a user-selected `theme.toml`, supports a minimal new dual-variant starter, edits the full schema as TOML, validates through the existing loader/schema/asset-resolver pipeline, previews available Light and Dark palette/control-surface samples, and exports the working copy as a new theme directory. It does not apply the working copy to the running application, insert it into the active registry, or modify its source file. Rust formatting, compilation, tests, and interactive verification remain outstanding because this environment has no Rust toolchain.

### Completed

- Added `src/app/theme_editor.rs` for private working-copy state with a 1 MiB source-size limit and validation invalidation after edits.
- Added `ThemeRegistry::validate_source`, which routes editor content through the same TOML parser, schema validator, and asset resolver as installed themes without registering or activating the candidate.
- Added an optional code-editor panel under the existing External themes Settings section. It can load the active theme, browse to a `theme.toml`, start a new theme from a minimal Light/Dark fixture, edit TOML, validate, and clear the working copy.
- Added metadata, palette, and sample-control previews for each variant actually present in the candidate. Resolved Light/Dark variants are retained in editor state and are not reconstructed each Settings frame. A missing Light or Dark variant is not generated.
- Added export to a new child directory named after the validated theme ID. Existing destination directories/files/symlinks are not overwritten. The edited source string is written as `theme.toml`; referenced preview/font/icon/texture assets are written from the immutable bytes that passed validation, avoiding a second source-file read between validation and export.
- Enforced the 1 MiB theme-source limit, 1,024-file bundle limit, 64 MiB aggregate export limit while copying, safe relative paths, validated asset-byte reuse, exclusive file creation, and cleanup of a partially created destination on failure.
- The editor is intentionally source-oriented rather than WYSIWYG. All existing schema groups—colors, buttons, menus, typography, capabilities, preferences, and assets—remain editable without duplicating schema logic in separate controls.
- Added `docs/THEME_EDITOR.md`, a starter TOML fixture, and `scripts/validate_theme_editor.py`.

### Work in progress / limitations

- Rust compilation and the Stage 10 Rust tests remain unverified because `cargo`, `rustc`, and `rustfmt` are unavailable.
- Preview is a palette/control-surface sample, not a full application screenshot or live application theme switch.
- The editor has code-editor text editing but no individual color-picker form controls or WYSIWYG canvas.
- Directory export is implemented; ZIP archive export is deferred.
- A scratch theme with external asset references cannot validate/export until it is loaded from a directory containing those files. This avoids silently omitting resources.
- The editor working copy is separate from Settings Save/Discard because it does not alter application settings or the active theme. Export is an explicit filesystem operation and is not rolled back by Discard.
- Stage 9/10 runtime, platform, accessibility, and visual verification remains outstanding.

### Files changed in Stage 10

**Added:**

| File | Purpose |
|---|---|
| `src/app/theme_editor.rs` | Private working-copy state, source size limit, and state tests. |
| `src/app/settings_menu/theme_editor.rs` | Optional TOML editor UI, validation, Light/Dark palette previews, and safe directory export. |
| `docs/THEME_EDITOR.md` | Editor behavior, safety rules, and deliberate limitations. |
| `docs/theme-schema/theme-editor-template.toml` | Minimal valid dual-variant starter template. |
| `scripts/validate_theme_editor.py` | Static architecture/export guardrails and TOML fixture validation. |

**Modified:**

| File | Purpose |
|---|---|
| `src/app/mod.rs` | Registers editor working-copy state module. |
| `src/app/types.rs` | Stores the private editor state in `ViewerApp`. |
| `src/app/settings_menu/mod.rs` | Registers the Settings editor module. |
| `src/app/settings_menu/external_themes.rs` | Adds the optional editor panel beneath theme management. |
| `src/ui_theme/external/loader.rs` | Adds editor-source validation through the standard parser and validator with the same 1 MiB source limit. |
| `src/ui_theme/external/cache.rs` | Exposes a non-registering `ThemeRegistry::validate_source` entry point and adds an isolation test. |
| `docs/THEME_MIGRATION.md` | Records Stage 10 status, files, verification, limitations, and next objective. |

No existing application feature or theme definition was intentionally removed. No dependencies were added or removed.

### Stage 10 verification

| Check | Result |
|---|---|
| `python3 scripts/validate_theme_editor.py` | Passed: working-copy isolation, shared schema path, preview, export safety, and TOML fixture. |
| `python3 scripts/validate_themes.py` | Passed: all four bundled themes validated. |
| `python3 -m unittest discover -s scripts/tests -v` | Passed: 5 existing Python release-helper tests. |
| `python3 -m compileall -q scripts scripts/tests` | Passed. |
| TOML parsing | Passed: Cargo manifest/lock, four bundled themes, schema example, and editor starter fixture. |
| Rust tests | Seven focused Stage 10 tests written but not executed because Cargo/rustc are unavailable. |
| `cargo fmt --all -- --check` | Not run: Cargo/rustfmt unavailable. |
| `cargo check --locked` | Not run: Cargo unavailable. |
| `cargo test --locked` | Not run: Cargo unavailable. |
| Windows/Linux builds and interactive visual checks | Not run. |

### Remaining work

- Run Rust formatting, compilation, and all Rust tests in a Rust-equipped environment.
- Exercise loading bundled and external themes into the editor; validate both dual-variant and single-variant inputs.
- Verify syntax-edit feedback and both palette previews at different Settings window sizes and UI scales.
- Test export of themes with preview images, fonts, SVG/raster icons, and textures; test existing destination, path traversal, source mutation, and size-limit cases.
- Consider structured color controls or ZIP export only if they materially improve authoring without duplicating the full schema.

### Next stage

**Stage 11 — Optional automatic file reload.** Design an opt-in, event-driven file watcher or explicit lightweight reload mechanism. A failed parse, validation, asset load, or variant resolve must leave the active theme unchanged. Do not start Stage 11 until the Stage 10 report and complete project ZIP have been delivered, unless explicitly requested.


## Stage 11 — Optional automatic theme-file reload

**Status: PARTIALLY COMPLETE.** Added an opt-in `auto_reload_external_themes` setting (disabled by default) and native directory-change watchers for Linux/inotify, Windows/FindFirstChangeNotification, and macOS/kqueue. Watchers are attached only to active external Light/Dark theme files; duplicate file paths are collapsed and embedded themes are not watched. Native waits block for OS notifications and use short timeouts only to support prompt worker shutdown. File metadata is inspected only after a notification. A 350 ms quiet period coalesces editor save bursts and atomic replace operations.

### Completed

- Added `src/app/theme_watcher.rs`, a bounded-lifetime watcher manager with one worker per unique active file, a channel back to the UI thread, repaint requests on change, clean shutdown, observable worker health, and clear watcher-start/runtime errors. Stopped workers are restarted by the next watcher-set refresh. Watcher workers never parse TOML or apply UI state.
- Linux watches the selected theme directory with inotify and filters events to the exact `theme.toml` filename, including close-write and atomic move-to events. Queue overflow triggers a signature check; moved/deleted watched directories stop the watcher and report an error.
- Windows uses `FindFirstChangeNotificationW` and blocking `WaitForSingleObject` waits. Directory events are filtered by a target-file signature check so edits to sibling files/assets do not cause theme reloads.
- macOS uses kqueue `EVFILT_VNODE` notifications on both the selected `theme.toml` file and its containing directory. File vnode events detect in-place writes; directory and file rename/delete events handle atomic replacement and re-register the replacement file vnode.
- File signatures include size and modification time, plus device/inode/change time on Unix and creation time on Windows. An initial signature is sampled once when a watcher starts; later signatures are read only after native notifications, with no filesystem metadata polling loop.
- Added `auto_reload_external_themes`, disabled by default, to the existing INI settings model and bumped the schema version from 17 to 18. The setting is persisted with the existing save mechanism and participates in the Settings transaction.
- Added a Settings checkbox under External themes. Turning the option off stops and joins the workers; changing the active Light/Dark selection reconfigures only the necessary watcher paths.
- Added event handling to the application logic loop. The watcher thread requests a repaint; the UI thread drains the message queue, rechecks that the file is still selected, and performs the reload.
- Reloads use a two-phase registry API: `prepare_reload_file` parses TOML, validates schema/assets, and resolves selected Light/Dark variants without mutation; the application applies the active candidate; `commit_reload` swaps the new definition and prepared pair only after successful preparation/application. Invalid or unrenderable changes leave the previous registry definition and active appearance intact.
- Manual “Reload selected” now uses the same transactional reload method, avoiding separate, less-safe registry mutation before UI style application.
- Stale queued events from a theme that is no longer selected or after the user disables the option are ignored.
- Added focused Rust coverage for settings persistence/defaults, prepare-before-commit behavior, stale prepared reload rejection, file signature changes, Linux inotify filename filtering/atomic replacement, and macOS vnode event masks.
- Added `docs/THEME_AUTO_RELOAD.md` and `scripts/validate_theme_auto_reload.py`.

### Work in progress / limitations

- Rust formatting, compilation, and Rust tests remain unverified because `cargo`, `rustc`, and `rustfmt` are unavailable.
- Native watcher backends have not been compiled or run on Windows/macOS/Linux in this environment. Their FFI layouts/constants need platform builds and runtime tests before Stage 11 can be considered complete.
- Linux watches exact `theme.toml` events. Windows watches the containing directory and compares the selected theme file's metadata signature after each notification; macOS watches both the file vnode and its parent directory. File contents changing while size and timestamp metadata are preserved exactly may not be detected on Windows; Unix signatures also include inode and change time.
- Automatic reload watches the theme definition file, not each referenced asset. Editing an icon/font/texture without changing `theme.toml` still requires the explicit “Reload selected” action. Asset-only watching can be added later if useful.
- The 350 ms quiet period is an implementation default, not a user setting. It coalesces common editor save patterns; very slow/streamed writes can still cause a validation failure which is safely reported and retried on the next filesystem event.
- No watcher is started for embedded/bundled themes. On unsupported platforms the saved opt-in preference may remain enabled, but no watcher starts and the Settings UI reports the unsupported backend; Linux, Windows, and macOS have native implementations.
- Release packaging and installed-theme watcher behavior remain part of Stage 12 validation.

### Files changed in Stage 11

**Added:**

| File | Purpose |
|---|---|
| `src/app/theme_watcher.rs` | Native OS file/directory notifications, bounded worker lifetime, debounce, and event channel. |
| `docs/THEME_AUTO_RELOAD.md` | User-facing behavior, backend design, and limitations. |
| `scripts/validate_theme_auto_reload.py` | Static architecture, configuration, and failure-safety checks. |

**Modified:**

| File | Purpose |
|---|---|
| `src/app/mod.rs` | Registers the watcher module. |
| `src/app/types.rs` | Stores watcher state and displayed watcher status in `ViewerApp`. |
| `src/app/theme_management.rs` | Configures active-file watches and performs two-phase automatic/manual reload. |
| `src/app/update.rs` | Drains watcher notifications on the UI thread. |
| `src/app/settings_menu/external_themes.rs` | Adds the opt-in checkbox/status and uses transactional manual reload. |
| `src/settings/mod.rs` | Adds the disabled-by-default setting and advances schema to 18. |
| `src/settings/load.rs` | Loads the auto-reload preference. |
| `src/settings/save.rs` | Persists the auto-reload preference. |
| `src/settings/tests.rs` | Adds default/persistence coverage and updates schema expectation. |
| `src/ui_theme/external/cache.rs` | Adds prepared/committed reload APIs and atomicity tests; tracks registry generation on file registration. |
| `src/ui_theme/external/mod.rs` | Exports prepared reload type. |
| `scripts/validate_theme_settings.py` | Updates the Stage 8 guardrail to accept later settings-schema versions. |
| `docs/THEME_SETTINGS.md` | Distinguishes the Stage 8 schema version from the current schema version. |
| `docs/THEME_MIGRATION.md` | Records Stage 11 implementation and verification. |

No dependency was added and no prior source file was deleted.

### Stage 11 verification

| Check | Result |
|---|---|
| `python3 scripts/validate_theme_auto_reload.py` | Passed: native backends, opt-in setting, event-driven reload, transactional commit, and documentation. |
| Existing theme validators | Passed: four bundled themes, package metadata, menus, preferences, Settings, assets, and editor. |
| `python3 -m unittest discover -s scripts/tests -v` | Passed: 5 release-helper tests. |
| TOML parse | Passed: Cargo manifest/lock, four bundled themes, and theme schema/editor fixtures. |
| New Rust tests | 8 focused tests written but not executed; toolchain unavailable (Linux parser, macOS vnode masks, file signatures, worker lifecycle, settings persistence, prepared reload atomicity). |
| `cargo fmt --all -- --check` | Not run: Cargo/rustfmt unavailable. |
| `cargo check --locked` | Not run: Cargo unavailable. |
| `cargo test --locked` | Not run: Cargo unavailable. |
| Windows/Linux/macOS builds and native event tests | Not run: native toolchains/targets unavailable. |

### Remaining work

- Run Rust formatting, compilation, and the complete Rust test suite in a Rust-equipped environment.
- Build/test all three native watcher backends on their target operating systems, including atomic rename saves, truncating writes, file deletion/recreation, watched-folder rename, and application shutdown while idle.
- Verify Save/Discard behavior for the auto-reload option, separate Light/Dark external files, and switching away from a watched theme while a notification is queued.
- Test malformed TOML, missing assets, missing Light/Dark variants, and adapter failures; confirm the previously active style and registry entry remain intact.
- Verify theme asset-only edits require the documented explicit reload.
- Complete actual release packaging and packaged theme-discovery/watcher validation in Stage 12.

### Next stage

**Stage 12 — Full regression and packaging audit.** Inspect every release workflow, installer, portable archive, Linux package, macOS app bundle, and updater staging/install path. Bundle the four external theme directories and required assets, make installed theme discovery deterministic, add package-content validation, and run cross-platform regression/visual checks. Do not label the migration complete until actual artifacts contain the expected theme files and the application discovers them after installation.

## Stage 12 — Full regression and packaging audit

**Status: PARTIALLY COMPLETE.** The release layouts and updater paths now stage the four built-in external theme directories, and the release workflow contains package-content checks for the generated artifacts. The application can resolve the resulting installation paths using its existing search-root logic. This stage remains partial because this environment does not contain `cargo`, `rustc`, or `rustfmt`, and the Windows, macOS, Linux multi-architecture release jobs and interactive installation/runtime checks have not been executed here.

### Completed

- Added `scripts/theme_package.py` as a common release helper. It validates the four expected theme IDs and TOML metadata, rejects symlinks and unexpected top-level entries, recursively stages all files (including future nested assets), and compares exact file paths and bytes in extracted package directories, ZIPs, and TAR archives.
- Added Windows installer support for recursively installing the `themes/` tree beside the application executable. The Windows release job now silently installs each selected setup artifact, verifies the installed theme tree, and silently uninstalls it.
- Added the theme tree to Windows portable ZIPs and Linux portable TAR.GZ archives. Both archive jobs verify the staged archive contents.
- Added the themes to Debian packages by extracting the Cargo-deb output, staging `/usr/share/jpeg-viewer/themes`, rebuilding the `.deb`, and extracting/verifying the rebuilt package.
- Added the themes to Fedora/RPM, Arch, AppImage, Flatpak, and macOS app bundles. The release workflow extracts and verifies RPM, Arch, and AppImage payloads; verifies the macOS ZIP and mounted DMG; and validates both the Flatpak export tree and the installed Flatpak bundle.
- Updated the Windows portable updater to download the portable ZIP rather than only the standalone executable. Its replacement helper stages the executable and themes, verifies that all four expected theme manifests exist and are non-empty before touching the installed pair, tracks backup completion, restores the previous installation if replacement fails, and cleans staged files on rollback.
- Updated the Linux portable installer to stage both the executable and all four bundled theme definitions before replacement. Added failure-injection coverage for both the theme-directory swap and the final executable swap; both failures restore the previous executable/theme pair and remove staging/backup directories. The Linux portable updater already invokes this installer.
- Kept user-installed themes separate from executable-adjacent/system package theme paths. Existing discovery searches user data/configuration locations before installation locations, so user theme IDs continue to take precedence and package updates do not overwrite user theme directories.
- Added `docs/THEME_PACKAGING.md` documenting the per-distribution installed paths, lookup behavior, updater behavior, and release verification.
- Added package-helper tests and portable-installer integration tests, including injected failures at both replacement steps to confirm rollback.

### Work in progress / limitations

- Rust formatting, compilation, and the Rust test suite remain unverified because `cargo`, `rustc`, and `rustfmt` are not installed in this environment.
- Windows Inno Setup compile/install/uninstall checks, Windows updater execution, macOS bundle/DMG checks, Linux x64/ARM64 package builds, AppImage extraction, RPM extraction, Arch extraction, Flatpak bundle installation, and native theme discovery after installation are encoded in release CI but have not run in this environment.
- The native file-watcher implementations from Stage 11 have still not been compiled or exercised on Windows, Linux, or macOS.
- The current four bundled themes each contain only `theme.toml`; there are no separate theme asset files yet. The staging/verification helper is recursive and will include future nested assets, but those asset-bearing themes still need package verification when introduced.
- A package can be validated for file presence and byte identity without proving that the installed binary successfully parses/applies the theme at runtime. Installed application smoke tests and visual checks remain required.
- The release workflow itself has been syntax-parsed as YAML locally, but no GitHub Actions run has been performed.

### Files changed in Stage 12

**Added:**

| File | Purpose |
|---|---|
| `scripts/theme_package.py` | Shared recursive theme staging and package/archive content verification. |
| `scripts/tests/test_theme_packaging.py` | Unit tests for staging, ZIP/TAR verification, missing assets, mismatched IDs, and unexpected root entries. |
| `scripts/tests/test_portable_installer.py` | Linux portable installer integration tests for install, preflight rejection, and rollback at both theme and executable replacement steps. |
| `docs/THEME_PACKAGING.md` | Installed theme paths, discovery precedence, updater behavior, and packaging validation reference. |

**Modified:**

| File | Purpose |
|---|---|
| `.github/workflows/release.yml` | Stages themes in every selected release target and verifies extracted/installed package payloads, including Windows setup and Flatpak bundle checks. |
| `packaging/windows/installer.iss` | Recursively installs bundled themes beside the Windows executable. |
| `packaging/linux/install-portable.sh` | Validates all bundled definitions and transactionally replaces the portable executable and themes with rollback. |
| `packaging/flatpak/com.jpegviewer.JpegViewer.yml` | Installs themes under `/app/share/jpeg-viewer/themes`. |
| `packaging/arch/PKGBUILD` | Installs and verifies themes under `/usr/share/jpeg-viewer/themes`. |
| `src/app/settings_menu/updater/updater_install.rs` | Downloads the Windows portable ZIP, preflights all four non-empty theme manifests, and replaces executable/theme payloads together with rollback cleanup. |
| `scripts/validate_packaging.py` | Checks source theme inventory, packaging rules, installed discovery paths, updater preflight/rollback logic, and release workflow coverage. |
| `docs/THEME_MIGRATION.md` | Records Stage 12 scope, changed files, validation, and remaining work. |

No dependency was added. No existing user theme directory or application feature was intentionally removed.

### Stage 12 verification

| Check | Result |
|---|---|
| `python3 -m unittest discover -s scripts/tests -v` | Passed: 15 tests total (5 release-version tests, 6 theme package tests, and 4 portable-installer integration tests). The POSIX installer tests are skipped on Windows runners. |
| `python3 -m unittest scripts.tests.test_theme_packaging -v` | Passed: 6 tests. |
| `python3 -m unittest scripts.tests.test_portable_installer -v` | Passed: 4 tests on POSIX, including rollback after injected theme-directory and final executable rename failures. |
| `python3 scripts/validate_packaging.py` | Passed: package manifests, all bundled themes, release workflow paths, update behavior, all four Windows portable manifest preflight checks, and installation lookup roots. |
| Existing theme validators (`validate_themes`, `validate_theme_assets`, `validate_theme_preferences`, `validate_theme_settings`, `validate_theme_editor`, `validate_theme_auto_reload`) | Passed. |
| `python3 scripts/validate_menu_migration.py` | Passed: shared menu migration guardrails. |
| `python3 -m compileall -q scripts scripts/tests` | Passed. |
| `sh -n` for all `packaging/**/*.sh` scripts | Passed. |
| YAML 1.2 parse of `.github/workflows/release.yml` | Passed with `ruamel.yaml`: 12 jobs. |
| `bash -n` over Bash run blocks in `.github/workflows/release.yml` | Passed: 32 Bash run blocks; Windows PowerShell run blocks were parsed as YAML but not executed here. |
| Rust formatting/build/tests | Not run: `cargo`, `rustc`, and `rustfmt` unavailable. |
| Native release jobs and installed runtime checks | Not run locally; workflow checks are committed but await CI execution. |

### Remaining work

- Run `cargo fmt --all -- --check`, `cargo check --locked`, and `cargo test --locked` on a Rust 1.99.1 environment. Address any failures before accepting the migration.
- Run the release workflow for Windows x64/ARM64, Linux portable x64/ARM64, Debian x64/ARM64, macOS x64/ARM64, AppImage x64/ARM64, RPM x64/ARM64, Arch x64/ARM64, and Flatpak x64/ARM64. Confirm the new package-content checks pass on their native runners.
- Exercise Windows portable ZIP updates and setup upgrades, Linux portable install/update/uninstall, macOS app replacement, package-manager upgrades, AppImage replacement, and Flatpak updates. Confirm user-installed themes remain untouched.
- Launch installed builds and verify external theme discovery and theme switching for each packaged format. Test both user theme override precedence and fallback to embedded definitions when external directories are absent.
- Test the auto-reload watcher backends on their native operating systems, including atomic saves, truncate/rewrite, delete/recreate, idle shutdown, and switching away from watched files.
- Run visual regression checks for all four appearance profiles in Light/Dark/System modes and on Windows, GNOME, COSMIC, KDE/Wayland, and macOS where supported.

### Latest reproducibility pass (2026-12-02)

- Re-extracted the delivered Stage 12 ZIP with Info-ZIP and confirmed that stored Unix executable permissions are preserved (`0755` for the Debian maintainer scripts and Linux portable installer scripts).
- Re-ran the packaging validator from that fresh extraction; it passed. (Python `zipfile.extractall()` does not restore Unix mode bits, so it is not suitable for this executable-permission check.)
- Re-ran all 15 Python tests, the seven theme/menu migration validators, Python compilation, recursive shell syntax checks for packaging scripts, YAML 1.2 parsing of all 12 release jobs, and `bash -n` for all 32 Bash workflow run blocks; all passed.
- `cargo`, `rustc`, and `rustfmt` are still unavailable in this environment. No Rust formatting, compile, or test result is claimed.

### Next action

**Continue Stage 12 — the final stage in the supplied migration plan. There is no Stage 13 in that plan.** Run the Rust and native-platform release matrix, address any failures, inspect the resulting real artifacts, and complete installed runtime/visual checks. Do not mark Stage 12 or the overall migration complete until those checks have passed.
