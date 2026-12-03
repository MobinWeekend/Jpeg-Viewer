> **Historical audit (pre-migration).** This document records the source-to-theme extraction inventory before the staged geometry/rendering migration. Statements that say TOML is not loaded, numeric radii remain application-owned, or profile-specific rendering is still active describe that earlier snapshot and are not current implementation guidance. For the current architecture and remaining verification, see [the migration progress tracker](../THEME_MIGRATION_PROGRESS.md), [the theme schema](THEME_SCHEMA.md), and [the adapter guide](THEME_ADAPTER.md).

# JPEG Viewer Theme Extraction — Stage 2

**Status:** PARTIALLY COMPLETE  
**Schema:** v1 (`docs/THEME_SCHEMA.md`)  
**Runtime status:** Existing Rust profile implementation remains active; the TOML files are not loaded by the application yet.

## 1. Extracted bundled themes

Four dual-variant TOML definitions have been created:

| Theme ID / directory | Existing Rust profile | Automatic selection | Light + dark data |
|---|---|---|---|
| `jpeg-viewer` | `native` | Fallback on non-COSMIC/GNOME desktops | Yes |
| `cosmic` | `cosmic` | Detected COSMIC desktop | Yes |
| `gnome` | `gnome` | Detected GNOME desktop | Yes |
| `win98` | `win98` | Not automatically selected | Yes |

The `native` Rust profile is intentionally stored with the stable theme ID `jpeg-viewer`. The semantic corner values distinguish native widget rounding, the slightly tighter GNOME treatment, and classic square Win98 geometry; exact pixel radii remain in the application adapter. The `auto` setting is not a fifth theme: it remains an application-owned desktop-detection policy that resolves to one of the four definitions.

Each theme is stored at `themes/<id>/theme.toml`. None currently needs external asset files. The definitions include metadata, capabilities, preferences, common shape/density choices, light and dark semantic palettes, widget/button/menu styles, titlebar and desktop-menu styles, toolbar and tab styles, window shadows, bevel colors where applicable, font-family hints, and supported opacity values.

## 2. Source-to-theme extraction map

| Theme data | Existing source | Extracted representation |
|---|---|---|
| Base palette, semantic colors, accent fallback colors, per-profile palette overrides | `src/ui_theme/style.rs:10-220,222-429` | `[light.colors]` and `[dark.colors]` in all four files |
| Window/popup shadow values and profile radius selection | `src/ui_theme/style.rs:185-220,222-429` | `[variant.shadows]`, `[variant.windows]`, `[variant.geometry]`, `[common]` |
| Profile density/shape family | `src/ui_theme/style.rs:322-428` | `common.density`, `corner_style`, `window_corner_style`, plus variant geometry |
| Classic Windows 98 raised/sunken four-color bevel | `src/ui_theme/backdrop.rs:140-203` | `[light.bevel]` and `[dark.bevel]` in `win98/theme.toml` |
| Bordered slider and classic-vs-animated switch appearance | `src/ui_theme/controls.rs:44-135` | `[variant.widgets]` with `slider_style` and `switch_style`; shared animated switch implementation remains Rust-owned |
| Automatic desktop placement, menu-bar, navigation-hide, titlebar-navigation, and Win98 dial-up defaults | `src/ui_theme/profiles.rs:44-78`, `src/app/settings_menu/look.rs:35-46,81-92,126-224`, `src/settings/mod.rs:241-245,282-285,358-361` | `[preferences]`; appearance mode is deliberately absent |
| Host font families and profile fallback hints | `src/ui_theme/platform.rs:35-235` | `[variant.fonts]` names for COSMIC, GNOME, and Win98; host font discovery remains application/platform-owned |
| Custom titlebar alpha per profile and close-hover red | `src/app/ui/overlay/title_bar.rs:40-128,462-534` | `effects.titlebar_opacity` and `titlebar.colors.caption_close_hover` |
| Desktop menu bar Win98 surface, text, hover/open colors, square state geometry and no shadow | `src/app/ui/desktop_menu_bar.rs:30-45,93-232` | `desktop_menu_bar.style` and Win98 `[variant.desktop_menu_bar.colors]`; accent-derived hover colors are resolved in Rust; dynamic main-view background remains a user setting |
| Toolbar panel, corner, border, shadow and normal/compact backdrop alpha | `src/app/ui/overlay/toolbar.rs:5-86,298-315,722-742` | `[variant.toolbar]` and `effects.toolbar_opacity` / `toolbar_opacity_compact` |
| Workspace tab radius family and selection-state color source | `src/app/workspace/tabs.rs:1007-1014,1128-1145` | `[variant.tabs]`; native 7 px radius maps to `subtle`, COSMIC/GNOME 9 px radius maps to `rounded`, and Win98 zero radius maps to `square`. Active/hover colors remain derived from resolved selection and widget visuals. Exact radii remain in Rust. |
| Masonry dock radius and profile-dependent border presence | `src/app/workspace/masonry.rs:488-509` | `[variant.masonry_dock]` records floating/classic style, corner family and inherited/absent border; exact radius and layout dimensions remain application-owned |
| File/editing/popout sidebar surface source | `src/app/queues/sidebar.rs:218-230`, `src/app/ui/editing.rs:506-519`, `src/app/ui/central_panel.rs:94-109` | `[variant.sidebar].background_source` records `main_view` for native/COSMIC/GNOME and `panel` for Win98, while preserving user canvas settings |
| Custom titlebar caption-button geometry/style family | `src/app/ui/overlay/title_bar.rs:40-48,462-535` | `titlebar.caption_button_style` distinguishes the integrated modern controls from square classic Win98 controls; exact hit-target sizes and icon dimensions remain application sizing |
| Win98 system-mode custom titlebar fallback surface | `src/ui_theme/backdrop.rs:35-44` | Win98 `[variant.titlebar.colors].background = "#000080"`; user-selected main-view/accent titlebar color modes still take precedence |
| Custom bordered slider rail outline | `src/ui_theme/controls.rs:44-78` | `[variant.widgets.colors].slider_rail_border` records the light/dark rail outline (`#70767E` / `#8E949C`) independently of widget-state fills |
| Custom window resize-frame border input | `src/app/ui/overlay/mod.rs:249-263`, `src/app/ui/overlay/resize_handles.rs:105-133` | Not extracted as a theme value: `resize_handles.rs` applies `FRAME_STROKE_ALPHA = 0`, so the profile-specific color is currently invisible. The square-vs-rounded frame shape is covered by the semantic window corner token. |

## 3. Values retained as application/platform behavior

The TOML files intentionally do not attempt to convert application logic into data. These items remain Rust-owned and must be preserved by the later loader/adapter and preference work:

- **Desktop detection:** `platform.rs` detects COSMIC and GNOME; all other desktops resolve to the native profile. This is the `auto` policy, not theme data.
- **Dynamic accent resolution:** the user may select a manual accent or `auto`. Automatic behavior can read GNOME's accent setting or COSMIC's per-mode theme config. The accent strings/RGB values in TOML are fallback theme accents, not permission to override a manual user accent or a detected host accent.
- **Color derivation and contrast:** `colors.rs` and `style.rs` blend/tint/darken the active accent, resolve foreground contrast, and make colors accessible after transparency. Those formulas are algorithms and stay in Rust.
- **User-controlled canvas and titlebar backgrounds:** the main-view background, titlebar color mode, and main-view opacity are independent settings. The titlebar's actual surface can therefore differ from the palette's panel color. `titlebar_opacity` and the optional theme titlebar fallback background are used only when the user has not selected a main-view or main-accent titlebar color mode.
- **Backdrop support and gates:** OS/DE blur availability, COSMIC frosted-window preferences, fullscreen suppression, native Wayland/Windows/macOS integration, and reduced-capability fallbacks remain application/platform services. Win98 continues to suppress glass by design.
- **Layout and sizing:** toolbar anchors, compact breakpoints, titlebar/window-control dimensions, menu row heights, tab widths, Masonry dock padding, and other raw dimensions are not theme data. The schema deliberately excludes raw layout values; the centralized sizing system and application layout code must resolve semantic density/shape tokens.
- **Tab and selection rendering:** tab state fill is sourced from `visuals.selection` and hovered/inactive widget states, not from four independent static tab palettes. The new tab shape token records the profile-specific corner family.
- **Win98 dial-up reveal:** the theme may request its existing default preference, but strip reveal scheduling, timing, decoding, and rendering remain the application's feature implementation.
- **Custom control algorithms:** the switch spring, slider painting, button/menu interaction, focus, keyboard navigation, and accessibility behavior remain implemented in Rust.

## 4. Important Stage 1 schema corrections

Extraction uncovered three missing details in the original v1 schema draft. They have been added to `docs/THEME_SCHEMA.md` and are represented in the new theme files:

1. `code_background` is a distinct source palette value (`visuals.code_bg_color`) and cannot always be derived from the semantic surface roles.
2. `caption_close_hover` records the custom titlebar Close-button hover color (`#C42B1C`).
3. `toolbar_opacity_compact` records the different compact toolbar alpha where the source profile changes it (native 202/255, COSMIC 208/255, GNOME 202/255). `toolbar_opacity` remains the normal-width value.

The schema is still v1; these additions refine the v1 design before any parser or loader exists. Stage 2 also adds `caption_button_style`, the Win98 titlebar fallback `background`, and `widgets.colors.slider_rail_border` after tracing their source call sites. They do not require a runtime compatibility migration yet.

## 5. Known precision and migration limitations

- The current `egui` palette uses accent-dependent formulas for selection/hover/pressed states. Where a color cannot be represented without hard-coding the current user accent, the theme stores the semantic accent and relevant style token; the adapter must re-run the existing formula rather than pin a default color.
- The current titlebar background is user-setting-dependent. The theme records its visual style and profile opacity; Win98 additionally supplies `#000080` only as the system-titlebar fallback. User-selected main-view or accent titlebar color modes take precedence.
- COSMIC and GNOME toolbar strokes inherit the active noninteractive widget border. The theme records the profile border role; it does not duplicate a second palette.
- Font families in the files are host-font hints. The current platform layer first tries generic system families and then profile-specific families; this lookup order must not be changed inadvertently by the later adapter. No font files are bundled because the present profiles use system fonts and the built-in Noto Emoji asset.
- The residual profile branches have been inventoried. `src/app/ui/overlay/title_bar.rs` retains layout-only profile decisions (caption button target dimensions and panel margins) after the titlebar/caption style family, opacity, and close-hover color are represented. `src/app/ui/overlay/toolbar.rs`, `src/app/ui/desktop_menu_bar.rs`, `src/app/workspace/tabs.rs`, and `src/app/workspace/masonry.rs` retain responsive placement, margins, row sizing, and shape-to-pixel mapping; their semantic surface/style tokens are represented in the theme files. `src/app/ui/helpers.rs`, `src/app/ui/navigation_ui.rs`, `src/app/ui/error_ui.rs`, `src/app/ui/overlay/rename_warning.rs`, and `src/app/ui/overlay/mod.rs` use shared widget/button/window/bevel roles already described by the theme model. `src/app/ui/overlay/resize_handles.rs` retains hit-target geometry and the square-vs-rounded frame shape, represented by `geometry.window_corner_style`; the selected Win98 frame-border color is not a theme token because `FRAME_STROKE_ALPHA` is zero and makes that stroke fully transparent. `src/app/queues/sidebar.rs`, `src/app/ui/editing.rs`, and `src/app/ui/central_panel.rs` consume the extracted sidebar surface source and semantic text/widget colors; their scrolling and sizing are application behavior.
- Remaining profile checks in `src/app/window_sizing.rs` and `src/app/settings_menu/viewing.rs` choose fit-to-window padding and image-edge spacing (76/64 pt top lanes). These are layout defaults and remain application-owned, not literal theme dimensions. `src/app/navigation.rs` and `src/app/ui/central_panel.rs` gate the Win98 dial-up feature; capability/preference metadata records only whether the theme requests that existing feature. `src/app/settings_menu/general.rs` changes the accent selector's descriptive label for Win98, not theme behavior. `src/app/ui/welcome_ui.rs` duplicates the titlebar opacity choice and should consume the same resolved titlebar effect after adapter integration.
- `src/ui_theme/style.rs` still contains profile branches for desktop accent selection, surface/spacing mapping, and Win98 state-color contrast. Those are respectively platform/user policy, density/shape adapter behavior, and color derivation algorithms; they are not static values to duplicate as separate literal colors. `src/ui_theme/platform.rs` retains host desktop/font discovery. `src/ui_theme/backdrop.rs` retains compositor and fullscreen gates plus the bevel painting algorithm; the bevel colors and Win98 system titlebar fallback are theme data. `src/ui_theme/controls.rs` retains slider/switch interaction and painting algorithms; the rail color is now represented as a theme value.
- The full static profile audit is documented, but runtime replacement is intentionally deferred. Existing Rust branches remain the active implementation until the loader and adapter are available; Stage 4 must replace only the pure appearance branches and preserve the application-owned layout, platform, and feature logic.

## 6. Residual profile-branch inventory and ownership

A repository-wide search of `current_look_profile`, resolved profile strings, and explicit `win98`/`cosmic`/`gnome` branches was reviewed after extraction. The remaining call sites are not all missing theme values; the table below records where each profile dependency belongs.

| Source location | Profile-dependent use | Ownership after extraction |
|---|---|---|
| `src/ui_theme/profiles.rs:5-128` | Resolves manual/automatic profile, toolbar placement, automatic navigation hiding, and caches COSMIC frosted preference | Application/platform policy. Stable theme IDs will replace the visual-profile string as the lookup key; `auto` remains a separate application policy. |
| `src/ui_theme/style.rs:27-590` | Accent fallback, palettes, widget state fills, radii, spacing, blur alpha, contrast and text foreground | Base palette/opacity/shape/density tokens are represented in TOML. Accent discovery, derived states, accessibility contrast, and the adapter mapping remain Rust algorithms. |
| `src/ui_theme/platform.rs:24-337` | Desktop detection, host font preference lookup, GNOME accent and COSMIC theme/frosted detection | Platform integration. Font-family fallback hints are extracted; live host settings and font discovery remain Rust-owned. |
| `src/ui_theme/backdrop.rs:35-203` | Win98 system titlebar fallback, blur gates, four-color bevel painting | Fallback color and bevel palette are theme data. User titlebar color mode, compositor availability, fullscreen suppression, native backdrop API, and bevel drawing remain application/platform behavior. |
| `src/ui_theme/controls.rs:44-135` | Bordered slider and standard/classic switch appearance | Slider/switch styles and slider rail border are in the theme; input semantics, painting algorithm, and switch motion remain Rust-owned. |
| `src/app/settings_menu/look.rs:35-224`, `src/settings/mod.rs:234-360` | Applies defaults and persisted profile-related preferences | Configuration and preference policy. The two known accidental preference mutations remain explicitly deferred to Stage 7. |
| `src/app/settings_menu/general.rs:369-396` | Changes the automatic-accent option label for Win98 | Settings presentation text only; not a theme feature or palette value. |
| `src/app/settings_menu/viewing.rs:9-35,175-205`, `src/app/window_sizing.rs:95-103,210-225` | Per-profile default image padding and fit-to-window padding rules | Layout/application policy. Existing values (76 pt Win98, 64 pt COSMIC/GNOME top lane) must be preserved through semantic density/layout defaults, not serialized as arbitrary theme dimensions. |
| `src/app/ui/desktop_menu_bar.rs:30-45,96-275` | Menu-bar visibility/placement, dynamic surface background, Win98 widget state colors and square geometry | Menu state colors/style are represented; visibility, main-view background source, panel layout, and keyboard/menu behavior remain application-owned. |
| `src/app/ui/navigation_ui.rs:25-43,583-594` | Win98 raised/sunken toolbar and sidebar buttons | `buttons.style = classic`, bevel colors, and widget palette are theme data; painting and hit testing remain Rust-owned. |
| `src/app/navigation.rs:89-99`, `src/app/ui/central_panel.rs:636-716` | Enables and schedules the Win98 dial-up reveal | Capability/preference metadata records the request; reveal scheduling, animation timing, and image painting remain the existing feature implementation. |
| `src/app/ui/welcome_ui.rs:188-199` | Uses the same profile titlebar opacity on the welcome surface | The opacity value is represented by `effects.titlebar_opacity`; welcome UI should consume the shared resolved value in the later adapter. |
| `src/app/ui/overlay/title_bar.rs:40-128,462-535` | Caption button shape, colors, opacity, classic bevel, and physical control dimensions | Caption style/background/close hover/bevel/opacity are in TOML; hit-target sizes, margins, icon sizes, maximized state, and pointer handling remain Rust-owned. |
| `src/app/ui/overlay/toolbar.rs:10-86,298-742` | Surface alpha, radius, border, shadow, compact mode, content placement, and button arrangement | Surface style/effects/colors are in TOML; responsive breakpoints, padding, anchors, action grouping, and dimensions remain application layout/behavior. |
| `src/app/ui/overlay/mod.rs:94-163,249-263,362-409` | Placement offsets, resize-frame border input (currently zero-alpha), Win98 drawer fill/bevel, popup direction | Sidebar source, palette, and bevel have theme data; the zero-alpha frame stroke has no visible color token, while overlay placement and hit geometry remain Rust-owned. |
| `src/app/ui/overlay/resize_handles.rs:105-133`, `src/app/ui/overlay/rename_warning.rs:18` | Frame corner family and warning surface corner treatment | Semantic window corner family is represented; no frame-border color token is extracted because its current stroke alpha is zero. Resize hit-target dimensions and warning placement remain application-owned. |
| `src/app/workspace/tabs.rs:629-719,1007-1050` | Custom-titlebar tab row/size and strip/chip corner family | Tab shape family is theme data; row/strip dimensions, width calculations, scrolling, and tab interactions remain application-owned. |
| `src/app/workspace/masonry.rs:488-509` | Masonry dock radius and border | `[variant.masonry_dock]`; dock layout, padding, and action behavior remain application-owned. |
| `src/app/ui/hamburger_ui.rs:103-116`, `src/app/ui/helpers.rs:116-145` | Classic button fill/stroke, icon-button radius and hover/pressed states | Shared button/widget styles and semantic shape are theme data; width multipliers, animation algorithm, and interaction behavior remain Rust-owned. |
| `src/app/ui/error_ui.rs:24-113` | Error card and action-button corner family | Window/button shape tokens and palette; error handling/content and fixed content layout remain application-owned. |
| `src/app/queues/sidebar.rs:218-230,694`, `src/app/ui/editing.rs:506-519`, `src/app/ui/central_panel.rs:94-109` | Sidebar fill source and readable label contrast | `[variant.sidebar].background_source`, palette and contrast-resolved widget foregrounds; widths, scrolling, and panel layout remain application-owned. |
| `src/app/ui/debug_window.rs:1694,2770` | Displays the active profile in diagnostics | Diagnostic reporting only; not theme rendering. |
| `src/settings/load.rs`, `src/settings/save.rs`, `src/settings/tests.rs` | Persists/validates profile identifiers and profile-specific padding | Configuration compatibility and tests; no visual painting. |

**Audit conclusion:** the static profile-specific visual choices found in these consumers now have semantic theme representations: palettes, widget/button/menu state colors, component styles, corners, titlebar caption treatment, opacity, bevels, slider rail border, sidebar surface source, Masonry dock style, and the currently visible custom-painted border roles (excluding the fully transparent resize-frame stroke). Remaining profile branches are classified as application/platform policy, layout/sizing, interaction/painting algorithms, user preference handling, or diagnostics. They must not be blindly converted into theme keys.

## 7. Runtime and migration status

The application still selects `native|cosmic|gnome|win98` through its existing Rust string branches. These theme files are extracted definitions for review and the upcoming loader; they are not yet authoritative runtime configuration. No Rust source has been removed or changed, because doing so before a loader and adapter exist would make the application lose its current visual profiles.

**Stage 2 static extraction review:** the repository-wide profile-dependent call sites have been inventoried and classified above. The identified static profile-specific choices are represented by theme fields; values retained in Rust are documented as layout/sizing, platform and user policy, feature implementation, interaction/painting algorithms, or diagnostics. Runtime replacement is intentionally not part of this stage: Stage 3/4 must introduce and verify the loader/adapter before the old Rust palette can be retired. Stage 2 remains PARTIALLY COMPLETE because Rust build checks and interactive light/dark comparisons could not be run in this environment.
