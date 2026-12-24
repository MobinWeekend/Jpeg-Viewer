//! Tone curve control points and their 8-bit lookup table.

pub const MAX_CURVE_POINTS: usize = 16;

/// A tone curve through `len` control points with strictly increasing inputs.
/// Fixed storage keeps `ImageAdjustments` cheap to copy into undo history.
/// Unused slots stay zeroed so equality compares only the visible curve.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Curve {
    points: [[u8; 2]; MAX_CURVE_POINTS],
    len: u8,
}

impl Default for Curve {
    fn default() -> Self {
        Self::from_points(&[[0, 0], [255, 255]])
    }
}

impl Curve {
    /// `source` must hold 2..=16 points ordered by strictly increasing input.
    pub fn from_points(source: &[[u8; 2]]) -> Self {
        debug_assert!((2..=MAX_CURVE_POINTS).contains(&source.len()));
        debug_assert!(source.windows(2).all(|pair| pair[0][0] < pair[1][0]));
        let mut points = [[0; 2]; MAX_CURVE_POINTS];
        points[..source.len()].copy_from_slice(source);
        Self {
            points,
            len: source.len() as u8,
        }
    }

    pub fn points(&self) -> &[[u8; 2]] {
        &self.points[..usize::from(self.len)]
    }

    pub fn is_identity(&self) -> bool {
        *self == Self::default()
    }

    /// Add a point, or move the one already at that input. Returns its index,
    /// or `None` when the curve is full.
    pub fn insert(&mut self, input: u8, output: u8) -> Option<usize> {
        let mut points = self.points().to_vec();
        let index = match points.binary_search_by_key(&input, |point| point[0]) {
            Ok(index) => {
                points[index][1] = output;
                index
            }
            Err(index) if points.len() < MAX_CURVE_POINTS => {
                points.insert(index, [input, output]);
                index
            }
            Err(_) => return None,
        };
        *self = Self::from_points(&points);
        Some(index)
    }

    /// Move a point without letting it cross its neighbours.
    pub fn move_point(&mut self, index: usize, input: u8, output: u8) {
        let len = usize::from(self.len);
        if index >= len {
            return;
        }
        let low = if index == 0 {
            0
        } else {
            self.points[index - 1][0] + 1
        };
        let high = if index + 1 == len {
            255
        } else {
            self.points[index + 1][0] - 1
        };
        self.points[index] = [input.clamp(low, high), output];
    }

    /// Remove an inner point; the two end points always remain.
    pub fn remove(&mut self, index: usize) -> bool {
        let mut points = self.points().to_vec();
        if index == 0 || index + 1 >= points.len() {
            return false;
        }
        points.remove(index);
        *self = Self::from_points(&points);
        true
    }

    /// Monotone cubic (Fritsch-Carlson) interpolation: smooth, and it never
    /// overshoots between two control points.
    pub fn lut(&self) -> [f32; 256] {
        let points = self.points();
        let n = points.len();
        let x = |i: usize| f32::from(points[i][0]);
        let y = |i: usize| f32::from(points[i][1]);
        let slopes: Vec<f32> = (0..n - 1)
            .map(|i| (y(i + 1) - y(i)) / (x(i + 1) - x(i)))
            .collect();
        let mut tangents: Vec<f32> = (0..n)
            .map(|i| {
                if i == 0 {
                    slopes[0]
                } else if i == n - 1 {
                    slopes[n - 2]
                } else if slopes[i - 1] * slopes[i] <= 0.0 {
                    0.0
                } else {
                    (slopes[i - 1] + slopes[i]) * 0.5
                }
            })
            .collect();
        for i in 0..n - 1 {
            if slopes[i] == 0.0 {
                tangents[i] = 0.0;
                tangents[i + 1] = 0.0;
                continue;
            }
            let a = tangents[i] / slopes[i];
            let b = tangents[i + 1] / slopes[i];
            let length = a.hypot(b);
            if length > 3.0 {
                tangents[i] *= 3.0 / length;
                tangents[i + 1] *= 3.0 / length;
            }
        }

        let mut segment = 0;
        std::array::from_fn(|value| {
            let v = value as f32;
            if v <= x(0) {
                return y(0);
            }
            if v >= x(n - 1) {
                return y(n - 1);
            }
            while v > x(segment + 1) {
                segment += 1;
            }
            let width = x(segment + 1) - x(segment);
            let t = (v - x(segment)) / width;
            let (t2, t3) = (t * t, t * t * t);
            ((2.0 * t3 - 3.0 * t2 + 1.0) * y(segment)
                + (t3 - 2.0 * t2 + t) * width * tangents[segment]
                + (-2.0 * t3 + 3.0 * t2) * y(segment + 1)
                + (t3 - t2) * width * tangents[segment + 1])
                .clamp(0.0, 255.0)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_curve_is_the_identity() {
        let lut = Curve::default().lut();
        for (input, output) in lut.iter().enumerate() {
            assert!((output - input as f32).abs() < 0.01);
        }
    }

    #[test]
    fn steep_curves_stay_monotone_and_hit_their_points() {
        let lut = Curve::from_points(&[[0, 0], [100, 10], [110, 240], [255, 255]]).lut();
        assert!(lut.windows(2).all(|pair| pair[1] >= pair[0] - 0.01));
        assert!((lut[100] - 10.0).abs() < 0.01);
        assert!((lut[110] - 240.0).abs() < 0.01);
    }

    #[test]
    fn points_cannot_cross_and_ends_cannot_be_removed() {
        let mut curve = Curve::default();
        let index = curve.insert(128, 200).unwrap();
        curve.move_point(index, 255, 90);
        assert_eq!(curve.points()[index], [254, 90]);
        assert!(!curve.remove(0));
        assert!(curve.remove(index));
        assert!(curve.is_identity());
    }
}
