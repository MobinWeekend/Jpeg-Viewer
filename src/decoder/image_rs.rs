// src/decoder/image_rs.rs
// This file is the sole place where `image` is used.

use crate::imaging::core::{
    DecodeOptions, DecodedImage, ImageColorInfo, ImageDecoder, ImageError, ImageFormat,
};
use image::{DynamicImage, GenericImageView, ImageDecoder as _, ImageReader, RgbImage};

pub struct ImageRsDecoder;

impl ImageRsDecoder {
    pub fn new() -> Self {
        Self
    }

    /// Decode a JPEG preview using the decoder's scaled-IDCT path rather than
    /// decoding every source pixel and resizing afterwards. The decoder only
    /// supports a small set of scale factors (1/8, 1/4, 1/2, full size), so the
    /// returned image is resized once more to the exact preview bound.
    ///
    /// `Ok(None)` means that this JPEG should use the normal image-rs path
    /// (small image, unsupported pixel format, or unsupported scaling mode).
    pub(crate) fn decode_jpeg_reduced(
        bytes: &[u8],
        max_edge: u32,
    ) -> Result<Option<(DecodedImage, (u32, u32))>, ImageError> {
        use std::io::Cursor;

        if max_edge == 0 || !bytes.starts_with(&[0xFF, 0xD8]) {
            return Ok(None);
        }

        let mut decoder = jpeg_decoder::Decoder::new(Cursor::new(bytes));
        if decoder.read_info().is_err() {
            return Ok(None);
        }
        let Some(info) = decoder.info() else {
            return Ok(None);
        };
        let original_width = u32::from(info.width);
        let original_height = u32::from(info.height);
        let pixel_format = info.pixel_format;
        if original_width.max(original_height) <= max_edge {
            return Ok(None);
        }

        // The current direct decoder is used for RGB and grayscale JPEGs.
        // CMYK and 16-bit grayscale keep using the normal image-rs decoder so
        // this optimization cannot silently change their color conversion.
        if !matches!(
            pixel_format,
            jpeg_decoder::PixelFormat::RGB24 | jpeg_decoder::PixelFormat::L8
        ) {
            return Ok(None);
        }

        let requested_edge = max_edge.min(u32::from(u16::MAX)).max(1) as u16;
        let (scaled_width, scaled_height) = match decoder.scale(requested_edge, requested_edge) {
            Ok((width, height)) => (u32::from(width), u32::from(height)),
            Err(_) => return Ok(None),
        };
        let pixels = match decoder.decode() {
            Ok(pixels) => pixels,
            Err(_) => return Ok(None),
        };
        if scaled_width == 0 || scaled_height == 0 {
            return Ok(None);
        }

        let mut rgb = match pixel_format {
            jpeg_decoder::PixelFormat::RGB24 => {
                let Some(image) = RgbImage::from_raw(scaled_width, scaled_height, pixels) else {
                    return Ok(None);
                };
                image
            }
            jpeg_decoder::PixelFormat::L8 => {
                let expected = (scaled_width as usize)
                    .checked_mul(scaled_height as usize)
                    .ok_or_else(|| {
                        ImageError::InvalidData("reduced JPEG dimensions overflow".to_owned())
                    })?;
                if pixels.len() != expected {
                    return Ok(None);
                }
                RgbImage::from_fn(scaled_width, scaled_height, |x, y| {
                    let value = pixels[(y * scaled_width + x) as usize];
                    image::Rgb([value, value, value])
                })
            }
            _ => return Ok(None),
        };

        // jpeg-decoder exposes EXIF from the decoded APP1 segment. Apply the
        // same display orientation as the normal image-rs decoding path.
        let exif_orientation = decoder.exif_data().and_then(|exif_bytes| {
            let mut cursor = Cursor::new(exif_bytes);
            exif::Reader::new()
                .read_from_container(&mut cursor)
                .ok()
                .and_then(|metadata| {
                    metadata
                        .get_field(exif::Tag::Orientation, exif::In::PRIMARY)
                        .and_then(|field| field.value.get_uint(0))
                })
                .and_then(|value| u8::try_from(value).ok())
                .filter(|value| (1..=8).contains(value))
        });
        if let Some(orientation) =
            exif_orientation.and_then(image::metadata::Orientation::from_exif)
        {
            let mut image = DynamicImage::ImageRgb8(rgb);
            image.apply_orientation(orientation);
            rgb = image.to_rgb8();
        }

        let original_dimensions = if exif_orientation.is_some_and(|value| matches!(value, 5..=8)) {
            (original_height, original_width)
        } else {
            (original_width, original_height)
        };

        let thumbnail = DynamicImage::ImageRgb8(rgb).thumbnail(max_edge, max_edge);
        let (width, height) = thumbnail.dimensions();
        let data = thumbnail.to_rgba8().into_raw();
        Ok(Some((
            DecodedImage {
                width,
                height,
                data,
            },
            original_dimensions,
        )))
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

#[cfg(test)]
mod reduced_jpeg_tests {
    use super::ImageRsDecoder;
    use image::codecs::jpeg::JpegEncoder;
    use image::{ExtendedColorType, ImageEncoder, Rgb, RgbImage};

    #[test]
    fn large_jpeg_uses_decoder_level_scaled_idct_for_preview() {
        let source = RgbImage::from_fn(3_200, 1_600, |x, y| {
            Rgb([(x % 251) as u8, (y % 239) as u8, ((x + y) % 233) as u8])
        });
        let mut bytes = Vec::new();
        JpegEncoder::new_with_quality(&mut bytes, 82)
            .write_image(
                source.as_raw(),
                source.width(),
                source.height(),
                ExtendedColorType::Rgb8,
            )
            .expect("the test JPEG should encode");

        let (decoded, original_dimensions) = ImageRsDecoder::decode_jpeg_reduced(&bytes, 512)
            .expect("the reduced JPEG decoder should not error")
            .expect("a large RGB JPEG should use reduced decoding");

        assert_eq!(original_dimensions, (3_200, 1_600));
        assert!(decoded.width <= 512);
        assert!(decoded.height <= 512);
        assert!(decoded.width > 0 && decoded.height > 0);
        assert_eq!(
            decoded.data.len(),
            decoded.width as usize * decoded.height as usize * 4
        );
    }

    #[test]
    fn small_jpeg_stays_on_the_normal_decode_path() {
        let source = RgbImage::from_pixel(320, 160, Rgb([120, 80, 40]));
        let mut bytes = Vec::new();
        JpegEncoder::new_with_quality(&mut bytes, 82)
            .write_image(
                source.as_raw(),
                source.width(),
                source.height(),
                ExtendedColorType::Rgb8,
            )
            .expect("the test JPEG should encode");

        assert!(
            ImageRsDecoder::decode_jpeg_reduced(&bytes, 512)
                .expect("the reduced JPEG decoder should not error")
                .is_none()
        );
    }
}
