// src/decoder/image_rs.rs
// This file is the sole place where `image` is used.

use crate::imaging::core::{
    DecodeOptions, DecodedImage, ImageColorInfo, ImageDecoder, ImageError, ImageFormat,
};
use image::{DynamicImage, GenericImageView, ImageDecoder as _, ImageReader};

pub struct ImageRsDecoder;

impl ImageRsDecoder {
    pub fn new() -> Self {
        Self
    }
}

/// Decode a theme-owned PNG/WebP resource with strict dimension and allocation
/// limits, then downsample it to the maximum texture dimension requested by the
/// UI. This keeps the `image` crate confined to this module.
pub(crate) fn decode_theme_raster(
    bytes: &[u8],
    max_texture_dimension: u32,
) -> Result<DecodedImage, ImageError> {
    use std::io::Cursor;

    const MAX_DIMENSION: u32 = 8192;
    const MAX_PIXELS: u64 = 16 * 1024 * 1024;
    const MAX_DECODER_ALLOCATION: u64 = 128 * 1024 * 1024;

    if max_texture_dimension == 0 {
        return Err(ImageError::InvalidData(
            "theme texture target dimension must be non-zero".to_owned(),
        ));
    }

    let reader = ImageReader::new(Cursor::new(bytes))
        .with_guessed_format()
        .map_err(|error| ImageError::Decode(format!("theme raster format detection: {error}")))?;
    if !matches!(
        reader.format(),
        Some(image::ImageFormat::Png | image::ImageFormat::WebP)
    ) {
        return Err(ImageError::Decode(
            "theme assets support only PNG and WebP raster data".to_owned(),
        ));
    }

    let mut decoder = reader
        .into_decoder()
        .map_err(|error| ImageError::Decode(format!("theme raster decoder creation: {error}")))?;
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(MAX_DIMENSION);
    limits.max_image_height = Some(MAX_DIMENSION);
    limits.max_alloc = Some(MAX_DECODER_ALLOCATION);
    decoder
        .set_limits(limits)
        .map_err(|error| ImageError::Decode(format!("theme raster limits: {error}")))?;

    let (width, height) = decoder.dimensions();
    if width == 0 || height == 0 || u64::from(width).saturating_mul(u64::from(height)) > MAX_PIXELS
    {
        return Err(ImageError::InvalidData(
            "theme raster exceeds the 16-megapixel decoding limit".to_owned(),
        ));
    }

    let orientation = decoder.orientation().ok();
    let mut image = DynamicImage::from_decoder(decoder)
        .map_err(|error| ImageError::Decode(format!("theme raster decoding: {error}")))?;
    if let Some(orientation) = orientation {
        image.apply_orientation(orientation);
    }

    let image = image.thumbnail(max_texture_dimension, max_texture_dimension);
    let (width, height) = image.dimensions();
    let data = image.to_rgba8().into_raw();
    let expected = (width as usize)
        .checked_mul(height as usize)
        .and_then(|pixels| pixels.checked_mul(4))
        .ok_or_else(|| ImageError::InvalidData("theme raster output size overflow".to_owned()))?;
    if data.len() != expected {
        return Err(ImageError::InvalidData(
            "theme raster decoder returned an unexpected pixel buffer size".to_owned(),
        ));
    }

    Ok(DecodedImage {
        width,
        height,
        data,
    })
}

impl ImageDecoder for ImageRsDecoder {
    fn name(&self) -> &'static str {
        "image-rs"
    }

    fn supported_formats(&self) -> &'static [ImageFormat] {
        &[
            ImageFormat::Jpeg,
            ImageFormat::Png,
            ImageFormat::Gif,
            ImageFormat::Webp,
            ImageFormat::Bmp,
            ImageFormat::Tiff,
            //ImageFormat::Avif,
            ImageFormat::Dds,
            ImageFormat::Farbfeld,
            ImageFormat::Hdr,
            ImageFormat::Ico,
            ImageFormat::Pnm,
            ImageFormat::Qoi,
            ImageFormat::Tga,
            ImageFormat::Exr,
        ]
    }

    fn decode(&self, bytes: &[u8], _options: &DecodeOptions) -> Result<DecodedImage, ImageError> {
        use std::io::Cursor;
        let cursor = Cursor::new(bytes);
        let reader = ImageReader::new(cursor)
            .with_guessed_format()
            .map_err(|e| ImageError::Decode(format!("format detection: {}", e)))?;
        let mut decoder = reader
            .into_decoder()
            .map_err(|e| ImageError::Decode(format!("decoder creation: {}", e)))?;
        let orientation = decoder.orientation().ok();
        let mut image = DynamicImage::from_decoder(decoder)
            .map_err(|e| ImageError::Decode(format!("decoding: {}", e)))?;
        if let Some(orient) = orientation {
            image.apply_orientation(orient);
        }
        // Now `dimensions()` is available via `GenericImageView`
        let (w, h) = image.dimensions();
        let data = image.to_rgba8().into_raw();
        Ok(DecodedImage {
            width: w,
            height: h,
            data,
        })
    }

    fn color_info(&self, bytes: &[u8]) -> Result<Option<ImageColorInfo>, ImageError> {
        use std::io::Cursor;

        let reader = ImageReader::new(Cursor::new(bytes))
            .with_guessed_format()
            .map_err(|e| ImageError::Decode(format!("format detection: {}", e)))?;
        let decoder = reader
            .into_decoder()
            .map_err(|e| ImageError::Decode(format!("decoder creation: {}", e)))?;

        let info = match decoder.color_type() {
            image::ColorType::L8 => ("Grayscale", 8),
            image::ColorType::La8 => ("Grayscale + Alpha", 8),
            image::ColorType::Rgb8 => ("RGB", 8),
            image::ColorType::Rgba8 => ("RGBA", 8),
            image::ColorType::L16 => ("Grayscale", 16),
            image::ColorType::La16 => ("Grayscale + Alpha", 16),
            image::ColorType::Rgb16 => ("RGB", 16),
            image::ColorType::Rgba16 => ("RGBA", 16),
            image::ColorType::Rgb32F => ("RGB float", 32),
            image::ColorType::Rgba32F => ("RGBA float", 32),
            _ => ("Unknown", 0),
        };

        Ok(Some(ImageColorInfo {
            description: info.0.to_string(),
            bits_per_channel: info.1,
        }))
    }

    // Fast dimension path – uses `into_dimensions()` from `image::ImageReader`
    fn dimensions(&self, bytes: &[u8]) -> Result<(u32, u32), ImageError> {
        use std::io::Cursor;
        let cursor = Cursor::new(bytes);
        let reader = ImageReader::new(cursor)
            .with_guessed_format()
            .map_err(|e| ImageError::Decode(format!("format detection: {}", e)))?;
        reader
            .into_dimensions()
            .map_err(|e| ImageError::Decode(format!("dimensions: {}", e)))
    }
}

#[cfg(test)]
mod theme_raster_tests {
    use super::decode_theme_raster;

    #[test]
    fn theme_png_decode_is_downsampled_and_bounded() {
        let source = include_bytes!("../../packaging/icons/icon.png");
        let decoded = decode_theme_raster(source, 64).expect("bundled PNG should decode");
        assert!(decoded.width <= 64);
        assert!(decoded.height <= 64);
        assert!(decoded.width > 0);
        assert!(decoded.height > 0);
        assert_eq!(
            decoded.data.len(),
            decoded.width as usize * decoded.height as usize * 4
        );
    }

    #[test]
    fn theme_raster_rejects_zero_texture_target_and_non_raster_formats() {
        assert!(decode_theme_raster(b"not an image", 0).is_err());
        assert!(decode_theme_raster(b"not an image", 32).is_err());
    }
}
