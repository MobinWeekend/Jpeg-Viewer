//! Colour adjustment values and pixel processing.
use super::Curve;
use image::RgbaImage;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ImageAdjustments {
    /// -100..=100
    pub brightness: i32,
    /// -180..=180 degrees
    pub hue: i32,
    /// 0..=200 percent, where 100 is unchanged
    pub saturation: i32,
    /// -100..=100
    pub contrast: i32,
    /// When enabled, brightness and contrast use independent RGB channel values.
    pub per_channel: bool,
    pub brightness_rgb: [i32; 3],
    pub contrast_rgb: [i32; 3],
    /// Tone curves: all channels, then red, green and blue.
    pub curves: [Curve; 4],
}

impl Default for ImageAdjustments {
    fn default() -> Self {
        Self {
            brightness: 0,
            hue: 0,
            saturation: 100,
            contrast: 0,
            per_channel: false,
            brightness_rgb: [0; 3],
            contrast_rgb: [0; 3],
            curves: [Curve::default(); 4],
        }
    }
}

impl ImageAdjustments {
    pub fn is_default(self) -> bool {
        self == Self::default()
    }
}

pub(super) fn apply_adjustments(image: &mut RgbaImage, adjustments: ImageAdjustments) {
    if adjustments.is_default() {
        return;
    }

    // Process fixed-height bands. This bounds temporary working data and avoids
    // constructing any additional full-image intermediate buffers.
    const TILE_ROWS: u32 = 256;
    let width_bytes = image.width() as usize * 4;
    let rows_per_tile = TILE_ROWS as usize;
    let bytes = image.as_mut();
    for tile in bytes.chunks_mut(width_bytes * rows_per_tile) {
        apply_adjustment_bytes(tile, adjustments);
    }
}

fn apply_adjustment_bytes(bytes: &mut [u8], adjustments: ImageAdjustments) {
    use rayon::prelude::*;
    let brightness = adjustments.brightness as f32 * 2.55;
    let contrast = (100.0 + adjustments.contrast as f32) / 100.0;
    let channel_brightness = adjustments.brightness_rgb.map(|v| v as f32 * 2.55);
    let channel_contrast = adjustments.contrast_rgb.map(|v| (100.0 + v as f32) / 100.0);
    let saturation_multiplier = adjustments.saturation as f32 / 100.0;

    // Each channel curve runs first, then the all-channel curve.
    let curve_luts = adjustments
        .curves
        .iter()
        .any(|c| !c.is_identity())
        .then(|| {
            let master = adjustments.curves[0].lut();
            [1, 2, 3].map(|channel| {
                adjustments.curves[channel]
                    .lut()
                    .map(|value| sample(&master, value))
            })
        });

    bytes.par_chunks_mut(4).for_each(|pixel| {
        let alpha = pixel[3];
        let mut rgb = [pixel[0] as f32, pixel[1] as f32, pixel[2] as f32];
        for index in 0..3 {
            let (c, b) = if adjustments.per_channel {
                (channel_contrast[index], channel_brightness[index])
            } else {
                (contrast, brightness)
            };
            rgb[index] = ((rgb[index] - 127.5) * c + 127.5 + b).clamp(0.0, 255.0);
            if let Some(luts) = &curve_luts {
                rgb[index] = sample(&luts[index], rgb[index]);
            }
        }
        if adjustments.hue == 0 && adjustments.saturation == 100 {
            pixel[0] = rgb[0].round() as u8;
            pixel[1] = rgb[1].round() as u8;
            pixel[2] = rgb[2].round() as u8;
            pixel[3] = alpha;
            return;
        }
        let r = rgb[0] / 255.0;
        let g = rgb[1] / 255.0;
        let b = rgb[2] / 255.0;
        let max = r.max(g).max(b);
        let min = r.min(g).min(b);
        let delta = max - min;
        let mut hue = if delta <= f32::EPSILON {
            0.0
        } else if (max - r).abs() < f32::EPSILON {
            60.0 * ((g - b) / delta).rem_euclid(6.0)
        } else if (max - g).abs() < f32::EPSILON {
            60.0 * (((b - r) / delta) + 2.0)
        } else {
            60.0 * (((r - g) / delta) + 4.0)
        };
        hue = (hue + adjustments.hue as f32).rem_euclid(360.0);
        let saturation = if max <= f32::EPSILON {
            0.0
        } else {
            (delta / max * saturation_multiplier).clamp(0.0, 1.0)
        };
        let value = max;
        let chroma = value * saturation;
        let x = chroma * (1.0 - ((hue / 60.0).rem_euclid(2.0) - 1.0).abs());
        let m = value - chroma;
        let (r1, g1, b1) = match (hue / 60.0).floor() as i32 {
            0 => (chroma, x, 0.0),
            1 => (x, chroma, 0.0),
            2 => (0.0, chroma, x),
            3 => (0.0, x, chroma),
            4 => (x, 0.0, chroma),
            _ => (chroma, 0.0, x),
        };
        pixel[0] = ((r1 + m) * 255.0).round().clamp(0.0, 255.0) as u8;
        pixel[1] = ((g1 + m) * 255.0).round().clamp(0.0, 255.0) as u8;
        pixel[2] = ((b1 + m) * 255.0).round().clamp(0.0, 255.0) as u8;
        pixel[3] = alpha;
    });
}

/// Read a lookup table at a fractional position.
fn sample(lut: &[f32; 256], value: f32) -> f32 {
    let low = value.floor() as usize;
    let high = (low + 1).min(255);
    lut[low] + (lut[high] - lut[low]) * (value - low as f32)
}
