//! Crop geometry and image rendering for rectangular and perspective edits.

mod perspective;
mod render;
mod sampling;
#[cfg(test)]
mod tests;
mod types;

pub const MAX_EDIT_PIXELS: u64 = 25_000_000;

#[cfg(test)]
pub use perspective::render_perspective;
pub use perspective::render_perspective_with_options;
#[cfg(test)]
pub use render::render_crop;
pub use render::render_crop_with_options;
pub use types::{
    CropDragMode, CropDragState, CropRenderOptions, CropSpec, PerspectiveDragState,
    PerspectiveQuad, normalize_angle,
};
