//! Safe, one-time theme asset resolution.
//!
//! Asset bytes are retained in shared immutable buffers. The UI adapter lazily
//! decodes/rasterizes only assets that are actually displayed and caches their
//! GPU textures with bounded lifetime.

use std::collections::{BTreeMap, HashMap};
use std::fs;
use std::io::Read;
use std::path::{Component, Path, PathBuf};
use std::sync::Arc;

use toml::{Table, Value};

use super::ThemeError;
use super::model::{ThemeMetadata, ThemeMode};

const MAX_PREVIEW_BYTES: u64 = 4 * 1024 * 1024;
const MAX_FONT_BYTES: u64 = 8 * 1024 * 1024;
const MAX_VECTOR_ICON_BYTES: u64 = 1 * 1024 * 1024;
const MAX_RASTER_ASSET_BYTES: u64 = 24 * 1024 * 1024;
const MAX_RASTER_DIMENSION: u32 = 8192;
const MAX_RASTER_PIXELS: u64 = 16 * 1024 * 1024;
const MAX_THEME_ASSET_BYTES: u64 = 64 * 1024 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ThemeAssetKind {
    Preview,
    Font,
    VectorIcon,
    RasterIcon,
    Texture,
}

#[derive(Debug)]
pub struct ResolvedThemeAsset {
    pub kind: ThemeAssetKind,
    pub relative_path: PathBuf,
    bytes: Arc<[u8]>,
    /// Content fingerprint used to invalidate decoded texture caches after reload.
    pub fingerprint: u64,
}

impl ResolvedThemeAsset {
    pub fn bytes(&self) -> &[u8] {
        &self.bytes
    }
}

#[derive(Debug, Default)]
pub struct ThemeAssets {
    pub preview: Option<Arc<ResolvedThemeAsset>>,
    /// Keys are `light.ui_regular`, `dark.emoji`, etc.
    pub fonts: BTreeMap<String, Arc<ResolvedThemeAsset>>,
    /// Keys are `light.open`, `dark.close`, etc.
    pub icons: BTreeMap<String, Arc<ResolvedThemeAsset>>,
    /// Keys are `light.panel`, `dark.panel`, etc.
    pub textures: BTreeMap<String, Arc<ResolvedThemeAsset>>,
}

impl ThemeAssets {
    pub fn font(&self, mode: ThemeMode, key: &str) -> Option<&ResolvedThemeAsset> {
        self.fonts.get(&asset_key(mode, key)).map(Arc::as_ref)
    }

    pub fn icon(&self, mode: ThemeMode, key: &str) -> Option<&ResolvedThemeAsset> {
        self.icons.get(&asset_key(mode, key)).map(Arc::as_ref)
    }

    pub fn texture(&self, mode: ThemeMode, key: &str) -> Option<&ResolvedThemeAsset> {
        self.textures.get(&asset_key(mode, key)).map(Arc::as_ref)
    }
}

fn asset_key(mode: ThemeMode, key: &str) -> String {
    format!("{}.{}", mode.table_name(), key)
}

#[derive(Default)]
struct AssetLoadCache {
    total_bytes: u64,
    by_canonical_path: HashMap<PathBuf, CachedAssetBytes>,
}

struct CachedAssetBytes {
    bytes: Arc<[u8]>,
    fingerprint: u64,
}

pub(crate) fn resolve_theme_assets(
    metadata: &ThemeMetadata,
    light: Option<&Table>,
    dark: Option<&Table>,
    root: Option<&Path>,
    origin: &str,
) -> Result<Arc<ThemeAssets>, ThemeError> {
    let mut resolved = ThemeAssets::default();
    let mut asset_cache = AssetLoadCache::default();

    if let Some(preview) = metadata.preview.as_deref() {
        let root = root.ok_or_else(|| {
            asset_error(
                origin,
                preview,
                "asset root is unavailable for an embedded theme",
            )
        })?;
        resolved.preview = Some(load_asset(
            root,
            preview,
            ThemeAssetKind::Preview,
            origin,
            &mut asset_cache,
        )?);
    }

    for (mode, variant) in [(ThemeMode::Light, light), (ThemeMode::Dark, dark)] {
        let Some(variant) = variant else {
            continue;
        };

        if let Some(fonts) = variant.get("fonts").and_then(Value::as_table) {
            for key in ["ui_regular", "ui_bold", "monospace", "emoji"] {
                if let Some(path) = fonts.get(key).and_then(Value::as_str) {
                    let root = root.ok_or_else(|| {
                        asset_error(
                            origin,
                            path,
                            "asset root is unavailable for an embedded theme",
                        )
                    })?;
                    let asset =
                        load_asset(root, path, ThemeAssetKind::Font, origin, &mut asset_cache)?;
                    resolved.fonts.insert(asset_key(mode, key), asset);
                }
            }
        }

        if let Some(icons) = variant.get("icons").and_then(Value::as_table) {
            for (key, value) in icons {
                let Some(path) = value.as_str() else {
                    continue;
                };
                if !known_semantic_icon(key) {
                    // The schema validator already reported the unsupported
                    // semantic key; do not touch or load its referenced file.
                    continue;
                }
                let root = root.ok_or_else(|| {
                    asset_error(
                        origin,
                        path,
                        "asset root is unavailable for an embedded theme",
                    )
                })?;
                // Resolve each path exactly once. The extension selects the
                // permitted decoder family; the resource header validates it.
                let requested_kind = match extension(path).as_deref() {
                    Some("png" | "webp") => ThemeAssetKind::RasterIcon,
                    _ => ThemeAssetKind::VectorIcon,
                };
                let asset = load_asset(root, path, requested_kind, origin, &mut asset_cache)?;
                resolved.icons.insert(asset_key(mode, key), asset);
            }
        }

        if let Some(textures) = variant.get("textures").and_then(Value::as_table) {
            for (key, value) in textures {
                let Some(path) = value.as_str() else {
                    continue;
                };
                let root = root.ok_or_else(|| {
                    asset_error(
                        origin,
                        path,
                        "asset root is unavailable for an embedded theme",
                    )
                })?;
                let asset = load_asset(
                    root,
                    path,
                    ThemeAssetKind::Texture,
                    origin,
                    &mut asset_cache,
                )?;
                resolved.textures.insert(asset_key(mode, key), asset);
            }
        }
    }

    Ok(Arc::new(resolved))
}

fn load_asset(
    root: &Path,
    relative: &str,
    requested_kind: ThemeAssetKind,
    origin: &str,
    cache: &mut AssetLoadCache,
) -> Result<Arc<ResolvedThemeAsset>, ThemeError> {
    let relative_path = validate_relative_path(relative)
        .map_err(|message| asset_error(origin, relative, message))?;
    let canonical_root = fs::canonicalize(root).map_err(|error| {
        asset_error(
            origin,
            relative,
            format!("cannot resolve theme root: {error}"),
        )
    })?;
    let candidate = canonical_root.join(&relative_path);
    let canonical_file = fs::canonicalize(&candidate).map_err(|error| {
        asset_error(
            origin,
            relative,
            format!("referenced asset does not exist: {error}"),
        )
    })?;
    if !canonical_file.starts_with(&canonical_root) {
        return Err(asset_error(
            origin,
            relative,
            "resolved path escapes the theme directory (including through a symlink)",
        ));
    }

    let metadata = fs::metadata(&canonical_file)
        .map_err(|error| asset_error(origin, relative, format!("cannot inspect asset: {error}")))?;
    if !metadata.is_file() {
        return Err(asset_error(
            origin,
            relative,
            "asset path is not a regular file",
        ));
    }
    let size = metadata.len();
    let limit = size_limit(requested_kind, relative);
    if size == 0 || size > limit {
        return Err(asset_error(
            origin,
            relative,
            format!("asset size must be between 1 byte and {limit} bytes"),
        ));
    }

    let (bytes, fingerprint) = if let Some(cached) = cache.by_canonical_path.get(&canonical_file) {
        if cached.bytes.len() as u64 != size {
            return Err(asset_error(
                origin,
                relative,
                "asset changed while the theme was being resolved; reload the theme",
            ));
        }
        (cached.bytes.clone(), cached.fingerprint)
    } else {
        ensure_theme_asset_budget(cache.total_bytes, size)
            .map_err(|message| asset_error(origin, relative, message))?;
        let bytes = read_bounded(&canonical_file, limit).map_err(|error| {
            asset_error(origin, relative, format!("cannot read asset: {error}"))
        })?;
        if bytes.is_empty() || bytes.len() as u64 > limit {
            return Err(asset_error(
                origin,
                relative,
                format!("asset size must be between 1 byte and {limit} bytes"),
            ));
        }
        ensure_theme_asset_budget(cache.total_bytes, bytes.len() as u64)
            .map_err(|message| asset_error(origin, relative, message))?;
        let mut hasher = std::collections::hash_map::DefaultHasher::new();
        std::hash::Hash::hash(&bytes, &mut hasher);
        let fingerprint = std::hash::Hasher::finish(&hasher);
        let bytes: Arc<[u8]> = Arc::from(bytes);
        cache.total_bytes += bytes.len() as u64;
        cache.by_canonical_path.insert(
            canonical_file.clone(),
            CachedAssetBytes {
                bytes: bytes.clone(),
                fingerprint,
            },
        );
        (bytes, fingerprint)
    };

    if bytes.len() as u64 > limit {
        return Err(asset_error(
            origin,
            relative,
            format!("asset size must be between 1 byte and {limit} bytes"),
        ));
    }
    let kind = validate_asset_bytes(requested_kind, relative, &bytes)
        .map_err(|message| asset_error(origin, relative, message))?;

    Ok(Arc::new(ResolvedThemeAsset {
        kind,
        relative_path,
        bytes,
        fingerprint,
    }))
}

fn ensure_theme_asset_budget(current: u64, additional: u64) -> Result<(), &'static str> {
    if current
        .checked_add(additional)
        .is_none_or(|total| total > MAX_THEME_ASSET_BYTES)
    {
        return Err("combined theme asset size exceeds the 64 MiB per-theme limit");
    }
    Ok(())
}

fn read_bounded(path: &Path, limit: u64) -> std::io::Result<Vec<u8>> {
    let file = fs::File::open(path)?;
    let mut bytes = Vec::new();
    file.take(limit.saturating_add(1)).read_to_end(&mut bytes)?;
    Ok(bytes)
}

fn validate_relative_path(value: &str) -> Result<PathBuf, &'static str> {
    if value.trim().is_empty() {
        return Err("asset path must not be empty");
    }
    if value.contains('\\') || value.contains(':') {
        return Err("asset paths must use relative UTF-8 paths with '/' separators");
    }
    if value
        .split('/')
        .any(|component| matches!(component, "." | ".."))
    {
        return Err("'.' and '..' path components are not allowed");
    }
    let path = Path::new(value);
    if path.is_absolute() {
        return Err("absolute asset paths are not allowed");
    }
    for component in path.components() {
        match component {
            Component::Normal(_) => {}
            Component::CurDir | Component::ParentDir => {
                return Err("'.' and '..' path components are not allowed");
            }
            Component::RootDir | Component::Prefix(_) => {
                return Err("absolute paths and platform prefixes are not allowed");
            }
        }
    }
    Ok(path.to_path_buf())
}

fn size_limit(kind: ThemeAssetKind, _path: &str) -> u64 {
    match kind {
        ThemeAssetKind::Preview => MAX_PREVIEW_BYTES,
        ThemeAssetKind::Font => MAX_FONT_BYTES,
        ThemeAssetKind::VectorIcon => MAX_VECTOR_ICON_BYTES,
        ThemeAssetKind::RasterIcon | ThemeAssetKind::Texture => MAX_RASTER_ASSET_BYTES,
    }
}

fn validate_asset_bytes(
    requested: ThemeAssetKind,
    path: &str,
    bytes: &[u8],
) -> Result<ThemeAssetKind, &'static str> {
    let ext = extension(path).ok_or("asset must have a supported file extension")?;
    match requested {
        ThemeAssetKind::Preview => {
            if ext == "png" {
                if !is_png(bytes) {
                    return Err("PNG preview signature is invalid");
                }
                validate_png_dimensions(bytes)?;
            } else if ext == "webp" {
                validate_webp(bytes)?;
            } else {
                return Err("theme preview must use PNG or WebP");
            }
            Ok(ThemeAssetKind::Preview)
        }
        ThemeAssetKind::Font => {
            if !matches!(ext.as_str(), "ttf" | "otf") {
                return Err(
                    "font assets must use standalone TTF or OTF files; TTC/WOFF/WOFF2 are not supported",
                );
            }
            if !is_supported_standalone_font(bytes) {
                return Err(
                    "font file must contain a standalone TrueType/OpenType signature; collections and web-font containers are unsupported",
                );
            }
            Ok(ThemeAssetKind::Font)
        }
        ThemeAssetKind::VectorIcon => {
            if ext != "svg" {
                return Err("vector icons must use SVG; raster icons must use PNG or WebP");
            }
            validate_svg(bytes)?;
            Ok(ThemeAssetKind::VectorIcon)
        }
        ThemeAssetKind::RasterIcon | ThemeAssetKind::Texture => {
            if ext == "png" {
                if !is_png(bytes) {
                    return Err("PNG file signature is invalid");
                }
                validate_png_dimensions(bytes)?;
            } else if ext == "webp" {
                validate_webp(bytes)?;
            } else {
                return Err("raster theme resources must use PNG or WebP");
            }
            Ok(requested)
        }
    }
}

fn extension(path: &str) -> Option<String> {
    Path::new(path)
        .extension()
        .and_then(|extension| extension.to_str())
        .map(str::to_ascii_lowercase)
}

fn is_png(bytes: &[u8]) -> bool {
    bytes.starts_with(b"\x89PNG\r\n\x1a\n")
}

fn validate_png_dimensions(bytes: &[u8]) -> Result<(), &'static str> {
    if bytes.len() < 24
        || !is_png(bytes)
        || &bytes[12..16] != b"IHDR"
        || u32::from_be_bytes([bytes[8], bytes[9], bytes[10], bytes[11]]) != 13
    {
        return Err("PNG header is truncated or invalid");
    }
    let width = u32::from_be_bytes([bytes[16], bytes[17], bytes[18], bytes[19]]);
    let height = u32::from_be_bytes([bytes[20], bytes[21], bytes[22], bytes[23]]);
    validate_dimensions(width, height)
}

fn validate_webp(bytes: &[u8]) -> Result<(), &'static str> {
    if bytes.len() < 30 || &bytes[0..4] != b"RIFF" || &bytes[8..12] != b"WEBP" {
        return Err("WebP file signature is invalid or truncated");
    }
    let riff_size = u32::from_le_bytes([bytes[4], bytes[5], bytes[6], bytes[7]]) as u64;
    if riff_size + 8 != bytes.len() as u64 {
        return Err("WebP RIFF size does not match the file length");
    }
    let chunk_size = u32::from_le_bytes([bytes[16], bytes[17], bytes[18], bytes[19]]);

    let (width, height) = match &bytes[12..16] {
        b"VP8X" if chunk_size == 10 => {
            let width = 1 + u32::from_le_bytes([bytes[24], bytes[25], bytes[26], 0]);
            let height = 1 + u32::from_le_bytes([bytes[27], bytes[28], bytes[29], 0]);
            (width, height)
        }
        b"VP8L" if chunk_size >= 5 && bytes[20] == 0x2F => {
            let bits = u32::from_le_bytes([bytes[21], bytes[22], bytes[23], bytes[24]]);
            ((bits & 0x3FFF) + 1, ((bits >> 14) & 0x3FFF) + 1)
        }
        b"VP8 " if chunk_size >= 10 && bytes[23..26] == [0x9D, 0x01, 0x2A] => {
            let width = u16::from_le_bytes([bytes[26], bytes[27]]) & 0x3FFF;
            let height = u16::from_le_bytes([bytes[28], bytes[29]]) & 0x3FFF;
            (u32::from(width), u32::from(height))
        }
        _ => return Err("unsupported or malformed WebP bitstream header"),
    };
    validate_dimensions(width, height)
}

fn validate_dimensions(width: u32, height: u32) -> Result<(), &'static str> {
    if width == 0
        || height == 0
        || width > MAX_RASTER_DIMENSION
        || height > MAX_RASTER_DIMENSION
        || u64::from(width) * u64::from(height) > MAX_RASTER_PIXELS
    {
        return Err("raster dimensions exceed the theme asset safety limits");
    }
    Ok(())
}

fn is_supported_standalone_font(bytes: &[u8]) -> bool {
    // epaint consumes individual SFNT TrueType/OpenType faces. TTC collections
    // and WOFF/WOFF2 web containers are not standalone faces and are rejected.
    bytes.starts_with(b"\x00\x01\x00\x00")
        || bytes.starts_with(b"OTTO")
        || bytes.starts_with(b"true")
}

fn validate_svg(bytes: &[u8]) -> Result<(), &'static str> {
    let source = std::str::from_utf8(bytes).map_err(|_| "SVG must be valid UTF-8")?;
    let lower = source.to_ascii_lowercase();
    if !lower.contains("<svg") {
        return Err("SVG document has no <svg> root element");
    }

    // XML permits whitespace around an attribute's equals sign. Normalize it
    // before security checks so forms such as `onload =` or `href =` cannot
    // bypass the checks below.
    let normalized = normalize_attribute_spacing(&lower);

    // SVG namespace URIs are required by many ordinary documents and are not
    // external image references. Remove only these exact namespace attributes
    // before rejecting every other HTTP(S) URL in the document.
    let without_standard_namespaces = normalized
        .replace("xmlns=\"http://www.w3.org/2000/svg\"", "")
        .replace("xmlns='http://www.w3.org/2000/svg'", "")
        .replace("xmlns:xlink=\"http://www.w3.org/1999/xlink\"", "")
        .replace("xmlns:xlink='http://www.w3.org/1999/xlink'", "");
    if without_standard_namespaces.contains("http://")
        || without_standard_namespaces.contains("https://")
    {
        return Err("SVG must not reference external network resources");
    }
    if contains_event_handler_attribute(&normalized) {
        return Err("SVG event-handler attributes are not permitted");
    }
    for forbidden in [
        "<script",
        "<foreignobject",
        "<!doctype",
        "<!entity",
        "javascript:",
        "file:",
        "@import",
        "onload=",
        "onclick=",
        "onerror=",
        "onmouseover=",
        "onfocus=",
        "onbegin=",
        "onend=",
    ] {
        if normalized.contains(forbidden) {
            return Err("SVG contains scripts, external references, entities, or active content");
        }
    }
    let mut css_rest = normalized.as_str();
    while let Some(index) = css_rest.find("url(") {
        css_rest = css_rest[index + 4..].trim_start();
        if !css_rest.starts_with('#') {
            return Err("SVG CSS must not reference external resources");
        }
        if let Some(end) = css_rest.find(')') {
            css_rest = &css_rest[end + 1..];
        } else {
            return Err("SVG contains an unterminated local URL reference");
        }
    }

    // Permit local fragment references (href="#gradient") but reject any
    // path/URL that could make the renderer load an external document.
    for marker in ["href=\"", "href='", "xlink:href=\"", "xlink:href='"] {
        let mut rest = normalized.as_str();
        while let Some(index) = rest.find(marker) {
            rest = &rest[index + marker.len()..];
            let quote = marker.chars().last().unwrap_or('"');
            if !rest.starts_with('#') {
                return Err("SVG href attributes may only reference local fragment IDs");
            }
            if let Some(end) = rest.find(quote) {
                rest = &rest[end + quote.len_utf8()..];
            } else {
                break;
            }
        }
    }
    Ok(())
}

fn contains_event_handler_attribute(source: &str) -> bool {
    source.split_ascii_whitespace().any(|token| {
        let Some((name, _)) = token.split_once('=') else {
            return false;
        };
        let name = name
            .trim_start_matches(|character| matches!(character, '<' | '/' | ':'))
            .trim_end_matches(|character| matches!(character, '>' | '/'));
        name.starts_with("on")
    })
}

fn normalize_attribute_spacing(source: &str) -> String {
    let mut normalized = String::with_capacity(source.len());
    let mut chars = source.chars().peekable();
    while let Some(character) = chars.next() {
        if character == '=' {
            while normalized
                .as_bytes()
                .last()
                .is_some_and(|byte| byte.is_ascii_whitespace())
            {
                normalized.pop();
            }
            normalized.push('=');
            while chars.peek().is_some_and(|next| next.is_ascii_whitespace()) {
                chars.next();
            }
        } else {
            normalized.push(character);
        }
    }
    normalized
}

fn known_semantic_icon(name: &str) -> bool {
    matches!(
        name,
        "open"
            | "folder"
            | "close"
            | "save"
            | "settings"
            | "help"
            | "back"
            | "forward"
            | "play"
            | "pause"
            | "stop"
            | "next"
            | "previous"
            | "zoom_in"
            | "zoom_out"
            | "one_to_one"
            | "fit"
            | "maximize"
            | "minimize"
            | "restore"
            | "menu"
            | "search"
            | "refresh"
            | "favorite"
            | "favorite_outline"
            | "favorite_filled"
            | "compare"
            | "delete"
            | "copy"
            | "information"
            | "warning"
            | "error"
            | "eye"
            | "undo"
            | "redo"
            | "rotate_left"
            | "rotate_right"
            | "flip_horizontal"
            | "flip_vertical"
            | "crop"
            | "resize"
            | "brightness"
            | "contrast"
            | "saturation"
            | "hue"
            | "fullscreen"
            | "pin"
            | "unpin"
            | "sidebar_show"
            | "sidebar_hide"
            | "masonry"
            | "home"
            | "share"
            | "locate"
            | "queue"
            | "reorder"
            | "archive"
            | "new_tab"
            | "move"
            | "edit"
            | "open_with"
            | "rename"
            | "folder_tree"
            | "wrap"
            | "inspect"
            | "raw"
            | "exit"
            | "sleep"
            | "interval"
            | "loop"
            | "transition"
            | "motion"
            | "palette"
            | "layout"
            | "general"
            | "viewing"
            | "window_frame"
            | "cache"
            | "performance"
            | "virtual_texture"
            | "reset"
            | "updates"
            | "settings_file"
            | "interface"
            | "input"
            | "image"
            | "startup"
    )
}

fn asset_error(origin: &str, asset: &str, message: impl Into<String>) -> ThemeError {
    ThemeError::Asset {
        origin: origin.to_owned(),
        asset: asset.to_owned(),
        message: message.into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_parent_directory_traversal() {
        assert!(validate_relative_path("../outside.png").is_err());
        assert!(validate_relative_path("assets/../../outside.png").is_err());
        assert!(validate_relative_path("assets/./inside.png").is_err());
    }

    #[test]
    fn rejects_absolute_and_windows_paths() {
        assert!(validate_relative_path("/etc/passwd").is_err());
        assert!(validate_relative_path("C:/Windows/font.ttf").is_err());
        assert!(validate_relative_path("assets\\font.ttf").is_err());
    }

    #[test]
    fn accepts_normal_relative_asset_paths() {
        assert_eq!(
            validate_relative_path("assets/fonts/ui.ttf").unwrap(),
            PathBuf::from("assets/fonts/ui.ttf")
        );
    }

    #[test]
    fn rejects_active_svg_content() {
        assert!(validate_svg(b"<svg><script>alert(1)</script></svg>").is_err());
        assert!(
            validate_svg(b"<svg><image href=\"https://example.invalid/a.png\"/></svg>").is_err()
        );
    }

    #[test]
    fn accepts_local_svg_fragment_references() {
        assert!(validate_svg(b"<svg><defs id=\"x\"/><rect fill=\"url(#x)\"/></svg>").is_ok());
    }

    #[test]
    fn accepts_standard_svg_namespace_but_rejects_external_resources() {
        assert!(validate_svg(
            br#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="12"><rect width="24" height="12"/></svg>"#
        ).is_ok());
        assert!(validate_svg(
            br#"<svg xmlns="http://www.w3.org/2000/svg"><image href="https://example.invalid/a.png"/></svg>"#
        ).is_err());
        assert!(
            validate_svg(
                br#"<svg xmlns = "http://www.w3.org/2000/svg" onload = "run()"><rect/></svg>"#
            )
            .is_err()
        );
        assert!(validate_svg(br#"<svg><image href = "../outside.svg"/></svg>"#).is_err());
        assert!(validate_svg(br#"<svg><rect onfocusin = "run()"/></svg>"#).is_err());
    }

    #[test]
    fn accepts_png_and_webp_previews() {
        let mut png = b"\x89PNG\r\n\x1a\n".to_vec();
        png.extend_from_slice(&13_u32.to_be_bytes());
        png.extend_from_slice(b"IHDR");
        png.extend_from_slice(&1_u32.to_be_bytes());
        png.extend_from_slice(&1_u32.to_be_bytes());
        assert_eq!(
            validate_asset_bytes(ThemeAssetKind::Preview, "preview.png", &png),
            Ok(ThemeAssetKind::Preview)
        );

        let mut webp = vec![0_u8; 30];
        webp[0..4].copy_from_slice(b"RIFF");
        webp[4..8].copy_from_slice(&22_u32.to_le_bytes());
        webp[8..12].copy_from_slice(b"WEBP");
        webp[12..16].copy_from_slice(b"VP8X");
        webp[16..20].copy_from_slice(&10_u32.to_le_bytes());
        assert_eq!(
            validate_asset_bytes(ThemeAssetKind::Preview, "preview.webp", &webp),
            Ok(ThemeAssetKind::Preview)
        );
        let mut truncated_riff = webp.clone();
        truncated_riff[4..8].copy_from_slice(&21_u32.to_le_bytes());
        assert!(
            validate_asset_bytes(ThemeAssetKind::Preview, "preview.webp", &truncated_riff).is_err()
        );
    }

    #[test]
    fn only_accepts_standalone_ttf_and_otf_font_signatures() {
        assert_eq!(
            validate_asset_bytes(ThemeAssetKind::Font, "font.ttf", b"\x00\x01\x00\x00face"),
            Ok(ThemeAssetKind::Font)
        );
        assert_eq!(
            validate_asset_bytes(ThemeAssetKind::Font, "font.otf", b"OTTOface"),
            Ok(ThemeAssetKind::Font)
        );
        assert!(validate_asset_bytes(ThemeAssetKind::Font, "font.ttf", b"ttcfCOLL").is_err());
        assert!(validate_asset_bytes(ThemeAssetKind::Font, "font.ttf", b"wOFFwebfont").is_err());
        assert!(validate_asset_bytes(ThemeAssetKind::Font, "font.ttf", b"wOF2webfont").is_err());
        assert!(validate_asset_bytes(ThemeAssetKind::Font, "font.woff2", b"wOF2webfont").is_err());
    }

    #[test]
    fn rejects_raster_assets_with_mismatched_extensions() {
        assert!(
            validate_asset_bytes(ThemeAssetKind::RasterIcon, "icon.jpg", b"not an image").is_err()
        );
        assert!(
            validate_asset_bytes(ThemeAssetKind::Texture, "texture.svg", b"<svg></svg>").is_err()
        );
    }

    #[test]
    fn theme_asset_budget_enforces_64_mib_limit() {
        assert!(ensure_theme_asset_budget(0, MAX_THEME_ASSET_BYTES).is_ok());
        assert!(ensure_theme_asset_budget(MAX_THEME_ASSET_BYTES - 1, 2).is_err());
        assert!(ensure_theme_asset_budget(u64::MAX, 1).is_err());
    }

    #[test]
    fn repeated_asset_paths_share_one_bounded_read() {
        let unique = std::process::id();
        let root = std::env::temp_dir().join(format!("jpeg-viewer-theme-shared-asset-{unique}"));
        std::fs::create_dir_all(&root).unwrap();
        let mut png = b"\x89PNG\r\n\x1a\n".to_vec();
        png.extend_from_slice(&13_u32.to_be_bytes());
        png.extend_from_slice(b"IHDR");
        png.extend_from_slice(&1_u32.to_be_bytes());
        png.extend_from_slice(&1_u32.to_be_bytes());
        std::fs::write(root.join("shared.png"), &png).unwrap();

        let mut cache = AssetLoadCache::default();
        let preview = load_asset(
            &root,
            "shared.png",
            ThemeAssetKind::Preview,
            "test-theme",
            &mut cache,
        )
        .unwrap();
        let texture = load_asset(
            &root,
            "shared.png",
            ThemeAssetKind::Texture,
            "test-theme",
            &mut cache,
        )
        .unwrap();

        assert_eq!(cache.total_bytes, png.len() as u64);
        assert_eq!(cache.by_canonical_path.len(), 1);
        assert!(Arc::ptr_eq(&preview.bytes, &texture.bytes));
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn bounded_reader_reads_at_most_limit_plus_one_bytes() {
        let unique = std::process::id();
        let path = std::env::temp_dir().join(format!("jpeg-viewer-theme-bounded-read-{unique}"));
        std::fs::write(&path, vec![b'x'; 128]).unwrap();
        let bytes = read_bounded(&path, 12).unwrap();
        assert_eq!(bytes.len(), 13);
        let _ = std::fs::remove_file(path);
    }

    #[cfg(unix)]
    #[test]
    fn rejects_asset_symlink_that_escapes_theme_root() {
        use std::os::unix::fs::symlink;

        let unique = std::process::id();
        let base = std::env::temp_dir().join(format!("jpeg-viewer-theme-symlink-{unique}"));
        let root = base.join("theme");
        let outside = base.join("outside.svg");
        std::fs::create_dir_all(&root).unwrap();
        std::fs::write(&outside, b"<svg></svg>").unwrap();
        symlink(&outside, root.join("escape.svg")).unwrap();

        let result = load_asset(
            &root,
            "escape.svg",
            ThemeAssetKind::VectorIcon,
            "test-theme",
            &mut AssetLoadCache::default(),
        );
        assert!(result.is_err());
        let _ = std::fs::remove_dir_all(base);
    }
}
