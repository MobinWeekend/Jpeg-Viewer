# Shared menu system

## Scope and status

Stage 6 introduces `src/app/ui/menus.rs` as the shared menu-construction and appearance layer. It does not replace egui's menu implementation with a custom interaction engine. It wraps egui's native popup, menu-button, submenu, button, checkbox, and separator widgets so keyboard traversal, pointer semantics, focus, accessibility metadata, submenu state, and menu closing remain owned by egui.

The shared layer is used by **10 context-menu call sites** and **7 desktop menu-bar dropdowns**. All ordinary command entries at those sites use `AppMenu` helpers. Stage 6 is **PARTIALLY COMPLETE** because Cargo formatting, compilation, Rust tests, and interactive visual checks could not be run in this environment.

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

Menu actions continue to be handled by the existing application call sites. Existing `ui.close()` calls, command dispatch, conditional visibility, and command side effects were retained.

## Theme integration

The menu layer consumes the cached `ThemePaintTokens` produced by the Stage 4 adapter. It does not read TOML, resolve asset paths, or access the filesystem while rendering.

The adapter exposes the theme's context-menu style (`standard`, `flat`, or `classic`), border policy (`inherit`, `none`, `solid`, or `beveled`), popup background/foreground/border/separator, item hover and selected colors, disabled foreground, shortcut foreground, and semantic corner radius.

- **Standard:** retains the normal popup shadow and configured border.
- **Flat:** removes the popup shadow and, when the border policy is inherited, removes the border.
- **Classic:** removes the popup shadow and supports the double-line bevel using the theme's existing bevel palette.
- **Beveled border fallback:** the border policy is independent of the overall popup style. If a theme requests a bevel but does not provide a bevel palette, the configured border color (or application palette border) is used as a single solid outline rather than leaving the popup borderless.
- **Inherited borders:** `inherit` preserves the active window stroke for Standard and Classic popups; Flat removes the inherited stroke. An explicit `none`, `solid`, or `beveled` border policy takes precedence for any popup style.
- **Win98:** retains square corners, classic style, and the light/dark theme bevel palettes.

The native desktop dropdowns get the same scoped style through `MenuConfig`. Context menus additionally supply an explicit `Frame` so pointer-anchored popups use the resolved background, stroke, corner, and shadow values consistently.

## Centralized geometry

Menu geometry values live in `src/app/constants.rs`, not in individual theme files:

- `MENU_ITEM_MIN_HEIGHT`
- `MENU_HORIZONTAL_PADDING`
- `MENU_POPUP_MARGIN`
- `MENU_ITEM_SPACING`
- `MENU_SUBMENU_GAP`
- `MENU_ICON_SIZE`
- `MENU_ICON_ACTION_SIZE`
- `MENU_BORDER_STROKE`
- `MENU_BEVEL_STROKE`

Themes may change the menu's visual colors, shape token, and border family; they do not supply arbitrary physical item dimensions.

## Migrated call sites

### Context menus

| Source file | Menu(s) |
|---|---|
| `src/app/workspace/entry_context.rs` | Main viewer image-entry context menu. Its horizontal icon action strip and vertical action list both use shared icon-menu helpers. |
| `src/app/workspace/masonry_group.rs` | Masonry entry selection/action context menu. |
| `src/app/workspace/compare.rs` | Compare-pane context menu and empty-split context menu. |
| `src/app/queues/ui/thumbnail_card.rs` | Three queue/archive thumbnail context menus. |
| `src/app/queues/sidebar.rs` | Queue/sidebar item context menu. |
| `src/app/ui/welcome_ui.rs` | Home/recent-item context menu. |
| `src/app/ui/overlay/title_bar.rs` | Custom-titlebar system/window context menu. |

These add up to ten `AppMenu::context_menu` call sites.

### Desktop menu bar

`src/app/ui/desktop_menu_bar.rs` now uses `AppMenu::menu_button` for File, Edit, View, Queue, Favorites, Debug, and Help. Enabled states, the Queue repeat checkbox, separators, descriptive labels, selected states, and visible keyboard-shortcut suffixes use the common helpers.

## Deliberate exceptions and boundaries

- **Hamburger command panel:** `src/app/ui/hamburger_ui.rs` remains a custom anchored overlay panel, not a `Response::context_menu` or `MenuButton`. It has its own toolbar-frame geometry, outside-click handling, compact action layout, and custom row painting. It was not silently recast as a context menu in this stage. Its action rows are a candidate for a separate follow-up shared-panel migration if the hamburger is later brought under the same menu presentation system.
- **Compare workspace controls:** its Pan/Zoom/anchor checkboxes and other controls are part of the Compare toolbar, not popup-menu items, so their normal workspace semantics remain unchanged.
- **Queue sidebar separators and labels:** separators and labels in the persistent sidebar are normal layout controls, not popup-menu contents.
- **Welcome-page footer:** its separator and tip label are normal page content, not menu content.
- **Submenus:** the existing audited menus are flat; no existing nested submenu was found to migrate. `AppMenu::submenu` is available for future hierarchical menus and retains egui's native submenu state machine.
- **Custom titlebar caption buttons, ordinary application buttons, and specialized navigation controls:** remain owned by their respective controls, not converted into menu items.

## Placement, alignment, and sizing behavior

Context menus remain pointer-anchored. Desktop menu-bar dropdowns remain attached to their trigger buttons. Egui handles popup placement and edge-aware positioning; submenu placement uses the shared `MENU_SUBMENU_GAP`. Native menu layouts remain vertically stacked and dynamically sized to their content. The main image context menu retains its existing horizontal icon-action strip above the vertical commands. No fixed desktop coordinates or hand-written popup collision logic were introduced.

## Remaining work

- Run Rust formatting, compilation, the complete Rust test suite, and Windows/Linux builds in a toolchain-equipped environment.
- Visually compare standard, flat, and classic popup styles across all four bundled themes and both appearance variants.
- Test keyboard-only opening, arrow-key navigation, Enter/Space activation, Escape closing, focus return, disabled items, toggles, selected items, icon-only accessible names, and popup placement near screen edges.
- Review whether the custom hamburger command panel should later use the same presentation tokens and menu-item renderer while retaining its custom overlay geometry.
- Add actual nested submenu examples only when a genuine application hierarchy requires one; do not introduce nesting merely to exercise the API.

No menu action or application feature was intentionally removed by this stage.
