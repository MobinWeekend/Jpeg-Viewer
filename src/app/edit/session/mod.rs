//! Working-copy image editing state, operations, history, and safe output.
use image::RgbaImage;
use std::path::PathBuf;
use std::sync::Arc;

mod adjustments;
mod crop;
mod curve;
mod history;
mod operations;
mod output;
#[cfg(test)]
mod tests;

pub use adjustments::ImageAdjustments;
pub use curve::Curve;
#[cfg(test)]
pub use output::save_image_safely;
pub use output::{EditOutputFormat, save_image_safely_with_quality};

const MAX_HISTORY_STEPS: usize = 10;
const MAX_HISTORY_BYTES: usize = 128 * 1024 * 1024;
pub const ADJUSTMENT_PREVIEW_PIXELS: u64 = 1_000_000;

#[derive(Clone)]
pub(super) struct EditSnapshot {
    /// `None` means the image is reproducible from `crop_source` and `crop_spec`.
    /// Crop history therefore stores geometry and shared source references, not
    /// another full-resolution rendered crop for every step.
    pub(super) image: Option<Arc<RgbaImage>>,
    pub(super) crop_source: Arc<RgbaImage>,
    pub(super) crop_spec: Option<crate::app::edit::crop::CropSpec>,
    pub(super) crop_render_options: crate::app::edit::crop::CropRenderOptions,
    pub(super) adjustments: ImageAdjustments,
    pub(super) structural_edit_applied: bool,
}

pub struct EditSession {
    pub source_path: PathBuf,
    /// Shared original pixels avoid allocating a second full-resolution copy at edit start.
    pub original: Arc<RgbaImage>,
    /// The current rendered working image. When a crop is active it is generated
    /// from `crop_source` and `crop_spec` rather than from the previous crop.
    pub image: Arc<RgbaImage>,
    /// Stable source for crop re-editing. It changes after resize and other
    /// operations that establish a new pixel basis.
    pub(super) crop_source: Arc<RgbaImage>,
    pub(super) crop_spec: Option<crate::app::edit::crop::CropSpec>,
    pub(super) crop_render_options: crate::app::edit::crop::CropRenderOptions,
    pub adjustments: ImageAdjustments,
    pub(super) undo: Vec<EditSnapshot>,
    pub(super) redo: Vec<EditSnapshot>,
    /// Cached downsampled working image used while colour sliders are dragged.
    pub(super) preview_base: Option<(u64, RgbaImage)>,
    /// Cached crop source preview so sliders do not repeatedly downsample it.
    pub(super) crop_preview_base: Option<(u64, RgbaImage)>,
    pub(super) structural_edit_applied: bool,
    /// Perspective correction has its own single-step undo, independent from the
    /// general editing history. It stores a lightweight state with a shared source.
    pub(super) warp_base: Option<EditSnapshot>,
    pub(super) warp_applied: bool,
    pub dirty: bool,
}

impl EditSession {
    pub fn new(source_path: PathBuf, image: RgbaImage) -> Self {
        let image = Arc::new(image);
        Self {
            source_path,
            original: image.clone(),
            image: image.clone(),
            crop_source: image,
            crop_spec: None,
            crop_render_options: crate::app::edit::crop::CropRenderOptions::default(),
            adjustments: ImageAdjustments::default(),
            undo: Vec::new(),
            redo: Vec::new(),
            preview_base: None,
            crop_preview_base: None,
            structural_edit_applied: false,
            warp_base: None,
            warp_applied: false,
            dirty: false,
        }
    }
}
