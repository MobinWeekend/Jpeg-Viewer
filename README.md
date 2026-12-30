# JPEG Viewer

[![Latest release](https://img.shields.io/github/v/release/MobinWeekend/Jpeg-Viewer?label=release)](https://github.com/MobinWeekend/Jpeg-Viewer/releases)
[![License: GPL-3.0-only](https://img.shields.io/badge/License-GPL--3.0--only-blue.svg)](LICENSE)

A GPU-accelerated image viewer written in Rust, designed for everyday use across supported x64 and ARM64 platforms. JPEG Viewer aims to remain responsive on older hardware without requiring a high-end graphics card or an SSD.

![JPEG Viewer screenshot](https://github.com/user-attachments/assets/8dd722cc-7994-40a5-84d2-474e1ee332f6)

**New users:** See [Getting Started](QUICK_START.md). Press **F1** for in-app controls.

## Designed for everyday hardware

The principle is simple: **better hardware should improve the experience, not determine whether the application is usable.**

- **HDD-friendly:** JPEG Viewer is designed to work well with traditional hard drives. An SSD can improve loading times, but it is not a requirement for browsing image collections.
- **Intentional storage activity:** Startup, thumbnail generation, caching, and preloading are designed to avoid unnecessary work and disk activity where possible. The goal is to minimize avoidable reads and writes while keeping the application responsive.
- **Reuse existing thumbnails:** When compatible thumbnails are already available from the operating system or desktop environment, JPEG Viewer reuses them instead of generating them again. Its own thumbnail pipeline is used when a suitable cached thumbnail is unavailable.
- **GPU acceleration on older hardware:** GPU rendering does not require a high-end or dedicated graphics card. JPEG Viewer has been tested on graphics hardware as old as 4th-generation Intel integrated graphics, with image viewing and supported editing workflows remaining usable. Newer hardware can improve performance, but it is not the baseline requirement.

## Features

- **Formats & archives:** JPEG, PNG, GIF, WebP, TIFF, AVIF, HEIC, JPEG XL, SVG, HDR/EXR, camera RAW, ZIP, 7z, and RAR.
- **Browsing & navigation:** Keyboard, mouse, and trackpad controls; zoom, pan, fullscreen, compact mode, configurable previous/next controls, recent files, and pinned shortcuts.
- **Collections & queues:** Browse, Favorites, Info, and Queue sidebars; searchable Masonry grids with multi-select tag filters (Favorites, GPS map data, System tags, and exclusion headers), sorting, grouping, multi-selection, and saved viewing lists.
- **Tabs & comparison:** Browser-style image, Masonry, and Compare tabs; synchronized zoom and pan, flexible layouts, image alignment, and floating image windows.
- **Image editing:** Crop, resize, rotate, flip, color adjustments, undo/redo, and export.
- **Printing & PDF:** Multi-photo page layouts, Best Fit, Masonry and Nesting, physical image sizing, margins and gaps, auto-rotation, halftone screening, live preview, and multipage PDF export.
- **Masonry batch conversion:** Convert selected images to PNG, JPEG, WebP, TIFF, BMP, TGA, or QOI with optional aspect-ratio-preserving size limits, configurable worker threads, and flexible output destinations.
- **Map browsing:** Open image locations on the map; double-click the full-size map to zoom in.
- **Slideshows & playback:** Configurable intervals, playback speed, transitions, pan/zoom motion, and looping.
- **Appearance & window management:** Light/dark themes, desktop-inspired looks, accent colors, transparency, UI scaling, automatic window sizing, and drag gestures.
- **Performance:** Glow/OpenGL rendering by default, optional experimental WGPU, progressive mipmap uploads, virtual texturing, background decoding, preloading, configurable caching, and frame limiting.
- **File management:** Open With, rename, copy, move, extract, Trash integration, and reuse of native desktop thumbnails where available.
- **Pop-out controls:** Floating image windows with click-through, positioning, opacity, rotation, movement effects, and saved presets.
- **Session & desktop integration:** Restore previous workspaces, optional desktop menu bar, single-instance mode, and file-manager integration.
- **RAW quality:** Switch between developed previews and full-resolution RAW output.
- **Visual effects:** Snowfall, image/text watermarks, and blurred image backdrops.

## Downloads

Download builds manually from [GitHub Releases](https://github.com/MobinWeekend/Jpeg-Viewer/releases).

| Platform | Available builds |
|---|---|
| Windows | x64 and ARM64 per-user installers and portable ZIPs; x86 builds are grouped in an expandable section on each release page |
| macOS | Intel (x86_64) and Apple Silicon (ARM64) |
| Linux | x64 and ARM64 `.tar.gz` and AppImage builds, Flatpak, and distribution packages where published |
| Linux packages | Debian/Ubuntu `.deb`, Fedora-compatible `.rpm`, and Arch `.pkg.tar.zst` where published |

### Portable Linux archives

1. Download and extract the matching `.tar.gz` archive.
2. Run `./jpeg_viewer` to launch, or `./install.sh` to install under `~/.local/opt/jpeg-viewer` and register the application, icon, and supported MIME types.
3. Run `./uninstall.sh` from the extracted archive to remove the installation. User settings are preserved.

**Platform notes:**
- Windows installers are per-user and do not require administrator rights. Binaries are currently unsigned, so SmartScreen may show a warning.
- Linux packages may depend on system libraries supplied by the distribution. AppImage compatibility varies by host.
- AppImages include GitHub Releases update information and matching `.zsync` files for AppImageUpdate-compatible delta updates.
- macOS builds are currently unsigned and not notarized. Gatekeeper may require manual approval.

## Supported formats

Support depends on the decoder and, for camera RAW, the specific camera model and file variant.

| Type | Formats / extensions |
|---|---|
| Raster and animated | AVIF, BMP, DDS, EXR, GIF, HDR, HEIC/HEIF, ICO, JPEG, JPEG XL, PNG, PNM, QOI, TGA, TIFF, WebP |
| Vector | SVG (rasterized for display; maximum 4096 × 4096 pixels) |
| Camera RAW | CR2, CR3, NEF, NRW, ARW, DNG, RAF, ORF, RW2, PEF, SRW, 3FR, FFF, IIQ, KDC, MOS, MRW, RWL, X3F |
| Archives | ZIP, 7z, RAR |

RAW decoding uses the Rust `zenraw` library and its `rawler` backend. No separately installed RAW converter is required. Recognized extensions do not guarantee support for every RAW variant.

## Build from source

### Requirements

- [Rust and Cargo](https://rustup.rs). The pinned toolchain in `rust-toolchain.toml` is installed automatically by rustup.
- **Linux (Debian/Ubuntu):**
  ```bash
  sudo apt-get install --no-install-recommends build-essential pkg-config libdbus-1-dev libx11-dev libxkbcommon-dev libwayland-dev libegl1-mesa-dev libgl1-mesa-dev
  ```
- **Windows:** Visual Studio Build Tools with the Desktop development with C++ workload.
- **macOS:** Xcode command-line tools (`xcode-select --install`).

### Build and run

```bash
git clone https://github.com/MobinWeekend/Jpeg-Viewer.git
cd Jpeg-Viewer

cargo run --release       # Build and run
cargo build --release     # Build only
cargo test                # Run tests
```

The executable is placed in `target/release/`.

Open one or more files directly:

```bash
jpeg_viewer image.jpg
jpeg_viewer one.jpg two.png three.webp
```

Passing multiple paths opens only the specified files rather than indexing their containing directory.

## Architecture

### Image decoding

Images are handled through a format-independent decoding pipeline:

`ImageEntry → Raw bytes → Format detection → Decoder registry → DecodedImage → Application / cache / renderer`

The common `DecodedImage` representation keeps individual decoder implementations independent of the rest of the application.

### Large images and caching

Large images can use virtual texturing, loading individual tiles on demand instead of keeping the entire decoded image in memory. Tile size and activation thresholds are configurable.

Background workers decode and preload nearby images. Cache size, preload radius, concurrency, and timing can be adjusted in Advanced settings. Glow/OpenGL is the default renderer. Experimental WGPU can be selected under **Settings → Advanced → Graphics renderer**. Changes apply after restarting. The Debug window reports the active renderer, WGPU adapter/backend and device limits, recent WGPU errors, and available allocator statistics. If WGPU fails during startup, reports any uncaptured runtime GPU error, or loses its device, JPEG Viewer retries with Glow; an uncaptured runtime error or device loss also saves Glow as the new preference to avoid a crash loop.

### Native thumbnails

JPEG Viewer checks for compatible thumbnails already generated by the operating system or desktop environment and reuses them where possible. This can avoid regenerating previews that already exist. When a suitable thumbnail is unavailable, JPEG Viewer falls back to its built-in thumbnail pipeline.

Linux integrations include the Freedesktop thumbnail cache, Tumbler, KDE KIO, and compatible XDG thumbnailer plugins. Generated previews use the shared cache with source metadata. These integrations are optional and do not require GTK or Qt development libraries.

## Queue files and limitations

Queue files (`.jvq`) use a versioned text format and support relative or absolute paths. Use **Remap missing root** when a directory tree has moved.

Queues currently support standalone filesystem images, not images inside archives.

Editing requires a supported, fully loaded raster image with a direct filesystem path. Archive entries, animated GIFs, virtual-texture images, and images still loading cannot be edited. Queue operations manage lists and paths; they do not perform batch image editing. Batch conversion is a separate workflow available from the Masonry image context menu.

## Printing and batch conversion

Printing opens a dedicated layout and preview window. It supports standard and custom paper sizes, portrait or landscape orientation, millimetre or inch measurements, configurable margins and gaps, and one-photo, multi-photo, Best Fit, Masonry Grid, and Nesting layouts. Images can be auto-rotated to use their cells more efficiently. Nesting can pack photos at configured physical-size limits and optionally target a maximum page count. Per-photo physical sizing and document-wide Actual Size controls are available when physical output dimensions matter.

The print preview can be sent to the system print interface with **Print…** or exported as a multipage PDF with **Save as PDF…**. The output DPI is configurable. Optional grayscale and AM halftone screening are independent settings; colour halftone uses separate simulated C, M, Y, and K screens, while grayscale mode uses a single K screen. The halftone preview proof shows a magnified pixel sample from a selected point on the page. It is an RGB simulation, not a calibrated CMYK separation or a press-certified proof; commercial print jobs should use the print provider's RIP, ICC profile, and agreed screening parameters.

Masonry **Batch Convert…** converts the clicked image or current selection to PNG, JPEG, WebP, TIFF, BMP, TGA, or QOI. JPEG quality is configurable. Optional maximum width and height limits preserve aspect ratio and do not enlarge smaller images. Conversion runs in a configurable worker pool, with one file handled at a time by each worker. Output can go beside each source, into a chosen target folder, or into a named subfolder beside each source. Existing files are not overwritten; generated names include the output format and, when size-limited, the resulting dimensions. Animated sources are converted from their first decoded frame.

## Documentation

- [Getting Started](QUICK_START.md) — installation, controls, navigation, printing, batch conversion, editing, appearance, and troubleshooting.
- **In-app Help:** Press **F1** and open **Printing & conversion** for the print and batch-conversion workflow, or use the Keyboard and Mouse tabs for controls.

## Contributors

<!-- contributors:start -->
<table>
  <tr>
    <td align="center"><a href="https://github.com/MobinWeekend"><img src="https://avatars.githubusercontent.com/u/44635056?v=4" width="80" height="80" alt=""><br><sub><b>MobinWeekend</b></sub></a></td>
    <td align="center"><a href="https://github.com/lyqu2026-cpu"><img src="https://avatars.githubusercontent.com/u/334332696?v=4" width="80" height="80" alt=""><br><sub><b>lyqu2026-cpu</b></sub></a></td>
  </tr>
</table>
<!-- contributors:end -->

## AI-assisted development

This project is AI-assisted: AI tools have been used to help develop it.

## License

Licensed under **GPL-3.0-only**. See [LICENSE](LICENSE).

## x86 limitations

32-bit x86 builds do not support RAR archives. RAR support is disabled for this architecture because the upstream `unrar` Rust/native binding fails to link on the 32-bit Windows/MSVC target (the linker reports unresolved `RAR*` API symbols). The RAR dependency and its integration are therefore excluded from x86 builds. ZIP and 7z archive support remain available. 64-bit x64 and ARM64 builds retain RAR support.
