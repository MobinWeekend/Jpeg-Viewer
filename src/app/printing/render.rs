use super::*;

#[derive(Clone, Copy)]
pub(super) enum PrintRenderMode {
    Preview,
    Final,
}

pub(super) fn resolve_page_orientation(orientation: PrintOrientation) -> bool {
    match orientation {
        PrintOrientation::Portrait => false,
        PrintOrientation::Landscape => true,
        // Legacy settings may still contain this serialized variant. It is
        // treated as Portrait rather than selecting from image metadata.
        PrintOrientation::Automatic => false,
    }
}

pub(super) fn has_unapplied_sizing_changes(settings: &PrintLayoutSettings) -> bool {
    settings.actual_size_draft != settings.actual_size
        || settings
            .image_placements
            .iter()
            .any(PrintImagePlacement::physical_size_draft_changed)
}

/// Global Actual Size overrides per-photo sizing. Do not let the user commit
/// that override while a per-photo draft is pending and would become hidden.
pub(super) fn can_apply_actual_size_draft(settings: &PrintLayoutSettings) -> bool {
    if settings.actual_size_draft == settings.actual_size {
        return false;
    }

    let is_enabling_global_actual_size = settings.actual_size_draft && !settings.actual_size;
    !is_enabling_global_actual_size
        || !settings
            .image_placements
            .iter()
            .any(PrintImagePlacement::physical_size_draft_changed)
}

pub(super) fn preview_layout_settings_equal(
    left: &PrintLayoutSettings,
    right: &PrintLayoutSettings,
) -> bool {
    let mut left = left.clone();
    let mut right = right.clone();
    // Selecting another photo only changes which placement controls are shown;
    // it does not change the rendered page until an actual placement is edited.
    left.selected_image = 0;
    right.selected_image = 0;
    // Draft controls are deliberately excluded from preview invalidation. The
    // applied values below are the only values used by the layout/render path.
    left.actual_size_draft = left.actual_size;
    right.actual_size_draft = right.actual_size;
    for placement in &mut left.image_placements {
        placement.normalize_draft_for_preview_comparison();
    }
    for placement in &mut right.image_placements {
        placement.normalize_draft_for_preview_comparison();
    }
    left == right
}

/// Match the preview raster to the page's full physical display-pixel width.
/// `page_width_points` is an egui logical-point dimension and `paper_width_mm` is physical.
pub(super) fn preview_dpi_for_displayed_page(
    page_width_points: f32,
    pixels_per_point: f32,
    paper_width_mm: f32,
) -> f32 {
    let physical_width_inches = (paper_width_mm.max(1.0) / 25.4).max(0.01);
    let displayed_physical_pixels = page_width_points.max(1.0) * pixels_per_point.max(0.5);
    (displayed_physical_pixels / physical_width_inches).clamp(8.0, 300.0)
}

/// Avoid rebuilds for small viewport/scale jitter that cannot visibly change
/// the preview raster's effective resolution.
pub(super) fn preview_dpi_requires_refresh(rendered_dpi: f32, target_dpi: f32) -> bool {
    !rendered_dpi.is_finite() || !target_dpi.is_finite() || (rendered_dpi - target_dpi).abs() >= 1.0
}

pub(super) fn mm_to_pixels_at_dpi(value: f32, dpi: f32) -> u32 {
    (value.max(0.0) / 25.4 * dpi).round().max(0.0) as u32
}

pub(super) fn render_layout_page(
    images: &[&PrintSourceImage],
    source_indices: &[usize],
    settings: &PrintLayoutSettings,
    page_width: u32,
    page_height: u32,
    columns: usize,
    rows: usize,
    dpi: f32,
    mode: PrintRenderMode,
    edited_image: Option<&(PathBuf, Arc<RgbaImage>)>,
    resized_cache: Option<&Arc<Mutex<PrintResizeCache>>>,
    layout_cells: Option<&[PrintLayoutCell]>,
) -> Result<RgbImage, String> {
    let margins = if settings.borderless {
        (0, 0, 0, 0)
    } else {
        (
            mm_to_pixels_at_dpi(settings.margin_left_mm, dpi),
            mm_to_pixels_at_dpi(settings.margin_top_mm, dpi),
            mm_to_pixels_at_dpi(settings.margin_right_mm, dpi),
            mm_to_pixels_at_dpi(settings.margin_bottom_mm, dpi),
        )
    };
    let gap_x = mm_to_pixels_at_dpi(settings.gap_mm, dpi);
    let gap_y = gap_x;
    let usable_width = page_width.saturating_sub(margins.0.saturating_add(margins.2));
    let usable_height = page_height.saturating_sub(margins.1.saturating_add(margins.3));
    let total_gap_width = gap_x.saturating_mul(columns.saturating_sub(1) as u32);
    let total_gap_height = gap_y.saturating_mul(rows.saturating_sub(1) as u32);
    let grid_cell_width = usable_width.saturating_sub(total_gap_width) / columns.max(1) as u32;
    let grid_cell_height = usable_height.saturating_sub(total_gap_height) / rows.max(1) as u32;
    if usable_width < 8
        || usable_height < 8
        || (layout_cells.is_none() && (grid_cell_width < 8 || grid_cell_height < 8))
    {
        return Err("the selected margins and spacing leave no usable photo area.".to_owned());
    }

    let mut page = RgbImage::from_pixel(page_width, page_height, image::Rgb([255, 255, 255]));
    let mut text_items = Vec::new();

    for (local_index, source) in images.iter().enumerate() {
        let source = *source;
        let source_index = source_indices
            .get(local_index)
            .copied()
            .unwrap_or(local_index);
        let (cell_x, cell_y, cell_width, cell_height) = if let Some(layout_cells) = layout_cells {
            let Some(layout_cell) = layout_cells.get(local_index) else {
                return Err(
                    "the automatic page layout did not contain a cell for every image.".to_owned(),
                );
            };
            (
                margins
                    .0
                    .saturating_add(mm_to_pixels_at_dpi(layout_cell.x_mm, dpi)),
                margins
                    .1
                    .saturating_add(mm_to_pixels_at_dpi(layout_cell.y_mm, dpi)),
                mm_to_pixels_at_dpi(layout_cell.width_mm, dpi).max(1),
                mm_to_pixels_at_dpi(layout_cell.height_mm, dpi).max(1),
            )
        } else {
            let column = local_index % columns.max(1);
            let row = local_index / columns.max(1);
            if row >= rows {
                break;
            }
            (
                margins.0 + column as u32 * (grid_cell_width + gap_x),
                margins.1 + row as u32 * (grid_cell_height + gap_y),
                grid_cell_width,
                grid_cell_height,
            )
        };

        let font_size = settings.caption_size_pt.clamp(5.0, 48.0) * dpi / 72.0;
        let mut labels = Vec::new();
        if settings.show_filenames {
            labels.push(source.label.clone());
        }
        if settings.show_modified_date {
            if let Some(modified) = entry_modified_date_label(&source.entry) {
                labels.push(format!("Modified: {modified}"));
            }
        }
        if settings.show_file_location {
            labels.push(format!("Location: {}", entry_location_label(&source.entry)));
        }
        if !settings.caption.trim().is_empty() {
            labels.push(settings.caption.trim().to_owned());
        }
        let caption_gap = mm_to_pixels_at_dpi(1.5, dpi);
        let caption_height = if labels.is_empty() {
            0
        } else {
            (font_size * 1.35 * labels.len() as f32).ceil() as u32 + caption_gap
        };
        let image_area_height = cell_height.saturating_sub(caption_height);
        if image_area_height < 8 {
            return Err("captions leave too little room for the photos. Reduce the number of rows or remove a caption.".to_owned());
        }

        let source_image = match mode {
            PrintRenderMode::Preview => Arc::clone(&source.preview),
            PrintRenderMode::Final => {
                let rgba = if source.is_edited {
                    let Some((edited_path, edited_pixels)) = edited_image else {
                        return Err(format!(
                            "the edited source for {} is no longer available.",
                            source.label
                        ));
                    };
                    if !matches!(&source.entry, ImageEntry::File(path) if path == edited_path) {
                        return Err(format!(
                            "the edited source path for {} no longer matches.",
                            source.label
                        ));
                    }
                    (**edited_pixels).clone()
                } else {
                    decode_for_print(source.entry.clone(), source_index, true)
                        .map_err(|error| format!("{}: {error}", source.label))?
                        .0
                };
                Arc::new(flatten_alpha_on_white(&rgba))
            }
        };

        let mut cell_canvas =
            RgbImage::from_pixel(cell_width, image_area_height, image::Rgb([255, 255, 255]));
        let placement = settings
            .image_placements
            .get(source_index)
            .copied()
            .unwrap_or_default();
        let layout_rotate = layout_cells
            .and_then(|cells| cells.get(local_index))
            .is_some_and(|cell| cell.rotate);
        draw_source_in_cell(
            &mut cell_canvas,
            &source_image,
            (source.width, source.height),
            settings,
            placement,
            dpi,
            source_index,
            layout_rotate,
            matches!(mode, PrintRenderMode::Preview)
                .then_some(resized_cache)
                .flatten(),
        )?;
        // Clip the cell to the page bounds. This is relevant for borderless
        // layouts and floating-point to pixel rounding in variable-cell plans.
        if cell_x < page_width && cell_y < page_height {
            let visible_width = cell_width.min(page_width - cell_x);
            let visible_height = cell_canvas.height().min(page_height - cell_y);
            if visible_width > 0 && visible_height > 0 {
                let clipped =
                    image::imageops::crop_imm(&cell_canvas, 0, 0, visible_width, visible_height)
                        .to_image();
                overlay(&mut page, &clipped, i64::from(cell_x), i64::from(cell_y));
            }
        }

        if !labels.is_empty() {
            let max_chars = ((cell_width as f32 / (font_size * 0.58)).floor() as usize).max(4);
            for (line, label) in labels.iter().enumerate() {
                let label = truncate_print_label(label, max_chars);
                let baseline = cell_y as f32
                    + image_area_height as f32
                    + caption_gap as f32
                    + font_size * (line as f32 + 0.95);
                text_items.push((
                    cell_x as f32 + cell_width as f32 * 0.5,
                    baseline,
                    font_size,
                    label,
                ));
            }
        }
    }

    if !text_items.is_empty() {
        overlay_print_text(&mut page, &text_items, &settings.caption_font_family)?;
    }
    Ok(page)
}

pub(super) fn should_rotate_to_fit(
    source: (u32, u32),
    cell: (u32, u32),
    fill_cells_crop: bool,
) -> bool {
    let (source_width, source_height) = source;
    let (cell_width, cell_height) = cell;
    if source_width == 0 || source_height == 0 || cell_width == 0 || cell_height == 0 {
        return false;
    }
    let normal_x = cell_width as f64 / source_width as f64;
    let normal_y = cell_height as f64 / source_height as f64;
    let rotated_x = cell_width as f64 / source_height as f64;
    let rotated_y = cell_height as f64 / source_width as f64;
    if fill_cells_crop {
        // Cover mode should choose the orientation requiring the least
        // enlargement, which preserves the greatest source area.
        rotated_x.max(rotated_y) < normal_x.max(normal_y) * 0.99
    } else {
        // Contain mode chooses the orientation that occupies more of the cell.
        normal_x.min(normal_y).max(0.0).min(1.0) < rotated_x.min(rotated_y).max(0.0).min(1.0) * 0.99
    }
}

pub(super) fn calculate_image_draw_scale(
    physical_dimensions: (u32, u32),
    preview_dimensions: (u32, u32),
    cell_dimensions: (u32, u32),
    dpi: f32,
    output_dpi: f32,
    actual_size: bool,
    placement_scale_percent: f32,
    allow_upscale: bool,
    fill_cells_crop: bool,
    fit_scale_adjustment_percent: f32,
) -> f32 {
    let dpi_scale = dpi / output_dpi.max(1.0);
    let preview_to_source = physical_dimensions.0 as f32 / preview_dimensions.0.max(1) as f32;
    if actual_size {
        return dpi_scale * preview_to_source;
    }

    let cell_width_at_print_dpi = cell_dimensions.0 as f32 / dpi_scale;
    let cell_height_at_print_dpi = cell_dimensions.1 as f32 / dpi_scale;
    let scale_x = cell_width_at_print_dpi / physical_dimensions.0.max(1) as f32;
    let scale_y = cell_height_at_print_dpi / physical_dimensions.1.max(1) as f32;
    let fit_scale = if fill_cells_crop {
        scale_x.max(scale_y)
    } else {
        scale_x.min(scale_y)
    };
    // Cover mode must be allowed to enlarge in order to remove empty cell
    // areas. Contain mode only enlarges when the user explicitly enables it.
    let fit_scale = if allow_upscale || fill_cells_crop {
        fit_scale
    } else {
        fit_scale.min(1.0)
    };
    let fit_adjustment = if allow_upscale && !fill_cells_crop {
        (100.0 + fit_scale_adjustment_percent.clamp(-25.0, 25.0)) / 100.0
    } else {
        1.0
    };
    fit_scale
        * fit_adjustment
        * dpi_scale
        * preview_to_source
        * placement_scale_percent.clamp(25.0, 200.0)
        / 100.0
}

pub(super) fn draw_source_in_cell(
    cell: &mut RgbImage,
    source: &RgbImage,
    original_dimensions: (u32, u32),
    settings: &PrintLayoutSettings,
    placement: PrintImagePlacement,
    dpi: f32,
    source_index: usize,
    layout_rotate: bool,
    resized_cache: Option<&Arc<Mutex<PrintResizeCache>>>,
) -> Result<(), String> {
    let (source_width, source_height) = source.dimensions();
    if source_width == 0 || source_height == 0 {
        return Ok(());
    }

    let dpi_scale = settings.output_dpi as f32 / dpi;
    let cell_at_print_dpi = (
        (cell.width() as f32 * dpi_scale).round().max(1.0) as u32,
        (cell.height() as f32 * dpi_scale).round().max(1.0) as u32,
    );
    let variable_cell_layout = matches!(
        settings.preset,
        PrintLayoutPreset::BestFit | PrintLayoutPreset::MasonryGrid | PrintLayoutPreset::Nesting
    );
    let nesting_layout = settings.preset == PrintLayoutPreset::Nesting;
    let planner_rotation = layout_rotate
        && matches!(
            settings.preset,
            PrintLayoutPreset::BestFit
                | PrintLayoutPreset::MasonryGrid
                | PrintLayoutPreset::Nesting
        );
    let rotate = planner_rotation
        || (settings.auto_rotate_images
            && !variable_cell_layout
            && !placement.physical_size_enabled
            && !settings.actual_size
            && should_rotate_to_fit(
                original_dimensions,
                cell_at_print_dpi,
                settings.fill_cells_crop,
            ));
    // Rotation swaps dimensions. Delay the actual pixel rotation until after
    // the resized-image cache lookup so repeated preview updates can reuse the
    // cached rotated rendition without rotating the full source again.
    let (draw_input_width, draw_input_height) = if rotate {
        (source_height, source_width)
    } else {
        (source_width, source_height)
    };
    let physical_dimensions = if rotate {
        (original_dimensions.1, original_dimensions.0)
    } else {
        original_dimensions
    };

    // A reduced preview source still represents the original physical pixel
    // dimensions. Convert its dimensions to the current page DPI for actual-size
    // placement; normal fit placement uses the preview source aspect ratio.
    let (brightness, contrast) = effective_print_adjustments(settings, placement);
    let grayscale = settings.grayscale || settings.halftone_enabled;
    let halftone_dot_pitch_px = mm_to_pixels_at_dpi(settings.halftone_dot_size_mm, dpi).max(2);
    // The global Actual Size mode is explicitly for every photo, so it takes
    // precedence over a previously-applied per-photo physical-size override.
    let custom_physical_size = placement.physical_size_enabled
        && !nesting_layout
        && !settings.actual_size
        && !settings.fill_cells_crop;
    let nesting_physical_size = nesting_layout
        && (settings.actual_size || (placement.physical_size_enabled && !settings.fill_cells_crop));

    let (draw_width, draw_height) = if nesting_physical_size {
        // The Nesting planner owns the physical cell dimensions. This covers
        // per-photo targets and global Actual Size, with page bounds already
        // applied; the rendered image therefore fills the planned image area.
        (cell.width().max(1), cell.height().max(1))
    } else if custom_physical_size {
        let (width_mm, height_mm) = if rotate {
            (placement.physical_height_mm, placement.physical_width_mm)
        } else {
            (placement.physical_width_mm, placement.physical_height_mm)
        };
        (
            mm_to_pixels_at_dpi(width_mm, dpi).max(1),
            mm_to_pixels_at_dpi(height_mm, dpi).max(1),
        )
    } else {
        let scale = calculate_image_draw_scale(
            physical_dimensions,
            (draw_input_width, draw_input_height),
            cell.dimensions(),
            dpi,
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
            return Err("the requested image scale is invalid.".to_owned());
        }
        (
            (draw_input_width as f32 * scale).round().max(1.0) as u32,
            (draw_input_height as f32 * scale).round().max(1.0) as u32,
        )
    };
    let needs_resize = draw_width != draw_input_width || draw_height != draw_input_height;
    let needs_effects = brightness != 0 || contrast != 0 || grayscale || settings.halftone_enabled;
    let key = PrintResizeCacheKey {
        source_index,
        width: draw_width,
        height: draw_height,
        rotated: rotate,
        brightness,
        contrast,
        grayscale,
        halftone_enabled: settings.halftone_enabled,
        halftone_dot_pitch_px,
        halftone_contrast: settings.halftone_contrast,
        halftone_pattern: settings.halftone_pattern,
    };
    let resized = if !rotate && !needs_resize && !needs_effects {
        None
    } else {
        let cached =
            resized_cache.and_then(|cache| cache.lock().ok().and_then(|mut cache| cache.get(key)));
        if let Some(cached) = cached {
            Some(cached)
        } else {
            // Construct a rotated source only on a cache miss. The common
            // repeated-preview path reuses the resized and color-adjusted rendition.
            let rotated = rotate.then(|| image::imageops::rotate90(source));
            let draw_input = rotated.as_ref().unwrap_or(source);
            let mut image = if needs_resize {
                resize(draw_input, draw_width, draw_height, FilterType::Lanczos3)
            } else {
                (*draw_input).clone()
            };
            apply_print_image_effects(
                &mut image,
                brightness,
                contrast,
                grayscale,
                settings.halftone_enabled,
                halftone_dot_pitch_px,
                settings.halftone_contrast,
                settings.halftone_pattern,
            );
            let image = match resized_cache {
                Some(cache) => match cache.lock() {
                    Ok(mut cache) => cache.insert(key, image),
                    Err(_) => Arc::new(image),
                },
                None => Arc::new(image),
            };
            Some(image)
        }
    };
    let draw_source = resized.as_deref().unwrap_or(source);

    let destination_x = ((cell.width() as f32 - draw_width as f32)
        * placement.position_x.clamp(0.0, 100.0)
        / 100.0)
        .round() as i64;
    let destination_y = ((cell.height() as f32 - draw_height as f32)
        * placement.position_y.clamp(0.0, 100.0)
        / 100.0)
        .round() as i64;

    let visible_left = destination_x.max(0) as u32;
    let visible_top = destination_y.max(0) as u32;
    let visible_right = (destination_x + i64::from(draw_width))
        .min(i64::from(cell.width()))
        .max(0) as u32;
    let visible_bottom = (destination_y + i64::from(draw_height))
        .min(i64::from(cell.height()))
        .max(0) as u32;
    if visible_left >= visible_right || visible_top >= visible_bottom {
        return Ok(());
    }

    let crop_left = (i64::from(visible_left) - destination_x).max(0) as u32;
    let crop_top = (i64::from(visible_top) - destination_y).max(0) as u32;
    let crop_width =
        (visible_right - visible_left).min(draw_source.width().saturating_sub(crop_left));
    let crop_height =
        (visible_bottom - visible_top).min(draw_source.height().saturating_sub(crop_top));
    if crop_width == 0 || crop_height == 0 {
        return Ok(());
    }
    let cropped =
        image::imageops::crop_imm(draw_source, crop_left, crop_top, crop_width, crop_height)
            .to_image();
    overlay(
        cell,
        &cropped,
        i64::from(visible_left),
        i64::from(visible_top),
    );
    Ok(())
}

pub(super) fn effective_print_adjustments(
    settings: &PrintLayoutSettings,
    placement: PrintImagePlacement,
) -> (i16, i16) {
    match settings.adjustment_scope {
        PrintAdjustmentScope::WholeDocument => (settings.brightness, settings.contrast),
        PrintAdjustmentScope::PerPhoto => (placement.brightness, placement.contrast),
    }
}

pub(super) fn apply_print_image_effects(
    image: &mut RgbImage,
    brightness: i16,
    contrast: i16,
    grayscale: bool,
    halftone_enabled: bool,
    halftone_dot_pitch_px: u32,
    halftone_contrast: u16,
    halftone_pattern: PrintHalftonePattern,
) {
    let brightness_offset = brightness.clamp(-100, 100) as f32 * 2.55;
    let contrast_factor = (1.0 + contrast.clamp(-100, 100) as f32 / 100.0).max(0.0);

    if brightness != 0 || contrast != 0 || grayscale || halftone_enabled {
        for pixel in image.pixels_mut() {
            let mut channels = pixel.0;
            for channel in &mut channels {
                let adjusted =
                    ((*channel as f32 - 127.5) * contrast_factor + 127.5 + brightness_offset)
                        .round()
                        .clamp(0.0, 255.0) as u8;
                *channel = adjusted;
            }
            if grayscale || halftone_enabled {
                let luminance = (0.2126 * channels[0] as f32
                    + 0.7152 * channels[1] as f32
                    + 0.0722 * channels[2] as f32)
                    .round()
                    .clamp(0.0, 255.0) as u8;
                channels = [luminance; 3];
            }
            *pixel = image::Rgb(channels);
        }
    }

    if halftone_enabled {
        apply_halftone_pattern(
            image,
            halftone_dot_pitch_px.max(2),
            halftone_contrast,
            halftone_pattern,
        );
    }
}

pub(super) fn apply_halftone_pattern(
    image: &mut RgbImage,
    pitch: u32,
    contrast: u16,
    pattern: PrintHalftonePattern,
) {
    let (width, height) = image.dimensions();
    if width == 0 || height == 0 {
        return;
    }

    let pitch = pitch.max(2);
    let contrast_factor = contrast.min(200) as f32 / 100.0;
    let half_pitch = pitch as f32 * 0.5;
    // At full ink coverage the round screen should fill the whole cell; the
    // sqrt(2) factor accounts for the square cell's diagonal.
    let max_radius = (pitch as f32 - 1.0) * 0.5 * std::f32::consts::SQRT_2;

    for cell_y in (0..height).step_by(pitch as usize) {
        for cell_x in (0..width).step_by(pitch as usize) {
            let cell_right = (cell_x + pitch).min(width);
            let cell_bottom = (cell_y + pitch).min(height);
            let mut luminance_sum = 0.0_f64;
            let mut sample_count = 0_u64;
            for y in cell_y..cell_bottom {
                for x in cell_x..cell_right {
                    let pixel = image.get_pixel(x, y).0;
                    luminance_sum += 0.2126 * pixel[0] as f64
                        + 0.7152 * pixel[1] as f64
                        + 0.0722 * pixel[2] as f64;
                    sample_count += 1;
                }
            }
            if sample_count == 0 {
                continue;
            }
            let average = (luminance_sum / sample_count as f64) as f32;
            let adjusted_luminance =
                ((average - 127.5) * contrast_factor + 127.5).clamp(0.0, 255.0);
            let darkness = (1.0 - adjusted_luminance / 255.0).clamp(0.0, 1.0);
            let size_factor = darkness.sqrt();
            let radius = max_radius * size_factor;
            let center_x = cell_x as f32 + half_pitch;
            let center_y = cell_y as f32 + half_pitch;
            // Preserve a tone inside each dot rather than using pure black.
            // Brighter source cells produce smaller, lighter dots; darker cells
            // produce larger, darker dots. This adds continuous gray values to
            // the screen and avoids the harsh binary appearance of the old pass.
            let dot_gray = 255.0 * (1.0 - size_factor).clamp(0.0, 1.0);
            // Scale the antialias band with the halftone pitch. Larger dots get a
            // slightly wider tonal transition, while tiny preview dots retain a
            // narrow edge so neighboring cells do not blur together.
            let edge_softness = (pitch as f32 * 0.14).clamp(0.75, 1.6);

            // Each cell is averaged before any of its pixels are overwritten,
            // so the screen can be drawn in place without a second full-size
            // raster allocation. Smoothstep coverage antialiases every shape.
            for y in cell_y..cell_bottom {
                for x in cell_x..cell_right {
                    let dx = (x as f32 + 0.5 - center_x).abs();
                    let dy = (y as f32 + 0.5 - center_y).abs();
                    let distance = match pattern {
                        PrintHalftonePattern::Round => (dx * dx + dy * dy).sqrt(),
                        PrintHalftonePattern::Square => dx.max(dy),
                        PrintHalftonePattern::Diamond => {
                            (dx + dy) * std::f32::consts::FRAC_1_SQRT_2
                        }
                        PrintHalftonePattern::Line => dy,
                    };
                    let coverage = if darkness <= 0.001 {
                        0.0
                    } else {
                        let edge = ((radius + edge_softness - distance) / (2.0 * edge_softness))
                            .clamp(0.0, 1.0);
                        edge * edge * (3.0 - 2.0 * edge)
                    };
                    let value = (255.0 - coverage * (255.0 - dot_gray))
                        .round()
                        .clamp(0.0, 255.0) as u8;
                    image.put_pixel(x, y, image::Rgb([value, value, value]));
                }
            }
        }
    }
}

pub(super) fn save_preview_jpeg(path: &Path, image: &RgbImage) -> Result<(), String> {
    let file = fs::File::create(path)
        .map_err(|error| format!("could not create preview page {}: {error}", path.display()))?;
    JpegEncoder::new_with_quality(file, PREVIEW_JPEG_QUALITY)
        .write_image(
            image.as_raw(),
            image.width(),
            image.height(),
            ExtendedColorType::Rgb8,
        )
        .map_err(|error| format!("could not encode preview page {}: {error}", path.display()))
}

pub(super) fn save_final_jpeg(path: &Path, image: &RgbImage, quality: u8) -> Result<(), String> {
    let file = fs::File::create(path)
        .map_err(|error| format!("could not create print page {}: {error}", path.display()))?;
    JpegEncoder::new_with_quality(file, quality.clamp(1, 100))
        .write_image(
            image.as_raw(),
            image.width(),
            image.height(),
            ExtendedColorType::Rgb8,
        )
        .map_err(|error| format!("could not encode print page {}: {error}", path.display()))
}

pub(super) fn overlay_print_text(
    page: &mut RgbImage,
    items: &[(f32, f32, f32, String)],
    font_family: &str,
) -> Result<(), String> {
    let width = page.width();
    let height = page.height();
    let mut svg = format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{width}\" height=\"{height}\" viewBox=\"0 0 {width} {height}\">"
    );
    for (x, y, size, text) in items {
        svg.push_str(&format!(
            "<text x=\"{x:.2}\" y=\"{y:.2}\" font-family=\"{}\" font-size=\"{size:.2}\" text-anchor=\"middle\" fill=\"#202020\">{}</text>",
            escape_xml_text(font_family),
            escape_xml_text(text)
        ));
    }
    svg.push_str("</svg>");

    let font_database = PRINT_FONT_DATABASE
        .get_or_init(|| {
            let mut database = resvg::usvg::fontdb::Database::new();
            database.load_system_fonts();
            Arc::new(database)
        })
        .clone();
    let options = resvg::usvg::Options {
        fontdb: font_database,
        ..Default::default()
    };
    let tree = resvg::usvg::Tree::from_str(&svg, &options)
        .map_err(|error| format!("could not lay out print captions: {error}"))?;
    let mut pixmap = resvg::tiny_skia::Pixmap::new(width, height)
        .ok_or_else(|| "could not allocate the print-caption surface.".to_owned())?;
    resvg::render(
        &tree,
        resvg::tiny_skia::Transform::default(),
        &mut pixmap.as_mut(),
    );

    let data = pixmap.data();
    for y in 0..height {
        for x in 0..width {
            let offset = ((y * width + x) * 4) as usize;
            let alpha = u32::from(data[offset + 3]);
            if alpha == 0 {
                continue;
            }
            let unpremultiply =
                |value: u8| ((u32::from(value) * 255 + alpha / 2) / alpha).min(255) as u8;
            let source = [
                unpremultiply(data[offset]),
                unpremultiply(data[offset + 1]),
                unpremultiply(data[offset + 2]),
            ];
            let destination = page.get_pixel_mut(x, y);
            let inverse_alpha = 255 - alpha;
            for channel in 0..3 {
                destination[channel] = ((u32::from(source[channel]) * alpha
                    + u32::from(destination[channel]) * inverse_alpha
                    + 127)
                    / 255) as u8;
            }
        }
    }
    Ok(())
}

pub(super) fn entry_modified_date_label(entry: &ImageEntry) -> Option<String> {
    let path = match entry {
        ImageEntry::File(path) => path,
        ImageEntry::Zip(item) => &item.archive_path,
        ImageEntry::S7z(item) => &item.archive_path,
        ImageEntry::Rar(item) => &item.archive_path,
    };
    let modified = fs::metadata(path).ok()?.modified().ok()?;
    Some(
        chrono::DateTime::<chrono::Local>::from(modified)
            .format("%Y-%m-%d %H:%M")
            .to_string(),
    )
}

pub(super) fn entry_location_label(entry: &ImageEntry) -> String {
    match entry {
        ImageEntry::File(path) => path.display().to_string(),
        ImageEntry::Zip(item) => format!("{}::{}", item.archive_path.display(), item.name),
        ImageEntry::S7z(item) => format!("{}::{}", item.archive_path.display(), item.name),
        ImageEntry::Rar(item) => format!("{}::{}", item.archive_path.display(), item.name),
    }
}

pub(super) fn truncate_print_label(value: &str, max_chars: usize) -> String {
    let clean = value
        .chars()
        .filter(|ch| !ch.is_control())
        .collect::<String>();
    let count = clean.chars().count();
    if count <= max_chars {
        clean
    } else {
        let keep = max_chars.saturating_sub(1);
        format!("{}…", clean.chars().take(keep).collect::<String>())
    }
}

pub(super) fn escape_xml_text(value: &str) -> String {
    value
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&apos;")
}
