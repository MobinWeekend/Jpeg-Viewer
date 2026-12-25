// src/decoder/format_detection.rs
// Pure magic‑byte detection – no external crate dependencies.
use crate::app::constants::MAX_TILE_SIZE;
use crate::app::types::LoadedImage;
use crate::decoder::gif::animation::GifAnimation;
use crate::decoder::{DecoderRegistry, default_registry};
use crate::imaging::core::ImageFormat;
use crate::imaging::core::{DecodeOptions, ImageError};
use std::sync::Arc;

/// Detect the image format from raw bytes.
///
/// Uses `infer` for common formats and falls back to custom
/// signature checks for formats not recognized by `infer`.
pub fn detect_format(bytes: &[u8]) -> Option<ImageFormat> {
    // RAW containers often resemble TIFF and may not have a unique extension
    // available (for example, when opened from an archive). Prefer the RAW
    // classifier before generic signature detection.
    // Ordinary TIFFs are checked first: zenraw also reports many of them as RAW.
    if is_plain_tiff(bytes) {
        return Some(ImageFormat::Tiff);
    }
    if zenraw::is_raw_file(bytes) {
        return Some(ImageFormat::CameraRaw);
    }

    if let Some(kind) = infer::get(bytes)
        && let Some(format) = map_infer_type(&kind)
    {
        return Some(format);
    }

    detect_fallback_format(bytes)
}

/// Whether the bytes are an ordinary raster TIFF rather than a TIFF-based
/// camera RAW, even if the file carries a RAW extension such as `.cr2`.
///
/// This is deliberately conservative. A file is only "plain" when its first
/// IFD holds a full-size display image and has none of the marks of a camera
/// file: the CR2 signature, a camera Make, or a DNG version.
pub(crate) fn is_plain_tiff(bytes: &[u8]) -> bool {
    const NEW_SUBFILE_TYPE: u16 = 254;
    const PHOTOMETRIC: u16 = 262;
    const MAKE: u16 = 271;
    const DNG_VERSION: u16 = 50706;

    let little_endian = match bytes.get(..4) {
        Some(b"II*\0") => true,
        Some(b"MM\0*") => false,
        _ => return false,
    };
    if bytes.get(8..10) == Some(b"CR".as_slice()) {
        return false;
    }
    let read = |offset: usize, length: usize| -> Option<u32> {
        let slice = bytes.get(offset..offset.checked_add(length)?)?;
        let push = |value: u32, byte: &u8| (value << 8) | u32::from(*byte);
        Some(if little_endian {
            slice.iter().rev().fold(0, push)
        } else {
            slice.iter().fold(0, push)
        })
    };
    let Some(ifd) = read(4, 4).map(|offset| offset as usize) else {
        return false;
    };
    let Some(count) = read(ifd, 2) else {
        return false;
    };

    let mut ordinary_photometric = false;
    for index in 0..count as usize {
        let entry = ifd.saturating_add(2 + index * 12);
        let (Some(tag), Some(kind)) = (read(entry, 2), read(entry.saturating_add(2), 2)) else {
            return false;
        };
        // Inline SHORT (type 3) values use two bytes; LONG values use four.
        let value = read(entry.saturating_add(8), if kind == 3 { 2 } else { 4 });
        match tag as u16 {
            MAKE | DNG_VERSION => return false,
            NEW_SUBFILE_TYPE if value.is_some_and(|value| value & 1 != 0) => return false,
            // Gray, RGB, palette or CMYK; RAW sensor data uses other values.
            PHOTOMETRIC => ordinary_photometric = matches!(value, Some(0..=3 | 5)),
            _ => {}
        }
    }
    ordinary_photometric
}

/// Convert an `infer` type into our internal `ImageFormat`.
fn map_infer_type(kind: &infer::Type) -> Option<ImageFormat> {
    match kind.extension() {
        "jpg" | "jpeg" => Some(ImageFormat::Jpeg),
        "png" => Some(ImageFormat::Png),
        "gif" => Some(ImageFormat::Gif),
        "webp" => Some(ImageFormat::Webp),
        "bmp" => Some(ImageFormat::Bmp),
        "tif" | "tiff" => Some(ImageFormat::Tiff),
        "avif" => Some(ImageFormat::Avif),
        "ico" => Some(ImageFormat::Ico),

        _ => None,
    }
}

/// Detect formats that are not handled by `infer`.
fn detect_fallback_format(bytes: &[u8]) -> Option<ImageFormat> {
    // DDS
    if bytes.starts_with(b"DDS ") {
        return Some(ImageFormat::Dds);
    }

    // OpenEXR
    if bytes.starts_with(b"\x76\x2F\x31\x01") {
        return Some(ImageFormat::Exr);
    }

    // Farbfeld
    if bytes.starts_with(b"farbfeld") {
        return Some(ImageFormat::Farbfeld);
    }

    // Radiance HDR
    if bytes.starts_with(b"#?RADIANCE") || bytes.starts_with(b"#?RGBE") {
        return Some(ImageFormat::Hdr);
    }

    // PNM (P1-P6)
    if bytes.len() >= 2 && bytes[0] == b'P' && (b'1'..=b'6').contains(&bytes[1]) {
        return Some(ImageFormat::Pnm);
    }

    // QOI
    if bytes.starts_with(b"qoif") {
        return Some(ImageFormat::Qoi);
    }

    // TGA has no dependable magic signature. Validate the fixed header rather
    // than checking only the image-type byte: valid files may be grayscale or
    // color-mapped, and may use either uncompressed or RLE encoding.
    if looks_like_tga(bytes) {
        return Some(ImageFormat::Tga);
    }

    // HEIC / HEIF (brands in ftyp box)
    if bytes.len() >= 12 && &bytes[4..8] == b"ftyp" {
        let brand = &bytes[8..12];
        if brand == b"heic" || brand == b"heix" || brand == b"hevc" || brand == b"mif1" {
            return Some(ImageFormat::Heic);
        }
    }

    // JPEG XL container
    if bytes.starts_with(&[0x00, 0x00, 0x00, 0x0C, b'J', b'X', b'L', b' ']) {
        return Some(ImageFormat::JpegXl);
    }

    // JPEG XL codestream
    if bytes.starts_with(&[0xFF, 0x0A]) {
        return Some(ImageFormat::JpegXl);
    }

    // SVG is XML/text rather than a binary format.
    if let Ok(text) = std::str::from_utf8(bytes) {
        let text = text.trim_start_matches('\u{FEFF}').trim_start();

        if text.starts_with("<svg") || (text.starts_with("<?xml") && text.contains("<svg")) {
            return Some(ImageFormat::Svg);
        }
    }

    None
}

/// Conservative structural validation for the 18-byte TGA header.
/// This is a heuristic, not proof that the complete file is valid.
fn looks_like_tga(bytes: &[u8]) -> bool {
    if bytes.len() < 18 {
        return false;
    }

    let color_map_type = bytes[1];
    let image_type = bytes[2];
    let width = u16::from_le_bytes([bytes[12], bytes[13]]);
    let height = u16::from_le_bytes([bytes[14], bytes[15]]);
    let pixel_depth = bytes[16];
    let color_map_length = u16::from_le_bytes([bytes[5], bytes[6]]);
    let color_map_depth = bytes[7];

    if width == 0 || height == 0 || color_map_type > 1 {
        return false;
    }

    let depth_is_valid = match image_type {
        // Color-mapped, true-color, grayscale and their RLE variants.
        1 | 9 => matches!(pixel_depth, 8 | 16),
        2 | 10 => matches!(pixel_depth, 15 | 16 | 24 | 32),
        3 | 11 => matches!(pixel_depth, 8 | 16),
        _ => false,
    };
    if !depth_is_valid {
        return false;
    }

    let is_color_mapped = matches!(image_type, 1 | 9);
    if is_color_mapped && color_map_type != 1 {
        return false;
    }

    if color_map_type == 1
        && (color_map_length == 0 || !matches!(color_map_depth, 15 | 16 | 24 | 32))
    {
        return false;
    }

    true
}

/// Load bytes and optionally return the original compressed source when a GIF
/// preview is produced. The caller can retain that bounded source while the
/// asynchronous full-animation upgrade runs, avoiding a second disk/archive read.
pub(crate) fn load_shared_bytes_with_detection_and_source(
    bytes: Arc<Vec<u8>>,
    path_hint: Option<&std::path::Path>,
    threshold: u32,
    options: &DecodeOptions,
    registry: Option<&DecoderRegistry>,
    known_format: Option<ImageFormat>,
    known_dimensions: Option<(u32, u32)>,
) -> Result<(LoadedImage, Option<Arc<Vec<u8>>>), String> {
    let registry = match registry {
        Some(r) => r,
        None => &default_registry(),
    };
    let source = bytes.as_slice();

    // 1. GIF animation detection (special case). Retain the shared source
    // allocation for preview-to-full upgrades instead of copying it again.
    if is_gif_bytes(source) {
        if let Ok(gif) = GifAnimation::from_bytes_preview(source) {
            return Ok((LoadedImage::Animated(gif, true), Some(Arc::clone(&bytes))));
        }
        if let Ok(gif) = GifAnimation::from_bytes(source) {
            return Ok((LoadedImage::Animated(gif, false), None));
        }
        // If we can't parse as GIF, fall through to static decode.
    }

    let threshold = threshold.min(MAX_TILE_SIZE);

    // 2. Use the already-computed probe when available. RAW files often use a
    // TIFF-based container, so their filename extension remains authoritative.
    let extension_format = path_hint
        .and_then(std::path::Path::extension)
        .and_then(|extension| extension.to_str())
        .and_then(ImageFormat::from_extension);
    let plain_tiff = is_plain_tiff(source);
    let format = plain_tiff
        .then_some(ImageFormat::Tiff)
        .or_else(|| extension_format.filter(|format| *format == ImageFormat::CameraRaw))
        .or(known_format)
        .or_else(|| detect_format(source))
        .or(extension_format)
        .ok_or_else(|| ImageError::UnknownFormat.to_string())?;

    // RAW development already produces a complete decoded frame. Decode once
    // and bypass virtual-texture routing (which consumes original source bytes).
    if format == ImageFormat::CameraRaw {
        return registry
            .decode(source, format, options)
            .map(LoadedImage::Static)
            .map(|image| (image, None))
            .map_err(|error| error.to_string());
    }

    // 3. Reuse dimensions measured by metadata/header probing. Only fall back
    // to the registry when a caller has not already supplied them.
    let (width, height) = match known_dimensions {
        Some(dimensions) => dimensions,
        None => registry
            .dimensions(source, format)
            .map_err(|error| error.to_string())?,
    };

    // 4. Virtual-texture routing retains the shared compressed source buffer.
    if threshold > 0 && (width >= threshold || height >= threshold) {
        return Ok((
            LoadedImage::VirtualPending(Arc::clone(&bytes), width, height),
            None,
        ));
    }

    // 5. Normal static decode borrows the same compressed bytes; no extra source
    // allocation or filesystem read is required.
    match registry.decode(source, format, options) {
        Ok(decoded) => Ok((LoadedImage::Static(decoded), None)),
        Err(error) => Err(error.to_string()),
    }
}

/// Quick check if bytes start with a GIF signature.
fn is_gif_bytes(bytes: &[u8]) -> bool {
    bytes.len() >= 6 && (bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tga_header(image_type: u8, depth: u8, width: u16, height: u16) -> Vec<u8> {
        let mut bytes = vec![0u8; 18];
        bytes[2] = image_type;
        bytes[12..14].copy_from_slice(&width.to_le_bytes());
        bytes[14..16].copy_from_slice(&height.to_le_bytes());
        bytes[16] = depth;
        bytes
    }

    /// A little-endian TIFF header followed by one IFD of SHORT tags.
    fn tiff_with_tags(tags: &[(u16, u16)]) -> Vec<u8> {
        let mut bytes = b"II*\0\x08\0\0\0".to_vec();
        bytes.extend((tags.len() as u16).to_le_bytes());
        for (tag, value) in tags {
            bytes.extend(tag.to_le_bytes());
            bytes.extend(3u16.to_le_bytes());
            bytes.extend(1u32.to_le_bytes());
            bytes.extend(u32::from(*value).to_le_bytes());
        }
        bytes.extend(0u32.to_le_bytes());
        bytes
    }

    #[test]
    fn plain_tiff_is_told_apart_from_camera_raw() {
        assert!(is_plain_tiff(&tiff_with_tags(&[(262, 2)])));
        // Camera Make, DNG version, reduced preview and CFA data.
        assert!(!is_plain_tiff(&tiff_with_tags(&[(262, 2), (271, 1)])));
        assert!(!is_plain_tiff(&tiff_with_tags(&[(262, 2), (50706, 1)])));
        assert!(!is_plain_tiff(&tiff_with_tags(&[(254, 1), (262, 2)])));
        assert!(!is_plain_tiff(&tiff_with_tags(&[(262, 32803)])));
        assert!(!is_plain_tiff(b"II*\0"));
    }

    #[test]
    fn detects_uncompressed_and_rle_true_color_tga() {
        for image_type in [2, 10] {
            assert!(looks_like_tga(&tga_header(image_type, 24, 1, 1)));
        }
    }

    #[test]
    fn detects_grayscale_and_color_mapped_tga() {
        for image_type in [3, 11] {
            assert!(looks_like_tga(&tga_header(image_type, 8, 1, 1)));
        }

        let mut color_mapped = tga_header(1, 8, 1, 1);
        color_mapped[1] = 1;
        color_mapped[5..7].copy_from_slice(&1u16.to_le_bytes());
        color_mapped[7] = 24;
        assert!(looks_like_tga(&color_mapped));
    }

    #[test]
    fn rejects_invalid_or_incomplete_tga_headers() {
        assert!(!looks_like_tga(&[0u8; 17]));
        assert!(!looks_like_tga(&tga_header(2, 24, 0, 1)));
        assert!(!looks_like_tga(&tga_header(2, 7, 1, 1)));
        assert!(!looks_like_tga(&tga_header(99, 24, 1, 1)));
    }
}
