# JPEG Viewer External Theme Loader and Cache — Stage 3

**Status:** PARTIALLY COMPLETE  
**Schema:** v1 (`docs/THEME_SCHEMA.md`)  
**Runtime UI status:** Stages 4 and 8 connect the adapter and Settings; Stage 9 adds lazy asset decoding and texture rendering. Release packaging and full platform verification remain outstanding.

## 1. Responsibilities

The application-owned model, validation, asset loading, discovery, and preferences remain independent of `egui`. The adapter and renderer are the only framework-facing portions of the external theme subsystem.

```text
src/ui_theme/external/
├── mod.rs          Public crate-level API
├── error.rs        Contextual parse, validation, IO, asset and selection errors
├── model.rs        Application-owned immutable theme and resolved-variant model
├── validation.rs  Strict TOML v1 validation and deterministic diagnostics
├── assets.rs       Safe path resolution, resource checks and cached asset bytes
├── loader.rs       Event-driven file parsing and candidate construction
├── cache.rs        Discovery, ID registry, prepare/commit and explicit reload
├── preferences.rs  Framework-independent feature preference extraction
├── adapter.rs     Resolved model → egui style and custom paint tokens
└── renderer.rs    Lazy image decoding and bounded egui texture cache
```

The `ThemeRegistry` is owned by `ViewerApp`; the active resolved variant is exposed to the renderer through egui context data only after it has been applied. Existing legacy Look selection remains an application-owned fallback policy.

## 2. Loading and validation

- Theme files are limited to 1 MiB and parsed with the direct `toml` dependency. The file is read through a bounded reader so a file that grows after the metadata check cannot force an unbounded allocation.
- Metadata requires a stable ID, display name, valid semantic version, and schema version `1`.
- The loader rejects unknown keys in ordinary v1 tables. Arbitrary future/user metadata is retained only under `[extensions]` and is never executed.
- Required semantic palette roles are checked for every declared variant. Colors, enums, numeric ranges, component tables, preferences, and capabilities are validated before registration.
- A preference must also be declared under `capabilities.preferences`.
- A component style table that requires a capability is rejected when that capability is absent. Opacity values require `window_transparency`, while button-animation values independently require `button_animations`; the two capabilities are not coupled.
- Unknown capability names and unknown semantic icon names are warnings and are ignored safely.
- A light-only or dark-only theme remains exactly that; the loader never creates an inverted variant.

`validation.rs` holds the v1 validator so malformed user-provided files fail with an origin and table/key location before reaching the active theme.

## 3. Resolution and defaults

`ThemeDefinition::resolve_variant` creates a resolved, immutable representation for one appearance mode.

- Variant-specific geometry overrides `[common]` geometry.
- `[common].button_style` and `[common].context_menu_style` fill the corresponding component style only when the variant does not specify one.
- Missing optional geometry/style values receive neutral schema defaults (`normal`, `rounded`, and `standard`). These are generic schema defaults, not a second embedded copy of the JPEG Viewer/native palette.
- There is no inheritance from light to dark or dark to light.
- The resolved representation retains application-level TOML tables; the `egui` adapter maps these values to framework styles and cached painters.

## 4. Discovery and precedence

`ThemeRegistry::discover_default()` searches these locations in order:

1. User-local data: `JPEG Viewer/themes` under the platform's local data directory.
2. User configuration: `JPEG Viewer/themes` under the platform's configuration directory.
3. A `themes` directory beside the executable (portable layout).
4. The conventional Linux `../share/jpeg-viewer/themes` or macOS app-bundle `../Resources/themes` package data directory.
5. The compile-time project `themes/` directory (development builds).
6. `themes/` under the current working directory.

A search root may itself be a theme directory containing `theme.toml`, or a collection directory containing one theme subdirectory per theme. The collection scan is one directory deep and capped at 512 child directories. Earlier roots win duplicate IDs; this allows user themes to shadow bundled themes deliberately. Duplicate IDs produce a diagnostic rather than silently replacing an already registered theme.

After filesystem discovery, any missing built-in IDs are loaded from `include_str!` references to the same four external TOML files in the repository. This embedded fallback protects the built-in appearances if a future package omits the external directory. It does not duplicate their palette data in Rust. Current built-ins do not reference external asset files; themes that do must be present on disk so the loader has an asset root.

Arbitrary file selection is supported by `ThemeRegistry::load_file(path)`. User-installed files are not copied or modified by this loader.

## 5. Asset safety and caching

Referenced assets are resolved relative to the directory containing `theme.toml`.

- Rejects absolute paths, drive prefixes, backslashes, `.`/`..` path components, and empty paths.
- Canonicalizes both theme root and target and rejects paths/symlinks that escape the theme directory. Asset bytes are read through a size-limited reader (limit plus one byte) to enforce the cap even if the file changes after the metadata check.
- Requires a regular file and enforces size limits: theme TOML 1 MiB, preview 4 MiB, font 8 MiB, SVG 1 MiB, raster resources 24 MiB, and 64 MiB total unique asset bytes per theme. Repeated references share one cached byte buffer and are counted once; each reference still obeys its own resource-kind limit.
- Validates supported extensions and resource signatures. PNG dimensions and WebP header dimensions are bounded to 8192 per side and 16 million pixels.
- Fonts are limited to standalone TTF/OTF signatures. TTC collections and WOFF/WOFF2 containers are rejected because the current egui font ingestion path does not support them directly.
- SVG resources are UTF-8 checked and reject script/foreign-object elements, document entities, event-handler attributes, non-local references, and active external URLs.
- Each successfully resolved asset is read once and stored in an `Arc<[u8]>` buffer. Resolved variants share the asset cache.

The loader validates resource signatures, safe SVG content, and raster dimensions before caching bytes. Stage 9 adds lazy raster/SVG decoding and a bounded GPU texture cache: a resource is decoded only when first displayed, and a failed decode is cached as a failure so the UI falls back without repeatedly decoding it. PNG/WebP previews are downsampled for Settings; semantic SVG/PNG/WebP icons can override matching built-in icons; `sidebar` and `panel` textures can be painted behind sidebars. Standalone TTF/OTF assets are accepted and registered with egui; TTC/WOFF/WOFF2 are rejected because the current font ingestion path does not support these containers directly.

## 6. Selection and atomic commit

`ThemeRegistry::prepare_selection(light_id, dark_id, active_mode)` resolves both selected variants before returning a `PreparedThemeSelection`.

The caller then invokes `activate(prepared)` to perform one in-memory commit. If either ID is missing, either requested variant is absent, or asset loading/validation fails, preparation returns an error and does not change the active selection.

`set_active_mode(mode)` switches between the already-resolved light and dark `Arc` values. It performs no parsing, filesystem reads, or asset loading.

`reload_file(path)` builds a replacement candidate first. When the file is part of the active light/dark selection, both selected variants are rebuilt against the candidate before either the registry entry or active selection is changed. A failed parse, validation, asset read, or resolution leaves the old cached definition and active variant intact.

## 7. API outline

```rust
let (mut themes, report) = ThemeRegistry::discover_default();
let prepared = themes.prepare_selection(
    "jpeg-viewer",
    "win98",
    ThemeMode::Light,
)?;
themes.activate(prepared);

// A later system/light/dark change uses the already cached pair.
themes.set_active_mode(ThemeMode::Dark)?;
```

The application now calls this API from `ViewerApp`. Settings persistence, live preview, Save/Discard restoration, and the `egui` conversion adapter are connected. Stage 9 adds lazy asset rendering on first visible use.

## 8. Stage 3 verification and limitations

Added Rust unit tests cover minimal TOML validation, malformed TOML errors, v1 schema rejection, missing dark variant behavior, asset path traversal, absolute/Windows path rejection, SVG active-content rejection, embedded theme discovery, cached appearance switching, and failed-selection atomicity.

The execution environment has no `cargo`, `rustc`, `rustfmt`, or `rust-analyzer`. Therefore these Rust tests, formatting, and compilation could not be run. The four existing theme files still pass `python3 scripts/validate_themes.py`; the packaging metadata validator and five release-helper Python tests pass. Those Python checks do not prove Rust compilation or runtime behavior.
