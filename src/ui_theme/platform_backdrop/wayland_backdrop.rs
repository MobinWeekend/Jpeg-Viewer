//! Wayland compositor blur support.
//!
//! Borrow eframe/winit's existing Wayland display and surface. Prefer the
//! standardized `ext-background-effect-v1` protocol (COSMIC and Plasma 6.7+),
//! then fall back to KWin's legacy protocol for older Plasma releases.

use std::ffi::c_void;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Mutex, OnceLock};

use wayland_client::backend::{Backend, ObjectId};
use wayland_client::protocol::{wl_callback, wl_compositor, wl_region, wl_registry, wl_surface};
use wayland_client::{Connection, Dispatch, EventQueue, Proxy, QueueHandle, WEnum};
use wayland_protocols::ext::background_effect::v1::client::{
    ext_background_effect_manager_v1::ExtBackgroundEffectManagerV1,
    ext_background_effect_surface_v1::ExtBackgroundEffectSurfaceV1,
};
use wayland_protocols_plasma::blur::client::{
    org_kde_kwin_blur::OrgKdeKwinBlur, org_kde_kwin_blur_manager::OrgKdeKwinBlurManager,
};

static DISPLAY_PTR: AtomicUsize = AtomicUsize::new(0);
static SURFACE_PTR: AtomicUsize = AtomicUsize::new(0);
static BACKDROP: OnceLock<Mutex<Option<WaylandBackdrop>>> = OnceLock::new();

#[derive(Default)]
struct WaylandState {
    globals: Vec<(u32, String)>,
    blur_supported: bool,
}

impl WaylandState {
    fn global(&self, wanted: &str) -> Option<u32> {
        self.globals
            .iter()
            .find(|(_, interface)| interface == wanted)
            .map(|(name, _)| *name)
    }
}

/// KWin's legacy protocol, used by Plasma before 6.7.
struct KdeBlur {
    name: u32,
    manager: OrgKdeKwinBlurManager,
    effect: OrgKdeKwinBlur,
}

impl KdeBlur {
    fn release(self, surface: &wl_surface::WlSurface) {
        self.manager.unset(surface);
        self.effect.release();
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct BlurRegionRect {
    x: i32,
    y: i32,
    width: i32,
    height: i32,
    // Corner order: north-west, north-east, south-west, south-east.
    radii: [u32; 4],
}

struct WaylandBackdrop {
    connection: Connection,
    // Kept for the lifetime of the backdrop so that later capability and global
    // changes (compositor effect switched off or on) are still delivered.
    queue: EventQueue<WaylandState>,
    state: WaylandState,
    registry: wl_registry::WlRegistry,
    surface: wl_surface::WlSurface,
    /// Standard manager and the registry name it was bound from.
    manager: Option<(u32, ExtBackgroundEffectManagerV1)>,
    standard: Option<ExtBackgroundEffectSurfaceV1>,
    kde: Option<KdeBlur>,
    compositor: wl_compositor::WlCompositor,
    blur_enabled: bool,
    blur_region: Option<BlurRegionRect>,
}

impl WaylandBackdrop {
    fn new(display_ptr: *mut c_void, surface_ptr: *mut c_void) -> Option<Self> {
        if display_ptr.is_null() || surface_ptr.is_null() {
            return None;
        }

        // SAFETY: eframe owns the display for the native-window lifetime. This
        // guest backend shares it and does not disconnect it when dropped.
        let backend = unsafe { Backend::from_foreign_display(display_ptr.cast()) };
        let connection = Connection::from_backend(backend);
        let mut queue = connection.new_event_queue();
        let queue_handle = queue.handle();
        let registry = connection.display().get_registry(&queue_handle, ());
        let mut state = WaylandState::default();
        queue.roundtrip(&mut state).ok()?;

        let compositor = registry.bind::<wl_compositor::WlCompositor, _, _>(
            state.global("wl_compositor")?,
            1,
            &queue_handle,
            (),
        );
        // SAFETY: eframe supplied this live wl_surface from the same display.
        let surface_id = unsafe {
            ObjectId::from_ptr(wl_surface::WlSurface::interface(), surface_ptr.cast()).ok()?
        };
        let surface = wl_surface::WlSurface::from_id(&connection, surface_id).ok()?;

        let mut backdrop = Self {
            connection,
            queue,
            state,
            registry,
            surface,
            manager: None,
            standard: None,
            kde: None,
            compositor,
            blur_enabled: false,
            blur_region: None,
        };
        backdrop.sync_protocols();
        // Receive the standard manager's initial capabilities before deciding.
        backdrop.queue.roundtrip(&mut backdrop.state).ok()?;
        backdrop.sync_protocols();
        Some(backdrop)
    }

    /// Bring the protocol objects in line with what the compositor offers now.
    /// The standard protocol is preferred; KWin's legacy one is the fallback
    /// for Plasma releases before 6.7.
    fn sync_protocols(&mut self) {
        let queue_handle = self.queue.handle();

        let standard_global = self.state.global("ext_background_effect_manager_v1");
        if self.manager.as_ref().map(|(name, _)| *name) != standard_global {
            if let Some(effect) = self.standard.take() {
                effect.destroy();
            }
            if let Some((_, manager)) = self.manager.take() {
                manager.destroy();
            }
            self.state.blur_supported = false;
            self.manager = standard_global.map(|name| {
                let manager = self.registry.bind::<ExtBackgroundEffectManagerV1, _, _>(
                    name,
                    1,
                    &queue_handle,
                    (),
                );
                (name, manager)
            });
        }
        if self.standard.is_none()
            && self.state.blur_supported
            && let Some((_, manager)) = &self.manager
        {
            self.standard = Some(manager.get_background_effect(&self.surface, &queue_handle, ()));
        }

        let kde_global = if self.standard_usable() {
            None
        } else {
            self.state.global("org_kde_kwin_blur_manager")
        };
        if self.kde.as_ref().map(|kde| kde.name) != kde_global {
            if let Some(kde) = self.kde.take() {
                kde.release(&self.surface);
            }
            self.kde = kde_global.map(|name| {
                let manager =
                    self.registry
                        .bind::<OrgKdeKwinBlurManager, _, _>(name, 1, &queue_handle, ());
                let effect = manager.create(&self.surface, &queue_handle, ());
                KdeBlur {
                    name,
                    manager,
                    effect,
                }
            });
        }
    }

    fn standard_usable(&self) -> bool {
        self.standard.is_some() && self.state.blur_supported
    }

    fn available(&self) -> bool {
        self.standard_usable() || self.kde.is_some()
    }

    /// Process compositor announcements already read from the shared socket.
    fn poll(&mut self) {
        let before = (self.standard_usable(), self.kde.is_some());
        if self.queue.dispatch_pending(&mut self.state).is_err() {
            return;
        }
        self.sync_protocols();
        if before != (self.standard_usable(), self.kde.is_some()) {
            let _ = self.apply_blur_region();
        }
    }

    fn set_blur(&mut self, enabled: bool) -> Option<()> {
        if self.blur_enabled == enabled {
            return Some(());
        }
        self.blur_enabled = enabled;
        self.apply_blur_region()
    }

    fn set_blur_region(&mut self, region: Option<BlurRegionRect>) -> Option<()> {
        if self.blur_region == region {
            return Some(());
        }
        self.blur_region = region;
        self.apply_blur_region()
    }

    fn apply_blur_region(&self) -> Option<()> {
        // Without a region nothing is blurred, so the transparent margins never are.
        let active_region = if self.blur_enabled {
            self.blur_region
        } else {
            None
        };
        // A new region each time, built from additions only. COSMIC applies all
        // subtractions after all additions, whatever order they were sent in, so
        // clearing a reused region by subtracting would leave nothing to blur.
        // All coordinates are already clamped to a positive surface-local range.
        let region = active_region.map(|bounds| {
            let region = self.compositor.create_region(&self.queue.handle(), ());
            add_rounded_rect_region(&region, bounds);
            region
        });

        if let Some(effect) = &self.standard {
            effect.set_blur_region(region.as_ref());
        }
        if let Some(kde) = &self.kde {
            kde.effect.set_region(region.as_ref());
            kde.effect.commit();
        }
        // Both protocols copy the region when it is set.
        if let Some(region) = region {
            region.destroy();
        }
        // Let winit's next buffer commit apply the pending blur-region change.
        self.connection.flush().ok()?;
        Some(())
    }
}

pub fn initialize(display: *mut c_void, surface: *mut c_void) {
    DISPLAY_PTR.store(display as usize, Ordering::Relaxed);
    SURFACE_PTR.store(surface as usize, Ordering::Relaxed);
}

pub fn shutdown() {
    if let Some(lock) = BACKDROP.get() {
        if let Ok(mut backdrop) = lock.lock() {
            backdrop.take();
        }
    }
    DISPLAY_PTR.store(0, Ordering::Relaxed);
    SURFACE_PTR.store(0, Ordering::Relaxed);
}

pub fn set_enabled(enabled: bool) -> bool {
    let Some(mut backdrop) = BACKDROP.get_or_init(|| Mutex::new(None)).lock().ok() else {
        return false;
    };

    if enabled {
        if backdrop.is_none() {
            let display = DISPLAY_PTR.load(Ordering::Relaxed) as *mut c_void;
            let surface = SURFACE_PTR.load(Ordering::Relaxed) as *mut c_void;
            *backdrop = WaylandBackdrop::new(display, surface);
        }
        backdrop.as_mut().is_some_and(|backdrop| {
            backdrop.poll();
            backdrop.set_blur(true).is_some() && backdrop.available()
        })
    } else {
        if let Some(backdrop) = backdrop.as_mut() {
            let _ = backdrop.set_blur(false);
        }
        false
    }
}

/// Restrict compositor blur to the main rounded surface, leaving the native
/// window's transparent shadow margin unblurred.
pub fn set_blur_region(
    x: f32,
    y: f32,
    width: f32,
    height: f32,
    radii: [f32; 4],
    points_to_surface: f32,
) {
    let Some(mut backdrop) = BACKDROP.get_or_init(|| Mutex::new(None)).lock().ok() else {
        return;
    };
    let Some(backdrop) = backdrop.as_mut() else {
        return;
    };

    let scale = if points_to_surface.is_finite() {
        points_to_surface.clamp(0.1, 8.0)
    } else {
        1.0
    };
    let left = (x * scale).floor().clamp(0.0, 32_767.0) as i32;
    let top = (y * scale).floor().clamp(0.0, 32_767.0) as i32;
    let right = ((x + width) * scale).ceil().clamp(0.0, 32_767.0) as i32;
    let bottom = ((y + height) * scale).ceil().clamp(0.0, 32_767.0) as i32;
    if right <= left || bottom <= top {
        let _ = backdrop.set_blur_region(None);
        return;
    }

    let region_width = right - left;
    let region_height = bottom - top;
    let radii = radii.map(|radius| {
        if radius.is_finite() {
            (radius.max(0.0) * scale)
                .round()
                .clamp(0.0, (region_width.min(region_height) / 2) as f32) as u32
        } else {
            0
        }
    });
    let _ = backdrop.set_blur_region(Some(BlurRegionRect {
        x: left,
        y: top,
        width: region_width,
        height: region_height,
        radii,
    }));
}

fn corner_inset(radius: u32, row: u32) -> i32 {
    if radius == 0 || row >= radius {
        return 0;
    }
    let radius_f = radius as f32;
    let vertical = radius_f - (row as f32 + 0.5);
    let horizontal = (radius_f * radius_f - vertical * vertical).max(0.0).sqrt();
    (radius_f - horizontal).ceil().max(0.0) as i32
}

fn add_rounded_rect_region(region: &wl_region::WlRegion, bounds: BlurRegionRect) {
    if bounds.width <= 0 || bounds.height <= 0 {
        return;
    }

    let [north_west, north_east, south_west, south_east] = bounds.radii;
    let top_rows = north_west.max(north_east).min(bounds.height as u32);
    let bottom_rows = south_west.max(south_east).min(bounds.height as u32);
    let middle_start = top_rows.min(bounds.height as u32);
    let middle_end = (bounds.height as u32).saturating_sub(bottom_rows);

    if middle_end > middle_start {
        region.add(
            bounds.x,
            bounds.y + middle_start as i32,
            bounds.width,
            (middle_end - middle_start) as i32,
        );
    }

    // Describe the curved top and bottom edges as one-pixel-high spans. This
    // keeps the blur within the rounded parent frame rather than its square AABB.
    for row in 0..bounds.height as u32 {
        if row >= top_rows && row < middle_end {
            continue;
        }

        let mut left_inset = 0;
        let mut right_inset = 0;
        if row < north_west {
            left_inset = left_inset.max(corner_inset(north_west, row));
        }
        if row < north_east {
            right_inset = right_inset.max(corner_inset(north_east, row));
        }
        let from_bottom = bounds.height as u32 - 1 - row;
        if from_bottom < south_west {
            left_inset = left_inset.max(corner_inset(south_west, from_bottom));
        }
        if from_bottom < south_east {
            right_inset = right_inset.max(corner_inset(south_east, from_bottom));
        }

        let width = bounds.width - left_inset - right_inset;
        if width > 0 {
            region.add(bounds.x + left_inset, bounds.y + row as i32, width, 1);
        }
    }
}

impl Dispatch<wl_registry::WlRegistry, ()> for WaylandState {
    fn event(
        state: &mut Self,
        _proxy: &wl_registry::WlRegistry,
        event: wl_registry::Event,
        _data: &(),
        _connection: &Connection,
        _queue_handle: &QueueHandle<Self>,
    ) {
        match event {
            wl_registry::Event::Global {
                name, interface, ..
            } => state.globals.push((name, interface)),
            wl_registry::Event::GlobalRemove { name } => {
                state.globals.retain(|(global, _)| *global != name);
            }
            _ => {}
        }
    }
}

impl Dispatch<wl_callback::WlCallback, ()> for WaylandState {
    fn event(
        _state: &mut Self,
        _proxy: &wl_callback::WlCallback,
        _event: wl_callback::Event,
        _data: &(),
        _connection: &Connection,
        _queue_handle: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<wl_compositor::WlCompositor, ()> for WaylandState {
    fn event(
        _state: &mut Self,
        _proxy: &wl_compositor::WlCompositor,
        _event: wl_compositor::Event,
        _data: &(),
        _connection: &Connection,
        _queue_handle: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<wl_region::WlRegion, ()> for WaylandState {
    fn event(
        _state: &mut Self,
        _proxy: &wl_region::WlRegion,
        _event: wl_region::Event,
        _data: &(),
        _connection: &Connection,
        _queue_handle: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<ExtBackgroundEffectManagerV1, ()> for WaylandState {
    fn event(
        state: &mut Self,
        _proxy: &ExtBackgroundEffectManagerV1,
        event: wayland_protocols::ext::background_effect::v1::client::ext_background_effect_manager_v1::Event,
        _data: &(),
        _connection: &Connection,
        _queue_handle: &QueueHandle<Self>,
    ) {
        if let wayland_protocols::ext::background_effect::v1::client::ext_background_effect_manager_v1::Event::Capabilities { flags } = event {
            state.blur_supported = match flags {
                WEnum::Value(flags) => flags.bits() & 1 != 0,
                WEnum::Unknown(flags) => flags & 1 != 0,
            };
        }
    }
}

impl Dispatch<ExtBackgroundEffectSurfaceV1, ()> for WaylandState {
    fn event(
        _state: &mut Self,
        _proxy: &ExtBackgroundEffectSurfaceV1,
        _event: wayland_protocols::ext::background_effect::v1::client::ext_background_effect_surface_v1::Event,
        _data: &(),
        _connection: &Connection,
        _queue_handle: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<OrgKdeKwinBlurManager, ()> for WaylandState {
    fn event(
        _state: &mut Self,
        _proxy: &OrgKdeKwinBlurManager,
        _event: wayland_protocols_plasma::blur::client::org_kde_kwin_blur_manager::Event,
        _data: &(),
        _connection: &Connection,
        _queue_handle: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<OrgKdeKwinBlur, ()> for WaylandState {
    fn event(
        _state: &mut Self,
        _proxy: &OrgKdeKwinBlur,
        _event: wayland_protocols_plasma::blur::client::org_kde_kwin_blur::Event,
        _data: &(),
        _connection: &Connection,
        _queue_handle: &QueueHandle<Self>,
    ) {
    }
}

impl Drop for WaylandBackdrop {
    fn drop(&mut self) {
        if let Some(effect) = self.standard.take() {
            effect.destroy();
        }
        if let Some((_, manager)) = self.manager.take() {
            manager.destroy();
        }
        if let Some(kde) = self.kde.take() {
            kde.release(&self.surface);
        }
        let _ = self.connection.flush();
    }
}
