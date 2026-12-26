//! X11 compositor integration for the custom window frame.
//!
//! KWin exposes blur regions and external shadow tiles through window properties.
//! Other X11 compositors can still use the rounded X Shape region and their own
//! configured translucent-window blur/shadow behavior.

use std::cell::RefCell;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};

use x11rb::connection::Connection;
use x11rb::protocol::shape::{ConnectionExt as ShapeConnectionExt, SK, SO};
use x11rb::protocol::xproto::{
    AtomEnum, ClipOrdering, ConnectionExt as XprotoConnectionExt, CreateGCAux, ImageFormat,
    ImageOrder, Pixmap, PropMode, Rectangle, Window,
};
use x11rb::rust_connection::RustConnection;
use x11rb::wrapper::ConnectionExt as WrapperConnectionExt;

const KWIN_BLUR_PROPERTY: &[u8] = b"_KDE_NET_WM_BLUR_BEHIND_REGION";
const KWIN_SHADOW_PROPERTY: &[u8] = b"_KDE_NET_WM_SHADOW";
const SHADOW_MIN_EXTENT: u32 = 12;
const SHADOW_MAX_EXTENT: u32 = 64;
const SHADOW_MAX_OFFSET: i8 = 24;
const SHADOW_MAX_BLUR: u8 = 24;
const SHADOW_MAX_SPREAD: u8 = 24;

static MAIN_WINDOW: AtomicU32 = AtomicU32::new(0);
/// Stays true unless an X11 session is found to have no compositing manager.
static COMPOSITOR_AVAILABLE: AtomicBool = AtomicBool::new(true);

pub(super) fn compositor_available() -> bool {
    COMPOSITOR_AVAILABLE.load(Ordering::Relaxed)
}

/// A compositing manager announces itself by owning `_NET_WM_CM_S<screen>`.
fn detect_compositor() -> Option<bool> {
    let (connection, screen) = x11rb::connect(None).ok()?;
    let atom = intern_atom(&connection, format!("_NET_WM_CM_S{screen}").as_bytes())?;
    let owner = connection
        .get_selection_owner(atom)
        .ok()?
        .reply()
        .ok()?
        .owner;
    Some(owner != x11rb::NONE)
}

thread_local! {
    static EFFECTS: RefCell<Option<X11Effects>> = const { RefCell::new(None) };
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct ShadowStyle {
    offset: [i8; 2],
    blur: u8,
    spread: u8,
    color: [u8; 4],
}

impl From<super::NativeWindowShadowStyle> for ShadowStyle {
    fn from(style: super::NativeWindowShadowStyle) -> Self {
        Self {
            offset: style
                .offset
                .map(|value| value.clamp(-SHADOW_MAX_OFFSET, SHADOW_MAX_OFFSET)),
            blur: style.blur.min(SHADOW_MAX_BLUR),
            spread: style.spread.min(SHADOW_MAX_SPREAD),
            color: style.color,
        }
    }
}

impl ShadowStyle {
    fn sigma(self) -> f32 {
        (f32::from(self.blur) * 0.7).max(0.5)
    }

    fn extent(self) -> u32 {
        let offset = self.offset[0]
            .unsigned_abs()
            .max(self.offset[1].unsigned_abs());
        (self.sigma() * 3.0 + f32::from(self.spread) + f32::from(offset))
            .ceil()
            .clamp(SHADOW_MIN_EXTENT as f32, SHADOW_MAX_EXTENT as f32) as u32
    }
}

struct X11Effects {
    connection: RustConnection,
    window: Window,
    root: Window,
    blur_atom: u32,
    shadow_atom: u32,
    blur_supported: bool,
    shadow_supported: bool,
    blur_enabled: bool,
    last_blur_region: Option<Vec<u32>>,
    last_shape: Option<(u16, u16, [u32; 4])>,
    last_shadow: Option<([u8; 4], ShadowStyle)>,
    shadow_pixmaps: Vec<Pixmap>,
}

impl X11Effects {
    fn connect(window: Window) -> Option<Self> {
        let (connection, _) = x11rb::connect(None).ok()?;
        // A multi-screen X server may place the Winit window on a screen other
        // than screen 0. Ask the server for the window's actual root instead of
        // assuming the first screen owns its pixmaps and WM properties.
        let geometry = connection.get_geometry(window).ok()?.reply().ok()?;
        let root = geometry.root;
        let screen = connection
            .setup()
            .roots
            .iter()
            .find(|screen| screen.root == root)?;
        let blur_atom = intern_atom(&connection, KWIN_BLUR_PROPERTY)?;
        let shadow_atom = intern_atom(&connection, KWIN_SHADOW_PROPERTY)?;
        let blur_supported = root_announces_property(&connection, root, blur_atom);
        // KWin consumes _KDE_NET_WM_SHADOW directly from the window property;
        // unlike the blur region, it is not reliably listed in _NET_SUPPORTED.
        // Setting the private property on other WMs is harmless: they ignore it
        // and continue drawing their normal compositor-owned window shadow.
        let shadow_supported = connection
            .setup()
            .pixmap_formats
            .iter()
            .any(|format| format.depth == 32 && format.bits_per_pixel == 32)
            && screen.allowed_depths.iter().any(|depth| depth.depth == 32);

        Some(Self {
            connection,
            window,
            root,
            blur_atom,
            shadow_atom,
            blur_supported,
            shadow_supported,
            blur_enabled: false,
            last_blur_region: None,
            last_shape: None,
            last_shadow: None,
            shadow_pixmaps: Vec::new(),
        })
    }

    fn set_blur_enabled(&mut self, enabled: bool) -> bool {
        self.blur_enabled = enabled;
        if !enabled {
            let _ = self.connection.delete_property(self.window, self.blur_atom);
            self.last_blur_region = None;
            let _ = self.connection.flush();
        } else if let Some(region) = self.last_blur_region.clone() {
            self.write_blur_property(&region);
        }
        enabled && self.blur_supported
    }

    fn set_blur_region(
        &mut self,
        rect: eframe::egui::Rect,
        radii: [f32; 4],
        scale: f32,
        custom_frame_active: bool,
    ) {
        let scale = if scale.is_finite() {
            scale.clamp(0.1, 8.0)
        } else {
            1.0
        };
        let x = (rect.min.x * scale).floor().clamp(0.0, 32_767.0) as u32;
        let y = (rect.min.y * scale).floor().clamp(0.0, 32_767.0) as u32;
        let right = (rect.max.x * scale).ceil().clamp(0.0, 32_767.0) as u32;
        let bottom = (rect.max.y * scale).ceil().clamp(0.0, 32_767.0) as u32;
        let width = right.saturating_sub(x).min(u16::MAX as u32);
        let height = bottom.saturating_sub(y).min(u16::MAX as u32);
        if width == 0 || height == 0 {
            self.clear_blur_and_shape();
            return;
        }

        let radii = radii.map(|radius| {
            if radius.is_finite() {
                (radius.max(0.0) * scale)
                    .round()
                    .clamp(0.0, (width.min(height) / 2) as f32) as u32
            } else {
                0
            }
        });
        let region = rounded_rect_cardinals(x, y, width, height, radii);
        if self.blur_enabled
            && self.blur_supported
            && self.last_blur_region.as_ref() != Some(&region)
        {
            self.write_blur_property(&region);
        }
        if custom_frame_active {
            self.apply_shape(width as u16, height as u16, radii);
        } else {
            self.clear_shape();
        }
    }

    fn write_blur_property(&mut self, region: &[u32]) {
        if self.blur_supported {
            let _ = self.connection.change_property32(
                PropMode::REPLACE,
                self.window,
                self.blur_atom,
                AtomEnum::CARDINAL,
                region,
            );
            let _ = self.connection.flush();
            self.last_blur_region = Some(region.to_vec());
        }
    }

    fn clear_blur_and_shape(&mut self) {
        let _ = self.connection.delete_property(self.window, self.blur_atom);
        self.last_blur_region = None;
        self.clear_shape();
        let _ = self.connection.flush();
    }

    fn clear_shape(&mut self) {
        if self.last_shape.is_none() {
            return;
        }
        // ShapeMask with a null source removes the client bounding shape and
        // restores the full native window rectangle.
        if self
            .connection
            .shape_mask(SO::SET, SK::BOUNDING, self.window, 0, 0, 0_u32)
            .is_ok_and(|cookie| cookie.check().is_ok())
        {
            self.last_shape = None;
            let _ = self.connection.flush();
        }
    }

    fn apply_shape(&mut self, width: u16, height: u16, radii: [u32; 4]) {
        let key = (width, height, radii);
        if self.last_shape == Some(key) {
            return;
        }
        let rectangles = rounded_rectangles(width, height, radii);
        if self
            .connection
            .shape_rectangles(
                SO::SET,
                SK::BOUNDING,
                ClipOrdering::UNSORTED,
                self.window,
                0,
                0,
                &rectangles,
            )
            .is_ok()
        {
            let _ = self.connection.flush();
            self.last_shape = Some(key);
        }
    }

    fn set_shadow_enabled(
        &mut self,
        enabled: bool,
        corner_radii: [u8; 4],
        style: super::NativeWindowShadowStyle,
    ) -> bool {
        let style = ShadowStyle::from(style);
        if !enabled || style.color[3] == 0 {
            if self.shadow_supported {
                let _ = self
                    .connection
                    .delete_property(self.window, self.shadow_atom);
                let _ = self.connection.flush();
            }
            self.last_shadow = None;
            self.free_shadow_pixmaps();
            return false;
        }
        if !self.shadow_supported {
            return false;
        }
        if self.last_shadow == Some((corner_radii, style)) {
            return true;
        }

        let Some((new_pixmaps, property)) =
            create_shadow_pixmaps(&self.connection, self.root, corner_radii, style)
        else {
            return false;
        };
        if self
            .connection
            .change_property32(
                PropMode::REPLACE,
                self.window,
                self.shadow_atom,
                AtomEnum::CARDINAL,
                &property,
            )
            .is_err()
            || self.connection.flush().is_err()
        {
            for pixmap in new_pixmaps {
                let _ = self.connection.free_pixmap(pixmap);
            }
            return false;
        }

        // The property now references the new pixmaps. Synchronize before freeing
        // the old ones so KWin has observed the property replacement.
        if let Ok(cookie) = self.connection.get_input_focus() {
            let _ = cookie.reply();
        }
        self.free_shadow_pixmaps();
        self.shadow_pixmaps = new_pixmaps;
        self.last_shadow = Some((corner_radii, style));
        true
    }

    fn free_shadow_pixmaps(&mut self) {
        for pixmap in self.shadow_pixmaps.drain(..) {
            let _ = self.connection.free_pixmap(pixmap);
        }
        self.last_shadow = None;
    }

    fn shutdown(&mut self) {
        let _ = self.connection.delete_property(self.window, self.blur_atom);
        let _ = self
            .connection
            .delete_property(self.window, self.shadow_atom);
        let _ = self.connection.flush();
        if let Ok(cookie) = self.connection.get_input_focus() {
            let _ = cookie.reply();
        }
        self.free_shadow_pixmaps();
    }
}

pub(super) fn initialize(window: Window) {
    MAIN_WINDOW.store(window, Ordering::Relaxed);
    COMPOSITOR_AVAILABLE.store(detect_compositor().unwrap_or(true), Ordering::Relaxed);
    EFFECTS.with(|effects| {
        *effects.borrow_mut() = X11Effects::connect(window);
    });
}

pub(super) fn shutdown() {
    EFFECTS.with(|effects| {
        if let Some(mut effects) = effects.borrow_mut().take() {
            effects.shutdown();
        }
    });
    MAIN_WINDOW.store(0, Ordering::Relaxed);
}

pub(super) fn set_blur_enabled(enabled: bool) -> bool {
    EFFECTS.with(|effects| {
        effects
            .borrow_mut()
            .as_mut()
            .is_some_and(|effects| effects.set_blur_enabled(enabled))
    })
}

pub(super) fn set_blur_region(
    rect: eframe::egui::Rect,
    corner_radius: eframe::egui::CornerRadius,
    points_to_surface: f32,
    custom_frame_active: bool,
) {
    let radii = [
        corner_radius.nw as f32,
        corner_radius.ne as f32,
        corner_radius.sw as f32,
        corner_radius.se as f32,
    ];
    EFFECTS.with(|effects| {
        if let Some(effects) = effects.borrow_mut().as_mut() {
            effects.set_blur_region(rect, radii, points_to_surface, custom_frame_active);
        }
    });
}

pub(super) fn set_shadow_enabled(
    enabled: bool,
    corner_radii: [u8; 4],
    style: super::NativeWindowShadowStyle,
) -> bool {
    EFFECTS.with(|effects| {
        effects
            .borrow_mut()
            .as_mut()
            .is_some_and(|effects| effects.set_shadow_enabled(enabled, corner_radii, style))
    })
}

fn intern_atom(connection: &RustConnection, name: &[u8]) -> Option<u32> {
    connection
        .intern_atom(false, name)
        .ok()?
        .reply()
        .ok()
        .map(|reply| reply.atom)
}

fn root_announces_property(connection: &RustConnection, root: Window, atom: u32) -> bool {
    // KWin's X11 effects API announces blur support by installing a one-byte
    // property on the root window whose name and type are both the blur atom.
    // It is intentionally not added to _NET_SUPPORTED, despite the old source
    // comment saying it should be. Check that root announcement directly.
    let Ok(cookie) = connection.get_property(false, root, atom, atom, 0, 1) else {
        return false;
    };
    let Ok(reply) = cookie.reply() else {
        return false;
    };
    reply.format == 8 && !reply.value.is_empty()
}

fn rounded_rect_cardinals(x: u32, y: u32, width: u32, height: u32, radii: [u32; 4]) -> Vec<u32> {
    let rectangles = rounded_rectangles(width as u16, height as u16, radii);
    let mut values = Vec::with_capacity(rectangles.len() * 4);
    for rectangle in rectangles {
        values.extend_from_slice(&[
            x.saturating_add(rectangle.x.max(0) as u32),
            y.saturating_add(rectangle.y.max(0) as u32),
            u32::from(rectangle.width),
            u32::from(rectangle.height),
        ]);
    }
    values
}

fn rounded_rectangles(width: u16, height: u16, radii: [u32; 4]) -> Vec<Rectangle> {
    if width == 0 || height == 0 {
        return Vec::new();
    }
    let width_i = i32::from(width);
    let height_i = i32::from(height);
    let [nw, ne, sw, se] = radii.map(|radius| radius.min(u32::from(width.min(height) / 2)));
    let top_rows = nw.max(ne).min(height as u32) as i32;
    let bottom_rows = sw.max(se).min(height as u32) as i32;
    let middle_end = height_i - bottom_rows;
    let mut rectangles = Vec::new();
    if middle_end > top_rows {
        rectangles.push(Rectangle {
            x: 0,
            y: top_rows as i16,
            width,
            height: (middle_end - top_rows) as u16,
        });
    }
    for row in 0..height_i {
        if row >= top_rows && row < middle_end {
            continue;
        }
        let mut left = if row < nw as i32 {
            corner_inset(nw, row as u32)
        } else {
            0
        };
        let mut right = if row < ne as i32 {
            corner_inset(ne, row as u32)
        } else {
            0
        };
        let from_bottom = height_i - 1 - row;
        if from_bottom < sw as i32 {
            left = left.max(corner_inset(sw, from_bottom as u32));
        }
        if from_bottom < se as i32 {
            right = right.max(corner_inset(se, from_bottom as u32));
        }
        let span = width_i - left - right;
        if span > 0 {
            rectangles.push(Rectangle {
                x: left as i16,
                y: row as i16,
                width: span as u16,
                height: 1,
            });
        }
    }
    rectangles
}

fn corner_inset(radius: u32, row: u32) -> i32 {
    if radius == 0 || row >= radius {
        return 0;
    }
    let radius = radius as f32;
    let vertical = radius - (row as f32 + 0.5);
    let horizontal = (radius * radius - vertical * vertical).max(0.0).sqrt();
    (radius - horizontal).ceil().max(0.0) as i32
}

fn create_shadow_pixmaps(
    connection: &RustConnection,
    root: Window,
    radii: [u8; 4],
    style: ShadowStyle,
) -> Option<(Vec<Pixmap>, Vec<u32>)> {
    let extent = style.extent();
    let side = extent.checked_mul(2)? as u16;
    let depth32 = connection
        .setup()
        .pixmap_formats
        .iter()
        .any(|format| format.depth == 32 && format.bits_per_pixel == 32);
    if !depth32 {
        return None;
    }

    // KWin's X11 property order is top, top-right, right, bottom-right,
    // bottom, bottom-left, left, top-left.
    let image_order = connection.setup().image_byte_order;
    let tile_pixels = vec![
        edge_tile(1, side, Edge::Top, extent, style, image_order),
        corner_tile(side, radii[1], true, false, extent, style, image_order),
        edge_tile(side, 1, Edge::Right, extent, style, image_order),
        corner_tile(side, radii[3], true, true, extent, style, image_order),
        edge_tile(1, side, Edge::Bottom, extent, style, image_order),
        corner_tile(side, radii[2], false, true, extent, style, image_order),
        edge_tile(side, 1, Edge::Left, extent, style, image_order),
        corner_tile(side, radii[0], false, false, extent, style, image_order),
    ];

    let mut pixmaps = Vec::with_capacity(8);
    for (width, height, pixels) in tile_pixels {
        let pixmap = connection.generate_id().ok()?;
        if connection
            .create_pixmap(32, pixmap, root, width, height)
            .ok()?
            .check()
            .is_err()
        {
            for old in pixmaps {
                let _ = connection.free_pixmap(old);
            }
            return None;
        }
        let gc = connection.generate_id().ok()?;
        if connection
            .create_gc(gc, pixmap, &CreateGCAux::new())
            .ok()?
            .check()
            .is_err()
        {
            let _ = connection.free_pixmap(pixmap);
            for old in pixmaps {
                let _ = connection.free_pixmap(old);
            }
            return None;
        }
        let put_result = connection
            .put_image(
                ImageFormat::Z_PIXMAP,
                pixmap,
                gc,
                width,
                height,
                0,
                0,
                0,
                32,
                &pixels,
            )
            .ok()?
            .check();
        let _ = connection.free_gc(gc);
        if put_result.is_err() {
            let _ = connection.free_pixmap(pixmap);
            for old in pixmaps {
                let _ = connection.free_pixmap(old);
            }
            return None;
        }
        pixmaps.push(pixmap);
    }

    let offset_x = i32::from(style.offset[0]);
    let offset_y = i32::from(style.offset[1]);
    let extent_i = extent as i32;
    let pads = [
        (extent_i - offset_y).max(0),
        (extent_i + offset_x).max(0),
        (extent_i + offset_y).max(0),
        (extent_i - offset_x).max(0),
    ];
    let mut property = pixmaps.iter().map(|pixmap| *pixmap).collect::<Vec<_>>();
    property.extend(pads.into_iter().map(|value| value as u32));
    Some((pixmaps, property))
}

#[derive(Clone, Copy)]
enum Edge {
    Top,
    Right,
    Bottom,
    Left,
}

fn edge_tile(
    width: u16,
    height: u16,
    edge: Edge,
    extent: u32,
    style: ShadowStyle,
    image_order: ImageOrder,
) -> (u16, u16, Vec<u8>) {
    let surface_edge_x = extent as f32 - f32::from(style.offset[0]);
    let surface_edge_y = extent as f32 - f32::from(style.offset[1]);
    let bytes = tile_bytes(width, height, style, image_order, |x, y| {
        let distance = match edge {
            Edge::Top => surface_edge_y - (y as f32 + 0.5),
            Edge::Right => (x as f32 + 0.5) - surface_edge_x,
            Edge::Bottom => (y as f32 + 0.5) - surface_edge_y,
            Edge::Left => surface_edge_x - (x as f32 + 0.5),
        };
        if distance > 0.0 {
            shadow_alpha(distance, style)
        } else {
            0
        }
    });
    (width, height, bytes)
}

fn corner_tile(
    side: u16,
    radius: u8,
    flip_x: bool,
    flip_y: bool,
    extent: u32,
    style: ShadowStyle,
    image_order: ImageOrder,
) -> (u16, u16, Vec<u8>) {
    let radius = f32::from(radius);
    let surface_edge_x = extent as f32 - f32::from(style.offset[0]);
    let surface_edge_y = extent as f32 - f32::from(style.offset[1]);
    let bytes = tile_bytes(side, side, style, image_order, |x, y| {
        let inward_x = if flip_x {
            surface_edge_x - (x as f32 + 0.5)
        } else {
            x as f32 + 0.5 - surface_edge_x
        };
        let inward_y = if flip_y {
            surface_edge_y - (y as f32 + 0.5)
        } else {
            y as f32 + 0.5 - surface_edge_y
        };
        let distance = rounded_corner_signed_distance(inward_x, inward_y, radius);
        if distance > 0.0 {
            shadow_alpha(distance, style)
        } else {
            0
        }
    });
    (side, side, bytes)
}

fn tile_bytes(
    width: u16,
    height: u16,
    style: ShadowStyle,
    image_order: ImageOrder,
    mut alpha_at: impl FnMut(i32, i32) -> u8,
) -> Vec<u8> {
    let mut bytes = Vec::with_capacity(usize::from(width) * usize::from(height) * 4);
    for y in 0..i32::from(height) {
        for x in 0..i32::from(width) {
            let shadow_alpha = alpha_at(x, y);
            let alpha = (u16::from(shadow_alpha) * u16::from(style.color[3]) / 255) as u8;
            let red = (u16::from(style.color[0]) * u16::from(alpha) / 255) as u8;
            let green = (u16::from(style.color[1]) * u16::from(alpha) / 255) as u8;
            let blue = (u16::from(style.color[2]) * u16::from(alpha) / 255) as u8;
            // X11 ZPixmap byte order follows the server's image_byte_order.
            // The 32-bit pixel is 0xAARRGGBB with premultiplied color channels.
            if u8::from(image_order) == u8::from(ImageOrder::LSB_FIRST) {
                bytes.extend_from_slice(&[blue, green, red, alpha]);
            } else {
                bytes.extend_from_slice(&[alpha, red, green, blue]);
            }
        }
    }
    bytes
}

fn rounded_corner_signed_distance(inward_x: f32, inward_y: f32, radius: f32) -> f32 {
    let qx = radius - inward_x;
    let qy = radius - inward_y;
    qx.max(0.0).hypot(qy.max(0.0)) + qx.max(qy).min(0.0) - radius
}

fn shadow_alpha(distance: f32, style: ShadowStyle) -> u8 {
    let distance = (distance - f32::from(style.spread)).max(0.0);
    (255.0 * (-(distance * distance) / (2.0 * style.sigma() * style.sigma())).exp())
        .round()
        .clamp(0.0, 255.0) as u8
}
