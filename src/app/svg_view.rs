//! Resolution-independent SVG display for the main view.
//!
//! The loader still produces the ordinary bitmap (the "rasterized" view), which
//! drives layout, zoom, editing, and caching. On top of that, this module
//! re-renders the visible part of the document at the exact on-screen pixel
//! size on a worker thread, so it stays sharp at any zoom level.

use crate::app::types::ViewerApp;
use crate::imaging::core::ImageFormat;
use crate::imaging::entry::ImageEntry;
use eframe::egui;
use resvg::tiny_skia;
use std::path::Path;
use std::sync::mpsc::{Receiver, TryRecvError, channel};

/// Extra pixels rendered around the visible area so that small pans do not
/// need a new render.
const PAN_MARGIN: u32 = 256;

#[derive(Clone, Debug, PartialEq)]
struct RenderKey {
    image_id: String,
    /// The bitmap being replaced. A reload of the same entry changes it.
    base: egui::TextureId,
    /// Size of the whole document on screen, in physical pixels.
    full: [u32; 2],
    /// Rendered part of `full`, as `[left, top, right, bottom]`.
    region: [u32; 4],
}

impl RenderKey {
    /// The rendered region as fractions of the whole document.
    fn normalized_region(&self) -> egui::Rect {
        let [width, height] = self.full.map(|side| side as f32);
        let [left, top, right, bottom] = self.region.map(|edge| edge as f32);
        egui::Rect::from_min_max(
            egui::pos2(left / width, top / height),
            egui::pos2(right / width, bottom / height),
        )
    }
}

#[derive(Default)]
pub(crate) struct SvgView {
    /// Entry the user asked to see as a plain bitmap.
    rasterized_id: Option<String>,
    rendered: Option<(RenderKey, egui::TextureHandle)>,
    pending: Option<(RenderKey, Receiver<Option<egui::ColorImage>>)>,
    /// Last request that could not be rendered, so it is not retried forever.
    failed: Option<RenderKey>,
}

/// Grow the visible pixel span by the pan margin, clamped to the document and
/// to the largest texture the GPU accepts.
fn padded_span(start: u32, end: u32, full: u32, max_side: u32) -> (u32, u32) {
    let length = (end - start).min(max_side);
    let margin = PAN_MARGIN.min((max_side - length) / 2);
    let start = start.saturating_sub(margin);
    let end = (start + length + margin * 2).min(full);
    (start, end)
}

/// Render one region of the document scaled to `full` pixels.
fn render_region(bytes: &[u8], full: [u32; 2], region: [u32; 4]) -> Option<egui::ColorImage> {
    let tree = crate::decoder::SvgDecoder::parse_tree(bytes).ok()?;
    let [left, top, right, bottom] = region;
    let width = right.checked_sub(left)?;
    let height = bottom.checked_sub(top)?;
    let mut pixmap = tiny_skia::Pixmap::new(width, height)?;
    let transform = tiny_skia::Transform::from_scale(
        full[0] as f32 / tree.size().width(),
        full[1] as f32 / tree.size().height(),
    )
    .post_translate(-(left as f32), -(top as f32));
    resvg::render(&tree, transform, &mut pixmap.as_mut());
    Some(egui::ColorImage::from_rgba_unmultiplied(
        [width as usize, height as usize],
        &pixmap.take_demultiplied(),
    ))
}

impl ViewerApp {
    pub(crate) fn current_entry_is_svg(&self) -> bool {
        let Some(entry) = self.image_entries.get(self.current_index) else {
            return false;
        };
        let name = match entry {
            ImageEntry::File(path) => path.as_path(),
            ImageEntry::Zip(item) => Path::new(&item.name),
            ImageEntry::S7z(item) => Path::new(&item.name),
            ImageEntry::Rar(item) => Path::new(&item.name),
        };
        name.extension()
            .and_then(|extension| extension.to_str())
            .and_then(ImageFormat::from_extension)
            == Some(ImageFormat::Svg)
    }

    pub(crate) fn current_svg_rasterized(&self) -> bool {
        self.svg_view.rasterized_id.is_some()
            && self.svg_view.rasterized_id == self.get_image_id(self.current_index)
    }

    /// Switch the current SVG between the vector and the bitmap view.
    pub(crate) fn toggle_svg_rasterized(&mut self) {
        self.svg_view.rasterized_id = if self.current_svg_rasterized() {
            None
        } else {
            self.get_image_id(self.current_index)
        };
    }

    /// Return the vector rendering to paint instead of the bitmap, together
    /// with its screen rectangle. `None` means "paint the bitmap": either this
    /// is not an SVG in vector mode, or no render covers the visible area yet.
    pub(crate) fn svg_vector_layer(
        &mut self,
        ctx: &egui::Context,
        base: egui::TextureId,
        image_rect: egui::Rect,
        clip_rect: egui::Rect,
    ) -> Option<(egui::TextureId, egui::Rect)> {
        if !self.current_entry_is_svg() || self.current_svg_rasterized() {
            self.svg_view.rendered = None;
            self.svg_view.pending = None;
            return None;
        }
        let image_id = self.get_image_id(self.current_index)?;
        self.receive_svg_render(ctx);

        let visible = image_rect.intersect(clip_rect);
        if !visible.is_positive() {
            return None;
        }
        let ppp = ctx.pixels_per_point();
        let full = [image_rect.width(), image_rect.height()]
            .map(|side| (side * ppp).round().max(1.0) as u32);
        // Visible part as fractions of the document.
        let wanted = egui::Rect::from_min_max(
            ((visible.min - image_rect.min) / image_rect.size()).to_pos2(),
            ((visible.max - image_rect.min) / image_rect.size()).to_pos2(),
        );

        // A render made for another zoom level is still shown, stretched, until
        // its replacement arrives.
        let usable = self.svg_view.rendered.as_ref().filter(|(key, _)| {
            key.image_id == image_id
                && key.base == base
                && key.normalized_region().expand(1e-3).contains_rect(wanted)
        });
        let exact = usable.is_some_and(|(key, _)| key.full == full);
        let layer = usable.map(|(key, texture)| {
            let region = key.normalized_region();
            let min = image_rect.min + region.min.to_vec2() * image_rect.size();
            let min = egui::pos2((min.x * ppp).round() / ppp, (min.y * ppp).round() / ppp);
            let size = region.size() * image_rect.size();
            (texture.id(), egui::Rect::from_min_size(min, size))
        });

        if !exact && self.svg_view.pending.is_none() {
            let max_side = ctx.input(|input| input.max_texture_side).max(1) as u32;
            let start_x = (wanted.min.x * full[0] as f32).floor().max(0.0) as u32;
            let start_y = (wanted.min.y * full[1] as f32).floor().max(0.0) as u32;
            let end_x = ((wanted.max.x * full[0] as f32).ceil() as u32).min(full[0]);
            let end_y = ((wanted.max.y * full[1] as f32).ceil() as u32).min(full[1]);
            let (left, right) = padded_span(start_x, end_x, full[0], max_side);
            let (top, bottom) = padded_span(start_y, end_y, full[1], max_side);
            self.start_svg_render(
                ctx,
                RenderKey {
                    image_id,
                    base,
                    full,
                    region: [left, top, right, bottom],
                },
            );
        }
        layer
    }

    fn start_svg_render(&mut self, ctx: &egui::Context, key: RenderKey) {
        if self.svg_view.failed.as_ref() == Some(&key) {
            return;
        }
        let Some(entry) = self.image_entries.get(self.current_index).cloned() else {
            return;
        };
        let (sender, receiver) = channel();
        let (full, region) = (key.full, key.region);
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let image = crate::app::loading::read_entry_bytes_cancellable(&entry, None)
                .ok()
                .and_then(|bytes| render_region(&bytes, full, region));
            let _ = sender.send(image);
            ctx.request_repaint();
        });
        self.svg_view.pending = Some((key, receiver));
    }

    fn receive_svg_render(&mut self, ctx: &egui::Context) {
        let Some((key, receiver)) = self.svg_view.pending.take() else {
            return;
        };
        match receiver.try_recv() {
            Ok(Some(image)) => {
                let texture =
                    ctx.load_texture("svg_vector_view", image, egui::TextureOptions::LINEAR);
                self.svg_view.rendered = Some((key, texture));
            }
            Err(TryRecvError::Empty) => self.svg_view.pending = Some((key, receiver)),
            Ok(None) | Err(TryRecvError::Disconnected) => self.svg_view.failed = Some(key),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const HALVES: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" width="10" height="10">
        <rect width="5" height="10" fill="#ff0000"/>
        <rect x="5" width="5" height="10" fill="#0000ff"/>
    </svg>"##;

    #[test]
    fn region_is_rendered_at_the_requested_zoom() {
        // A 1000x zoom keeps a hard edge, which an upscaled bitmap would blur.
        let image = render_region(HALVES, [10_000, 10_000], [4_998, 0, 5_002, 2])
            .expect("region should render");
        assert_eq!(image.resolution(), [4, 2]);
        assert_eq!(image.pixels()[1], egui::Color32::RED);
        assert_eq!(image.pixels()[2], egui::Color32::BLUE);
    }

    #[test]
    fn padded_span_stays_inside_the_document_and_texture_limit() {
        assert_eq!(padded_span(0, 800, 800, 8192), (0, 800));
        assert_eq!(padded_span(1000, 1800, 5000, 8192), (744, 2056));
        let (start, end) = padded_span(1000, 3000, 5000, 2048);
        assert!(start <= 1000 && end >= 3000 && end - start <= 2048);
    }
}
