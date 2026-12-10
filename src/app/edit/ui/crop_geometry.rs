//! Shared crop coordinate transforms, constraints, resizing, and presets.
use crate::app::edit::crop::{CropDragMode, CropSpec};
use eframe::egui;

pub(super) fn image_to_screen(
    point: [f32; 2],
    image_rect: egui::Rect,
    image_width: u32,
    image_height: u32,
) -> egui::Pos2 {
    egui::pos2(
        image_rect.min.x + point[0] / image_width.max(1) as f32 * image_rect.width(),
        image_rect.min.y + point[1] / image_height.max(1) as f32 * image_rect.height(),
    )
}

pub(super) fn crop_drag_mode(
    pointer: egui::Pos2,
    spec: CropSpec,
    image_rect: egui::Rect,
    image_width: u32,
    image_height: u32,
) -> CropDragMode {
    let center = spec.center();
    let screen_points = spec
        .corners()
        .map(|point| image_to_screen(point, image_rect, image_width, image_height));
    let center_screen = image_to_screen(center, image_rect, image_width, image_height);
    let top_mid = lerp_pos(screen_points[0], screen_points[1], 0.5);
    let rotation_handle = top_mid + (top_mid - center_screen).normalized() * 26.0;
    if pointer.distance(rotation_handle) <= 22.0 {
        return CropDragMode::Rotate;
    }
    let mid = |a: egui::Pos2, b: egui::Pos2| a + (b - a) * 0.5;
    let handles = [
        screen_points[0],
        mid(screen_points[0], screen_points[1]),
        screen_points[1],
        mid(screen_points[1], screen_points[2]),
        screen_points[2],
        mid(screen_points[2], screen_points[3]),
        screen_points[3],
        mid(screen_points[3], screen_points[0]),
    ];
    if let Some((index, _)) = handles
        .iter()
        .enumerate()
        .map(|(index, point)| (index, pointer.distance(*point)))
        .filter(|(_, distance)| *distance <= 22.0)
        .min_by(|a, b| a.1.total_cmp(&b.1))
    {
        return CropDragMode::Resize(index);
    }
    let image_pointer = screen_to_image_unclamped(pointer, image_rect, image_width, image_height);
    let radians = -spec.rotation_deg.to_radians();
    let dx = image_pointer.x - center[0];
    let dy = image_pointer.y - center[1];
    let local_x = dx * radians.cos() - dy * radians.sin();
    let local_y = dx * radians.sin() + dy * radians.cos();
    if local_x.abs() <= spec.width * 0.5 && local_y.abs() <= spec.height * 0.5 {
        CropDragMode::Move
    } else {
        CropDragMode::Draw
    }
}

pub(super) fn constrain_crop_spec(
    mut spec: CropSpec,
    image_width: u32,
    image_height: u32,
    allow_out_of_bounds: bool,
) -> CropSpec {
    if allow_out_of_bounds {
        spec.rotation_deg = crate::app::edit::crop::normalize_angle(spec.rotation_deg);
        spec
    } else {
        clamp_crop_spec(spec, image_width, image_height)
    }
}

pub(super) fn clamp_crop_spec(mut spec: CropSpec, image_width: u32, image_height: u32) -> CropSpec {
    spec.rotation_deg = crate::app::edit::crop::normalize_angle(spec.rotation_deg);
    let mut corners = spec.corners();
    let mut min_x = corners
        .iter()
        .map(|point| point[0])
        .fold(f32::INFINITY, f32::min);
    let mut max_x = corners
        .iter()
        .map(|point| point[0])
        .fold(f32::NEG_INFINITY, f32::max);
    let mut min_y = corners
        .iter()
        .map(|point| point[1])
        .fold(f32::INFINITY, f32::min);
    let mut max_y = corners
        .iter()
        .map(|point| point[1])
        .fold(f32::NEG_INFINITY, f32::max);
    let bounds_width = max_x - min_x;
    let bounds_height = max_y - min_y;
    let scale = (image_width as f32 / bounds_width.max(1.0))
        .min(image_height as f32 / bounds_height.max(1.0))
        .min(1.0);
    if scale < 1.0 {
        spec.width *= scale;
        spec.height *= scale;
        corners = spec.corners();
        min_x = corners
            .iter()
            .map(|point| point[0])
            .fold(f32::INFINITY, f32::min);
        max_x = corners
            .iter()
            .map(|point| point[0])
            .fold(f32::NEG_INFINITY, f32::max);
        min_y = corners
            .iter()
            .map(|point| point[1])
            .fold(f32::INFINITY, f32::min);
        max_y = corners
            .iter()
            .map(|point| point[1])
            .fold(f32::NEG_INFINITY, f32::max);
    }
    let shift_x = if min_x < 0.0 {
        -min_x
    } else if max_x > image_width as f32 {
        image_width as f32 - max_x
    } else {
        0.0
    };
    let shift_y = if min_y < 0.0 {
        -min_y
    } else if max_y > image_height as f32 {
        image_height as f32 - max_y
    } else {
        0.0
    };
    spec.x += shift_x;
    spec.y += shift_y;
    spec
}

pub(super) fn crop_resize_cursor(spec: CropSpec, handle: usize) -> egui::CursorIcon {
    let corners = spec.corners();
    let midpoint = match handle {
        0 => corners[0],
        1 => [
            (corners[0][0] + corners[1][0]) * 0.5,
            (corners[0][1] + corners[1][1]) * 0.5,
        ],
        2 => corners[1],
        3 => [
            (corners[1][0] + corners[2][0]) * 0.5,
            (corners[1][1] + corners[2][1]) * 0.5,
        ],
        4 => corners[2],
        5 => [
            (corners[2][0] + corners[3][0]) * 0.5,
            (corners[2][1] + corners[3][1]) * 0.5,
        ],
        6 => corners[3],
        7 => [
            (corners[3][0] + corners[0][0]) * 0.5,
            (corners[3][1] + corners[0][1]) * 0.5,
        ],
        _ => return egui::CursorIcon::Move,
    };
    let center = spec.center();
    let angle = (midpoint[1] - center[1])
        .atan2(midpoint[0] - center[0])
        .to_degrees()
        .rem_euclid(180.0);
    if (22.5..67.5).contains(&angle) {
        egui::CursorIcon::ResizeNwSe
    } else if (67.5..112.5).contains(&angle) {
        egui::CursorIcon::ResizeVertical
    } else if (112.5..157.5).contains(&angle) {
        egui::CursorIcon::ResizeNeSw
    } else {
        egui::CursorIcon::ResizeHorizontal
    }
}

pub(super) fn crop_handle_position(spec: CropSpec, handle: usize) -> [f32; 2] {
    let corners = spec.corners();
    let (a, b) = match handle {
        0 => (corners[0], corners[0]),
        1 => (corners[0], corners[1]),
        2 => (corners[1], corners[1]),
        3 => (corners[1], corners[2]),
        4 => (corners[2], corners[2]),
        5 => (corners[2], corners[3]),
        6 => (corners[3], corners[3]),
        7 => (corners[3], corners[0]),
        _ => (spec.center(), spec.center()),
    };
    [(a[0] + b[0]) * 0.5, (a[1] + b[1]) * 0.5]
}

pub(super) fn resize_crop_spec_from_center(
    original: CropSpec,
    pointer: egui::Pos2,
    start_pointer: egui::Pos2,
    handle: usize,
    image_width: u32,
    image_height: u32,
    allow_out_of_bounds: bool,
) -> CropSpec {
    let handle_start = crop_handle_position(original, handle);
    // Preserve the initial grab offset just like the normal resize path.
    let adjusted_pointer = egui::pos2(
        pointer.x + handle_start[0] - start_pointer.x,
        pointer.y + handle_start[1] - start_pointer.y,
    );
    let delta = adjusted_pointer - egui::pos2(handle_start[0], handle_start[1]);
    let angle = -original.rotation_deg.to_radians();
    let local_delta = [
        delta.x * angle.cos() - delta.y * angle.sin(),
        delta.x * angle.sin() + delta.y * angle.cos(),
    ];

    // Express the selected handle in the crop's unrotated coordinate system.
    // Projecting the drag onto this vector yields one uniform scale factor for
    // width and height, so the center and original ratio remain unchanged.
    let half_width = original.width * 0.5;
    let half_height = original.height * 0.5;
    let (handle_x, handle_y) = match handle {
        0 => (-half_width, -half_height),
        1 => (0.0, -half_height),
        2 => (half_width, -half_height),
        3 => (half_width, 0.0),
        4 => (half_width, half_height),
        5 => (0.0, half_height),
        6 => (-half_width, half_height),
        7 => (-half_width, 0.0),
        _ => return original,
    };
    let length_squared = handle_x * handle_x + handle_y * handle_y;
    if length_squared <= f32::EPSILON {
        return original;
    }
    let requested_scale = ((handle_x + local_delta[0]) * handle_x
        + (handle_y + local_delta[1]) * handle_y)
        / length_squared;
    let center = original.center();
    let mut scale = requested_scale.clamp(0.02, 3.0);
    if !allow_out_of_bounds {
        // Do not let the normal bounds constraint shift the rectangle away
        // from its center. Reduce the uniform scale to the largest value that
        // keeps every rotated corner inside the source image instead.
        let mut maximum_scale = 3.0_f32;
        for point in original.corners() {
            let dx = point[0] - center[0];
            let dy = point[1] - center[1];
            if dx < -f32::EPSILON {
                maximum_scale = maximum_scale.min(center[0] / -dx);
            } else if dx > f32::EPSILON {
                maximum_scale = maximum_scale.min((image_width as f32 - center[0]) / dx);
            }
            if dy < -f32::EPSILON {
                maximum_scale = maximum_scale.min(center[1] / -dy);
            } else if dy > f32::EPSILON {
                maximum_scale = maximum_scale.min((image_height as f32 - center[1]) / dy);
            }
        }
        scale = scale.min(maximum_scale.clamp(0.02, 3.0));
    }
    let width = (original.width * scale).max(2.0);
    let height = (original.height * scale).max(2.0);
    constrain_crop_spec(
        CropSpec {
            x: center[0] - width * 0.5,
            y: center[1] - height * 0.5,
            width,
            height,
            rotation_deg: original.rotation_deg,
        },
        image_width,
        image_height,
        allow_out_of_bounds,
    )
}

pub(super) fn resize_crop_spec(
    original: CropSpec,
    pointer: egui::Pos2,
    start_pointer: egui::Pos2,
    handle: usize,
    ratio: Option<f32>,
    image_width: u32,
    image_height: u32,
    allow_out_of_bounds: bool,
) -> CropSpec {
    let handle_start = crop_handle_position(original, handle);
    // Preserve the grab offset so a click anywhere inside a handle does not
    // snap that edge or corner directly under the cursor on drag start.
    let pointer = egui::pos2(
        pointer.x + handle_start[0] - start_pointer.x,
        pointer.y + handle_start[1] - start_pointer.y,
    );
    let center = original.center();
    let angle = -original.rotation_deg.to_radians();
    let dx = pointer.x - center[0];
    let dy = pointer.y - center[1];
    let local_pointer = [
        dx * angle.cos() - dy * angle.sin(),
        dx * angle.sin() + dy * angle.cos(),
    ];
    let left = -original.width * 0.5;
    let right = original.width * 0.5;
    let top = -original.height * 0.5;
    let bottom = original.height * 0.5;
    let (mut new_left, mut new_right, mut new_top, mut new_bottom) = (left, right, top, bottom);
    if matches!(handle, 0 | 6 | 7) {
        new_left = local_pointer[0];
    }
    if matches!(handle, 0 | 1 | 2) {
        new_top = local_pointer[1];
    }
    if matches!(handle, 2 | 3 | 4) {
        new_right = local_pointer[0];
    }
    if matches!(handle, 4 | 5 | 6) {
        new_bottom = local_pointer[1];
    }
    match handle {
        0 | 2 | 4 | 6 => {
            if let Some(ratio) = ratio.filter(|ratio| *ratio > 0.0 && ratio.is_finite()) {
                let mut width = (new_right - new_left).abs().max(2.0);
                let mut height = (new_bottom - new_top).abs().max(2.0);
                if width / height > ratio {
                    height = width / ratio;
                } else {
                    width = height * ratio;
                }
                if matches!(handle, 0 | 6) {
                    new_left = new_right - width;
                } else {
                    new_right = new_left + width;
                }
                if matches!(handle, 0 | 2) {
                    new_top = new_bottom - height;
                } else {
                    new_bottom = new_top + height;
                }
            }
        }
        1 | 5 => {
            if let Some(ratio) = ratio.filter(|ratio| *ratio > 0.0 && ratio.is_finite()) {
                let height = (new_bottom - new_top).abs().max(2.0);
                let width = height * ratio;
                new_left = -width * 0.5;
                new_right = width * 0.5;
            }
        }
        3 | 7 => {
            if let Some(ratio) = ratio.filter(|ratio| *ratio > 0.0 && ratio.is_finite()) {
                let width = (new_right - new_left).abs().max(2.0);
                let height = width / ratio;
                new_top = -height * 0.5;
                new_bottom = height * 0.5;
            }
        }
        _ => {}
    }
    if new_right < new_left {
        std::mem::swap(&mut new_right, &mut new_left);
    }
    if new_bottom < new_top {
        std::mem::swap(&mut new_bottom, &mut new_top);
    }
    let local_center_x = (new_left + new_right) * 0.5;
    let local_center_y = (new_top + new_bottom) * 0.5;
    let radians = original.rotation_deg.to_radians();
    let next_center = [
        center[0] + local_center_x * radians.cos() - local_center_y * radians.sin(),
        center[1] + local_center_x * radians.sin() + local_center_y * radians.cos(),
    ];
    constrain_crop_spec(
        CropSpec {
            x: next_center[0] - (new_right - new_left) * 0.5,
            y: next_center[1] - (new_bottom - new_top) * 0.5,
            width: (new_right - new_left).max(2.0),
            height: (new_bottom - new_top).max(2.0),
            rotation_deg: original.rotation_deg,
        },
        image_width,
        image_height,
        allow_out_of_bounds,
    )
}

pub(super) fn image_selection_with_ratio(
    start: egui::Pos2,
    end: egui::Pos2,
    image_width: u32,
    image_height: u32,
    ratio: f32,
) -> [f32; 4] {
    if !ratio.is_finite() || ratio <= 0.0 {
        return image_selection(start, end, image_width, image_height);
    }
    let dx = end.x - start.x;
    let dy = end.y - start.y;
    let mut width = dx.abs().max(dy.abs() * ratio);
    let mut height = width / ratio;
    let sx = if dx < 0.0 { -1.0 } else { 1.0 };
    let sy = if dy < 0.0 { -1.0 } else { 1.0 };
    let available_width = if sx < 0.0 {
        start.x
    } else {
        image_width as f32 - start.x
    };
    let available_height = if sy < 0.0 {
        start.y
    } else {
        image_height as f32 - start.y
    };
    let scale = (available_width / width.max(1.0))
        .min(available_height / height.max(1.0))
        .min(1.0);
    width *= scale;
    height *= scale;
    let opposite = egui::pos2(start.x + sx * width, start.y + sy * height);
    image_selection(start, opposite, image_width, image_height)
}

pub(super) fn lerp_pos(a: egui::Pos2, b: egui::Pos2, t: f32) -> egui::Pos2 {
    a + (b - a) * t
}

pub(super) fn apply_crop_aspect_preset(
    selection: &mut Option<[f32; 4]>,
    crop_x: &mut f32,
    crop_y: &mut f32,
    crop_width: &mut f32,
    crop_height: &mut f32,
    rotation_deg: f32,
    ratio: Option<f32>,
    image_width: u32,
    image_height: u32,
) {
    let Some(ratio) = ratio.filter(|ratio| ratio.is_finite() && *ratio > 0.0) else {
        return;
    };
    let region = if let Some(current) = *selection {
        fit_region_to_ratio(current, ratio, image_width, image_height)
    } else {
        let image_ratio = image_width as f32 / image_height.max(1) as f32;
        let (width, height) = if image_ratio > ratio {
            (image_height as f32 * ratio, image_height as f32)
        } else {
            (image_width as f32, image_width as f32 / ratio)
        };
        let width = width.round().clamp(1.0, image_width.max(1) as f32);
        let height = height.round().clamp(1.0, image_height.max(1) as f32);
        [
            (image_width as f32 - width) * 0.5,
            (image_height as f32 - height) * 0.5,
            width,
            height,
        ]
    };
    let constrained = clamp_crop_spec(
        CropSpec::new(region[0], region[1], region[2], region[3], rotation_deg),
        image_width,
        image_height,
    );
    let region = [
        constrained.x,
        constrained.y,
        constrained.width.max(1.0),
        constrained.height.max(1.0),
    ];
    *crop_x = region[0];
    *crop_y = region[1];
    *crop_width = region[2];
    *crop_height = region[3];
    *selection = Some(region);
}

pub(super) fn fit_region_to_ratio(
    region: [f32; 4],
    ratio: f32,
    image_width: u32,
    image_height: u32,
) -> [f32; 4] {
    let [x, y, old_width, old_height] = region;
    let mut width = old_width.max(1.0);
    let mut height = old_height.max(1.0);
    // Preserve the longest dimension the user set, changing the other one.
    if width >= height {
        height = width / ratio;
    } else {
        width = height * ratio;
    }
    let scale = (image_width as f32 / width.max(1.0))
        .min(image_height as f32 / height.max(1.0))
        .min(1.0);
    width = (width * scale)
        .round()
        .clamp(1.0, image_width.max(1) as f32);
    height = (height * scale)
        .round()
        .clamp(1.0, image_height.max(1) as f32);
    let center_x = x + old_width * 0.5;
    let center_y = y + old_height * 0.5;
    let new_x = center_x - width * 0.5;
    let new_y = center_y - height * 0.5;
    [new_x, new_y, width, height]
}

pub(super) fn screen_to_image_unclamped(
    pos: egui::Pos2,
    image_rect: egui::Rect,
    image_width: u32,
    image_height: u32,
) -> egui::Pos2 {
    egui::pos2(
        (pos.x - image_rect.min.x) / image_rect.width().max(1.0) * image_width as f32,
        (pos.y - image_rect.min.y) / image_rect.height().max(1.0) * image_height as f32,
    )
}

pub(super) fn screen_to_image(
    pos: egui::Pos2,
    image_rect: egui::Rect,
    image_width: u32,
    image_height: u32,
) -> egui::Pos2 {
    let x = ((pos.x - image_rect.min.x) / image_rect.width().max(1.0)).clamp(0.0, 1.0)
        * image_width as f32;
    let y = ((pos.y - image_rect.min.y) / image_rect.height().max(1.0)).clamp(0.0, 1.0)
        * image_height as f32;
    egui::pos2(x, y)
}

pub(super) fn image_selection_unbounded(start: egui::Pos2, end: egui::Pos2) -> [f32; 4] {
    let left = start.x.min(end.x);
    let top = start.y.min(end.y);
    let right = start.x.max(end.x);
    let bottom = start.y.max(end.y);
    [left, top, (right - left).max(1.0), (bottom - top).max(1.0)]
}

pub(super) fn image_selection_with_ratio_unbounded(
    start: egui::Pos2,
    end: egui::Pos2,
    ratio: f32,
) -> [f32; 4] {
    if !ratio.is_finite() || ratio <= 0.0 {
        return image_selection_unbounded(start, end);
    }
    let dx = end.x - start.x;
    let dy = end.y - start.y;
    let mut width = dx.abs().max(dy.abs() * ratio);
    let mut height = width / ratio;
    let sx = if dx < 0.0 { -1.0 } else { 1.0 };
    let sy = if dy < 0.0 { -1.0 } else { 1.0 };
    if dx.abs() < 0.5 {
        width = dy.abs() * ratio;
        height = dy.abs();
    }
    if dy.abs() < 0.5 {
        width = dx.abs();
        height = dx.abs() / ratio;
    }
    image_selection_unbounded(
        start,
        egui::pos2(start.x + sx * width, start.y + sy * height),
    )
}

pub(super) fn image_selection(
    start: egui::Pos2,
    end: egui::Pos2,
    image_width: u32,
    image_height: u32,
) -> [f32; 4] {
    let left = start.x.min(end.x).floor().clamp(0.0, image_width as f32);
    let top = start.y.min(end.y).floor().clamp(0.0, image_height as f32);
    let right = start.x.max(end.x).ceil().clamp(0.0, image_width as f32);
    let bottom = start.y.max(end.y).ceil().clamp(0.0, image_height as f32);
    [
        left.min(image_width.saturating_sub(1) as f32),
        top.min(image_height.saturating_sub(1) as f32),
        (right - left).max(1.0).min(image_width as f32),
        (bottom - top).max(1.0).min(image_height as f32),
    ]
}

#[cfg(test)]
mod crop_interaction_tests {
    use super::{
        CropSpec, apply_crop_aspect_preset, resize_crop_spec, resize_crop_spec_from_center,
    };
    use eframe::egui;

    #[test]
    fn aspect_preset_without_a_selection_uses_maximum_fitting_region() {
        let mut selection = None;
        let (mut x, mut y, mut width, mut height) = (0.0, 0.0, 4000.0, 3000.0);
        apply_crop_aspect_preset(
            &mut selection,
            &mut x,
            &mut y,
            &mut width,
            &mut height,
            0.0,
            Some(16.0 / 9.0),
            4000,
            3000,
        );
        assert_eq!(selection, Some([0.0, 375.0, 4000.0, 2250.0]));
    }

    #[test]
    fn aspect_preset_preserves_the_largest_user_dimension_when_possible() {
        let mut selection = Some([100.0, 100.0, 1200.0, 800.0]);
        let (mut x, mut y, mut width, mut height) = (100.0, 100.0, 1200.0, 800.0);
        apply_crop_aspect_preset(
            &mut selection,
            &mut x,
            &mut y,
            &mut width,
            &mut height,
            0.0,
            Some(16.0 / 9.0),
            4000,
            3000,
        );
        assert_eq!(width, 1200.0);
        assert_eq!(height, 675.0);
    }

    #[test]
    fn dragging_a_corner_handle_preserves_the_initial_grab_offset() {
        let original = CropSpec::from_pixels(20, 30, 100, 80, 0.0);
        let updated = resize_crop_spec(
            original,
            egui::pos2(35.0, 45.0),
            egui::pos2(25.0, 35.0),
            0,
            None,
            200,
            200,
            false,
        );
        assert_eq!((updated.x, updated.y), (30.0, 40.0));
        assert_eq!((updated.width, updated.height), (90.0, 70.0));
    }

    #[test]
    fn resizing_with_the_original_ratio_constraint_preserves_the_crop_ratio() {
        let original = CropSpec::from_pixels(20, 30, 100, 80, 0.0);
        let original_ratio = original.width / original.height;
        let updated = resize_crop_spec(
            original,
            egui::pos2(180.0, 150.0),
            egui::pos2(120.0, 110.0),
            4,
            Some(original_ratio),
            240,
            220,
            false,
        );
        assert!((updated.width / updated.height - original_ratio).abs() < 0.001);
    }

    #[test]
    fn center_resize_keeps_the_center_and_original_ratio() {
        let original = CropSpec::new(20.0, 30.0, 100.0, 80.0, 0.0);
        let center = original.center();
        let updated = resize_crop_spec_from_center(
            original,
            egui::pos2(140.0, 70.0),
            egui::pos2(120.0, 70.0),
            3,
            240,
            220,
            false,
        );
        assert!((updated.center()[0] - center[0]).abs() < 0.001);
        assert!((updated.center()[1] - center[1]).abs() < 0.001);
        assert!((updated.width / updated.height - original.width / original.height).abs() < 0.001);
        assert!(updated.width > original.width);
        assert!(updated.height > original.height);
    }

    #[test]
    fn dragging_a_corner_handle_updates_both_dimensions() {
        let original = CropSpec::from_pixels(20, 30, 100, 80, 0.0);
        let updated = resize_crop_spec(
            original,
            egui::pos2(30.0, 40.0),
            egui::pos2(20.0, 30.0),
            0,
            None,
            200,
            200,
            false,
        );
        assert_eq!((updated.x, updated.y), (30.0, 40.0));
        assert_eq!((updated.width, updated.height), (90.0, 70.0));
    }
}
