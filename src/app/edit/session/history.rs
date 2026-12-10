//! Undo/redo snapshots, structural history, and dirty-state tracking.
use super::*;

impl EditSession {
    pub(super) fn snapshot(&self) -> EditSnapshot {
        EditSnapshot {
            image: self.crop_spec.is_none().then(|| self.image.clone()),
            crop_source: self.crop_source.clone(),
            crop_spec: self.crop_spec,
            crop_render_options: self.crop_render_options,
            adjustments: self.adjustments,
            structural_edit_applied: self.structural_edit_applied,
        }
    }

    pub(super) fn image_from_snapshot(snapshot: &EditSnapshot) -> Result<RgbaImage, String> {
        match snapshot.crop_spec {
            Some(spec) => crate::app::edit::crop::render_crop_with_options(
                &snapshot.crop_source,
                spec,
                snapshot.crop_render_options,
            ),
            None => Ok(snapshot
                .image
                .as_ref()
                .unwrap_or(&snapshot.crop_source)
                .as_ref()
                .clone()),
        }
    }

    pub(super) fn restore_snapshot(&mut self, snapshot: EditSnapshot) {
        self.image = Arc::new(
            Self::image_from_snapshot(&snapshot)
                .unwrap_or_else(|_| (*snapshot.crop_source).clone()),
        );
        self.crop_source = snapshot.crop_source;
        self.crop_spec = snapshot.crop_spec;
        self.crop_render_options = snapshot.crop_render_options;
        self.adjustments = snapshot.adjustments;
        self.structural_edit_applied = snapshot.structural_edit_applied;
        self.preview_base = None;
        self.crop_preview_base = None;
        self.update_dirty();
    }

    fn history_bytes(&self) -> usize {
        use std::collections::HashSet;
        let live = [
            Arc::as_ptr(&self.original) as usize,
            Arc::as_ptr(&self.image) as usize,
            Arc::as_ptr(&self.crop_source) as usize,
        ];
        let mut seen = HashSet::new();
        let mut total = 0_usize;
        let snapshots = self
            .undo
            .iter()
            .chain(self.redo.iter())
            .chain(self.warp_base.iter());
        for entry in snapshots {
            for image in entry
                .image
                .iter()
                .chain(std::iter::once(&entry.crop_source))
            {
                let pointer = Arc::as_ptr(image) as usize;
                if !live.contains(&pointer) && seen.insert(pointer) {
                    total = total.saturating_add(image.as_raw().len());
                }
            }
        }
        total
    }

    pub(super) fn trim_history(&mut self) {
        while self.undo.len() + self.redo.len() > MAX_HISTORY_STEPS
            || self.history_bytes() > MAX_HISTORY_BYTES
        {
            if !self.undo.is_empty() {
                self.undo.remove(0);
            } else if !self.redo.is_empty() {
                self.redo.remove(0);
            } else {
                // The dedicated warp snapshot is intentionally retained until
                // Undo Warp is used; it is the only full-resolution recovery
                // point for that operation.
                break;
            }
        }
    }

    pub(super) fn push_undo_snapshot(&mut self, snapshot: EditSnapshot) {
        self.undo.push(snapshot);
        self.redo.clear();
        self.trim_history();
    }

    pub fn record_current_state(&mut self) {
        if !self.warp_applied {
            self.push_undo_snapshot(self.snapshot());
        }
    }

    pub(super) fn invalidate_warp_history(&mut self) {
        self.warp_base = None;
        self.warp_applied = false;
    }

    pub(super) fn replace_image(&mut self, image: RgbaImage) {
        self.push_undo_snapshot(self.snapshot());
        let image = Arc::new(image);
        self.image = image.clone();
        self.crop_source = image;
        self.crop_spec = None;
        self.crop_render_options = crate::app::edit::crop::CropRenderOptions::default();
        self.invalidate_warp_history();
        self.preview_base = None;
        self.crop_preview_base = None;
        self.structural_edit_applied = true;
        self.update_dirty();
        self.trim_history();
    }

    pub fn undo(&mut self) -> bool {
        if self.warp_applied {
            return false;
        }
        let Some(previous) = self.undo.pop() else {
            return false;
        };
        self.redo.push(self.snapshot());
        self.invalidate_warp_history();
        self.restore_snapshot(previous);
        self.trim_history();
        true
    }

    pub fn redo(&mut self) -> bool {
        if self.warp_applied {
            return false;
        }
        let Some(next) = self.redo.pop() else {
            return false;
        };
        self.undo.push(self.snapshot());
        self.invalidate_warp_history();
        self.restore_snapshot(next);
        self.trim_history();
        true
    }

    pub fn can_undo(&self) -> bool {
        !self.warp_applied && !self.undo.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.warp_applied && !self.redo.is_empty()
    }

    pub fn reset(&mut self) {
        if self.dirty
            || self.structural_edit_applied
            || self.crop_spec.is_some()
            || self.warp_applied
        {
            self.image = self.original.clone();
            self.crop_source = self.original.clone();
            self.crop_spec = None;
            self.crop_render_options = crate::app::edit::crop::CropRenderOptions::default();
            self.preview_base = None;
            self.crop_preview_base = None;
            self.structural_edit_applied = false;
            self.adjustments = ImageAdjustments::default();
            self.undo.clear();
            self.redo.clear();
            self.invalidate_warp_history();
            self.update_dirty();
        }
    }

    /// Commit the successfully written output as the new source/original state.
    /// All structural edits and non-destructive adjustments are baked into the
    /// supplied image, so the editable session starts clean after saving.
    pub fn mark_saved(&mut self, image: image::RgbaImage) {
        let image = std::sync::Arc::new(image);
        self.image = image.clone();
        self.original = image.clone();
        self.crop_source = image;
        self.crop_spec = None;
        self.crop_render_options = crate::app::edit::crop::CropRenderOptions::default();
        self.preview_base = None;
        self.crop_preview_base = None;
        self.structural_edit_applied = false;
        self.warp_base = None;
        self.warp_applied = false;
        self.adjustments = super::ImageAdjustments::default();
        self.undo.clear();
        self.redo.clear();
        self.dirty = false;
    }

    pub(super) fn update_dirty(&mut self) {
        self.dirty =
            self.image.as_raw() != self.original.as_raw() || !self.adjustments.is_default();
    }
}
