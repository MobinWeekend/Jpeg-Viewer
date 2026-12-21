//! Progressive, CPU-prepared mipmaps for the Glow and WGPU renderers.
//!
//! Glow appends a small paint callback that fills additional levels of egui's
//! existing texture. WGPU instead builds a native multi-level texture, uploads
//! its base and mip levels in bounded per-frame chunks, then rebinds that texture
//! after the first mip is ready. Its sampler exposes each additional level only
//! after that level's upload completes. Virtual texture tiles use the same path.

use crate::app::types::LoadedImage;
use crate::imaging::entry::ImageEntry;
use eframe::{egui, egui_glow, glow};
use egui_wgpu::{self, wgpu};
use glow::HasContext as _;
use std::collections::HashSet;
#[cfg(any(debug_assertions, test))]
use std::collections::VecDeque;
#[cfg(debug_assertions)]
use std::sync::OnceLock;
use std::sync::atomic::{AtomicU8, AtomicUsize, Ordering};
use std::sync::mpsc::{self, Receiver, SyncSender, TryRecvError};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

/// Shared app-wide limit. Every visible texture and virtual tile consumes from
/// the same budget, so several callbacks cannot each upload a full allowance.
pub(crate) const MAX_MIP_UPLOAD_BYTES_PER_FRAME: usize = 4 * 1024 * 1024;

const BACKEND_DISABLED: u8 = 0;
const BACKEND_GLOW: u8 = 1;
const BACKEND_WGPU: u8 = 2;
static ACTIVE_BACKEND: AtomicU8 = AtomicU8::new(BACKEND_DISABLED);

/// Jobs are registered while the UI is being built and processed after all
/// visible image/tile shapes have been submitted, while eframe's WGPU renderer
/// is not holding its renderer lock.
struct WgpuMipmapJob {
    texture_id: egui::TextureId,
    state: SharedMipmapState,
    budget: MipUploadBudget,
    ctx: egui::Context,
}

static WGPU_FRAME_UPLOADS: Mutex<Vec<WgpuMipmapJob>> = Mutex::new(Vec::new());

#[cfg(any(debug_assertions, test))]
const PERFORMANCE_HISTORY_CAPACITY: usize = 120;
#[cfg(debug_assertions)]
const EVICTION_FREQUENCY_WINDOW: Duration = Duration::from_secs(60);

#[derive(Clone, Copy, Debug)]
enum MipmapTaskKind {
    Image,
    VirtualTile,
}

/// Snapshot of supplemental WGPU upload work performed by JPEG Viewer. These
/// counters intentionally exclude egui's own managed-texture uploads and GPU
/// work performed by the rest of the UI renderer. Collection is compiled out
/// completely when `debug_assertions` is disabled (for example `--release`).
#[cfg(debug_assertions)]
#[derive(Clone, Debug, Default)]
pub(crate) struct WgpuUploadPerformanceSnapshot {
    pub last_frame_upload_bytes: u64,
    pub last_frame_upload_calls: u64,
    pub average_frame_upload_bytes: u64,
    pub peak_frame_upload_bytes: u64,
    pub total_upload_bytes: u64,
    pub total_upload_calls: u64,
    pub image_mipmap_completed: u64,
    pub image_mipmap_failed: u64,
    pub last_image_mipmap_ms: Option<f64>,
    pub average_image_mipmap_ms: Option<f64>,
    pub tile_mipmap_completed: u64,
    pub tile_mipmap_failed: u64,
    pub last_tile_mipmap_ms: Option<f64>,
    pub average_tile_mipmap_ms: Option<f64>,
    pub p95_tile_mipmap_ms: Option<f64>,
    pub tile_requests: u64,
    pub tile_ready: u64,
    pub tile_failed: u64,
    pub last_tile_ready_ms: Option<f64>,
    pub average_tile_ready_ms: Option<f64>,
    pub p95_tile_ready_ms: Option<f64>,
    pub tile_evictions_total: u64,
    pub tile_evictions_last_minute: u64,
}

#[cfg(debug_assertions)]
#[derive(Default)]
struct WgpuUploadPerformance {
    frame_bytes: u64,
    frame_calls: u64,
    last_frame_bytes: u64,
    last_frame_calls: u64,
    frame_history: VecDeque<u64>,
    total_bytes: u64,
    total_calls: u64,
    image_mipmap_completed: u64,
    image_mipmap_failed: u64,
    image_mipmap_times_ms: VecDeque<f64>,
    tile_mipmap_completed: u64,
    tile_mipmap_failed: u64,
    tile_mipmap_times_ms: VecDeque<f64>,
    tile_requests: u64,
    tile_ready: u64,
    tile_failed: u64,
    tile_ready_times_ms: VecDeque<f64>,
    tile_evictions_total: u64,
    tile_eviction_events: VecDeque<(Instant, u64)>,
}

#[cfg(debug_assertions)]
static WGPU_UPLOAD_PERFORMANCE: OnceLock<Mutex<WgpuUploadPerformance>> = OnceLock::new();

#[cfg(debug_assertions)]
fn with_wgpu_performance<R>(f: impl FnOnce(&mut WgpuUploadPerformance) -> R) -> R {
    let metrics =
        WGPU_UPLOAD_PERFORMANCE.get_or_init(|| Mutex::new(WgpuUploadPerformance::default()));
    let mut metrics = metrics
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    f(&mut metrics)
}

#[cfg(any(debug_assertions, test))]
fn push_timing(history: &mut VecDeque<f64>, elapsed_ms: f64) {
    if !elapsed_ms.is_finite() || elapsed_ms < 0.0 {
        return;
    }
    history.push_back(elapsed_ms);
    while history.len() > PERFORMANCE_HISTORY_CAPACITY {
        history.pop_front();
    }
}

#[cfg(any(debug_assertions, test))]
fn timing_average(history: &VecDeque<f64>) -> Option<f64> {
    (!history.is_empty()).then(|| history.iter().sum::<f64>() / history.len() as f64)
}

#[cfg(any(debug_assertions, test))]
fn timing_percentile(history: &VecDeque<f64>, percentile: f64) -> Option<f64> {
    if history.is_empty() {
        return None;
    }
    let mut sorted = history.iter().copied().collect::<Vec<_>>();
    sorted.sort_by(f64::total_cmp);
    let index = ((sorted.len() - 1) as f64 * percentile.clamp(0.0, 1.0)).ceil() as usize;
    sorted.get(index).copied()
}

#[cfg(debug_assertions)]
fn begin_wgpu_upload_frame() {
    with_wgpu_performance(|metrics| {
        metrics.frame_bytes = 0;
        metrics.frame_calls = 0;
    });
}

#[cfg(debug_assertions)]
fn end_wgpu_upload_frame() {
    with_wgpu_performance(|metrics| {
        metrics.last_frame_bytes = metrics.frame_bytes;
        metrics.last_frame_calls = metrics.frame_calls;
        metrics.frame_history.push_back(metrics.frame_bytes);
        while metrics.frame_history.len() > PERFORMANCE_HISTORY_CAPACITY {
            metrics.frame_history.pop_front();
        }
    });
}

#[cfg(debug_assertions)]
fn record_wgpu_upload_bytes(bytes: usize) {
    if bytes == 0 {
        return;
    }
    with_wgpu_performance(|metrics| {
        let bytes = bytes as u64;
        metrics.frame_bytes = metrics.frame_bytes.saturating_add(bytes);
        metrics.frame_calls = metrics.frame_calls.saturating_add(1);
        metrics.total_bytes = metrics.total_bytes.saturating_add(bytes);
        metrics.total_calls = metrics.total_calls.saturating_add(1);
    });
}

#[cfg(debug_assertions)]
fn record_mipmap_completion(kind: MipmapTaskKind, elapsed: Duration, success: bool) {
    let elapsed_ms = elapsed.as_secs_f64() * 1_000.0;
    with_wgpu_performance(|metrics| match kind {
        MipmapTaskKind::Image => {
            if success {
                metrics.image_mipmap_completed = metrics.image_mipmap_completed.saturating_add(1);
                push_timing(&mut metrics.image_mipmap_times_ms, elapsed_ms);
            } else {
                metrics.image_mipmap_failed = metrics.image_mipmap_failed.saturating_add(1);
            }
        }
        MipmapTaskKind::VirtualTile => {
            if success {
                metrics.tile_mipmap_completed = metrics.tile_mipmap_completed.saturating_add(1);
                push_timing(&mut metrics.tile_mipmap_times_ms, elapsed_ms);
            } else {
                metrics.tile_mipmap_failed = metrics.tile_mipmap_failed.saturating_add(1);
            }
        }
    });
}

#[cfg(debug_assertions)]
pub(crate) fn record_virtual_tile_request() {
    with_wgpu_performance(|metrics| {
        metrics.tile_requests = metrics.tile_requests.saturating_add(1);
    });
}

#[cfg(debug_assertions)]
pub(crate) fn record_virtual_tile_ready(elapsed: Duration) {
    if ACTIVE_BACKEND.load(Ordering::Acquire) != BACKEND_WGPU {
        return;
    }
    with_wgpu_performance(|metrics| {
        metrics.tile_ready = metrics.tile_ready.saturating_add(1);
        push_timing(
            &mut metrics.tile_ready_times_ms,
            elapsed.as_secs_f64() * 1_000.0,
        );
    });
}

#[cfg(debug_assertions)]
pub(crate) fn record_virtual_tile_failed() {
    if ACTIVE_BACKEND.load(Ordering::Acquire) != BACKEND_WGPU {
        return;
    }
    with_wgpu_performance(|metrics| {
        metrics.tile_failed = metrics.tile_failed.saturating_add(1);
    });
}

#[cfg(debug_assertions)]
pub(crate) fn record_virtual_tile_evictions(count: usize) {
    if count == 0 || ACTIVE_BACKEND.load(Ordering::Acquire) != BACKEND_WGPU {
        return;
    }
    let count = count as u64;
    let now = Instant::now();
    with_wgpu_performance(|metrics| {
        while metrics
            .tile_eviction_events
            .front()
            .is_some_and(|(at, _)| now.saturating_duration_since(*at) > EVICTION_FREQUENCY_WINDOW)
        {
            metrics.tile_eviction_events.pop_front();
        }
        metrics.tile_evictions_total = metrics.tile_evictions_total.saturating_add(count);
        metrics.tile_eviction_events.push_back((now, count));
    });
}

#[cfg(debug_assertions)]
pub(crate) fn wgpu_upload_performance_snapshot() -> WgpuUploadPerformanceSnapshot {
    with_wgpu_performance(|metrics| {
        let now = Instant::now();
        while metrics
            .tile_eviction_events
            .front()
            .is_some_and(|(at, _)| now.saturating_duration_since(*at) > EVICTION_FREQUENCY_WINDOW)
        {
            metrics.tile_eviction_events.pop_front();
        }
        let average_frame_upload_bytes = if metrics.frame_history.is_empty() {
            0
        } else {
            metrics.frame_history.iter().sum::<u64>() / metrics.frame_history.len() as u64
        };
        let peak_frame_upload_bytes = metrics.frame_history.iter().copied().max().unwrap_or(0);
        WgpuUploadPerformanceSnapshot {
            last_frame_upload_bytes: metrics.last_frame_bytes,
            last_frame_upload_calls: metrics.last_frame_calls,
            average_frame_upload_bytes,
            peak_frame_upload_bytes,
            total_upload_bytes: metrics.total_bytes,
            total_upload_calls: metrics.total_calls,
            image_mipmap_completed: metrics.image_mipmap_completed,
            image_mipmap_failed: metrics.image_mipmap_failed,
            last_image_mipmap_ms: metrics.image_mipmap_times_ms.back().copied(),
            average_image_mipmap_ms: timing_average(&metrics.image_mipmap_times_ms),
            tile_mipmap_completed: metrics.tile_mipmap_completed,
            tile_mipmap_failed: metrics.tile_mipmap_failed,
            last_tile_mipmap_ms: metrics.tile_mipmap_times_ms.back().copied(),
            average_tile_mipmap_ms: timing_average(&metrics.tile_mipmap_times_ms),
            p95_tile_mipmap_ms: timing_percentile(&metrics.tile_mipmap_times_ms, 0.95),
            tile_requests: metrics.tile_requests,
            tile_ready: metrics.tile_ready,
            tile_failed: metrics.tile_failed,
            last_tile_ready_ms: metrics.tile_ready_times_ms.back().copied(),
            average_tile_ready_ms: timing_average(&metrics.tile_ready_times_ms),
            p95_tile_ready_ms: timing_percentile(&metrics.tile_ready_times_ms, 0.95),
            tile_evictions_total: metrics.tile_evictions_total,
            tile_evictions_last_minute: metrics
                .tile_eviction_events
                .iter()
                .fold(0_u64, |total, (_, count)| total.saturating_add(*count)),
        }
    })
}

/// Configure the progressive-mipmap implementation before the app is created.
pub(crate) fn set_mipmap_backend(renderer: &str) {
    let backend = match renderer {
        "glow" => BACKEND_GLOW,
        "wgpu" => BACKEND_WGPU,
        _ => BACKEND_DISABLED,
    };
    ACTIVE_BACKEND.store(backend, Ordering::Release);
    if backend != BACKEND_WGPU {
        // A failed WGPU startup can leave deferred jobs queued before the app
        // retries with Glow. They are no longer valid in that renderer session.
        WGPU_FRAME_UPLOADS
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clear();
    }
}

/// Whether virtual-tile residency must account for the original egui texture
/// plus a separate native WGPU mip texture while both are retained by eframe.
pub(crate) fn uses_wgpu_mipmap_textures() -> bool {
    ACTIVE_BACKEND.load(Ordering::Acquire) == BACKEND_WGPU
}

fn completed_state() -> SharedMipmapState {
    let (_sender, receiver) = mpsc::sync_channel(WORKER_CHANNEL_CAPACITY);
    let mut state = MipmapUploadState::new(receiver, 0, 0, None, MipmapTaskKind::Image, None);
    state.ready = true;
    Arc::new(Mutex::new(state))
}

const WORKER_CHANNEL_CAPACITY: usize = 1;
const REPAINT_WHEN_WAITING: Duration = Duration::from_millis(32);
const REPAINT_WHEN_UPLOADING: Duration = Duration::from_millis(16);

pub(crate) type MipUploadBudget = Arc<AtomicUsize>;
pub(crate) type SharedMipmapState = Arc<Mutex<MipmapUploadState>>;

struct MipLevel {
    level: i32,
    width: u32,
    height: u32,
    pixels: Arc<Vec<u8>>,
}

struct PendingMipLevel {
    mip: MipLevel,
    next_row: u32,
    allocated: bool,
}

struct WgpuMipTexture {
    texture: wgpu::Texture,
    mip_level_count: u32,
    base_next_row: u32,
}

/// State is shared between the app/cache and either renderer's progressive
/// upload path. The worker streams one mip level at a time; WGPU retains only
/// the source image until its base level has also been uploaded.
pub(crate) struct MipmapUploadState {
    receiver: Receiver<MipLevel>,
    pending: Option<PendingMipLevel>,
    last_uploaded_level: i32,
    ready: bool,
    width: u32,
    height: u32,
    wgpu_source: Option<Arc<Vec<u8>>>,
    wgpu_texture: Option<WgpuMipTexture>,
    /// Full native WGPU mip-chain allocation. Retained after upload completion
    /// because eframe's bind group keeps the native texture alive.
    wgpu_allocated_bytes: u64,
    wgpu_wait_for_base_texture: bool,
    #[cfg(debug_assertions)]
    task_kind: MipmapTaskKind,
    #[cfg(debug_assertions)]
    started_at: Option<Instant>,
    #[cfg(debug_assertions)]
    completion_recorded: bool,
}

impl MipmapUploadState {
    fn new(
        receiver: Receiver<MipLevel>,
        width: u32,
        height: u32,
        wgpu_source: Option<Arc<Vec<u8>>>,
        task_kind: MipmapTaskKind,
        started_at: Option<Instant>,
    ) -> Self {
        #[cfg(not(debug_assertions))]
        let _ = (task_kind, started_at);

        Self {
            receiver,
            pending: None,
            last_uploaded_level: 0,
            ready: false,
            width,
            height,
            wgpu_source,
            wgpu_texture: None,
            wgpu_allocated_bytes: 0,
            // eframe applies the egui texture delta after the app's first UI
            // pass. Wait one pass before replacing that managed texture with
            // the native WGPU texture, otherwise the initial delta overwrites it.
            wgpu_wait_for_base_texture: true,
            #[cfg(debug_assertions)]
            task_kind,
            #[cfg(debug_assertions)]
            started_at,
            #[cfg(debug_assertions)]
            completion_recorded: false,
        }
    }

    fn set_wgpu_source(&mut self, width: u32, height: u32, pixels: Arc<Vec<u8>>) {
        self.width = width;
        self.height = height;
        self.wgpu_source = Some(pixels);
    }

    pub(crate) fn is_ready(&self) -> bool {
        self.ready
    }

    #[cfg(debug_assertions)]
    fn estimated_additional_gpu_bytes(&self) -> u64 {
        if self.wgpu_allocated_bytes > 0 {
            return self.wgpu_allocated_bytes;
        }

        // Glow adds mip levels to the existing texture. Include a level as soon
        // as its storage is allocated, even while its rows are still uploading.
        let uploaded_level = self.last_uploaded_level.max(0) as u32;
        let pending_level = self
            .pending
            .as_ref()
            .filter(|pending| pending.allocated)
            .map(|pending| pending.mip.level.max(0) as u32)
            .unwrap_or(0);
        let last_allocated_level = uploaded_level.max(pending_level);
        (1..=last_allocated_level).fold(0_u64, |total, level| {
            let width = (self.width >> level).max(1) as u64;
            let height = (self.height >> level).max(1) as u64;
            total.saturating_add(width.saturating_mul(height).saturating_mul(4))
        })
    }
}

/// Estimated extra GPU memory held by a progressive mipmap chain. The base
/// egui texture is accounted for by its TextureHandle separately.
#[cfg(debug_assertions)]
pub(crate) fn estimated_additional_gpu_bytes(state: &SharedMipmapState) -> u64 {
    state
        .lock()
        .map(|state| state.estimated_additional_gpu_bytes())
        .unwrap_or(0)
}

fn rgba8_mip_chain_bytes(width: u32, height: u32) -> u64 {
    let mut width = width;
    let mut height = height;
    let mut total = 0_u64;
    loop {
        total = total.saturating_add(
            (width as u64)
                .saturating_mul(height as u64)
                .saturating_mul(4),
        );
        if width == 1 && height == 1 {
            break;
        }
        width = (width / 2).max(1);
        height = (height / 2).max(1);
    }
    total
}

/// Whether a mipmap task still has CPU preparation or GPU upload work pending.
pub(crate) fn is_mipmap_state_pending(state: &SharedMipmapState) -> bool {
    state.lock().map(|state| !state.is_ready()).unwrap_or(false)
}

/// Start preparing mip levels from pixels that are already decoded.
pub(crate) fn start_mipmap_upload(
    width: u32,
    height: u32,
    pixels: Arc<Vec<u8>>,
) -> SharedMipmapState {
    #[cfg(debug_assertions)]
    let started_at = (ACTIVE_BACKEND.load(Ordering::Acquire) == BACKEND_WGPU).then(Instant::now);
    #[cfg(not(debug_assertions))]
    let started_at = None;
    start_mipmap_upload_with_kind(width, height, pixels, MipmapTaskKind::Image, started_at)
}

pub(crate) fn start_virtual_tile_mipmap_upload(
    width: u32,
    height: u32,
    pixels: Arc<Vec<u8>>,
    requested_at: Option<Instant>,
) -> SharedMipmapState {
    start_mipmap_upload_with_kind(
        width,
        height,
        pixels,
        MipmapTaskKind::VirtualTile,
        requested_at,
    )
}

fn start_mipmap_upload_with_kind(
    width: u32,
    height: u32,
    pixels: Arc<Vec<u8>>,
    task_kind: MipmapTaskKind,
    started_at: Option<Instant>,
) -> SharedMipmapState {
    let backend = ACTIVE_BACKEND.load(Ordering::Acquire);
    if backend == BACKEND_DISABLED {
        return completed_state();
    }

    let (sender, receiver) = mpsc::sync_channel(WORKER_CHANNEL_CAPACITY);
    let wgpu_source = (backend == BACKEND_WGPU).then(|| Arc::clone(&pixels));
    let state = Arc::new(Mutex::new(MipmapUploadState::new(
        receiver,
        width,
        height,
        wgpu_source,
        task_kind,
        started_at,
    )));
    if let Err(error) = thread::Builder::new()
        .name("jpeg-viewer-mipmap".to_owned())
        .spawn(move || generate_mip_chain(width, height, pixels, sender))
    {
        eprintln!("Could not start mipmap preparation worker: {error}");
        finish_without_mipmaps(&state);
    }
    state
}

/// A preloaded texture intentionally does not retain a second full decoded
/// image in the GPU cache. When an idle cached-neighbour slot is available,
/// reopen and decode the source off-thread, then stream only its mip levels.
pub(crate) fn start_mipmap_upload_from_entry(
    entry: ImageEntry,
    virtual_texture_threshold: u32,
) -> SharedMipmapState {
    let backend = ACTIVE_BACKEND.load(Ordering::Acquire);
    if backend == BACKEND_DISABLED {
        return completed_state();
    }

    let (sender, receiver) = mpsc::sync_channel(WORKER_CHANNEL_CAPACITY);
    let state = Arc::new(Mutex::new(MipmapUploadState::new(
        receiver,
        0,
        0,
        None,
        MipmapTaskKind::Image,
        {
            #[cfg(debug_assertions)]
            {
                (backend == BACKEND_WGPU).then(Instant::now)
            }
            #[cfg(not(debug_assertions))]
            {
                None
            }
        },
    )));
    let worker_state = Arc::clone(&state);
    if let Err(error) = thread::Builder::new()
        .name("jpeg-viewer-mipmap-decode".to_owned())
        .spawn(move || {
            match crate::app::loading::load_entry_content(entry, virtual_texture_threshold, false) {
                Ok(LoadedImage::Static(image)) => {
                    let pixels = Arc::new(image.data);
                    if backend == BACKEND_WGPU {
                        if let Ok(mut state) = worker_state.lock() {
                            state.set_wgpu_source(image.width, image.height, Arc::clone(&pixels));
                        }
                    }
                    generate_mip_chain(image.width, image.height, pixels, sender);
                }
                // GIF and virtual-texture entries manage their own frame/tile
                // resources and must not create a full-image mip chain here.
                Ok(LoadedImage::Animated(_, _) | LoadedImage::VirtualPending(_, _, _)) => {}
                Err(error) => {
                    eprintln!("Could not prepare cached image mipmaps: {error}");
                }
            }
        })
    {
        eprintln!("Could not start cached-image mipmap worker: {error}");
        finish_without_mipmaps(&state);
    }
    state
}

#[cfg(debug_assertions)]
fn record_mipmap_state_finished(state: &mut MipmapUploadState, success: bool) {
    if state.completion_recorded || ACTIVE_BACKEND.load(Ordering::Acquire) != BACKEND_WGPU {
        return;
    }
    let Some(started_at) = state.started_at else {
        return;
    };
    state.completion_recorded = true;
    record_mipmap_completion(state.task_kind, started_at.elapsed(), success);
}

fn finish_without_mipmaps(state: &SharedMipmapState) {
    if let Ok(mut state) = state.lock() {
        #[cfg(debug_assertions)]
        record_mipmap_state_finished(&mut state, false);
        state.ready = true;
        state.wgpu_source = None;
        state.wgpu_texture = None;
        state.wgpu_allocated_bytes = 0;
        state.pending = None;
    }
}

fn generate_mip_chain(
    mut width: u32,
    mut height: u32,
    mut source: Arc<Vec<u8>>,
    sender: SyncSender<MipLevel>,
) {
    let mut level = 1_i32;
    let mut source_is_premultiplied = false;
    while width > 1 || height > 1 {
        let Some((next_width, next_height, next_pixels)) = downsample_rgba_egui_premultiplied(
            width,
            height,
            source.as_slice(),
            source_is_premultiplied,
        ) else {
            eprintln!("Skipping mipmap generation because the decoded RGBA buffer is invalid");
            return;
        };
        let next_pixels = Arc::new(next_pixels);
        let mip = MipLevel {
            level,
            width: next_width,
            height: next_height,
            pixels: Arc::clone(&next_pixels),
        };
        if sender.send(mip).is_err() {
            // The cache entry/texture was evicted or replaced; stop promptly.
            return;
        }
        source = next_pixels;
        source_is_premultiplied = true;
        width = next_width;
        height = next_height;
        level += 1;
    }
}

/// Generate one conventional floor-halved mip level in the same representation
/// egui uploads: gamma-encoded, premultiplied RGBA8. The first source level is
/// ordinary decoded RGBA and is converted with Color32's exact premultiplication;
/// subsequent levels are already premultiplied. This is important because egui's
/// Glow renderer uploads ColorImage::pixels directly as premultiplied Color32.
fn downsample_rgba_egui_premultiplied(
    source_width: u32,
    source_height: u32,
    source: &[u8],
    source_is_premultiplied: bool,
) -> Option<(u32, u32, Vec<u8>)> {
    if source_width == 0 || source_height == 0 {
        return None;
    }
    let expected = (source_width as usize)
        .checked_mul(source_height as usize)?
        .checked_mul(4)?;
    if source.len() != expected {
        return None;
    }

    let width = (source_width / 2).max(1);
    let height = (source_height / 2).max(1);
    let output_len = (width as usize)
        .checked_mul(height as usize)?
        .checked_mul(4)?;
    let mut output = vec![0_u8; output_len];

    for y in 0..height {
        let y0 = (y as u64 * source_height as u64 / height as u64) as u32;
        let y1 = (((y + 1) as u64 * source_height as u64 / height as u64) as u32)
            .max(y0 + 1)
            .min(source_height);
        for x in 0..width {
            let x0 = (x as u64 * source_width as u64 / width as u64) as u32;
            let x1 = (((x + 1) as u64 * source_width as u64 / width as u64) as u32)
                .max(x0 + 1)
                .min(source_width);

            let mut channel_sums = [0_u64; 4];
            let mut samples = 0_u64;
            for source_y in y0..y1 {
                for source_x in x0..x1 {
                    let offset =
                        ((source_y as usize * source_width as usize) + source_x as usize) * 4;
                    let rgba = if source_is_premultiplied {
                        [
                            source[offset],
                            source[offset + 1],
                            source[offset + 2],
                            source[offset + 3],
                        ]
                    } else {
                        egui::Color32::from_rgba_unmultiplied(
                            source[offset],
                            source[offset + 1],
                            source[offset + 2],
                            source[offset + 3],
                        )
                        .to_array()
                    };
                    for (sum, channel) in channel_sums.iter_mut().zip(rgba) {
                        *sum += u64::from(channel);
                    }
                    samples += 1;
                }
            }

            let target = ((y as usize * width as usize) + x as usize) * 4;
            for (channel, sum) in channel_sums.into_iter().enumerate() {
                output[target + channel] = ((sum + samples / 2) / samples) as u8;
            }
        }
    }

    Some((width, height, output))
}

/// Register progressive uploads for the visible texture. Glow uploads directly
/// into egui's texture from a paint callback. WGPU jobs are deferred until the
/// end of the app UI pass so the renderer's texture table can be safely updated.
pub(crate) fn append_mipmap_upload_callback(
    painter: &egui::Painter,
    rect: egui::Rect,
    texture_id: egui::TextureId,
    state: SharedMipmapState,
    budget: MipUploadBudget,
    ctx: egui::Context,
) {
    let still_working = state.lock().map(|state| !state.is_ready()).unwrap_or(false);
    if !still_working || !rect.is_positive() {
        return;
    }

    match ACTIVE_BACKEND.load(Ordering::Acquire) {
        BACKEND_WGPU => {
            let mut uploads = WGPU_FRAME_UPLOADS
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            // Recheck after acquiring the queue lock in case renderer startup
            // switched to the Glow fallback while this UI pass was registering.
            if ACTIVE_BACKEND.load(Ordering::Acquire) == BACKEND_WGPU {
                let already_registered = uploads
                    .iter()
                    .any(|job| job.texture_id == texture_id && Arc::ptr_eq(&job.state, &state));
                if !already_registered {
                    uploads.push(WgpuMipmapJob {
                        texture_id,
                        state,
                        budget,
                        ctx,
                    });
                }
            }
        }
        BACKEND_GLOW => {
            let callback = egui_glow::CallbackFn::new(move |_info, glow_painter| {
                upload_next_mipmap_chunk(glow_painter, texture_id, &state, &budget, &ctx);
            });
            painter.add(egui::Shape::Callback(egui::PaintCallback {
                rect,
                callback: Arc::new(callback),
            }));
        }
        _ => {}
    }
}

/// Process WGPU uploads after all shapes are built but before eframe starts
/// preparing the renderer. Rebinding here avoids recursively locking the
/// egui-wgpu renderer from inside its own CallbackTrait::prepare method.
pub(crate) fn process_wgpu_frame_uploads(render_state: Option<&egui_wgpu::RenderState>) {
    if ACTIVE_BACKEND.load(Ordering::Acquire) != BACKEND_WGPU {
        return;
    }
    let Some(render_state) = render_state else {
        // Keep the queued work for the next UI pass if eframe has not exposed a
        // WGPU render state yet (for example during a renderer transition).
        return;
    };

    #[cfg(debug_assertions)]
    begin_wgpu_upload_frame();
    let jobs = {
        let mut uploads = WGPU_FRAME_UPLOADS
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        std::mem::take(&mut *uploads)
    };
    let mut seen = HashSet::new();
    for job in jobs {
        let key = (job.texture_id, Arc::as_ptr(&job.state) as usize);
        if seen.insert(key) {
            upload_next_wgpu_mipmap_chunk(
                render_state,
                job.texture_id,
                &job.state,
                &job.budget,
                &job.ctx,
            );
        }
    }
    #[cfg(debug_assertions)]
    end_wgpu_upload_frame();
}

fn mip_level_count(width: u32, height: u32) -> u32 {
    u32::BITS - width.max(height).max(1).leading_zeros()
}

enum WgpuBaseUpload {
    NotNeeded,
    Progress,
    Complete,
    Failed,
}

/// Upload a bounded number of base-image rows to the replacement texture.
/// Returns without modifying `wgpu_source`; the caller releases it only after
/// the final row has been successfully scheduled on the WGPU queue.
fn upload_wgpu_base_chunk(
    render_state: &egui_wgpu::RenderState,
    state: &mut MipmapUploadState,
    budget: &MipUploadBudget,
) -> WgpuBaseUpload {
    let Some(source) = state.wgpu_source.as_ref().map(Arc::clone) else {
        return WgpuBaseUpload::NotNeeded;
    };
    let width = state.width;
    let height = state.height;
    let row_bytes = (width as usize).saturating_mul(4);
    let available_bytes = budget.load(Ordering::Relaxed);
    if row_bytes == 0 || available_bytes < row_bytes {
        return WgpuBaseUpload::Progress;
    }

    let Some(texture_state) = state.wgpu_texture.as_mut() else {
        return WgpuBaseUpload::Failed;
    };
    let remaining_rows = height.saturating_sub(texture_state.base_next_row) as usize;
    if remaining_rows == 0 {
        return WgpuBaseUpload::Complete;
    }
    let rows = (available_bytes / row_bytes).min(remaining_rows);
    let upload_bytes = rows.saturating_mul(row_bytes);
    let start = texture_state.base_next_row as usize * row_bytes;
    let end = start.saturating_add(upload_bytes);
    let Some(source_slice) = source.get(start..end) else {
        eprintln!("Skipping WGPU mipmaps because the base image buffer is truncated");
        return WgpuBaseUpload::Failed;
    };
    if !reserve_upload_budget(budget, upload_bytes) {
        return WgpuBaseUpload::Progress;
    }

    // egui uploads gamma-space premultiplied Color32 values. Convert the
    // decoded unmultiplied source rows into the same representation before
    // writing them to the replacement WGPU texture.
    let mut premultiplied = Vec::with_capacity(upload_bytes);
    for rgba in source_slice.chunks_exact(4) {
        premultiplied.extend_from_slice(
            &egui::Color32::from_rgba_unmultiplied(rgba[0], rgba[1], rgba[2], rgba[3]).to_array(),
        );
    }

    render_state.queue.write_texture(
        wgpu::TexelCopyTextureInfo {
            texture: &texture_state.texture,
            mip_level: 0,
            origin: wgpu::Origin3d {
                x: 0,
                y: texture_state.base_next_row,
                z: 0,
            },
            aspect: wgpu::TextureAspect::All,
        },
        &premultiplied,
        wgpu::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(row_bytes as u32),
            rows_per_image: Some(rows as u32),
        },
        wgpu::Extent3d {
            width,
            height: rows as u32,
            depth_or_array_layers: 1,
        },
    );
    #[cfg(debug_assertions)]
    record_wgpu_upload_bytes(upload_bytes);
    texture_state.base_next_row += rows as u32;
    if texture_state.base_next_row >= height {
        WgpuBaseUpload::Complete
    } else {
        WgpuBaseUpload::Progress
    }
}

fn bind_wgpu_texture_with_mip_limit(
    render_state: &egui_wgpu::RenderState,
    texture_id: egui::TextureId,
    state: &MipmapUploadState,
    max_mip_level: i32,
) {
    let Some(texture_state) = state.wgpu_texture.as_ref() else {
        return;
    };
    let view = texture_state
        .texture
        .create_view(&wgpu::TextureViewDescriptor {
            label: Some("jpeg-viewer-progressive-mipmap-view"),
            base_mip_level: 0,
            mip_level_count: Some(texture_state.mip_level_count),
            ..Default::default()
        });
    let sampler = wgpu::SamplerDescriptor {
        label: Some("jpeg-viewer-mipmap-sampler"),
        mag_filter: wgpu::FilterMode::Linear,
        min_filter: wgpu::FilterMode::Linear,
        mipmap_filter: wgpu::MipmapFilterMode::Linear,
        lod_min_clamp: 0.0,
        // Never allow sampling a mip level until its upload has completed.
        lod_max_clamp: max_mip_level.max(0) as f32,
        ..Default::default()
    };
    render_state
        .renderer
        .write()
        .update_egui_texture_from_wgpu_texture_with_sampler_options(
            &render_state.device,
            &view,
            sampler,
            texture_id,
        );
}

fn upload_next_wgpu_mipmap_chunk(
    render_state: &egui_wgpu::RenderState,
    texture_id: egui::TextureId,
    shared_state: &SharedMipmapState,
    budget: &MipUploadBudget,
    ctx: &egui::Context,
) {
    let Ok(mut state) = shared_state.lock() else {
        return;
    };
    if state.ready {
        return;
    }

    if state.wgpu_wait_for_base_texture {
        state.wgpu_wait_for_base_texture = false;
        ctx.request_repaint_after(REPAINT_WHEN_UPLOADING);
        return;
    }

    // A tile can be evicted while a deferred job is waiting for its first
    // upload pass. Do not allocate a native texture or rebind an ID that
    // eframe has already removed from its renderer table.
    if render_state.renderer.read().texture(&texture_id).is_none() {
        state.ready = true;
        state.wgpu_source = None;
        state.wgpu_texture = None;
        state.wgpu_allocated_bytes = 0;
        state.pending = None;
        return;
    }

    // Cached-neighbour workers decode their source asynchronously. Wait for
    // that source before allocating the native texture; if decoding failed or
    // produced a non-static entry, retain the original one-level egui texture.
    if state.wgpu_source.is_none() && state.wgpu_texture.is_none() {
        // A cached-neighbour decode may not have published its source yet. Do
        // not discard a mip level if the worker has already produced one.
        match state.receiver.try_recv() {
            Ok(mip) => {
                state.pending = Some(PendingMipLevel {
                    mip,
                    next_row: 0,
                    allocated: true,
                });
                ctx.request_repaint_after(REPAINT_WHEN_WAITING);
            }
            Err(TryRecvError::Disconnected) => {
                if state.width > 0 && state.height > 0 {
                    #[cfg(debug_assertions)]
                    record_mipmap_state_finished(&mut state, false);
                }
                state.ready = true;
            }
            Err(TryRecvError::Empty) => {
                ctx.request_repaint_after(REPAINT_WHEN_WAITING);
            }
        }
        return;
    }

    if state.wgpu_texture.is_none() {
        let max_dimension = state.width.max(state.height);
        if state.width == 0
            || state.height == 0
            || max_dimension > render_state.device.limits().max_texture_dimension_2d
            || mip_level_count(state.width, state.height) <= 1
        {
            state.ready = true;
            state.wgpu_source = None;
            return;
        }

        // Creating a full native mip texture duplicates the managed egui base
        // texture until the first complete mip level is uploaded and rebound.
        // Do not allocate it when no base rows fit in the shared frame budget.
        let first_row_bytes = (state.width as usize).saturating_mul(4);
        if budget.load(Ordering::Relaxed) < first_row_bytes {
            ctx.request_repaint_after(REPAINT_WHEN_UPLOADING);
            return;
        }

        let expected_len = (state.width as usize)
            .checked_mul(state.height as usize)
            .and_then(|pixels| pixels.checked_mul(4));
        if expected_len != state.wgpu_source.as_ref().map(|pixels| pixels.len()) {
            eprintln!("Skipping WGPU mipmaps because the decoded RGBA buffer is invalid");
            #[cfg(debug_assertions)]
            record_mipmap_state_finished(&mut state, false);
            state.ready = true;
            state.wgpu_source = None;
            return;
        }

        let level_count = mip_level_count(state.width, state.height);
        let texture = render_state
            .device
            .create_texture(&wgpu::TextureDescriptor {
                label: Some("jpeg-viewer-progressive-mipmap"),
                size: wgpu::Extent3d {
                    width: state.width,
                    height: state.height,
                    depth_or_array_layers: 1,
                },
                mip_level_count: level_count,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::Rgba8Unorm,
                usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
                view_formats: &[],
            });
        state.wgpu_allocated_bytes = rgba8_mip_chain_bytes(state.width, state.height);
        state.wgpu_texture = Some(WgpuMipTexture {
            texture,
            mip_level_count: level_count,
            base_next_row: 0,
        });
    }

    // Upload the base image first, incrementally. Keep the original egui texture
    // visible until at least one complete mip level is available for sampling.
    match upload_wgpu_base_chunk(render_state, &mut state, budget) {
        WgpuBaseUpload::Progress => {
            ctx.request_repaint_after(REPAINT_WHEN_UPLOADING);
            return;
        }
        WgpuBaseUpload::Complete => {
            // Retain the original binding while CPU mip generation is still in
            // progress. Once mip 1 is uploaded, the native texture is rebound
            // with its sampler clamped to the last fully initialized level.
            // The original managed allocation remains owned by egui-wgpu, so
            // virtual-texture residency accounts for both allocations.
            state.wgpu_source = None;
            ctx.request_repaint_after(REPAINT_WHEN_UPLOADING);
            return;
        }
        WgpuBaseUpload::Failed => {
            #[cfg(debug_assertions)]
            record_mipmap_state_finished(&mut state, false);
            state.ready = true;
            state.wgpu_source = None;
            state.wgpu_texture = None;
            state.wgpu_allocated_bytes = 0;
            return;
        }
        WgpuBaseUpload::NotNeeded => {}
    }

    let Some(texture_state) = state.wgpu_texture.as_ref() else {
        return;
    };
    let expected_last_level = texture_state.mip_level_count as i32 - 1;

    if state.pending.is_none() {
        match state.receiver.try_recv() {
            Ok(mip) => {
                let expected_bytes = (mip.width as usize)
                    .checked_mul(mip.height as usize)
                    .and_then(|pixels| pixels.checked_mul(4));
                let dimensions_match = mip.level > 0
                    && mip.level <= expected_last_level
                    && mip.width == (state.width >> mip.level as u32).max(1)
                    && mip.height == (state.height >> mip.level as u32).max(1);
                if !dimensions_match || expected_bytes != Some(mip.pixels.len()) {
                    eprintln!("Skipping WGPU mipmaps because a generated mip level is invalid");
                    #[cfg(debug_assertions)]
                    record_mipmap_state_finished(&mut state, false);
                    state.ready = true;
                    state.wgpu_texture = None;
                    if state.last_uploaded_level == 0 {
                        state.wgpu_allocated_bytes = 0;
                    }
                    state.pending = None;
                    ctx.request_repaint();
                    return;
                }
                state.pending = Some(PendingMipLevel {
                    mip,
                    next_row: 0,
                    allocated: true,
                });
            }
            Err(TryRecvError::Empty) => {
                ctx.request_repaint_after(REPAINT_WHEN_WAITING);
                return;
            }
            Err(TryRecvError::Disconnected) => {
                let complete = state.last_uploaded_level == expected_last_level;
                #[cfg(debug_assertions)]
                record_mipmap_state_finished(&mut state, complete);
                if !complete {
                    // The sampler is already clamped to the last fully uploaded
                    // level, if any. Keep that valid partial chain rather than
                    // exposing uninitialized levels or reverting to bad data.
                    eprintln!(
                        "WGPU mipmap worker ended early (uploaded level {}, expected {})",
                        state.last_uploaded_level, expected_last_level
                    );
                }
                // The renderer's bind group retains the view and underlying
                // native texture after the upload state releases its handle.
                state.wgpu_texture = None;
                if state.last_uploaded_level == 0 {
                    state.wgpu_allocated_bytes = 0;
                }
                state.ready = true;
                state.wgpu_source = None;
                ctx.request_repaint();
                return;
            }
        }
    }

    let Some(mut pending) = state.pending.take() else {
        return;
    };
    let row_bytes = (pending.mip.width as usize).saturating_mul(4);
    let available_bytes = budget.load(Ordering::Relaxed);
    if row_bytes == 0 || available_bytes < row_bytes {
        state.pending = Some(pending);
        ctx.request_repaint_after(REPAINT_WHEN_UPLOADING);
        return;
    }
    let rows_by_budget = (available_bytes / row_bytes).max(1);
    let remaining_rows = (pending.mip.height - pending.next_row) as usize;
    let rows = rows_by_budget.min(remaining_rows);
    let upload_bytes = rows.saturating_mul(row_bytes);
    let start = pending.next_row as usize * row_bytes;
    let end = start.saturating_add(upload_bytes);
    let Some(pixel_slice) = pending.mip.pixels.get(start..end) else {
        eprintln!("Skipping WGPU mipmaps because a generated mip buffer is truncated");
        #[cfg(debug_assertions)]
        record_mipmap_state_finished(&mut state, false);
        state.ready = true;
        state.wgpu_texture = None;
        if state.last_uploaded_level == 0 {
            state.wgpu_allocated_bytes = 0;
        }
        state.pending = None;
        ctx.request_repaint();
        return;
    };
    if !reserve_upload_budget(budget, upload_bytes) {
        state.pending = Some(pending);
        ctx.request_repaint_after(REPAINT_WHEN_UPLOADING);
        return;
    }

    let Some(texture_state) = state.wgpu_texture.as_ref() else {
        state.pending = Some(pending);
        return;
    };
    render_state.queue.write_texture(
        wgpu::TexelCopyTextureInfo {
            texture: &texture_state.texture,
            mip_level: pending.mip.level as u32,
            origin: wgpu::Origin3d {
                x: 0,
                y: pending.next_row,
                z: 0,
            },
            aspect: wgpu::TextureAspect::All,
        },
        pixel_slice,
        wgpu::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(row_bytes as u32),
            rows_per_image: Some(rows as u32),
        },
        wgpu::Extent3d {
            width: pending.mip.width,
            height: rows as u32,
            depth_or_array_layers: 1,
        },
    );
    #[cfg(debug_assertions)]
    record_wgpu_upload_bytes(upload_bytes);
    pending.next_row += rows as u32;
    if pending.next_row >= pending.mip.height {
        state.last_uploaded_level = pending.mip.level;
        // Rebind after each completed mip level. The sampler's LOD ceiling is
        // advanced monotonically, making newly uploaded levels available while
        // preventing the GPU from sampling levels that are still being written.
        bind_wgpu_texture_with_mip_limit(
            render_state,
            texture_id,
            &state,
            state.last_uploaded_level,
        );
    } else {
        state.pending = Some(pending);
    }
    ctx.request_repaint_after(REPAINT_WHEN_UPLOADING);
}

/// Atomically subtract `bytes` from the shared per-frame upload allowance.
/// Returns false without changing the budget when there is not enough room.
fn reserve_upload_budget(budget: &MipUploadBudget, bytes: usize) -> bool {
    let mut remaining = budget.load(Ordering::Relaxed);
    loop {
        let Some(updated) = remaining.checked_sub(bytes) else {
            return false;
        };
        match budget.compare_exchange_weak(remaining, updated, Ordering::Relaxed, Ordering::Relaxed)
        {
            Ok(_) => return true,
            Err(actual) => remaining = actual,
        }
    }
}

fn upload_next_mipmap_chunk(
    painter: &egui_glow::Painter,
    texture_id: egui::TextureId,
    shared_state: &SharedMipmapState,
    budget: &MipUploadBudget,
    ctx: &egui::Context,
) {
    let Some(texture) = painter.texture(texture_id) else {
        ctx.request_repaint_after(REPAINT_WHEN_WAITING);
        return;
    };
    let Ok(mut state) = shared_state.lock() else {
        return;
    };
    if state.ready {
        return;
    }

    if state.pending.is_none() {
        match state.receiver.try_recv() {
            Ok(mip) => {
                state.pending = Some(PendingMipLevel {
                    mip,
                    next_row: 0,
                    allocated: false,
                });
            }
            Err(TryRecvError::Empty) => {
                ctx.request_repaint_after(REPAINT_WHEN_WAITING);
                return;
            }
            Err(TryRecvError::Disconnected) => {
                // Every generated level has arrived and been uploaded. Only now
                // turn on trilinear filtering; until then the base texture uses
                // ordinary linear filtering and remains visible immediately.
                let gl = painter.gl();
                unsafe {
                    gl.bind_texture(glow::TEXTURE_2D, Some(texture));
                    gl.tex_parameter_i32(
                        glow::TEXTURE_2D,
                        glow::TEXTURE_MAX_LEVEL,
                        state.last_uploaded_level,
                    );
                    gl.tex_parameter_i32(
                        glow::TEXTURE_2D,
                        glow::TEXTURE_MIN_FILTER,
                        glow::LINEAR_MIPMAP_LINEAR as i32,
                    );
                    gl.bind_texture(glow::TEXTURE_2D, None);
                }
                state.ready = true;
                ctx.request_repaint();
                return;
            }
        }
    }

    let Some(mut pending) = state.pending.take() else {
        return;
    };
    let row_bytes = (pending.mip.width as usize).saturating_mul(4);
    let available_bytes = budget.load(Ordering::Relaxed);
    if row_bytes == 0 || available_bytes < row_bytes {
        state.pending = Some(pending);
        ctx.request_repaint_after(REPAINT_WHEN_UPLOADING);
        return;
    }

    let rows_by_budget = (available_bytes / row_bytes).max(1);
    let remaining_rows = (pending.mip.height - pending.next_row) as usize;
    let rows = rows_by_budget.min(remaining_rows);
    let upload_bytes = rows.saturating_mul(row_bytes);
    let start = pending.next_row as usize * row_bytes;
    let end = start.saturating_add(upload_bytes);
    let Some(pixel_slice) = pending.mip.pixels.get(start..end) else {
        // A malformed worker result should not crash the renderer or leave a
        // permanently scheduled callback in the UI.
        state.ready = true;
        ctx.request_repaint();
        return;
    };

    // Reserve the upload budget atomically before touching the GL texture. The
    // compare-exchange loop avoids relying on AtomicUsize update APIs whose
    // names have changed across recent Rust releases.
    if !reserve_upload_budget(budget, upload_bytes) {
        state.pending = Some(pending);
        ctx.request_repaint_after(REPAINT_WHEN_UPLOADING);
        return;
    }

    let gl = painter.gl();
    unsafe {
        let previous_unpack_alignment = gl.get_parameter_i32(glow::UNPACK_ALIGNMENT);
        gl.bind_texture(glow::TEXTURE_2D, Some(texture));
        gl.pixel_store_i32(glow::UNPACK_ALIGNMENT, 1);
        if !pending.allocated {
            // egui_glow 0.38.0 still sets `srgb_textures = false` for egui's
            // normal gamma-space textures and uploads them as RGBA8 on desktop.
            // Keep every manually allocated mip level in that same format.
            let internal_format = glow::RGBA8 as i32;
            gl.tex_image_2d(
                glow::TEXTURE_2D,
                pending.mip.level,
                internal_format,
                pending.mip.width as i32,
                pending.mip.height as i32,
                0,
                glow::RGBA,
                glow::UNSIGNED_BYTE,
                glow::PixelUnpackData::Slice(None),
            );
            pending.allocated = true;
        }
        gl.tex_sub_image_2d(
            glow::TEXTURE_2D,
            pending.mip.level,
            0,
            pending.next_row as i32,
            pending.mip.width as i32,
            rows as i32,
            glow::RGBA,
            glow::UNSIGNED_BYTE,
            glow::PixelUnpackData::Slice(Some(pixel_slice)),
        );
        gl.bind_texture(glow::TEXTURE_2D, None);
        gl.pixel_store_i32(glow::UNPACK_ALIGNMENT, previous_unpack_alignment);
    }

    pending.next_row += rows as u32;
    if pending.next_row >= pending.mip.height {
        state.last_uploaded_level = pending.mip.level;
    } else {
        state.pending = Some(pending);
    }
    ctx.request_repaint_after(REPAINT_WHEN_UPLOADING);
}

#[cfg(test)]
mod tests {
    use super::{
        PERFORMANCE_HISTORY_CAPACITY, downsample_rgba_egui_premultiplied, mip_level_count,
        push_timing, rgba8_mip_chain_bytes, timing_average, timing_percentile,
    };
    use std::collections::VecDeque;

    #[test]
    fn mip_dimensions_follow_floor_halving_until_one_by_one() {
        let mut width = 5;
        let mut height = 3;
        let mut pixels = vec![128_u8; width * height * 4];
        let mut dimensions = Vec::new();
        while width > 1 || height > 1 {
            let (next_width, next_height, next_pixels) =
                downsample_rgba_egui_premultiplied(width as u32, height as u32, &pixels, false)
                    .expect("valid source should produce a mip level");
            dimensions.push((next_width, next_height));
            width = next_width as usize;
            height = next_height as usize;
            pixels = next_pixels;
        }
        assert_eq!(dimensions, vec![(2, 1), (1, 1)]);
    }

    #[test]
    fn mip_level_count_matches_full_floor_halved_chain() {
        assert_eq!(mip_level_count(1, 1), 1);
        assert_eq!(mip_level_count(8, 8), 4);
        assert_eq!(mip_level_count(5, 3), 3);
        assert_eq!(mip_level_count(1, 16), 5);
    }

    #[test]
    fn rgba8_mip_chain_estimate_includes_every_floor_halved_level() {
        assert_eq!(rgba8_mip_chain_bytes(1, 1), 4);
        assert_eq!(rgba8_mip_chain_bytes(2, 2), 20);
        assert_eq!(rgba8_mip_chain_bytes(5, 3), 72);
    }

    #[test]
    fn mip_generation_rejects_invalid_rgba_lengths() {
        assert!(downsample_rgba_egui_premultiplied(2, 2, &[0; 12], false).is_none());
    }

    #[test]
    fn odd_source_edges_are_included_in_the_last_mip_sample() {
        let pixels = vec![0, 0, 0, 255, 0, 0, 0, 255, 255, 255, 255, 255];
        let (width, height, mip) =
            downsample_rgba_egui_premultiplied(3, 1, &pixels, false).unwrap();
        assert_eq!((width, height), (1, 1));
        // All three source pixels contribute to the gamma-space average.
        assert_eq!(mip[0], 85);
        assert_eq!(mip[3], 255);
    }

    #[test]
    fn performance_timing_history_is_bounded_and_reports_average_and_p95() {
        let mut history = VecDeque::new();
        for value in 1..=(PERFORMANCE_HISTORY_CAPACITY as u32 + 5) {
            push_timing(&mut history, f64::from(value));
        }

        assert_eq!(history.len(), PERFORMANCE_HISTORY_CAPACITY);
        assert_eq!(history.front().copied(), Some(6.0));
        assert_eq!(
            history.back().copied(),
            Some((PERFORMANCE_HISTORY_CAPACITY + 5) as f64)
        );
        assert_eq!(
            timing_average(&history),
            Some((PERFORMANCE_HISTORY_CAPACITY as f64 + 11.0) / 2.0)
        );
        assert_eq!(
            timing_percentile(&history, 0.95),
            Some(PERFORMANCE_HISTORY_CAPACITY as f64)
        );
    }

    #[test]
    fn transparent_source_pixels_are_premultiplied_like_egui_color32() {
        // Transparent red must not leak into the mip beside opaque blue.
        let pixels = vec![255, 0, 0, 0, 0, 0, 255, 255];
        let (width, height, mip) =
            downsample_rgba_egui_premultiplied(2, 1, &pixels, false).unwrap();
        assert_eq!((width, height), (1, 1));
        assert_eq!(mip, vec![0, 0, 128, 128]);
    }
}
