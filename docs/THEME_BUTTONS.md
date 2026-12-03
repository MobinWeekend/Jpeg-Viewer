# Reusable Button System

**Migration stage:** Stage 5 — reusable button system  
**Status:** PARTIALLY COMPLETE  
**Date:** 2026-12-02

## 1. Ownership and design

`src/app/ui/buttons.rs` provides the shared `AppButton` widget and small helper functions. It is an application-owned wrapper around `egui::Button`, not a serialized UI description and not a theme-file feature.

The widget delegates pointer interaction, keyboard activation, focus, selected-state rendering, disabled behavior, and the base widget painting to egui. It does not hand-paint an independent button state machine. This preserves egui's standard button interaction semantics while allowing JPEG Viewer to centralize application sizing and consume the active theme's cached button corner radius.

### AppButton API

- `AppButton::new(label)` — text button.
- `.icon(SvgIcon)` — adds a cached, theme-tinted application SVG before the label.
- `AppButton::icon_only(icon, accessible_name)` — icon-only button; the semantic name is mandatory.
- `.enabled(bool)` — disabled state without removing the widget.
- `.selected(bool)` — selectable/toggle state through egui's native button support.
- `.accessible_name(name)` — explicit accessible name for symbolic or abbreviated labels.
- `.tooltip(text)` — hover help.
- `.frame(bool)` — framed or frameless appearance while retaining button interaction.
- `.compact()` — compact sizing class.
- `.min_size(Vec2)` — minimum logical-pixel size.
- `.width_multiplier(f32)`, `.height_multiplier(f32)`, `.size_multiplier(width, height)` — sizing relative to the application button size.

Convenience functions are exported from `app::ui`:

- `button(ui, label)`
- `small_button(ui, label)`
- `small_icon_button(ui, icon, accessible_name)`

The icon-only constructor retains its built-in width multiplier; the compact icon helper deliberately replaces it with the compact icon-only multiplier.

## 2. Sizing and theme behavior

Sizing remains application-owned in `src/app/constants.rs`:

- `BTN_GSIZE`
- `BTN_STANDARD_HEIGHT_MULTIPLIER`
- `BTN_COMPACT_HEIGHT_MULTIPLIER`
- `BTN_COMPACT_PADDING_MULTIPLIER`
- `BTN_TOUCH_TARGET_MULTIPLIER`
- `BTN_ICON_SIZE_MULTIPLIER` and `BTN_HOME_SHORTCUT_ICON_SIZE_MULTIPLIER`
- `BTN_ICON_ONLY_WIDTH_MULTIPLIER`
- `BTN_COMPACT_ICON_ONLY_WIDTH_MULTIPLIER`
- `BTN_HOME_SHORTCUT_WIDTH_MULTIPLIER` / `BTN_HOME_SHORTCUT_HEIGHT_MULTIPLIER`
- Hamburger-icon width/height multipliers
- Edit-action width/height multipliers and icon-only size
- Settings copy-button width bounds and height multiplier
- Settings icon-action icon size, icon/label gap, horizontal padding, and minimum height
- Metadata button minimum width and height

The component combines the global size and display/text scale with the chosen sizing class, then takes the maximum of the policy height, egui's natural text/padding height, and an explicitly requested minimum. Compact buttons use a scoped reduction of egui button padding so small icon controls do not inherit standard-button hitbox width. Width multipliers are minimum widths; content can still request more space. Multipliers and explicit dimensions are sanitized to finite, bounded values.

When a resolved external theme has been applied, the widget reads `button_corner_radius` from cached `ThemePaintTokens`. It does not parse a theme file or reconstruct a style during rendering. Until the external theme is activated by the application runtime, it naturally uses the current egui profile's button appearance.

SVG images use the existing icon texture cache via `svg_icon_texture`; individual AppButton instances do not read or decode icon files themselves.

## 3. Migrated controls

The following ordinary controls now use `AppButton`, `button`, `small_button`, or `small_icon_button`:

| Area | Migrated controls |
|---|---|
| Home | Existing `ViewerApp::button_icon` is now a thin AppButton adapter; Home shortcut dimensions and original 1.1 × `BTN_GSIZE` icon size remain expressed through centralized multipliers. |
| Settings | Ordinary actions, reset/cache/window actions, icon-and-label Settings actions, settings-folder action, updater/download actions, search clear, and copy-image/copy-path actions. |
| Editing | Icon-and-label actions and icon-only editing actions; custom pointer-painted button interaction was removed. Section-heading icons remain noninteractive decoration. |
| Error/recovery UI | Open another folder, dismiss, retry, and skip actions. |
| Viewer overlays | Toolbar actions, rename warning actions, inspection close action, and metadata copy/dismiss actions. |
| Pop-out | Open, save/load preset, and ordinary sidebar actions. |
| Queues | Ordinary sidebar actions and compact move/remove controls. Browse/Queue/Info tab selection uses AppButton's selected state. |
| Compare/workspace | The desktop Compare command, ordinary pane actions, anchor controls, selection actions, file-operation actions, session actions, and retry/add-image actions. Context-menu entries remain for Stage 6. |
| Hamburger toolbar | Share, zoom/fit, fullscreen, and pin actions use the shared icon-only component, including disabled/selected states. |
| Debug | Ordinary diagnostic actions and the debug section selector. |

`ViewerApp::button_icon` is retained to avoid an unnecessary Home API rewrite; it no longer implements its own pointer handling or painting. The previous Home shortcut-specific 120 ms hover-fill interpolation is not currently reproduced: AppButton uses egui's native instantaneous hover/pressed visuals. This is a known visual behavior difference and remains work in progress rather than a claimed parity result.

## 4. Deliberate exceptions and remaining audit items

These controls are not ordinary action buttons and should not be mechanically converted just to eliminate every `Sense::click` or `Button` occurrence.

### Context menus — Stage 6

Menu entries keep menu-specific focus, placement, submenu, shortcut, and keyboard semantics. Direct menu button calls remain in:

- `src/app/ui/desktop_menu_bar.rs`
- `src/app/queues/ui/thumbnail_card.rs`
- `src/app/queues/sidebar.rs`
- Context-menu closures in `src/app/workspace/compare.rs` and `src/app/workspace/masonry_group.rs`
- The hamburger menu-row helper in `src/app/ui/hamburger_ui.rs`
- `src/app/workspace/entry_context.rs`

These are Stage 6 work, not missed ordinary-button call sites.

### Specialized controls

- `src/app/ui/navigation_ui.rs`: previous/next, zoom, slideshow, and navigation controls have dedicated layout and profile-specific behavior.
- `src/app/ui/overlay/title_bar.rs`, `src/app/ui/help_window.rs`, and `src/app/queues/sidebar.rs`: native-window close/maximize/restore or titlebar/tab close controls have window/tab-specific hit regions and behavior.
- `src/app/ui/masonry_icon.rs`: Masonry's icon and flat/titlebar button presentations use a dedicated glyph and geometry; this remains a specialized control family for review rather than silently losing its visual treatment.
- `src/app/queues/sidebar.rs`: the Favorites tab's narrow adaptive icon/label layout remains custom; the Browse, Queue, and Info selectable buttons now use AppButton.
- `src/app/settings_menu/mod.rs`: accordion section headers, vertical Settings navigation, and multi-line search-result navigation rows are disclosure/navigation controls rather than ordinary action buttons.
- `src/app/ui/debug_window.rs`: the selected debug page is navigational tab state; it now uses AppButton selected state but remains part of its own tab layout.
- `src/app/ui/welcome_ui.rs`: Home shortcut cards combine drag-and-drop, selection, context menus, and hover animation; the overlaid remove-pin affordance belongs to that card composition.
- `src/app/queues/ui/thumbnail_card.rs` and compare panes: thumbnail/image cards support click-and-drag payloads and context actions.
- `src/app/popout/hover_controls.rs`: pop-out controls are absolute-positioned translucent overlays over a moving/floating window; their placement and contrast treatment are specialized.
- `src/app/ui/overlay/mod.rs` and `src/app/ui/helpers.rs`: drawer handles and window drag regions are navigation/window affordances, not ordinary buttons.
- `src/app/ui/help_window.rs`: external project/social destinations are links and retain link styling/URL behavior.

This inventory is not a claim that every specialized control is permanently exempt. Each has a reason for remaining separate in Stage 5; a later focused stage can consolidate a family if the required semantics and appearance can be preserved.

## 5. Tests and verification

Two unit tests are included in `src/app/ui/buttons.rs` for finite/bounded width multipliers and dimensions. They are source tests only until run with Cargo.

Static review confirms remaining `ui.button` / `ui.small_button` calls are menu entries in the files listed above. Remaining direct `egui::Button` uses are menu entries, navigation/window/link/card controls, or specialized widget implementations listed in section 4. The AppButton call sites do not add dependencies.

Rust formatting, compilation, unit tests, Windows/Linux builds, keyboard-focus checks, and visual comparisons remain unverified in this environment because `cargo`, `rustc`, and `rustfmt` are unavailable.

## 6. Deferred work

- Stage 6: common context-menu construction and styling while retaining menu semantics.
- Stage 7: preference/capability precedence and the known theme-selection preference mutations.
- Stage 8 onward: Settings theme management, assets, packaging, and complete runtime activation.
- A future audit should revisit specialized Masonry/tab/window/overlay controls and convert only when their unique behavior can be preserved.
