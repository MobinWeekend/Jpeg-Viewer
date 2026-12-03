# External Theme `egui` Adapter

**Status:** Runtime integration is present. `ViewerApp` discovers the theme registry during initialization, `app/theme_management.rs` prepares and applies selected variants, and `ui_theme/style.rs` reapplies the active resolved theme when scale/accent changes. The legacy profile style remains a compatibility fallback when no external theme variant is active.

## Boundary and responsibilities

`src/ui_theme/external/model.rs` remains application-owned and has no dependency on `egui` or `eframe`. `src/ui_theme/external/adapter.rs` is the explicit framework boundary. It translates one validated `ResolvedThemeVariant` into:

1. An `egui::Style` containing the semantic palette, widget-state visuals, selection/link colors, panel/window fills, text-size scaling, corner tokens, and window/popup shadows.
2. A small `ThemePaintTokens` value containing decoded colors and semantic choices needed by custom painters. The token value is stored in `egui::Context` as an `Arc`; controls retrieve it without TOML traversal, color parsing, filesystem access, or theme reconstruction.

The adapter does not own feature behavior, layout, physical spacing, window-management policy, or settings persistence. It does not expose `egui` structs in TOML.

## Applying a resolved variant

The API is internal to the application crate and is re-exported from `crate::ui_theme` for the eventual runtime integration:

```rust
apply_resolved_theme(
    ctx,
    &resolved_variant,
    ThemeApplyOptions {
        allow_surface_opacity: user_backdrop_preference && platform_supports_backdrop,
        accent_override: user_or_desktop_accent,
    },
)?;
```

`apply_resolved_theme` first builds the complete style and paint-token set. If a required color or malformed optional color prevents conversion, it returns an error before replacing the current global style. `ensure_theme_text_contrast` is available to custom surface consumers so foreground tokens remain readable when the user changes a titlebar or menu surface independently. The caller should keep the last successful variant active and report the error.

The application owns the opacity gate. Opacity is applied only when both `ThemeApplyOptions::allow_surface_opacity` is true and the theme declares the `window_transparency` capability. A TOML value cannot request native blur by itself. User backdrop preference, fullscreen suppression, desktop-environment behavior, and platform support remain application/platform policy. A separately selected user or detected desktop accent can be passed through `accent_override`; it takes precedence over the theme's preferred accent and is also written to the shared accent cache used by existing custom painters.

## Semantic mapping

| Theme data | Adapter/runtime mapping |
|---|---|
| `colors.*` | Window, panel, surface, sunken/code backgrounds, text, muted text, border, accent, link, and selection colors. |
| `geometry.density` | Cached semantic density token. Non-corner physical dimensions remain in application sizing/layout code. |
| `geometry.corner_style`, `window_corner_style`, `geometry.corner_radii` | Semantic shape selectors resolved through the active variant's `square`, `subtle`, and `rounded` numeric values. Schema-v1 themes receive compatibility defaults (`0`, `4`, `10`). |
| `menus.*` | Resolved `ThemeMenuMetrics` cached in `ThemePaintTokens`; schema-v2 theme variants can configure menu item sizing, padding, spacing, popup margin, submenu gap, icon dimensions, and separate border/bevel/separator strokes. Older themes receive documented compatibility defaults. |
| `widgets.*` | Global widget border/state visuals plus slider/switch paint tokens. |
| `buttons.*` | Resolved button style (`standard`, `flat`, `outlined`, `raised`, `classic`), inherited/explicit border style, state fills/foregrounds, and semantic shape. Shared compact icon controls use the same style/border tokens. |
| `windows.*`, `shadows.*` | Window stroke and window/popup shadow values. |
| `titlebar.*`, `desktop_menu_bar.*`, `toolbar.*`, `sidebar.*` | Cached custom-surface tokens; titlebar and desktop menu consumers use the tokens when present. |
| `bevel.*` | Cached four-color bevel palette and configurable `stroke` width for the generic theme bevel painter. |
| `effects.*` | Bounded opacity values, gated by the host and declared capability. |
| `fonts.*` | `merge_theme_font_assets` adds supported TTF/OTF resources to a caller-supplied baseline `FontDefinitions`. |

Color values accept `#RRGGBB` and `#RRGGBBAA`. Optional color properties are ignored when absent; malformed values fail conversion with a path-specific error. Required palette roles are `window`, `panel`, `surface`, `text`, and `accent`; other palette roles resolve through documented adapter defaults.

The adapter checks text colors against their associated surfaces and substitutes a high-contrast neutral when the preferred color is insufficient. This is a safety fallback, not a guarantee of full WCAG compliance for every composited desktop backdrop.

## Cached custom-paint tokens

The following existing custom-painted consumers now read the active tokens when an external theme has been applied:

- `BorderedSlider`: `widgets.slider_style`, `widgets.colors.slider_rail_border`, and the semantic corner token.
- `AppButton`: `buttons.shape` is resolved through the active variant's numeric radii; `pill` derives its radius from the requested control height.
- `switch`: `widgets.switch_style`.
- `paint_theme_bevel`: the declared `bevel.*` colors and `bevel.stroke`; callers use it only when their component border style resolves to `beveled`.
- `title_bar_surface_color`: the theme titlebar background, including the Win98 `#000080` fallback declared in its theme file.
- `os_background_blur_enabled`: theme transparency capability, combined with existing user/platform/fullscreen policy.
- Custom titlebar: caption-button treatment, titlebar foreground/opacity, optional titlebar border color, and close-hover color. The optional border is painted around the reserved custom titlebar surface; its stroke width follows the resolved window stroke width, with a one-point minimum.
- Toolbar: optional foreground color is contrast-checked against the declared toolbar background (or inherited panel fill) and applied to the toolbar's local child UI, so text and interactive-control foregrounds follow the toolbar surface without changing the global widget palette.
- Desktop menu bar: classic/standard variant and available background, foreground, border, open/hover, disabled, and shortcut/secondary colors across classic, flat, and standard treatments.

If no external theme is active, shared controls use a neutral egui fallback rather than inferring an appearance from a profile name. Ordinary egui rendering no longer branches on bundled theme IDs for appearance or layout. The legacy Look value remains as a compatibility bridge for selecting an embedded theme and resolving defaults only when no external theme is active; old placement names are accepted as aliases for generic placement values. Desktop integration may still inspect the actual operating environment for native settings, fonts, compositor capabilities and accent colors, but those values are passed to rendering as generic capabilities or colors.

## Fonts and other assets

`merge_theme_font_assets` preserves a caller-provided base font definition so system fonts, emoji fallbacks, and platform-specific font discovery remain available. It registers standalone `.ttf` and `.otf` assets; TTC/WOFF/WOFF2 are not passed directly to egui's font parser. Theme previews, semantic vector/raster icons, and surface textures are decoded lazily on first display and uploaded to egui as GPU textures through the bounded cache in `external/renderer.rs`. SVG icons are rasterized while preserving aspect ratio, custom semantic icons override the matching built-in icon only when declared, and missing/failed custom assets fall back to the application resource. The preview and sidebar/panel texture consumers use the same cached renderer.

Theme font sizes, global UI scale, button sizes, spacing, padding, and other physical dimensions remain application-owned. This adapter does not create a second sizing system. Schema-v2 corner presets are the explicit exception: the three semantic radius values are resolved from the active theme variant. Schema-v1 themes are normalized to the compatibility defaults `square = 0`, `subtle = 4`, and `rounded = 10`.

## Geometry/rendering migration status

The staged geometry/rendering migration is implemented through Stage 9:

- Numeric square/subtle/rounded corner values are theme-owned for each Light/Dark variant; schema-v1 themes receive compatibility defaults.
- Ten menu geometry/stroke metrics are resolved into `ThemeMenuMetrics` and consumed by the shared menu renderer.
- Tab, toolbar, dock, titlebar, widget and window radius tokens are connected to their rendering consumers.
- Shared controls, sidebar surfaces, bevel painting, toolbar, titlebar, desktop menu bar, overlays, workspace, viewport geometry, font fallback and feature preferences consume generic theme data rather than bundled theme identity.
- Structured theme-editor controls, schema-v1 upgrade support, schema-v1/v2 validation, custom-ID regression guardrails and theme-authoring documentation are present.
- Stage 9's final static audit confirms that every `ThemePaintTokens` field has a non-adapter consumer or has been removed when it duplicated an existing capability source.

The remaining work is environment-dependent verification: run Rust formatting, compilation and unit tests, then inspect the bundled and a third-party custom theme visually on supported Windows/Linux targets. No such native build or interactive visual result is claimed by this source-only audit.

Font-container support and broader asset processing are separate work and are not part of this geometry/rendering migration.

The current adapter has focused Rust tests, including a test that loads and adapts both variants of all four bundled themes. Those tests have not been executed in this environment because `cargo` and `rustc` are unavailable. No Windows/Linux compilation or interactive visual comparison is claimed.


## Theme identity and shared rendering

Theme IDs are used for discovery, selection, diagnostics and compatibility only. Shared egui controls consume resolved style tokens such as button style, border style, switch style, slider style, sidebar background and bevel palette; they must not branch on `win98`, `cosmic`, `gnome` or another theme ID. Desktop integration may detect the actual OS/desktop environment to read native settings, fonts or accents, but it passes a generic capability/value to the renderer rather than exposing desktop identity as a styling condition. All declared `ThemePaintTokens` fields must have a concrete non-adapter consumer or be removed when they duplicate an existing capability source; window-transparency support, for example, is represented by the existing feature-preference/capability path rather than duplicated in the paint-token struct.
