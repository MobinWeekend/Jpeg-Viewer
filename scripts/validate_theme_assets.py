#!/usr/bin/env python3
"""Static guardrails for external theme asset decoding/rendering (Stage 9)."""
from __future__ import annotations

import re
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]


def read(path: str) -> str:
    return (ROOT / path).read_text(encoding="utf-8")


def require(condition: bool, message: str) -> None:
    if not condition:
        raise AssertionError(message)


def main() -> int:
    assets = read("src/ui_theme/external/assets.rs")
    renderer = read("src/ui_theme/external/renderer.rs")
    external_mod = read("src/ui_theme/external/mod.rs")
    decoder_mod = read("src/decoder/mod.rs")
    image_decoder = read("src/decoder/image_rs.rs")
    svg_icons = read("src/app/ui/svg_icons.rs")
    settings_ui = read("src/app/settings_menu/external_themes.rs")
    sidebar_helper = read("src/app/ui/theme_assets.rs")
    ui_mod = read("src/app/ui/mod.rs")
    docs = read("docs/THEME_ASSETS.md")
    loader_docs = read("docs/THEME_LOADER.md")
    schema_docs = read("docs/THEME_SCHEMA.md")

    require(external_mod.count("mod renderer;") == 1,
            "external module must declare the renderer exactly once")
    require(external_mod.count("pub use renderer::{") == 1,
            "renderer API must be exported exactly once")
    require("pub(crate) mod theme_assets;" in ui_mod,
            "sidebar texture helper must be accessible to queue/sidebar modules")

    require("MAX_RASTER_DIMENSION: u32 = 8192" in assets,
            "asset validation must enforce the maximum raster side length")
    require("MAX_RASTER_PIXELS: u64 = 16 * 1024 * 1024" in assets,
            "asset validation must enforce the 16-megapixel ceiling")
    require("MAX_THEME_ASSET_BYTES: u64 = 64 * 1024 * 1024" in assets
            and "ensure_theme_asset_budget" in assets
            and "by_canonical_path" in assets,
            "theme asset loading must deduplicate paths and enforce a 64 MiB aggregate budget")
    require('ext == "webp"' in assets and "validate_webp(bytes)?" in assets,
            "WebP preview/icon/texture validation must be enabled")
    require('"ttf" | "otf"' in assets and "is_supported_standalone_font" in assets,
            "only standalone TTF/OTF resources may be loaded")
    require('starts_with(b"ttcf")' not in assets
            and 'starts_with(b"wOFF")' not in assets
            and 'starts_with(b"wOF2")' not in assets,
            "TTC/WOFF/WOFF2 containers must not pass the standalone font signature check")

    require("decode_theme_raster" in image_decoder and "set_limits(limits)" in image_decoder,
            "raster decoding must apply decoder limits before allocating image buffers")
    require("MAX_PIXELS: u64 = 16 * 1024 * 1024" in image_decoder
            and "MAX_DECODER_ALLOCATION: u64 = 128 * 1024 * 1024" in image_decoder,
            "decoder allocation and megapixel limits must remain explicit")
    require("pub(crate) use image_rs::decode_theme_raster;" in decoder_mod,
            "theme raster decoding must use the existing decoder boundary")

    # The new theme path must use the existing decoder boundary. Other legacy
    # modules still import `image` directly (TGA, GIF and editing); this stage
    # deliberately does not refactor those unrelated code paths.
    require("image::" not in renderer and "use image" not in assets,
            "theme renderer/assets must not import the image crate directly")
    require("decode_theme_raster" in renderer,
            "theme renderer must route raster decoding through the central decoder API")

    require("MAX_TEXTURE_CACHE_ENTRIES: usize = 24" in renderer,
            "GPU theme texture cache must remain bounded")
    for term in ("fingerprint", "VecDeque", "CachedTexture::Failed", "rasterize_svg", "load_texture"):
        require(term in renderer, f"theme renderer is missing {term}")
    require("active_theme_preview_texture(ctx)" in settings_ui,
            "Settings must render the optional active theme preview")
    require("preview texture" in settings_ui.lower() or "Theme preview" in settings_ui,
            "Settings preview helper must expose the preview image")
    require("active_theme_icon_texture" in svg_icons and "icon_texture(ctx, icon)" in svg_icons,
            "custom semantic icons must fall back to embedded application SVGs")
    require("Self::AppLogo => None" in svg_icons,
            "theme icon overrides must not replace the application logo")
    for path in (
        "src/app/ui/central_panel.rs",
        "src/app/ui/editing.rs",
        "src/app/queues/sidebar.rs",
    ):
        source = read(path)
        require("paint_sidebar_texture" in source,
                f"theme sidebar texture painter is not connected in {path}")
    require('"panel"' in sidebar_helper and '"sidebar"' in sidebar_helper,
            "sidebar surfaces must fall back to the panel texture")

    require("standard SVG and XLink namespace" in docs and "http://www.w3.org/2000/svg" in assets,
            "safe SVG validation must accept standard namespace declarations")
    require("normalize_attribute_spacing" in assets and "contains_event_handler_attribute" in assets,
            "SVG safety checks must normalize XML attribute spacing and reject event handlers")
    require("16 MP" in docs and "512 px" in docs,
            "asset documentation must state bounded raster and texture limits")
    require("16 million pixels" in loader_docs,
            "loader documentation must match the runtime raster ceiling")
    require("PNG/WebP" in schema_docs and "monochrome/alpha" in schema_docs,
            "schema docs must describe supported raster formats and icon tinting")
    require((ROOT / "docs/THEME_ASSETS.md").is_file(),
            "theme asset architecture report must be included")

    # Ensure every custom icon key emitted by SvgIcon::theme_key is accepted by the loader.
    match = re.search(
        r"pub\(crate\) const fn theme_key\(self\).*?match self \{(.*?)\n\s*\}\n\s*\}",
        svg_icons,
        re.DOTALL,
    )
    supported = re.search(r"fn known_semantic_icon\(name: &str\).*?matches!\(\s*name,(.*?)\n\s*\)\s*\}",
                          assets, re.DOTALL)
    require(match is not None and supported is not None,
            "semantic icon mapping/allowlist could not be located")
    emitted_keys = re.findall(r'=> Some\("([a-z0-9_]+)"\)', match.group(1))
    allowed_keys = set(re.findall(r'"([a-z0-9_]+)"', supported.group(1)))
    missing = sorted(set(emitted_keys) - allowed_keys)
    require(not missing, f"semantic icon keys are rejected by the loader: {missing}")

    enum_table = re.search(r"svg_icons!\s*\{(.*?)^\}", svg_icons, re.DOTALL | re.MULTILINE)
    require(enum_table is not None, "SvgIcon variant table could not be located")
    variants = set(re.findall(r"^\s*([A-Za-z0-9_]+)\s*=>", enum_table.group(1), re.MULTILINE))
    explicitly_handled = set(re.findall(r"Self::([A-Za-z0-9_]+)", match.group(1)))
    require(variants == explicitly_handled,
            f"every SvgIcon must have an explicit theme mapping or be excluded: {sorted(variants - explicitly_handled)}")

    print("Stage 9 theme asset validation passed.")
    print("Validated safe formats, bounded decode/cache, preview rendering, semantic icon fallback, sidebar textures, and decoder isolation.")
    return 0


if __name__ == "__main__":
    try:
        raise SystemExit(main())
    except (AssertionError, OSError) as exc:
        print(f"Stage 9 theme asset validation failed: {exc}", file=sys.stderr)
        raise SystemExit(1)
