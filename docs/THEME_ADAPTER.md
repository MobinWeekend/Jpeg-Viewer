# External Theme `egui` Adapter

**Status:** Stage 4 implementation in progress. The adapter and selected custom-paint consumers are implemented, but the application does not yet construct/activate a `ThemeRegistry` or call the adapter during startup/settings changes. The existing profile style path remains the runtime fallback until that integration is completed in a later stage.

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
| `geometry.density` | Cached semantic density token. Physical dimensions remain in application sizing/layout code. |
| `geometry.corner_style`, `window_corner_style` | Application-owned semantic radius presets in `src/app/constants.rs`. |
| `widgets.*` | Global widget border/state visuals plus slider/switch paint tokens. |
| `buttons.*` | Global button state fills/foregrounds where `egui` exposes shared widget visuals. The reusable button migration remains Stage 5. |
| `windows.*`, `shadows.*` | Window stroke and window/popup shadow values. |
| `titlebar.*`, `desktop_menu_bar.*`, `toolbar.*`, `sidebar.*` | Cached custom-surface tokens; titlebar and desktop menu consumers use the tokens when present. |
| `bevel.*` | Cached four-color bevel palette for the existing classic bevel painter. |
| `effects.*` | Bounded opacity values, gated by the host and declared capability. |
| `fonts.*` | `merge_theme_font_assets` adds supported TTF/OTF resources to a caller-supplied baseline `FontDefinitions`. |

Color values accept `#RRGGBB` and `#RRGGBBAA`. Optional color properties are ignored when absent; malformed values fail conversion with a path-specific error. Required palette roles are `window`, `panel`, `surface`, `text`, and `accent`; other palette roles resolve through documented adapter defaults.

The adapter checks text colors against their associated surfaces and substitutes a high-contrast neutral when the preferred color is insufficient. This is a safety fallback, not a guarantee of full WCAG compliance for every composited desktop backdrop.

## Cached custom-paint tokens

The following existing custom-painted consumers now read the active tokens when an external theme has been applied:

- `BorderedSlider`: `widgets.slider_style`, `widgets.colors.slider_rail_border`, and the semantic corner token.
- `switch`: `widgets.switch_style`.
- `paint_win98_bevel`: the four `bevel.*` colors.
- `title_bar_surface_color`: the theme titlebar background, including the Win98 `#000080` fallback declared in its theme file.
- `os_background_blur_enabled`: theme transparency capability, combined with existing user/platform/fullscreen policy.
- Custom titlebar: caption-button treatment, titlebar foreground/opacity, and close-hover color.
- Desktop menu bar: classic/standard variant and available background, foreground, border, open/hover, disabled, and shortcut/secondary colors across classic, flat, and standard treatments.

If no external theme is active, these consumers retain their previous Rust-profile behavior. The old implementation remains available as a compatibility fallback until the runtime selection/settings stage is completed.

## Fonts and other assets

`merge_theme_font_assets` preserves a caller-provided base font definition so system fonts, emoji fallbacks, and platform-specific font discovery remain available. It currently registers standalone `.ttf` and `.otf` assets only. The loader accepts additional font-container formats for future processing, but TTC/WOFF/WOFF2 are not passed directly to egui's font parser. SVG/raster icon and texture bytes remain safely cached by the loader; their decoding/rasterization and icon registry integration are not implemented in this stage.

Theme font sizes, global UI scale, button sizes, spacing, padding, and other physical dimensions remain application-owned. This adapter does not create a second sizing system. The centralized semantic corner presets are in `src/app/constants.rs`; they do not represent per-widget pixel settings in TOML.

## Work deliberately deferred

- Startup/registry construction, active theme persistence, live settings preview, Save/Cancel, and user override precedence.
- Removal of old profile-selection branches and visual comparison against all original profiles.
- Reusable ordinary button API and migration (Stage 5).
- Reusable context-menu architecture and migration (Stage 6).
- Separation of theme preferences and explicit user overrides, including the known preference mutations (Stage 7).
- Theme settings UI and import/export (Stage 8).
- Full font/image/SVG asset processing and theme management (Stage 9).
- Release packaging and installed-artifact discovery validation (Stage 12).

The current adapter has focused Rust tests, including a test that loads and adapts both variants of all four bundled themes. Those tests have not been executed in this environment because `cargo` and `rustc` are unavailable. No Windows/Linux compilation or interactive visual comparison is claimed.
