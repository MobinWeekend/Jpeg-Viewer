use super::settings::print_preferences_path;
use super::*;

#[test]
fn layout_presets_produce_expected_grids() {
    let mut settings = PrintLayoutSettings::default();
    assert_eq!(settings.grid(false), (1, 1));
    assert_eq!(settings.grid(true), (1, 1));

    settings.preset = PrintLayoutPreset::TwoPerPage;
    assert_eq!(settings.grid(false), (1, 2));
    assert_eq!(settings.grid(true), (2, 1));

    settings.preset = PrintLayoutPreset::FourPerPage;
    assert_eq!(settings.grid(false), (2, 2));
    assert_eq!(settings.grid(true), (2, 2));

    settings.preset = PrintLayoutPreset::ContactSheet;
    assert_eq!(settings.grid(false), (4, 5));
    assert_eq!(settings.grid(true), (5, 4));

    settings.preset = PrintLayoutPreset::Custom;
    settings.columns = 8;
    settings.rows = 7;
    assert_eq!(settings.grid(false), (8, 7));
    settings.columns = 0;
    settings.rows = 99;
    assert_eq!(settings.grid(false), (1, 8));
}

#[test]
fn legacy_automatic_orientation_is_normalized_to_portrait_for_every_image_count() {
    let mut settings = PrintLayoutSettings::default();
    settings.orientation = PrintOrientation::Automatic;
    normalize_orientation_for_image_count(&mut settings, 2);
    assert_eq!(settings.orientation, PrintOrientation::Portrait);

    settings.orientation = PrintOrientation::Automatic;
    normalize_orientation_for_image_count(&mut settings, 1);
    assert_eq!(settings.orientation, PrintOrientation::Portrait);
    assert!(!resolve_page_orientation(PrintOrientation::Automatic));
    assert!(!resolve_page_orientation(PrintOrientation::Portrait));
    assert!(resolve_page_orientation(PrintOrientation::Landscape));
}

#[test]
fn page_count_uses_selected_grid_capacity() {
    let mut settings = PrintLayoutSettings::default();
    settings.preset = PrintLayoutPreset::TwoPerPage;
    assert_eq!(estimated_page_count(5, &settings), 3);

    settings.preset = PrintLayoutPreset::ContactSheet;
    assert_eq!(estimated_page_count(41, &settings), 3);

    settings.preset = PrintLayoutPreset::Custom;
    settings.columns = 3;
    settings.rows = 2;
    assert_eq!(estimated_page_count(13, &settings), 3);
}

#[test]
fn selected_paper_dimensions_are_used_for_output_rasters() {
    let mut settings = PrintLayoutSettings::default();
    assert_eq!(
        page_pixel_dimensions_at_dpi(&settings, false, 300.0),
        (2480, 3508)
    );
    assert_eq!(
        page_pixel_dimensions_at_dpi(&settings, true, 300.0),
        (3508, 2480)
    );
    assert_eq!(
        page_pixel_dimensions_at_dpi(&settings, false, 150.0),
        (1240, 1754)
    );

    settings.paper_size.kind = PrintPaperKind::Letter;
    assert_eq!(
        page_pixel_dimensions_at_dpi(&settings, false, 300.0),
        (2550, 3300)
    );

    settings.paper_size = PrintPaperSize {
        kind: PrintPaperKind::Custom,
        custom_width: 8.5,
        custom_height: 11.0,
        unit: CustomPaperUnit::Inches,
    };
    assert_eq!(
        page_pixel_dimensions_at_dpi(&settings, false, 300.0),
        (2550, 3300)
    );
}

#[test]
fn paper_size_is_the_only_implicit_persistent_print_setting() {
    let test_directory = std::env::temp_dir().join(format!(
        "jpeg-viewer-print-prefs-test-{}",
        std::process::id()
    ));
    fs::create_dir_all(&test_directory).expect("test directory should be creatable");
    let settings_path = test_directory.join("settings.ini");
    let preferences_path = print_preferences_path(&settings_path);
    let _ = fs::remove_file(&preferences_path);

    let paper_size = PrintPaperSize {
        kind: PrintPaperKind::Photo5x7,
        ..PrintPaperSize::default()
    };
    save_last_used_paper_size(&settings_path, paper_size)
        .expect("last-used paper size should be saved");
    let preferences = load_print_preferences(&settings_path);
    assert_eq!(preferences.last_paper_size, paper_size);
    assert!(preferences.presets.is_empty());

    let preset = PrintSettingsPreset {
        name: "Custom preset".to_owned(),
        settings: PrintLayoutSettings::default(),
    };
    save_print_presets(&settings_path, vec![preset.clone()])
        .expect("explicit print presets should be saved");
    save_last_used_paper_size(&settings_path, PrintPaperSize::default())
        .expect("the last paper size should be independently updated");
    let preferences = load_print_preferences(&settings_path);
    assert_eq!(preferences.last_paper_size, PrintPaperSize::default());
    assert_eq!(preferences.presets.len(), 1);
    assert_eq!(preferences.presets[0].name, preset.name);

    let _ = fs::remove_dir_all(test_directory);
}

#[test]
fn loaded_print_presets_are_clamped_to_supported_ranges() {
    let mut settings = PrintLayoutSettings::default();
    settings.output_dpi = 10_000;
    settings.jpeg_quality = 0;
    settings.halftone_dot_pitch_dots = 0;
    settings.halftone_contrast = 500;
    settings.brightness = 200;
    settings.contrast = -200;
    settings.margin_left_mm = -10.0;
    settings.caption_size_pt = 100.0;
    settings.paper_size.kind = PrintPaperKind::Custom;
    settings.paper_size.custom_width = 0.1;
    settings.paper_size.custom_height = 5000.0;
    settings.image_placements = vec![PrintImagePlacement {
        scale_percent: 500.0,
        position_x: -10.0,
        position_y: 120.0,
        ..PrintImagePlacement::default()
    }];

    sanitize_print_layout_settings(&mut settings);
    assert_eq!(settings.output_dpi, 1200);
    assert_eq!(settings.jpeg_quality, 1);
    assert_eq!(settings.halftone_dot_pitch_dots, 3);
    assert_eq!(settings.halftone_contrast, 200);
    assert_eq!(settings.brightness, 100);
    assert_eq!(settings.contrast, -100);
    assert_eq!(settings.margin_left_mm, 0.0);
    assert_eq!(settings.caption_size_pt, 48.0);
    assert_eq!(settings.paper_size.custom_width, 25.0);
    assert_eq!(settings.paper_size.custom_height, 1000.0);
    assert_eq!(settings.image_placements[0].scale_percent, 200.0);
    assert_eq!(settings.image_placements[0].position_x, 0.0);
    assert_eq!(settings.image_placements[0].position_y, 100.0);
}

#[test]
fn new_print_settings_default_to_300_dpi_and_three_device_dots_per_screen_cell() {
    let settings = PrintLayoutSettings::default();
    assert_eq!(settings.output_dpi, 300);
    assert_eq!(settings.jpeg_quality, 92);
    assert_eq!(settings.halftone_dot_pitch_dots, 3);
}

#[test]
fn legacy_halftone_millimeter_setting_migrates_to_device_dot_count() {
    let mut settings: PrintLayoutSettings = serde_json::from_str(r#"{"halftone_dot_size_mm":0.7}"#)
        .expect("legacy halftone setting should remain readable");
    sanitize_print_layout_settings(&mut settings);
    assert_eq!(settings.halftone_dot_pitch_dots, 8);
    let encoded = serde_json::to_string(&settings).expect("new setting should serialize");
    assert!(!encoded.contains("halftone_dot_size_mm"));
}

#[test]
fn print_presets_round_trip_without_per_image_placement_state() {
    let mut settings = PrintLayoutSettings::default();
    settings.output_dpi = 600;
    settings.jpeg_quality = 92;
    settings.grayscale = true;
    settings.halftone_enabled = true;
    settings.halftone_dot_pitch_dots = 9;
    settings.halftone_contrast = 125;
    settings.halftone_pattern = PrintHalftonePattern::Diamond;
    settings.adjustment_scope = PrintAdjustmentScope::PerPhoto;
    settings.brightness = 12;
    settings.contrast = -8;
    settings.show_file_location = true;
    let mut preset_settings = settings.clone();
    preset_settings.image_placements = vec![PrintImagePlacement::default()];
    preset_settings.selected_image = 3;
    let preset = PrintSettingsPreset {
        name: "A4 Portrait 1".to_owned(),
        settings: preset_settings,
    };
    let encoded = serde_json::to_vec(&preset).expect("preset should serialize");
    let decoded: PrintSettingsPreset =
        serde_json::from_slice(&encoded).expect("preset should deserialize");
    assert_eq!(decoded.name, "A4 Portrait 1");
    assert_eq!(decoded.settings.output_dpi, 600);
    assert_eq!(decoded.settings.jpeg_quality, 92);
    assert!(decoded.settings.grayscale);
    assert!(decoded.settings.halftone_enabled);
    assert_eq!(decoded.settings.halftone_dot_pitch_dots, 9);
    assert_eq!(decoded.settings.halftone_contrast, 125);
    assert_eq!(
        decoded.settings.halftone_pattern,
        PrintHalftonePattern::Diamond
    );
    assert_eq!(
        decoded.settings.adjustment_scope,
        PrintAdjustmentScope::PerPhoto
    );
    assert_eq!(decoded.settings.brightness, 12);
    assert_eq!(decoded.settings.contrast, -8);
    assert!(decoded.settings.show_file_location);
    assert!(decoded.settings.image_placements.is_empty());
    assert_eq!(decoded.settings.selected_image, 0);
}

fn synthetic_print_source(width: u32, height: u32, index: usize) -> PrintSourceImage {
    PrintSourceImage {
        entry: ImageEntry::File(PathBuf::from(format!("synthetic-{index}.jpg"))),
        label: format!("synthetic-{index}.jpg"),
        width,
        height,
        preview: Arc::new(RgbImage::from_pixel(
            width.min(32),
            height.min(32),
            image::Rgb([30, 60, 90]),
        )),
        is_edited: false,
    }
}

#[test]
fn masonry_columns_pack_every_image_inside_the_page() {
    let images = (0..24)
        .map(|index| {
            if index % 3 == 0 {
                synthetic_print_source(1600, 900, index)
            } else {
                synthetic_print_source(900, 1400, index)
            }
        })
        .collect::<Vec<_>>();
    let mut settings = PrintLayoutSettings::default();
    settings.preset = PrintLayoutPreset::MasonryGrid;
    settings.masonry_axis = PrintMasonryAxis::Columns;
    settings.masonry_count = 3;

    let plans = build_print_page_plans(&images, &settings, false);
    let ordered = plans
        .iter()
        .flat_map(|plan| {
            plan.source_indices
                .as_ref()
                .expect("masonry pages use source indices")
        })
        .copied()
        .collect::<Vec<_>>();
    assert_eq!(ordered, (0..images.len()).collect::<Vec<_>>());
    assert!(
        plans
            .iter()
            .all(|plan| plan.cells.as_ref().unwrap().len() == plan.end - plan.start)
    );
    let first_page_x = plans[0]
        .cells
        .as_ref()
        .unwrap()
        .iter()
        .map(|cell| (cell.x_mm * 100.0).round() as i32)
        .collect::<std::collections::BTreeSet<_>>();
    assert_eq!(
        first_page_x.len(),
        3,
        "fixed-column masonry should use all requested columns"
    );
    for plan in plans {
        for cell in plan.cells.unwrap() {
            assert!(cell.x_mm >= 0.0 && cell.y_mm >= 0.0);
            assert!(cell.x_mm + cell.width_mm <= 190.1);
            assert!(cell.y_mm + cell.height_mm <= 277.1);
        }
    }
}

#[test]
fn masonry_rows_pack_every_image_inside_the_page() {
    let images = (0..24)
        .map(|index| {
            if index % 2 == 0 {
                synthetic_print_source(1800, 900, index)
            } else {
                synthetic_print_source(800, 1300, index)
            }
        })
        .collect::<Vec<_>>();
    let mut settings = PrintLayoutSettings::default();
    settings.preset = PrintLayoutPreset::MasonryGrid;
    settings.masonry_axis = PrintMasonryAxis::Rows;
    settings.masonry_count = 2;

    let plans = build_print_page_plans(&images, &settings, false);
    let ordered = plans
        .iter()
        .flat_map(|plan| {
            plan.source_indices
                .as_ref()
                .expect("masonry pages use source indices")
        })
        .copied()
        .collect::<Vec<_>>();
    assert_eq!(ordered, (0..images.len()).collect::<Vec<_>>());
    for plan in plans {
        for cell in plan.cells.unwrap() {
            assert!(cell.x_mm >= 0.0 && cell.y_mm >= 0.0);
            assert!(cell.x_mm + cell.width_mm <= 190.1);
            assert!(cell.y_mm + cell.height_mm <= 277.1);
        }
    }
}

#[test]
fn masonry_fixed_rows_uses_the_requested_number_of_rows() {
    let images = (0..12)
        .map(|index| synthetic_print_source(800, 1300, index))
        .collect::<Vec<_>>();
    let mut settings = PrintLayoutSettings::default();
    settings.preset = PrintLayoutPreset::MasonryGrid;
    settings.masonry_axis = PrintMasonryAxis::Rows;
    settings.masonry_count = 2;

    let plans = build_print_page_plans(&images, &settings, false);
    let first_page_y = plans[0]
        .cells
        .as_ref()
        .unwrap()
        .iter()
        .map(|cell| (cell.y_mm * 100.0).round() as i32)
        .collect::<std::collections::BTreeSet<_>>();
    assert_eq!(
        first_page_y.len(),
        2,
        "fixed-row masonry should use both requested rows"
    );
}

#[test]
fn nesting_packs_every_photo_inside_page_bounds_without_cell_overlap() {
    let images = (0..18)
        .map(|index| match index % 4 {
            0 => synthetic_print_source(2400, 1600, index),
            1 => synthetic_print_source(900, 1600, index),
            2 => synthetic_print_source(1800, 900, index),
            _ => synthetic_print_source(1200, 1200, index),
        })
        .collect::<Vec<_>>();
    let mut settings = PrintLayoutSettings::default();
    settings.preset = PrintLayoutPreset::Nesting;
    settings.nesting_min_size_mm = 25.0;
    settings.nesting_max_size_mm = 72.0;
    settings.gap_mm = 4.0;

    let plans = build_print_page_plans(&images, &settings, false);
    let mut ordered = plans
        .iter()
        .flat_map(|plan| {
            plan.source_indices
                .as_ref()
                .expect("Nesting pages include original source indices")
                .iter()
                .copied()
        })
        .collect::<Vec<_>>();
    ordered.sort_unstable();
    assert_eq!(ordered, (0..images.len()).collect::<Vec<_>>());

    for plan in plans {
        let source_indices = plan
            .source_indices
            .expect("Nesting pages map each cell to a source");
        let cells = plan.cells.expect("Nesting pages contain packed cells");
        assert_eq!(source_indices.len(), cells.len());
        for cell in &cells {
            assert!(cell.x_mm >= 0.0 && cell.y_mm >= 0.0);
            assert!(cell.x_mm + cell.width_mm <= 190.1);
            assert!(cell.y_mm + cell.height_mm <= 277.1);
            assert!(cell.width_mm.max(cell.height_mm) <= 72.1);
            assert!(cell.width_mm.max(cell.height_mm) >= 24.9);
        }
        for left in 0..cells.len() {
            for right in left + 1..cells.len() {
                let a = cells[left];
                let b = cells[right];
                let overlap_x = (a.x_mm + a.width_mm).min(b.x_mm + b.width_mm) - a.x_mm.max(b.x_mm);
                let overlap_y =
                    (a.y_mm + a.height_mm).min(b.y_mm + b.height_mm) - a.y_mm.max(b.y_mm);
                assert!(
                    overlap_x <= 0.01 || overlap_y <= 0.01,
                    "Nesting cells must not overlap"
                );
            }
        }
    }
}

#[test]
fn nesting_global_actual_size_overrides_per_photo_physical_size_and_scale() {
    let images = vec![synthetic_print_source(600, 300, 0)];
    let mut settings = PrintLayoutSettings::default();
    settings.preset = PrintLayoutPreset::Nesting;
    settings.actual_size = true;
    settings.nesting_min_size_mm = 1.0;
    settings.nesting_max_size_mm = 1000.0;
    settings.image_placements = vec![PrintImagePlacement {
        physical_size_enabled: true,
        physical_width_mm: 100.0,
        physical_height_mm: 200.0,
        scale_percent: 150.0,
        ..PrintImagePlacement::default()
    }];

    let plans = build_print_page_plans(&images, &settings, false);
    let cell = plans[0].cells.as_ref().unwrap()[0];
    assert!((cell.width_mm - 50.8).abs() < 0.1);
    assert!((cell.height_mm - 25.4).abs() < 0.1);
}

#[test]
fn source_pixel_dimensions_convert_to_exact_physical_size_at_output_dpi() {
    let (width, height) = source_pixel_dimensions_mm(300, 150, 300.0);
    assert!((width - 25.4).abs() < 0.001);
    assert!((height - 12.7).abs() < 0.001);

    let (width, height) = source_pixel_dimensions_mm(1800, 900, 300.0);
    assert!((width - 152.4).abs() < 0.001);
    assert!((height - 76.2).abs() < 0.001);

    let (width, height) = source_pixel_dimensions_mm(300, 150, 150.0);
    assert!((width - 50.8).abs() < 0.001);
    assert!((height - 25.4).abs() < 0.001);
}

#[test]
fn nesting_actual_size_expands_the_photo_cell_beyond_the_configured_maximum() {
    let images = vec![synthetic_print_source(1800, 900, 0)];
    let mut settings = PrintLayoutSettings::default();
    settings.preset = PrintLayoutPreset::Nesting;
    settings.output_dpi = 300;
    settings.nesting_min_size_mm = 30.0;
    settings.nesting_max_size_mm = 100.0;

    let fitted_plans = build_print_page_plans(&images, &settings, false);
    let fitted_cell = fitted_plans[0].cells.as_ref().unwrap()[0];
    assert!((fitted_cell.width_mm - 100.0).abs() < 0.1);
    assert!((fitted_cell.height_mm - 50.0).abs() < 0.1);

    settings.actual_size = true;
    let actual_plans = build_print_page_plans(&images, &settings, false);
    let actual_cell = actual_plans[0].cells.as_ref().unwrap()[0];
    assert!((actual_cell.width_mm - 152.4).abs() < 0.1);
    assert!((actual_cell.height_mm - 76.2).abs() < 0.1);
    assert!(actual_cell.width_mm > fitted_cell.width_mm);
    assert!(actual_cell.height_mm > fitted_cell.height_mm);
}

#[test]
fn nesting_global_actual_size_controls_cell_dimensions_without_min_max_clamping() {
    let mut settings = PrintLayoutSettings::default();
    settings.preset = PrintLayoutPreset::Nesting;
    settings.actual_size = true;
    settings.output_dpi = 300;
    // Deliberately keep the default 30–100 mm limits. Strict Actual Size must
    // use source dimensions even when they fall outside those Nesting limits.

    let small_images = vec![synthetic_print_source(300, 150, 0)];
    let small_plans = build_print_page_plans(&small_images, &settings, false);
    let small_cell = small_plans[0].cells.as_ref().unwrap()[0];
    assert!((small_cell.width_mm - 25.4).abs() < 0.1);
    assert!((small_cell.height_mm - 12.7).abs() < 0.1);

    let large_images = vec![synthetic_print_source(1500, 750, 0)];
    let large_plans = build_print_page_plans(&large_images, &settings, false);
    let large_cell = large_plans[0].cells.as_ref().unwrap()[0];
    assert!((large_cell.width_mm - 127.0).abs() < 0.1);
    assert!((large_cell.height_mm - 63.5).abs() < 0.1);
}

#[test]
fn nesting_actual_size_renders_into_its_source_pixel_physical_cell() {
    let mut image = synthetic_print_source(300, 150, 0);
    image.preview = Arc::new(RgbImage::from_pixel(30, 15, image::Rgb([240, 20, 20])));
    let mut settings = PrintLayoutSettings::default();
    settings.preset = PrintLayoutPreset::Nesting;
    settings.actual_size = true;
    settings.output_dpi = 300;

    let plans = build_print_page_plans(std::slice::from_ref(&image), &settings, false);
    let plan = &plans[0];
    let cells = plan
        .cells
        .as_deref()
        .expect("Nesting must provide variable cells");
    let (page_width, page_height) = page_pixel_dimensions_at_dpi(&settings, false, 100.0);
    let page = render_layout_page(
        &[&image],
        &[0],
        &settings,
        page_width,
        page_height,
        1,
        1,
        100.0,
        PrintRenderMode::Preview,
        None,
        None,
        Some(cells),
    )
    .expect("the source-sized Nesting cell should render");

    // 300x150 source pixels at 300 PPI occupy 25.4x12.7 mm, or
    // exactly 100x50 pixels in this 100-DPI preview.
    let red_pixels = page
        .pixels()
        .filter(|pixel| **pixel == image::Rgb([240, 20, 20]))
        .count();
    assert_eq!(red_pixels, 100 * 50);
}

#[test]
fn nesting_actual_size_render_uses_the_expanded_source_pixel_cell() {
    let mut image = synthetic_print_source(1800, 900, 0);
    image.preview = Arc::new(RgbImage::from_pixel(180, 90, image::Rgb([240, 20, 20])));
    let mut settings = PrintLayoutSettings::default();
    settings.preset = PrintLayoutPreset::Nesting;
    settings.output_dpi = 300;
    settings.actual_size = true;

    let plans = build_print_page_plans(std::slice::from_ref(&image), &settings, false);
    let cells = plans[0]
        .cells
        .as_deref()
        .expect("Nesting must provide variable cells");
    let cell = cells[0];
    assert!((cell.width_mm - 152.4).abs() < 0.1);
    assert!((cell.height_mm - 76.2).abs() < 0.1);

    let (page_width, page_height) = page_pixel_dimensions_at_dpi(&settings, false, 100.0);
    let page = render_layout_page(
        &[&image],
        &[0],
        &settings,
        page_width,
        page_height,
        1,
        1,
        100.0,
        PrintRenderMode::Preview,
        None,
        None,
        Some(cells),
    )
    .expect("the expanded Actual Size cell should render");

    let red_pixels = page
        .pixels()
        .filter(|pixel| **pixel == image::Rgb([240, 20, 20]))
        .count();
    assert_eq!(red_pixels, 600 * 300);
}

#[test]
fn nesting_actual_size_does_not_shrink_to_satisfy_page_limit() {
    let images = (0..8)
        .map(|index| synthetic_print_source(6000, 4500, index))
        .collect::<Vec<_>>();
    let mut settings = PrintLayoutSettings::default();
    settings.preset = PrintLayoutPreset::Nesting;
    settings.actual_size = true;
    settings.nesting_page_limit = 1;
    let plans = build_print_page_plans(&images, &settings, false);

    assert!(plans.len() > settings.nesting_page_limit as usize);
    let planned_sources = plans
        .iter()
        .flat_map(|plan| plan.source_indices.as_ref().unwrap().iter().copied())
        .collect::<std::collections::HashSet<_>>();
    assert_eq!(planned_sources.len(), images.len());
}

#[test]
fn nesting_actual_size_ignores_old_scaling_and_fill_crop_settings() {
    let source = RgbImage::from_pixel(10, 10, image::Rgb([240, 20, 20]));
    // At 100 output DPI, a 10x10 source occupies 2.54x2.54 mm. This
    // 10x10 preview-pixel cell represents that exact physical cell at 100 DPI.
    let mut cell = RgbImage::from_pixel(10, 10, image::Rgb([255, 255, 255]));
    let mut settings = PrintLayoutSettings::default();
    settings.preset = PrintLayoutPreset::Nesting;
    settings.output_dpi = 100;
    settings.actual_size = true;
    settings.fill_cells_crop = true;
    settings.allow_scaling_to_fit = true;
    let placement = PrintImagePlacement {
        scale_percent: 150.0,
        ..PrintImagePlacement::default()
    };

    draw_source_in_cell(
        &mut cell,
        &source,
        (10, 10),
        &settings,
        placement,
        100.0,
        0,
        false,
        None,
    )
    .expect("Actual Size should retain source-pixel dimensions in Nesting");

    let colored_pixels = cell
        .pixels()
        .filter(|pixel| **pixel == image::Rgb([240, 20, 20]))
        .count();
    assert_eq!(colored_pixels, 100);
}

#[test]
fn global_actual_size_cannot_hide_unapplied_per_photo_size_changes() {
    let mut settings = PrintLayoutSettings::default();
    settings.actual_size_draft = true;
    settings.image_placements = vec![PrintImagePlacement {
        draft_physical_size_enabled: true,
        draft_physical_width_mm: 85.0,
        draft_physical_height_mm: 55.0,
        draft_physical_size_initialized: true,
        ..PrintImagePlacement::default()
    }];

    assert!(!can_apply_actual_size_draft(&settings));

    settings.image_placements[0].normalize_draft_for_preview_comparison();
    assert!(can_apply_actual_size_draft(&settings));

    settings.actual_size = true;
    settings.actual_size_draft = false;
    settings.image_placements[0].draft_physical_width_mm = 90.0;
    assert!(can_apply_actual_size_draft(&settings));
}

#[test]
fn nesting_respects_per_photo_size_then_clamps_to_minimum_and_maximum() {
    let images = vec![
        synthetic_print_source(1800, 1200, 0),
        synthetic_print_source(1000, 2000, 1),
        synthetic_print_source(4000, 1000, 2),
    ];
    let mut settings = PrintLayoutSettings::default();
    settings.preset = PrintLayoutPreset::Nesting;
    settings.nesting_min_size_mm = 40.0;
    settings.nesting_max_size_mm = 80.0;
    settings.image_placements = vec![
        PrintImagePlacement {
            physical_size_enabled: true,
            physical_width_mm: 90.0,
            physical_height_mm: 60.0,
            ..PrintImagePlacement::default()
        },
        PrintImagePlacement {
            physical_size_enabled: true,
            physical_width_mm: 10.0,
            physical_height_mm: 20.0,
            ..PrintImagePlacement::default()
        },
        PrintImagePlacement {
            physical_size_enabled: true,
            physical_width_mm: 500.0,
            physical_height_mm: 125.0,
            ..PrintImagePlacement::default()
        },
    ];

    let plans = build_print_page_plans(&images, &settings, false);
    let mut placed = HashMap::new();
    for plan in plans {
        for (source_index, cell) in plan
            .source_indices
            .unwrap()
            .into_iter()
            .zip(plan.cells.unwrap())
        {
            placed.insert(source_index, cell);
        }
    }
    let first = placed.get(&0).expect("first photo should be packed");
    assert!((first.width_mm - 80.0).abs() < 0.01);
    assert!((first.height_mm - 80.0 * 2.0 / 3.0).abs() < 0.01);

    let second = placed.get(&1).expect("second photo should be packed");
    assert!((second.height_mm - 40.0).abs() < 0.01);
    assert!((second.width_mm - 20.0).abs() < 0.01);

    let third = placed.get(&2).expect("third photo should be packed");
    assert!((third.width_mm - 80.0).abs() < 0.01);
    assert!((third.height_mm - 20.0).abs() < 0.01);
}

#[test]
fn nesting_does_not_shrink_explicit_per_photo_sizes_to_fill_leftover_space() {
    let images = vec![
        synthetic_print_source(1000, 1000, 0),
        synthetic_print_source(1000, 1000, 1),
    ];
    let mut settings = PrintLayoutSettings::default();
    settings.preset = PrintLayoutPreset::Nesting;
    settings.nesting_min_size_mm = 50.0;
    settings.nesting_max_size_mm = 150.0;
    settings.gap_mm = 0.0;
    settings.image_placements = vec![
        PrintImagePlacement {
            physical_size_enabled: true,
            physical_width_mm: 150.0,
            physical_height_mm: 150.0,
            ..PrintImagePlacement::default()
        };
        2
    ];

    let plans = build_print_page_plans(&images, &settings, false);
    assert_eq!(plans.len(), 2);
    for plan in plans {
        let cell = plan.cells.as_ref().unwrap()[0];
        assert!((cell.width_mm - 150.0).abs() < 0.1);
        assert!((cell.height_mm - 150.0).abs() < 0.1);
    }
}

#[test]
fn nesting_shrinks_automatic_photos_toward_minimum_to_use_leftover_space() {
    let images = vec![
        synthetic_print_source(1000, 1000, 0),
        synthetic_print_source(1000, 1000, 1),
    ];
    let mut settings = PrintLayoutSettings::default();
    settings.preset = PrintLayoutPreset::Nesting;
    settings.nesting_min_size_mm = 50.0;
    settings.nesting_max_size_mm = 150.0;
    settings.gap_mm = 0.0;

    let plans = build_print_page_plans(&images, &settings, false);
    assert_eq!(
        plans.len(),
        1,
        "the second photo should shrink into the first page's remaining area"
    );
    let cells = plans[0].cells.as_ref().unwrap();
    assert_eq!(cells.len(), 2);
    assert!((cells[0].width_mm - 150.0).abs() < 0.1);
    assert!(cells[1].width_mm >= 50.0);
    assert!(cells[1].width_mm < 150.0);
}

#[test]
fn nesting_maximum_is_capped_by_the_printable_page_area() {
    let images = vec![synthetic_print_source(4000, 1000, 0)];
    let mut settings = PrintLayoutSettings::default();
    settings.preset = PrintLayoutPreset::Nesting;
    settings.nesting_min_size_mm = 300.0;
    settings.nesting_max_size_mm = 1000.0;

    let plans = build_print_page_plans(&images, &settings, false);
    let cell = plans[0].cells.as_ref().unwrap()[0];
    assert!((cell.width_mm - 190.0).abs() < 0.1);
    assert!(cell.width_mm.max(cell.height_mm) < settings.nesting_max_size_mm);
    assert!(cell.x_mm + cell.width_mm <= 190.1);
    assert!(cell.y_mm + cell.height_mm <= 277.1);
}

#[test]
fn best_fit_fill_crop_preserves_page_margins_and_photo_gaps() {
    let images = vec![
        synthetic_print_source(1600, 900, 0),
        synthetic_print_source(1600, 900, 1),
    ];
    let mut settings = PrintLayoutSettings::default();
    settings.preset = PrintLayoutPreset::BestFit;
    settings.fill_cells_crop = true;
    settings.margin_left_mm = 20.0;
    settings.margin_right_mm = 15.0;
    settings.margin_top_mm = 12.0;
    settings.margin_bottom_mm = 18.0;
    settings.gap_mm = 7.0;

    let plans = build_print_page_plans(&images, &settings, false);
    let (page_width, page_height) = selected_page_dimensions_mm(&settings, false);
    let cells = plans[0]
        .cells
        .as_ref()
        .expect("Best Fit should generate cells");
    assert_eq!(cells.len(), 2);

    let printable_width = page_width - settings.margin_left_mm - settings.margin_right_mm;
    let printable_height = page_height - settings.margin_top_mm - settings.margin_bottom_mm;
    assert!(cells.iter().all(|cell| {
        cell.x_mm >= -0.01
            && cell.y_mm >= -0.01
            && cell.x_mm + cell.width_mm <= printable_width + 0.1
            && cell.y_mm + cell.height_mm <= printable_height + 0.1
    }));
    let vertical_gap = cells[1].y_mm - (cells[0].y_mm + cells[0].height_mm);
    assert!((vertical_gap - settings.gap_mm).abs() < 0.1);

    // The raster renderer applies the configured margin outside the
    // planner's printable-area-relative cell coordinates.
    let source_refs = images.iter().collect::<Vec<_>>();
    let source_indices = vec![0, 1];
    let page_width_px = mm_to_pixels_at_dpi(page_width, 100.0);
    let page_height_px = mm_to_pixels_at_dpi(page_height, 100.0);
    let rendered = render_layout_page(
        &source_refs,
        &source_indices,
        &settings,
        page_width_px,
        page_height_px,
        1,
        1,
        100.0,
        PrintRenderMode::Preview,
        None,
        None,
        Some(cells),
    )
    .expect("crop rendering should retain the page margins");
    let left_margin_px = mm_to_pixels_at_dpi(settings.margin_left_mm, 100.0);
    let top_margin_px = mm_to_pixels_at_dpi(settings.margin_top_mm, 100.0);
    assert_eq!(*rendered.get_pixel(10, 10), image::Rgb([255, 255, 255]));
    assert_ne!(
        *rendered.get_pixel(left_margin_px + 10, top_margin_px + 10),
        image::Rgb([255, 255, 255]),
    );
}

#[test]
fn masonry_auto_rotation_is_planned_for_columns_and_rows() {
    let wide = vec![synthetic_print_source(1800, 900, 0)];
    let mut settings = PrintLayoutSettings::default();
    settings.preset = PrintLayoutPreset::MasonryGrid;
    settings.auto_rotate_images = true;
    settings.masonry_axis = PrintMasonryAxis::Columns;
    settings.masonry_count = 3;

    let column_plan = build_print_page_plans(&wide, &settings, false);
    assert!(column_plan[0].cells.as_ref().unwrap()[0].rotate);

    let tall = vec![synthetic_print_source(180, 1800, 1)];
    settings.masonry_axis = PrintMasonryAxis::Rows;
    settings.masonry_count = 2;
    let row_plan = build_print_page_plans(&tall, &settings, false);
    assert!(row_plan[0].cells.as_ref().unwrap()[0].rotate);

    settings.auto_rotate_images = false;
    let unrotated_plan = build_print_page_plans(&tall, &settings, false);
    assert!(!unrotated_plan[0].cells.as_ref().unwrap()[0].rotate);
}

#[test]
fn dimension_unit_is_saved_for_standard_paper_sizes() {
    let mut settings = PrintLayoutSettings::default();
    assert_eq!(settings.paper_size.kind, PrintPaperKind::A4);
    set_print_dimension_unit(&mut settings, PrintDimensionUnit::Inches);
    assert_eq!(settings.paper_size.unit, CustomPaperUnit::Inches);
    assert_eq!(settings.paper_size.dimensions_mm(), (210.0, 297.0));
    assert_eq!(
        PrintPaperKind::A4.label(PrintDimensionUnit::Inches),
        "A4 (8.27 × 11.69 in)"
    );
}

#[test]
fn switching_units_on_standard_paper_preserves_saved_custom_dimensions() {
    let mut settings = PrintLayoutSettings::default();
    settings.paper_size.custom_width = 180.0;
    settings.paper_size.custom_height = 260.0;

    set_print_dimension_unit(&mut settings, PrintDimensionUnit::Inches);
    assert!((settings.paper_size.custom_width - 180.0 / 25.4).abs() < 0.001);
    assert!((settings.paper_size.custom_height - 260.0 / 25.4).abs() < 0.001);

    set_print_dimension_unit(&mut settings, PrintDimensionUnit::Millimeters);
    assert!((settings.paper_size.custom_width - 180.0).abs() < 0.001);
    assert!((settings.paper_size.custom_height - 260.0).abs() < 0.001);
}

#[test]
fn switching_dimension_units_preserves_canonical_physical_sizes() {
    let mut settings = PrintLayoutSettings::default();
    settings.paper_size.kind = PrintPaperKind::Custom;
    settings.paper_size.custom_width = 210.0;
    settings.paper_size.custom_height = 297.0;
    settings.image_placements = vec![PrintImagePlacement {
        physical_width_mm: 100.0,
        physical_height_mm: 50.0,
        ..PrintImagePlacement::default()
    }];

    set_print_dimension_unit(&mut settings, PrintDimensionUnit::Inches);
    assert!((settings.paper_size.custom_width - 210.0 / 25.4).abs() < 0.001);
    assert!((settings.paper_size.custom_height - 297.0 / 25.4).abs() < 0.001);
    assert_eq!(settings.paper_size.unit, CustomPaperUnit::Inches);
    assert_eq!(
        settings.image_placements[0].physical_size_unit,
        PrintDimensionUnit::Inches
    );
    assert_eq!(settings.image_placements[0].physical_width_mm, 100.0);

    set_print_dimension_unit(&mut settings, PrintDimensionUnit::Millimeters);
    assert!((settings.paper_size.custom_width - 210.0).abs() < 0.001);
    assert!((settings.paper_size.custom_height - 297.0).abs() < 0.001);
    assert_eq!(settings.paper_size.unit, CustomPaperUnit::Millimeters);
}

#[test]
fn old_best_fit_scaling_fields_are_accepted_when_loading_settings() {
    let settings: PrintLayoutSettings = serde_json::from_str(
        r#"{"best_fit_allow_scaling":true,"best_fit_scale_adjustment_percent":12.5}"#,
    )
    .expect("settings written by previous versions should still load");
    assert!(settings.allow_scaling_to_fit);
    assert_eq!(settings.fit_scale_adjustment_percent, 12.5);
}

#[test]
fn best_fit_stacks_wide_images_as_full_width_rows_on_portrait_pages() {
    let images = (0..5)
        .map(|index| synthetic_print_source(1600, 900, index))
        .collect::<Vec<_>>();
    let mut settings = PrintLayoutSettings::default();
    settings.preset = PrintLayoutPreset::BestFit;
    settings.orientation = PrintOrientation::Portrait;

    let plans = build_print_page_plans(&images, &settings, false);
    assert_eq!(plans.len(), 3);
    assert_eq!(plans[0].end - plans[0].start, 2);
    let first_cells = plans[0]
        .cells
        .as_ref()
        .expect("BestFit should use custom cells");
    assert_eq!(first_cells.len(), 2);
    assert_eq!(plans[0].source_indices.as_ref().map(Vec::len), Some(2));
    assert!((first_cells[0].x_mm - first_cells[1].x_mm).abs() < 0.01);
    assert!(first_cells[1].y_mm > first_cells[0].y_mm);
    assert!(first_cells[0].width_mm > 180.0);
}

#[test]
fn best_fit_page_plans_include_every_image_without_exceeding_page_bounds() {
    let images = (0..17)
        .map(|index| synthetic_print_source(900, 1400, index))
        .collect::<Vec<_>>();
    let mut settings = PrintLayoutSettings::default();
    settings.preset = PrintLayoutPreset::BestFit;
    settings.orientation = PrintOrientation::Portrait;

    let plans = build_print_page_plans(&images, &settings, false);
    assert_eq!(plans.first().map(|plan| plan.start), Some(0));
    assert_eq!(plans.last().map(|plan| plan.end), Some(images.len()));
    for pair in plans.windows(2) {
        assert_eq!(pair[0].end, pair[1].start);
    }
    for plan in plans {
        let cells = plan.cells.expect("BestFit should include page cells");
        assert_eq!(cells.len(), plan.end - plan.start);
        assert_eq!(
            plan.source_indices.as_ref().map(Vec::len),
            Some(plan.end - plan.start)
        );
        for cell in cells {
            assert!(cell.x_mm >= 0.0 && cell.y_mm >= 0.0);
            assert!(cell.x_mm + cell.width_mm <= 190.1);
            assert!(cell.y_mm + cell.height_mm <= 277.1);
        }
    }
}

#[test]
fn auto_rotation_only_rotates_when_it_improves_fit() {
    assert!(should_rotate_to_fit((1600, 900), (500, 700), false));
    assert!(!should_rotate_to_fit((900, 1600), (500, 700), false));
    assert!(!should_rotate_to_fit((1000, 1000), (500, 700), false));
    assert!(!should_rotate_to_fit((400, 300), (2_480, 3_508), false));
    assert!(should_rotate_to_fit((1600, 900), (500, 700), true));
    assert!(!should_rotate_to_fit((900, 1600), (500, 700), true));
}

#[test]
fn preview_and_final_image_fit_scales_match_at_their_respective_dpi() {
    let small_preview = calculate_image_draw_scale(
        (400, 300),
        (400, 300),
        (198, 281),
        PREVIEW_DPI,
        DEFAULT_OUTPUT_DPI as f32,
        false,
        100.0,
        false,
        false,
        0.0,
    );
    let small_final = calculate_image_draw_scale(
        (400, 300),
        (400, 300),
        (2_475, 3_512),
        DEFAULT_OUTPUT_DPI as f32,
        DEFAULT_OUTPUT_DPI as f32,
        false,
        100.0,
        false,
        false,
        0.0,
    );
    assert!((400.0 * small_preview * 12.5 - 400.0 * small_final).abs() < 0.1);
    assert!((300.0 * small_preview * 12.5 - 300.0 * small_final).abs() < 0.1);

    let large_preview = calculate_image_draw_scale(
        (4_000, 3_000),
        (640, 480),
        (198, 281),
        PREVIEW_DPI,
        DEFAULT_OUTPUT_DPI as f32,
        false,
        100.0,
        false,
        false,
        0.0,
    );
    let large_final = calculate_image_draw_scale(
        (4_000, 3_000),
        (4_000, 3_000),
        (2_475, 3_512),
        DEFAULT_OUTPUT_DPI as f32,
        DEFAULT_OUTPUT_DPI as f32,
        false,
        100.0,
        false,
        false,
        0.0,
    );
    assert!((640.0 * large_preview * 12.5 - 4_000.0 * large_final).abs() < 0.1);
    assert!((480.0 * large_preview * 12.5 - 3_000.0 * large_final).abs() < 0.1);
}

#[test]
fn allow_scaling_can_enlarge_small_images_and_adjust_scale_in_both_directions() {
    let fit_without_upscale = calculate_image_draw_scale(
        (400, 300),
        (400, 300),
        (800, 600),
        DEFAULT_OUTPUT_DPI as f32,
        DEFAULT_OUTPUT_DPI as f32,
        false,
        100.0,
        false,
        false,
        0.0,
    );
    let fit_with_upscale = calculate_image_draw_scale(
        (400, 300),
        (400, 300),
        (800, 600),
        DEFAULT_OUTPUT_DPI as f32,
        DEFAULT_OUTPUT_DPI as f32,
        false,
        100.0,
        true,
        false,
        0.0,
    );
    let smaller = calculate_image_draw_scale(
        (400, 300),
        (400, 300),
        (800, 600),
        DEFAULT_OUTPUT_DPI as f32,
        DEFAULT_OUTPUT_DPI as f32,
        false,
        100.0,
        true,
        false,
        -20.0,
    );
    let larger = calculate_image_draw_scale(
        (400, 300),
        (400, 300),
        (800, 600),
        DEFAULT_OUTPUT_DPI as f32,
        DEFAULT_OUTPUT_DPI as f32,
        false,
        100.0,
        true,
        false,
        20.0,
    );
    assert!((fit_without_upscale - 1.0).abs() < 0.001);
    assert!((fit_with_upscale - 2.0).abs() < 0.001);
    assert!(smaller < fit_with_upscale);
    assert!(larger > fit_with_upscale);
}

#[test]
fn allow_scaling_to_fit_applies_to_every_page_layout() {
    let source = RgbImage::from_pixel(10, 10, image::Rgb([240, 20, 20]));
    let presets = [
        PrintLayoutPreset::OnePerPage,
        PrintLayoutPreset::TwoPerPage,
        PrintLayoutPreset::FourPerPage,
        PrintLayoutPreset::ContactSheet,
        PrintLayoutPreset::Custom,
        PrintLayoutPreset::BestFit,
        PrintLayoutPreset::MasonryGrid,
        PrintLayoutPreset::Nesting,
    ];

    for preset in presets {
        let mut settings = PrintLayoutSettings::default();
        settings.preset = preset;
        settings.allow_scaling_to_fit = true;
        let mut fitted = RgbImage::from_pixel(100, 80, image::Rgb([255, 255, 255]));
        draw_source_in_cell(
            &mut fitted,
            &source,
            (10, 10),
            &settings,
            PrintImagePlacement::default(),
            DEFAULT_OUTPUT_DPI as f32,
            0,
            false,
            None,
        )
        .expect("upscaling should work for every page layout");
        assert_eq!(
            *fitted.get_pixel(15, 10),
            image::Rgb([240, 20, 20]),
            "preset: {preset:?}"
        );

        settings.allow_scaling_to_fit = false;
        let mut native_size = RgbImage::from_pixel(100, 80, image::Rgb([255, 255, 255]));
        draw_source_in_cell(
            &mut native_size,
            &source,
            (10, 10),
            &settings,
            PrintImagePlacement::default(),
            DEFAULT_OUTPUT_DPI as f32,
            0,
            false,
            None,
        )
        .expect("disabled upscaling should retain native image size");
        assert_eq!(
            *native_size.get_pixel(15, 10),
            image::Rgb([255, 255, 255]),
            "preset: {preset:?}"
        );
        assert_eq!(
            *native_size.get_pixel(45, 35),
            image::Rgb([240, 20, 20]),
            "preset: {preset:?}"
        );
    }
}

#[test]
fn fill_cells_crop_uses_cover_scale_and_clips_overflow() {
    let contain = calculate_image_draw_scale(
        (400, 800),
        (400, 800),
        (800, 400),
        DEFAULT_OUTPUT_DPI as f32,
        DEFAULT_OUTPUT_DPI as f32,
        false,
        100.0,
        false,
        false,
        0.0,
    );
    let cover = calculate_image_draw_scale(
        (400, 800),
        (400, 800),
        (800, 400),
        DEFAULT_OUTPUT_DPI as f32,
        DEFAULT_OUTPUT_DPI as f32,
        false,
        100.0,
        false,
        true,
        0.0,
    );
    assert!((contain - 0.5).abs() < 0.001);
    assert!((cover - 2.0).abs() < 0.001);
    let cover_with_contain_adjustment_enabled = calculate_image_draw_scale(
        (400, 800),
        (400, 800),
        (800, 400),
        DEFAULT_OUTPUT_DPI as f32,
        DEFAULT_OUTPUT_DPI as f32,
        false,
        100.0,
        true,
        true,
        -25.0,
    );
    assert!((cover_with_contain_adjustment_enabled - cover).abs() < 0.001);

    let source = RgbImage::from_pixel(2, 4, image::Rgb([240, 20, 20]));
    let mut cell = RgbImage::from_pixel(8, 4, image::Rgb([255, 255, 255]));
    let mut settings = PrintLayoutSettings::default();
    settings.preset = PrintLayoutPreset::FourPerPage;
    settings.fill_cells_crop = true;
    draw_source_in_cell(
        &mut cell,
        &source,
        (2, 4),
        &settings,
        PrintImagePlacement::default(),
        DEFAULT_OUTPUT_DPI as f32,
        0,
        false,
        None,
    )
    .expect("cover fit should clip overflow to the cell");
    assert!(
        cell.pixels()
            .all(|pixel| *pixel == image::Rgb([240, 20, 20]))
    );
}

#[test]
fn best_fit_keeps_original_order_when_reordering_is_disabled() {
    let images = vec![
        synthetic_print_source(800, 1200, 0),
        synthetic_print_source(1800, 900, 1),
        synthetic_print_source(700, 1000, 2),
        synthetic_print_source(1600, 900, 3),
    ];
    let mut settings = PrintLayoutSettings::default();
    settings.preset = PrintLayoutPreset::BestFit;
    settings.orientation = PrintOrientation::Portrait;

    let plans = build_print_page_plans(&images, &settings, false);
    let order = plans
        .iter()
        .flat_map(|plan| {
            plan.source_indices
                .clone()
                .unwrap_or_else(|| (plan.start..plan.end).collect())
        })
        .collect::<Vec<_>>();
    assert_eq!(order, vec![0, 1, 2, 3]);
}

#[test]
fn preview_settings_ignore_uncommitted_sizing_drafts() {
    let mut applied = PrintLayoutSettings::default();
    applied.image_placements = vec![PrintImagePlacement::default()];

    let mut pending = applied.clone();
    pending.actual_size_draft = true;
    let placement = &mut pending.image_placements[0];
    placement.ensure_physical_size_draft();
    placement.draft_physical_size_enabled = true;
    placement.draft_physical_width_mm = 125.0;
    placement.draft_physical_height_mm = 80.0;
    placement.draft_lock_physical_aspect_ratio = false;

    assert!(preview_layout_settings_equal(&applied, &pending));
    assert!(has_unapplied_sizing_changes(&pending));
    assert!(!has_unapplied_sizing_changes(&applied));

    pending.actual_size = true;
    assert!(!preview_layout_settings_equal(&applied, &pending));
}

#[test]
fn applying_a_physical_size_draft_commits_all_pending_values() {
    let mut placement = PrintImagePlacement::default();
    placement.ensure_physical_size_draft();
    placement.draft_physical_size_enabled = true;
    placement.draft_physical_width_mm = 125.0;
    placement.draft_physical_height_mm = 80.0;
    placement.draft_lock_physical_aspect_ratio = false;

    assert!(placement.physical_size_draft_changed());
    assert!(!placement.physical_size_enabled);

    placement.apply_physical_size_draft();

    assert!(placement.physical_size_enabled);
    assert!(placement.physical_size_initialized);
    assert_eq!(placement.physical_width_mm, 125.0);
    assert_eq!(placement.physical_height_mm, 80.0);
    assert!(!placement.lock_physical_aspect_ratio);
    assert!(!placement.physical_size_draft_changed());
}

#[test]
fn preview_dpi_jitter_does_not_schedule_a_redundant_rebuild() {
    assert!(!preview_dpi_requires_refresh(120.0, 120.9));
    assert!(preview_dpi_requires_refresh(120.0, 121.0));
    assert!(preview_dpi_requires_refresh(f32::NAN, 120.0));
}

#[test]
fn print_preview_update_safeguard_allows_six_updates_then_blocks_the_seventh() {
    let mut updates = 0;
    for expected in 1..=6 {
        assert!(ui::reserve_print_preview_update(&mut updates));
        assert_eq!(updates, expected);
    }
    assert!(!ui::reserve_print_preview_update(&mut updates));
    assert_eq!(updates, 6, "blocked attempts must not increase the counter");
}

#[test]
fn print_preview_update_safeguard_can_be_restarted_after_user_settings_change() {
    let mut updates = 6;
    let mut limit_reached = true;
    assert!(!ui::reserve_print_preview_update(&mut updates));

    ui::reset_print_preview_update_safeguard(&mut updates, &mut limit_reached);
    assert_eq!(updates, 0);
    assert!(!limit_reached);
    assert!(ui::reserve_print_preview_update(&mut updates));
    assert_eq!(updates, 1);
}

#[test]
fn print_image_count_is_retained_while_preview_job_is_temporarily_unavailable() {
    assert_eq!(ui::resolve_print_image_count(None, 3, 3), 3);
    assert_eq!(ui::resolve_print_image_count(None, 0, 3), 3);
    assert_eq!(ui::resolve_print_image_count(Some(2), 3, 3), 2);
}

#[test]
fn preview_settings_ignore_only_the_selected_photo_control() {
    let mut original = PrintLayoutSettings::default();
    original.image_placements = vec![PrintImagePlacement::default(); 2];
    let mut selected_another_photo = original.clone();
    selected_another_photo.selected_image = 1;
    assert!(preview_layout_settings_equal(
        &original,
        &selected_another_photo
    ));

    selected_another_photo.image_placements[1].position_x = 65.0;
    assert!(!preview_layout_settings_equal(
        &original,
        &selected_another_photo
    ));
}

#[test]
fn best_fit_reordering_is_stable_and_preserves_every_source() {
    let images = vec![
        synthetic_print_source(800, 1200, 0),
        synthetic_print_source(1800, 900, 1),
        synthetic_print_source(700, 1000, 2),
        synthetic_print_source(1600, 900, 3),
    ];
    let mut settings = PrintLayoutSettings::default();
    settings.preset = PrintLayoutPreset::BestFit;
    settings.orientation = PrintOrientation::Portrait;
    settings.best_fit_reorder_images = true;

    let plans = build_print_page_plans(&images, &settings, false);
    let reordered = plans
        .iter()
        .flat_map(|plan| {
            plan.source_indices
                .clone()
                .unwrap_or_else(|| (plan.start..plan.end).collect())
        })
        .collect::<Vec<_>>();
    let mut sorted = reordered.clone();
    sorted.sort_unstable();
    assert_eq!(sorted, vec![0, 1, 2, 3]);
    assert!(
        reordered
            .iter()
            .take(2)
            .all(|index| *index == 1 || *index == 3)
    );

    let second = build_print_page_plans(&images, &settings, false)
        .into_iter()
        .flat_map(|plan| {
            plan.source_indices
                .unwrap_or_else(|| (plan.start..plan.end).collect())
        })
        .collect::<Vec<_>>();
    assert_eq!(reordered, second);
}

#[test]
fn preview_dpi_tracks_all_displayed_physical_page_pixels() {
    let a4_width_inches = 210.0 / 25.4;
    let portrait = preview_dpi_for_displayed_page(400.0, 1.0, 210.0);
    let high_dpi = preview_dpi_for_displayed_page(400.0, 2.0, 210.0);
    let landscape = preview_dpi_for_displayed_page(600.0, 1.0, 297.0);
    assert!((portrait - (400.0 / a4_width_inches)).abs() < 0.01);
    assert!((high_dpi - portrait * 2.0).abs() < 0.01);
    assert!((landscape - (600.0 / (297.0 / 25.4))).abs() < 0.01);
}

#[test]
fn preview_sources_are_bounded_before_rgb_conversion() {
    let source = RgbaImage::from_pixel(600, 1_200, image::Rgba([20, 40, 60, 128]));
    let preview = make_bounded_preview(&source, 256);
    assert_eq!(preview.dimensions(), (128, 256));
    assert_eq!(*preview.get_pixel(0, 0), image::Rgb([137, 147, 157]));
}

#[test]
fn resized_cache_replacement_keeps_memory_accounting_consistent() {
    let mut cache = PrintResizeCache::default();
    let key = PrintResizeCacheKey {
        source_index: 0,
        width: 10,
        height: 10,
        rotated: false,
        brightness: 0,
        contrast: 0,
        grayscale: false,
        halftone_enabled: false,
        halftone_dot_pitch_milli_px: 3000,
        halftone_origin_x: 0,
        halftone_origin_y: 0,
        halftone_contrast: 100,
        halftone_pattern: PrintHalftonePattern::Round,
    };
    cache.insert(key, RgbImage::from_pixel(10, 10, image::Rgb([1, 2, 3])));
    assert_eq!(cache.bytes, 300);

    cache.insert(key, RgbImage::from_pixel(10, 10, image::Rgb([4, 5, 6])));
    assert_eq!(cache.bytes, 300);
    assert_eq!(cache.entries.len(), 1);
}

#[test]
fn placement_is_independent_for_each_photo() {
    let first = PrintImagePlacement::default();
    let second = PrintImagePlacement {
        scale_percent: 150.0,
        position_x: 0.0,
        position_y: 100.0,
        ..PrintImagePlacement::default()
    };
    let mut settings = PrintLayoutSettings::default();
    settings.image_placements = vec![first, second];

    assert_eq!(settings.image_placements[0].position_x, 50.0);
    assert_eq!(settings.image_placements[1].scale_percent, 150.0);
    assert_eq!(settings.image_placements[1].position_y, 100.0);
}

#[test]
fn fill_crop_overrides_per_photo_physical_render_size_and_covers_the_cell() {
    let mut cell = RgbImage::from_pixel(100, 100, image::Rgb([255, 255, 255]));
    let source = RgbImage::from_fn(200, 100, |x, _| image::Rgb([x as u8, 0, 0]));
    let mut settings = PrintLayoutSettings::default();
    settings.output_dpi = 100;
    settings.fill_cells_crop = true;
    let placement = PrintImagePlacement {
        physical_size_enabled: true,
        physical_width_mm: 25.4,
        physical_height_mm: 25.4,
        physical_size_initialized: true,
        lock_physical_aspect_ratio: false,
        ..PrintImagePlacement::default()
    };

    draw_source_in_cell(
        &mut cell,
        &source,
        (200, 100),
        &settings,
        placement,
        100.0,
        0,
        false,
        None,
    )
    .expect("fill/crop should override the fixed per-photo draw size");

    // Cover mode preserves the 2:1 source aspect ratio and clips 50 pixels
    // from each side rather than squeezing the source into a 1:1 rectangle.
    assert_eq!(cell.get_pixel(0, 50)[0], 50);
    assert_eq!(cell.get_pixel(99, 50)[0], 149);
}

#[test]
fn actual_size_uses_literal_source_pixel_scale() {
    let mut cell = RgbImage::from_pixel(20, 20, image::Rgb([255, 255, 255]));
    let source = RgbImage::from_pixel(10, 10, image::Rgb([255, 0, 0]));
    let settings = PrintLayoutSettings {
        actual_size: true,
        ..PrintLayoutSettings::default()
    };
    let placement = PrintImagePlacement {
        scale_percent: 200.0,
        position_x: 50.0,
        position_y: 50.0,
        ..PrintImagePlacement::default()
    };

    draw_source_in_cell(
        &mut cell,
        &source,
        (10, 10),
        &settings,
        placement,
        DEFAULT_OUTPUT_DPI as f32,
        0,
        false,
        None,
    )
    .expect("an image should be composited into the print cell");
    assert_eq!(*cell.get_pixel(5, 5), image::Rgb([255, 0, 0]));
    assert_eq!(*cell.get_pixel(14, 14), image::Rgb([255, 0, 0]));
    assert_eq!(*cell.get_pixel(15, 15), image::Rgb([255, 255, 255]));
}

#[test]
fn per_photo_dimension_units_convert_to_canonical_millimeters() {
    assert!((PrintDimensionUnit::Inches.to_mm(2.0) - 50.8).abs() < 0.001);
    assert!((PrintDimensionUnit::Inches.from_mm(50.8) - 2.0).abs() < 0.001);
    assert_eq!(PrintDimensionUnit::Millimeters.to_mm(25.0), 25.0);
}

#[test]
fn grayscale_converts_color_pixels_to_equal_channels() {
    let mut image = RgbImage::from_pixel(1, 1, image::Rgb([255, 0, 0]));
    apply_print_image_effects(
        &mut image,
        0,
        0,
        true,
        false,
        3,
        100,
        PrintHalftonePattern::Round,
    );
    let pixel = image.get_pixel(0, 0).0;
    assert_eq!(pixel[0], pixel[1]);
    assert_eq!(pixel[1], pixel[2]);
}

#[test]
fn brightness_and_contrast_adjust_photo_pixels_before_grayscale() {
    let mut brighter = RgbImage::from_pixel(1, 1, image::Rgb([100, 100, 100]));
    apply_print_image_effects(
        &mut brighter,
        20,
        0,
        false,
        false,
        2,
        100,
        PrintHalftonePattern::Round,
    );
    assert_eq!(*brighter.get_pixel(0, 0), image::Rgb([151, 151, 151]));

    let mut higher_contrast = RgbImage::from_pixel(1, 1, image::Rgb([100, 100, 100]));
    apply_print_image_effects(
        &mut higher_contrast,
        0,
        100,
        false,
        false,
        2,
        100,
        PrintHalftonePattern::Round,
    );
    assert_eq!(*higher_contrast.get_pixel(0, 0), image::Rgb([73, 73, 73]));
}

#[test]
fn colour_halftone_uses_distinct_screen_patterns_without_forcing_grayscale() {
    let source = RgbImage::from_pixel(24, 24, image::Rgb([32, 96, 180]));
    let mut round = source.clone();
    let mut square = source.clone();
    apply_print_image_effects(
        &mut round,
        0,
        0,
        false,
        true,
        8,
        100,
        PrintHalftonePattern::Round,
    );
    apply_print_image_effects(
        &mut square,
        0,
        0,
        false,
        true,
        8,
        100,
        PrintHalftonePattern::Square,
    );
    assert_ne!(round.as_raw(), square.as_raw());
    assert!(
        round
            .pixels()
            .any(|pixel| pixel[0] != pixel[1] || pixel[1] != pixel[2])
    );
    assert!(
        round
            .pixels()
            .any(|pixel| pixel[0] == 255 && pixel[1] == 255 && pixel[2] == 255)
    );
    assert!(
        round
            .pixels()
            .any(|pixel| pixel[0] == 0 || pixel[1] == 0 || pixel[2] == 0)
    );
}

#[test]
fn global_actual_size_overrides_an_applied_per_photo_physical_size() {
    let mut cell = RgbImage::from_pixel(200, 200, image::Rgb([255, 255, 255]));
    let source = RgbImage::from_pixel(10, 10, image::Rgb([255, 0, 0]));
    let mut settings = PrintLayoutSettings::default();
    settings.output_dpi = 100;
    settings.actual_size = true;
    let placement = PrintImagePlacement {
        physical_size_enabled: true,
        physical_width_mm: 25.4,
        physical_height_mm: 12.7,
        physical_size_initialized: true,
        lock_physical_aspect_ratio: false,
        ..PrintImagePlacement::default()
    };

    draw_source_in_cell(
        &mut cell,
        &source,
        (10, 10),
        &settings,
        placement,
        100.0,
        0,
        false,
        None,
    )
    .expect("global Actual Size should render with source-pixel dimensions");

    // At 100 source pixels per inch this 10x10 source remains 10x10 pixels;
    // the previously-applied 1x0.5-inch per-photo override is suspended.
    assert_eq!(*cell.get_pixel(95, 95), image::Rgb([255, 0, 0]));
    assert_eq!(*cell.get_pixel(104, 104), image::Rgb([255, 0, 0]));
    assert_eq!(*cell.get_pixel(105, 105), image::Rgb([255, 255, 255]));
}

#[test]
fn custom_per_photo_size_uses_physical_dimensions_and_bypasses_fit_scale() {
    let mut cell = RgbImage::from_pixel(200, 200, image::Rgb([255, 255, 255]));
    let source = RgbImage::from_pixel(10, 10, image::Rgb([255, 0, 0]));
    let mut settings = PrintLayoutSettings::default();
    settings.output_dpi = 100;
    let placement = PrintImagePlacement {
        physical_size_enabled: true,
        physical_width_mm: 25.4,
        physical_height_mm: 12.7,
        physical_size_initialized: true,
        lock_physical_aspect_ratio: false,
        scale_percent: 200.0,
        ..PrintImagePlacement::default()
    };
    draw_source_in_cell(
        &mut cell,
        &source,
        (10, 10),
        &settings,
        placement,
        100.0,
        0,
        false,
        None,
    )
    .expect("custom physical size should render");
    // 1 inch at 100 DPI by 0.5 inch at 100 DPI, centered in a larger cell.
    assert_eq!(*cell.get_pixel(50, 75), image::Rgb([255, 0, 0]));
    assert_eq!(*cell.get_pixel(149, 124), image::Rgb([255, 0, 0]));
    assert_eq!(*cell.get_pixel(150, 125), image::Rgb([255, 255, 255]));
}

#[test]
fn best_fit_auto_rotation_is_selected_when_it_uses_more_page_height() {
    let images = vec![synthetic_print_source(1300, 1000, 0)];
    let mut settings = PrintLayoutSettings::default();
    settings.preset = PrintLayoutPreset::BestFit;
    settings.auto_rotate_images = true;

    let plans = build_print_page_plans(&images, &settings, false);
    let cell = plans[0].cells.as_ref().unwrap()[0];
    assert!(
        cell.rotate,
        "the tall orientation should use more of a portrait page"
    );
}

#[test]
fn nesting_auto_rotation_can_make_an_explicit_size_fit() {
    let images = vec![synthetic_print_source(1000, 2200, 0)];
    let mut settings = PrintLayoutSettings::default();
    settings.preset = PrintLayoutPreset::Nesting;
    settings.orientation = PrintOrientation::Landscape;
    settings.auto_rotate_images = true;
    settings.nesting_min_size_mm = 30.0;
    settings.nesting_max_size_mm = 250.0;
    settings.image_placements = vec![PrintImagePlacement {
        physical_size_enabled: true,
        physical_width_mm: 100.0,
        physical_height_mm: 220.0,
        ..PrintImagePlacement::default()
    }];

    let plans = build_print_page_plans(&images, &settings, true);
    assert_eq!(plans.len(), 1);
    assert!(plans[0].cells.as_ref().unwrap()[0].rotate);
}

#[test]
fn nesting_page_limit_scales_images_to_fit_without_losing_sources() {
    let images = (0..12)
        .map(|index| synthetic_print_source(1000, 1000, index))
        .collect::<Vec<_>>();
    let mut settings = PrintLayoutSettings::default();
    settings.preset = PrintLayoutPreset::Nesting;
    settings.nesting_min_size_mm = 30.0;
    settings.nesting_max_size_mm = 80.0;
    settings.nesting_page_limit = 1;
    settings.gap_mm = 0.0;

    let plans = build_print_page_plans(&images, &settings, false);
    assert_eq!(
        plans.len(),
        1,
        "the requested page limit should be met when the minimum permits it"
    );
    let indices = plans
        .iter()
        .flat_map(|plan| plan.source_indices.as_ref().unwrap().iter().copied())
        .collect::<std::collections::BTreeSet<_>>();
    assert_eq!(
        indices,
        (0..images.len()).collect::<std::collections::BTreeSet<_>>()
    );
    for cell in plans[0].cells.as_ref().unwrap() {
        let longest_edge = cell.width_mm.max(cell.height_mm);
        assert!(
            longest_edge >= 29.9,
            "the configured minimum should be preserved"
        );
        assert!(
            longest_edge <= 80.1,
            "the configured maximum should be preserved"
        );
    }
}

#[test]
fn nesting_page_limit_keeps_minimum_size_when_requested_limit_is_impossible() {
    let images = (0..12)
        .map(|index| synthetic_print_source(1000, 1000, index))
        .collect::<Vec<_>>();
    let mut settings = PrintLayoutSettings::default();
    settings.preset = PrintLayoutPreset::Nesting;
    settings.nesting_min_size_mm = 100.0;
    settings.nesting_max_size_mm = 100.0;
    settings.nesting_page_limit = 1;
    settings.gap_mm = 0.0;

    let plans = build_print_page_plans(&images, &settings, false);
    assert!(plans.len() > settings.nesting_page_limit as usize);
    let indices = plans
        .iter()
        .flat_map(|plan| plan.source_indices.as_ref().unwrap().iter().copied())
        .collect::<std::collections::BTreeSet<_>>();
    assert_eq!(
        indices,
        (0..images.len()).collect::<std::collections::BTreeSet<_>>()
    );
    for cell in plans.iter().flat_map(|plan| plan.cells.as_ref().unwrap()) {
        assert!((cell.width_mm.max(cell.height_mm) - 100.0).abs() < 0.1);
    }
}

#[test]
fn pdf_export_writes_a_multipage_document() {
    let directory = create_job_directory().expect("temporary print directory should be created");
    let first = directory.0.join("page-1.jpg");
    let second = directory.0.join("page-2.png");
    let output = directory.0.join("export.pdf");
    save_preview_jpeg(&first, &RgbImage::from_pixel(8, 8, image::Rgb([255, 0, 0])))
        .expect("first JPEG page should be written");
    save_final_png(
        &second,
        &RgbImage::from_pixel(8, 8, image::Rgb([0, 255, 0])),
    )
    .expect("second lossless PNG page should be written");

    write_multipage_pdf(&[first, second], &output, (210.0, 297.0))
        .expect("a two-page PDF should be written");
    let bytes = fs::read(output).expect("the PDF should be readable");
    let contents = String::from_utf8_lossy(&bytes);
    assert!(bytes.starts_with(b"%PDF-1.4"));
    assert!(contents.contains("/Count 2"));
    assert!(contents.contains("/MediaBox [0 0 595.276 841.890]"));
    assert!(contents.contains("/Filter /DCTDecode"));
    assert!(contents.contains("/Filter /FlateDecode /DecodeParms << /Predictor 15"));
    assert!(contents.ends_with("%%EOF\n"));
}

#[test]
fn pdf_extension_is_added_when_missing_and_existing_extension_is_preserved() {
    assert_eq!(
        ensure_pdf_extension(PathBuf::from("photo-layout")),
        PathBuf::from("photo-layout.pdf")
    );
    assert_eq!(
        ensure_pdf_extension(PathBuf::from("photo-layout.PDF")),
        PathBuf::from("photo-layout.PDF")
    );
}

#[test]
fn per_photo_adjustments_do_not_change_other_photos() {
    let mut settings = PrintLayoutSettings::default();
    settings.adjustment_scope = PrintAdjustmentScope::PerPhoto;
    settings.brightness = 75;
    let first = PrintImagePlacement {
        brightness: -40,
        ..PrintImagePlacement::default()
    };
    let second = PrintImagePlacement {
        brightness: 30,
        ..PrintImagePlacement::default()
    };
    assert_ne!(first.brightness, second.brightness);
    assert_eq!(settings.adjustment_scope, PrintAdjustmentScope::PerPhoto);
    assert_eq!(effective_print_adjustments(&settings, first), (-40, 0));
    assert_eq!(effective_print_adjustments(&settings, second), (30, 0));
    settings.adjustment_scope = PrintAdjustmentScope::WholeDocument;
    assert_eq!(effective_print_adjustments(&settings, first), (75, 0));
}

#[test]
fn captions_are_escaped_for_svg() {
    assert_eq!(
        escape_xml_text("A&B <test> \"photo\""),
        "A&amp;B &lt;test&gt; &quot;photo&quot;"
    );
}
