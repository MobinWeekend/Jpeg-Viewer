//! Rectangular crop rendering and boundary antialiasing.
use super::{MAX_EDIT_PIXELS, CropRenderOptions, CropSpec};
use super::sampling::{build_blurred_backdrop, sample_bilinear};
use image::{Rgba, RgbaImage};

#[cfg(test)]
pub fn render_crop(source: &RgbaImage, spec: CropSpec) -> Result<RgbaImage, String> {
    render_crop_with_options(source, spec, CropRenderOptions::default())
}

pub fn render_crop_with_options(
    source: &RgbaImage,
    spec: CropSpec,
    options: CropRenderOptions,
) -> Result<RgbaImage, String> {
    let spec = if options.allow_out_of_bounds {
        spec.validate_geometry()?
    } else {
        spec.normalized(source.width(), source.height())?
    };
    let width = spec.width.round().clamp(1.0, u32::MAX as f32) as u32;
    let height = spec.height.round().clamp(1.0, u32::MAX as f32) as u32;
    let pixels = u64::from(width)
        .checked_mul(u64::from(height))
        .ok_or_else(|| "The crop dimensions are too large.".to_string())?;
    let bytes = pixels
        .checked_mul(4)
        .ok_or_else(|| "The crop would exceed addressable memory.".to_string())?;
    if bytes > usize::MAX as u64 || pixels > MAX_EDIT_PIXELS {
        return Err("The crop exceeds the 25-megapixel editing limit.".into());
    }

    let corners = spec.corners();
    let fully_inside = corners.iter().all(|point| {
        point[0] >= 0.0
            && point[1] >= 0.0
            && point[0] <= source.width() as f32
            && point[1] <= source.height() as f32
    });
    if spec.rotation_deg.abs() < 0.0001 && fully_inside {
        let x = spec.x.round().max(0.0) as u32;
        let y = spec.y.round().max(0.0) as u32;
        let width = width.min(source.width().saturating_sub(x));
        let height = height.min(source.height().saturating_sub(y));
        if width == 0 || height == 0 {
            return Err("The crop region is empty.".into());
        }
        return Ok(image::imageops::crop_imm(source, x, y, width, height).to_image());
    }

    let blurred_backdrop = if options.allow_out_of_bounds && options.blurred_fill {
        Some(build_blurred_backdrop(
            source,
            width,
            height,
            options.blur_amount,
        ))
    } else {
        None
    };
    let opacity = options.blur_opacity.clamp(0.0, 1.0);
    let mut output = RgbaImage::new(width, height);
    let center = spec.center();
    let radians = spec.rotation_deg.to_radians();
    let cos = radians.cos();
    let sin = radians.sin();
    let source_step_x = spec.width / width as f32;
    let source_step_y = spec.height / height as f32;
    for y in 0..height {
        let local_y = (y as f32 + 0.5 - height as f32 * 0.5) * source_step_y;
        for x in 0..width {
            let local_x = (x as f32 + 0.5 - width as f32 * 0.5) * source_step_x;
            let source_x = center[0] + local_x * cos - local_y * sin;
            let source_y = center[1] + local_x * sin + local_y * cos;
            let mut background = image::Rgba(options.background_color);
            if let Some(backdrop) = blurred_backdrop.as_ref() {
                let backdrop_x = (x as f32 + 0.5) * backdrop.width() as f32 / width as f32 - 0.5;
                let backdrop_y = (y as f32 + 0.5) * backdrop.height() as f32 / height as f32 - 0.5;
                let blurred = sample_bilinear(backdrop, backdrop_x, backdrop_y);
                for channel in 0..3 {
                    background.0[channel] = (f32::from(background.0[channel]) * (1.0 - opacity)
                        + f32::from(blurred.0[channel]) * opacity)
                        .round()
                        .clamp(0.0, 255.0) as u8;
                }
                background.0[3] = 255;
            }
            let pixel = sample_crop_pixel_antialiased(
                source,
                source_x,
                source_y,
                source_step_x,
                source_step_y,
                cos,
                sin,
                background,
            );
            output.put_pixel(x, y, pixel);
        }
    }
    Ok(output)
}

/// Sample the source with a small coverage grid only for pixels touching the
/// source boundary. Pixels fully inside/outside retain the fast single-sample
/// path; the 4×4 boundary samples smooth the rotated silhouette without
/// supersampling the entire crop.
fn sample_crop_pixel_antialiased(
    source: &RgbaImage,
    source_x: f32,
    source_y: f32,
    step_x: f32,
    step_y: f32,
    cos: f32,
    sin: f32,
    outside: Rgba<u8>,
) -> Rgba<u8> {
    const GRID: usize = 4;
    let half_x = step_x.abs() * 0.5;
    let half_y = step_y.abs() * 0.5;
    // The rotated output-pixel footprint is an axis-aligned rectangle with
    // these half extents in source coordinates.
    let radius_x = cos.abs() * half_x + sin.abs() * half_y;
    let radius_y = sin.abs() * half_x + cos.abs() * half_y;
    let image_width = source.width() as f32;
    let image_height = source.height() as f32;

    let fully_inside = source_x - radius_x >= 0.0
        && source_y - radius_y >= 0.0
        && source_x + radius_x <= image_width
        && source_y + radius_y <= image_height;
    if fully_inside {
        return sample_bilinear(source, source_x - 0.5, source_y - 0.5);
    }

    let fully_outside = source_x + radius_x <= 0.0
        || source_y + radius_y <= 0.0
        || source_x - radius_x >= image_width
        || source_y - radius_y >= image_height;
    if fully_outside {
        return outside;
    }

    let mut accumulated = [0.0_f32; 4];
    let mut samples = 0.0_f32;
    for sample_y in 0..GRID {
        let offset_y = ((sample_y as f32 + 0.5) / GRID as f32 - 0.5) * step_y;
        for sample_x in 0..GRID {
            let offset_x = ((sample_x as f32 + 0.5) / GRID as f32 - 0.5) * step_x;
            let x = source_x + offset_x * cos - offset_y * sin;
            let y = source_y + offset_x * sin + offset_y * cos;
            let pixel = if x >= 0.0 && y >= 0.0 && x < image_width && y < image_height {
                sample_bilinear(source, x - 0.5, y - 0.5)
            } else {
                outside
            };
            for (channel, value) in pixel.0.into_iter().enumerate() {
                accumulated[channel] += f32::from(value);
            }
            samples += 1.0;
        }
    }
    Rgba(accumulated.map(|value| (value / samples).round().clamp(0.0, 255.0) as u8))
}
