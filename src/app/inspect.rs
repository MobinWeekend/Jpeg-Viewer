use crate::app::types::ViewerApp;
use eframe::egui;

impl ViewerApp {
    pub(crate) fn toggle_inspect_mode(&mut self, ctx: &egui::Context) {
        if self.is_home_surface_active() {
            return;
        }
        if self.inspect_mode {
            self.inspect_mode = false;
            self.inspect_texture = None;
            self.inspect_mipmap_state = None;
            self.inspect_source = None;
            self.inspect_source_path = None;
        } else {
            self.inspect_mode = true;
            self.inspect_channels = [true, true, true, true];
            self.inspect_picker.state = Default::default();
            self.prepare_inspect_source(ctx);
        }
        ctx.request_repaint();
    }

    pub(crate) fn prepare_inspect_source(&mut self, ctx: &egui::Context) {
        if self.is_home_surface_active() {
            self.inspect_mode = false;
            self.inspect_texture = None;
            self.inspect_mipmap_state = None;
            self.inspect_source = None;
            self.inspect_source_path = None;
            return;
        }
        let Some(path) = self.current_image_path.clone() else {
            self.edit_status = Some("Inspect requires an image with a readable file path.".into());
            self.inspect_mode = false;
            return;
        };
        // The current image loader retains one bounded CPU buffer for the
        // displayed image. Reuse it instead of reopening/decoding the source.
        let current_id = self.get_image_id(self.current_index);
        let retained = self
            .current_decoded_pixels
            .as_ref()
            .filter(|(image_id, _, _, _)| Some(image_id) == current_id.as_ref())
            .map(|(_, width, height, pixels)| (*width, *height, pixels.as_ref().clone()));

        let pixels = if let Some((width, height, pixels)) = retained {
            Some((width, height, pixels))
        } else {
            let decoded = crate::imaging::source_bytes::read_source_bytes(&path, None)
                .ok()
                .and_then(|bytes| crate::decoder::decode_bytes(bytes.as_slice()).ok());
            decoded.map(|decoded| (decoded.width, decoded.height, decoded.data))
        };
        let Some((width, height, pixels)) = pixels else {
            self.edit_status = Some("Could not decode image channels for Inspect.".into());
            self.inspect_mode = false;
            return;
        };
        let Some(source) = image::RgbaImage::from_raw(width, height, pixels) else {
            self.inspect_mode = false;
            return;
        };
        self.inspect_source = Some(source);
        self.inspect_source_path = Some(path);
        self.refresh_inspect_texture(ctx);
    }

    pub(crate) fn refresh_inspect_texture(&mut self, ctx: &egui::Context) {
        let Some(source) = self.inspect_source.as_ref() else {
            return;
        };
        let channels = self.inspect_channels;
        let enabled_count = channels.iter().filter(|enabled| **enabled).count();
        let only = channels.iter().position(|enabled| *enabled);
        let mut output = source.clone();
        for pixel in output.pixels_mut() {
            let original = [pixel[0], pixel[1], pixel[2], pixel[3]];
            if enabled_count == 1 {
                let index = only.unwrap_or(0);
                let value = original[index];
                if self.inspect_colorized && index < 3 {
                    pixel[0] = if index == 0 { value } else { 0 };
                    pixel[1] = if index == 1 { value } else { 0 };
                    pixel[2] = if index == 2 { value } else { 0 };
                    pixel[3] = 255;
                } else {
                    pixel[0] = value;
                    pixel[1] = value;
                    pixel[2] = value;
                    pixel[3] = 255;
                }
            } else {
                pixel[0] = if channels[0] { original[0] } else { 0 };
                pixel[1] = if channels[1] { original[1] } else { 0 };
                pixel[2] = if channels[2] { original[2] } else { 0 };
                pixel[3] = if channels[3] { original[3] } else { 255 };
            }
        }
        let width = output.width();
        let height = output.height();
        let rgba = std::sync::Arc::new(output.into_raw());
        let size = [width as usize, height as usize];
        let color = egui::ColorImage::from_rgba_unmultiplied(size, rgba.as_slice());
        let texture_options = self.get_texture_base_options();
        if let Some(texture) = self.inspect_texture.as_mut() {
            texture.set(color, texture_options);
        } else {
            self.inspect_texture =
                Some(ctx.load_texture("inspect_channels", color, texture_options));
        }
        self.inspect_mipmap_state = if self.settings_manager.get().texture_filter == "mipmap" {
            Some(super::texture_mipmap::start_mipmap_upload(
                width, height, rgba,
            ))
        } else {
            None
        };
    }
}
