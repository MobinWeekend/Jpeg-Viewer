//! Rectangular crop and perspective-warp operations.
use super::*;
use super::adjustments::apply_adjustments;

impl EditSession {
    pub fn crop_source_dimensions(&self) -> (u32, u32) {
        self.crop_source.dimensions()
    }

    pub fn crop_spec(&self) -> Option<crate::app::edit::crop::CropSpec> {
        self.crop_spec
    }

    /// Display the crop source while editing a crop. This deliberately does not
    /// replace the current working result until Apply Crop is pressed.
    pub fn crop_source_preview(&mut self) -> RgbaImage {
        self.crop_source_preview_image(0)
    }

    /// Return an adjusted crop-source preview, optionally downsampled for slider drags.
    /// The cached pixels are unadjusted so every slider value is applied exactly once.
    pub fn crop_source_preview_image(&mut self, max_pixels: u64) -> RgbaImage {
        let cache_matches = self
            .crop_preview_base
            .as_ref()
            .is_some_and(|(limit, _)| *limit == max_pixels);
        if !cache_matches {
            let pixels = u64::from(self.crop_source.width()) * u64::from(self.crop_source.height());
            let base = if max_pixels > 0 && pixels > max_pixels {
                let scale = (max_pixels as f64 / pixels as f64).sqrt();
                let width = ((f64::from(self.crop_source.width()) * scale).round() as u32).max(1);
                let height = ((f64::from(self.crop_source.height()) * scale).round() as u32).max(1);
                image::imageops::resize(
                    &*self.crop_source,
                    width,
                    height,
                    image::imageops::FilterType::Triangle,
                )
            } else {
                (*self.crop_source).clone()
            };
            self.crop_preview_base = Some((max_pixels, base));
        }
        let mut image = self
            .crop_preview_base
            .as_ref()
            .expect("crop preview cache initialized")
            .1
            .clone();
        apply_adjustments(&mut image, self.adjustments);
        image
    }

    #[cfg(test)]
    pub fn crop(
        &mut self,
        x: u32,
        y: u32,
        width: u32,
        height: u32,
    ) -> Result<(), String> {
        self.crop_rotated(crate::app::edit::crop::CropSpec::from_pixels(x, y, width, height, 0.0))
    }

    #[cfg(test)]
    pub fn crop_rotated(
        &mut self,
        spec: crate::app::edit::crop::CropSpec,
    ) -> Result<(), String> {
        self.crop_rotated_with_options(
            spec,
            crate::app::edit::crop::CropRenderOptions::default(),
        )
    }

    pub fn crop_rotated_with_options(
        &mut self,
        spec: crate::app::edit::crop::CropSpec,
        options: crate::app::edit::crop::CropRenderOptions,
    ) -> Result<(), String> {
        let cropped = crate::app::edit::crop::render_crop_with_options(&self.crop_source, spec, options)?;
        // Crop starts from the stable crop source; the previous geometry and
        // rendering options are retained for deterministic undo/redo.
        self.push_undo_snapshot(self.snapshot());
        self.invalidate_warp_history();
        self.crop_spec = Some(spec);
        self.crop_render_options = options;
        self.image = Arc::new(cropped);
        self.preview_base = None;
        self.structural_edit_applied = true;
        self.update_dirty();
        self.trim_history();
        Ok(())
    }

    pub fn crop_render_options(&self) -> crate::app::edit::crop::CropRenderOptions {
        self.crop_render_options
    }

    /// Apply a perspective transform from the current unwarped image. Reapplying
    /// a warp always starts from the saved pre-warp state and uses the caller's
    /// latest corner positions; it never transforms an already warped result.
    #[cfg(test)]
    pub fn apply_warp(
        &mut self,
        quad: crate::app::edit::crop::PerspectiveQuad,
        target_aspect_ratio: Option<f32>,
    ) -> Result<(), String> {
        self.apply_warp_with_options(
            quad,
            target_aspect_ratio,
            crate::app::edit::crop::CropRenderOptions::default(),
        )
    }

    pub fn apply_warp_with_options(
        &mut self,
        quad: crate::app::edit::crop::PerspectiveQuad,
        target_aspect_ratio: Option<f32>,
        options: crate::app::edit::crop::CropRenderOptions,
    ) -> Result<(), String> {
        if self.warp_base.is_none() {
            self.warp_base = Some(self.snapshot());
        }
        let base = self
            .warp_base
            .as_ref()
            .expect("warp base is initialized")
            .clone();
        // The perspective handles are positioned against crop_source in the
        // canvas, so the transform must use that exact same pixel basis. This
        // also lets a previously applied crop be replaced by a perspective crop
        // without applying full-source coordinates to the smaller crop result.
        let warped = crate::app::edit::crop::render_perspective_with_options(
            &base.crop_source,
            quad,
            target_aspect_ratio,
            options,
        )?;
        let warped = Arc::new(warped);
        self.image = warped.clone();
        self.crop_source = warped;
        self.crop_spec = None;
        self.crop_render_options = options;
        self.preview_base = None;
        self.crop_preview_base = None;
        self.structural_edit_applied = true;
        self.warp_applied = true;
        self.update_dirty();
        self.trim_history();
        Ok(())
    }

    pub fn undo_warp(&mut self) -> bool {
        if !self.warp_applied {
            return false;
        }
        let Some(base) = self.warp_base.clone() else {
            return false;
        };
        // Colour adjustments are independent of the geometric warp.
        let adjustments = self.adjustments;
        self.restore_snapshot(base);
        self.adjustments = adjustments;
        self.warp_applied = false;
        self.update_dirty();
        true
    }

    pub fn warp_applied(&self) -> bool {
        self.warp_applied
    }

    /// Restore the source pixels and original dimensions while preserving all
    /// non-destructive adjustment values. This is intentionally not Reset All.
    pub fn restore_to_original_size(&mut self) {
        self.push_undo_snapshot(self.snapshot());
        self.image = self.original.clone();
        self.crop_source = self.original.clone();
        self.crop_spec = None;
        self.crop_render_options = crate::app::edit::crop::CropRenderOptions::default();
        self.invalidate_warp_history();
        self.preview_base = None;
        self.crop_preview_base = None;
        self.structural_edit_applied = false;
        self.update_dirty();
        self.trim_history();
    }

    pub fn has_structural_edits(&self) -> bool {
        self.structural_edit_applied
    }
}
