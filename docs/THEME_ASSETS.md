# JPEG Viewer Theme Assets — Stage 9

**Status:** PARTIALLY COMPLETE  
**Schema:** v1 (`docs/THEME_SCHEMA.md`)

## 1. Asset pipeline

Theme loading validates paths, file types, file sizes, and raster dimensions, then reads each referenced resource once into an immutable `Arc<[u8]>`. Stage 9 adds lazy decoding and renderer-owned GPU textures. TOML parsing, asset file reads, and full theme resolution remain event-driven; normal rendering frames reuse the cached resolved theme and `TextureHandle`s.

```text
Theme TOML
   │
   ▼
Schema + path/type/size validation
   │
   ▼
Read bounded bytes once ──► immutable ResolvedThemeAsset
                                  │
                                  ▼ first visible use
                           raster/SVG decoder
                                  │
                                  ▼
                         bounded texture cache
                                  │
                                  ▼
                         egui TextureHandle
```

Each theme has a 64 MiB aggregate asset-byte budget across its unique canonical asset files. References to the same file share one immutable byte buffer and count once against that budget. Per-file limits still apply to every usage (for example, a 24 MiB texture cannot also be used as a 4 MiB preview). A theme texture cache entry is keyed by theme ID, Light/Dark mode, relative asset path, content fingerprint, and requested texture dimension. Successful textures and decode failures are both cached. The cache uses least-recently-used eviction and retains at most 24 entries per egui context. An explicit theme reload produces new content fingerprints, so changed assets cannot reuse stale decoded textures.

## 2. Supported formats and limits

| Asset | Supported formats | Input limit | Decode/render limit |
|---|---|---:|---|
| Preview | PNG, WebP | 4 MiB | 8192 px per side, 16 MP; downsampled to max 512 px |
| Raster icon | PNG, WebP | 24 MiB | 8192 px per side, 16 MP; downsampled to max 192 px |
| Vector icon | SVG | 1 MiB | Rasterized into max 192 × 192 px while preserving aspect ratio |
| Surface texture | PNG, WebP | 24 MiB | 8192 px per side, 16 MP; downsampled to max 512 px |
| Font | Standalone TTF, OTF | 8 MiB | Registered in the egui font definitions |

The 64 MiB aggregate budget applies in addition to the per-file limits above and is enforced while bytes are read.

Raster decodes set image-decoder dimension/allocation limits before decoding and verify the returned RGBA buffer length before creating an egui image. The new theme path calls the central `crate::decoder::decode_theme_raster` API, whose `image`-crate implementation remains in `src/decoder/image_rs.rs`. The supplied baseline still has older direct `image` imports in TGA, GIF, and editing modules; Stage 9 does not refactor those unrelated paths.

TTC collections, WOFF and WOFF2 are rejected. The current font ingestion path accepts standalone TrueType/OpenType files; unsupported containers are not cached as if they could be rendered. The schema's `ui_family`, `monospace_family`, and `fallback_families` are currently descriptive preferences. Existing host font discovery remains the system-font fallback; custom file assets in the `ui_regular`, `ui_bold`, `monospace`, and `emoji` roles are registered when present. The `ui_bold` asset is registered as a namespaced family, but the application does not yet bind it to a separate global bold text style.

## 3. SVG safety and rendering

SVG is treated only as an image. The loader rejects scripts, foreign objects, document entities, event-handler attributes, file/network references, non-local CSS `url(...)` resources, and non-fragment `href`/`xlink:href` values. XML attribute whitespace is normalized before the checks, so spacing around `=` does not bypass them. It permits the standard SVG and XLink namespace declarations used by ordinary SVG documents. SVG parsing and rasterization use the existing `resvg`/`usvg` dependency. Rasterization centers and scales the SVG into the bounded target texture without stretching its intrinsic aspect ratio.

Theme icon files are rendered through the application's normal icon-tint path. For this reason, raster icon resources should normally be monochrome with transparency; a neutral/white tint preserves their original colors.

## 4. Semantic icon overrides

A theme may override semantic icons that correspond to application controls. The following icon categories are mapped: navigation and menu, zoom/fit, caption/window controls, image editing, pin/sidebar state, Masonry/Home, file and queue actions, favorites, playback, settings, and workspace/settings navigation.

The application logo is deliberately excluded. A declared semantic icon overrides only that icon; all unspecified icons continue using the original embedded SVG. A malformed or undecodable custom icon is cached as a failure and falls back to the embedded SVG rather than breaking the control.

## 5. Preview and surface textures

The Settings window displays the active theme's optional preview image, constrained to 320 × 150 UI points while preserving aspect ratio. Preview decoding is lazy and cached.

The `sidebar` texture is painted behind the file/queue sidebar, editing sidebar, and pop-out settings sidebar. If a theme has no `sidebar` texture, the `panel` texture is used. Transparent texels reveal the underlying theme panel fill. Other semantic texture keys (`window`, `surface`, `toolbar`, `titlebar`, and `popup`) are validated and cached, but their painter call sites are deferred until the corresponding UI surfaces are migrated.

## 6. Failure behavior

- Missing or invalid optional preview, icon, or texture data does not invalidate application UI; the related visual falls back to the normal application surface/icon.
- A failed decode is cached to avoid repeating work every frame. An explicit theme reload creates a fresh resolved asset and fingerprint.
- Theme asset file IO remains outside the frame loop. First-use image decode/rasterization is synchronous and bounded; asynchronous decode is not implemented in this stage.
- User-installed theme files remain separate from bundled theme resources.

## 7. Verification status

Stage 9 adds focused Rust tests for supported preview formats, strict standalone font signatures, ordinary SVG namespaces versus external SVG resources, raster downsampling, texture-cache eviction, and cached failures. The tests are written but could not be executed because the current environment has no Cargo/Rust toolchain. Static source validation and all available Python validators/tests are run as part of the Stage 9 delivery.

Outstanding items include actual Rust build/test execution, Windows/Linux UI checks, image visual inspection, application of the schema font-family preference strings, applying the bold face as a global strong-text style, and texture painter integration for the non-sidebar surfaces.
