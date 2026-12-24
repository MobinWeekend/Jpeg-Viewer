//! Image transforms and adjustment-preview generation.
use super::adjustments::apply_adjustments;
use super::*;

impl EditSession {
    pub fn set_adjustments(&mut self, adjustments: ImageAdjustments) {
        self.adjustments = ImageAdjustments {
            brightness: adjustments.brightness.clamp(-100, 100),
            hue: adjustments.hue.clamp(-180, 180),
            saturation: adjustments.saturation.clamp(0, 200),
            contrast: adjustments.contrast.clamp(-100, 100),
            per_channel: adjustments.per_channel,
            brightness_rgb: adjustments.brightness_rgb.map(|v| v.clamp(-100, 100)),
            contrast_rgb: adjustments.contrast_rgb.map(|v| v.clamp(-100, 100)),
            curves: adjustments.curves,
        };
        self.update_dirty();
    }

    pub fn rotate_left(&mut self) {
        self.replace_image(image::imageops::rotate270(&*self.image));
    }

    pub fn rotate_right(&mut self) {
        self.replace_image(image::imageops::rotate90(&*self.image));
    }

    pub fn flip_horizontal(&mut self) {
        self.replace_image(image::imageops::flip_horizontal(&*self.image));
    }

    pub fn flip_vertical(&mut self) {
        self.replace_image(image::imageops::flip_vertical(&*self.image));
    }

    /// Resize the working copy. A resize establishes the new crop source, as
    /// requested, so subsequent crop sessions work on the resized pixels.
    pub fn resize(&mut self, width: u32, height: u32) -> Result<(), String> {
        if width == 0 || height == 0 {
            return Err("Image width and height must be greater than zero.".into());
        }
        let pixels = u64::from(width)
            .checked_mul(u64::from(height))
            .ok_or_else(|| "The requested dimensions are too large.".to_string())?;
        let bytes = pixels
            .checked_mul(4)
            .ok_or_else(|| "The requested image would exceed addressable memory.".to_string())?;
        if bytes > usize::MAX as u64 || pixels > crate::app::edit::crop::MAX_EDIT_PIXELS {
            return Err("The requested image exceeds the 25-megapixel editing limit.".into());
        }
        if self.image.dimensions() == (width, height) {
            return Ok(());
        }
        self.push_undo_snapshot(self.snapshot());
        let resized = image::imageops::resize(
            &*self.image,
            width,
            height,
            image::imageops::FilterType::Lanczos3,
        );
        let resized = Arc::new(resized);
        self.image = resized.clone();
        self.crop_source = resized;
        self.crop_spec = None;
        self.crop_render_options = crate::app::edit::crop::CropRenderOptions::default();
        self.invalidate_warp_history();
        self.preview_base = None;
        self.crop_preview_base = None;
        self.structural_edit_applied = true;
        self.update_dirty();
        self.trim_history();
        Ok(())
    }

    pub fn materialized_image(&self) -> RgbaImage {
        let mut image = (*self.image).clone();
        apply_adjustments(&mut image, self.adjustments);
        image
    }

    /// Build a lower-cost preview while a slider is being dragged. The geometry
    /// and aspect ratio stay unchanged, so the viewer can keep its zoom/pan.
    pub fn preview_image(&mut self, max_pixels: u64) -> RgbaImage {
        let cache_matches = self
            .preview_base
            .as_ref()
            .is_some_and(|(limit, _)| *limit == max_pixels);
        if !cache_matches {
            let pixels = u64::from(self.image.width()) * u64::from(self.image.height());
            let base = if max_pixels > 0 && pixels > max_pixels {
                let scale = (max_pixels as f64 / pixels as f64).sqrt();
                let width = ((f64::from(self.image.width()) * scale).round() as u32).max(1);
                let height = ((f64::from(self.image.height()) * scale).round() as u32).max(1);
                image::imageops::resize(
                    &*self.image,
                    width,
                    height,
                    image::imageops::FilterType::Triangle,
                )
            } else {
                (*self.image).clone()
            };
            self.preview_base = Some((max_pixels, base));
        }
        let mut image = self
            .preview_base
            .as_ref()
            .expect("preview cache initialized")
            .1
            .clone();
        apply_adjustments(&mut image, self.adjustments);
        image
    }
}
