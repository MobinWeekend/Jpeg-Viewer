//! Crop geometry and image rendering for rectangular and perspective edits.

mod types;
mod sampling;
mod render;
mod perspective;
#[cfg(test)]
mod tests;

pub const MAX_EDIT_PIXELS: u64 = 25_000_000;

pub use types::{CropDragMode, CropDragState, CropRenderOptions, CropSpec, PerspectiveDragState, PerspectiveQuad, normalize_angle};
pub use render::render_crop_with_options;
#[cfg(test)]
pub use render::render_crop;
pub use perspective::render_perspective_with_options;
#[cfg(test)]
pub use perspective::render_perspective;
