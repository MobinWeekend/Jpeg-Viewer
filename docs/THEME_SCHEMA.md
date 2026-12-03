# JPEG Viewer Theme File Schema — Version 1

**Status:** Stage 1 design baseline  
**Format:** TOML (UTF-8)  
**Ownership:** JPEG Viewer application; independent of `egui`  
**Runtime implementation:** Not part of this stage

This document defines the first version of JPEG Viewer's external theme format. It is the normative design reference for the schema, not a description of a runtime loader that already exists.

## 1. Design decisions

1. A theme file describes semantic JPEG Viewer appearance. It must not serialize `egui::Style`, `egui::Visuals`, framework widget structs, or other GUI-framework types.
2. Rust remains responsible for application behavior, feature implementations, platform integration, layout logic, custom painting, and translation of resolved theme values into the active GUI framework.
3. TOML is the sole v1 authoring format. A theme is a `theme.toml` file, normally inside its own directory. A standalone file with no external assets is also valid.
4. Theme identity is a stable `id`, not a display name or path. Display names and file locations may change without changing identity.
5. A file may contain `[light]`, `[dark]`, or both. The existence of those tables declares the variants the theme supplies. There is no implicit color inversion and no implicit inheritance from one variant to the other.
6. `[common]` contains variant-independent visual choices. A value in a light or dark variant overrides the corresponding common value. Light and dark variant data never inherit from each other.
7. Optional values are resolved through documented, deterministic application defaults. Required identity and core palette values are validated rather than silently guessed.
8. Theme preferences are optional requests, not settings mutations. They apply only to supported features, only when declared by the theme, and only when the user has not explicitly overridden that preference.
9. Exact UI dimensions, button heights/widths, control hit targets, global scaling, text scaling, and touch multipliers do not belong in theme files. Themes use semantic density and shape tokens; the application's centralized sizing system resolves those tokens into dimensions.
10. Theme files contain data only. No scripts, executable commands, callbacks, expressions, or arbitrary application logic are allowed.

## 2. File structure

```text
my-theme/
├── theme.toml
└── assets/
    ├── fonts/
    ├── icons/
    ├── textures/
    └── preview.png
```

The `assets/` directory is optional. Every resource path is relative to the theme root (the directory containing `theme.toml`). For a standalone TOML file, its parent directory is the theme root.

### 2.1 Top-level tables

| Table | Required | Purpose |
|---|---:|---|
| `[theme]` | Yes | Stable identity, metadata, and schema version. |
| `[capabilities]` | No | Optional visual features, preference keys, and asset classes the theme explicitly supplies/configures. |
| `[preferences]` | No | Non-binding defaults for supported application features. |
| `[common]` | No | Variant-independent semantic density and visual style choices. |
| `[light]` | At least one of `[light]` / `[dark]` | Light appearance variant. |
| `[dark]` | At least one of `[light]` / `[dark]` | Dark appearance variant. |
| `[extensions]` | No | Reserved namespace for non-executable vendor or future metadata. |

A theme with neither `[light]` nor `[dark]` is invalid. The metadata `schema_version` is independent of the theme's own release `version`.

## 3. Metadata

```toml
[theme]
id = "example-dual"
name = "Example Dual Theme"
author = "Theme Author"
version = "1.0.0"
schema_version = 1
description = "An example theme for JPEG Viewer"
license = "MIT"
homepage = "https://example.invalid/theme"
preview = "assets/preview.png"
```

| Field | Type | Rule |
|---|---|---|
| `id` | string | Required. Stable lowercase identifier: 1–64 ASCII characters, starting with `a-z` or `0-9`; remaining characters may be lowercase letters, digits, `.`, `_`, or `-`. |
| `name` | string | Required, non-empty display name. |
| `author` | string | Optional. |
| `version` | string | Required semantic version for the theme, independent of `schema_version`. |
| `schema_version` | integer | Required. V1 must be exactly `1`; unsupported schema versions fail validation with a clear error. |
| `description` | string | Optional plain text. |
| `license` | string | Optional license identifier or explanatory text. |
| `homepage` | string | Optional informational URL; it is never executed or fetched by the theme loader. |
| `preview` | string | Optional relative path to a PNG or WebP preview image. Both formats are decoded under the theme raster limits and downsampled for Settings preview. |

IDs are case-sensitive after validation because only lowercase IDs are valid. Duplicate IDs in the effective theme search path must be reported; discovery must not silently choose an arbitrary file. A user-installed theme must not silently replace a bundled theme with the same ID.

## 4. Capabilities

Capabilities declare which supported appearance features, preference keys, and asset classes the theme actually provides. They do not grant the theme new application functionality.

```toml
[capabilities]
features = [
    "custom_titlebar_styling",
    "desktop_menu_bar_styling",
    "window_transparency",
    "button_animations",
    "dialup_reveal",
]
preferences = [
    "main_ui_placement",
    "desktop_menu_bar",
    "navigation_auto_hide",
    "custom_titlebar_navigation",
    "dialup_reveal",
    "os_background_blur",
    "button_animations",
]
assets = ["fonts", "icons", "textures"]
```

All three arrays are optional and default to empty. V1 recognized values are:

- `features`: `custom_titlebar_styling`, `desktop_menu_bar_styling`, `window_transparency`, `button_animations`, `dialup_reveal`.
- `preferences`: `main_ui_placement`, `desktop_menu_bar`, `navigation_auto_hide`, `custom_titlebar_navigation`, `dialup_reveal`, `os_background_blur`, `button_animations`.
- `assets`: `fonts`, `icons`, `textures`.

The application still maintains its own platform and build capability set. A theme declaration cannot make an unavailable platform feature available. When the application does not implement a declared feature, it must ignore that feature safely and report it in theme diagnostics; it must not attempt to load or execute arbitrary behavior.

Unknown capability names may be ignored with a diagnostic for forward compatibility. Unknown keys in ordinary v1 tables are validation errors so spelling mistakes do not silently disable settings. The `[extensions]` namespace is the only reserved place for arbitrary non-executable metadata.

Variant presence (`[light]` / `[dark]`) is the source of truth for light/dark support; it is not duplicated as capability booleans.

## 5. Theme preferences and precedence

```toml
[preferences]
main_ui_placement = "auto"
desktop_menu_bar = "auto"
navigation_auto_hide = "auto"
custom_titlebar_navigation = true
dialup_reveal = true
os_background_blur = true
button_animations = true
```

Each preference is optional. A preference is active only when its key is also listed in `capabilities.preferences` and JPEG Viewer recognizes and supports it. A preference listed in `capabilities.preferences` but omitted from `[preferences]` makes no request.

V1 accepted values:

| Preference | Type / accepted values | Meaning |
|---|---|---|
| `main_ui_placement` | `auto`, `native`, `cosmic`, `gnome`, `win98` | Requests a default toolbar/navigation placement supported by the application. |
| `desktop_menu_bar` | `auto`, `on`, `off` | Requests the menu-bar default. |
| `navigation_auto_hide` | `auto`, `on`, `off` | Requests the navigation auto-hide default. |
| `custom_titlebar_navigation` | boolean | Requests whether navigation is integrated into the custom titlebar by default. |
| `dialup_reveal` | boolean | Requests the default state of the existing Win98 dial-up reveal feature; does not implement or activate the feature by itself. |
| `os_background_blur` | boolean | Requests the default blur/transparency preference. User choice and platform support remain authoritative. |
| `button_animations` | boolean | Requests the default for supported button animations. |

The precedence order is mandatory application/platform constraint → explicit user override → theme preference → safe application default. A theme switch must never set an unrelated setting, change the selected appearance mode, or mark a theme-provided default as an explicit user choice.

**Appearance mode is deliberately not a theme preference.** `system`, `light`, and `dark` remain an independent application setting. No v1 theme key may request or force appearance mode. This prevents a Win98 theme from changing the user's Light/Dark/System choice.

The implemented preference precedence and persistence rules are documented in `docs/THEME_PREFERENCES.md`. Stage 7 adds explicit override tracking for OS/DE blur, removes the startup migration that promoted a profile default into a titlebar-navigation override, and preserves pre-marker legacy values conservatively. Button animation preference parsing is reserved for the future button animation API and is not yet applied by the current UI. The existing main accent setting remains independent: an explicit user accent wins; when it is set to automatic, application-owned host accent integration may supply a desktop accent where supported, otherwise the theme's `accent` role is used.

## 6. Common semantic style

```toml
[common]
density = "normal"
corner_style = "rounded"
window_corner_style = "rounded"
button_style = "standard"
context_menu_style = "standard"
```

Accepted values:

| Field | Values | Purpose |
|---|---|---|
| `density` | `compact`, `normal`, `comfortable` | Selects an application-owned density preset. |
| `corner_style` | `square`, `subtle`, `rounded`, `pill` | Semantic widget corner treatment. |
| `window_corner_style` | `square`, `subtle`, `rounded` | Semantic window/popup corner treatment. |
| `button_style` | `standard`, `flat`, `outlined`, `raised`, `classic` | Default ordinary-button visual family. |
| `context_menu_style` | `standard`, `flat`, `classic` | Default context-menu visual family. |

The same keys may be overridden under `[light.geometry]` or `[dark.geometry]`. Exact points, pixel dimensions, padding, minimum sizes, corner radii, and width multipliers are prohibited in v1. The application maps these semantic choices to its centralized sizing and control-style system. Global UI scaling, text scaling, touch sizing, and application-wide sizing constants are applied once by the application; themes must not duplicate or multiply them.

The schema deliberately does not encode the existing raw `egui::Spacing` values. Each density token resolves to an application-owned preset in the centralized sizing system. That preset is a structured set of base metrics (item spacing, button padding, minimum interaction size, menu/window margins, and relevant control categories), not a single theme-supplied scalar. The current native, COSMIC, GNOME, and Win98 metrics are retained in those centralized presets. `BTN_GSIZE`, width multipliers, touch-target adjustment, UI/text scaling, corner radii, and other sizing exceptions remain owned by the one application sizing file and are applied exactly once.

## 7. Light and dark variant structure

Each variant contains one `[variant.colors]` table and may contain geometry, window, titlebar, desktop-menu-bar, toolbar, workspace-tab, bevel, widget, button, context-menu, shadow, font, icon, texture, and effect tables.

```toml
[light.colors]
window = "#F4F4F4"
panel = "#ECECEC"
surface = "#FFFFFF"
text = "#202020"
accent = "#00857B"

[dark.colors]
window = "#202124"
panel = "#292A2D"
surface = "#303134"
text = "#F1F3F4"
accent = "#71CFC3"
```

The five required color roles in each supplied variant are `window`, `panel`, `surface`, `text`, and `accent`. The other color roles are optional. Surface, border, selection, link, and foreground roles resolve through deterministic derivation from those core colors and contrast calculations. Semantic status roles (`danger`, `warning`, `success`) use the application's neutral semantic status palette unless explicitly supplied. These rules must not depend on a hidden copy of the JPEG Viewer/native appearance.

### 7.1 Color roles

V1 recognized color keys are:

`window`, `panel`, `surface`, `surface_alt`, `surface_sunken`, `code_background`, `text`, `text_muted`, `text_disabled`, `border`, `border_subtle`, `border_strong`, `accent`, `accent_text`, `selection`, `selection_text`, `focus`, `link`, `danger`, `warning`, `success`.

Widget-state and component-specific colors are defined in their respective nested tables below. Color values must be `#RRGGBB` or `#RRGGBBAA`. Hex input is case-insensitive; alpha is interpreted as the final byte. Invalid color strings fail validation.

Color derivation must preserve readable text contrast. The existing app contrast helpers can be reused by the later adapter, but their inputs/outputs must be represented in the application-owned model rather than exposed as GUI framework objects.

### 7.2 Geometry and windows

```toml
[light.geometry]
density = "comfortable"
corner_style = "rounded"
window_corner_style = "rounded"

[light.windows]
border_style = "solid"
shadow_style = "soft"

```

`border_style` accepts `none`, `solid`, or `beveled`. `shadow_style` accepts `none`, `soft`, `raised`, or `system`. These are appearance tokens, not layout or window-management instructions. The current custom resize-frame color branch is not exposed as a theme field because the painter currently multiplies its alpha by zero, making the color invisible. Platform-native corner rules remain application/platform constraints.

### 7.3 Custom titlebar

```toml
[light.titlebar]
style = "standard"
corner_style = "inherit"
caption_button_style = "integrated"

[light.titlebar.colors]
background = "#ECECEC"
foreground = "#202020"
border = "#C8C8C8"
caption_hover = "#E7EFEE"
caption_pressed = "#DCE7E5"
caption_close_hover = "#C42B1C"
active_tab = "#FFFFFF"
inactive_tab = "#DEDEDE"
```

This table is optional and requires `custom_titlebar_styling` in `[capabilities].features`. `style` accepts `standard`, `flat`, or `classic`; `corner_style` accepts `inherit`, `square`, `subtle`, or `rounded`. `caption_button_style` accepts `integrated` or `classic`; `integrated` uses the modern edge-aligned caption-button treatment, while `classic` uses square classic caption controls with the application-painted bevel. Recognized color keys are `background`, `foreground`, `border`, `caption_hover`, `caption_pressed`, `caption_close_hover`, `active_tab`, and `inactive_tab`. All color values are optional and use the same validated color syntax as the palette. These values style a custom titlebar when the application is configured to use one; they do not enable it, alter native window decorations, or override the user's titlebar settings.

### 7.4 Desktop menu bar

```toml
[light.desktop_menu_bar]
style = "standard"

[light.desktop_menu_bar.colors]
background = "#ECECEC"
foreground = "#202020"
border = "#C8C8C8"
item_hover = "#E7EFEE"
item_open = "#DCE7E5"
disabled_foreground = "#777777"
shortcut_foreground = "#686868"
```

This table is optional and requires `desktop_menu_bar_styling` in `[capabilities].features`. `style` accepts `standard`, `flat`, or `classic`. Menu-bar visibility, placement, integration into the custom titlebar, item actions, submenu behavior, and keyboard navigation remain application-owned. This table describes only the menu bar's visual tokens; it is deliberately separate from `[variant.context_menus]`.

### 7.5 Toolbar surface

```toml
[light.toolbar]
style = "floating"
corner_style = "rounded"
border_style = "none"
shadow_style = "soft"

[light.toolbar.colors]
background = "#ECECEC"
foreground = "#202020"
border = "#C8C8C8"
```

This table controls only the toolbar's surface appearance. `style` accepts `floating`, `flat`, or `classic`; corner, border, and shadow values use the corresponding geometry/window enums. Colors are optional and fall back to the palette. Toolbar placement, anchoring, visibility, content, responsive layout, and compact-mode decisions remain application behavior. Transparency is controlled by `[variant.effects]` and the user/platform gates, not by a toolbar style name.

### 7.6 Workspace tabs

```toml
[light.tabs]
style = "standard"
shape = "rounded"

[light.tabs.colors]
strip_background = "#ECECEC"
active_background = "#FFFFFF"
active_foreground = "#202020"
inactive_background = "#DEDEDE"
inactive_foreground = "#686868"
hover_background = "#E7EFEE"
border = "#C8C8C8"
```

`style` accepts `standard`, `flat`, or `classic`; `shape` accepts `inherit`, `square`, `subtle`, or `rounded`. Colors are optional. These tokens style the workspace tab strip and selected/unselected tabs; tab creation, activation, closing, scrolling, popout state, drag/drop, and shortcuts remain application-owned.


### 7.7 Masonry dock

```toml
[light.masonry_dock]
style = "floating"
corner_style = "rounded"
border_style = "inherit"
```

This optional table controls the bottom Masonry action dock. `style` accepts `floating` or `classic`; `corner_style` accepts `square`, `subtle`, or `rounded`; `border_style` accepts `none`, `solid`, `beveled`, or `inherit`. An inherited border uses the resolved noninteractive widget stroke. The dock continues to use the user's configured main-view surface as its background; layout, padding, row arrangement, and sizing remain application-owned.

### 7.8 Sidebar surface

```toml
[light.sidebar]
background_source = "main_view"
```

This optional table selects the semantic background source for application sidebars, including the file queue, editing tools, and popout settings surfaces. `background_source` accepts `main_view` or `panel`. `main_view` respects the user's configured canvas color and opacity; `panel` uses the resolved theme panel fill. Sidebar width, collapse behavior, scrolling, and layout remain application-owned.

### 7.9 Classic bevel palette

```toml
[light.bevel]
highlight_outer = "#FFFFFF"
highlight_inner = "#DFDFDF"
shadow_inner = "#808080"
shadow_outer = "#000000"
```

This optional table provides the four semantic colors for an application-painted raised/sunken bevel. A control or surface must separately request `border_style = "beveled"`; the Rust painter decides how the four colors are arranged for raised versus pressed state. Bevel line thickness and offsets remain in the centralized sizing/painting implementation. Dark variants may provide their own four colors.

### 7.10 Widget states

```toml
[light.widgets]
border_style = "solid"
slider_style = "bordered"
switch_style = "standard"

[light.widgets.colors]
inactive = "#FFFFFF"
slider_rail_border = "#70767E"
hovered = "#E7EFEE"
active = "#DCE7E5"
open = "#E1EFED"
disabled = "#E5E5E5"
```

`border_style` accepts `none`, `solid`, or `beveled`. `slider_style` accepts `standard`, `bordered`, or `classic`; `switch_style` accepts `standard` or `classic`. The `colors` fields are optional state background overrides for ordinary application widgets; `slider_rail_border` is the separately painted outline used by the custom bordered slider rail. Text foregrounds are derived from contrast-safe semantic colors unless explicitly provided through `foregrounds`:

```toml
[light.widgets.foregrounds]
inactive = "#202020"
hovered = "#202020"
active = "#202020"
open = "#202020"
disabled = "#777777"
```

Both nested color tables are optional. Missing state colors are resolved from the core palette and app-owned defaults.

### 7.11 Buttons

```toml
[light.buttons]
style = "raised"
shape = "rounded"
border_style = "solid"

[light.buttons.colors]
background = "#FFFFFF"
foreground = "#202020"
hovered_background = "#E7EFEE"
pressed_background = "#DCE7E5"
selected_background = "#CFE5E2"
disabled_background = "#E5E5E5"
disabled_foreground = "#777777"
```

`style` uses the values in Section 6. `shape` accepts `inherit`, `square`, `subtle`, `rounded`, or `pill`. `border_style` accepts `inherit`, `none`, `solid`, or `beveled`. All component color fields are optional. Ordinary buttons, toggles, navigation buttons, titlebar buttons, and specialized controls retain their application semantics; this table only supplies their shared visual tokens and supported overrides.

### 7.12 Context menus

```toml
[light.context_menus]
style = "classic"
corner_style = "square"
border_style = "beveled"

[light.context_menus.colors]
background = "#D4D0C8"
foreground = "#000000"
border = "#808080"
separator = "#808080"
item_hover = "#000080"
item_hover_foreground = "#FFFFFF"
item_selected = "#000080"
item_selected_foreground = "#FFFFFF"
disabled_foreground = "#777777"
shortcut_foreground = "#444444"
```

`style` accepts `standard`, `flat`, or `classic`. `corner_style` accepts `inherit`, `square`, `subtle`, or `rounded`. `border_style` accepts `inherit`, `none`, `solid`, or `beveled`. Context-menu actions, submenu behavior, shortcuts, keyboard traversal, focus, selection semantics, and close behavior remain implemented by the application.

### 7.13 Shadows

```toml
[light.shadows.window]
offset_x = 0.0
offset_y = 5.0
blur = 18.0
spread = 0.0
color = "#0000001A"

[light.shadows.popup]
offset_x = 0.0
offset_y = 4.0
blur = 14.0
spread = 0.0
color = "#00000016"
```

Both shadow tables are optional. Numeric values must be finite and non-negative for blur/spread; offsets may be negative but must stay within a documented implementation-safe range. The adapter may clamp values to safe rendering bounds. Shadows are visual effects, not general widget sizing rules.

### 7.14 Fonts and typography

```toml
[light.fonts]
ui_family = "Inter"
monospace_family = "JetBrains Mono"
ui_regular = "assets/fonts/Inter-Regular.ttf"
ui_bold = "assets/fonts/Inter-Bold.ttf"
monospace = "assets/fonts/JetBrainsMono-Regular.ttf"
emoji = "assets/fonts/NotoEmoji-Regular.ttf"
fallback_families = ["Noto Sans", "Sans"]
```

Family names are preferences, not guaranteed installed fonts. Standalone TTF and OTF file assets are supported and registered with egui; TTC collections and WOFF/WOFF2 web fonts are rejected rather than silently cached without a renderer. `ui_family`, `monospace_family`, and `fallback_families` remain descriptive preferences in schema v1; the current runtime keeps its platform-provided system-font discovery and only the explicit file assets override those font families. Asset paths are optional and are only valid when `fonts` is declared in `[capabilities].assets`. The application retains host-font discovery and its built-in fallbacks. V1 does not let a theme set font point sizes, UI scale, text scale, or arbitrary font-rendering parameters; semantic text sizing remains application-owned.

### 7.15 Semantic icons and textures

```toml
[light.icons]
open = "assets/icons/open.svg"
folder = "assets/icons/folder.svg"
close = "assets/icons/close.svg"

[light.textures]
panel = "assets/textures/panel.png"
sidebar = "assets/textures/sidebar.webp"
```

Both tables are optional. Icon keys must come from the application's registered semantic icon-name set; unknown icon names are ignored with a diagnostic. Stage 9 registers semantic overrides for the application’s toolbar, navigation, titlebar, file actions, editing controls, queue actions, settings, and workspace icons. The product logo is intentionally not replaceable. Texture keys are `window`, `panel`, `surface`, `sidebar`, `toolbar`, `titlebar`, and `popup`; unknown keys are ignored with a diagnostic. `panel` is the fallback for a missing `sidebar` texture. Icon paths require the `icons` asset capability. Texture paths require the `textures` asset capability. V1 supports SVG for vector icons and PNG/WebP for raster icon/texture resources. External semantic icons override the matching built-in application SVG only when the theme declares that key; otherwise the built-in icon is retained. Icons are drawn through the application's normal icon-tint path, so raster icon assets should use a monochrome/alpha design unless the consuming control supplies a neutral (white) tint. `sidebar`/`panel` textures are painted behind file, edit, and pop-out sidebars; the other semantic surface texture hooks are available for later UI surfaces. SVG is treated as an image resource only; scripts, external references, and active content must be rejected or sanitized before rasterization.

### 7.16 Optional effects

```toml
[light.effects]
panel_opacity = 0.75
window_opacity = 0.98
popup_opacity = 0.98
toolbar_opacity = 0.78
toolbar_opacity_compact = 0.80
titlebar_opacity = 0.86
button_animation = "subtle"
button_transition_ms = 120
```

`panel_opacity`, `window_opacity`, `popup_opacity`, `toolbar_opacity`, `toolbar_opacity_compact`, and `titlebar_opacity` are optional finite numbers in the range `0.0`–`1.0` and require the `window_transparency` feature capability. Actual transparency/blur is still gated by the user's explicit setting and platform support. `toolbar_opacity` is the normal-width toolbar value; `toolbar_opacity_compact` is an optional compact-layout override. `titlebar_opacity` applies only when the titlebar is using its profile-derived opacity; an explicit main-view opacity mode remains controlled by the user setting. These per-surface values record the current COSMIC/GNOME/native opacity values without embedding them in profile-specific Rust branches. `button_animation` accepts `none`, `subtle`, or `full`; `button_transition_ms` is an integer from `0` to `1000`. These fields require `button_animations` in `capabilities.features`. User reduced-motion/accessibility settings and platform constraints take precedence.

## 8. Defaults, validation, and error behavior

### 8.1 Required validation

A v1 theme is invalid when:

- TOML is malformed or is not valid UTF-8.
- `[theme]` or a required metadata field is missing/invalid.
- `schema_version` is not `1`.
- Neither `[light]` nor `[dark]` exists.
- A declared variant lacks `[variant.colors]` or any of its five required roles (`window`, `panel`, `surface`, `text`, `accent`).
- A color is malformed, a numeric field is non-finite/out of range, or a known enum has an unsupported value.
- A preference key is not listed in `capabilities.preferences`.
- An asset path is absolute, traverses outside the theme root, escapes via a symlink, has a disallowed extension/type, or is missing when explicitly referenced.
- A resource table is used without its matching asset capability.
- A `[variant.titlebar]` or `[variant.desktop_menu_bar]` table is used without its matching visual-feature capability.

Unknown keys in v1 tables are errors with a path to the offending key. Unknown capability names and unknown semantic icon names are non-fatal warnings and are ignored safely. Unknown entries inside `[extensions]` are retained/ignored as plain data and never interpreted as executable content.

### 8.2 Missing optional values

Missing optional appearance values resolve in this order:

1. Variant-specific value.
2. `[common]` value where applicable.
3. Documented generic schema default or deterministic derivation from required semantic palette roles.
4. Untouched GUI-framework defaults only for properties the application deliberately leaves unstyled.

There must not be a parallel Rust copy of the JPEG Viewer/native appearance hidden in the resolver. The default JPEG Viewer appearance will be represented by its bundled theme file in Stage 2.

### 8.3 Unsupported light/dark variant

A theme that lacks the currently requested appearance is not inverted. Theme selection/commit must fail validation with an actionable message, or the Settings preview may use a clearly identified safe fallback without committing an invalid pairing. In all failure cases, the last valid active theme remains applied. Separate light and dark theme IDs in application settings allow users to choose two different files.

### 8.4 Atomic loading and caching (for the later loader)

The loader parses and validates outside the frame loop, resolves all available variants/assets, and creates a complete immutable runtime theme. It applies the new theme only after the entire resolution succeeds. A failed initial load uses the documented safe fallback; a failed selection/reload leaves the last valid active theme intact. No parsing, disk asset reads, or asset decoding occur in ordinary rendering frames.

## 9. Asset safety rules

- Store paths as relative UTF-8 paths using `/` separators.
- Reject absolute paths, drive prefixes, UNC paths, `..` path components, and empty paths.
- Resolve the final canonical path and ensure it remains inside the canonical theme root; reject symlink escapes.
- Restrict each resource field to its allowed extension and actual decoded resource type.
- Do not load scripts, executables, dynamic libraries, shell files, or arbitrary binary blobs.
- Apply file-size limits while reading and decoded-dimension/allocation limits while decoding. Current raster assets are limited to 8192 pixels on either side and 16 megapixels total; UI textures are downsampled to a bounded 192-pixel icon, 512-pixel preview, or 512-pixel surface target.
- Missing/corrupt optional resources use application fallbacks and produce a diagnostic. A required referenced font/icon/texture that fails validation prevents that candidate theme from being committed.
- User-installed theme data is separate from bundled application resources and must not be overwritten by application updates.

## 10. Application settings are separate from theme files

Theme selection belongs in `settings.ini` as stable IDs, not as file paths alone. The planned application settings model is:

- `appearance_mode`: `system`, `light`, or `dark` (preserves the meaning of the existing `theme_preference` key during migration).
- `light_theme_id`: stable ID for the light appearance.
- `dark_theme_id`: stable ID for the dark appearance.
- Preference override values/configured markers: stored separately from theme files.

Selecting the same ID for both fields means one theme is used for both modes. Different IDs select different themes. The file format itself is independent of where the theme is installed or selected from. A path is useful for browsing/import but is not the durable theme identity.

## 11. Mapping the four existing designs to v1

The current source was checked against this model. All four actual designs already contain both light and dark color branches; `auto` is a desktop-selection policy, not a fifth design.

| Existing design | v1 representation | Source details preserved / follow-up |
|---|---|---|
| JPEG Viewer / native | `id = "jpeg-viewer"`; `[light]` and `[dark]`; semantic neutral surfaces and accent; `density = "normal"`; rounded standard controls | The common palette and state colors in `style.rs` become palette/widget roles. Its current profile-specific spacing is represented by the application density preset, not literal dimensions. |
| COSMIC | `id = "cosmic"`; dual variants; comfortable density; rounded/flat styling; optional font asset/family; transparency capability and opacity values | Preserve its 10×9 item spacing, 13×8 button padding, 32×34 interaction size, 10-point menu margin, 16-point window margin through the centralized density mapping. Current frost detection remains an application/platform service, gated by user settings. |
| GNOME / Adwaita | `id = "gnome"`; dual variants; normal density; rounded styling; explicit neutral state/border roles; optional Adwaita Sans family preference | Preserve GNOME's opaque neutral surface hierarchy and desktop accent lookup as application/platform integration. Current dimensions (8×6 item spacing, 12×6 button padding, 30×32 interaction size) are not serialized into the theme. |
| Windows 98 | `id = "win98"`; dual variants; compact density; square corners; classic buttons/context menus; beveled borders and four bevel colors; no shadows; optional default `dialup_reveal = true` preference | Both the light classic palette and its existing dark palette are representable. Classic system colors, hover/pressed states, square popup surfaces, and bevel colors are theme data; pressed/raised line arrangement and dial-up reveal remain Rust features. This theme must not define `appearance_mode`. |

The style source and its titlebar/desktop-menu consumers confirm these profiles can be expressed without adding new application behavior to theme files. Exact profile values are extracted in Stage 2; this Stage 1 document does not modify or duplicate the current Rust palettes.

## 12. Stable v1 theme IDs and automatic selection

Stage 2 should use these initial bundled IDs:

- `jpeg-viewer`
- `cosmic`
- `gnome`
- `win98`

The current `auto` choice remains an application-owned selection policy. It resolves the host desktop to one of the bundled stable IDs; it is not written as a theme file and is not included in the theme schema. Manual selection of a theme by file or installed ID bypasses automatic detection.

## 13. Stage 2 entry criteria

Before extraction begins:

- The schema in this document and `docs/theme-schema/example-dual-mode.toml` must be reviewed as the canonical v1 design.
- The four-profile mapping in Section 11 must remain complete; any visual property that cannot be represented must be added to the schema before extracting profiles.
- Do not move raw layout dimensions into TOML to paper over gaps in the current centralized sizing system.
- Do not add a TOML parser or theme loader in Stage 1. Those are Stage 3 implementation work; Stage 1 is the design/schema baseline.
- Do not modify the runtime style, settings behavior, or packaging yet.
