# Getting Started

## Installation

- **Windows installer:** choose the installer matching your CPU (x64 or ARM64). It installs for the current Windows user under `%LOCALAPPDATA%\Programs\JPEG Viewer` and does not require administrator rights.
- **Windows portable:** extract the matching Portable ZIP and run `jpeg_viewer.exe`; no installation is performed.
- **Linux portable:** extract the archive and run `./jpeg_viewer`, or use the included `install.sh` to add a launcher, icon, and file-type integration for the current user. Run `./uninstall.sh` from the extracted archive to remove that installation; user settings are preserved.


This guide covers the common workflows. For the supported formats, build instructions, and project overview, see [README.md](README.md). Press **F1** inside the app for a shortcut reference.

## Open an image

- **Ctrl+O:** open an image.
- **Ctrl+Shift+O:** open a folder and browse its supported images.
- Drag an image, folder, or supported archive (ZIP, 7z, RAR) into the window.
- From a terminal, pass a path: `jpeg_viewer image.jpg`. Pass several paths to open exactly that set of images: `jpeg_viewer one.jpg two.png three.webp`.

### Open a selection from your file manager

Select several supported images in your file manager and open them with JPEG Viewer. To keep the selection in one existing window when the file manager starts separate application processes, enable **Run only one instance** under **Settings → General → Startup**, then restart JPEG Viewer. Later launches are forwarded to the running window, which is restored/focused and displays the selected files as a collection rather than scanning neighboring files in the same folder. This option is disabled by default.

## Print images

Open printing from **File → Print**, **Ctrl+P**, or **Print…** in the image context menu. In **Masonry**, use **Select** and choose **Print selected** in the selection toolbar, or use **File → Print selected** / **Ctrl+P**. Right-clicking a selected Masonry tile and choosing **Print…** prints the selection; right-clicking an unselected tile prints only that image.

The dedicated print window builds a full-resolution, multipage layout and updates its preview when settings change. Available page layouts are:

- **One / Two / Four per page**, **Contact sheet (20 per page)**, and **Custom grid** for fixed cells.
- **Best Fit** automatically groups images into rows and cells to use page space more efficiently. You can allow image reordering and set the gap.
- **Masonry Grid** packs images along a selected row or column axis while preserving their aspect ratios. Choose the track count, gap, and automatic rotation.
- **Nesting** packs variable-size photo cells using minimum and maximum physical dimensions. Set a maximum page count (0 means no limit); the planner tries to fit all images within that count while respecting the configured size limits where possible. All three variable-cell layouts have an adjustable photo gap; fixed-grid layouts use the shared gap control.

Choose a paper size (A3, A4, A5, B5, US Letter, US Legal, Tabloid, Photo 4 × 6, Photo 5 × 7, or custom dimensions), portrait or landscape orientation, and **mm** or **inches**. The selected unit applies to paper dimensions, margins, gaps, and physical photo sizes. **Borderless / full-bleed layout** uses the full page area; the printer driver must also support a matching borderless paper size or hardware margins may clip the output.

### Image sizing and print appearance

- **Actual size for all photos** places source pixels at the selected Output DPI (300 DPI by default). Change the switch and press **Set** to apply it. The preview and print/PDF actions wait for pending sizing changes to be applied.
- **Set physical size for this photo** lets you define that image's output width and height in mm or inches. Apply the draft with its **Set** button. You can lock the physical dimensions to the image aspect ratio and adjust image position within its cell.
- **Allow upscaling to fit** enlarges small images to use more of their cells. **Fill each photo cell completely (crop overflow)** covers the cell and crops the excess while preserving page margins and photo gaps.
- Use whole-document or per-photo brightness and contrast, optional grayscale, and captions (filename, modified date, file location, and custom text).
- **Output DPI** is configurable from 72 to 1200. Non-halftone pages use JPEG output with an adjustable quality setting. Halftone pages are stored losslessly as PNG to protect the screen dots.

### Halftone screening

Enable **Halftone AM screen** independently of **Grayscale**. Colour mode simulates separate C, M, Y, and K screens; with Grayscale enabled, the halftone uses a single K screen. Choose Round, Square, Diamond, or Line dots. **Screen cell spacing** is measured in printer dots (3–128), not millimetres; the approximate lines-per-inch value is displayed using the selected Output DPI. Halftone contrast is adjustable.

When halftone is enabled, click a photo in the page preview to inspect a magnified **64 × 64 output-pixel** sample of that location. The sample is displayed at 2× with nearest-neighbour scaling so individual output pixels are visible. The preview uses a bounded source image; final output uses the full-resolution source. This is an RGB-simulated AM screen, not calibrated CMYK plate separation or a press-certified proof. For commercial production, coordinate the RIP, ICC profile, screen ruling, angles, dot shape, and dot-gain compensation with the print provider.

Choose **Print…** to continue through the system print interface, or **Save as PDF…** to export the prepared pages as a multipage PDF. For Actual Size output, select the matching paper size and use **100% / Actual Size** (no fit-to-page scaling) in the system print dialog. On Linux, printing requires a desktop environment with the XDG Print portal; PDF export is available separately.

## Batch convert images

Batch conversion is available from the **Masonry** image context menu. Open Masonry, enter selection mode with **Select** (or Ctrl-click a tile), then select the images. **Select all** selects every image matching the current search, extension, and tag filters; **Invert selection** toggles the selection of only those filtered images. The buttons show **Ctrl+A** and **Ctrl+I** in their hover tooltips. These shortcuts are paused while a text field has keyboard focus.

Right-click a selected tile and choose **Batch Convert…** to convert the selection. If the clicked tile is not selected, the dialog contains only that tile. The dialog lets you include or exclude individual files before starting.

- **Formats:** PNG, JPEG, WebP, TIFF, BMP, TGA, and QOI. JPEG quality can be set from 1–100; other formats use their encoder defaults.
- **Maximum dimensions:** Enable maximum width, maximum height, or both, and enter pixel limits. Aspect ratio is preserved, and images already smaller than the limit are not enlarged. If both limits are enabled, the tighter constraint determines the output size.
- **Worker threads:** choose 1–32 threads. Each worker decodes, resizes, and writes one separate image at a time. More workers may improve throughput but use more memory; the number of active workers cannot exceed the number of selected files.
- **Destination:** save beside each source image, into one chosen target folder, or into a named subfolder beside each source. Archive entries are exported beside their containing archive.

Generated filenames include the source name and output extension, for example `photo_topng.png`. When a size limit changes the dimensions, the actual resulting size is included, for example `photo_topng_limited-1920x1080.png`. Existing files are never overwritten; conflicts receive a numbered suffix. Animated images are converted using their first decoded frame. The conversion runs in the background; keep the Batch Convert window open until the batch finishes.

## Essential controls

| Action | Control |
|---|---|
| Previous / next image | **Space** (next only), **A / D**, **Left / Right**, or scroll wheel |
| First / last image | **Home / End**; **Ctrl+Left / Ctrl+Right** |
| Zoom in / out | **+ / -** or **Ctrl+Scroll** |
| Fit to window / 100% | **S**, **Down**, or **0** / **W** or **Up** |
| Pan zoomed image / zoom by dragging | Left-drag starting on the image / right-drag |
| Move window | Left-drag starting outside the image (windowed mode), or **Alt+Left-drag** in the main view |
| Resize window | **Shift+Left-drag** in the main view (windowed mode); custom-frame resize edges/corners when enabled |
| Fullscreen | **F**, **F11**, **Enter**, or middle-click |
| Settings / Help | **F5** / **F1** |
| Toggle sidebar | **T** or **F3** |
| Toggle compact mode / slideshow | **F4** / **L** |
| Copy image / copy path | **Ctrl+C** / **Ctrl+Shift+C** |
| Print current image / selected Masonry images | **Ctrl+P** |
| Masonry: select all filtered images / invert filtered selection | **Ctrl+A** / **Ctrl+I** |
| Move current image to Trash / Recycle Bin | **Delete** |
| Exit fullscreen / close | **Escape** |

With **Invert Scroll Zoom** enabled in Settings, **Ctrl+Scroll** navigates instead of zooming. The cursor changes to a grab hand over the image and to a grabbing hand while panning. App shortcuts are ignored while a text field (for example search, rename, or a numeric setting) has keyboard focus, so typing does not trigger viewer commands. Mouse gestures and window controls can vary slightly by operating system.

## Viewing, padding, and window sizing

Open **Settings → Viewing** for image-view layout controls:

- **Padding:** choose **Use look defaults**, **Fine-tune current look**, or **Use custom padding**. Fine-tuning is saved separately for each Look profile. Top, right, bottom, and left values are shown in logical points.
- **Automatically fit window to each image:** when enabled, the window resizes as a new image is displayed. This only operates in windowed mode; maximized and fullscreen windows are left alone.
- **Size limits:** choose the monitor's available size or define custom minimum and maximum width and height. Custom values are in logical points.
- **Preserve image aspect ratio:** keep the image's proportions when its size is constrained.
- **Keep window centered:** center the window after an image-driven resize.
- **Navigation UI elements:** independently show or hide **Previous / next side buttons** and **Previous / next beside slideshow**. The slideshow button remains visible. In fullscreen, the sidebar control sits immediately before the hamburger menu when that menu is available.

To run the same fit once without enabling automatic fitting, use **View → Wrap Window Around Image** or press **Ctrl+Alt+W**. The command also only resizes a window that is neither maximized nor fullscreen.

## Browse, Queue, and Favorites

Open the sidebar and choose **Browse**, **Queue**, **Favorites**, or **Info**.

- **Browse:** shows the current collection as thumbnails. Use the context menu for available file actions, including Open With, locate, rename, copy path, and adding an item to Queue or Favorites.
- **Queue:** assemble a sequence from selected files, the current image/list, or a folder (including recursive folders). Open the queue as the active collection, then return to the previous view when finished. Save/load `.jvq` files, export paths, remove unavailable entries, clear the queue, shuffle the next item, or repeat the queue.
- **Favorites:** keep a persistent list of images you want to revisit. Add files or the current image, or drag supported files into the tab. Reorder entries by dragging or entering a position number. Favorites are saved beside the settings file in `favorites.jvq`.
- **Reorder entries:** drag thumbnails to move them, or click the position number and enter a new order where supported.
- **Queue file paths:** if images moved, use **Remap missing root**. Queue files currently support filesystem images, not entries inside archives.

## Masonry and Compare

- Open **Masonry** from the custom-titlebar icon, the native-titlebar desktop menu, or the workspace controls to browse the current collection. It automatically scrolls to and highlights the image that was being viewed. Folder Masonry collections update when an image is moved into or out of a loaded folder, and deleted images are removed from the grid.
- Use the **Tags** filter to combine **Favorites**, **Map data available** (embedded GPS coordinates), **System** tags, and any configured exclusion-header tags. Multiple selections use AND matching: an image must match every selected tag. These filters combine with the text search and extension filter; **Clear filters** clears all of them.
- In the full-size map, double-click to zoom in. The compact map preview does not use this gesture.
- Open **View → Compare** from the desktop menu bar or **Compare** from the hamburger menu. The current image fills the first pane when one is loaded; otherwise both panes start empty. Drop image files into the Compare area or choose **Add Images…** to select several files at once. Empty panes offer the same picker, and additional selected images create more panes.
- Use **Columns** or **Rows** to change the layout. **Sync pan** and **Sync zoom** control linked movement, while the two anchors in each pane can align matching points across images.

## Pop out an Image tab

Open an image in its own workspace tab with **+**. An Image tab reuses its image tile in the existing Browse grid, with a tab indicator, an in-tab **POP ON** / **POP OFF** status pill, and a close control. If its image is outside the current Browse collection, it appears as an additional tile in the same grid. Select the tab's pop-out status pill to open its right-hand **Flight Deck** settings sidebar. The sidebar can open or close the floating window and control click-through (PASS), bounds, stacking level, size, opacity, rotation, monitor selection, DVD movement, Ball physics, and Pass opacity effects. **Active monitor** is the default monitor setting: DVD/Ball movement uses the display the pop-out currently occupies most. You can drag the window to another display while either trick is active; movement pauses during the native drag and resumes using the new display's bounds. Choosing a named display instead pins the trick to that monitor. **Save .jvp** and **Load .jvp** are available there even while the native pop-out is closed; presets preserve the manual rotation angle. Open Image tabs reserve one additional full-image LRU slot each. Their loaded static textures remain pinned even when normal Browse preloading pauses, while the primary Browse preload window remains pinned across tab switches. GIFs stay on the existing animated decode path rather than this static-texture LRU. Minimizing the main window should leave already-open pop-outs visible and animating independently.

When PASS is off, **left-drag** the image to move the native window. In **Ball mode**, **right-drag** the image to throw it in the drag direction; the release speed sets the launch velocity. Left-drag continues to move the window instead of throwing. Use the four edges or corner handles with the left button to resize while preserving the image aspect ratio. The Size slider resizes the pop-out continuously, and manual resizing updates the slider. Hovering over the pop-out reveals compact close and stacking-level controls. Very short panoramic or portrait windows may hide that hover strip when there is not enough room; the Flight Deck remains available for those controls. Turn PASS off before moving, throwing, resizing, or using hover controls because click-through prevents the pop-out from receiving pointer input. Closing the Image tab also closes its pop-out. Animated GIFs loop in the pop-out using the tab's playback speed. Monitor positioning and window stacking depend on the window manager. Native Wayland allows manual window dragging but does not provide the absolute window-position control required by automatic DVD/Ball movement, so those modes are disabled there.

**Transparency note:** pop-out windows request a transparent native surface and preserve PNG/GIF alpha. Whether the desktop is visible through transparent areas depends on the operating system, compositor/window manager, surface configuration, and graphics driver. If a pop-out renders incorrectly, try the other renderer under **Settings → Advanced → Graphics renderer**, then restart JPEG Viewer. The active renderer, WGPU adapter/backend, device limits, and recent WGPU errors are available in the Debug window. Renderer switching is a restart-time choice. If WGPU reports any uncaptured GPU error, loses its device, or fails during startup, JPEG Viewer closes that session and retries with Glow. After an uncaptured runtime error or device loss, Glow is saved as the preferred renderer to prevent a repeated crash; select WGPU again in Advanced settings to retry it.

## Edit an image

Enable **Edit mode** from the toolbar or menu. Editing is available for fully loaded, supported raster images with a direct filesystem path. Archive entries, animated GIFs, virtual-texture images, and images still loading are not editable.

- Rotate left/right; flip horizontally/vertically.
- Crop by dragging a rectangle or entering crop coordinates.
- Resize by entering pixel width and height; keep aspect ratio linked or edit each dimension independently.
- Adjust brightness, contrast, saturation, and hue.
- Use Undo/Redo to navigate edit history.
- Choose an export format and JPEG quality, then use **Save As** to create a new file. **Overwrite original** replaces the source after confirmation; **Discard working copy** abandons unsaved edits.

Edits remain in a working copy until you save them. Colour adjustments are processed in row tiles, and export writes to a temporary file rather than buffering the compressed output in RAM. The current image and encoder APIs still require a full working image for some operations, so this reduces peak memory but is not a fully disk-backed editor for arbitrarily large images.

## Appearance and desktop integration

Open **Settings → Look** to choose how the app is presented:

- **Automatic:** detect the desktop where possible.
- **JPEG Viewer:** the original application design.
- **COSMIC design:** COSMIC-style surfaces and controls.
- **GNOME / Adwaita design:** Adwaita-style surfaces and spacing.
- **Windows 98 classic:** gray classic controls, a full-width menu bar, and a toolbar between the sidebars. The optional **Dial-up!** transition reveals images in horizontal strips; its 1–56 kbps setting changes strip density, while the Duration setting under **Settings → Navigation transitions** controls the total runtime.

You can also adjust toolbar placement, desktop menu bar, navigation auto-hide, OS/desktop blur or glass, fullscreen blur behavior, and main-view opacity where supported. Themes can provide defaults for these options and for navigation metadata/counters, custom-titlebar layout, native corner rounding, and title-bar color; each can be overridden independently and reset with **Use theme default**. Switch appearance can be set to Standard, Square, Japanese O/X, or Checkbox. Actual native blur and corner rounding depend on the OS and compositor. In **Advanced → Window**, disable native decorations to use the custom frame and its resize edges/corners. In **External themes**, the theme editor can save over a user theme, save a new one, and delete user themes.

Other useful settings:

- **Theme:** Follow System, Light, or Dark.
- **UI scale / Text size:** change control scale and text scale separately; slider changes apply when adjustment finishes.
- **Main color:** select a preset accent or a custom color.
- **Main view background:** follow the theme, force dark/light, or choose a custom color.
- **Transparency checkerboard:** show transparent areas and tune checker size/brightness. It is hidden during slideshow playback.
- **Texture filter:** Nearest for crisp pixel edges, Linear for smooth general viewing, or Mipmap for downscaling.
- **Sort:** Natural, Newest, Oldest, or Shuffle; sorting applies to the current collection.

## GIFs and slideshows

- **Space:** go to the next image.
- **P:** play/pause a GIF; **O:** reset GIF playback speed to 1×.
- **[ / ]:** slow down / speed up GIF playback.
- The slideshow options button beside the slideshow control opens a menu with **Show Previous / next**. Turning it off hides only the Previous and Next buttons; the slideshow button remains visible.
- **L:** toggle slideshow. Use **Settings → Navigation transitions** to configure separate manual-navigation and slideshow effects and their duration; Slideshow settings control interval, looping, motion effects, and motion strength.
- **, / .:** decrease/increase slideshow speed.
- **Prevent system sleep:** enabled by default during slideshow playback. Slideshow playback is not restored automatically after restarting the app.

## Performance settings

If browsing feels slow, reduce **Cache Radius** or **Max Tasks** under Advanced. Increase **Thumbnail workers** if thumbnails are slow to appear, then restart the app. On Linux, JPEG Viewer also reuses valid thumbnails from the desktop's shared cache and available thumbnail services before using its own decoder. For very large images, keep virtual texturing enabled and adjust **Tile Size** and **VT Threshold** only if needed. Glow/OpenGL is the default renderer. Experimental WGPU progressively uploads mip levels for the main image and visible virtual-texture tiles and can be selected under **Settings → Advanced → Graphics renderer**. Renderer changes apply after restarting. The frame limiter can reduce GPU use while idle or unfocused. Detailed WGPU upload, mipmap and virtual-texture measurements are enabled only in development builds: use `cargo run` to collect them. They are compiled out of `cargo run --release` builds.

## Linux portable install

For a `.tar.gz` release, extract the archive and run `./jpeg_viewer`. To add an application-menu entry and icon, run `./install.sh` from the extracted directory. The installer places the app under `~/.local/opt/jpeg-viewer` and registers a desktop entry, icon, and MIME types for the current user. `uninstall.sh` removes those files without deleting user settings. AppImage behavior and required libraries depend on the host distribution and desktop environment.

## Troubleshooting

- **Image looks jagged:** try Linear or Mipmap texture filtering.
- **Navigation is slow:** lower cache radius or preload task count; review frame limiter settings.
- **Large image uses too much memory:** check virtual-texture settings.
- **Thumbnails are slow:** increase thumbnail workers and restart.
- **Transparent areas are hard to inspect:** enable the checkerboard; it is hidden during slideshows.
- **Window resizing is difficult without a title bar:** enable the custom frame and adjust its thickness under Advanced → Window. In the main view, Shift+Left-drag starts a window resize while the window is in windowed mode.
- **A file-manager multi-selection opens in separate windows:** enable **Settings → General → Startup → Run only one instance** and restart the application. Subsequent launches are forwarded to the existing window.
- **Image-driven window resizing does not happen:** automatic fitting is disabled by default and only works in windowed mode. Enable it under **Settings → Viewing → Window sizing**, or use **View → Wrap Window Around Image** / **Ctrl+Alt+W** for a one-time fit.
- **Linux taskbar icon does not restore the window:** use the latest release package with the matching desktop entry; behavior should be checked on the specific desktop environment if it persists.
