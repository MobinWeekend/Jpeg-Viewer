//! Compositor-managed Wayland shadows.
//!
//! KWin's `org_kde_kwin_shadow` protocol keeps the shadow outside the client
//! surface. The application surface can therefore end at the visible frame,
//! while KWin draws and positions the shadow independently of window snapping.

use std::cell::RefCell;
use std::ffi::c_void;
use std::fs::File;
use std::io::Write;
use std::os::fd::{AsFd, FromRawFd};
use std::os::raw::c_char;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use wayland_client::backend::{Backend, ObjectId};
use wayland_client::protocol::{wl_buffer, wl_registry, wl_shm, wl_shm_pool, wl_surface};
use wayland_client::{Connection, Dispatch, EventQueue, Proxy, QueueHandle, WEnum};
use wayland_protocols_plasma::shadow::client::{
    org_kde_kwin_shadow::OrgKdeKwinShadow, org_kde_kwin_shadow_manager::OrgKdeKwinShadowManager,
};

const SHADOW_MIN_EXTENT: u32 = 12;
const SHADOW_MAX_EXTENT: u32 = 64;
const SHADOW_MAX_OFFSET: i8 = 24;
const SHADOW_MAX_BLUR: u8 = 24;
const SHADOW_MAX_SPREAD: u8 = 24;
const SHM_MFD_CLOEXEC: u32 = 0x0001;

static DISPLAY_PTR: AtomicUsize = AtomicUsize::new(0);
static SURFACE_PTR: AtomicUsize = AtomicUsize::new(0);
static SHADOW_INIT_ATTEMPTED: AtomicBool = AtomicBool::new(false);

// EventQueue is intentionally !Send in wayland-client. Keep the Wayland
// protocol objects on the UI/event-loop thread that owns the native window.
thread_local! {
    static SHADOW: RefCell<Option<WaylandShadow>> = const { RefCell::new(None) };
}

#[derive(Default)]
struct RegistryState {
    globals: Vec<(u32, String, u32)>,
    argb8888_available: bool,
}

struct BufferDescriptor {
    offset: i32,
    width: i32,
    height: i32,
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
                .map(|offset| offset.clamp(-SHADOW_MAX_OFFSET, SHADOW_MAX_OFFSET)),
            blur: style.blur.min(SHADOW_MAX_BLUR),
            spread: style.spread.min(SHADOW_MAX_SPREAD),
            color: style.color,
        }
    }
}

impl ShadowStyle {
    fn extent(self) -> u32 {
        let sigma = (f32::from(self.blur) * 0.7).max(0.5);
        let offset = self.offset[0]
            .unsigned_abs()
            .max(self.offset[1].unsigned_abs());
        (sigma * 3.0 + f32::from(self.spread) + f32::from(offset))
            .ceil()
            .clamp(SHADOW_MIN_EXTENT as f32, SHADOW_MAX_EXTENT as f32) as u32
    }

    fn sigma(self) -> f32 {
        (f32::from(self.blur) * 0.7).max(0.5)
    }
}

struct WaylandShadow {
    connection: Connection,
    queue: EventQueue<RegistryState>,
    manager: OrgKdeKwinShadowManager,
    shm: wl_shm::WlShm,
    surface: wl_surface::WlSurface,
    shadow: Option<OrgKdeKwinShadow>,
    shadow_committed: bool,
    buffers: Vec<wl_buffer::WlBuffer>,
    corner_radii: Option<[u8; 4]>,
    style: Option<ShadowStyle>,
}

impl WaylandShadow {
    fn new(display_ptr: *mut c_void, surface_ptr: *mut c_void) -> Option<Self> {
        if display_ptr.is_null() || surface_ptr.is_null() {
            return None;
        }

        // SAFETY: eframe owns this display for the native window's lifetime.
        // The helper shares it and never disconnects the foreign display.
        let backend = unsafe { Backend::from_foreign_display(display_ptr.cast()) };
        let connection = Connection::from_backend(backend);
        let mut queue = connection.new_event_queue();
        let qh = queue.handle();
        let registry = connection.display().get_registry(&qh, ());
        let mut state = RegistryState::default();
        queue.roundtrip(&mut state).ok()?;

        let shadow_manager_name = state
            .globals
            .iter()
            .find(|(_, interface, _)| interface == "org_kde_kwin_shadow_manager")
            .map(|(name, _, _)| *name)?;
        let shm_name = state
            .globals
            .iter()
            .find(|(_, interface, _)| interface == "wl_shm")
            .map(|(name, _, _)| *name)?;

        // The compositor shadow protocol's core requests are version 1.
        // Version 2 adds explicit destructors; keep v1 support for older KWin
        // releases and use manager.unset() when a v2 destructor is unavailable.
        let manager_version = state
            .globals
            .iter()
            .find(|(name, interface, _)| {
                *name == shadow_manager_name && interface == "org_kde_kwin_shadow_manager"
            })
            .map(|(_, _, version)| *version)?
            .min(2);
        let manager = registry.bind::<OrgKdeKwinShadowManager, _, _>(
            shadow_manager_name,
            manager_version,
            &qh,
            (),
        );
        let shm = registry.bind::<wl_shm::WlShm, _, _>(shm_name, 1, &qh, ());
        queue.roundtrip(&mut state).ok()?;
        if !state.argb8888_available {
            return None;
        }

        // SAFETY: the raw wl_surface pointer is borrowed from eframe's live
        // Wayland window and belongs to the same display connection.
        let surface_id = unsafe {
            ObjectId::from_ptr(wl_surface::WlSurface::interface(), surface_ptr.cast()).ok()?
        };
        let surface = wl_surface::WlSurface::from_id(&connection, surface_id).ok()?;

        Some(Self {
            connection,
            queue,
            manager,
            shm,
            surface,
            shadow: None,
            shadow_committed: false,
            buffers: Vec::new(),
            corner_radii: None,
            style: None,
        })
    }

    fn set_enabled(&mut self, enabled: bool, corner_radii: [u8; 4], style: ShadowStyle) -> bool {
        let extent = style.extent();
        // Keep the unmodified frame radii as the cache key. The generated tile
        // radii are extent-limited, but a user setting change must still invalidate
        // the cached shadow geometry even when two values currently cap to the same
        // tile radius.
        let requested_corner_radii = corner_radii;
        let tile_corner_radii =
            corner_radii.map(|radius| radius.min(extent.min(u8::MAX as u32) as u8));

        if !enabled {
            if self.shadow.is_some() {
                if self.manager.version() >= 2 {
                    if let Some(shadow) = self.shadow.take() {
                        // Version 2 can destroy the shadow immediately without
                        // committing unrelated state owned by winit.
                        shadow.destroy();
                    }
                } else {
                    // Version 1 has no child destructor. `create()` associates
                    // the object with the surface immediately, so always unset
                    // it when disabling, even if its first buffer commit failed.
                    self.manager.unset(&self.surface);
                    // Dropping the local proxy cannot destroy a v1 server-side
                    // resource, but it lets re-enabling create a fresh object.
                    drop(self.shadow.take());
                }
                self.shadow_committed = false;
                let _ = self.connection.flush();
            }
            return false;
        }

        if self.shadow.is_none() {
            let qh = self.queue.handle();
            self.shadow = Some(self.manager.create(&self.surface, &qh, ()));
            // KWin associates the surface at create(), not at commit(). The
            // committed flag remains false until the tile state is complete.
            self.shadow_committed = false;
        }

        let buffers_changed =
            shadow_buffers_changed(self.corner_radii, self.style, requested_corner_radii, style);
        if buffers_changed {
            let qh = self.queue.handle();
            let Some((new_buffers, pool)) =
                create_shadow_buffers(&self.shm, &qh, tile_corner_radii, style)
            else {
                return false;
            };
            self.buffers.extend(new_buffers);
            pool.destroy();
            self.corner_radii = Some(requested_corner_radii);
            self.style = Some(style);
        }

        if !self.shadow_committed || buffers_changed {
            if self.buffers.len() < 8 {
                return false;
            }
            let start = self.buffers.len() - 8;
            let tiles = &self.buffers[start..];
            let Some(shadow) = self.shadow.as_ref() else {
                return false;
            };
            shadow.attach_left(&tiles[0]);
            shadow.attach_top_left(&tiles[1]);
            shadow.attach_top(&tiles[2]);
            shadow.attach_top_right(&tiles[3]);
            shadow.attach_right(&tiles[4]);
            shadow.attach_bottom_right(&tiles[5]);
            shadow.attach_bottom(&tiles[6]);
            shadow.attach_bottom_left(&tiles[7]);
            let extent = f64::from(style.extent());
            let offset_x = f64::from(style.offset[0]);
            let offset_y = f64::from(style.offset[1]);
            shadow.set_left_offset(extent - offset_x);
            shadow.set_top_offset(extent - offset_y);
            shadow.set_right_offset(extent + offset_x);
            shadow.set_bottom_offset(extent + offset_y);
            shadow.commit();
            self.shadow_committed = true;
        }

        self.connection.flush().is_ok()
    }
}

pub fn initialize(display: *mut c_void, surface: *mut c_void) {
    DISPLAY_PTR.store(display as usize, Ordering::Relaxed);
    SURFACE_PTR.store(surface as usize, Ordering::Relaxed);
}

pub fn shutdown() {
    SHADOW.with(|shadow| {
        shadow.borrow_mut().take();
    });
    DISPLAY_PTR.store(0, Ordering::Relaxed);
    SURFACE_PTR.store(0, Ordering::Relaxed);
    SHADOW_INIT_ATTEMPTED.store(false, Ordering::Relaxed);
}

pub fn is_wayland_window() -> bool {
    DISPLAY_PTR.load(Ordering::Relaxed) != 0 && SURFACE_PTR.load(Ordering::Relaxed) != 0
}

pub fn set_enabled(
    enabled: bool,
    corner_radii: [u8; 4],
    style: super::NativeWindowShadowStyle,
) -> bool {
    let style = ShadowStyle::from(style);
    SHADOW.with(|slot| {
        let mut shadow = slot.borrow_mut();

        if !enabled {
            if let Some(shadow) = shadow.as_mut() {
                let _ = shadow.set_enabled(false, corner_radii, style);
            }
            return false;
        }

        if shadow.is_none() && !SHADOW_INIT_ATTEMPTED.swap(true, Ordering::Relaxed) {
            let display = DISPLAY_PTR.load(Ordering::Relaxed) as *mut c_void;
            let surface = SURFACE_PTR.load(Ordering::Relaxed) as *mut c_void;
            *shadow = WaylandShadow::new(display, surface);
        }

        let active = shadow
            .as_mut()
            .is_some_and(|shadow| shadow.set_enabled(true, corner_radii, style));
        active
    })
}

/// Return whether the Wayland corner tiles need rebuilding. Keep the requested
/// radii (rather than only extent-clamped radii) in the cache key so every
/// effective frame-radius change refreshes the compositor geometry.
fn shadow_buffers_changed(
    cached_radii: Option<[u8; 4]>,
    cached_style: Option<ShadowStyle>,
    requested_radii: [u8; 4],
    requested_style: ShadowStyle,
) -> bool {
    cached_radii != Some(requested_radii) || cached_style != Some(requested_style)
}

fn create_shadow_buffers(
    shm: &wl_shm::WlShm,
    qh: &QueueHandle<RegistryState>,
    radii: [u8; 4],
    style: ShadowStyle,
) -> Option<(Vec<wl_buffer::WlBuffer>, wl_shm_pool::WlShmPool)> {
    let extent = style.extent() as i32;
    let side = extent.checked_mul(2)?;
    let mut bytes = Vec::new();
    let mut descriptors = Vec::with_capacity(8);

    // Protocol order: left, top-left, top, top-right, right,
    // bottom-right, bottom, bottom-left.
    push_tile(&mut bytes, &mut descriptors, side, 1, |x, _| {
        let surface_edge = extent as f32 - f32::from(style.offset[0]);
        let inward_distance = x as f32 + 0.5 - surface_edge;
        // Shadow pixels must remain outside the client surface. Keep the
        // shadow tile's padding and its alpha mask on the same edge so offsets
        // cannot move shadow pixels underneath translucent app content.
        if inward_distance >= 0.0 {
            0
        } else {
            shadow_alpha(-inward_distance, style)
        }
    });
    push_corner_tile(
        &mut bytes,
        &mut descriptors,
        side,
        radii[0],
        false,
        false,
        style,
    );
    push_tile(&mut bytes, &mut descriptors, 1, side, |_, y| {
        let surface_edge = extent as f32 - f32::from(style.offset[1]);
        let inward_distance = y as f32 + 0.5 - surface_edge;
        if inward_distance >= 0.0 {
            0
        } else {
            shadow_alpha(-inward_distance, style)
        }
    });
    push_corner_tile(
        &mut bytes,
        &mut descriptors,
        side,
        radii[1],
        true,
        false,
        style,
    );
    push_tile(&mut bytes, &mut descriptors, side, 1, |x, _| {
        let surface_edge = extent as f32 - f32::from(style.offset[0]);
        let inward_distance = surface_edge - (x as f32 + 0.5);
        if inward_distance >= 0.0 {
            0
        } else {
            shadow_alpha(-inward_distance, style)
        }
    });
    push_corner_tile(
        &mut bytes,
        &mut descriptors,
        side,
        radii[3],
        true,
        true,
        style,
    );
    push_tile(&mut bytes, &mut descriptors, 1, side, |_, y| {
        let surface_edge = extent as f32 - f32::from(style.offset[1]);
        let inward_distance = surface_edge - (y as f32 + 0.5);
        if inward_distance >= 0.0 {
            0
        } else {
            shadow_alpha(-inward_distance, style)
        }
    });
    push_corner_tile(
        &mut bytes,
        &mut descriptors,
        side,
        radii[2],
        false,
        true,
        style,
    );

    let [red, green, blue, opacity] = style.color;
    for pixel in bytes.chunks_exact_mut(4) {
        let alpha = (u16::from(pixel[3]) * u16::from(opacity) / 255) as u8;
        pixel[0] = (u16::from(blue) * u16::from(alpha) / 255) as u8;
        pixel[1] = (u16::from(green) * u16::from(alpha) / 255) as u8;
        pixel[2] = (u16::from(red) * u16::from(alpha) / 255) as u8;
        pixel[3] = alpha;
    }

    let file = create_memfd(&bytes)?;
    let pool = shm.create_pool(file.as_fd(), bytes.len().try_into().ok()?, qh, ());
    let buffers = descriptors
        .iter()
        .map(|descriptor| {
            pool.create_buffer(
                descriptor.offset,
                descriptor.width,
                descriptor.height,
                descriptor.width * 4,
                wl_shm::Format::Argb8888,
                qh,
                (),
            )
        })
        .collect();
    Some((buffers, pool))
}

fn push_tile(
    bytes: &mut Vec<u8>,
    descriptors: &mut Vec<BufferDescriptor>,
    width: i32,
    height: i32,
    mut alpha_at: impl FnMut(i32, i32) -> u8,
) {
    let offset = bytes.len() as i32;
    for y in 0..height {
        for x in 0..width {
            // wl_shm ARGB8888 is BGRA byte order on little-endian Linux.
            let alpha = alpha_at(x, y);
            bytes.extend_from_slice(&[0, 0, 0, alpha]);
        }
    }
    descriptors.push(BufferDescriptor {
        offset,
        width,
        height,
    });
}

fn push_corner_tile(
    bytes: &mut Vec<u8>,
    descriptors: &mut Vec<BufferDescriptor>,
    side: i32,
    radius: u8,
    flip_x: bool,
    flip_y: bool,
    style: ShadowStyle,
) {
    let extent = style.extent() as f32;
    let radius = f32::from(radius);
    let surface_edge_x = extent - f32::from(style.offset[0]);
    let surface_edge_y = extent - f32::from(style.offset[1]);
    push_tile(bytes, descriptors, side, side, |x, y| {
        // Express both axes as distance inward from the actual client edge.
        // The compositor places each tile using the corresponding offset, so
        // the mask must use that exact same edge to avoid painting underneath
        // opaque portions of the client surface.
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

        // Signed distance to the rounded frame corner. Unlike clipping the
        // entire client-rectangle quadrant, this also shades the transparent
        // cutout between the rectangular Wayland surface corner and the
        // rounded visible frame. That makes the shadow follow (and wrap
        // around) the same quarter-circle as the frame itself.
        let distance = rounded_corner_signed_distance(inward_x, inward_y, radius);
        if distance <= 0.0 {
            0
        } else {
            shadow_alpha(distance, style)
        }
    });
}

/// Signed distance from a point in the corner tile to the rounded-rectangle
/// frame boundary. Negative values are inside the visible frame; positive
/// values are in the transparent corner cutout or outside the frame.
///
/// `inward_x` and `inward_y` are measured from the corresponding client-surface
/// edges, with positive values pointing into the window. This is the standard
/// rounded-box SDF in a single corner quadrant and works for zero-radius
/// (square) corners as well.
fn rounded_corner_signed_distance(inward_x: f32, inward_y: f32, radius: f32) -> f32 {
    let qx = radius - inward_x;
    let qy = radius - inward_y;
    let outside_x = qx.max(0.0);
    let outside_y = qy.max(0.0);
    let outside_distance = outside_x.hypot(outside_y);
    let inside_distance = qx.max(qy).min(0.0);
    outside_distance + inside_distance - radius
}

fn shadow_alpha(distance: f32, style: ShadowStyle) -> u8 {
    let sigma = style.sigma();
    let distance = (distance - f32::from(style.spread)).max(0.0);
    (255.0 * (-(distance * distance) / (2.0 * sigma * sigma)).exp())
        .round()
        .clamp(0.0, 255.0) as u8
}

fn create_memfd(bytes: &[u8]) -> Option<File> {
    // SAFETY: a static NUL-terminated name and valid flags are passed to memfd_create.
    let fd = unsafe {
        memfd_create(
            b"jpeg-viewer-window-shadow\0".as_ptr().cast(),
            SHM_MFD_CLOEXEC,
        )
    };
    if fd < 0 {
        return None;
    }
    // SAFETY: memfd_create returned a new owned file descriptor.
    let mut file = unsafe { File::from_raw_fd(fd) };
    file.write_all(bytes).ok()?;
    file.flush().ok()?;
    Some(file)
}

unsafe extern "C" {
    fn memfd_create(name: *const c_char, flags: u32) -> i32;
}

impl Dispatch<wl_registry::WlRegistry, ()> for RegistryState {
    fn event(
        state: &mut Self,
        _proxy: &wl_registry::WlRegistry,
        event: wl_registry::Event,
        _data: &(),
        _connection: &Connection,
        _queue_handle: &QueueHandle<Self>,
    ) {
        if let wl_registry::Event::Global {
            name,
            interface,
            version,
        } = event
        {
            state.globals.push((name, interface, version));
        }
    }
}

impl Dispatch<wl_shm::WlShm, ()> for RegistryState {
    fn event(
        state: &mut Self,
        _proxy: &wl_shm::WlShm,
        event: wl_shm::Event,
        _data: &(),
        _connection: &Connection,
        _queue_handle: &QueueHandle<Self>,
    ) {
        if let wl_shm::Event::Format { format } = event {
            state.argb8888_available |= matches!(format, WEnum::Value(wl_shm::Format::Argb8888));
        }
    }
}

impl Dispatch<wl_shm_pool::WlShmPool, ()> for RegistryState {
    fn event(
        _state: &mut Self,
        _proxy: &wl_shm_pool::WlShmPool,
        _event: wl_shm_pool::Event,
        _data: &(),
        _connection: &Connection,
        _queue_handle: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<wl_buffer::WlBuffer, ()> for RegistryState {
    fn event(
        _state: &mut Self,
        _proxy: &wl_buffer::WlBuffer,
        _event: wl_buffer::Event,
        _data: &(),
        _connection: &Connection,
        _queue_handle: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<OrgKdeKwinShadowManager, ()> for RegistryState {
    fn event(
        _state: &mut Self,
        _proxy: &OrgKdeKwinShadowManager,
        _event: wayland_protocols_plasma::shadow::client::org_kde_kwin_shadow_manager::Event,
        _data: &(),
        _connection: &Connection,
        _queue_handle: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<OrgKdeKwinShadow, ()> for RegistryState {
    fn event(
        _state: &mut Self,
        _proxy: &OrgKdeKwinShadow,
        _event: wayland_protocols_plasma::shadow::client::org_kde_kwin_shadow::Event,
        _data: &(),
        _connection: &Connection,
        _queue_handle: &QueueHandle<Self>,
    ) {
    }
}

impl Drop for WaylandShadow {
    fn drop(&mut self) {
        if self.shadow.is_some() {
            if self.manager.version() >= 2 {
                if let Some(shadow) = self.shadow.take() {
                    shadow.destroy();
                }
            } else {
                // Version 1 has no child/manager destructors. Detach any shadow
                // object created for this surface before dropping the guest
                // connection's local proxies.
                self.manager.unset(&self.surface);
                drop(self.shadow.take());
            }
        }
        if self.manager.version() >= 2 {
            self.manager.destroy();
        }
        let _ = self.connection.flush();
    }
}

#[cfg(test)]
mod tests {
    use super::{ShadowStyle, rounded_corner_signed_distance, shadow_buffers_changed};

    #[test]
    fn rounded_corner_shadow_follows_the_frame_arc() {
        let radius = 16.0;

        // A point in the transparent square cutout lies outside the rounded
        // frame and therefore receives shadow.
        assert!(rounded_corner_signed_distance(0.5, 0.5, radius) > 0.0);

        // A point exactly on the quarter-circle is on the frame boundary.
        let boundary = rounded_corner_signed_distance(0.0, radius, radius);
        assert!(boundary.abs() < f32::EPSILON);

        // Points beyond the curve toward the window interior are not shadowed.
        assert!(rounded_corner_signed_distance(radius, radius, radius) < 0.0);
        assert!(rounded_corner_signed_distance(24.0, 8.0, radius) < 0.0);

        // The shadow continues smoothly just outside both straight edges.
        assert!(rounded_corner_signed_distance(-1.0, radius, radius) > 0.0);
        assert!(rounded_corner_signed_distance(radius, -1.0, radius) > 0.0);
    }

    #[test]
    fn rounded_shadow_contour_moves_when_the_corner_radius_changes() {
        let point = (2.0, 2.0);
        assert!(rounded_corner_signed_distance(point.0, point.1, 12.0) > 0.0);
        assert!(rounded_corner_signed_distance(point.0, point.1, 4.0) < 0.0);
    }

    #[test]
    fn changing_the_frame_radius_invalidates_cached_shadow_tiles() {
        let style = ShadowStyle {
            offset: [0, 2],
            blur: 12,
            spread: 0,
            color: [0, 0, 0, 88],
        };
        assert!(!shadow_buffers_changed(
            Some([8, 8, 8, 8]),
            Some(style),
            [8, 8, 8, 8],
            style,
        ));
        assert!(shadow_buffers_changed(
            Some([8, 8, 8, 8]),
            Some(style),
            [12, 12, 12, 12],
            style,
        ));
        assert!(shadow_buffers_changed(
            Some([12, 12, 12, 12]),
            Some(style),
            [12, 12, 12, 12],
            ShadowStyle { blur: 14, ..style },
        ));
    }

    #[test]
    fn zero_radius_corner_is_square() {
        assert!(rounded_corner_signed_distance(-1.0, -1.0, 0.0) > 0.0);
        assert_eq!(rounded_corner_signed_distance(1.0, 1.0, 0.0), -1.0);
        assert_eq!(rounded_corner_signed_distance(0.0, 0.0, 0.0), 0.0);
    }
}
