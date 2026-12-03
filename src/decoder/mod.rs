// src/decoder/mod.rs

use crate::imaging::core::{DecodeOptions, DecodedImage, ImageError};

pub mod format_detection;
pub mod gif;

mod heic;
mod image_rs;
mod jpeg_xl;
mod raw;
mod registry;
mod svg;
mod tga;
mod zenavif;

pub use heic::HeicDecoder;
pub use image_rs::ImageRsDecoder;
pub(crate) use image_rs::decode_theme_raster;
pub use jpeg_xl::JpegXlDecoder;
pub use raw::{CameraRawDecoder, extract_raw_preview_diagnostic, extract_raw_thumbnail};
pub use registry::DecoderRegistry;
pub use svg::SvgDecoder;
pub use tga::TgaDecoder;
pub use zenavif::ZenAvifDecoder;

/// Build the default decoder registry.
///
/// Decoder registration order matters when multiple decoders support
/// the same format: a later registration overrides the previous decoder
/// for that format.
pub fn default_registry() -> DecoderRegistry {
    let mut registry = DecoderRegistry::new();

    // Camera RAW formats are developed in-process by zenraw (rawler backend).
    registry.register(Box::new(CameraRawDecoder::new()));

    // Standard formats:
    // JPEG, PNG, GIF, WebP, BMP, TIFF, etc.
    registry.register(Box::new(ImageRsDecoder::new()));
    // Override the generic image decoder with explicit TGA format selection.
    registry.register(Box::new(TgaDecoder::new()));

    // AVIF
    registry.register(Box::new(ZenAvifDecoder::new()));

    // HEIC
    registry.register(Box::new(HeicDecoder::new()));

    // JPEG XL
    registry.register(Box::new(JpegXlDecoder::new()));

    // SVG
    registry.register(Box::new(SvgDecoder::new()));

    registry
}

/// Convenience function for decoding a byte slice using the
/// default decoder registry.
pub fn decode_bytes(bytes: &[u8]) -> Result<DecodedImage, ImageError> {
    let registry = default_registry();

    let format = format_detection::detect_format(bytes).ok_or(ImageError::UnknownFormat)?;

    registry.decode(bytes, format, &DecodeOptions)
}
