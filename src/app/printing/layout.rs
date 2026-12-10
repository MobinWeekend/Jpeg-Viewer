use super::*;

pub(super) fn effective_layout_aspect(image: &PrintSourceImage) -> f32 {
    // BestFit, Masonry and Nesting build variable cells around the source's native
    // display orientation. Fixed-grid layouts can use auto-rotation when the
    // assigned cell benefits from a quarter-turn.
    image.width.max(1) as f32 / image.height.max(1) as f32
}

pub(super) fn build_print_page_plans(
    images: &[PrintSourceImage],
    settings: &PrintLayoutSettings,
    landscape: bool,
) -> Vec<PrintPagePlan> {
    if images.is_empty() {
        return Vec::new();
    }
    match settings.preset {
        PrintLayoutPreset::BestFit => {
            return build_best_fit_page_plans(images, settings, landscape);
        }
        PrintLayoutPreset::MasonryGrid => {
            return build_masonry_page_plans(images, settings, landscape);
        }
        PrintLayoutPreset::Nesting => {
            return build_nesting_page_plans(images, settings, landscape);
        }
        _ => {}
    }

    let capacity = settings.photos_per_page().max(1);
    (0..images.len())
        .step_by(capacity)
        .map(|start| PrintPagePlan {
            start,
            end: (start + capacity).min(images.len()),
            source_indices: None,
            cells: None,
        })
        .collect()
}

/// Fit an aspect-ratio-preserving rectangle inside a maximum cell size.
pub(super) fn fit_layout_aspect_in_box(
    aspect: f32,
    maximum_width: f32,
    maximum_height: f32,
) -> (f32, f32) {
    let aspect = aspect.max(0.001);
    let width = maximum_width.min(maximum_height * aspect).max(1.0);
    let height = (width / aspect).min(maximum_height).max(1.0);
    (width, height)
}

/// Pick the orientation occupying the larger area in a Masonry track.
/// Keep the original orientation for ties to avoid unnecessary pixel rotation.
pub(super) fn masonry_fit_dimensions(
    aspect: f32,
    maximum_width: f32,
    maximum_height: f32,
    allow_rotation: bool,
) -> (f32, f32, bool) {
    let normal = fit_layout_aspect_in_box(aspect, maximum_width, maximum_height);
    if !allow_rotation {
        return (normal.0, normal.1, false);
    }

    let rotated = fit_layout_aspect_in_box(1.0 / aspect.max(0.001), maximum_width, maximum_height);
    let normal_area = normal.0 * normal.1;
    let rotated_area = rotated.0 * rotated.1;
    if rotated_area > normal_area * 1.001 {
        (rotated.0, rotated.1, true)
    } else {
        (normal.0, normal.1, false)
    }
}

/// Build a variable-cell masonry layout with either a fixed number of columns
/// or a fixed number of rows. Items retain their aspect ratio, with optional
/// quarter-turn rotation when that occupies more of the selected track. The next
/// item is placed into the shortest available column/row. A new page starts
/// when the next item cannot fit in any track on the current page.
pub(super) fn build_masonry_page_plans(
    images: &[PrintSourceImage],
    settings: &PrintLayoutSettings,
    landscape: bool,
) -> Vec<PrintPagePlan> {
    if images.is_empty() {
        return Vec::new();
    }

    let (page_width_mm, page_height_mm) = selected_page_dimensions_mm(settings, landscape);
    let (left, top, right, bottom) = if settings.borderless {
        (0.0, 0.0, 0.0, 0.0)
    } else {
        (
            settings.margin_left_mm.clamp(0.0, 50.0),
            settings.margin_top_mm.clamp(0.0, 50.0),
            settings.margin_right_mm.clamp(0.0, 50.0),
            settings.margin_bottom_mm.clamp(0.0, 50.0),
        )
    };
    let content_width = (page_width_mm - left - right).max(1.0);
    let content_height = (page_height_mm - top - bottom).max(1.0);
    let gap = settings.gap_mm.clamp(0.0, 20.0);
    let caption_lines = (settings.show_filenames as usize)
        + (settings.show_modified_date as usize)
        + (settings.show_file_location as usize)
        + ((!settings.caption.trim().is_empty()) as usize);
    let caption_height = if caption_lines == 0 {
        0.0
    } else {
        (settings.caption_size_pt.clamp(5.0, 48.0) * 1.42 * caption_lines as f32 + 5.0) * 25.4
            / 72.0
    };
    let available_image_height = (content_height - caption_height).max(1.0);
    let track_count = settings.masonry_count.clamp(1, 8) as usize;
    let mut pages = Vec::new();
    let mut cursor = 0usize;

    while cursor < images.len() {
        let page_start = cursor;
        let mut source_indices = Vec::new();
        let mut cells = Vec::new();

        match settings.masonry_axis {
            PrintMasonryAxis::Columns => {
                let track_width = (content_width - gap * track_count.saturating_sub(1) as f32)
                    .max(1.0)
                    / track_count as f32;
                let mut column_bottoms = vec![0.0f32; track_count];

                while cursor < images.len() {
                    let image = &images[cursor];
                    let aspect = effective_layout_aspect(image).max(0.001);
                    let (fitted_width, fitted_height, rotate) = masonry_fit_dimensions(
                        aspect,
                        track_width,
                        available_image_height,
                        settings.auto_rotate_images,
                    );
                    let cell_height = fitted_height + caption_height;

                    let target_column = column_bottoms
                        .iter()
                        .enumerate()
                        .filter_map(|(column, used_height)| {
                            let y = if *used_height > 0.0 {
                                *used_height + gap
                            } else {
                                0.0
                            };
                            (y + cell_height <= content_height + 0.01)
                                .then_some((column, *used_height))
                        })
                        .min_by(|left, right| left.1.total_cmp(&right.1))
                        .map(|(column, _)| column);

                    let Some(column) = target_column else {
                        if cells.is_empty() {
                            // The image was reduced to the available track height,
                            // so this is only a floating-point safety fallback.
                            break;
                        }
                        break;
                    };

                    let y = if column_bottoms[column] > 0.0 {
                        column_bottoms[column] + gap
                    } else {
                        0.0
                    };
                    let track_x = column as f32 * (track_width + gap);
                    let x = track_x + (track_width - fitted_width) * 0.5;
                    cells.push(PrintLayoutCell {
                        x_mm: x,
                        y_mm: y,
                        width_mm: fitted_width.max(1.0),
                        height_mm: cell_height.max(caption_height + 1.0),
                        rotate,
                    });
                    source_indices.push(cursor);
                    column_bottoms[column] = y + cell_height;
                    cursor += 1;
                }
            }
            PrintMasonryAxis::Rows => {
                let track_height = (content_height - gap * track_count.saturating_sub(1) as f32)
                    .max(1.0)
                    / track_count as f32;
                let row_image_height = (track_height - caption_height).max(1.0);
                let mut row_widths = vec![0.0f32; track_count];

                while cursor < images.len() {
                    let image = &images[cursor];
                    let aspect = effective_layout_aspect(image).max(0.001);
                    let (fitted_width, fitted_height, rotate) = masonry_fit_dimensions(
                        aspect,
                        content_width,
                        row_image_height,
                        settings.auto_rotate_images,
                    );
                    let cell_height = fitted_height + caption_height;

                    let target_row = row_widths
                        .iter()
                        .enumerate()
                        .filter_map(|(row, used_width)| {
                            let x = if *used_width > 0.0 {
                                *used_width + gap
                            } else {
                                0.0
                            };
                            (x + fitted_width <= content_width + 0.01).then_some((row, *used_width))
                        })
                        .min_by(|left, right| left.1.total_cmp(&right.1))
                        .map(|(row, _)| row);

                    let Some(row) = target_row else {
                        if cells.is_empty() {
                            break;
                        }
                        break;
                    };

                    let x = if row_widths[row] > 0.0 {
                        row_widths[row] + gap
                    } else {
                        0.0
                    };
                    let track_y = row as f32 * (track_height + gap);
                    let y = track_y + (track_height - cell_height).max(0.0) * 0.5;
                    cells.push(PrintLayoutCell {
                        x_mm: x,
                        y_mm: y,
                        width_mm: fitted_width.max(1.0),
                        height_mm: cell_height.max(caption_height + 1.0),
                        rotate,
                    });
                    source_indices.push(cursor);
                    row_widths[row] = x + fitted_width;
                    cursor += 1;
                }
            }
        }

        if source_indices.is_empty() {
            // Never drop a photo because a very small custom page or unusual
            // caption setting made the masonry tracks degenerate.
            let image = &images[cursor];
            let aspect = effective_layout_aspect(image).max(0.001);
            let width = content_width.min(available_image_height * aspect).max(1.0);
            let height = (width / aspect).min(available_image_height).max(1.0);
            source_indices.push(cursor);
            cells.push(PrintLayoutCell {
                x_mm: (content_width - width) * 0.5,
                y_mm: 0.0,
                width_mm: width,
                height_mm: height + caption_height,
                rotate: false,
            });
            cursor += 1;
        }

        pages.push(PrintPagePlan {
            start: page_start,
            end: cursor,
            source_indices: Some(source_indices),
            cells: Some(cells),
        });
    }

    pages
}

#[derive(Clone, Copy)]
pub(super) struct NestingFreeRect {
    pub(super) x_mm: f32,
    pub(super) y_mm: f32,
    pub(super) width_mm: f32,
    pub(super) height_mm: f32,
}

#[derive(Clone, Copy)]
pub(super) struct NestingItem {
    pub(super) source_index: usize,
    pub(super) width_mm: f32,
    pub(super) image_height_mm: f32,
    pub(super) minimum_size_mm: f32,
    pub(super) allow_scale_down: bool,
}

/// Convert source-pixel dimensions to their physical size at an output DPI.
/// The result is deliberately not clamped to Nesting's user min/max limits.
pub(super) fn source_pixel_dimensions_mm(width: u32, height: u32, dpi: f32) -> (f32, f32) {
    let dpi = dpi.max(1.0);
    (
        width.max(1) as f32 / dpi * 25.4,
        height.max(1) as f32 / dpi * 25.4,
    )
}

pub(super) fn build_nesting_page_plans(
    images: &[PrintSourceImage],
    settings: &PrintLayoutSettings,
    landscape: bool,
) -> Vec<PrintPagePlan> {
    if images.is_empty() {
        return Vec::new();
    }

    let (page_width_mm, page_height_mm) = selected_page_dimensions_mm(settings, landscape);
    let (left, top, right, bottom) = if settings.borderless {
        (0.0, 0.0, 0.0, 0.0)
    } else {
        (
            settings.margin_left_mm.clamp(0.0, 50.0),
            settings.margin_top_mm.clamp(0.0, 50.0),
            settings.margin_right_mm.clamp(0.0, 50.0),
            settings.margin_bottom_mm.clamp(0.0, 50.0),
        )
    };
    let content_width = (page_width_mm - left - right).max(1.0);
    let content_height = (page_height_mm - top - bottom).max(1.0);
    let caption_lines = (settings.show_filenames as usize)
        + (settings.show_modified_date as usize)
        + (settings.show_file_location as usize)
        + ((!settings.caption.trim().is_empty()) as usize);
    let caption_height = if caption_lines == 0 {
        0.0
    } else {
        (settings.caption_size_pt.clamp(5.0, 48.0) * 1.42 * caption_lines as f32 + 5.0) * 25.4
            / 72.0
    };
    let available_image_height = (content_height - caption_height).max(1.0);
    let configured_minimum = settings.nesting_min_size_mm.clamp(1.0, 1000.0);
    let configured_maximum = settings.nesting_max_size_mm.clamp(1.0, 1000.0);
    let gap = settings.gap_mm.clamp(0.0, 20.0);
    let output_dpi = settings.output_dpi.max(1) as f32;

    let mut base_items = images
        .iter()
        .enumerate()
        .map(|(source_index, image)| {
            let placement = settings
                .image_placements
                .get(source_index)
                .copied()
                .unwrap_or_default();
            // Actual Size is the physical source-pixel footprint at the selected
            // output DPI. Keep this independent from Nesting min/max; the only
            // allowed reduction is the proportional cap imposed by the page.
            let (mut width_mm, mut height_mm) = if settings.actual_size {
                source_pixel_dimensions_mm(image.width, image.height, output_dpi)
            } else if placement.physical_size_enabled {
                (
                    placement.physical_width_mm.clamp(1.0, 1000.0),
                    placement.physical_height_mm.clamp(1.0, 1000.0),
                )
            } else {
                let aspect = effective_layout_aspect(image).max(0.001);
                let maximum_for_aspect = |aspect: f32| {
                    if aspect >= 1.0 {
                        content_width.min(available_image_height * aspect)
                    } else {
                        available_image_height.min(content_width / aspect)
                    }
                };
                let page_maximum = if settings.auto_rotate_images {
                    maximum_for_aspect(aspect).max(maximum_for_aspect(1.0 / aspect))
                } else {
                    maximum_for_aspect(aspect)
                };
                let maximum_size = configured_maximum.min(page_maximum.max(1.0));
                if aspect >= 1.0 {
                    (maximum_size, maximum_size / aspect)
                } else {
                    (maximum_size * aspect, maximum_size)
                }
            };

            if !placement.physical_size_enabled && !settings.actual_size {
                // Global Actual Size is defined by source pixels / output DPI;
                // a previously saved per-photo fit scale must not alter it.
                let scale = placement.scale_percent.clamp(25.0, 200.0) / 100.0;
                width_mm *= scale;
                height_mm *= scale;
            }
            let aspect = (width_mm / height_mm.max(0.001)).max(0.001);
            let maximum_for_aspect = |aspect: f32| {
                if aspect >= 1.0 {
                    content_width.min(available_image_height * aspect)
                } else {
                    available_image_height.min(content_width / aspect)
                }
            };
            let page_maximum = if settings.auto_rotate_images {
                maximum_for_aspect(aspect).max(maximum_for_aspect(1.0 / aspect))
            } else {
                maximum_for_aspect(aspect)
            }
            .max(1.0);
            // Global Actual Size defines the physical cell from source pixels / DPI.
            // Do not silently clamp that request to Nesting's user min/max; only the
            // printable page area may reduce an image that cannot fit on a page.
            let maximum_size = if settings.actual_size {
                page_maximum
            } else {
                configured_maximum.min(page_maximum)
            };
            // A page that cannot fit the requested minimum takes precedence;
            // otherwise the configured minimum is maintained. Actual Size has no
            // Nesting minimum because its physical dimensions are already explicit.
            let minimum_size = if settings.actual_size {
                0.0
            } else {
                configured_minimum.min(maximum_size)
            };
            let current_long_edge = width_mm.max(height_mm).max(0.001);
            let constrained_long_edge = if settings.actual_size {
                current_long_edge.min(maximum_size)
            } else {
                current_long_edge.clamp(minimum_size, maximum_size)
            };
            let size_scale = constrained_long_edge / current_long_edge;
            width_mm *= size_scale;
            height_mm *= size_scale;

            // Use whichever orientation permits the larger physical fit on the
            // page. The packer still decides orientation independently in each
            // free rectangle, so the final rotation can differ per photo.
            let fit_scale_for = |width: f32, height: f32| {
                (content_width / width.max(0.001))
                    .min(available_image_height / height.max(0.001))
                    .min(1.0)
            };
            let normal_page_fit = fit_scale_for(width_mm, height_mm);
            let rotated_page_fit = fit_scale_for(height_mm, width_mm);
            let page_fit_scale = if settings.auto_rotate_images {
                normal_page_fit.max(rotated_page_fit)
            } else {
                normal_page_fit
            };
            // Preserve sub-millimeter physical sizes in Actual Size mode rather
            // than silently inflating them to a 1 mm cell. Raster conversion later
            // still guarantees at least one destination pixel.
            let minimum_cell_mm = if settings.actual_size { 0.001 } else { 1.0 };
            width_mm = (width_mm * page_fit_scale).max(minimum_cell_mm);
            height_mm = (height_mm * page_fit_scale).max(minimum_cell_mm);

            NestingItem {
                source_index,
                width_mm,
                image_height_mm: height_mm,
                minimum_size_mm: minimum_size * page_fit_scale,
                allow_scale_down: !placement.physical_size_enabled && !settings.actual_size,
            }
        })
        .collect::<Vec<_>>();

    // Larger rectangles are considered first. Ties retain source order, which
    // makes the packing result deterministic between preview and final print.
    base_items.sort_by(|left, right| {
        (right.width_mm * right.image_height_mm)
            .total_cmp(&(left.width_mm * left.image_height_mm))
            .then_with(|| left.source_index.cmp(&right.source_index))
    });

    let natural_pages = pack_nesting_items(
        base_items.clone(),
        content_width,
        content_height,
        caption_height,
        gap,
        settings.auto_rotate_images,
    );
    // A strict physical-size request cannot be shrunk to meet a preferred page
    // count. Preserve its cells and report a page-limit overrun in the UI instead.
    if settings.actual_size {
        return natural_pages;
    }

    let page_limit = settings.nesting_page_limit as usize;
    if page_limit == 0 || natural_pages.len() <= page_limit {
        return natural_pages;
    }

    // If the user sets a page limit, search for the largest common image scale
    // that reaches the requested page count. The configured minimum remains a
    // hard preference; if even minimum-sized images cannot fit, keep all images
    // and report the resulting larger page count instead of silently dropping
    // photos or violating the minimum.
    let minimum_scale = base_items
        .iter()
        .map(|item| item.minimum_size_mm / item.width_mm.max(item.image_height_mm).max(0.001))
        .fold(0.0f32, f32::max)
        .clamp(0.0, 1.0);
    let mut minimum_items = base_items.clone();
    for item in &mut minimum_items {
        item.width_mm *= minimum_scale;
        item.image_height_mm *= minimum_scale;
        item.allow_scale_down = true;
    }
    let mut best_pages = pack_nesting_items(
        minimum_items,
        content_width,
        content_height,
        caption_height,
        gap,
        settings.auto_rotate_images,
    );
    if best_pages.len() > page_limit {
        return best_pages;
    }

    let mut low = minimum_scale;
    let mut high = 1.0f32;
    for _ in 0..12 {
        let scale = (low + high) * 0.5;
        let mut scaled_items = base_items.clone();
        for item in &mut scaled_items {
            item.width_mm *= scale;
            item.image_height_mm *= scale;
            // The common scale is already constrained by the minimum size.
            // Allow local downscaling as well to use irregular free rectangles.
            item.allow_scale_down = true;
        }
        let pages = pack_nesting_items(
            scaled_items,
            content_width,
            content_height,
            caption_height,
            gap,
            settings.auto_rotate_images,
        );
        if pages.len() <= page_limit {
            low = scale;
            best_pages = pages;
        } else {
            high = scale;
        }
    }

    best_pages
}

/// Greedy max-rectangles packing. It prioritizes target-size placements, then
/// chooses the strongest feasible shrink when a photo must use a smaller gap.
pub(super) fn pack_nesting_items(
    mut remaining: Vec<NestingItem>,
    content_width: f32,
    content_height: f32,
    caption_height: f32,
    gap: f32,
    allow_rotation: bool,
) -> Vec<PrintPagePlan> {
    let mut pages = Vec::new();
    let mut packed_count = 0usize;
    while !remaining.is_empty() {
        let page_start = packed_count;
        let mut free_rectangles = vec![NestingFreeRect {
            x_mm: 0.0,
            y_mm: 0.0,
            width_mm: content_width,
            height_mm: content_height,
        }];
        let mut source_indices = Vec::new();
        let mut cells = Vec::new();

        loop {
            let mut selected: Option<(usize, usize, f32, f32, f32, f32, f32, bool)> = None;
            let mut best_shrink: Option<(usize, usize, f32, f32, f32, f32, f32, bool)> = None;

            // Preserve target sizes wherever possible. Only when no remaining
            // photo fits at its target size do we shrink an eligible image.
            for (item_index, item) in remaining.iter().enumerate() {
                let mut best_rect: Option<(usize, f32, f32, f32, f32, f32, bool)> = None;
                let orientation_count = if allow_rotation { 2 } else { 1 };
                for orientation in 0..orientation_count {
                    let rotated = orientation == 1;
                    let (item_width, item_height) = if rotated {
                        (item.image_height_mm, item.width_mm)
                    } else {
                        (item.width_mm, item.image_height_mm)
                    };
                    for (rect_index, free) in free_rectangles.iter().enumerate() {
                        let available_image_height = (free.height_mm - caption_height).max(0.0);
                        if available_image_height <= 0.0 {
                            continue;
                        }
                        let fit_scale = (free.width_mm / item_width.max(0.001))
                            .min(available_image_height / item_height.max(0.001))
                            .min(1.0);
                        if fit_scale < 1.0 - 0.001 && !item.allow_scale_down {
                            continue;
                        }
                        let placed_width = item_width * fit_scale;
                        let placed_image_height = item_height * fit_scale;
                        let placed_long_edge = placed_width.max(placed_image_height);
                        if placed_long_edge + 0.001 < item.minimum_size_mm {
                            continue;
                        }
                        let cell_height = placed_image_height + caption_height;
                        let reserved_width = (placed_width + gap).min(free.width_mm);
                        let reserved_height = (cell_height + gap).min(free.height_mm);
                        let remaining_width = (free.width_mm - reserved_width).max(0.0);
                        let remaining_height = (free.height_mm - reserved_height).max(0.0);
                        let short_side = remaining_width.min(remaining_height);
                        let long_side = remaining_width.max(remaining_height);
                        let replace = best_rect.as_ref().is_none_or(
                            |(_, best_scale, best_short, best_long, _, _, _)| {
                                fit_scale > *best_scale + 0.001
                                    || ((fit_scale - *best_scale).abs() <= 0.001
                                        && (short_side < *best_short
                                            || (short_side == *best_short
                                                && long_side < *best_long)))
                            },
                        );
                        if replace {
                            best_rect = Some((
                                rect_index,
                                fit_scale,
                                short_side,
                                long_side,
                                placed_width,
                                cell_height,
                                rotated,
                            ));
                        }
                    }
                }
                if let Some((
                    rect_index,
                    fit_scale,
                    short_side,
                    long_side,
                    placed_width,
                    cell_height,
                    rotated,
                )) = best_rect
                {
                    let candidate = (
                        item_index,
                        rect_index,
                        fit_scale,
                        short_side,
                        long_side,
                        placed_width,
                        cell_height,
                        rotated,
                    );
                    if fit_scale >= 1.0 - 0.001 {
                        selected = Some(candidate);
                        break;
                    }
                    let replace_shrink = best_shrink.as_ref().is_none_or(
                        |(_, _, best_scale, best_short, best_long, _, _, _)| {
                            fit_scale > *best_scale + 0.001
                                || ((fit_scale - *best_scale).abs() <= 0.001
                                    && (short_side < *best_short
                                        || (short_side == *best_short && long_side < *best_long)))
                        },
                    );
                    if replace_shrink {
                        best_shrink = Some(candidate);
                    }
                }
            }

            let Some((item_index, rect_index, _, _, _, placed_width, cell_height, rotated)) =
                selected.or(best_shrink)
            else {
                break;
            };
            let item = remaining.remove(item_index);
            let free = free_rectangles[rect_index];
            let reserved = NestingFreeRect {
                x_mm: free.x_mm,
                y_mm: free.y_mm,
                width_mm: (placed_width + gap).min(free.width_mm),
                height_mm: (cell_height + gap).min(free.height_mm),
            };
            split_nesting_free_rectangles(&mut free_rectangles, reserved);
            source_indices.push(item.source_index);
            cells.push(PrintLayoutCell {
                x_mm: free.x_mm,
                y_mm: free.y_mm,
                width_mm: placed_width,
                height_mm: cell_height,
                rotate: rotated,
            });
        }

        if source_indices.is_empty() {
            // Never drop an image if a numerical edge case makes the packer
            // reject the already page-constrained first item.
            let item = remaining.remove(0);
            source_indices.push(item.source_index);
            cells.push(PrintLayoutCell {
                x_mm: 0.0,
                y_mm: 0.0,
                width_mm: item.width_mm.min(content_width),
                height_mm: (item.image_height_mm + caption_height).min(content_height),
                rotate: false,
            });
        }

        packed_count += source_indices.len();
        pages.push(PrintPagePlan {
            start: page_start,
            end: packed_count,
            source_indices: Some(source_indices),
            cells: Some(cells),
        });
    }
    pages
}

pub(super) fn split_nesting_free_rectangles(
    free_rectangles: &mut Vec<NestingFreeRect>,
    used: NestingFreeRect,
) {
    let mut split = Vec::new();
    for free in free_rectangles.drain(..) {
        let free_right = free.x_mm + free.width_mm;
        let free_bottom = free.y_mm + free.height_mm;
        let used_right = used.x_mm + used.width_mm;
        let used_bottom = used.y_mm + used.height_mm;
        let intersects = used.x_mm < free_right
            && used_right > free.x_mm
            && used.y_mm < free_bottom
            && used_bottom > free.y_mm;
        if !intersects {
            split.push(free);
            continue;
        }

        if used.x_mm > free.x_mm {
            split.push(NestingFreeRect {
                x_mm: free.x_mm,
                y_mm: free.y_mm,
                width_mm: used.x_mm - free.x_mm,
                height_mm: free.height_mm,
            });
        }
        if used_right < free_right {
            split.push(NestingFreeRect {
                x_mm: used_right,
                y_mm: free.y_mm,
                width_mm: free_right - used_right,
                height_mm: free.height_mm,
            });
        }
        if used.y_mm > free.y_mm {
            split.push(NestingFreeRect {
                x_mm: free.x_mm,
                y_mm: free.y_mm,
                width_mm: free.width_mm,
                height_mm: used.y_mm - free.y_mm,
            });
        }
        if used_bottom < free_bottom {
            split.push(NestingFreeRect {
                x_mm: free.x_mm,
                y_mm: used_bottom,
                width_mm: free.width_mm,
                height_mm: free_bottom - used_bottom,
            });
        }
    }

    split.retain(|rect| rect.width_mm > 0.001 && rect.height_mm > 0.001);
    let mut keep = vec![true; split.len()];
    for left in 0..split.len() {
        if !keep[left] {
            continue;
        }
        for right in 0..split.len() {
            if left == right || !keep[right] {
                continue;
            }
            let a = split[left];
            let b = split[right];
            let a_inside_b = a.x_mm >= b.x_mm - 0.001
                && a.y_mm >= b.y_mm - 0.001
                && a.x_mm + a.width_mm <= b.x_mm + b.width_mm + 0.001
                && a.y_mm + a.height_mm <= b.y_mm + b.height_mm + 0.001;
            if a_inside_b {
                keep[left] = false;
                break;
            }
        }
    }
    *free_rectangles = split
        .into_iter()
        .zip(keep)
        .filter_map(|(rect, keep)| keep.then_some(rect))
        .collect();
}

/// Pack images into variable-width rows. When requested, a stable descending
/// aspect-ratio sort groups similarly shaped photos before dynamic programming
/// selects page boundaries and row compositions. This is a bounded heuristic,
/// not a global bin-packing proof, but avoids many poor consecutive-order fits.
pub(super) fn build_best_fit_page_plans(
    images: &[PrintSourceImage],
    settings: &PrintLayoutSettings,
    landscape: bool,
) -> Vec<PrintPagePlan> {
    let (page_width_mm, page_height_mm) = selected_page_dimensions_mm(settings, landscape);
    let margins = if settings.borderless {
        (0.0, 0.0, 0.0, 0.0)
    } else {
        (
            settings.margin_left_mm.clamp(0.0, 50.0),
            settings.margin_top_mm.clamp(0.0, 50.0),
            settings.margin_right_mm.clamp(0.0, 50.0),
            settings.margin_bottom_mm.clamp(0.0, 50.0),
        )
    };
    let content_width = (page_width_mm - margins.0 - margins.2).max(1.0);
    let content_height = (page_height_mm - margins.1 - margins.3).max(1.0);
    let gap = settings.gap_mm.clamp(0.0, 20.0);
    let caption_lines = (settings.show_filenames as usize)
        + (settings.show_modified_date as usize)
        + (settings.show_file_location as usize)
        + ((!settings.caption.trim().is_empty()) as usize);
    let caption_height = if caption_lines == 0 {
        0.0
    } else {
        (settings.caption_size_pt.clamp(5.0, 48.0) * 1.42 * caption_lines as f32 + 5.0) * 25.4
            / 72.0
    };
    let min_image_height = 8.0 * 25.4 / PREVIEW_DPI;
    let minimum_row_height = BEST_FIT_MIN_CELL_HEIGHT_MM.max(caption_height + min_image_height);
    let max_height_units = (content_height / BEST_FIT_HEIGHT_STEP_MM).floor() as usize;

    let mut image_order = (0..images.len()).collect::<Vec<_>>();
    if settings.best_fit_reorder_images {
        image_order.sort_by(|left, right| {
            let left_image = &images[*left];
            let right_image = &images[*right];
            effective_layout_aspect(right_image)
                .total_cmp(&effective_layout_aspect(left_image))
                .then_with(|| {
                    let left_area = u64::from(left_image.width) * u64::from(left_image.height);
                    let right_area = u64::from(right_image.width) * u64::from(right_image.height);
                    right_area.cmp(&left_area)
                })
                .then_with(|| left.cmp(right))
        });
    }

    let mut pages = Vec::new();
    let mut page_start = 0usize;
    while page_start < image_order.len() {
        let max_items = BEST_FIT_MAX_COLUMNS
            .saturating_mul(BEST_FIT_MAX_ROWS)
            .min(image_order.len() - page_start);
        let mut states: Vec<Vec<Option<BestFitState>>> = (0..=max_items)
            .map(|_| vec![None; max_height_units + 1])
            .collect();
        states[0][0] = Some(BestFitState::default());

        for consumed in 0..max_items {
            for used_units in 0..=max_height_units {
                let Some(state) = states[consumed][used_units].clone() else {
                    continue;
                };
                if state.rows.len() >= BEST_FIT_MAX_ROWS {
                    continue;
                }

                let first_image = &images[image_order[page_start + consumed]];
                let first_aspect = effective_layout_aspect(first_image);
                let max_row_images = if !settings.auto_rotate_images && first_aspect >= 1.2 {
                    1
                } else {
                    BEST_FIT_MAX_COLUMNS.min(max_items - consumed)
                };
                for count in 1..=max_row_images {
                    let rotation_variants = if settings.auto_rotate_images {
                        1usize << count
                    } else {
                        1
                    };
                    for rotation_mask in 0..rotation_variants {
                        let rotations = (0..count)
                            .map(|offset| {
                                settings.auto_rotate_images && (rotation_mask & (1 << offset)) != 0
                            })
                            .collect::<Vec<_>>();
                        let mut aspect_sum = 0.0f32;
                        let mut invalid_wide_row = false;
                        for (offset, rotated) in rotations.iter().copied().enumerate() {
                            let image = &images[image_order[page_start + consumed + offset]];
                            let aspect = if rotated {
                                1.0 / effective_layout_aspect(image).max(0.001)
                            } else {
                                effective_layout_aspect(image)
                            };
                            if count > 1 && aspect >= 1.2 {
                                invalid_wide_row = true;
                                break;
                            }
                            aspect_sum += aspect;
                        }
                        if invalid_wide_row {
                            continue;
                        }

                        let row_gaps = gap * count.saturating_sub(1) as f32;
                        let row_width = (content_width - row_gaps).max(1.0);
                        let image_height = row_width / aspect_sum.max(0.01);
                        let cell_height = image_height + caption_height;
                        if cell_height < minimum_row_height {
                            continue;
                        }
                        if cell_height > content_height {
                            continue;
                        }

                        let vertical_gap = if state.rows.is_empty() { 0.0 } else { gap };
                        let required_units = ((cell_height + vertical_gap)
                            / BEST_FIT_HEIGHT_STEP_MM)
                            .ceil() as usize;
                        let next_units = used_units.saturating_add(required_units);
                        if next_units > max_height_units {
                            continue;
                        }

                        let mut candidate = state.clone();
                        candidate.rows.push(BestFitRow {
                            start_offset: consumed,
                            count,
                            rotations,
                        });
                        let slot = &mut states[consumed + count][next_units];
                        let replace = slot
                            .as_ref()
                            .is_none_or(|existing| candidate.rows.len() < existing.rows.len());
                        if replace {
                            *slot = Some(candidate);
                        }
                    }
                }
            }
        }

        let mut best: Option<(usize, usize, BestFitState)> = None;
        for consumed in 1..=max_items {
            for used_units in 1..=max_height_units {
                let Some(state) = states[consumed][used_units].as_ref() else {
                    continue;
                };
                let replace = best
                    .as_ref()
                    .is_none_or(|(best_used, best_count, best_state)| {
                        used_units > *best_used
                            || (used_units == *best_used && consumed > *best_count)
                            || (used_units == *best_used
                                && consumed == *best_count
                                && state.rows.len() < best_state.rows.len())
                    });
                if replace {
                    best = Some((used_units, consumed, state.clone()));
                }
            }
        }

        let Some((_used_units, consumed, best_state)) = best else {
            let source_index = image_order[page_start];
            let cell = PrintLayoutCell {
                x_mm: 0.0,
                y_mm: 0.0,
                width_mm: content_width,
                height_mm: content_height,
                rotate: false,
            };
            pages.push(PrintPagePlan {
                start: page_start,
                end: page_start + 1,
                source_indices: Some(vec![source_index]),
                cells: Some(vec![cell]),
            });
            page_start += 1;
            continue;
        };

        let base_row_heights = best_state
            .rows
            .iter()
            .map(|row| {
                let row_order = &image_order
                    [page_start + row.start_offset..page_start + row.start_offset + row.count];
                let aspect_sum = row_order
                    .iter()
                    .zip(row.rotations.iter())
                    .map(|(source_index, rotated)| {
                        let aspect = effective_layout_aspect(&images[*source_index]);
                        if *rotated {
                            1.0 / aspect.max(0.001)
                        } else {
                            aspect
                        }
                    })
                    .sum::<f32>()
                    .max(0.01);
                let row_width = (content_width - gap * row.count.saturating_sub(1) as f32).max(1.0);
                row_width / aspect_sum
            })
            .collect::<Vec<_>>();
        let mut cells = Vec::with_capacity(consumed);
        let mut current_y = 0.0f32;
        for (row_index, row) in best_state.rows.iter().enumerate() {
            let row_order = &image_order
                [page_start + row.start_offset..page_start + row.start_offset + row.count];
            let image_height = base_row_heights[row_index];
            let cell_height = image_height + caption_height;
            let mut current_x = 0.0f32;

            for (source_index, rotated) in row_order.iter().zip(row.rotations.iter().copied()) {
                let aspect = {
                    let aspect = effective_layout_aspect(&images[*source_index]);
                    if rotated {
                        1.0 / aspect.max(0.001)
                    } else {
                        aspect
                    }
                };
                let width = image_height * aspect;
                cells.push(PrintLayoutCell {
                    x_mm: current_x,
                    y_mm: current_y,
                    width_mm: width,
                    height_mm: cell_height,
                    rotate: rotated,
                });
                current_x += width + gap;
            }
            current_y += cell_height + gap;
        }

        pages.push(PrintPagePlan {
            start: page_start,
            end: page_start + consumed,
            source_indices: Some(image_order[page_start..page_start + consumed].to_vec()),
            cells: Some(cells),
        });
        page_start += consumed;
    }

    pages
}

pub(super) fn estimated_page_count(image_count: usize, settings: &PrintLayoutSettings) -> usize {
    image_count.div_ceil(settings.photos_per_page())
}

pub(super) fn prepare_print_sources(
    entries: Vec<ImageEntry>,
    edited_image: Option<(PathBuf, Arc<RgbaImage>)>,
) -> Result<PreparedPrintJob, String> {
    let temporary_directory = create_job_directory()?;
    let image_count = entries.len().max(1);
    let per_image_pixel_budget = PREVIEW_SOURCE_CACHE_BUDGET / image_count / 3;
    let max_preview_edge = (per_image_pixel_budget as f64)
        .sqrt()
        .floor()
        .clamp(128.0, f64::from(PREVIEW_SOURCE_MAX_EDGE)) as u32;

    // Decode at most two sources simultaneously. The preview renditions are
    // retained in RAM; full-resolution images are deliberately not persisted.
    let decoded = print_render_pool().install(|| {
        entries
            .into_par_iter()
            .enumerate()
            .map(|(index, entry)| {
                let label = entry_label(&entry);
                let is_edited = edited_image.as_ref().is_some_and(|(edited_path, _)| {
                    matches!(&entry, ImageEntry::File(path) if path == edited_path)
                });
                let (width, height, preview) = if is_edited {
                    let image = edited_image
                        .as_ref()
                        .map(|(_, image)| image.as_ref())
                        .ok_or_else(|| {
                            "the edited image buffer is no longer available.".to_owned()
                        })?;
                    (
                        image.width(),
                        image.height(),
                        make_bounded_preview(image, max_preview_edge),
                    )
                } else if let Some((width, height, preview)) =
                    decode_jpeg_preview_for_print(&entry, max_preview_edge)?
                {
                    (width, height, preview)
                } else {
                    let (rgba, probed_dimensions) = decode_for_print(entry.clone(), index, false)?;
                    // Metadata-only probes retain the sensor dimensions for RAW
                    // files even when the preview pixels come from an embedded JPEG.
                    let (width, height) = probed_dimensions.unwrap_or_else(|| rgba.dimensions());
                    let preview = make_bounded_preview(&rgba, max_preview_edge);
                    (width, height, preview)
                };
                if width == 0 || height == 0 {
                    return Err(format!("{label}: the decoded image has no pixels."));
                }

                Ok(PrintSourceImage {
                    entry,
                    label,
                    width,
                    height,
                    preview: Arc::new(preview),
                    is_edited,
                })
            })
            .collect::<Vec<Result<PrintSourceImage, String>>>()
    });

    let mut source_images = Vec::with_capacity(decoded.len());
    let mut skipped = Vec::new();
    for result in decoded {
        match result {
            Ok(source) => source_images.push(source),
            Err(error) => skipped.push(error),
        }
    }

    let pdf_path = temporary_directory.0.join("print-job.pdf");
    Ok(PreparedPrintJob {
        pdf_path,
        page_count: 0,
        #[cfg(target_os = "windows")]
        page_paths: Vec::new(),
        preview_paths: Vec::new(),
        preview_dpi: PREVIEW_DPI,
        source_images,
        edited_image,
        resized_cache: Arc::new(Mutex::new(PrintResizeCache::default())),
        actual_size: false,
        output_dpi: DEFAULT_OUTPUT_DPI,
        paper_dimensions_mm: PrintPaperSize::default().dimensions_mm(),
        skipped,
        _temporary_directory: temporary_directory,
    })
}

/// Render a screen-quality preview only. No 300-DPI pages and no PDF are made
/// until the user actually chooses Print.
pub(super) fn build_print_layout(
    mut job: PreparedPrintJob,
    settings: PrintLayoutSettings,
    preview_dpi: f32,
) -> Result<PreparedPrintJob, (PreparedPrintJob, String)> {
    match build_print_preview_inner(&mut job, &settings, preview_dpi) {
        Ok(()) => Ok(job),
        Err(error) => Err((job, error)),
    }
}

pub(super) fn build_print_preview_inner(
    job: &mut PreparedPrintJob,
    settings: &PrintLayoutSettings,
    preview_dpi: f32,
) -> Result<(), String> {
    reset_preview_output(job);
    if job.source_images.is_empty() {
        return Err("there are no decoded images to place on the page.".to_owned());
    }

    let landscape = resolve_page_orientation(settings.orientation);
    let page_plans = build_print_page_plans(&job.source_images, settings, landscape);
    let page_count = page_plans.len();
    let rendered_pages = print_render_pool().install(|| {
        page_plans
            .par_iter()
            .enumerate()
            .map(|(page_index, plan)| {
                let source_indices = plan
                    .source_indices
                    .clone()
                    .unwrap_or_else(|| (plan.start..plan.end).collect());
                let images = source_indices
                    .iter()
                    .map(|source_index| &job.source_images[*source_index])
                    .collect::<Vec<_>>();
                let (page_width, page_height) =
                    page_pixel_dimensions_at_dpi(settings, landscape, preview_dpi);
                let (columns, rows) = settings.grid(landscape);
                let page = render_layout_page(
                    &images,
                    &source_indices,
                    settings,
                    page_width,
                    page_height,
                    columns,
                    rows,
                    preview_dpi,
                    PrintRenderMode::Preview,
                    job.edited_image.as_ref(),
                    Some(&job.resized_cache),
                    plan.cells.as_deref(),
                )?;
                let preview_extension = if settings.halftone_enabled {
                    "png"
                } else {
                    "jpg"
                };
                let path = job._temporary_directory.0.join(format!(
                    "preview-page-{:05}.{preview_extension}",
                    page_index + 1
                ));
                if settings.halftone_enabled {
                    save_preview_png(&path, &page)?;
                } else {
                    save_preview_jpeg(&path, &page)?;
                }
                Ok::<PathBuf, String>(path)
            })
            .collect::<Vec<Result<PathBuf, String>>>()
    });

    let mut paths = Vec::with_capacity(rendered_pages.len());
    for result in rendered_pages {
        match result {
            Ok(path) => paths.push(path),
            Err(error) => {
                for path in paths {
                    let _ = fs::remove_file(path);
                }
                return Err(error);
            }
        }
    }
    job.preview_paths = paths;
    job.preview_dpi = preview_dpi;
    job.page_count = page_count;
    job.actual_size = settings.actual_size;
    Ok(())
}

/// Decode full-resolution sources and render the final pages only after the
/// user chooses Print or Save as PDF. Page rendering remains bounded and parallel.
pub(super) fn build_final_print_layout(
    mut job: PreparedPrintJob,
    settings: PrintLayoutSettings,
) -> PrintBuildResult {
    match build_final_print_layout_inner(&mut job, &settings) {
        Ok(()) => Ok(job),
        Err(error) => Err((job, error)),
    }
}

pub(super) fn build_final_print_layout_inner(
    job: &mut PreparedPrintJob,
    settings: &PrintLayoutSettings,
) -> Result<(), String> {
    reset_final_output(job);
    if job.source_images.is_empty() {
        return Err("there are no decoded images to place on the page.".to_owned());
    }

    let landscape = resolve_page_orientation(settings.orientation);
    let page_plans = build_print_page_plans(&job.source_images, settings, landscape);
    let page_count = page_plans.len();
    let rendered_pages = print_render_pool().install(|| {
        page_plans
            .par_iter()
            .enumerate()
            .map(|(page_index, plan)| {
                let source_indices = plan
                    .source_indices
                    .clone()
                    .unwrap_or_else(|| (plan.start..plan.end).collect());
                let images = source_indices
                    .iter()
                    .map(|source_index| &job.source_images[*source_index])
                    .collect::<Vec<_>>();
                let (page_width, page_height) =
                    page_pixel_dimensions_at_dpi(settings, landscape, settings.output_dpi as f32);
                let (columns, rows) = settings.grid(landscape);
                let page = render_layout_page(
                    &images,
                    &source_indices,
                    settings,
                    page_width,
                    page_height,
                    columns,
                    rows,
                    settings.output_dpi as f32,
                    PrintRenderMode::Final,
                    job.edited_image.as_ref(),
                    None,
                    plan.cells.as_deref(),
                )?;
                let output_extension = if settings.halftone_enabled {
                    "png"
                } else {
                    "jpg"
                };
                let path = job._temporary_directory.0.join(format!(
                    "output-page-{:05}.{output_extension}",
                    page_index + 1
                ));
                if settings.halftone_enabled {
                    save_final_png(&path, &page)?;
                } else {
                    save_final_jpeg(&path, &page, settings.jpeg_quality)?;
                }
                Ok::<PathBuf, String>(path)
            })
            .collect::<Vec<Result<PathBuf, String>>>()
    });

    let mut output_page_paths = Vec::with_capacity(rendered_pages.len());
    for result in rendered_pages {
        match result {
            Ok(path) => output_page_paths.push(path),
            Err(error) => {
                for path in output_page_paths {
                    let _ = fs::remove_file(path);
                }
                return Err(error);
            }
        }
    }

    let landscape = resolve_page_orientation(settings.orientation);
    let paper_dimensions_mm = selected_page_dimensions_mm(settings, landscape);
    if let Err(error) = write_multipage_pdf(&output_page_paths, &job.pdf_path, paper_dimensions_mm)
    {
        for path in output_page_paths {
            let _ = fs::remove_file(path);
        }
        return Err(error);
    }

    #[cfg(target_os = "windows")]
    {
        job.page_paths = output_page_paths;
    }
    #[cfg(not(target_os = "windows"))]
    {
        for path in output_page_paths {
            let _ = fs::remove_file(path);
        }
    }

    job.page_count = page_count;
    job.actual_size = settings.actual_size;
    job.output_dpi = settings.output_dpi.clamp(72, 1200);
    job.paper_dimensions_mm =
        selected_page_dimensions_mm(settings, resolve_page_orientation(settings.orientation));
    Ok(())
}
