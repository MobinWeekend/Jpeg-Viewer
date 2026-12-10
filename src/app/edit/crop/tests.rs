use super::sampling::{blur_downsample_factor, build_blurred_backdrop};
use super::{
    CropRenderOptions, CropSpec, PerspectiveQuad, render_crop, render_crop_with_options,
    render_perspective, render_perspective_with_options,
};
use image::{Rgba, RgbaImage};

fn sample() -> RgbaImage {
    RgbaImage::from_fn(8, 6, |x, y| Rgba([x as u8 * 20, y as u8 * 30, 0, 255]))
}

#[test]
fn crop_uses_the_declared_source_rectangle() {
    let source = sample();
    let output = render_crop(&source, CropSpec::from_pixels(2, 1, 3, 4, 0.0)).unwrap();
    assert_eq!(output.dimensions(), (3, 4));
    assert_eq!(*output.get_pixel(0, 0), *source.get_pixel(2, 1));
}

#[test]
fn rotated_out_of_bounds_crop_antialiases_the_source_boundary() {
    let source = RgbaImage::from_pixel(8, 8, Rgba([255, 0, 0, 255]));
    let output = render_crop_with_options(
        &source,
        CropSpec::new(0.0, 0.0, 8.0, 8.0, 45.0),
        CropRenderOptions {
            allow_out_of_bounds: true,
            background_color: [0, 0, 0, 255],
            ..CropRenderOptions::default()
        },
    )
    .unwrap();
    assert!(
        output
            .pixels()
            .any(|pixel| { pixel[0] > 0 && pixel[0] < 255 && pixel[1] == 0 && pixel[2] == 0 })
    );
}

#[test]
fn out_of_bounds_crop_fills_missing_pixels_with_the_selected_solid_color() {
    let source = sample();
    let output = render_crop_with_options(
        &source,
        CropSpec::new(-2.0, -1.0, 5.0, 4.0, 0.0),
        CropRenderOptions {
            allow_out_of_bounds: true,
            background_color: [12, 34, 56, 255],
            ..CropRenderOptions::default()
        },
    )
    .unwrap();
    assert_eq!(output.dimensions(), (5, 4));
    assert_eq!(*output.get_pixel(0, 0), Rgba([12, 34, 56, 255]));
    assert_ne!(*output.get_pixel(2, 1), Rgba([12, 34, 56, 255]));
}

#[test]
fn out_of_bounds_crop_can_use_a_blurred_copy_as_the_canvas_fill() {
    let source = sample();
    let solid = [20, 30, 40, 255];
    let output = render_crop_with_options(
        &source,
        CropSpec::new(-2.0, -1.0, 5.0, 4.0, 0.0),
        CropRenderOptions {
            allow_out_of_bounds: true,
            background_color: solid,
            blurred_fill: true,
            blur_amount: 2.0,
            blur_opacity: 1.0,
        },
    )
    .unwrap();
    assert_ne!(*output.get_pixel(0, 0), Rgba(solid));
    assert_eq!(output.dimensions(), (5, 4));
}

#[test]
fn heavier_blur_steps_use_progressively_smaller_backdrops() {
    assert_eq!(blur_downsample_factor(3.99), 1);
    assert_eq!(blur_downsample_factor(4.0), 2);
    assert_eq!(blur_downsample_factor(15.99), 2);
    assert_eq!(blur_downsample_factor(16.0), 4);
    assert_eq!(blur_downsample_factor(31.99), 4);
    assert_eq!(blur_downsample_factor(32.0), 8);
}

#[test]
fn heavy_blur_backdrop_is_computed_at_one_eighth_resolution() {
    let source = RgbaImage::from_fn(512, 256, |x, y| {
        Rgba([x as u8, y as u8, (x ^ y) as u8, 255])
    });
    let backdrop = build_blurred_backdrop(&source, 512, 256, 32.0);
    assert_eq!(backdrop.dimensions(), (64, 32));
}

#[test]
fn out_of_bounds_crop_is_rejected_when_the_toggle_is_disabled() {
    let source = sample();
    assert!(render_crop(&source, CropSpec::new(-1.0, 0.0, 5.0, 4.0, 0.0)).is_err());
}

#[test]
fn rotated_crop_keeps_negative_unrotated_origin_when_corners_fit() {
    let spec = CropSpec::new(-2.0, 45.0, 80.0, 10.0, 30.0);
    let normalized = spec.normalized(100, 100).unwrap();
    assert_eq!(normalized.x, -2.0);
    assert_eq!(normalized.y, 45.0);
    assert_eq!(
        render_crop(
            &RgbaImage::from_fn(100, 100, |x, y| { Rgba([x as u8, y as u8, 0, 255]) }),
            spec
        )
        .unwrap()
        .dimensions(),
        (80, 10)
    );
}

#[test]
fn crop_rotation_changes_output_pixels_without_changing_requested_size() {
    let source = sample();
    let output = render_crop(&source, CropSpec::from_pixels(2, 1, 3, 4, 90.0)).unwrap();
    assert_eq!(output.dimensions(), (3, 4));
    assert_ne!(
        output,
        image::imageops::crop_imm(&source, 2, 1, 3, 4).to_image()
    );
}

#[test]
fn perspective_out_of_bounds_uses_the_selected_background() {
    let source = RgbaImage::from_pixel(4, 4, Rgba([30, 60, 90, 255]));
    let quad = PerspectiveQuad {
        points: [[-1.0, 0.0], [3.0, 0.0], [3.0, 4.0], [-1.0, 4.0]],
    };
    let options = CropRenderOptions {
        allow_out_of_bounds: true,
        background_color: [245, 245, 245, 255],
        ..CropRenderOptions::default()
    };
    let output = render_perspective_with_options(&source, quad, None, options).unwrap();
    assert_eq!(*output.get_pixel(0, 1), Rgba([245, 245, 245, 255]));
    assert_eq!(*output.get_pixel(2, 1), Rgba([30, 60, 90, 255]));
}

#[test]
fn perspective_out_of_bounds_can_use_the_blurred_backdrop() {
    let source = RgbaImage::from_fn(8, 8, |x, y| {
        Rgba([(x * 25) as u8, (y * 25) as u8, 100, 255])
    });
    let quad = PerspectiveQuad {
        points: [[-2.0, 0.0], [6.0, 0.0], [6.0, 8.0], [-2.0, 8.0]],
    };
    let options = CropRenderOptions {
        allow_out_of_bounds: true,
        background_color: [0, 0, 0, 255],
        blurred_fill: true,
        blur_amount: 8.0,
        blur_opacity: 1.0,
    };
    let output = render_perspective_with_options(&source, quad, None, options).unwrap();
    assert_ne!(*output.get_pixel(0, 1), Rgba([0, 0, 0, 255]));
    assert_eq!(*output.get_pixel(3, 1), *source.get_pixel(1, 1));
}

#[test]
fn perspective_keeps_out_of_bounds_disabled_by_default() {
    let source = RgbaImage::from_pixel(4, 4, Rgba([30, 60, 90, 255]));
    let quad = PerspectiveQuad {
        points: [[-1.0, 0.0], [3.0, 0.0], [3.0, 4.0], [-1.0, 4.0]],
    };
    assert!(render_perspective(&source, quad, None).is_err());
}

#[test]
fn perspective_accepts_a_two_by_two_selection() {
    let quad = PerspectiveQuad {
        points: [[0.0, 0.0], [2.0, 0.0], [2.0, 2.0], [0.0, 2.0]],
    };
    assert!(quad.validate(2, 2).is_ok());
}

#[test]
fn perspective_rejects_crossed_corners() {
    let quad = PerspectiveQuad {
        points: [[0.0, 0.0], [4.0, 4.0], [4.0, 0.0], [0.0, 4.0]],
    };
    assert!(quad.validate(4, 4).is_err());
}

#[test]
fn perspective_dimensions_average_opposite_edges() {
    let source = sample();
    let quad = PerspectiveQuad {
        points: [[1.0, 1.0], [7.0, 1.0], [6.0, 5.0], [2.0, 5.0]],
    };
    let output = render_perspective(&source, quad, None).unwrap();
    assert_eq!(output.dimensions(), (5, 4));
}

#[test]
fn perspective_of_axis_aligned_quad_preserves_dimensions_and_pixels() {
    let source = sample();
    let quad = PerspectiveQuad {
        points: [[1.0, 1.0], [7.0, 1.0], [7.0, 5.0], [1.0, 5.0]],
    };
    let output = render_perspective(&source, quad, None).unwrap();
    assert_eq!(output.dimensions(), (6, 4));
    assert_eq!(*output.get_pixel(0, 0), *source.get_pixel(1, 1));
}
