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
use resvg::{tiny_skia, usvg};
use std::path::Path;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, TryRecvError, channel};

type Tree = Arc<resvg::usvg::Tree>;
type Rendered = Option<(Tree, egui::ColorImage)>;

/// Extra pixels rendered around the visible area so that small pans do not
/// need a new render.
const PAN_MARGIN: u32 = 256;
/// Smaller margin after a zoom, where getting sharp quickly matters more.
const ZOOM_MARGIN: u32 = 64;
/// Upper bound on the threads that share one render.
const MAX_BANDS: usize = 8;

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
    pending: Option<(RenderKey, Receiver<Rendered>)>,
    /// Parsed document of the entry on screen, so zooming never re-reads or
    /// re-parses it, however large it is.
    tree: Option<(String, egui::TextureId, Tree)>,
    /// Last request that could not be rendered, so it is not retried forever.
    failed: Option<RenderKey>,
}

/// Grow the visible pixel span by the pan margin, clamped to the document and
/// to the largest texture the GPU accepts.
fn padded_span(start: u32, end: u32, full: u32, max_side: u32, margin: u32) -> (u32, u32) {
    let length = (end - start).min(max_side);
    let margin = margin.min((max_side - length) / 2);
    let start = start.saturating_sub(margin);
    let end = (start + length + margin * 2).min(full);
    (start, end)
}

/// True if `group` directly or indirectly (through plain groups) holds a shape
/// with no width or height, such as a straight horizontal or vertical line.
/// `resvg::render_node` silently draws nothing for those, so their parent has
/// to be drawn as a whole.
fn has_flat_path(group: &usvg::Group) -> bool {
    group.children().iter().any(|node| match node {
        usvg::Node::Group(child) => !child.should_isolate() && has_flat_path(child),
        _ => node.abs_layer_bounding_box().is_none(),
    })
}

/// Draw `group`, skipping everything outside `visible` (document units).
/// `resvg::render` processes every shape even when it is far off screen, which
/// dominates the cost of a zoomed-in view of a complex document.
fn draw_visible(
    group: &usvg::Group,
    visible: tiny_skia::Rect,
    transform: tiny_skia::Transform,
    pixmap: &mut tiny_skia::PixmapMut,
) {
    for node in group.children() {
        // A path's layer box leaves out its stroke, so cull by the stroked box.
        let bounds = match node {
            usvg::Node::Group(child) => child.abs_layer_bounding_box().map(|r| r.to_rect()),
            _ => node.abs_stroke_bounding_box(),
        };
        let Some(bounds) = bounds else {
            continue;
        };
        if bounds.right() < visible.left()
            || bounds.left() > visible.right()
            || bounds.bottom() < visible.top()
            || bounds.top() > visible.bottom()
        {
            continue;
        }
        match node {
            // A group without opacity, clip, mask, blend, or filter only
            // positions its children, so they can be culled one by one.
            usvg::Node::Group(child) if !child.should_isolate() && !has_flat_path(child) => {
                let transform = transform.pre_concat(child.transform());
                draw_visible(child, visible, transform, pixmap);
            }
            // `render_node` moves the node to the origin; undo that.
            _ => {
                if let Some(origin) = node.abs_layer_bounding_box() {
                    resvg::render_node(
                        node,
                        transform.pre_translate(origin.x(), origin.y()),
                        pixmap,
                    );
                }
            }
        }
    }
}

/// Render one horizontal band starting at pixel `(left, top)` into `data`.
fn render_band(
    tree: &usvg::Tree,
    scale: (f32, f32),
    left: u32,
    top: u32,
    width: u32,
    data: &mut [u8],
) -> Option<()> {
    let height = u32::try_from(data.len() / (width as usize * 4)).ok()?;
    let mut pixmap = tiny_skia::PixmapMut::from_bytes(data, width, height)?;
    let transform = tiny_skia::Transform::from_scale(scale.0, scale.1)
        .post_translate(-(left as f32), -(top as f32));
    // One pixel of slack keeps anti-aliased edges that touch the border.
    let visible = tiny_skia::Rect::from_ltrb(
        (left as f32 - 1.0) / scale.0,
        (top as f32 - 1.0) / scale.1,
        (left as f32 + width as f32 + 1.0) / scale.0,
        (top as f32 + height as f32 + 1.0) / scale.1,
    )?;
    if has_flat_path(tree.root()) {
        // The root can't be passed to `render_node`; draw the whole document.
        resvg::render(tree, transform, &mut pixmap);
    } else {
        draw_visible(tree.root(), visible, transform, &mut pixmap);
    }
    Some(())
}

/// Render one region of the document scaled to `full` pixels, split into
/// horizontal bands that are drawn in parallel.
fn render_region(
    tree: &usvg::Tree,
    full: [u32; 2],
    region: [u32; 4],
    bands: usize,
) -> Option<egui::ColorImage> {
    let [left, top, right, bottom] = region;
    let width = right.checked_sub(left)?;
    let height = bottom.checked_sub(top)?;
    let mut pixmap = tiny_skia::Pixmap::new(width, height)?;
    let scale = (
        full[0] as f32 / tree.size().width(),
        full[1] as f32 / tree.size().height(),
    );
    // Filters sample neighbouring pixels and would leave seams between bands.
    let bands = if tree.filters().is_empty() {
        bands.clamp(1, height as usize)
    } else {
        1
    };
    let rows = height.div_ceil(bands as u32);
    let row_bytes = width as usize * 4;
    std::thread::scope(|scope| {
        for (index, data) in pixmap
            .data_mut()
            .chunks_mut(row_bytes * rows as usize)
            .enumerate()
        {
            let band_top = top + index as u32 * rows;
            scope.spawn(move || render_band(tree, scale, left, band_top, width, data));
        }
    });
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
            self.svg_view.tree = None;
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

        // Wait for an animated zoom to settle: a render of an in-between size
        // would be obsolete on arrival and delay the one that is needed.
        let zooming = self.zoom_animation.is_some() || self.view_transform_animation.is_some();
        if !exact && !zooming && self.svg_view.pending.is_none() {
            let panning = self
                .svg_view
                .rendered
                .as_ref()
                .is_some_and(|(key, _)| key.image_id == image_id && key.full == full);
            let margin = if panning { PAN_MARGIN } else { ZOOM_MARGIN };
            let max_side = ctx.input(|input| input.max_texture_side).max(1) as u32;
            let start_x = (wanted.min.x * full[0] as f32).floor().max(0.0) as u32;
            let start_y = (wanted.min.y * full[1] as f32).floor().max(0.0) as u32;
            let end_x = ((wanted.max.x * full[0] as f32).ceil() as u32).min(full[0]);
            let end_y = ((wanted.max.y * full[1] as f32).ceil() as u32).min(full[1]);
            let (left, right) = padded_span(start_x, end_x, full[0], max_side, margin);
            let (top, bottom) = padded_span(start_y, end_y, full[1], max_side, margin);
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
        let cached = self
            .svg_view
            .tree
            .as_ref()
            .filter(|(id, base, _)| *id == key.image_id && *base == key.base)
            .map(|(_, _, tree)| Arc::clone(tree));
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let tree = cached.or_else(|| {
                let bytes = crate::app::loading::read_entry_bytes_cancellable(&entry, None).ok()?;
                crate::decoder::SvgDecoder::parse_tree(&bytes).ok()
            });
            let bands =
                std::thread::available_parallelism().map_or(1, |cores| cores.get().min(MAX_BANDS));
            let rendered = tree.and_then(|tree| {
                let image = render_region(&tree, full, region, bands)?;
                Some((tree, image))
            });
            let _ = sender.send(rendered);
            ctx.request_repaint();
        });
        self.svg_view.pending = Some((key, receiver));
    }

    fn receive_svg_render(&mut self, ctx: &egui::Context) {
        let Some((key, receiver)) = self.svg_view.pending.take() else {
            return;
        };
        match receiver.try_recv() {
            Ok(Some((tree, image))) => {
                self.svg_view.tree = Some((key.image_id.clone(), key.base, tree));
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
        let image = render_region(&parse(HALVES), [10_000, 10_000], [4_998, 0, 5_002, 2], 1)
            .expect("region should render");
        assert_eq!(image.resolution(), [4, 2]);
        assert_eq!(image.pixels()[1], egui::Color32::RED);
        assert_eq!(image.pixels()[2], egui::Color32::BLUE);
    }

    fn parse(bytes: &[u8]) -> Tree {
        crate::decoder::SvgDecoder::parse_tree(bytes).expect("valid SVG")
    }

    #[test]
    fn culled_and_banded_render_matches_a_plain_resvg_render() {
        // Nested transforms, a viewBox, strokes, group opacity, a clip path,
        // and a gradient: everything the culling walk has to position itself.
        let tree = parse(
            br##"<svg xmlns="http://www.w3.org/2000/svg" width="100" height="100" viewBox="10 10 200 200">
            <defs><clipPath id="c"><circle cx="110" cy="110" r="60"/></clipPath>
            <linearGradient id="g"><stop stop-color="#f00"/><stop offset="1" stop-color="#00f"/></linearGradient></defs>
            <g transform="translate(20 30) rotate(15)"><g transform="scale(1.5)">
                <rect x="30" y="20" width="60" height="40" fill="url(#g)" stroke="#000" stroke-width="6"/></g></g>
            <g opacity="0.5" transform="translate(40 0)"><circle cx="80" cy="120" r="40" fill="#0a0"/></g>
            <g clip-path="url(#c)"><path d="M0 0L210 210" stroke="#333" stroke-width="20"/></g>
            <rect x="-500" y="-500" width="20" height="20"/>
        </svg>"##,
        );
        let (full, region) = ([900, 900], [200, 250, 700, 650]);
        let mut expected = tiny_skia::Pixmap::new(500, 400).unwrap();
        let transform = tiny_skia::Transform::from_scale(9.0, 9.0).post_translate(-200.0, -250.0);
        resvg::render(&tree, transform, &mut expected.as_mut());
        let expected =
            egui::ColorImage::from_rgba_unmultiplied([500, 400], &expected.take_demultiplied());

        for bands in [1, 4] {
            let actual = render_region(&tree, full, region, bands).expect("region should render");
            // Allow anti-aliasing noise on a handful of edge pixels.
            let different = actual
                .pixels()
                .iter()
                .zip(expected.pixels())
                .filter(|(a, b)| {
                    a.to_array()
                        .iter()
                        .zip(b.to_array())
                        .any(|(a, b)| a.abs_diff(b) > 8)
                })
                .count();
            assert!(different < 200, "{bands} bands: {different} pixels differ");
        }
    }

    #[test]
    fn straight_lines_and_wide_strokes_are_not_culled() {
        let tree = parse(
            br##"<svg xmlns="http://www.w3.org/2000/svg" width="100" height="100">
            <line x1="20" x2="20" y1="10" y2="90" stroke="#f00" stroke-width="8"/>
            <g><path d="M50 60C50 40 60 30 80 30" fill="none" stroke="#f00" stroke-width="20"
                stroke-linecap="round"/></g>
        </svg>"##,
        );
        // A vertical line, then a region that only the outer half of a stroke reaches.
        for region in [[18, 40, 22, 44], [78, 22, 82, 26]] {
            let image = render_region(&tree, [100, 100], region, 1).expect("region should render");
            assert_eq!(image.pixels()[5], egui::Color32::RED, "{region:?}");
        }
    }

    #[test]
    fn padded_span_stays_inside_the_document_and_texture_limit() {
        assert_eq!(padded_span(0, 800, 800, 8192, PAN_MARGIN), (0, 800));
        assert_eq!(padded_span(1000, 1800, 5000, 8192, PAN_MARGIN), (744, 2056));
        let (start, end) = padded_span(1000, 3000, 5000, 2048, PAN_MARGIN);
        assert!(start <= 1000 && end >= 3000 && end - start <= 2048);
    }
}
