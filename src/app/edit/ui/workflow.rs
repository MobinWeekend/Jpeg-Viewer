//! Edit session lifecycle, preview refresh, and save workflow.
use crate::app::edit::session::{
    ADJUSTMENT_PREVIEW_PIXELS, EditSession, save_image_safely_with_quality,
};
use crate::app::texture_mipmap;
use crate::app::types::ViewerApp;
use crate::decoder::decode_bytes;
use eframe::egui;
use image::RgbaImage;
use std::path::Path;

impl ViewerApp {
    pub fn start_editing(&mut self, ctx: &egui::Context) {
        if self.is_home_surface_active() {
            self.show_edit_menu = false;
            self.crop_tool_active = false;
            self.crop_drag_start_image = None;
            self.crop_selection = None;
            self.crop_drag_state = None;
            self.perspective_tool_active = false;
            self.perspective_drag_state = None;
            return;
        }
        if self.edit_session.is_some() {
            self.edit_output_format = self.last_export_format;
            self.show_edit_menu = !self.show_edit_menu;
            self.crop_tool_active = false;
            self.crop_drag_start_image = None;
            self.crop_drag_state = None;
            self.perspective_tool_active = false;
            self.perspective_drag_state = None;
            if self.show_edit_menu {
                self.refresh_adjustment_preview(ctx, false);
            } else {
                self.refresh_edit_texture(ctx);
            }
            return;
        }
        if self.slideshow_enabled {
            self.slideshow_enabled = false;
        }
        if self.is_loading() || self.is_gif || self.virtual_texture.is_some() {
            self.edit_status = Some(
                "Editing is available for fully loaded, non-animated raster images only.".into(),
            );
            self.show_edit_menu = true;
            return;
        }
        let Some(path) = self.current_image_path.clone() else {
            self.edit_status = Some(
                "This image has no directly writable file path (archive entries cannot be edited yet)."
                    .into(),
            );
            self.show_edit_menu = true;
            return;
        };
        let bytes = match crate::imaging::source_bytes::read_source_bytes(&path, None) {
            Ok(bytes) => bytes,
            Err(error) => {
                self.edit_status = Some(format!("Could not read source image: {error}"));
                self.show_edit_menu = true;
                return;
            }
        };
        let decoded = match decode_bytes(bytes.as_slice()) {
            Ok(decoded) => decoded,
            Err(error) => {
                self.edit_status = Some(format!(
                    "Could not decode source image for editing: {error}"
                ));
                self.show_edit_menu = true;
                return;
            }
        };
        let source_pixels = u64::from(decoded.width) * u64::from(decoded.height);
        if source_pixels > crate::app::edit::crop::MAX_EDIT_PIXELS {
            self.edit_status = Some(format!(
                "Editing is limited to 25 megapixels. This image has {:.1} megapixels.",
                source_pixels as f64 / 1_000_000.0
            ));
            self.show_edit_menu = true;
            return;
        }
        let Some(image) = RgbaImage::from_raw(decoded.width, decoded.height, decoded.data) else {
            self.edit_status = Some("Decoded image data had an invalid size.".into());
            self.show_edit_menu = true;
            return;
        };

        self.edit_output_format = self.last_export_format;
        self.crop_x = 0.0;
        self.crop_y = 0.0;
        self.crop_width = image.width() as f32;
        self.crop_height = image.height() as f32;
        self.resize_width = image.width();
        self.resize_height = image.height();
        self.crop_tool_active = false;
        self.crop_drag_start_image = None;
        self.crop_selection = None;
        self.crop_rotation_deg = 0.0;
        self.crop_aspect_ratio = None;
        self.crop_keep_original_ratio = false;
        self.crop_drag_state = None;
        self.perspective_tool_active = false;
        self.perspective_corners = None;
        self.perspective_drag_state = None;
        self.adjustment_gesture_active = false;
        self.edit_session = Some(EditSession::new(path, image));
        self.edit_status = Some(
            "Editing a working copy (25-megapixel limit). The source remains unchanged until you save.".into(),
        );
        self.show_edit_menu = true;
        // The viewer already has this image displayed. Rebuilding a full-resolution
        // ColorImage/texture here would temporarily duplicate hundreds of MB for
        // very large images, even though no edits have been applied yet.
    }

    /// Enter image-edit mode and activate the interactive crop selection tool.
    /// This is shared by the Edit panel and the desktop menu bar.
    pub fn start_crop_tool(&mut self, ctx: &egui::Context) {
        if self.is_home_surface_active() {
            return;
        }
        if self.edit_session.is_none() {
            self.start_editing(ctx);
        } else {
            self.show_edit_menu = true;
        }

        if self.edit_session.is_some() {
            self.sync_crop_ui_from_session();
            if self.crop_selection.is_none()
                && let Some((source_width, source_height)) = self
                    .edit_session
                    .as_ref()
                    .map(EditSession::crop_source_dimensions)
            {
                // Entering Crop starts with a ready-to-apply full-image rectangle.
                self.crop_x = 0.0;
                self.crop_y = 0.0;
                self.crop_width = source_width as f32;
                self.crop_height = source_height as f32;
                self.crop_rotation_deg = 0.0;
                self.crop_selection = Some([0.0, 0.0, source_width as f32, source_height as f32]);
            }
            self.crop_tool_active = true;
            self.crop_drag_start_image = None;
            self.crop_drag_state = None;
            self.perspective_tool_active = false;
            self.perspective_drag_state = None;
            self.edit_status = Some(
                "Crop mode: move the region, resize its handles, or drag the rotation handle."
                    .into(),
            );
            self.show_edit_menu = true;
            self.refresh_crop_source_texture(ctx);
            ctx.request_repaint();
        }
    }

    /// Keep the crop controls synchronized with the current stable crop source
    /// after restoring a crop/warp history state.
    pub(super) fn sync_crop_ui_from_session(&mut self) {
        let Some(session) = self.edit_session.as_ref() else {
            return;
        };
        let (source_width, source_height) = session.crop_source_dimensions();
        self.crop_x = 0.0;
        self.crop_y = 0.0;
        self.crop_width = source_width as f32;
        self.crop_height = source_height as f32;
        if let Some(spec) = session.crop_spec() {
            self.crop_x = spec.x;
            self.crop_y = spec.y;
            self.crop_width = spec.width;
            self.crop_height = spec.height;
            self.crop_rotation_deg = spec.rotation_deg;
            self.crop_selection = Some([spec.x, spec.y, spec.width, spec.height]);
            let options = session.crop_render_options();
            self.crop_allow_out_of_bounds = options.allow_out_of_bounds;
            self.crop_blurred_fill = options.blurred_fill;
            self.crop_background_blur_amount = options.blur_amount;
            self.crop_background_blur_opacity = options.blur_opacity.clamp(0.0, 1.0) * 100.0;
            self.crop_custom_background = egui::Color32::from_rgba_unmultiplied(
                options.background_color[0],
                options.background_color[1],
                options.background_color[2],
                options.background_color[3],
            );
            self.crop_background_preset = if options.background_color == [0, 0, 0, 255] {
                0
            } else if options.background_color == [255, 255, 255, 255] {
                1
            } else {
                2
            };
        } else {
            self.crop_rotation_deg = 0.0;
            self.crop_selection = None;
        }
    }

    /// Rotate the current image clockwise using the existing non-destructive edit session.
    /// If editing has not started yet, this opens a working copy first.
    pub fn rotate_current_clockwise(&mut self, ctx: &egui::Context) {
        self.rotate_current_image(ctx, true);
    }

    /// Rotate the current image counterclockwise using the existing non-destructive edit session.
    pub fn rotate_current_counterclockwise(&mut self, ctx: &egui::Context) {
        self.rotate_current_image(ctx, false);
    }

    pub(super) fn rotate_current_image(&mut self, ctx: &egui::Context, clockwise: bool) {
        if self.is_home_surface_active() {
            return;
        }
        if self.edit_session.is_none() {
            self.start_editing(ctx);
        }

        let Some(session) = self.edit_session.as_mut() else {
            // start_editing already reported why this image cannot be edited.
            return;
        };

        if clockwise {
            session.rotate_right();
        } else {
            session.rotate_left();
        }
        self.crop_selection = None;
        self.crop_rotation_deg = 0.0;
        self.crop_drag_start_image = None;
        self.crop_drag_state = None;
        self.perspective_tool_active = false;
        self.perspective_corners = None;
        self.perspective_drag_state = None;
        self.show_edit_menu = true;
        self.refresh_edit_texture(ctx);
    }

    pub(super) fn refresh_edit_texture(&mut self, ctx: &egui::Context) {
        let Some(session) = self.edit_session.as_ref() else {
            return;
        };
        let image = session.materialized_image();
        let width = image.width();
        let height = image.height();
        let rgba = std::sync::Arc::new(image.into_raw());
        let size = [width as usize, height as usize];
        let color = egui::ColorImage::from_rgba_unmultiplied(size, rgba.as_slice());
        let texture_options = self.get_texture_base_options();
        if let Some(texture) = self.texture.as_mut() {
            texture.set(color, texture_options);
        } else {
            self.texture = Some(ctx.load_texture("edited_working_copy", color, texture_options));
        }
        // An edited working copy is not the original file represented by the
        // current entry, so it must not be inserted into the image cache.
        self.texture_image_id = None;
        self.current_mipmap_state = if self.settings_manager.get().texture_filter == "mipmap" {
            Some(texture_mipmap::start_mipmap_upload(width, height, rgba))
        } else {
            None
        };
        self.virtual_texture = None;
        self.gif_animation = None;
        self.full_gif_source = None;
        self.is_gif = false;
        self.b_fit_to_window = true;
        self.image_rect = None;
        self.zoom = 1.0;
        self.pan = egui::Vec2::ZERO;
    }

    /// Show the stable crop source while the crop overlay is being edited.
    pub(super) fn refresh_crop_source_texture(&mut self, ctx: &egui::Context) {
        let Some(session) = self.edit_session.as_mut() else {
            return;
        };
        let image = session.crop_source_preview();
        let width = image.width();
        let height = image.height();
        let rgba = std::sync::Arc::new(image.into_raw());
        let size = [width as usize, height as usize];
        let color = egui::ColorImage::from_rgba_unmultiplied(size, rgba.as_slice());
        let texture_options = self.get_texture_base_options();
        if let Some(texture) = self.texture.as_mut() {
            texture.set(color, texture_options);
        } else {
            self.texture = Some(ctx.load_texture("crop_source_preview", color, texture_options));
        }
        self.texture_image_id = None;
        self.current_mipmap_state = if self.settings_manager.get().texture_filter == "mipmap" {
            Some(texture_mipmap::start_mipmap_upload(width, height, rgba))
        } else {
            None
        };
        self.virtual_texture = None;
        self.gif_animation = None;
        self.full_gif_source = None;
        self.is_gif = false;
        self.image_rect = None;
        self.b_fit_to_window = true;
        self.zoom = 1.0;
        self.pan = egui::Vec2::ZERO;
    }

    /// Refresh the crop-source canvas after a colour adjustment while preserving zoom.
    /// During slider drags, use a downsampled image with the same aspect ratio so the
    /// crop geometry remains aligned with the canvas and updates stay responsive.
    pub(super) fn refresh_crop_source_adjustment_preview(
        &mut self,
        ctx: &egui::Context,
        downsample: bool,
    ) {
        let old_size = self
            .texture
            .as_ref()
            .map(|texture| texture.resolution_vec2());
        let Some(session) = self.edit_session.as_mut() else {
            return;
        };
        let image = session.crop_source_preview_image(if downsample {
            ADJUSTMENT_PREVIEW_PIXELS
        } else {
            0
        });
        let new_size = egui::vec2(image.width() as f32, image.height() as f32);
        let width = image.width();
        let height = image.height();
        let rgba = std::sync::Arc::new(image.into_raw());
        let color = egui::ColorImage::from_rgba_unmultiplied(
            [width as usize, height as usize],
            rgba.as_slice(),
        );
        let texture_options = self.get_texture_base_options();
        if let Some(texture) = self.texture.as_mut() {
            texture.set(color, texture_options);
        } else {
            self.texture =
                Some(ctx.load_texture("crop_source_adjustment_preview", color, texture_options));
        }
        self.texture_image_id = None;
        self.current_mipmap_state =
            if !downsample && self.settings_manager.get().texture_filter == "mipmap" {
                Some(texture_mipmap::start_mipmap_upload(width, height, rgba))
            } else {
                None
            };
        self.virtual_texture = None;
        self.gif_animation = None;
        self.full_gif_source = None;
        self.is_gif = false;
        self.image_rect = None;

        if !self.b_fit_to_window
            && let Some(old_size) = old_size.filter(|size| size.x > 0.0 && size.y > 0.0)
        {
            let factor = old_size.x / new_size.x.max(1.0);
            self.zoom = (self.zoom * factor).clamp(0.005, 50.0);
            if factor > 0.0 {
                self.pan /= factor;
            }
        }
    }

    /// Refresh a slider preview without changing the on-screen image size.
    /// Slider dragging uses a downsampled preview; release restores full resolution.
    pub(super) fn refresh_adjustment_preview(&mut self, ctx: &egui::Context, downsample: bool) {
        let Some(session) = self.edit_session.as_mut() else {
            return;
        };
        let old_size = self
            .texture
            .as_ref()
            .map(|texture| texture.resolution_vec2());
        let image = if downsample {
            session.preview_image(ADJUSTMENT_PREVIEW_PIXELS)
        } else {
            session.materialized_image()
        };
        let new_size = egui::vec2(image.width() as f32, image.height() as f32);
        let width = image.width();
        let height = image.height();
        let rgba = std::sync::Arc::new(image.into_raw());
        let size = [width as usize, height as usize];
        let color = egui::ColorImage::from_rgba_unmultiplied(size, rgba.as_slice());
        let texture_options = self.get_texture_base_options();
        if let Some(texture) = self.texture.as_mut() {
            texture.set(color, texture_options);
        } else {
            self.texture = Some(ctx.load_texture("edited_working_copy", color, texture_options));
        }
        // Slider-drag previews are deliberately downsampled already, so a
        // second mip pyramid would be wasted work. Build it again on release,
        // when the full-resolution working image is restored.
        self.texture_image_id = None;
        self.current_mipmap_state =
            if !downsample && self.settings_manager.get().texture_filter == "mipmap" {
                Some(texture_mipmap::start_mipmap_upload(width, height, rgba))
            } else {
                None
            };
        self.virtual_texture = None;
        self.gif_animation = None;
        self.full_gif_source = None;
        self.is_gif = false;
        self.image_rect = None;

        if !self.b_fit_to_window
            && let Some(old_size) = old_size.filter(|size| size.x > 0.0 && size.y > 0.0)
        {
            let factor = old_size.x / new_size.x.max(1.0);
            self.zoom = (self.zoom * factor).clamp(0.005, 50.0);
            if factor > 0.0 {
                self.pan /= factor;
            }
        }
    }

    pub(super) fn restore_original_preview(&mut self, ctx: &egui::Context) {
        if let Some(session) = self.edit_session.take() {
            let width = session.original.width();
            let height = session.original.height();
            let rgba = std::sync::Arc::new(session.original.as_raw().clone());
            let size = [width as usize, height as usize];
            let color = egui::ColorImage::from_rgba_unmultiplied(size, rgba.as_slice());
            self.texture = Some(ctx.load_texture(
                "edit_cancel_restore",
                color,
                self.get_texture_base_options(),
            ));
            self.texture_image_id = self.get_image_id(self.current_index);
            self.current_mipmap_state = if self.settings_manager.get().texture_filter == "mipmap" {
                Some(texture_mipmap::start_mipmap_upload(width, height, rgba))
            } else {
                None
            };
            self.b_fit_to_window = true;
            self.image_rect = None;
            self.zoom = 1.0;
            self.pan = egui::Vec2::ZERO;
        }
        self.show_edit_menu = false;
        self.crop_tool_active = false;
        self.crop_drag_start_image = None;
        self.crop_selection = None;
        self.crop_rotation_deg = 0.0;
        self.crop_drag_state = None;
        self.perspective_tool_active = false;
        self.perspective_corners = None;
        self.perspective_drag_state = None;
        self.adjustment_gesture_active = false;
        self.confirm_discard_edits = false;
        self.confirm_overwrite_path = None;
    }

    /// Execute the same Reset All operation exposed by the edit sidebar.
    /// Keeping this in one place ensures a deferred Discard has identical reset
    /// semantics to pressing the Reset All button directly.
    pub(crate) fn reset_all_edits(&mut self, ctx: &egui::Context) {
        if let Some(session) = self.edit_session.as_mut() {
            session.reset();
        }
        if let Some(session) = self.edit_session.as_ref() {
            self.crop_x = 0.0;
            self.crop_y = 0.0;
            self.crop_width = session.original.width() as f32;
            self.crop_height = session.original.height() as f32;
            self.resize_width = session.original.width();
            self.resize_height = session.original.height();
        }
        self.crop_selection = None;
        self.crop_tool_active = false;
        self.crop_drag_state = None;
        self.perspective_tool_active = false;
        self.perspective_corners = None;
        self.perspective_drag_state = None;
        self.crop_rotation_deg = 0.0;
        self.refresh_edit_texture(ctx);
    }

    pub(super) fn save_edit_to(
        &mut self,
        ctx: &egui::Context,
        destination: &Path,
        overwrite: bool,
        is_save_as: bool,
    ) {
        let Some(output_image) = self
            .edit_session
            .as_ref()
            .map(EditSession::materialized_image)
        else {
            self.edit_status = Some("There is no active edit session.".into());
            return;
        };
        let is_copy = self
            .edit_session
            .as_ref()
            .is_some_and(|session| is_save_as && session.source_path.as_path() != destination);

        match save_image_safely_with_quality(
            &output_image,
            destination,
            overwrite,
            self.save_quality,
        ) {
            Ok(()) => {
                self.last_export_format = self.edit_output_format;
                let saved_path = destination.to_path_buf();
                if !is_copy {
                    if let Some(session) = self.edit_session.as_mut() {
                        session.mark_saved(output_image);
                    }
                    self.edit_status = Some(format!("Saved changes to {}.", saved_path.display()));
                } else {
                    self.edit_status = Some(format!(
                        "Saved a copy to {}. The original remains unchanged.",
                        saved_path.display()
                    ));
                }
                self.confirm_overwrite_path = None;
                self.overwrite_is_save_as = false;
                self.refresh_edit_texture(ctx);
                if let Some(status) = &self.edit_status {
                    crate::app::ui::notify(status.clone());
                }
                if self.pending_edit_change.is_some() {
                    self.continue_pending_edit_change(ctx);
                }
            }
            Err(error) => {
                // Keep the working copy and undo history intact on every failure.
                crate::app::ui::notify(format!("Could not save: {error}"));
                self.edit_status = Some(error);
                if self.pending_edit_change.is_some() && self.confirm_overwrite_path.is_none() {
                    self.confirm_pending_edit_change = true;
                }
            }
        }
    }

    pub(super) fn request_save_as(&mut self, ctx: &egui::Context) {
        let format = self.edit_output_format;
        let source_name = self
            .edit_session
            .as_ref()
            .and_then(|session| session.source_path.file_stem())
            .map(|name| format!("{}-edited.{}", name.to_string_lossy(), format.extension()))
            .unwrap_or_else(|| format!("edited.{}", format.extension()));
        let selected = rfd::FileDialog::new()
            .add_filter(format.label(), &[format.extension()])
            .set_file_name(source_name)
            .save_file();
        let Some(mut path) = selected else {
            if self.pending_edit_change.is_some() {
                self.confirm_pending_edit_change = true;
            }
            return;
        };
        if !path.extension().is_some_and(|extension| {
            extension
                .to_string_lossy()
                .eq_ignore_ascii_case(format.extension())
        }) {
            path.set_extension(format.extension());
        }
        if path.exists() {
            self.confirm_overwrite_path = Some(path);
            self.overwrite_is_save_as = true;
        } else {
            self.save_edit_to(ctx, &path, false, true);
        }
    }
}
