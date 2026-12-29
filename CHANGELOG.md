# Changelog

- Pop-out Ball dragging now delegates native window movement to the compositor to avoid pointer/window-position feedback jitter; physics pauses while dragging and resumes at rest.
- Added shared monitor selection and a manual rotation-angle control in the Pop-out settings deck.
- Pop-out settings frame fills now derive from the active egui theme visuals instead of fixed dark colors.

## Unreleased

### COSMIC and GNOME themes
- Image info button, image counter and the previous/next buttons beside slideshow are off by default; previous/next side buttons are on. Explicit user choices still win.
- Previous / next side buttons are slimmer, sit closer to the edges and no longer jump while the window is resized. Fitted images leave room for them.
- Side buttons sit 8 px from the edges, and the floating toolbar has a gap below the title or menu bar and even spacing.
- Wrapping the window around the image measures the real window chrome for any theme, respects UI scale and the OS frame, and keeps a 72 px monitor edge padding by default.
- One sidebar toggle, placed before the menu button; the sidebar header button and edge handle are gone.
- The Masonry Tags filter is a drop-down like its neighbours.
- Slideshow: the options row is replaced by a pop-up next to Pause (time per photo in seconds, loop, order, motion). Controls fade during playback unless auto-hide is set to Off.
- Fitted images only leave room for navigation that stays on screen. When it auto-hides (user or theme setting, and in fullscreen) no room is reserved.
- A fullscreen toggle follows the zoom controls while the desktop menu bar is enabled.

### Fixed
- The hamburger menu no longer appears alongside the desktop menu bar when the window uses the OS/desktop frame.
- Fitted images stay clear of the floating navigation toolbar.

### Improved
- Space now advances to the next image; P toggles GIF playback and O resets GIF speed to 1×. The Help window and Quick Start shortcut reference use the updated bindings.
- Fullscreen places the sidebar control immediately before the hamburger menu, and the main-view Map button recalculates its measured size after theme/font metric changes.
- Slide transitions now offer Horizontal and Vertical axes. The entry side follows navigation: Next enters from the right/bottom and Previous enters from the left/top, including wrapped next/previous navigation.
- Cyberpunk glitch intensity now scales row displacement, chromatic ghost fragments, scanline accents, and glitch animation speed so the slider has a clear visual effect.
- Dissolve to blocks now uses 1–16px blocks, with the largest-block slider limited to 4–16px. Dithering circles grow from 1px dots to slightly beyond each holding cell so the final reveal has no gaps.
- Migrated legacy fixed Slide directions (left/right/up/down) to the new horizontal/vertical axis setting and advanced the settings schema to 22.

- Fixed mutable-borrow arguments when loading main-view and slideshow navigation-transition parameters.
- Removed unused Dial-up reveal preference re-exports from the `ui_theme` module.

### Added
- Added Masonry multi-select tag filters for Favorites, map data availability, System tags, and configured exclusion headers. Selected tags use AND matching and are saved with workspace tabs.
- Added independent Viewing → Navigation UI elements switches for the side Previous/Next buttons and the Previous/Next buttons beside Slideshow, plus a slideshow options menu for the latter. The slideshow button remains visible when those adjacent buttons are hidden.
- Added double-click zoom-in to the full-size map and a shared map icon/button treatment in Masonry and the main view.
- Added a dedicated Settings → Navigation transitions category with independent transition selectors for manual main-view navigation and automatic slideshow playback.
- Added Fade, Slide, the jittered Windows 98 Dial-up reveal, Cyberpunk glitch, Dissolve to blocks, Dithering gradient fade, Book page flip, and Glass shatter effects, plus Instant and Random choices.
- Added effect-specific controls for 50–2000ms transition duration, slide direction, dial-up strip density, glitch intensity, 4–16px largest dissolve blocks, and dither cell size/gradient direction. Main-view and slideshow parameters are saved independently, including separate Slide and Dithering directions.
- Added deterministic effect selection for Random mode and regression coverage for transition setting persistence and effect resolution.

### Improved
- Manual next/previous navigation now uses its own selected transition profile, while automatic slideshow advances use the separate slideshow profile. The source of an in-flight transition is retained even if slideshow playback is toggled during its animation.
- Moved navigation transition rendering out of `slideshow.rs` into `transition.rs`. The Dial-up reveal retains its Windows 98 high-variance scanline jitter; kbps now controls strip density and the shared duration control limits its runtime like every other effect.
- Large virtual-texture images use an immediate transition fallback because their tile renderer does not expose a single outgoing texture for the shared compositor.

### Fixed
- Fixed the Masonry Open Map control height and the main-view Map button becoming compressed after a theme change.
- Fixed main-view context menus disappearing after a second right-click: the repositioning click is ignored by popup dismissal, while ordinary clicks and Escape retain their existing close behavior.
- Fixed the Masonry format dropdown showing globally supported extensions that are absent from the current collection. It now lists only unique extensions found in the current Masonry entries, with the result cached until that collection changes.
- Fixed saving modified settings into legacy schema-v1 user themes: the save workflow now upgrades the theme to schema v2 before writing numeric corner-radius values, preventing `light.geometry.corner_radii` validation failures. Added a regression test for the legacy-theme overwrite path.
- Fixed navigation transition startup for uncached images and GIFs: the outgoing texture remains available while decoding, and slideshow timing begins when the first incoming GIF frame is installed. Failed loads release pending transitions so slideshow playback cannot stall.
- Kept the schema-20 theme-preference marker migration boundary stable after advancing the settings schema to 21, preventing older settings from being migrated twice.

### Added
- Added theme-controlled defaults for navigation metadata/counter visibility, OS/DE glass and main-view opacity, custom-titlebar tabs/navigation/title alignment, native corner rounding, and title-bar color. Each preference can be overridden independently and reset to the active theme default.
- Added four switch appearances: standard round, blocky square, Japanese green O/red X, and the old checkbox. Themes can declare Light/Dark switch styles and users can override them globally.
- Added user-theme management in the theme editor: overwrite an existing user theme, save a working copy as a new user theme, and delete any installed theme in the user theme folder.
- Added a stronger theme-configurable pressed accent blend for navigation, toolbar and custom-titlebar action buttons; bundled themes use `0.38` on hover and `0.72` while pressed.
- Added per-user Subtle and Rounded corner-radius overrides in Settings → Appearance, with a Use theme reset; Square remains fixed at zero.
- Added a theme-configurable accent blend for toolbar and titlebar action hover states, changing only foreground text/icons while preserving caption-button behavior.
- Added independent settings to show or hide navigation metadata and the image counter, plus ascending/descending image-size sorting for files and archive members.
- Added explicit image-fit policies: fit all images (including upscaling small images) or fit only large images, retaining the existing default behavior.
- Added Instagram and X profile links to Help → About, a Help header close button, and the application icon in the Help header and About card.

### Improved
- Moved switch appearance selection into Look → Appearance and moved the transparency checkerboard, size, and brightness controls into Viewing → Transparency.
- The active user-theme name now shows “(modified)” when theme-controlled settings differ from its saved defaults; those changes can be overwritten into the theme or saved as a separate user theme.
- Hamburger Share, zoom, fullscreen and pin commands now use the same full-row style as other menu entries.
- Navigation and custom-titlebar action buttons use a transparent, borderless theme treatment with accent-only hover and a stronger pressed tint; themes selecting the generic Classic button style retain ordinary themed buttons.
- Sidebar filenames stay on one line and use measured middle ellipsis when they do not fit, preserving the filename beginning and extension.
- Masonry and Compare are first-class desktop-menu items; the desktop menu frame now accounts for horizontal insets in its content width and uses zero outer margins to avoid clipping and excess vertical space.
- Sidebar Browse, Queue, Favorites and Info tabs now use the project's SVG assets and shared theme tab styles, with a bottom selection marker.
- Rounded sidebar thumbnail cards, thumbnail images, archive previews and index badges now follow the active theme's widget radius.
- Increased context-menu divider contrast and thickness for JPEG Viewer, COSMIC and GNOME themes while preserving Win98 separators.
- Updated schema and architecture validators for the accent-hover property and current settings schema.
- Directory indexing now retains filename, extension, size, modification time, creation time, and read-only state from one filesystem metadata snapshot without reading image contents.
- Filesystem image dimensions and EXIF orientation are probed through one shared file handle and reused from a bounded source-information cache.
- Main-image loading, metadata extraction, thumbnail decoding, GIF upgrades, and archive-member consumers now share identity-validated source buffers where possible; concurrent requests for the same source are coalesced.
- Added bounded source-byte and metadata caches plus optional I/O counters for source opens, header probes, source reads/bytes, metadata queries, archive extraction, and cache reuse.
- Thumbnail stage worker threads are distributed across the three isolated pools instead of multiplying the configured worker count by three; one shared active-job budget limits concurrent work.
- Thumbnail dimension discovery no longer reads an entire regular image just to obtain its dimensions, and thumbnail/archive fallback reads enforce a 128 MiB compressed-source limit.
- Removed the empty lower navigation frame in custom-titlebar mode when metadata is disabled and no GIF or slideshow controls remain; hiding metadata also closes its open popup and no longer leaves a trailing separator in platform toolbars.
- Fixed navigation auto-hide so a stationary pointer over toolbar controls no longer prevents the inactivity timer from expiring, including during long slideshow intervals; aligned previous, slideshow, and next controls to matching button bounds in fullscreen.
- Doubled the Settings slider rail width, added the Settings SVG to its window header, and added SVG icons to Reset, Save, and Discard; reduced the footer's reserved blank space while retaining room for feedback and errors.
- Help shortcut keycaps now have a minimum square 24×24 shape, expanding horizontally only for longer key names.
- Added native Wayland file drops through a pinned winit 0.30.13 fork with `wl_data_device` support; incoming file drops remain on the native Wayland backend and are forwarded through eframe’s regular egui file-drop events. Wayland drops route to the main workspace because this backend does not currently expose external-drag pointer coordinates for Queue/Favorites hit testing.
- Restyled keyboard shortcuts in Help as individual, theme-aware keycaps, including modifier combinations and alternative keys; keycaps wrap cleanly in narrower Help windows while mouse gestures remain descriptive.
- Restyled keyboard shortcuts in Help as individual, theme-aware keycaps, including modifier combinations and alternative keys; mouse gesture labels remain descriptive rather than being presented as keyboard keys.
- Fixed the Settings footer so Reset All, Save, and Discard remain inside the window, including when feedback or save errors are displayed.
- Settings search now scrolls to and highlights the matching settings group instead of only highlighting its heading.
- Added a searchable Settings sidebar with matching setting names and keywords; selecting a result opens its category. Removed accordion drawers from General, Slideshow, Tricks, Advanced, Updates, and Settings file pages, while keeping the remaining drawers expanded by default. Added matching JPEG Viewer icons and desktop app identity to both native utility windows; balanced Settings padding and added top/side padding to Help.
- Made the Settings and Help native windows opaque regardless of the main viewer backdrop setting, and corrected their left-side navigation to stack vertically.
- Moved Settings and Help & About into separate native OS windows. Each is single-instance and focuses its existing window when reopened; both open centered on the monitor containing the main viewer. Settings now uses category navigation, live preview with explicit Save/Discard, and an unsaved-changes close prompt; Help has redesigned navigation and an About page. F5 opens Settings, F1 opens Help, and F2 remains Rename.
- Added editable SVG source assets for every custom UI icon (app-logo fallback, hamburger, sidebar, navigation, zoom, Home, Masonry, and remaining context-menu actions); icons are rasterized through the existing `resvg` dependency, cached per egui context, and tinted by the active theme.
- Simplified the main-view context menu to use font glyphs for common file actions and shrink-wrapped rows, capped to one third of the viewport width.
- Changed zoom toolbar icons to unframed bold plus/minus marks.
- Added a Pop-out option to suppress native window corner rounding, shadows, borders and system backdrops where supported; saved in JVP presets.
- Added a one-second repaint window for the main UI and active pop-outs when pop-outs open or close.
- Kept Ball and DVD movement pop-outs repainting continuously, including when a physics update exits early.
- Fixed Invert scroll zoom modifier routing so Ctrl+wheel navigates, replaced navigation/zoom toolbar glyphs with custom vector icons, and added custom icons plus an Edit action to the main-view context menu. File moves now rescan and re-sort the complete folder index; deleting the displayed image advances to the next entry, and an empty or non-renderable error-free Viewer returns to Home.
- Fixed mouse-wheel navigation skipping multiple images: navigation now reacts once to wheel movement events received in the current frame instead of replaying egui’s multi-frame smoothed scroll delta. Added regression coverage for wheel event phases and idle frames.
- Fixed main-view mouse wheel navigation and double-left-click-to-fit by distinguishing the image interaction layer from UI overlays; replaced the font-dependent hamburger glyph with a custom-drawn three-line icon.
- Added a per-Pop-out option to remove native OS/desktop window decorations. The option defaults to enabled to preserve the existing undecorated appearance and is stored in `.jvp` presets.
- Redesigned the Pop-out side deck to match the Settings sidebar layout and sizing; Image tabs now show an in-tab `POP ON` / `POP OFF` control, and new pop-outs default to Active monitor so DVD/Ball bounds follow the display the window is dragged onto. Both tricks pause during native manual dragging and resume against the new display; explicit monitor selections remain pinned.
- Ball mode now uses right-button dragging to set throw velocity while left-button dragging remains dedicated to compositor-managed window movement. Edge/corner resizing is primary-button-only, and drag/resize states recover when a button is released outside the pop-out or PASS interrupts input. The saved `.jvp` preset now also preserves the manual rotation angle.
- Moved Pop-out controls into a docked right-hand sidebar opened from an Image tab's POP-OUT ON/OFF status button (including the custom title-bar tab row). Ball dragging now uses per-frame pointer-position deltas instead of cumulative drag displacement, preventing throw acceleration and window jitter. The minimized root viewport now wakes periodically during Pop-out physics and exits its minimized fast path on focus or pointer/key input after restoration.
- Fixed JVP preset compilation visibility and removed unused mutable bindings and obsolete dead code; the Linux-only global-pointer capability check is no longer compiled on Windows.
- Pop-outs now use deferred child viewports with independent rendering while the main window is minimized. On Windows, the pop-out native owner relationship is detached so minimizing the main window does not automatically hide its floating image windows. Root-side viewport-level/transparent commands are no longer redundantly sent each frame.
- Opening an Image tab now expands the shared full-image LRU by one slot per open Image tab before snapshotting the outgoing image. Cache cleanup pins the stable static-image IDs for all open Image tabs and the primary Browse preload window, preserving loaded textures when switching between tabs or pausing normal Browse speculation. GIFs continue to use their animated decode path. Closing tabs releases their reserved slot.
- The Image-tab Pop-out controller has a larger ON indicator and immediate size-slider resizing. General opacity now applies immediately; only Pass pointer-triggered opacity transitions are eased. The controller and image viewport use the measured CentralPanel width rather than a partially consumed wrapped-layout width.
- Expanded the Image-tab Pop-out control deck with a more spacious cockpit-style layout and a dedicated Tricks section. Ball mode now uses a fixed-step 2D rigid-disk simulation: rotation is seeded from throw velocity, surface friction applies tangential contact impulses that couple translation and spin only on impacts, and in-air velocity is not damped. DVD random rotations ease toward their new angles instead of snapping instantly.
- Each Pop-out opening now receives a unique deferred-viewport ID. Closing and reopening an Image tab's pop-out therefore creates a new native window instead of attempting to reuse an egui viewport that has already been closed; options are preserved when the native close button is used.
- Fixed the pop-out hover-toolbar close action so it notifies the root manager before closing the native viewport; the controller can now reopen the pop-out after it has been closed. Rebuilt the central image viewport rectangle from the actual CentralPanel bounds so workspace-tab layout does not incorrectly reduce its viewer width. Ball contacts now suppress tiny restitution rebounds to prevent persistent micro-hopping while retaining contact-only friction.
- Added versioned `.jvp` Pop-out presets. Presets can bundle the current image or animation, link to its file/archive entry, or save options only; loading offers to open the linked or bundled image or apply options alone. Linked archive entries are validated without decompressing them, bundled images are format-checked and extracted to the application cache, and saves use a temporary archive plus backup/restore so an interrupted save does not destroy an existing preset.
- Renamed the DVD controls drawer to Tricks while keeping the DVD effect. Added optional circular collision bounds, random reflection/rotation after impacts, timed random bounce, and a Ball mode with gravity, bounciness, drag-and-throw movement, and optional spin. Native Wayland uses compositor-managed manual dragging but does not support the absolute positioning required for automatic DVD/Ball motion.
- Always-on-top pop-outs now yield their topmost level while the main application is focused, allowing the main window to be raised normally, and restore topmost status when the main app loses focus. Added a bounds overlay that is independent of Pass mode.
- Made `WorkspaceManager::active_tab` crate-visible so the Browse sidebar can inspect the active workspace tab without exposing the method publicly outside the application crate.
- Browse now reuses the existing image tile for an open Image tab, showing a tab indicator, pop-out indicator, and close control without duplicating thumbnails. Image tabs outside the Browse collection appear as ordinary tiles in the same grid.
- Pop-out move and resize hit regions no longer overlap: each of the eight edge/corner handles owns its own input area, custom aspect-ratio resizing is no longer competing with native window resizing, and the window builder supplies initial geometry only once.

- Added an Image-tab Pop-out settings sidebar and dedicated `src/app/popout/` subsystem for undecorated floating image windows, click-through, image opacity, DVD-style monitor-bounded movement, monitor selection, DVD speed and per-edge offsets, aspect-ratio-preserving size, drag-anywhere movement, four-edge/four-corner resize, stay-on-top/bottom and hover-only close/stacking controls, and tab-linked window lifetime. Animated GIF frames are shared between animation states so pop-outs can loop at the tab's playback speed without duplicating the decoded frame buffers.
- Fixed the Browse sidebar context menu so Share and the other actions are presented in one popup.
- Added a direct Compare button to the desktop menu bar and hamburger menu. Compare now starts with at least two panes, supports image drag-and-drop, and can add multiple images through the file picker.
- Masonry now scrolls to the image that was active when it opened and marks it with an eye badge. Loaded folder collections update when files are moved between folders or sent to the trash.
- Moving an image out of the currently loaded Browse folder now removes it from the sidebar when its destination folder is not loaded; already-loaded destination folders receive moved entries.
- Compare now owns image drops throughout its workspace (except explicit Queue/Favorites drops), preventing dropped files from replacing the main Viewer image.
- Added right-click entry actions to the main image view, matching the single-entry operations available in Sidebar and Masonry.
- Added per-split Compare context actions for anchors, pan/zoom and rotation alignment, view reset, split synchronization, image replacement, and opening or closing splits. Consolidated global synchronization controls under one “Sync:” label.
- Masonry Ctrl+click now always enables Select mode and toggles the clicked entry; while Select mode is active, plain clicks also toggle selection. The current image has a centered eye marker, while hover highlighting and multi-selection remain independently visible.
- Main Viewer double-left-click now fits the current image (the former double-left-click Open File gesture is removed). Pan clamping now uses 20% of the smaller of the image and viewport dimensions, preventing inverted bounds on zoomed-in images, and is reapplied after pointer, wheel, keyboard, and animated zoom changes.
- Added Compare access from Browse, Queue, Favorites, and Masonry entry context menus. Sidebar images can also be dragged directly into a specific Compare split.
- Added a Masonry button to the Compare toolbar, direct anchor placement at the right-click position, and per-split earlier/later/first/last ordering actions. Reset View preserves anchors; Clear Anchors remains separate.
- Masonry hover highlighting is now available on the current image, and its eye marker is centered without suppressing the selected-entry indicator.

- Fixed Pop-out resizing: non-overlapping move and eight edge/corner resize hit regions prevent egui pointer capture conflicts; OS-native resizing is disabled so custom aspect-ratio resizing owns window geometry. Initial viewport geometry is supplied once, and later size/position changes use one command path. The size slider now applies native window resizing continuously while dragging.



## Navigation transition refinements

- Dithering gradient now follows Next/Previous navigation direction, revealing with circular cells instead of square tiles.
- Dissolve to blocks now uses nested large, medium and small square blocks; its size control expands the maximum outer-block range while retaining smaller details.
- Fixed the `f64`/`f32` mismatch in the Cyberpunk glitch animation phase calculation.
