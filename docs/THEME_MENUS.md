# Shared menu system

## Scope

`src/app/ui/menus.rs` centralizes menu construction and popup appearance while retaining egui's native popup, menu-button, submenu, button, checkbox, and separator widgets. Keyboard traversal, pointer semantics, focus, accessibility metadata, submenu state, and menu closing remain owned by egui.

The shared layer is used by the viewer's context menus and desktop menu-bar dropdowns. Menu actions remain in their existing application call sites; command dispatch, conditional visibility, `ui.close()` behavior, and side effects are not moved into the theme system.

## Shared API

`AppMenu` provides:

| Method | Purpose |
|---|---|
| `context_menu` | Pointer-anchored native context popup with shared frame and style. |
| `menu_button` | Standard desktop menu-bar trigger and popup. |
| `submenu` | Native hover-open submenu using shared `MenuConfig`. |
| `item` | Enabled command. |
| `item_enabled` | Visible command with independent enabled/disabled state. |
| `item_selected` | Command with selected state. |
| `item_enabled_selected` | Command with both enabled and selected state. |
| `item_with_shortcut` / `item_with_shortcut_enabled` | Single focusable command with separately styled shortcut suffix. |
| `toggle` | Native checkbox/toggle menu item. |
| `icon_item` | Cached-SVG icon and label command. |
| `icon_action` | Square icon-only action used in the main image context-menu action strip. |
| `separator` / `label` | Shared menu separator and non-interactive label helpers. |

## Theme integration

The menu layer consumes cached `ThemePaintTokens`; it does not read TOML, resolve asset paths, or access the filesystem while rendering. The adapter resolves the active variant into `ThemeMenuMetrics` once when a theme is prepared/applied.

Both Light and Dark variants may define a `[light.menus]` or `[dark.menus]` table. The schema-v2 table supports:

| Property | Meaning | Validation range |
|---|---|---:|
| `item_min_height` | Minimum menu command/toggle row height | 1–128 |
| `horizontal_padding` | Horizontal padding applied to menu buttons | 0–64 |
| `item_spacing` | X and Y menu item spacing | 0–32 |
| `popup_margin` | Popup frame inner margin; integer because egui's `Margin::same` uses integer points | 0–32 |
| `submenu_gap` | Gap between a menu and its submenu | 0–32 |
| `icon_size` | Icon raster display size in menu items/actions | 1–64 |
| `icon_action_size` | Minimum square hitbox for icon-only menu actions | 1–128; must be at least `icon_size` |
| `border_stroke` | Solid popup outer-border width | 0–8 |
| `bevel_stroke` | Each classic bevel edge width | 0–8 |
| `separator_stroke` | Menu separator line width | 0–8 |

All values except `popup_margin` accept finite TOML integers or floats. A `[variant.menus]` table may be partial; omitted keys receive compatibility defaults. New or updated schema-v2 themes should declare all ten keys in both variants so their appearance is explicit and reproducible. Schema-v1 themes keep their original allowed-key contract and receive the same compatibility defaults internally; they do not need to be edited.

The current defaults preserve the pre-migration appearance: item height `24`, horizontal padding `8`, item spacing `0`, popup margin `5`, submenu gap `2`, icon size `16`, icon-action size `34`, and all three stroke widths `1`.

### Stroke responsibilities

These values are deliberately independent:

- `border_stroke` controls only the popup's solid outer border and the solid fallback for a requested bevel without a bevel palette.
- `bevel_stroke` controls the classic outer/inner bevel lines.
- `separator_stroke` controls menu separators when a separator color is configured.
- Text and icon foreground strokes preserve egui's text-styling widths. The popup border width is never reused for text or icon rendering.

The menu's visual family and colors remain separately controlled by `context_menus.style`, `context_menus.border_style`, the context-menu color roles, and the optional `bevel` palette.

- **Standard:** retains the normal popup shadow and configured border.
- **Flat:** removes the popup shadow and, when the border policy is inherited, removes the border.
- **Classic:** removes the popup shadow and supports the double-line bevel using the theme's existing bevel palette.
- **Beveled border fallback:** if a theme requests a bevel but does not provide a bevel palette, the configured border color (or palette border) is used as a single solid outline.
- **Inherited borders:** `inherit` preserves the active window stroke for Standard and Classic popups; Flat removes the inherited stroke. An explicit `none`, `solid`, or `beveled` border policy takes precedence for any popup style.

## Migrated call sites

### Context menus

| Source file | Menu(s) |
|---|---|
| `src/app/workspace/entry_context.rs` | Main viewer image-entry context menu, including its horizontal icon-action strip. |
| `src/app/workspace/masonry_group.rs` | Masonry entry selection/action context menu. |
| `src/app/workspace/compare.rs` | Compare-pane context menu and empty-split context menu. |
| `src/app/queues/ui/thumbnail_card.rs` | Queue/archive thumbnail context menus. |
| `src/app/queues/sidebar.rs` | Queue/sidebar item context menu. |
| `src/app/ui/welcome_ui.rs` | Home/recent-item context menu. |
| `src/app/ui/overlay/title_bar.rs` | Custom-titlebar system/window context menu. |

### Desktop menu bar

`src/app/ui/desktop_menu_bar.rs` uses `AppMenu::menu_button` for File, Edit, View, Queue, Favorites, Debug, and Help. Enabled states, the Queue repeat checkbox, separators, descriptive labels, selected states, and visible keyboard-shortcut suffixes use the common helpers.

## Deliberate exceptions and boundaries

- **Hamburger command panel:** `src/app/ui/hamburger_ui.rs` remains a custom anchored overlay panel, not a `Response::context_menu` or `MenuButton`. It has its own toolbar-frame geometry, outside-click handling, compact action layout, and custom row painting. It is not automatically converted into a popup menu by this migration.
- **Compare workspace controls:** Pan/Zoom/anchor checkboxes and other controls are part of the Compare toolbar, not popup-menu items.
- **Queue sidebar separators and labels:** separators and labels in the persistent sidebar are normal layout controls, not popup-menu contents.
- **Welcome-page footer:** its separator and tip label are normal page content, not menu content.
- **Submenus:** existing audited menus are flat; `AppMenu::submenu` is available for future real hierarchical menus and retains egui's native submenu state machine.
- **Custom titlebar caption buttons, ordinary application buttons, and specialized navigation controls:** remain owned by their respective controls, not converted into menu items.

## Placement, alignment, and sizing behavior

Context menus remain pointer-anchored. Desktop menu-bar dropdowns remain attached to their trigger buttons. Egui handles popup placement and edge-aware positioning; submenu placement uses the active theme's `submenu_gap`. Native menu layouts remain vertically stacked and dynamically sized to their content. The main image context menu retains its existing horizontal icon-action strip above the vertical commands. No fixed desktop coordinates or hand-written popup collision logic were introduced.

## Verification still required

- Run Rust formatting, compilation, the complete Rust test suite, and Windows/Linux builds in a toolchain-equipped environment.
- Visually compare standard, flat, and classic popup styles across all four bundled themes and both appearance variants.
- Test keyboard-only opening, arrow-key navigation, Enter/Space activation, Escape closing, focus return, disabled items, toggles, selected items, icon-only accessible names, and popup placement near screen edges.
- Review whether the custom hamburger command panel should later use the same presentation tokens and menu-item renderer while retaining its custom overlay geometry.

No menu action or application feature was intentionally removed by Stage 3.
