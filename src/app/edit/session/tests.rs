use super::{EditSession, ImageAdjustments, save_image_safely, save_image_safely_with_quality};
use image::{Rgba, RgbaImage};
use std::fs;

fn sample() -> RgbaImage {
    RgbaImage::from_fn(3, 2, |x, y| Rgba([x as u8 * 80, y as u8 * 100, 7, 255]))
}

#[test]
fn rotate_undo_and_redo_restore_dimensions() {
    let mut edit = EditSession::new("sample.png".into(), sample());
    edit.rotate_right();
    assert_eq!(edit.image.dimensions(), (2, 3));
    assert!(edit.undo());
    assert_eq!(edit.image.dimensions(), (3, 2));
    assert!(edit.redo());
    assert_eq!(edit.image.dimensions(), (2, 3));
}

#[test]
fn multiple_redo_steps_are_preserved() {
    let mut edit = EditSession::new("sample.png".into(), sample());
    edit.rotate_right();
    edit.flip_horizontal();
    assert!(edit.undo());
    assert!(edit.undo());
    assert_eq!(edit.image.dimensions(), (3, 2));
    assert!(edit.redo());
    assert_eq!(edit.image.dimensions(), (2, 3));
    assert!(edit.redo());
    assert_eq!(edit.image.dimensions(), (2, 3));
}

#[test]
fn horizontal_flip_is_undoable_and_marks_session_dirty() {
    let original = sample();
    let mut edit = EditSession::new("sample.png".into(), original.clone());
    edit.flip_horizontal();
    assert!(edit.dirty);
    assert_ne!(*edit.image, original);
    assert!(edit.undo());
    assert_eq!(*edit.image, original);
    assert!(!edit.dirty);
}

#[test]
fn resize_is_undoable_and_establishes_a_new_crop_source() {
    let mut edit = EditSession::new("sample.png".into(), sample());
    edit.resize(6, 4).unwrap();
    assert_eq!(edit.image.dimensions(), (6, 4));
    assert_eq!(edit.crop_source_dimensions(), (6, 4));
    assert!(edit.can_undo());
    assert!(edit.undo());
    assert_eq!(edit.image.dimensions(), (3, 2));
    assert!(edit.redo());
    assert_eq!(edit.image.dimensions(), (6, 4));
    edit.restore_to_original_size();
    assert_eq!(edit.image.dimensions(), (3, 2));
    assert_eq!(edit.crop_source_dimensions(), (3, 2));
    assert!(!edit.has_structural_edits());
}

#[test]
fn restore_to_original_size_preserves_adjustments() {
    let mut edit = EditSession::new("sample.png".into(), sample());
    edit.record_current_state();
    edit.set_adjustments(ImageAdjustments {
        brightness: 20,
        ..Default::default()
    });
    edit.resize(6, 4).unwrap();
    edit.restore_to_original_size();
    assert_eq!(edit.image.dimensions(), (3, 2));
    assert_eq!(edit.adjustments.brightness, 20);
    assert!(edit.can_undo());
    assert!(edit.dirty);
    assert!(edit.undo());
    assert_eq!(edit.image.dimensions(), (6, 4));
    assert_eq!(edit.adjustments.brightness, 20);
    // Undoing Restore to Original Size first restores the resized image.
    // Undoing Resize then restores the original dimensions while retaining the
    // brightness adjustment; that adjustment is a separate earlier history
    // entry created by record_current_state().
    assert!(edit.undo());
    assert_eq!(edit.image.dimensions(), (3, 2));
    assert_eq!(edit.adjustments.brightness, 20);
    assert!(edit.undo());
    assert!(edit.adjustments.is_default());
    assert_eq!(edit.image.dimensions(), (3, 2));
}

#[test]
fn crop_history_stores_geometry_and_reapplies_from_crop_source() {
    let mut edit = EditSession::new("sample.png".into(), sample());
    edit.record_current_state();
    edit.set_adjustments(ImageAdjustments {
        brightness: 20,
        ..Default::default()
    });
    edit.crop(0, 0, 2, 2).unwrap();
    assert_eq!(edit.image.dimensions(), (2, 2));
    assert_eq!(edit.crop_source_dimensions(), (3, 2));
    assert!(edit.has_structural_edits());
    assert!(edit.can_undo());
    edit.crop(1, 0, 2, 2).unwrap();
    assert!(
        edit.undo
            .last()
            .is_some_and(|snapshot| snapshot.image.is_none())
    );
    assert_eq!(edit.image.dimensions(), (2, 2));
    assert_eq!(*edit.image.get_pixel(0, 0), *sample().get_pixel(1, 0));
    assert!(edit.undo());
    assert_eq!(*edit.image.get_pixel(0, 0), *sample().get_pixel(0, 0));
    assert!(edit.undo());
    assert_eq!(edit.image.dimensions(), (3, 2));
    assert_eq!(edit.adjustments.brightness, 20);
}

#[test]
fn crop_background_options_are_restored_by_undo_and_redo() {
    let mut edit = EditSession::new("sample.png".into(), sample());
    let options = crate::app::edit::crop::CropRenderOptions {
        allow_out_of_bounds: true,
        background_color: [245, 245, 245, 255],
        blurred_fill: true,
        blur_amount: 18.0,
        blur_opacity: 0.65,
    };
    edit.crop_rotated_with_options(
        crate::app::edit::crop::CropSpec::new(-1.0, 0.0, 4.0, 2.0, 0.0),
        options,
    )
    .unwrap();
    assert_eq!(edit.crop_render_options(), options);
    let applied = edit.image.clone();
    assert_ne!(*edit.image.get_pixel(0, 0), Rgba([245, 245, 245, 255]));
    assert!(edit.undo());
    assert_eq!(
        edit.crop_render_options(),
        crate::app::edit::crop::CropRenderOptions::default()
    );
    assert!(edit.redo());
    assert_eq!(edit.crop_render_options(), options);
    assert_eq!(*edit.image, *applied);
}

#[test]
fn resize_resets_crop_source_so_repeated_crops_use_resized_pixels() {
    let mut edit = EditSession::new("sample.png".into(), sample());
    edit.crop(0, 0, 2, 2).unwrap();
    edit.resize(4, 4).unwrap();
    assert_eq!(edit.crop_source_dimensions(), (4, 4));
    edit.crop(1, 1, 2, 2).unwrap();
    assert_eq!(edit.image.dimensions(), (2, 2));
    assert_eq!(edit.crop_source_dimensions(), (4, 4));
}

#[test]
fn perspective_warp_uses_crop_source_after_a_rectangular_crop() {
    let source = RgbaImage::from_fn(10, 10, |x, y| Rgba([x as u8 * 10, y as u8 * 10, 0, 255]));
    let mut edit = EditSession::new("sample.png".into(), source);
    edit.crop(0, 0, 2, 2).unwrap();
    assert_eq!(edit.image.dimensions(), (2, 2));
    assert_eq!(edit.crop_source_dimensions(), (10, 10));

    let quad = crate::app::edit::crop::PerspectiveQuad {
        points: [[1.0, 1.0], [9.0, 1.0], [9.0, 9.0], [1.0, 9.0]],
    };
    edit.apply_warp(quad, None).unwrap();
    assert_eq!(edit.image.dimensions(), (8, 8));
    assert!(edit.undo_warp());
    assert_eq!(edit.image.dimensions(), (2, 2));
    assert_eq!(edit.crop_source_dimensions(), (10, 10));
}

#[test]
fn perspective_warp_has_single_step_undo_and_can_be_reapplied() {
    let mut edit = EditSession::new(
        "sample.png".into(),
        RgbaImage::from_fn(10, 10, |x, y| Rgba([x as u8 * 10, y as u8 * 10, 0, 255])),
    );
    let quad = crate::app::edit::crop::PerspectiveQuad {
        points: [[1.0, 1.0], [9.0, 1.0], [9.0, 9.0], [1.0, 9.0]],
    };
    let source = edit.image.clone();
    edit.apply_warp(quad, None).unwrap();
    assert!(edit.warp_applied());
    assert!(!edit.can_undo());
    assert!(edit.undo_warp());
    assert_eq!(*edit.image, *source);
    assert!(!edit.warp_applied());
    let adjusted = crate::app::edit::crop::PerspectiveQuad {
        points: [[2.0, 1.0], [9.0, 2.0], [8.0, 9.0], [1.0, 8.0]],
    };
    edit.apply_warp(adjusted, None).unwrap();
    assert!(edit.warp_applied());
    assert!(edit.undo_warp());
    assert_eq!(*edit.image, *source);
}

#[test]
fn undo_after_undo_warp_does_not_reuse_a_stale_warp_base() {
    let mut edit = EditSession::new("sample.png".into(), sample());
    edit.crop(0, 0, 2, 2).unwrap();
    let quad = crate::app::edit::crop::PerspectiveQuad {
        points: [[0.0, 0.0], [2.0, 0.0], [2.0, 2.0], [0.0, 2.0]],
    };
    edit.apply_warp(quad, None).unwrap();
    assert!(edit.undo_warp());
    assert!(edit.undo());
    assert_eq!(edit.image.dimensions(), (3, 2));
    // A subsequent warp now uses the current image, not the stale crop snapshot.
    let full_quad = crate::app::edit::crop::PerspectiveQuad {
        points: [[0.0, 0.0], [3.0, 0.0], [3.0, 2.0], [0.0, 2.0]],
    };
    edit.apply_warp(full_quad, None).unwrap();
    assert_eq!(edit.image.dimensions(), (3, 2));
}

#[test]
fn reset_clears_a_full_frame_crop_even_when_pixels_are_unchanged() {
    let mut edit = EditSession::new("sample.png".into(), sample());
    edit.crop(0, 0, 3, 2).unwrap();
    assert!(!edit.dirty);
    assert!(edit.has_structural_edits());
    edit.reset();
    assert!(!edit.has_structural_edits());
    assert!(edit.crop_spec().is_none());
    assert!(!edit.can_undo());
}

#[test]
fn resize_rejects_zero_dimensions() {
    let mut edit = EditSession::new("sample.png".into(), sample());
    assert!(edit.resize(0, 10).is_err());
    assert_eq!(edit.image.dimensions(), (3, 2));
}

#[test]
fn crop_rejects_out_of_bounds_regions() {
    let mut edit = EditSession::new("sample.png".into(), sample());
    assert!(edit.crop(2, 1, 2, 2).is_err());
    assert_eq!(edit.image.dimensions(), (3, 2));
}

#[test]
fn adjustments_are_undoable_and_preserve_alpha() {
    let mut edit = EditSession::new("sample.png".into(), sample());
    edit.record_current_state();
    edit.set_adjustments(ImageAdjustments {
        brightness: 20,
        hue: 30,
        saturation: 140,
        contrast: -10,
        ..Default::default()
    });
    assert!(edit.dirty);
    let preview = edit.materialized_image();
    assert_ne!(preview, sample());
    assert_eq!(preview.get_pixel(0, 0)[3], 255);
    assert!(edit.undo());
    assert!(edit.adjustments.is_default());
    assert!(!edit.dirty);
}

#[test]
fn save_refuses_existing_destination_without_confirmation() {
    let dir = std::env::temp_dir().join(format!(
        "jpeg-viewer-edit-no-overwrite-test-{}",
        std::process::id()
    ));
    fs::create_dir_all(&dir).unwrap();
    let path = dir.join("existing.png");
    fs::write(&path, b"keep this file").unwrap();
    assert!(save_image_safely(&sample(), &path, false).is_err());
    assert_eq!(fs::read(&path).unwrap(), b"keep this file");
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn save_as_writes_a_decodable_image() {
    let dir = std::env::temp_dir().join(format!("jpeg-viewer-edit-test-{}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    let path = dir.join("edited.png");
    let _ = fs::remove_file(&path);
    save_image_safely(&sample(), &path, false).unwrap();
    let decoded = image::open(&path).unwrap();
    assert_eq!((decoded.width(), decoded.height()), (3, 2));
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn jpeg_quality_writer_outputs_valid_jpeg() {
    let dir =
        std::env::temp_dir().join(format!("jpeg-viewer-edit-jpeg-test-{}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    let path = dir.join("edited.jpg");
    let _ = fs::remove_file(&path);
    save_image_safely_with_quality(&sample(), &path, false, 95).unwrap();
    assert_eq!(
        image::ImageFormat::from_path(&path).unwrap(),
        image::ImageFormat::Jpeg
    );
    fs::remove_dir_all(dir).unwrap();
}
