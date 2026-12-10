//! Shared image sampling and low-resolution blurred-background generation.
use image::{Rgba, RgbaImage};

/// Create a blurred, cover-fitted copy for the out-of-bounds canvas. The
/// temporary is deliberately capped so a 25-megapixel crop does not require
/// another full-size image buffer just for its background.
pub(super) fn build_blurred_backdrop(
    source: &RgbaImage,
    output_width: u32,
    output_height: u32,
    blur_amount: f32,
) -> RgbaImage {
    const MAX_BACKDROP_SIDE: u32 = 2048;
    let scale = (MAX_BACKDROP_SIDE as f32 / output_width.max(output_height).max(1) as f32).min(1.0);
    let width = ((output_width as f32 * scale).round() as u32).max(1);
    let height = ((output_height as f32 * scale).round() as u32).max(1);
    let downsample_factor = blur_downsample_factor(blur_amount);
    let blur_width = (width / downsample_factor).max(1);
    let blur_height = (height / downsample_factor).max(1);
    // Resample directly into the blur resolution instead of building a full
    // 2048px backdrop and shrinking it afterward. This avoids both the extra
    // allocation and the full-resolution sampling work at stronger blur steps.
    let source_aspect = source.width() as f32 / source.height().max(1) as f32;
    let target_aspect = width as f32 / height.max(1) as f32;
    let (crop_left, crop_top, crop_width, crop_height) = if source_aspect > target_aspect {
        let crop_width = source.height() as f32 * target_aspect;
        (
            (source.width() as f32 - crop_width) * 0.5,
            0.0,
            crop_width,
            source.height() as f32,
        )
    } else {
        let crop_height = source.width() as f32 / target_aspect.max(0.0001);
        (
            0.0,
            (source.height() as f32 - crop_height) * 0.5,
            source.width() as f32,
            crop_height,
        )
    };
    let mut fitted = RgbaImage::new(blur_width, blur_height);
    for y in 0..blur_height {
        for x in 0..blur_width {
            let source_x = crop_left + (x as f32 + 0.5) * crop_width / blur_width as f32;
            let source_y = crop_top + (y as f32 + 0.5) * crop_height / blur_height as f32;
            fitted.put_pixel(
                x,
                y,
                sample_bilinear(source, source_x - 0.5, source_y - 0.5),
            );
        }
    }
    // Scale the blur radius along with the reduced resolution so the apparent
    // blur remains comparable when this backdrop is stretched to the crop.
    let scaled_blur = blur_amount.max(0.0) * scale / downsample_factor as f32;
    if scaled_blur <= 0.05 {
        fitted
    } else {
        image::imageops::blur(&fitted, scaled_blur)
    }
}

/// Lower-resolution blur inputs make large Gaussian radii substantially
/// cheaper. The returned backdrop is sampled with normalized coordinates, so
/// it does not need to be scaled back up after blurring.
pub(super) fn blur_downsample_factor(blur_amount: f32) -> u32 {
    if blur_amount >= 32.0 {
        8
    } else if blur_amount >= 16.0 {
        4
    } else if blur_amount >= 4.0 {
        2
    } else {
        1
    }
}

pub(super) fn sample_bilinear(source: &RgbaImage, x: f32, y: f32) -> Rgba<u8> {
    let max_x = source.width().saturating_sub(1) as f32;
    let max_y = source.height().saturating_sub(1) as f32;
    let x = x.clamp(0.0, max_x);
    let y = y.clamp(0.0, max_y);
    let x0 = x.floor() as u32;
    let y0 = y.floor() as u32;
    let x1 = (x0 + 1).min(source.width().saturating_sub(1));
    let y1 = (y0 + 1).min(source.height().saturating_sub(1));
    let fx = x - x0 as f32;
    let fy = y - y0 as f32;
    let p00 = source.get_pixel(x0, y0).0;
    let p10 = source.get_pixel(x1, y0).0;
    let p01 = source.get_pixel(x0, y1).0;
    let p11 = source.get_pixel(x1, y1).0;
    let mut result = [0_u8; 4];
    for channel in 0..4 {
        let top = p00[channel] as f32 * (1.0 - fx) + p10[channel] as f32 * fx;
        let bottom = p01[channel] as f32 * (1.0 - fx) + p11[channel] as f32 * fx;
        result[channel] = (top * (1.0 - fy) + bottom * fy).round().clamp(0.0, 255.0) as u8;
    }
    Rgba(result)
}
