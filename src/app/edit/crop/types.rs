//! Geometry and pixel transforms used by the interactive crop editor.

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CropSpec {
    /// Unrotated rectangle origin in crop-source pixel coordinates.
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
    /// Clockwise rotation in degrees, in image coordinates.
    pub rotation_deg: f32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum CropDragMode {
    Draw,
    Move,
    Resize(usize),
    Rotate,
}

/// Output behavior for pixels that fall outside the source image while cropping.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CropRenderOptions {
    pub allow_out_of_bounds: bool,
    pub background_color: [u8; 4],
    pub blurred_fill: bool,
    /// Blur radius in output-image pixels.
    pub blur_amount: f32,
    /// Opacity of the blurred image over the selected solid background.
    pub blur_opacity: f32,
}

impl Default for CropRenderOptions {
    fn default() -> Self {
        Self {
            allow_out_of_bounds: false,
            background_color: [0, 0, 0, 255],
            blurred_fill: false,
            blur_amount: 14.0,
            blur_opacity: 0.85,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CropDragState {
    pub start_pointer: [f32; 2],
    pub original: Option<CropSpec>,
    pub mode: CropDragMode,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PerspectiveDragState {
    pub start_pointer: [f32; 2],
    pub corner_index: usize,
    pub original_points: [[f32; 2]; 4],
}

impl CropSpec {
    #[cfg(test)]
    pub fn from_pixels(x: u32, y: u32, width: u32, height: u32, rotation_deg: f32) -> Self {
        Self::new(
            x as f32,
            y as f32,
            width as f32,
            height as f32,
            rotation_deg,
        )
    }

    /// Construct a crop rectangle without quantizing its pixel-space geometry.
    /// Float origins are required for rotated rectangles whose unrotated origin
    /// can lie outside the image even though all four rotated corners fit.
    pub fn new(x: f32, y: f32, width: f32, height: f32, rotation_deg: f32) -> Self {
        Self {
            x,
            y,
            width,
            height,
            rotation_deg,
        }
    }

    pub fn center(self) -> [f32; 2] {
        [self.x + self.width * 0.5, self.y + self.height * 0.5]
    }

    pub fn corners(self) -> [[f32; 2]; 4] {
        let center = self.center();
        let half_w = self.width * 0.5;
        let half_h = self.height * 0.5;
        let radians = self.rotation_deg.to_radians();
        let cos = radians.cos();
        let sin = radians.sin();
        [
            [-half_w, -half_h],
            [half_w, -half_h],
            [half_w, half_h],
            [-half_w, half_h],
        ]
        .map(|[x, y]| [center[0] + x * cos - y * sin, center[1] + x * sin + y * cos])
    }

    pub(super) fn validate_geometry(self) -> Result<Self, String> {
        if !self.x.is_finite()
            || !self.y.is_finite()
            || !self.width.is_finite()
            || !self.height.is_finite()
            || !self.rotation_deg.is_finite()
            || self.width < 1.0
            || self.height < 1.0
        {
            return Err(
                "Crop coordinates must be finite and crop dimensions must be positive.".into(),
            );
        }
        Ok(Self {
            rotation_deg: normalize_angle(self.rotation_deg),
            ..self
        })
    }

    pub fn normalized(self, image_width: u32, image_height: u32) -> Result<Self, String> {
        let spec = self.validate_geometry()?;
        let corners = spec.corners();
        let epsilon = 0.01;
        if corners.iter().any(|point| {
            point[0] < -epsilon
                || point[1] < -epsilon
                || point[0] > image_width as f32 + epsilon
                || point[1] > image_height as f32 + epsilon
        }) {
            return Err(format!(
                "The rotated crop region must fit inside the image ({} × {}).",
                image_width, image_height
            ));
        }
        // Do not clamp the unrotated origin here. A rotated crop can have a
        // negative unrotated x/y while its actual four corners remain inside
        // the image. Clamping would shift the crop after the user applies it.
        Ok(spec)
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PerspectiveQuad {
    /// Clockwise points: top-left, top-right, bottom-right, bottom-left.
    pub points: [[f32; 2]; 4],
}

impl PerspectiveQuad {
    pub fn validate(self, image_width: u32, image_height: u32) -> Result<Self, String> {
        self.validate_with_bounds(image_width, image_height, false)
    }

    pub fn validate_with_bounds(
        self,
        image_width: u32,
        image_height: u32,
        allow_out_of_bounds: bool,
    ) -> Result<Self, String> {
        if self.points.iter().flatten().any(|value| !value.is_finite()) {
            return Err("Perspective corner coordinates must be finite.".into());
        }
        if !allow_out_of_bounds
            && self.points.iter().any(|point| {
                point[0] < 0.0
                    || point[1] < 0.0
                    || point[0] > image_width as f32
                    || point[1] > image_height as f32
            })
        {
            return Err("All perspective corners must remain inside the image unless out-of-bounds cropping is enabled.".into());
        }
        let area = polygon_area(&self.points);
        let edge_lengths = (0..4).map(|index| {
            let a = self.points[index];
            let b = self.points[(index + 1) % 4];
            ((b[0] - a[0]).powi(2) + (b[1] - a[1]).powi(2)).sqrt()
        });
        if area < 4.0 || edge_lengths.into_iter().any(|length| length < 1.0) {
            return Err("The perspective selection is too small.".into());
        }
        for index in 0..4 {
            let a = self.points[index];
            let b = self.points[(index + 1) % 4];
            let c = self.points[(index + 2) % 4];
            let cross = (b[0] - a[0]) * (c[1] - b[1]) - (b[1] - a[1]) * (c[0] - b[0]);
            if cross <= 0.0 {
                return Err(
                    "Perspective corners must form a convex quadrilateral in clockwise order."
                        .into(),
                );
            }
        }
        Ok(self)
    }

    pub fn default_for_image(image_width: u32, image_height: u32) -> Self {
        let inset_x = image_width as f32 * 0.08;
        let inset_y = image_height as f32 * 0.08;
        Self {
            points: [
                [inset_x, inset_y],
                [image_width as f32 - inset_x, inset_y],
                [image_width as f32 - inset_x, image_height as f32 - inset_y],
                [inset_x, image_height as f32 - inset_y],
            ],
        }
    }
}

fn polygon_area(points: &[[f32; 2]; 4]) -> f32 {
    let mut area = 0.0;
    for index in 0..4 {
        let next = (index + 1) % 4;
        area += points[index][0] * points[next][1] - points[next][0] * points[index][1];
    }
    area.abs() * 0.5
}

pub fn normalize_angle(angle: f32) -> f32 {
    (angle + 180.0).rem_euclid(360.0) - 180.0
}
