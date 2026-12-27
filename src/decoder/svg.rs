// src/decoder/svg.rs

use crate::imaging::core::{DecodeOptions, DecodedImage, ImageDecoder, ImageError, ImageFormat};

use lru::LruCache;
use resvg::{tiny_skia, usvg};
use sha2::{Digest, Sha256};
use std::num::NonZeroUsize;
use std::sync::{Arc, Mutex, OnceLock};

const MAX_RASTER_DIMENSION: u32 = 4096;
const SVG_TREE_CACHE_CAPACITY: usize = 32;
const SVG_TREE_CACHE_BUDGET_BYTES: usize = 32 * 1024 * 1024;
const SVG_TREE_CACHE_MAX_SOURCE_BYTES: usize = 2 * 1024 * 1024;
const SVG_TREE_CACHE_ESTIMATED_MULTIPLIER: usize = 8;

pub struct SvgDecoder;

struct CachedSvgTree {
    tree: Arc<usvg::Tree>,
    estimated_bytes: usize,
}

struct SvgTreeCache {
    entries: LruCache<[u8; 32], CachedSvgTree>,
    estimated_bytes: usize,
}

impl Default for SvgTreeCache {
    fn default() -> Self {
        Self {
            entries: LruCache::new(
                NonZeroUsize::new(SVG_TREE_CACHE_CAPACITY)
                    .expect("SVG tree cache capacity must be nonzero"),
            ),
            estimated_bytes: 0,
        }
    }
}

static SVG_TREE_CACHE: OnceLock<Mutex<SvgTreeCache>> = OnceLock::new();
static SVG_FONT_RESOLVER: OnceLock<usvg::FontdbResolver> = OnceLock::new();

fn svg_font_resolver() -> &'static usvg::FontdbResolver {
    SVG_FONT_RESOLVER.get_or_init(|| {
        usvg::FontdbResolver::new(|| {
            let mut database = usvg::fontdb::Database::new();
            database.load_system_fonts();
            database
        })
    })
}

fn svg_tree_cache() -> &'static Mutex<SvgTreeCache> {
    SVG_TREE_CACHE.get_or_init(|| Mutex::new(SvgTreeCache::default()))
}

fn parse_svg_tree_uncached(bytes: &[u8]) -> Result<usvg::Tree, ImageError> {
    let options = usvg::Options::default();
    let resolvers = usvg::Resolvers {
        font: svg_font_resolver(),
        ..usvg::Resolvers::default()
    };

    usvg::Tree::from_data(bytes, &options, &resolvers)
        .map_err(|error| ImageError::Decode(format!("SVG parsing failed: {error}")))
}

impl SvgDecoder {
    pub fn new() -> Self {
        Self
    }

    /// Parse an SVG once and share its immutable tree between dimensions,
    /// thumbnail, icon, theme-preview, and print rendering requests.
    /// Parse without retaining the tree. Used for transient generated SVGs
    /// (such as print-page captions) that are unlikely to be requested again.
    pub(crate) fn parse_tree_uncached(bytes: &[u8]) -> Result<usvg::Tree, ImageError> {
        parse_svg_tree_uncached(bytes)
    }

    pub(crate) fn parse_tree(bytes: &[u8]) -> Result<Arc<usvg::Tree>, ImageError> {
        let cacheable = bytes.len() <= SVG_TREE_CACHE_MAX_SOURCE_BYTES;
        if !cacheable {
            return Ok(Arc::new(parse_svg_tree_uncached(bytes)?));
        }

        // Avoid hashing large one-off SVGs that are deliberately excluded from
        // the bounded parsed-tree cache.
        let key: [u8; 32] = Sha256::digest(bytes).into();
        let estimated_bytes = bytes
            .len()
            .saturating_mul(SVG_TREE_CACHE_ESTIMATED_MULTIPLIER)
            .max(64 * 1024);
        let cache = svg_tree_cache();

        {
            let mut cache = cache
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            if let Some(cached) = cache.entries.get(&key) {
                return Ok(Arc::clone(&cached.tree));
            }
        }

        let tree = Arc::new(parse_svg_tree_uncached(bytes)?);
        if estimated_bytes > SVG_TREE_CACHE_BUDGET_BYTES {
            return Ok(tree);
        }

        let mut cache = cache
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        // Another worker may have completed the same parse while this one was
        // running. Reuse its tree instead of replacing it or duplicating cost.
        if let Some(cached) = cache.entries.get(&key) {
            return Ok(Arc::clone(&cached.tree));
        }

        while cache.estimated_bytes.saturating_add(estimated_bytes) > SVG_TREE_CACHE_BUDGET_BYTES {
            let Some((_old_key, removed)) = cache.entries.pop_lru() else {
                break;
            };
            cache.estimated_bytes = cache
                .estimated_bytes
                .saturating_sub(removed.estimated_bytes);
        }

        if let Some((_old_key, removed)) = cache.entries.push(
            key,
            CachedSvgTree {
                tree: Arc::clone(&tree),
                estimated_bytes,
            },
        ) {
            cache.estimated_bytes = cache
                .estimated_bytes
                .saturating_sub(removed.estimated_bytes);
        }
        cache.estimated_bytes = cache.estimated_bytes.saturating_add(estimated_bytes);

        Ok(tree)
    }

    /// Convert the SVG's floating-point viewport size to integer pixel bounds.
    /// Use one uniform scale for both axes to preserve its intrinsic ratio.
    fn pixel_dimensions(
        width: f32,
        height: f32,
        max_dimension: u32,
        allow_upscale: bool,
    ) -> Result<(u32, u32, f32), ImageError> {
        if !width.is_finite() || !height.is_finite() || width <= 0.0 || height <= 0.0 {
            return Err(ImageError::Decode(
                "SVG has zero or invalid dimensions".to_string(),
            ));
        }

        let max_dimension = f64::from(max_dimension.max(1));
        let fit_scale = (max_dimension / f64::from(width.max(height))).min(if allow_upscale {
            f64::INFINITY
        } else {
            1.0
        });
        let source_ratio = f64::from(width) / f64::from(height);

        // Derive the short side from the long side (and vice versa for very
        // thin documents) so independent rounding cannot stretch the output.
        let (raster_width, raster_height) = if width >= height {
            let long_side = (f64::from(width) * fit_scale)
                .round()
                .clamp(1.0, max_dimension);
            let short_side = (long_side / source_ratio).round().clamp(1.0, max_dimension);
            let ratio_matched_long_side = (short_side * source_ratio).round();
            if ratio_matched_long_side <= max_dimension {
                (ratio_matched_long_side as u32, short_side as u32)
            } else {
                (
                    long_side as u32,
                    (f64::from(height) * fit_scale)
                        .round()
                        .clamp(1.0, max_dimension) as u32,
                )
            }
        } else {
            let long_side = (f64::from(height) * fit_scale)
                .round()
                .clamp(1.0, max_dimension);
            let short_side = (long_side * source_ratio).round().clamp(1.0, max_dimension);
            let ratio_matched_long_side = (short_side / source_ratio).round();
            if ratio_matched_long_side <= max_dimension {
                (short_side as u32, ratio_matched_long_side as u32)
            } else {
                (
                    (f64::from(width) * fit_scale)
                        .round()
                        .clamp(1.0, max_dimension) as u32,
                    long_side as u32,
                )
            }
        };

        let scale = (f64::from(raster_width) / f64::from(width))
            .min(f64::from(raster_height) / f64::from(height));
        Ok((raster_width, raster_height, scale as f32))
    }

    /// Return the intrinsic SVG viewport dimensions, using the same cached
    /// parsed tree that later rasterization will reuse.
    pub(crate) fn intrinsic_dimensions(bytes: &[u8]) -> Result<(u32, u32), ImageError> {
        let tree = Self::parse_tree(bytes)?;
        let size = tree.size();
        let (width, height, _) =
            Self::pixel_dimensions(size.width(), size.height(), u32::MAX, false)?;
        Ok((width, height))
    }

    /// Decode an SVG for a thumbnail directly at its requested maximum side.
    /// Vector content may be upscaled to the thumbnail target, with a hard cap.
    pub(crate) fn decode_at_size(
        bytes: &[u8],
        target_max_dimension: u32,
    ) -> Result<DecodedImage, ImageError> {
        let tree = Self::parse_tree(bytes)?;
        Self::rasterize_tree(
            &tree,
            target_max_dimension.clamp(1, MAX_RASTER_DIMENSION),
            true,
        )
    }

    /// Rasterize the SVG into the application's canonical straight-alpha RGBA8 format.
    fn rasterize(bytes: &[u8]) -> Result<DecodedImage, ImageError> {
        let tree = Self::parse_tree(bytes)?;
        Self::rasterize_tree(&tree, MAX_RASTER_DIMENSION, false)
    }

    fn rasterize_tree(
        tree: &usvg::Tree,
        max_dimension: u32,
        allow_upscale: bool,
    ) -> Result<DecodedImage, ImageError> {
        let size = tree.size();
        let (width, height, scale) =
            Self::pixel_dimensions(size.width(), size.height(), max_dimension, allow_upscale)?;
        let transform = tiny_skia::Transform::from_scale(scale, scale);
        let mut pixmap = tiny_skia::Pixmap::new(width, height).ok_or_else(|| {
            ImageError::Decode(format!(
                "failed to allocate SVG raster buffer: {}x{}",
                width, height
            ))
        })?;
        resvg::render(tree, transform, &mut pixmap.as_mut());

        // Take ownership of the pixmap and unpremultiply in the same pass,
        // avoiding the previous full-size clone plus a second pixel loop.
        let data = pixmap.take_demultiplied();
        let expected_len = (width as usize)
            .checked_mul(height as usize)
            .and_then(|pixels| pixels.checked_mul(4))
            .ok_or_else(|| {
                ImageError::Decode("SVG dimensions overflow RGBA8 buffer size".to_string())
            })?;
        if data.len() != expected_len {
            return Err(ImageError::Decode(format!(
                "SVG raster buffer size mismatch: got {}, expected {}",
                data.len(),
                expected_len
            )));
        }

        Ok(DecodedImage {
            width,
            height,
            data,
        })
    }
}

impl Default for SvgDecoder {
    fn default() -> Self {
        Self::new()
    }
}

impl ImageDecoder for SvgDecoder {
    fn name(&self) -> &'static str {
        "resvg"
    }

    fn supported_formats(&self) -> &'static [ImageFormat] {
        &[ImageFormat::Svg]
    }

    fn decode(&self, bytes: &[u8], _options: &DecodeOptions) -> Result<DecodedImage, ImageError> {
        Self::rasterize(bytes)
    }

    fn dimensions(&self, bytes: &[u8]) -> Result<(u32, u32), ImageError> {
        Self::intrinsic_dimensions(bytes)
    }
}

#[cfg(test)]
mod tests {
    use super::SvgDecoder;
    use crate::imaging::core::{DecodeOptions, ImageDecoder};
    use std::sync::Arc;

    #[test]
    fn fractional_viewport_dimensions_keep_the_intrinsic_aspect_ratio() {
        let svg = br#"<svg xmlns="http://www.w3.org/2000/svg" width="64.1" height="8.1" viewBox="0 0 64.1 8.1">
            <rect width="64.1" height="8.1" fill="red" />
        </svg>"#;
        let decoder = SvgDecoder::new();

        let dimensions = decoder.dimensions(svg).expect("valid SVG dimensions");
        let decoded = decoder
            .decode(svg, &DecodeOptions)
            .expect("valid SVG should decode");

        assert_eq!(dimensions, (decoded.width, decoded.height));
        let raster_ratio = dimensions.0 as f32 / dimensions.1 as f32;
        let intrinsic_ratio = 64.1_f32 / 8.1_f32;
        assert!((raster_ratio / intrinsic_ratio - 1.0).abs() < 0.02);
    }

    #[test]
    fn very_thin_fractional_viewport_is_not_stretched_by_independent_axis_scaling() {
        let svg = br#"<svg xmlns="http://www.w3.org/2000/svg" width="128.2" height="1.1" viewBox="0 0 128.2 1.1">
            <rect width="128.2" height="1.1" fill="red" />
        </svg>"#;
        let decoder = SvgDecoder::new();

        let (width, height) = decoder.dimensions(svg).expect("valid SVG dimensions");
        let decoded = decoder
            .decode(svg, &DecodeOptions)
            .expect("valid thin SVG should decode");

        assert_eq!((decoded.width, decoded.height), (width, height));
        let raster_ratio = width as f32 / height as f32;
        let intrinsic_ratio = 128.2_f32 / 1.1_f32;

        assert!((raster_ratio / intrinsic_ratio - 1.0).abs() < 0.02);
    }

    #[test]
    fn tall_fractional_viewport_keeps_the_intrinsic_aspect_ratio() {
        let svg = br#"<svg xmlns="http://www.w3.org/2000/svg" width="1.1" height="128.2" viewBox="0 0 1.1 128.2">
            <rect width="1.1" height="128.2" fill="red" />
        </svg>"#;
        let decoder = SvgDecoder::new();

        let (width, height) = decoder.dimensions(svg).expect("valid SVG dimensions");
        let raster_ratio = width as f32 / height as f32;
        let intrinsic_ratio = 1.1_f32 / 128.2_f32;

        assert!((raster_ratio / intrinsic_ratio - 1.0).abs() < 0.02);
    }

    #[test]
    fn thumbnail_decode_rasterizes_directly_at_requested_resolution() {
        let svg = br#"<svg xmlns="http://www.w3.org/2000/svg" width="1200" height="600" viewBox="0 0 1200 600">
            <rect width="1200" height="600" fill="red" />
        </svg>"#;

        let decoded = SvgDecoder::decode_at_size(svg, 192).expect("thumbnail SVG should decode");
        assert_eq!((decoded.width, decoded.height), (192, 96));
    }

    #[test]
    fn thumbnail_decode_upscales_small_vector_documents_to_target_size() {
        let svg =
            br#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="12" viewBox="0 0 24 12">
            <rect width="24" height="12" fill="red" />
        </svg>"#;

        let decoded = SvgDecoder::decode_at_size(svg, 256).expect("thumbnail SVG should decode");
        assert_eq!((decoded.width, decoded.height), (256, 128));
    }

    #[test]
    fn parsing_same_svg_reuses_the_cached_tree() {
        let svg = br#"<svg xmlns="http://www.w3.org/2000/svg" width="32" height="16" viewBox="0 0 32 16"/>"#;
        let first = SvgDecoder::parse_tree(svg).expect("valid SVG should parse");
        let second = SvgDecoder::parse_tree(svg).expect("cached SVG should parse");
        assert!(Arc::ptr_eq(&first, &second));
    }

    #[test]
    fn dimensions_keep_intrinsic_size_when_the_decoded_raster_is_bounded() {
        let svg = br#"<svg xmlns="http://www.w3.org/2000/svg" width="8192" height="4096" viewBox="0 0 8192 4096">
            <rect width="8192" height="4096" fill="red" />
        </svg>"#;
        let decoder = SvgDecoder::new();

        assert_eq!(
            decoder.dimensions(svg).expect("valid SVG dimensions"),
            (8192, 4096)
        );
        let decoded = decoder
            .decode(svg, &DecodeOptions)
            .expect("valid SVG should decode within the raster limit");
        assert_eq!((decoded.width, decoded.height), (4096, 2048));
    }
}
