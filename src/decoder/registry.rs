// src/decoder/registry.rs

use crate::imaging::core::{DecodeOptions, DecodedImage, ImageDecoder, ImageError, ImageFormat};
use std::collections::HashMap;

pub struct DecoderRegistry {
    decoders: Vec<Box<dyn ImageDecoder>>,
    format_index: HashMap<ImageFormat, usize>,
}

impl DecoderRegistry {
    pub fn new() -> Self {
        Self {
            decoders: Vec::new(),
            format_index: HashMap::new(),
        }
    }

    /// Register a decoder. If a format already exists, the new decoder overrides.
    pub fn register(&mut self, decoder: Box<dyn ImageDecoder>) {
        let idx = self.decoders.len();
        for fmt in decoder.supported_formats() {
            self.format_index.insert(*fmt, idx);
        }
        self.decoders.push(decoder);
    }

    pub fn get_decoder(&self, format: ImageFormat) -> Option<&dyn ImageDecoder> {
        self.format_index
            .get(&format)
            .and_then(|&idx| self.decoders.get(idx))
            .map(|d| d.as_ref())
    }

    pub fn decode(
        &self,
        bytes: &[u8],
        format: ImageFormat,
        options: &DecodeOptions,
    ) -> Result<DecodedImage, ImageError> {
        let Some(decoder) = self.get_decoder(format) else {
            let error = ImageError::NoDecoder(format);
            #[cfg(debug_assertions)]
            if crate::app::ui::debug_window::capture_enabled() {
                crate::app::ui::debug_window::record_decode_sample(
                    format,
                    "No decoder registered",
                    std::time::Duration::ZERO,
                    bytes.len(),
                    None,
                    Some(error.to_string()),
                );
            }
            return Err(error);
        };

        #[cfg(debug_assertions)]
        let capture_decode = crate::app::ui::debug_window::capture_enabled();
        #[cfg(debug_assertions)]
        let started_at = capture_decode.then(std::time::Instant::now);
        #[cfg(debug_assertions)]
        let decoder_name = capture_decode.then(|| decoder.name());

        let result = decoder.decode(bytes, options);

        #[cfg(debug_assertions)]
        if let (Some(started_at), Some(decoder_name)) = (started_at, decoder_name) {
            let (dimensions, error) = match &result {
                Ok(image) => (Some((image.width, image.height)), None),
                Err(error) => (None, Some(error.to_string())),
            };
            crate::app::ui::debug_window::record_decode_sample(
                format,
                decoder_name,
                started_at.elapsed(),
                bytes.len(),
                dimensions,
                error,
            );
        }

        result
    }

    pub fn color_info(
        &self,
        bytes: &[u8],
        format: ImageFormat,
    ) -> Result<Option<crate::imaging::core::ImageColorInfo>, ImageError> {
        let decoder = self
            .get_decoder(format)
            .ok_or(ImageError::NoDecoder(format))?;
        decoder.color_info(bytes)
    }

    pub fn dimensions(&self, bytes: &[u8], format: ImageFormat) -> Result<(u32, u32), ImageError> {
        let decoder = self
            .get_decoder(format)
            .ok_or(ImageError::NoDecoder(format))?;
        decoder.dimensions(bytes)
    }
}
