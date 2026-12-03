# JPEG Viewer Theme File Schema — Versions 1 and 2

**Status:** Runtime schema; v2 adds theme-defined component geometry and presentation metrics  
**Format:** TOML (UTF-8)  
**Ownership:** JPEG Viewer application; independent of `egui`

This document defines the supported versions of JPEG Viewer's external theme format. Schema v1 remains supported for existing themes. Schema v2 adds numeric corner-radius presets, menu metrics, image-viewport geometry, and component-specific titlebar, desktop-menu and toolbar metrics. The menu table remains optional and partial for compatibility with schema-v2 themes created before the menu migration; new and updated schema-v2 themes should define all menu metrics explicitly.

## 1. Design decisions

1. A theme file describes semantic JPEG Viewer appearance. It must not serialize `egui::Style`, `egui::Visuals`, framework widget structs, or other GUI-framework types.
2. Rust remains responsible for application behavior, feature implementations, platform integration, layout logic, custom painting, and translation of resolved theme values into the active GUI framework.
3. TOML is the sole authoring format for supported schema versions 1 and 2. A theme is a `theme.toml` file, normally inside its own directory. A standalone file with no external assets is also valid.
4. Theme identity is a stable `id`, not a display name or path. Display names and file locations may change without changing identity.
5. A file may contain `[light]`, `[dark]`, or both. The existence of those tables declares the variants the theme supplies. There is no implicit color inversion and no implicit inheritance from one variant to the other.
6. `[common]` contains variant-independent visual choices. A value in a light or dark variant overrides the corresponding common value. Light and dark variant data never inherit from each other.
7. Optional values are resolved through documented, deterministic application defaults. Required identity and core palette values are validated rather than silently guessed.
8. Theme preferences are optional requests, not settings mutations. They apply only to supported features, only when declared by the theme, and only when the user has not explicitly overridden that preference.
9. Application-wide sizing remains application-owned: global UI/text scaling, touch multipliers, and standard control hit targets must not be duplicated in theme files. Schema v2 deliberately permits bounded component-specific visual geometry—corner-radius presets, native-menu metrics, image-viewport padding, and titlebar/desktop-menu/toolbar presentation metrics. These properties do not replace the application sizing system or expose arbitrary widget dimensions.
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
schema_version = 2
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
| `schema_version` | integer | Required. Supported values are `1` and `2`. V1 retains the original variant-key contract; v2 adds theme-defined numeric corner radii, menu metrics, viewport geometry, and component layout metrics. Unsupported versions fail validation. |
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

Accepted values in schema v1 and v2:

| Preference | Type / accepted values | Meaning |
|---|---|---|
| `main_ui_placement` | `auto`, `native`, `floating_bottom`, `floating_top`, `full_width_top` | Requests a generic default toolbar/navigation placement. Legacy values `cosmic`, `gnome`, and `win98` remain accepted as compatibility aliases but should not be used by new themes. |
| `desktop_menu_bar` | `auto`, `on`, `off` | Requests the menu-bar default. |
| `navigation_auto_hide` | `auto`, `on`, `off` | Requests the navigation auto-hide default. |
| `custom_titlebar_navigation` | boolean | Requests whether navigation is integrated into the custom titlebar by default. |
| `dialup_reveal` | boolean | Requests the default state of the existing Win98 dial-up reveal feature; does not implement or activate the feature by itself. |
| `os_background_blur` | boolean | Requests the default blur/transparency preference. User choice and platform support remain authoritative. |
| `button_animations` | boolean | Requests the default for supported button animations. |

The precedence order is mandatory application/platform constraint → explicit user override → theme preference → safe application default. A theme switch must never set an unrelated setting, change the selected appearance mode, or mark a theme-provided default as an explicit user choice.

**Appearance mode is deliberately not a theme preference.** `system`, `light`, and `dark` remain an independent application setting. No supported schema version may request or force appearance mode. A theme cannot change the user's Light/Dark/System choice.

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

The same keys may be overridden under `[light.geometry]` or `[dark.geometry]`. Schema v1 does not permit numeric corner-radius or menu-metric tables. Schema v2 adds theme-controlled corner radii, native-menu metrics, and image-viewport spacing under `[variant.geometry]`, documented below. Component-specific presentation metrics are described in their respective sections. These are bounded surface/layout defaults, not global widget scaling. Global UI scaling, text scaling, touch sizing, and application-wide sizing constants remain application-owned and are applied once; themes must not duplicate or multiply them.

The schema deliberately does not encode the existing raw `egui::Spacing` values. Each density token resolves to an application-owned preset in the centralized sizing system. That preset is a structured set of base metrics (item spacing, button padding, minimum interaction size, menu/window margins, and relevant control categories), not a single theme-supplied scalar. `BTN_GSIZE`, width multipliers, touch-target adjustment, UI/text scaling and other non-theme physical sizing exceptions remain application-owned and are applied exactly once. Numeric corner radii are the schema-v2 exception described below.

## 7. Light and dark variant structure

Each variant contains one `[variant.colors]` table and may contain geometry, window, titlebar, desktop-menu-bar, toolbar, workspace-tab, bevel, widget, button, context-menu, menu-metrics, shadow, font, icon, texture, and effect tables.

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

#### Schema v2: theme-defined corner radii

Schema v2 requires all three numeric corner presets in every declared Light/Dark variant:

```toml
[light.geometry.corner_radii]
square = 0
subtle = 4
rounded = 10
```

The same table is required under `[dark.geometry.corner_radii]` when a Dark variant is declared. Each theme may choose its own values independently for Light and Dark. Values are integers from `0` through `64`; `square` must be exactly `0`, and `subtle` must not exceed `rounded`. Settings > Appearance also provides per-user Subtle and Rounded overrides; these are stored in the application INI file and do not modify the theme. Square remains fixed at zero. Choose **Use theme** to return either override to the active variant value.

#### Image viewport geometry

```toml
[light.geometry]
image_viewport_padding = [64.0, 12.0, 12.0, 12.0] # top, right, bottom, left
fit_window_padding = "top_only"
```

`image_viewport_padding` is an optional four-number array in logical points, ordered top, right, bottom, left. Each value must be finite and between `0` and `400`. It supplies the theme's default image-edge padding; the user's theme-default, per-theme fine-tune, and custom padding choices are applied on top of it. `fit_window_padding` controls how that effective padding is accounted for when the window is automatically fitted to an image: `none` removes padding at the 1× fitted image zoom (the user's padding returns after manual zoom), `top_only` reserves only the top lane, and `all` retains all four edges. Missing values in older themes normalize to zero padding and `none`, preserving the previous neutral default without inferring behavior from a theme ID.

Existing semantic selectors (`geometry.corner_style`, `window_corner_style`, `buttons.shape`, `tabs.shape`, `toolbar.corner_style`, `masonry_dock.corner_style`, `context_menus.corner_style`, and `titlebar.corner_style`) continue to select a shape. The adapter resolves `square`, `subtle`, or `rounded` through the active variant's numeric table. `pill` is dynamic: its radius is calculated as half the rendered control height and is not another numeric preset.

Schema-v1 themes remain supported. Since v1 did not allow numeric radii, normalization supplies compatibility defaults of `square = 0`, `subtle = 4`, and `rounded = 10`. V1 files must not add the v2 `corner_radii` table; unknown v1 keys remain validation errors.

### 7.3 Custom titlebar

```toml
[light.titlebar]
style = "standard"
corner_style = "inherit"
caption_button_style = "integrated"
navigation_slot_width = 48.0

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

This table is optional and requires `custom_titlebar_styling` in `[capabilities].features`. `style` accepts `standard`, `flat`, or `classic`; `corner_style` accepts `inherit`, `square`, `subtle`, or `rounded`. `caption_button_style` accepts `integrated` or `classic`; `integrated` uses the modern edge-aligned caption-button treatment, while `classic` uses square classic caption controls with the application-painted bevel. `navigation_slot_width` is an optional number from `0` to `160` logical points reserving space for the titlebar's navigation slot. Recognized color keys are `background`, `foreground`, `border`, `caption_hover`, `caption_pressed`, `caption_close_hover`, `active_tab`, and `inactive_tab`. All color values are optional and use the same validated color syntax as the palette. These values style a custom titlebar when the application is configured to use one; they do not enable it, alter native window decorations, or override the user's titlebar settings. When `colors.border` is present, the custom titlebar paints an outline using the resolved window-stroke width (with a one-point minimum); omit it for no theme-provided titlebar outline.

### 7.4 Desktop menu bar

```toml
[light.desktop_menu_bar]
style = "standard"
horizontal_padding = 8.0
item_spacing = 4.0
compact_item_spacing = 2.0
button_padding_x = 5.0
compact_button_padding_x = 3.0

[light.desktop_menu_bar.colors]
background = "#ECECEC"
foreground = "#202020"
border = "#C8C8C8"
item_hover = "#E7EFEE"
item_open = "#DCE7E5"
disabled_foreground = "#777777"
shortcut_foreground = "#686868"
```

This table is optional and requires `desktop_menu_bar_styling` in `[capabilities].features`. `style` accepts `standard`, `flat`, or `classic`. The optional geometry fields `horizontal_padding`, `item_spacing`, `compact_item_spacing`, `button_padding_x`, and `compact_button_padding_x` each accept finite numbers from `0` to `40` logical points. They control the menu strip's horizontal inset, normal/compact item spacing, and normal/compact button padding. Menu-bar visibility, placement, integration into the custom titlebar, item actions, submenu behavior, and keyboard navigation remain application-owned. This table describes only the menu bar's visual tokens and dimensions; it is deliberately separate from `[variant.context_menus]` and `[variant.menus]`.

### 7.5 Toolbar surface

```toml
[light.toolbar]
style = "floating"
corner_style = "rounded"
border_style = "none"
shadow_style = "soft"
padding_x = 8.0
padding_y = 4.0
compact_padding_x = 5.0
compact_padding_y = 2.0
content_margin_x = 8.0
compact_content_margin_x = 4.0
slideshow_options_position = "after_primary"

[light.toolbar.colors]
background = "#ECECEC"
foreground = "#202020"
border = "#C8C8C8"
```

This table controls the toolbar's surface appearance and its theme-owned inner geometry. `style` accepts `floating`, `flat`, or `classic`; corner, border, and shadow values use the corresponding geometry/window enums. `padding_x`, `compact_padding_x`, `content_margin_x`, and `compact_content_margin_x` each accept finite values from `0` to `40`; `padding_y` and `compact_padding_y` accept `-8` to `40`. `slideshow_options_position` accepts `before_primary` or `after_primary`. These fields control the normal/compact toolbar's internal spacing and the position of slideshow options. Colors are optional and fall back to the palette. When `colors.foreground` is provided, it is contrast-checked against the declared toolbar background (or inherited panel fill) and sets the text and interactive-control foreground within the toolbar child UI without changing the global widget palette. Placement/anchoring and visibility still use generic preferences and application constraints; content and responsive layout remain application behavior. Transparency is controlled by `[variant.effects]` and the user/platform gates, not by a toolbar style name.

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

This optional table provides the four semantic colors and an optional `stroke` width for an application-painted raised/sunken bevel. `stroke` accepts a finite value from `0` to `8` and defaults to `1.0` for older themes. A control or surface must separately request `border_style = "beveled"`; the generic Rust painter decides how the four colors are arranged for raised versus pressed state. The painter derives its inset offsets from the configured stroke width. Dark variants may provide their own four colors and stroke width.

### 7.10 Widget states

```toml
[light.widgets]
border_style = "solid"
slider_style = "bordered"
switch_style = "standard"
accent_hover_mix = 0.38
accent_pressed_mix = 0.72

[light.widgets.colors]
inactive = "#FFFFFF"
slider_rail_border = "#70767E"
hovered = "#E7EFEE"
active = "#DCE7E5"
open = "#E1EFED"
disabled = "#E5E5E5"
```

`border_style` accepts `none`, `solid`, or `beveled`. `slider_style` accepts `standard`, `bordered`, or `classic`; `switch_style` accepts `standard` or `classic`. `accent_hover_mix` and `accent_pressed_mix` are optional finite fractions from `0.0` to `1.0` that control how strongly chrome action text/icons blend toward the theme accent while hovered and pressed. They default to `0.38` and `0.72` respectively. The `colors` fields are optional state background overrides for ordinary application widgets; `slider_rail_border` is the separately painted outline used by the custom bordered slider rail. Text foregrounds are derived from contrast-safe semantic colors unless explicitly provided through `foregrounds`:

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

### 7.12.1 Menu geometry and strokes (schema v2)

```toml
[light.menus]
item_min_height = 24.0
horizontal_padding = 8.0
item_spacing = 0.0
popup_margin = 5
submenu_gap = 2.0
icon_size = 16.0
icon_action_size = 34.0
border_stroke = 1.0
bevel_stroke = 1.0
separator_stroke = 1.0
```

The same table may be defined as `[dark.menus]`; Light and Dark values are resolved independently. The table is optional so schema-v2 themes created before menu metrics were introduced remain compatible. When the table is present, each key is optional and omitted keys use the defaults below. New or updated themes should define all ten keys in both variants.

| Key | Type | Accepted range | Purpose |
|---|---|---:|---|
| `item_min_height` | number | 1–128 | Minimum height for menu command and toggle rows. |
| `horizontal_padding` | number | 0–64 | Horizontal menu-button padding. |
| `item_spacing` | number | 0–32 | X and Y spacing between menu items. |
| `popup_margin` | integer | 0–32 | Popup frame inner margin in points; integer because egui's `Margin::same` takes an integer. |
| `submenu_gap` | number | 0–32 | Separation between a menu and its submenu. |
| `icon_size` | number | 1–64 | Display size of menu icons. |
| `icon_action_size` | number | 1–128 | Minimum square hitbox size for icon-only actions; must be at least `icon_size`. |
| `border_stroke` | number | 0–8 | Solid popup outer-border width. |
| `bevel_stroke` | number | 0–8 | Width of each classic bevel edge. |
| `separator_stroke` | number | 0–8 | Menu separator width when a separator color is configured. |

All numbers except `popup_margin` may be TOML integers or finite floats. Unknown keys and out-of-range values fail validation. `border_stroke`, `bevel_stroke`, and `separator_stroke` are deliberately separate: popup borders do not change bevel widths or separator widths, and no menu border metric is used as a text/icon foreground stroke width.

Schema-v1 themes retain their original variant-key allowlist and do not add a `[variant.menus]` table. At runtime, the loader supplies these compatibility defaults: item height `24`, horizontal padding `8`, item spacing `0`, popup margin `5`, submenu gap `2`, icon size `16`, icon-action size `34`, and each stroke width `1`. This preserves existing menus without requiring edits to old theme files.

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

Family names are preferences, not guaranteed installed fonts. On Linux, the runtime first registers the host's generic `sans-serif` and `monospace` families, then appends the active theme's `ui_family`, `monospace_family`, and `fallback_families` as fallback candidates using fontconfig. These names are read from the resolved theme variant; the renderer does not infer a font family from the theme ID or desktop profile. On Windows and macOS, the application retains its neutral platform font fallback; explicit theme font assets remain available on every platform. Standalone TTF and OTF file assets are supported and registered with egui; TTC collections and WOFF/WOFF2 web fonts are rejected rather than silently cached without a renderer. Asset paths are optional and are only valid when `fonts` is declared in `[capabilities].assets`. The application retains host-font discovery and its built-in fallbacks. Themes cannot set font point sizes, UI scale, text scale, or arbitrary font-rendering parameters; semantic text sizing remains application-owned.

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

`panel_opacity`, `window_opacity`, `popup_opacity`, `toolbar_opacity`, `toolbar_opacity_compact`, and `titlebar_opacity` are optional finite numbers in the range `0.0`–`1.0` and require the `window_transparency` feature capability. Actual transparency/blur is still gated by the user's explicit setting and platform support. `toolbar_opacity` is the normal-width toolbar value; `toolbar_opacity_compact` is an optional compact-layout override. `titlebar_opacity` supplies the theme-defined titlebar surface opacity when the selected titlebar style uses a translucent surface; an explicit main-view opacity mode remains controlled by the user setting. These per-surface values are ordinary theme properties and are resolved without depending on the theme ID. `button_animation` accepts `none`, `subtle`, or `full`; `button_transition_ms` is an integer from `0` to `1000`. These fields require `button_animations` in `capabilities.features`. User reduced-motion/accessibility settings and platform constraints take precedence.

## 7.17 Geometry and presentation property ownership (schema v2)

Schema v2 keeps theme-owned visual geometry in variant tables and theme-independent behavior in generic preferences. The following properties are resolved once when a theme is applied and cached for rendering:

- `[variant.geometry.corner_radii]`: required `square`, `subtle`, and `rounded` integer values. `square` is exactly `0`; the other values are bounded to `0..=64` and `subtle` cannot exceed `rounded`. Pill geometry remains dynamic and is calculated from control height.
- `[variant.geometry.image_viewport_padding]` and `fit_window_padding`: optional four-edge padding and automatic-fit policy.
- `[variant.menus]`: optional, partial menu metrics with defaults described in Section 7.12.1.
- `[variant.titlebar]`, `[variant.desktop_menu_bar]`, and `[variant.toolbar]`: optional component geometry/style metrics described above.
- `[variant.bevel].stroke`: optional numeric bevel edge width in `0..=8`, defaulting to `1.0`.

A theme selects generic appearance and placement properties; shared rendering code must not branch on bundled theme IDs such as `cosmic`, `gnome`, or `win98`. Legacy preference values with those names remain accepted as compatibility aliases and should not be used by newly authored themes. Schema-v1 themes retain their original key allowlists and are normalized with application-owned compatibility defaults.

## 8. Defaults, validation, and error behavior

### 8.1 Required validation

A theme is invalid when:

- TOML is malformed or is not valid UTF-8.
- `[theme]` or a required metadata field is missing/invalid.
- `schema_version` is not a supported value (`1` or `2`).
- A schema-v2 variant omits `[variant.geometry.corner_radii]`, omits one of its three keys, uses a non-integer/out-of-range value, sets `square` to a nonzero value, or makes `subtle` greater than `rounded`.
- Neither `[light]` nor `[dark]` exists.
- A declared variant lacks `[variant.colors]` or any of its five required roles (`window`, `panel`, `surface`, `text`, `accent`).
- A color is malformed, a numeric field is non-finite/out of range, or a known enum has an unsupported value.
- A preference key is not listed in `capabilities.preferences`.
- An asset path is absolute, traverses outside the theme root, escapes via a symlink, has a disallowed extension/type, or is missing when explicitly referenced.
- A resource table is used without its matching asset capability.
- A `[variant.titlebar]` or `[variant.desktop_menu_bar]` table is used without its matching visual-feature capability.

Unknown keys in schema-versioned tables are errors with a path to the offending key; schema-v1 tables retain their original v1 allow-lists. Unknown capability names and unknown semantic icon names are non-fatal warnings and are ignored safely. Unknown entries inside `[extensions]` are retained/ignored as plain data and never interpreted as executable content.

### 8.2 Missing optional values

Missing optional appearance values resolve in this order:

1. Variant-specific value.
2. `[common]` value where applicable.
3. Documented generic schema default or deterministic derivation from required semantic palette roles.
4. Untouched GUI-framework defaults only for properties the application deliberately leaves unstyled.

There must not be a parallel Rust copy of the JPEG Viewer/native appearance hidden in the resolver. The default JPEG Viewer appearance is represented by the bundled `jpeg-viewer` theme file.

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

## 11. Mapping the four existing designs to schema v2

The current source was checked against this model. All four actual designs already contain both light and dark color branches; `auto` is a desktop-selection policy, not a fifth design.

| Existing design | Schema-v2 representation | Source details preserved / follow-up |
|---|---|---|
| JPEG Viewer / native | `id = "jpeg-viewer"`; `[light]` and `[dark]`; semantic neutral surfaces and accent; `density = "normal"`; theme-defined corner radii, menu metrics, viewport geometry, and component metrics | The bundled theme explicitly describes its palette, state colors, geometry and presentation. Native window decoration and OS integration remain platform concerns. |
| COSMIC | `id = "cosmic"`; dual variants; comfortable density; rounded/flat styling; optional font asset/family; transparency capability and opacity values | Its menu, toolbar, titlebar, desktop-menu and viewport geometry are declared in the theme. Frost/backdrop availability remains an application/platform capability gated by user settings. |
| GNOME / Adwaita | `id = "gnome"`; dual variants; normal density; rounded styling; explicit neutral state/border roles; optional Adwaita Sans family preference | Its component dimensions and spacing are represented by theme properties. Desktop accent lookup and native font discovery remain application/platform integration. |
| Windows 98 | `id = "win98"`; dual variants; compact density; square corners; classic buttons/context menus; beveled borders and four bevel colors; no shadows; optional default `dialup_reveal = true` preference | Both the light classic palette and its existing dark palette are representable. Classic system colors, hover/pressed states, square popup surfaces, and bevel colors are theme data; pressed/raised line arrangement and dial-up reveal remain Rust features. This theme must not define `appearance_mode`. |

The four bundled themes now express their intended palettes, component metrics and geometry through the schema. Shared rendering consumes resolved theme properties; the theme ID remains an identifier and selection key, not a rendering instruction.

## 12. Stable built-in theme IDs and automatic selection

The bundled themes use these stable IDs:

- `jpeg-viewer`
- `cosmic`
- `gnome`
- `win98`

The current `auto` choice remains an application-owned selection policy. It resolves the host desktop to one of the bundled stable IDs; it is not written as a theme file and is not included in the theme schema. Manual selection of a theme by file or installed ID bypasses automatic detection.

## 13. Migration and compatibility notes

- Schema v1 remains supported for existing external themes with its original key allowlists and documented application-owned compatibility defaults.
- Schema v2 adds theme-defined radii, menu metrics, viewport geometry and component presentation metrics. New themes should use schema v2.
- `docs/theme-schema/example-dual-mode.toml` and `docs/theme-schema/theme-editor-template.toml` are maintained as current schema-v2 examples.
- Legacy placement aliases are accepted for compatibility; new themes should use generic placement values.
- The runtime resolves and caches theme properties before rendering. Shared egui components must not infer appearance or layout from a theme ID.
