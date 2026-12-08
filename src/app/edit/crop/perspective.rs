//! Perspective warp rendering and homography solving.
use super::{MAX_EDIT_PIXELS, CropRenderOptions, PerspectiveQuad};
use super::sampling::{build_blurred_backdrop, sample_bilinear};
use image::{Rgba, RgbaImage};

// Convenience wrapper retained for the unit tests; production code uses the
// options-aware renderer so out-of-bounds/background settings are respected.
#[cfg(test)]
pub fn render_perspective(
    source: &RgbaImage,
    quad: PerspectiveQuad,
    target_aspect_ratio: Option<f32>,
) -> Result<RgbaImage, String> {
    render_perspective_with_options(
        source,
        quad,
        target_aspect_ratio,
        CropRenderOptions::default(),
    )
}

pub fn render_perspective_with_options(
    source: &RgbaImage,
    quad: PerspectiveQuad,
    target_aspect_ratio: Option<f32>,
    options: CropRenderOptions,
) -> Result<RgbaImage, String> {
    let quad = quad.validate_with_bounds(
        source.width(),
        source.height(),
        options.allow_out_of_bounds,
    )?;
    let p = quad.points;
    let distance = |a: [f32; 2], b: [f32; 2]| {
        ((b[0] - a[0]).powi(2) + (b[1] - a[1]).powi(2)).sqrt()
    };
    // Opposite edges differ in length under perspective. Averaging them gives
    // a less biased estimate of the document's rectified pixel dimensions.
    let mut width = ((distance(p[0], p[1]) + distance(p[3], p[2])) * 0.5)
        .round()
        .max(1.0);
    let mut height = ((distance(p[0], p[3]) + distance(p[1], p[2])) * 0.5)
        .round()
        .max(1.0);
    if let Some(ratio) = target_aspect_ratio.filter(|ratio| ratio.is_finite() && *ratio > 0.0) {
        if width / height > ratio {
            height = (width / ratio).round().max(1.0);
        } else {
            width = (height * ratio).round().max(1.0);
        }
    }
    if width > u32::MAX as f32 || height > u32::MAX as f32 {
        return Err("The perspective output dimensions are too large.".into());
    }
    let output_width = width as u32;
    let output_height = height as u32;
    let pixels = u64::from(output_width)
        .checked_mul(u64::from(output_height))
        .ok_or_else(|| "The perspective output is too large.".to_string())?;
    let bytes = pixels
        .checked_mul(4)
        .ok_or_else(|| "The perspective output is too large.".to_string())?;
    if bytes > usize::MAX as u64 || pixels > MAX_EDIT_PIXELS {
        return Err("The perspective output exceeds the 25-megapixel editing limit.".into());
    }

    // Solve the projective transform from output rectangle coordinates to the
    // four source-image corners. This maps every output pixel directly to the
    // original source, avoiding repeated resampling.
    let destination = [
        [0.0, 0.0],
        [output_width as f32, 0.0],
        [output_width as f32, output_height as f32],
        [0.0, output_height as f32],
    ];
    let coefficients = solve_homography(destination, p)?;
    let blurred_backdrop = if options.allow_out_of_bounds && options.blurred_fill {
        Some(build_blurred_backdrop(
            source,
            output_width,
            output_height,
            options.blur_amount,
        ))
    } else {
        None
    };
    let opacity = options.blur_opacity.clamp(0.0, 1.0);
    let mut output = RgbaImage::new(output_width, output_height);

    let map_point = |dx: f32, dy: f32| -> Result<[f32; 2], String> {
        let denominator = coefficients[6] * dx + coefficients[7] * dy + 1.0;
        if denominator.abs() < 1.0e-8 {
            return Err("The perspective transform is degenerate.".into());
        }
        Ok([
            (coefficients[0] * dx + coefficients[1] * dy + coefficients[2]) / denominator,
            (coefficients[3] * dx + coefficients[4] * dy + coefficients[5]) / denominator,
        ])
    };
    let outside_pixel = |x: u32, y: u32| -> Rgba<u8> {
        let mut background = Rgba(options.background_color);
        if let Some(backdrop) = blurred_backdrop.as_ref() {
            let backdrop_x = (x as f32 + 0.5) * backdrop.width() as f32
                / output_width as f32 - 0.5;
            let backdrop_y = (y as f32 + 0.5) * backdrop.height() as f32
                / output_height as f32 - 0.5;
            let blurred = sample_bilinear(backdrop, backdrop_x, backdrop_y);
            for channel in 0..3 {
                background.0[channel] = (f32::from(background.0[channel]) * (1.0 - opacity)
                    + f32::from(blurred.0[channel]) * opacity)
                    .round()
                    .clamp(0.0, 255.0) as u8;
            }
            background.0[3] = 255;
        }
        background
    };
    let is_inside = |point: [f32; 2]| {
        point[0] >= 0.0
            && point[1] >= 0.0
            && point[0] < source.width() as f32
            && point[1] < source.height() as f32
    };
    // Supersampling is only needed when the selected quadrilateral actually
    // crosses the source boundary. Running it for an entirely in-bounds quad
    // needlessly blends rounded subpixel samples and can shift exact source
    // pixel values by one even for an axis-aligned rectangle.
    let crosses_source_bounds = p.iter().any(|point| {
        point[0] < 0.0
            || point[1] < 0.0
            || point[0] > source.width() as f32
            || point[1] > source.height() as f32
    });
    const EDGE_GRID: usize = 4;
    for y in 0..output_height {
        for x in 0..output_width {
            let center = map_point(x as f32 + 0.5, y as f32 + 0.5)?;
            let nearest_edge_distance = center[0]
                .min(source.width() as f32 - center[0])
                .min(center[1])
                .min(source.height() as f32 - center[1]);
            if !crosses_source_bounds
                || nearest_edge_distance > 1.5
                || nearest_edge_distance < -1.5
            {
                let pixel = if is_inside(center) {
                    sample_bilinear(source, center[0] - 0.5, center[1] - 0.5)
                } else {
                    outside_pixel(x, y)
                };
                output.put_pixel(x, y, pixel);
                continue;
            }

            // Supersample only pixels near the source boundary. This creates a
            // smooth transition into the selected background without making the
            // full perspective transform 16× more expensive.
            let background = outside_pixel(x, y);
            let mut accumulated = [0.0_f32; 4];
            let mut samples = 0.0_f32;
            for sub_y in 0..EDGE_GRID {
                for sub_x in 0..EDGE_GRID {
                    let dx = x as f32 + (sub_x as f32 + 0.5) / EDGE_GRID as f32;
                    let dy = y as f32 + (sub_y as f32 + 0.5) / EDGE_GRID as f32;
                    let mapped = map_point(dx, dy)?;
                    let pixel = if is_inside(mapped) {
                        sample_bilinear(source, mapped[0] - 0.5, mapped[1] - 0.5)
                    } else {
                        background
                    };
                    for (channel, value) in pixel.0.into_iter().enumerate() {
                        accumulated[channel] += f32::from(value);
                    }
                    samples += 1.0;
                }
            }
            output.put_pixel(
                x,
                y,
                Rgba(accumulated.map(|value| {
                    (value / samples).round().clamp(0.0, 255.0) as u8
                })),
            );
        }
    }
    Ok(output)
}

fn solve_homography(from: [[f32; 2]; 4], to: [[f32; 2]; 4]) -> Result<[f32; 8], String> {
    let mut matrix = [[0.0_f64; 9]; 8];
    for index in 0..4 {
        let x = from[index][0] as f64;
        let y = from[index][1] as f64;
        let u = to[index][0] as f64;
        let v = to[index][1] as f64;
        let row = index * 2;
        matrix[row] = [x, y, 1.0, 0.0, 0.0, 0.0, -u * x, -u * y, u];
        matrix[row + 1] = [0.0, 0.0, 0.0, x, y, 1.0, -v * x, -v * y, v];
    }
    for column in 0..8 {
        let pivot = (column..8)
            .max_by(|a, b| matrix[*a][column].abs().total_cmp(&matrix[*b][column].abs()))
            .ok_or_else(|| "The perspective transform is degenerate.".to_string())?;
        if matrix[pivot][column].abs() < 1.0e-10 {
            return Err("The perspective transform is degenerate.".into());
        }
        matrix.swap(column, pivot);
        let divisor = matrix[column][column];
        for cell in column..=8 {
            matrix[column][cell] /= divisor;
        }
        for row in 0..8 {
            if row == column {
                continue;
            }
            let factor = matrix[row][column];
            for cell in column..=8 {
                matrix[row][cell] -= factor * matrix[column][cell];
            }
        }
    }
    let mut result = [0.0_f32; 8];
    for index in 0..8 {
        result[index] = matrix[index][8] as f32;
    }
    Ok(result)
}
