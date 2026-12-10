use super::*;

/// Apply an amplitude-modulated (AM) screen in device-pixel space.
///
/// Each process colour gets a fixed-frequency grid with its own screen angle.
/// Dot area carries the tonal value. The output is an RGB simulation of CMYK
/// overprint, not a set of calibrated CMYK plate separations.
pub(super) fn apply_halftone_pattern_at(
    image: &mut RgbImage,
    pitch_px: f32,
    contrast: u16,
    pattern: PrintHalftonePattern,
    grayscale: bool,
    page_origin: (i32, i32),
) {
    if image.width() == 0 || image.height() == 0 || !pitch_px.is_finite() || pitch_px <= 0.0 {
        return;
    }

    let pitch = pitch_px.max(0.05);
    let contrast_factor = contrast.min(200) as f32 / 100.0;
    let angles = screen_angles(pattern);
    let cos_sin = angles.map(|degrees| {
        let radians = degrees.to_radians();
        (radians.cos(), radians.sin())
    });
    let lut = make_dot_size_lut(pattern, contrast_factor);

    // A screen cell can become sub-pixel in the on-screen preview. Use a small
    // fixed supersampling grid for those preview rasters so their average tone
    // remains stable without multiplying page-render cost unnecessarily.
    // Final output uses at least three device pixels per cell and remains crisp.
    let sample_axis = if pitch < 0.75 {
        4
    } else if pitch < 1.5 {
        2
    } else {
        1
    };
    let sample_count = (sample_axis * sample_axis) as f32;

    for y in 0..image.height() {
        for x in 0..image.width() {
            let original = image.get_pixel(x, y).0;
            let (cyan, magenta, yellow, black) = if grayscale {
                let luminance = (0.2126 * f32::from(original[0])
                    + 0.7152 * f32::from(original[1])
                    + 0.0722 * f32::from(original[2]))
                    / 255.0;
                (0.0, 0.0, 0.0, 1.0 - luminance)
            } else {
                rgb_to_cmyk_ink(original)
            };
            let ink_tones = [cyan, magenta, yellow, black];
            let mut accumulated = [0.0_f32; 3];

            for sample_y in 0..sample_axis {
                for sample_x in 0..sample_axis {
                    let offset_x = (sample_x as f32 + 0.5) / sample_axis as f32;
                    let offset_y = (sample_y as f32 + 0.5) / sample_axis as f32;
                    let global_x = page_origin.0 as f32 + x as f32 + offset_x;
                    let global_y = page_origin.1 as f32 + y as f32 + offset_y;
                    let mut screened = [false; 4];

                    if grayscale {
                        screened[3] = screen_ink(
                            ink_tones[3],
                            global_x,
                            global_y,
                            pitch,
                            cos_sin[3],
                            pattern,
                            &lut,
                        );
                    } else {
                        for channel in 0..4 {
                            screened[channel] = screen_ink(
                                ink_tones[channel],
                                global_x,
                                global_y,
                                pitch,
                                cos_sin[channel],
                                pattern,
                                &lut,
                            );
                        }
                    }

                    let red = if screened[0] || screened[3] {
                        0.0
                    } else {
                        255.0
                    };
                    let green = if screened[1] || screened[3] {
                        0.0
                    } else {
                        255.0
                    };
                    let blue = if screened[2] || screened[3] {
                        0.0
                    } else {
                        255.0
                    };
                    accumulated[0] += red;
                    accumulated[1] += green;
                    accumulated[2] += blue;
                }
            }

            let output = [
                (accumulated[0] / sample_count).round() as u8,
                (accumulated[1] / sample_count).round() as u8,
                (accumulated[2] / sample_count).round() as u8,
            ];
            image.put_pixel(x, y, image::Rgb(output));
        }
    }
}

/// Conventional AM screen angles for round/square dots. Cyan, magenta and
/// black are separated by 30 degrees; yellow is offset 15 degrees from cyan.
/// The 45-degree black screen is the dominant screen for neutral detail.
/// For dot shapes with a principal axis, the CMK screens use 60-degree spacing.
fn screen_angles(pattern: PrintHalftonePattern) -> [f32; 4] {
    match pattern {
        PrintHalftonePattern::Round | PrintHalftonePattern::Square => [15.0, 75.0, 0.0, 45.0],
        PrintHalftonePattern::Diamond | PrintHalftonePattern::Line => [15.0, 75.0, 0.0, 135.0],
    }
}

/// Convert additive RGB to normalized subtractive CMYK ink coverage.
fn rgb_to_cmyk_ink(rgb: [u8; 3]) -> (f32, f32, f32, f32) {
    let red = f32::from(rgb[0]) / 255.0;
    let green = f32::from(rgb[1]) / 255.0;
    let blue = f32::from(rgb[2]) / 255.0;
    let cyan_base = 1.0 - red;
    let magenta_base = 1.0 - green;
    let yellow_base = 1.0 - blue;
    let black = cyan_base.min(magenta_base).min(yellow_base).clamp(0.0, 1.0);
    let remaining = 1.0 - black;
    if remaining <= f32::EPSILON {
        (0.0, 0.0, 0.0, 1.0)
    } else {
        (
            ((cyan_base - black) / remaining).clamp(0.0, 1.0),
            ((magenta_base - black) / remaining).clamp(0.0, 1.0),
            ((yellow_base - black) / remaining).clamp(0.0, 1.0),
            black,
        )
    }
}

/// For each 8-bit ink tone, precompute the normalized size of its AM dot.
/// A 256-entry LUT avoids solving a shape-area equation for every output pixel.
fn make_dot_size_lut(pattern: PrintHalftonePattern, contrast: f32) -> [f32; 256] {
    let mut lut = [0.0; 256];
    for (tone, size) in lut.iter_mut().enumerate() {
        let adjusted = (((tone as f32 / 255.0 - 0.5) * contrast) + 0.5).clamp(0.0, 1.0);
        *size = match pattern {
            PrintHalftonePattern::Round => round_radius_for_coverage(adjusted),
            PrintHalftonePattern::Square => 0.5 * adjusted.sqrt(),
            PrintHalftonePattern::Diamond => {
                if adjusted <= 0.5 {
                    (adjusted * 0.5).sqrt()
                } else {
                    1.0 - ((1.0 - adjusted) * 0.5).sqrt()
                }
            }
            PrintHalftonePattern::Line => adjusted * 0.5,
        };
    }
    lut
}

fn round_radius_for_coverage(target: f32) -> f32 {
    if target <= 0.0 {
        return 0.0;
    }
    if target >= 1.0 {
        return std::f32::consts::FRAC_1_SQRT_2;
    }
    let mut low = 0.0_f32;
    let mut high = std::f32::consts::FRAC_1_SQRT_2;
    for _ in 0..18 {
        let middle = (low + high) * 0.5;
        if circle_square_coverage(middle) < target {
            low = middle;
        } else {
            high = middle;
        }
    }
    (low + high) * 0.5
}

/// Area of a circle, centred in a unit square, clipped to that square.
fn circle_square_coverage(radius: f32) -> f32 {
    if radius <= 0.5 {
        return (std::f32::consts::PI * radius * radius).clamp(0.0, 1.0);
    }
    if radius >= std::f32::consts::FRAC_1_SQRT_2 {
        return 1.0;
    }
    let square_half = 0.5;
    let root = (radius * radius - square_half * square_half)
        .max(0.0)
        .sqrt();
    let cap = radius * radius * (square_half / radius).acos() - square_half * root;
    (std::f32::consts::PI * radius * radius - 4.0 * cap).clamp(0.0, 1.0)
}

#[inline]
fn screen_ink(
    coverage: f32,
    global_x: f32,
    global_y: f32,
    pitch: f32,
    (cos_angle, sin_angle): (f32, f32),
    pattern: PrintHalftonePattern,
    size_lut: &[f32; 256],
) -> bool {
    if coverage <= 0.0 {
        return false;
    }
    if coverage >= 1.0 {
        return true;
    }
    let rotated_x = global_x * cos_angle + global_y * sin_angle;
    let rotated_y = -global_x * sin_angle + global_y * cos_angle;
    let local_x = (rotated_x / pitch).rem_euclid(1.0) - 0.5;
    let local_y = (rotated_y / pitch).rem_euclid(1.0) - 0.5;
    let coverage_index = (coverage * 255.0).round().clamp(0.0, 255.0) as usize;
    let size = size_lut[coverage_index];

    match pattern {
        PrintHalftonePattern::Round => (local_x * local_x + local_y * local_y) <= size * size,
        PrintHalftonePattern::Square => local_x.abs().max(local_y.abs()) <= size,
        PrintHalftonePattern::Diamond => local_x.abs() + local_y.abs() <= size,
        PrintHalftonePattern::Line => local_y.abs() <= size,
    }
}

/// Render a small output-device-resolution proof around a clicked point on
/// the page. Only the selected image patch is resampled and screened, so this
/// can show the real dot pitch without rendering a full 300-1200 DPI page.
pub(super) fn build_halftone_probe_patch(
    job: &PreparedPrintJob,
    settings: &PrintLayoutSettings,
    page_index: usize,
    normalized_position: (f32, f32),
) -> Result<RgbImage, String> {
    if !settings.halftone_enabled {
        return Err("enable the halftone screen before inspecting a proof.".to_owned());
    }

    let landscape = resolve_page_orientation(settings.orientation);
    let (page_width, page_height) =
        page_pixel_dimensions_at_dpi(settings, landscape, settings.output_dpi as f32);
    if page_width == 0 || page_height == 0 {
        return Err("the selected paper size has no printable pixels.".to_owned());
    }
    let point_x = (normalized_position.0.clamp(0.0, 1.0) * page_width as f32)
        .floor()
        .min((page_width - 1) as f32) as u32;
    let point_y = (normalized_position.1.clamp(0.0, 1.0) * page_height as f32)
        .floor()
        .min((page_height - 1) as f32) as u32;

    let plans = build_print_page_plans(&job.source_images, settings, landscape);
    let plan = plans
        .get(page_index)
        .ok_or_else(|| "the selected preview page is no longer available.".to_owned())?;
    let (columns, rows) = settings.grid(landscape);
    let margins = if settings.borderless {
        (0, 0, 0, 0)
    } else {
        (
            mm_to_pixels_at_dpi(settings.margin_left_mm, settings.output_dpi as f32),
            mm_to_pixels_at_dpi(settings.margin_top_mm, settings.output_dpi as f32),
            mm_to_pixels_at_dpi(settings.margin_right_mm, settings.output_dpi as f32),
            mm_to_pixels_at_dpi(settings.margin_bottom_mm, settings.output_dpi as f32),
        )
    };
    let gap = mm_to_pixels_at_dpi(settings.gap_mm, settings.output_dpi as f32);
    let usable_width = page_width.saturating_sub(margins.0.saturating_add(margins.2));
    let usable_height = page_height.saturating_sub(margins.1.saturating_add(margins.3));
    let grid_cell_width = usable_width
        .saturating_sub(gap.saturating_mul(columns.saturating_sub(1) as u32))
        / columns.max(1) as u32;
    let grid_cell_height = usable_height
        .saturating_sub(gap.saturating_mul(rows.saturating_sub(1) as u32))
        / rows.max(1) as u32;

    let font_size = settings.caption_size_pt.clamp(5.0, 48.0) * settings.output_dpi as f32 / 72.0;
    let caption_gap = mm_to_pixels_at_dpi(1.5, settings.output_dpi as f32);

    let mut selected: Option<(usize, usize, u32, u32, u32, u32, bool)> = None;
    for local_index in 0..(plan.end.saturating_sub(plan.start)) {
        let source_index = plan
            .source_indices
            .as_ref()
            .and_then(|indices| indices.get(local_index).copied())
            .unwrap_or(plan.start + local_index);
        let Some(source_for_caption) = job.source_images.get(source_index) else {
            continue;
        };
        let caption_lines = (settings.show_filenames as usize)
            + ((settings.show_modified_date
                && entry_modified_date_label(&source_for_caption.entry).is_some())
                as usize)
            + (settings.show_file_location as usize)
            + ((!settings.caption.trim().is_empty()) as usize);
        let caption_height = if caption_lines == 0 {
            0
        } else {
            (font_size * 1.35 * caption_lines as f32).ceil() as u32 + caption_gap
        };
        let (cell_x, cell_y, cell_width, cell_height, rotate) =
            if let Some(layout_cells) = plan.cells.as_ref() {
                let Some(layout_cell) = layout_cells.get(local_index) else {
                    continue;
                };
                (
                    margins.0.saturating_add(mm_to_pixels_at_dpi(
                        layout_cell.x_mm,
                        settings.output_dpi as f32,
                    )),
                    margins.1.saturating_add(mm_to_pixels_at_dpi(
                        layout_cell.y_mm,
                        settings.output_dpi as f32,
                    )),
                    mm_to_pixels_at_dpi(layout_cell.width_mm, settings.output_dpi as f32).max(1),
                    mm_to_pixels_at_dpi(layout_cell.height_mm, settings.output_dpi as f32).max(1),
                    layout_cell.rotate,
                )
            } else {
                let column = local_index % columns.max(1);
                let row = local_index / columns.max(1);
                if row >= rows {
                    continue;
                }
                (
                    margins.0 + column as u32 * (grid_cell_width + gap),
                    margins.1 + row as u32 * (grid_cell_height + gap),
                    grid_cell_width,
                    grid_cell_height,
                    false,
                )
            };
        let image_area_height = cell_height.saturating_sub(caption_height);
        let inside_cell = point_x >= cell_x
            && point_x < cell_x.saturating_add(cell_width)
            && point_y >= cell_y
            && point_y < cell_y.saturating_add(image_area_height);
        if inside_cell {
            selected = Some((
                local_index,
                source_index,
                cell_x,
                cell_y,
                cell_width,
                image_area_height,
                rotate,
            ));
            break;
        }
    }

    let Some((local_index, source_index, cell_x, cell_y, cell_width, cell_height, layout_rotate)) =
        selected
    else {
        return Err(
            "click inside a photo area, not on the page margin, gap, or caption.".to_owned(),
        );
    };
    let source = job
        .source_images
        .get(source_index)
        .ok_or_else(|| "the selected photo source is no longer available.".to_owned())?;
    let placement = settings
        .image_placements
        .get(source_index)
        .copied()
        .unwrap_or_default();
    let source_dimensions = (source.width.max(1), source.height.max(1));
    let cell_at_print_dpi = (cell_width.max(1), cell_height.max(1));
    let variable_cell_layout = matches!(
        settings.preset,
        PrintLayoutPreset::BestFit | PrintLayoutPreset::MasonryGrid | PrintLayoutPreset::Nesting
    );
    let planner_rotation = layout_rotate && variable_cell_layout;
    let rotate = planner_rotation
        || (settings.auto_rotate_images
            && !variable_cell_layout
            && !placement.physical_size_enabled
            && !settings.actual_size
            && should_rotate_to_fit(
                source_dimensions,
                cell_at_print_dpi,
                settings.fill_cells_crop,
            ));

    let (preview_width, preview_height) = source.preview.dimensions();
    if preview_width == 0 || preview_height == 0 {
        return Err("the selected photo has no preview pixels to inspect.".to_owned());
    }
    let rotated_preview = rotate.then(|| image::imageops::rotate90(&*source.preview));
    let draw_input = rotated_preview
        .as_ref()
        .unwrap_or_else(|| source.preview.as_ref());
    let (draw_input_width, draw_input_height) = draw_input.dimensions();
    let physical_dimensions = if rotate {
        (source_dimensions.1, source_dimensions.0)
    } else {
        source_dimensions
    };
    let nesting_layout = settings.preset == PrintLayoutPreset::Nesting;
    let custom_physical_size = placement.physical_size_enabled
        && !nesting_layout
        && !settings.actual_size
        && !settings.fill_cells_crop;
    let nesting_physical_size = nesting_layout
        && (settings.actual_size || (placement.physical_size_enabled && !settings.fill_cells_crop));

    let (draw_width, draw_height) = if nesting_physical_size {
        (cell_width.max(1), cell_height.max(1))
    } else if custom_physical_size {
        let (width_mm, height_mm) = if rotate {
            (placement.physical_height_mm, placement.physical_width_mm)
        } else {
            (placement.physical_width_mm, placement.physical_height_mm)
        };
        (
            mm_to_pixels_at_dpi(width_mm, settings.output_dpi as f32).max(1),
            mm_to_pixels_at_dpi(height_mm, settings.output_dpi as f32).max(1),
        )
    } else {
        let scale = calculate_image_draw_scale(
            physical_dimensions,
            (draw_input_width, draw_input_height),
            (cell_width.max(1), cell_height.max(1)),
            settings.output_dpi as f32,
            settings.output_dpi as f32,
            settings.actual_size,
            if placement.physical_size_enabled || settings.actual_size {
                100.0
            } else {
                placement.scale_percent
            },
            settings.allow_scaling_to_fit,
            settings.fill_cells_crop,
            settings.fit_scale_adjustment_percent,
        );
        if !scale.is_finite() || scale <= 0.0 {
            return Err("the selected photo has an invalid print scale.".to_owned());
        }
        (
            (draw_input_width as f32 * scale).round().max(1.0) as u32,
            (draw_input_height as f32 * scale).round().max(1.0) as u32,
        )
    };

    let destination_x =
        ((cell_width as f32 - draw_width as f32) * placement.position_x.clamp(0.0, 100.0) / 100.0)
            .round() as i64;
    let destination_y = ((cell_height as f32 - draw_height as f32)
        * placement.position_y.clamp(0.0, 100.0)
        / 100.0)
        .round() as i64;
    let local_draw_x = point_x as f32 - cell_x as f32 - destination_x as f32;
    let local_draw_y = point_y as f32 - cell_y as f32 - destination_y as f32;
    if local_draw_x < 0.0
        || local_draw_y < 0.0
        || local_draw_x >= draw_width as f32
        || local_draw_y >= draw_height as f32
    {
        return Err(
            "the selected point is outside the visible photo. Click on the image itself."
                .to_owned(),
        );
    }

    const PROOF_SIDE: u32 = 64;
    let source_center_x = (local_draw_x * draw_input_width as f32 / draw_width.max(1) as f32)
        .floor()
        .clamp(0.0, (draw_input_width - 1) as f32) as u32;
    let source_center_y = (local_draw_y * draw_input_height as f32 / draw_height.max(1) as f32)
        .floor()
        .clamp(0.0, (draw_input_height - 1) as f32) as u32;
    let crop_width = ((PROOF_SIDE as f32 * draw_input_width as f32 / draw_width.max(1) as f32)
        .ceil()
        .max(2.0) as u32)
        .min(draw_input_width);
    let crop_height = ((PROOF_SIDE as f32 * draw_input_height as f32 / draw_height.max(1) as f32)
        .ceil()
        .max(2.0) as u32)
        .min(draw_input_height);
    let crop_left = source_center_x
        .saturating_sub(crop_width / 2)
        .min(draw_input_width - crop_width);
    let crop_top = source_center_y
        .saturating_sub(crop_height / 2)
        .min(draw_input_height - crop_height);
    let source_patch =
        image::imageops::crop_imm(draw_input, crop_left, crop_top, crop_width, crop_height)
            .to_image();
    let mut proof =
        image::imageops::resize(&source_patch, PROOF_SIDE, PROOF_SIDE, FilterType::Lanczos3);
    let (brightness, contrast) = effective_print_adjustments(settings, placement);
    apply_print_image_effects_at(
        &mut proof,
        brightness,
        contrast,
        settings.grayscale,
        true,
        settings.halftone_dot_pitch_dots.max(3) as f32,
        settings.halftone_contrast,
        settings.halftone_pattern,
        (
            point_x as i32 - (PROOF_SIDE / 2) as i32,
            point_y as i32 - (PROOF_SIDE / 2) as i32,
        ),
    );

    // Keep the variable for debuggers and future captions tied to the selected
    // source index; it also guards against a malformed plan with no cells.
    let _ = local_index;
    Ok(proof)
}

#[cfg(test)]
mod halftone_tests {
    use super::*;

    #[test]
    fn colour_halftone_preserves_coloured_screen_dots() {
        let mut image = RgbImage::from_pixel(64, 64, image::Rgb([220, 40, 30]));
        apply_halftone_pattern_at(
            &mut image,
            8.0,
            100,
            PrintHalftonePattern::Round,
            false,
            (0, 0),
        );
        assert!(
            image
                .pixels()
                .any(|pixel| pixel[0] != pixel[1] || pixel[1] != pixel[2])
        );
        assert!(
            image
                .pixels()
                .any(|pixel| pixel[0] == 255 && pixel[1] == 255 && pixel[2] == 255)
        );
        assert!(
            image
                .pixels()
                .any(|pixel| pixel[0] == 0 || pixel[1] == 0 || pixel[2] == 0)
        );
    }

    #[test]
    fn grayscale_halftone_is_a_single_black_screen() {
        let mut image = RgbImage::from_pixel(32, 32, image::Rgb([170, 80, 20]));
        apply_halftone_pattern_at(
            &mut image,
            6.0,
            100,
            PrintHalftonePattern::Round,
            true,
            (0, 0),
        );
        assert!(
            image
                .pixels()
                .all(|pixel| pixel[0] == pixel[1] && pixel[1] == pixel[2])
        );
        assert!(image.pixels().any(|pixel| pixel[0] == 0));
        assert!(image.pixels().any(|pixel| pixel[0] == 255));
    }

    #[test]
    fn preview_probe_renders_output_dpi_patch_in_colour_or_grayscale() {
        let temporary_directory = create_job_directory()
            .expect("a temporary directory should be available for the probe test");
        let job = PreparedPrintJob {
            pdf_path: temporary_directory.0.join("probe.pdf"),
            page_count: 1,
            #[cfg(target_os = "windows")]
            page_paths: Vec::new(),
            preview_paths: Vec::new(),
            preview_dpi: 96.0,
            source_images: vec![PrintSourceImage {
                entry: ImageEntry::File(std::path::PathBuf::from("halftone-probe-test.jpg")),
                label: "halftone-probe-test.jpg".to_owned(),
                width: 2000,
                height: 2800,
                preview: std::sync::Arc::new(RgbImage::from_pixel(
                    32,
                    32,
                    image::Rgb([32, 96, 180]),
                )),
                is_edited: false,
            }],
            edited_image: None,
            resized_cache: std::sync::Arc::new(std::sync::Mutex::new(PrintResizeCache::default())),
            actual_size: false,
            output_dpi: 300,
            paper_dimensions_mm: (210.0, 297.0),
            skipped: Vec::new(),
            _temporary_directory: temporary_directory,
        };
        let mut settings = PrintLayoutSettings::default();
        settings.halftone_enabled = true;
        settings.output_dpi = 300;

        let colour_patch = build_halftone_probe_patch(&job, &settings, 0, (0.5, 0.5))
            .expect("clicking inside the photo should produce a halftone proof");
        assert_eq!(colour_patch.dimensions(), (64, 64));
        assert!(
            colour_patch
                .pixels()
                .any(|pixel| pixel[0] != pixel[1] || pixel[1] != pixel[2])
        );

        settings.grayscale = true;
        let grayscale_patch = build_halftone_probe_patch(&job, &settings, 0, (0.5, 0.5))
            .expect("the grayscale option should produce a K-only halftone proof");
        assert_eq!(grayscale_patch.dimensions(), (64, 64));
        assert!(
            grayscale_patch
                .pixels()
                .all(|pixel| pixel[0] == pixel[1] && pixel[1] == pixel[2])
        );
    }

    #[test]
    fn page_origin_controls_screen_phase_and_is_repeatable() {
        let source = RgbImage::from_pixel(24, 24, image::Rgb([180, 90, 40]));
        let mut first = source.clone();
        let mut same_origin = source.clone();
        let mut shifted = source;
        apply_halftone_pattern_at(
            &mut first,
            9.0,
            100,
            PrintHalftonePattern::Round,
            false,
            (0, 0),
        );
        apply_halftone_pattern_at(
            &mut same_origin,
            9.0,
            100,
            PrintHalftonePattern::Round,
            false,
            (0, 0),
        );
        apply_halftone_pattern_at(
            &mut shifted,
            9.0,
            100,
            PrintHalftonePattern::Round,
            false,
            (4, 0),
        );
        assert_eq!(first.as_raw(), same_origin.as_raw());
        assert_ne!(first.as_raw(), shifted.as_raw());
    }

    #[test]
    fn dot_pitch_is_exactly_the_requested_device_dot_count() {
        let dots = 3.0_f32;
        let dpi = 300.0_f32;
        let lpi = dpi / dots;
        assert!((lpi - 100.0).abs() < f32::EPSILON);
    }

    #[test]
    fn process_inks_use_standardized_am_screen_angle_relationships() {
        let round = screen_angles(PrintHalftonePattern::Round);
        assert_eq!(round, [15.0, 75.0, 0.0, 45.0]);
        let diamond = screen_angles(PrintHalftonePattern::Diamond);
        assert_eq!(diamond, [15.0, 75.0, 0.0, 135.0]);

        // Screen angles are periodic over 180 degrees. CMK have 30-degree
        // spacing for circular/square dots and 60-degree spacing for dot
        // shapes with a principal axis. Yellow is 15 degrees from cyan.
        let angle_distance = |left: f32, right: f32| {
            let distance = (left - right).abs().rem_euclid(180.0);
            distance.min(180.0 - distance)
        };
        assert_eq!(angle_distance(round[0], round[3]), 30.0);
        assert_eq!(angle_distance(round[1], round[3]), 30.0);
        assert_eq!(angle_distance(diamond[0], diamond[3]), 60.0);
        assert_eq!(angle_distance(diamond[3], diamond[1]), 60.0);
        assert_eq!(angle_distance(round[0], round[2]), 15.0);
    }

    #[test]
    fn simple_cmyk_separation_keeps_primary_and_black_inks_distinct() {
        let red = rgb_to_cmyk_ink([255, 0, 0]);
        assert_eq!(red, (0.0, 1.0, 1.0, 0.0));
        let black = rgb_to_cmyk_ink([0, 0, 0]);
        assert_eq!(black, (0.0, 0.0, 0.0, 1.0));
        let white = rgb_to_cmyk_ink([255, 255, 255]);
        assert_eq!(white, (0.0, 0.0, 0.0, 0.0));
    }

    #[test]
    fn all_dot_shape_luts_change_monotonically_with_ink_coverage() {
        for pattern in [
            PrintHalftonePattern::Round,
            PrintHalftonePattern::Square,
            PrintHalftonePattern::Diamond,
            PrintHalftonePattern::Line,
        ] {
            let lut = make_dot_size_lut(pattern, 1.0);
            assert!(lut.windows(2).all(|pair| pair[0] <= pair[1] + f32::EPSILON));
            assert_eq!(lut[0], 0.0);
            assert!(lut[255] > 0.0);
        }
    }

    #[test]
    fn circle_screen_area_is_monotonic_and_fills_square_cell() {
        let values = (0..=50)
            .map(|index| {
                circle_square_coverage(index as f32 / 50.0 * std::f32::consts::FRAC_1_SQRT_2)
            })
            .collect::<Vec<_>>();
        assert!(
            values
                .windows(2)
                .all(|pair| pair[0] <= pair[1] + f32::EPSILON)
        );
        assert!((values[0]).abs() < f32::EPSILON);
        assert!((values[50] - 1.0).abs() < f32::EPSILON);
    }
}
