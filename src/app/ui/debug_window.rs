//! Debug-build-only native diagnostics window.
//!
//! This module is compiled out of release builds. It intentionally does not
//! install a panic hook or persist window geometry/settings.

use crate::app::types::ViewerApp;
use eframe::egui;
use std::collections::VecDeque;
use std::fmt::Write as FmtWrite;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock, RwLock};
use std::time::{Duration, Instant, SystemTime};

const DEBUG_VIEWPORT_ID: &str = "jpeg_viewer_debug_window";
const DEBUG_INITIALIZED_ID: &str = "jpeg_viewer_debug_window_initialized";
const DEBUG_TAB_ID: &str = "jpeg_viewer_debug_window_tab";
const DEBUG_TARGET_ID: &str = "jpeg_viewer_debug_target_viewport";
const DEBUG_LOG_FILTER_ID: &str = "jpeg_viewer_debug_window_log_filter";
const DEBUG_APP_SNAPSHOT_ID: &str = "jpeg_viewer_debug_app_snapshot";
const MAX_LOG_ENTRIES: usize = 5_000;
const MAX_LOG_MESSAGE_BYTES: usize = 4 * 1024;
const MAX_FRAME_SAMPLES: usize = 60_000;
const HISTORY_WINDOW: Duration = Duration::from_secs(60);
// A frame interval is accepted up to 10 seconds in record_frame_sample.
// Keep the chart's discontinuity threshold aligned with that limit so low
// repaint rates do not create artificial gaps; longer pauses remain separated.
const MAX_GRAPH_GAP: Duration = Duration::from_secs(10);
const MAX_STARTUP_MEASUREMENTS: usize = 128;

/// One startup milestone or measured initialization span.
#[derive(Clone, Debug)]
pub(crate) struct StartupMeasurement {
    pub name: String,
    pub started_ms: f64,
    pub completed_ms: f64,
    pub duration_ms: f64,
    pub detail: String,
    pub is_event: bool,
}

fn startup_origin() -> &'static OnceLock<Instant> {
    static ORIGIN: OnceLock<Instant> = OnceLock::new();
    &ORIGIN
}

fn startup_history() -> &'static Mutex<Vec<StartupMeasurement>> {
    static HISTORY: OnceLock<Mutex<Vec<StartupMeasurement>>> = OnceLock::new();
    HISTORY.get_or_init(|| Mutex::new(Vec::new()))
}

/// Establish the process-relative clock as early as possible in `main`.
pub(crate) fn initialize_startup_metrics() {
    startup_origin().get_or_init(Instant::now);
    record_startup_event_once("Application entry", "main() entered");
}

fn startup_elapsed_ms(at: Instant) -> f64 {
    at.saturating_duration_since(*startup_origin().get_or_init(Instant::now))
        .as_secs_f64()
        * 1_000.0
}

fn push_startup_measurement(measurement: StartupMeasurement) {
    let mut history = startup_history()
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    if history.len() >= MAX_STARTUP_MEASUREMENTS {
        history.remove(0);
    }
    history.push(measurement);
}

/// Record a zero-duration milestone. Repeated calls with the same label are
/// ignored so frame-driven code can safely report one-time startup events.
pub(crate) fn record_startup_event_once(name: &str, detail: impl Into<String>) {
    let now = Instant::now();
    let mut history = startup_history()
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    if history
        .iter()
        .any(|entry| entry.is_event && entry.name == name)
    {
        return;
    }
    let elapsed_ms = startup_elapsed_ms(now);
    if history.len() >= MAX_STARTUP_MEASUREMENTS {
        history.remove(0);
    }
    history.push(StartupMeasurement {
        name: name.to_owned(),
        started_ms: elapsed_ms,
        completed_ms: elapsed_ms,
        duration_ms: 0.0,
        detail: detail.into(),
        is_event: true,
    });
}

/// Record the first available Home preview without locking startup history on
/// every later frame while other card thumbnails are already cached.
pub(crate) fn record_first_home_preview_texture_available() {
    static RECORDED: AtomicBool = AtomicBool::new(false);
    if !RECORDED.swap(true, Ordering::Relaxed) {
        record_startup_event_once(
            "First Home preview texture available",
            "A visible Home card obtained a thumbnail texture; actual compositor presentation is not measured",
        );
    }
}

pub(crate) fn startup_measurements_snapshot() -> Vec<StartupMeasurement> {
    let mut measurements = startup_history()
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .clone();
    measurements.sort_by(|left, right| {
        left.started_ms
            .total_cmp(&right.started_ms)
            .then_with(|| left.completed_ms.total_cmp(&right.completed_ms))
    });
    measurements
}

/// RAII timer for an initialization stage. The timer may be moved to a worker
/// thread when the measured work itself is asynchronous.
pub(crate) struct StartupTimer {
    name: String,
    started_at: Instant,
    finished: bool,
}

pub(crate) fn startup_timer(name: impl Into<String>) -> StartupTimer {
    let _ = startup_origin().get_or_init(Instant::now);
    StartupTimer {
        name: name.into(),
        started_at: Instant::now(),
        finished: false,
    }
}

/// Measure the first eframe logic pass once without adding per-frame work
/// after the initial call.
pub(crate) fn first_logic_pass_timer() -> Option<StartupTimer> {
    static STARTED: AtomicBool = AtomicBool::new(false);
    (!STARTED.swap(true, Ordering::Relaxed))
        .then(|| startup_timer("First application logic() pass"))
}

/// Measure the first visible root UI pass once. Hidden/minimized UI passes do
/// not consume this one-shot measurement.
pub(crate) fn first_visible_ui_pass_timer() -> Option<StartupTimer> {
    static STARTED: AtomicBool = AtomicBool::new(false);
    (!STARTED.swap(true, Ordering::Relaxed))
        .then(|| startup_timer("First visible application UI pass"))
}

/// Measure the first visible Home preview's background discovery/cache lookup.
pub(crate) fn first_home_preview_lookup_timer() -> Option<StartupTimer> {
    static STARTED: AtomicBool = AtomicBool::new(false);
    (!STARTED.swap(true, Ordering::Relaxed))
        .then(|| startup_timer("Resolve first visible Home preview entry and cache"))
}

fn pending_native_startup_timer() -> &'static Mutex<Option<StartupTimer>> {
    static TIMER: OnceLock<Mutex<Option<StartupTimer>>> = OnceLock::new();
    TIMER.get_or_init(|| Mutex::new(None))
}

pub(crate) fn begin_native_startup_measurement(name: impl Into<String>) {
    let timer = startup_timer(name);
    *pending_native_startup_timer()
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner()) = Some(timer);
}

pub(crate) fn finish_native_startup_measurement(detail: impl Into<String>) {
    if let Some(timer) = pending_native_startup_timer()
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .take()
    {
        timer.finish(detail);
    }
}

impl StartupTimer {
    pub(crate) fn finish(mut self, detail: impl Into<String>) {
        self.record(detail.into());
        self.finished = true;
    }

    fn record(&self, detail: String) {
        let completed_at = Instant::now();
        let origin = *startup_origin().get_or_init(Instant::now);
        push_startup_measurement(StartupMeasurement {
            name: self.name.clone(),
            started_ms: self
                .started_at
                .saturating_duration_since(origin)
                .as_secs_f64()
                * 1_000.0,
            completed_ms: completed_at.saturating_duration_since(origin).as_secs_f64() * 1_000.0,
            duration_ms: completed_at
                .saturating_duration_since(self.started_at)
                .as_secs_f64()
                * 1_000.0,
            detail,
            is_event: false,
        });
    }
}

impl Drop for StartupTimer {
    fn drop(&mut self) {
        if !self.finished {
            self.record("Scope ended without an explicit result".to_owned());
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum LogLevel {
    Info,
    Error,
}

#[derive(Clone, Debug)]
struct LogEntry {
    timestamp: SystemTime,
    level: LogLevel,
    target: String,
    message: String,
    searchable: String,
}

#[derive(Clone, Copy, Debug)]
struct FrameSample {
    at: Instant,
    frame_interval_ms: f32,
    fps: f32,
    cpu_percent: Option<f32>,
    gpu_percent: Option<f32>,
    process_memory_mib: Option<f32>,
    system_memory_percent: Option<f32>,
}

#[derive(Clone, Debug)]
struct GpuTelemetry {
    name: String,
    driver_version: String,
    utilization_percent: Option<f32>,
    memory_used_mib: Option<f32>,
    memory_total_mib: Option<f32>,
    temperature_c: Option<f32>,
}

#[derive(Clone, Debug)]
struct DecodeSample {
    timestamp: SystemTime,
    format: String,
    decoder: String,
    duration_ms: f64,
    source_bytes: usize,
    dimensions: Option<(u32, u32)>,
    error: Option<String>,
}

#[derive(Clone, Debug)]
struct HostInfo {
    rustc_version: String,
    cpu_model: String,
    system_memory_total_bytes: Option<u64>,
}

struct Diagnostics {
    monitoring: bool,
    debug_window_open: bool,
    started_at: Instant,
    monitoring_generation: u64,
    cpu_percent: Option<f32>,
    process_memory_bytes: Option<u64>,
    system_memory_percent: Option<f32>,
    system_memory_available_bytes: Option<u64>,
    host_info: Option<HostInfo>,
    gpu: Option<GpuTelemetry>,
    decode_samples: VecDeque<DecodeSample>,
    logs: VecDeque<Arc<LogEntry>>,
    dropped_logs: u64,
    status: Option<String>,
}

impl Default for Diagnostics {
    fn default() -> Self {
        Self {
            monitoring: true,
            debug_window_open: false,
            started_at: Instant::now(),
            monitoring_generation: 0,
            cpu_percent: None,
            process_memory_bytes: None,
            system_memory_percent: None,
            system_memory_available_bytes: None,
            host_info: None,
            gpu: None,
            decode_samples: VecDeque::new(),
            logs: VecDeque::new(),
            dropped_logs: 0,
            status: None,
        }
    }
}

#[derive(Default)]
struct FrameHistory {
    last_frame_at: Option<Instant>,
    frames: VecDeque<FrameSample>,
}

#[derive(Clone, Copy, Default)]
struct PerformanceTelemetry {
    cpu_percent: Option<f32>,
    gpu_percent: Option<f32>,
    process_memory_mib: Option<f32>,
    system_memory_percent: Option<f32>,
}

fn frame_history() -> &'static Mutex<FrameHistory> {
    static FRAME_HISTORY: OnceLock<Mutex<FrameHistory>> = OnceLock::new();
    FRAME_HISTORY.get_or_init(|| Mutex::new(FrameHistory::default()))
}

fn performance_telemetry() -> &'static RwLock<PerformanceTelemetry> {
    static PERFORMANCE_TELEMETRY: OnceLock<RwLock<PerformanceTelemetry>> = OnceLock::new();
    PERFORMANCE_TELEMETRY.get_or_init(|| RwLock::new(PerformanceTelemetry::default()))
}

fn reset_frame_clock() {
    frame_history()
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .last_frame_at = None;
}

fn frame_history_len() -> usize {
    frame_history()
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .frames
        .len()
}

#[derive(Clone)]
struct DiagnosticsSnapshot {
    monitoring: bool,
    started_at: Instant,
    frame_count: usize,
    cpu_percent: Option<f32>,
    process_memory_bytes: Option<u64>,
    system_memory_percent: Option<f32>,
    system_memory_available_bytes: Option<u64>,
    host_info: Option<HostInfo>,
    gpu: Option<GpuTelemetry>,
    status: Option<String>,
}

static FRAME_SAMPLING_ENABLED: AtomicBool = AtomicBool::new(false);
static MONITORING_ENABLED: AtomicBool = AtomicBool::new(true);
static DEBUG_CLOSE_REQUESTED: AtomicBool = AtomicBool::new(false);
static DEBUG_WINDOW_VISIBLE: AtomicBool = AtomicBool::new(false);
static REPORT_WORKER_RUNNING: AtomicBool = AtomicBool::new(false);
static LOGS_DROPPED_DUE_TO_CONTENTION: AtomicU64 = AtomicU64::new(0);

struct ReportWorkerGuard;

impl Drop for ReportWorkerGuard {
    fn drop(&mut self) {
        REPORT_WORKER_RUNNING.store(false, Ordering::Relaxed);
    }
}

/// Fast-path guard used by debug-only logging and decoder instrumentation.
pub(crate) fn capture_enabled() -> bool {
    MONITORING_ENABLED.load(Ordering::Relaxed) && DEBUG_WINDOW_VISIBLE.load(Ordering::Relaxed)
}

fn diagnostics() -> &'static Mutex<Diagnostics> {
    static DIAGNOSTICS: OnceLock<Mutex<Diagnostics>> = OnceLock::new();
    DIAGNOSTICS.get_or_init(|| Mutex::new(Diagnostics::default()))
}

fn with_diagnostics<R>(f: impl FnOnce(&mut Diagnostics) -> R) -> R {
    let mut guard = diagnostics()
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    f(&mut guard)
}

/// Best-effort decoder/log telemetry never makes application or decoder threads
/// wait behind a diagnostic UI snapshot. If the shared diagnostic state is busy,
/// the event is skipped; performance frame sampling uses an independent history.
fn try_with_diagnostics<R>(f: impl FnOnce(&mut Diagnostics) -> R) -> Option<R> {
    let mut guard = match diagnostics().try_lock() {
        Ok(guard) => guard,
        Err(std::sync::TryLockError::Poisoned(poisoned)) => poisoned.into_inner(),
        Err(std::sync::TryLockError::WouldBlock) => return None,
    };
    Some(f(&mut guard))
}

/// Receives the existing stdout/stderr messages in debug builds. Console output
/// is still emitted by the wrapper macros in `debug_logging.rs`.
pub(crate) fn record_decode_sample(
    format: crate::imaging::core::ImageFormat,
    decoder: &str,
    duration: Duration,
    source_bytes: usize,
    dimensions: Option<(u32, u32)>,
    error: Option<String>,
) {
    if !capture_enabled() {
        return;
    }
    let _ = try_with_diagnostics(|state| {
        if !state.monitoring || !state.debug_window_open {
            return;
        }
        state.decode_samples.push_back(DecodeSample {
            timestamp: SystemTime::now(),
            format: format!("{format:?}"),
            decoder: decoder.to_owned(),
            duration_ms: duration.as_secs_f64() * 1_000.0,
            source_bytes,
            dimensions,
            error,
        });
        while state.decode_samples.len() > 100 {
            state.decode_samples.pop_front();
        }
    });
}

pub(crate) fn record_external_log(level: LogLevel, target: &str, mut message: String) {
    if !capture_enabled() {
        return;
    }
    if message.len() > MAX_LOG_MESSAGE_BYTES {
        let mut end = MAX_LOG_MESSAGE_BYTES;
        while !message.is_char_boundary(end) {
            end -= 1;
        }
        message.truncate(end);
        message.push_str("\n[message truncated at 4 KiB]");
    }
    let searchable = format!("{target}\n{message}").to_lowercase();
    let recorded = try_with_diagnostics(|state| {
        if !state.monitoring || !state.debug_window_open {
            return;
        }
        if state.logs.len() >= MAX_LOG_ENTRIES {
            state.logs.pop_front();
            state.dropped_logs = state.dropped_logs.saturating_add(1);
        }
        state.logs.push_back(Arc::new(LogEntry {
            timestamp: SystemTime::now(),
            level,
            target: target.to_owned(),
            message,
            searchable,
        }));
    });
    if recorded.is_none() {
        LOGS_DROPPED_DUE_TO_CONTENTION.fetch_add(1, Ordering::Relaxed);
    }
}

/// Samples only the main viewer's visible UI pass. Frame history has its own
/// short critical section instead of sharing the diagnostics mutex used by
/// logs, decoder events and host telemetry. This prevents unrelated diagnostic
/// traffic from silently dropping performance samples.
pub(crate) fn record_frame_sample(_reported_fps: f32) {
    if !FRAME_SAMPLING_ENABLED.load(Ordering::Relaxed) {
        return;
    }

    let telemetry = *performance_telemetry()
        .read()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    let now = Instant::now();
    let mut history = frame_history()
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    let previous = history.last_frame_at.replace(now);
    if let Some(previous) = previous {
        let interval = now.duration_since(previous).as_secs_f32() * 1_000.0;
        if interval.is_finite() && (0.1..=10_000.0).contains(&interval) {
            history.frames.push_back(FrameSample {
                at: now,
                frame_interval_ms: interval,
                fps: 1_000.0 / interval.max(0.1),
                cpu_percent: telemetry.cpu_percent,
                gpu_percent: telemetry.gpu_percent,
                process_memory_mib: telemetry.process_memory_mib,
                system_memory_percent: telemetry.system_memory_percent,
            });
        }
    }

    while history
        .frames
        .front()
        .is_some_and(|sample| now.duration_since(sample.at) > HISTORY_WINDOW)
    {
        history.frames.pop_front();
    }
    while history.frames.len() > MAX_FRAME_SAMPLES {
        history.frames.pop_front();
    }
}

/// Start the diagnostics collectors once. egui's immediate-mode rendering must
/// remain on eframe's UI thread, but OS queries and external GPU tools do not.
fn ensure_background_workers() {
    static WORKERS_STARTED: OnceLock<()> = OnceLock::new();
    WORKERS_STARTED.get_or_init(|| {
        if std::thread::Builder::new()
            .name("jpeg-viewer-host-diagnostics".to_owned())
            .spawn(host_metrics_worker)
            .is_err()
        {
            set_status("Could not start the host diagnostics worker.");
        }

        if std::thread::Builder::new()
            .name("jpeg-viewer-gpu-diagnostics".to_owned())
            .spawn(gpu_metrics_worker)
            .is_err()
        {
            set_status("Could not start the GPU diagnostics worker.");
        }
    });
}

fn host_metrics_worker() {
    let mut previous_cpu_ticks: Option<(u64, u64)> = None;
    let mut observed_generation = None;
    let mut host_info: Option<HostInfo> = None;

    loop {
        let (monitoring, debug_window_open, generation) = with_diagnostics(|state| {
            (
                state.monitoring,
                state.debug_window_open,
                state.monitoring_generation,
            )
        });
        if !monitoring || !debug_window_open {
            previous_cpu_ticks = None;
            observed_generation = Some(generation);
            std::thread::sleep(Duration::from_millis(250));
            continue;
        }
        if observed_generation != Some(generation) {
            previous_cpu_ticks = None;
            observed_generation = Some(generation);
        }

        // All platform reads and one-time identification commands run here,
        // never from an egui render callback.
        let current_ticks = system_cpu_ticks();
        let process_memory = process_memory_bytes();
        let system_memory = system_memory_bytes();
        let cpu_percent = match (current_ticks, previous_cpu_ticks) {
            (Some((total_now, idle_now)), Some((total_before, idle_before))) => {
                let total_delta = total_now.saturating_sub(total_before);
                let idle_delta = idle_now.saturating_sub(idle_before);
                (total_delta > 0).then_some(
                    (100.0 * total_delta.saturating_sub(idle_delta) as f32 / total_delta as f32)
                        .clamp(0.0, 100.0),
                )
            }
            _ => None,
        };
        if current_ticks.is_some() {
            previous_cpu_ticks = current_ticks;
        }

        if host_info.is_none() {
            host_info = Some(HostInfo {
                rustc_version: rustc_version(),
                cpu_model: cpu_model(),
                system_memory_total_bytes: system_memory.map(|(total, _)| total),
            });
        } else if let (Some(info), Some((total, _))) = (&mut host_info, system_memory) {
            // Some platforms may not expose memory on the first poll. Retry until
            // a physical-memory total is available instead of caching None forever.
            info.system_memory_total_bytes.get_or_insert(total);
        }

        let system_memory_percent = system_memory.and_then(|(total, available)| {
            available.and_then(|available| {
                (total > 0).then_some(
                    (100.0 * total.saturating_sub(available) as f32 / total as f32)
                        .clamp(0.0, 100.0),
                )
            })
        });
        with_diagnostics(|state| {
            if !state.monitoring
                || !state.debug_window_open
                || state.monitoring_generation != generation
            {
                return;
            }
            // Clear stale values when a platform query temporarily fails.
            state.cpu_percent = cpu_percent;
            state.process_memory_bytes = process_memory;
            state.system_memory_percent = system_memory_percent;
            state.system_memory_available_bytes =
                system_memory.and_then(|(_, available)| available);
            if state.host_info.is_none() {
                state.host_info = host_info.clone();
            }
            if let (Some(existing), Some(worker_info)) =
                (state.host_info.as_mut(), host_info.as_ref())
            {
                if existing.system_memory_total_bytes.is_none() {
                    existing.system_memory_total_bytes = worker_info.system_memory_total_bytes;
                }
            }

            // Update the sampler's small telemetry snapshot while the generation
            // check is still protected, so a reset cannot be overwritten by a
            // worker result that completed just before the reset.
            let mut telemetry = performance_telemetry()
                .write()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            telemetry.cpu_percent = cpu_percent;
            telemetry.process_memory_mib =
                process_memory.map(|bytes| bytes as f32 / (1024.0 * 1024.0));
            telemetry.system_memory_percent = system_memory_percent;
        });
        std::thread::sleep(Duration::from_secs(1));
    }
}

fn gpu_metrics_worker() {
    let mut observed_generation = None;
    let mut last_query: Option<Instant> = None;

    loop {
        let (monitoring, debug_window_open, generation) = with_diagnostics(|state| {
            (
                state.monitoring,
                state.debug_window_open,
                state.monitoring_generation,
            )
        });
        if !monitoring || !debug_window_open {
            observed_generation = Some(generation);
            std::thread::sleep(Duration::from_millis(250));
            continue;
        }
        if observed_generation != Some(generation) {
            observed_generation = Some(generation);
            last_query = None;
        }
        if last_query.is_none_or(|last| last.elapsed() >= Duration::from_secs(3)) {
            let gpu = query_nvidia_gpu();
            let gpu_percent = gpu.as_ref().and_then(|gpu| gpu.utilization_percent);
            with_diagnostics(|state| {
                if state.monitoring
                    && state.debug_window_open
                    && state.monitoring_generation == generation
                {
                    state.gpu = gpu;
                    performance_telemetry()
                        .write()
                        .unwrap_or_else(|poisoned| poisoned.into_inner())
                        .gpu_percent = gpu_percent;
                }
            });
            last_query = Some(Instant::now());
        }
        std::thread::sleep(Duration::from_millis(200));
    }
}

fn snapshot() -> DiagnosticsSnapshot {
    let frame_count = frame_history_len();
    with_diagnostics(|state| DiagnosticsSnapshot {
        monitoring: state.monitoring,
        started_at: state.started_at,
        frame_count,
        cpu_percent: state.cpu_percent,
        process_memory_bytes: state.process_memory_bytes,
        system_memory_percent: state.system_memory_percent,
        system_memory_available_bytes: state.system_memory_available_bytes,
        host_info: state.host_info.clone(),
        gpu: state.gpu.clone(),
        status: state.status.clone(),
    })
}

fn latest_frame_snapshot() -> Option<FrameSample> {
    frame_history()
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .frames
        .back()
        .copied()
}

fn frame_graph_snapshot() -> Vec<FrameSample> {
    // Keep the original time-ordered samples until the individual graph has
    // accounted for unavailable telemetry and gaps. Downsampling earlier can
    // erase missing-value boundaries and make the line renderer bridge them.
    full_frame_history_snapshot()
}

fn full_frame_history_snapshot() -> Vec<FrameSample> {
    frame_history()
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .frames
        .iter()
        .copied()
        .collect()
}

fn decode_history_snapshot() -> Vec<DecodeSample> {
    with_diagnostics(|state| state.decode_samples.iter().cloned().collect())
}

fn log_history_snapshot() -> (Vec<Arc<LogEntry>>, u64) {
    with_diagnostics(|state| {
        (
            state.logs.iter().cloned().collect(),
            state
                .dropped_logs
                .saturating_add(LOGS_DROPPED_DUE_TO_CONTENTION.load(Ordering::Relaxed)),
        )
    })
}

fn visible_log_history_snapshot(
    filter_lower: &str,
    limit: usize,
) -> (Vec<Arc<LogEntry>>, usize, usize, u64) {
    with_diagnostics(|state| {
        let mut visible = Vec::with_capacity(limit.min(state.logs.len()));
        let mut matching = 0usize;
        for entry in state.logs.iter().rev() {
            if filter_lower.is_empty() || entry.searchable.contains(filter_lower) {
                matching = matching.saturating_add(1);
                if visible.len() < limit {
                    visible.push(Arc::clone(entry));
                }
            }
        }
        (
            visible,
            state.logs.len(),
            matching,
            state
                .dropped_logs
                .saturating_add(LOGS_DROPPED_DUE_TO_CONTENTION.load(Ordering::Relaxed)),
        )
    })
}

fn set_debug_window_open(open: bool) {
    let monitoring = with_diagnostics(|state| {
        state.debug_window_open = open;
        DEBUG_WINDOW_VISIBLE.store(open, Ordering::Relaxed);
        FRAME_SAMPLING_ENABLED.store(open && state.monitoring, Ordering::Relaxed);
        open && state.monitoring
    });
    reset_frame_clock();
    crate::io_metrics::set_debug_enabled(monitoring);
}

fn set_monitoring(enabled: bool) {
    with_diagnostics(|state| {
        if state.monitoring != enabled {
            state.monitoring_generation = state.monitoring_generation.wrapping_add(1);
        }
        state.monitoring = enabled;
        MONITORING_ENABLED.store(enabled, Ordering::Relaxed);
        FRAME_SAMPLING_ENABLED.store(enabled && state.debug_window_open, Ordering::Relaxed);
        state.status = Some(if enabled {
            "Monitoring resumed.".to_owned()
        } else {
            "Monitoring paused. New logs, counters, and frame samples are not collected.".to_owned()
        });
    });
    reset_frame_clock();
    let debug_window_open = with_diagnostics(|state| state.debug_window_open);
    crate::io_metrics::set_debug_enabled(enabled && debug_window_open);
}

fn clear_logs() {
    LOGS_DROPPED_DUE_TO_CONTENTION.store(0, Ordering::Relaxed);
    let removed = with_diagnostics(|state| {
        state.dropped_logs = 0;
        state.status = Some("Diagnostic log cleared.".to_owned());
        std::mem::take(&mut state.logs)
    });
    // Free potentially large message strings away from the UI/event-loop thread.
    let _ = std::thread::Builder::new()
        .name("jpeg-viewer-debug-log-cleanup".to_owned())
        .spawn(move || drop(removed));
}

fn reset_counters() {
    crate::io_metrics::reset_counters();
    let old_decodes = with_diagnostics(|state| {
        state.monitoring_generation = state.monitoring_generation.wrapping_add(1);
        state.cpu_percent = None;
        state.process_memory_bytes = None;
        state.system_memory_percent = None;
        state.system_memory_available_bytes = None;
        state.gpu = None;
        state.status =
            Some("Diagnostic counters, frame history, and decoder history reset.".to_owned());
        std::mem::take(&mut state.decode_samples)
    });
    // Match the sampler's lock order (telemetry, then frame history) to avoid
    // lock inversion while Reset is clicked during active sampling.
    *performance_telemetry()
        .write()
        .unwrap_or_else(|poisoned| poisoned.into_inner()) = PerformanceTelemetry::default();
    let old_frames = {
        let mut history = frame_history()
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        history.last_frame_at = None;
        std::mem::take(&mut history.frames)
    };
    let _ = std::thread::Builder::new()
        .name("jpeg-viewer-debug-history-cleanup".to_owned())
        .spawn(move || drop((old_frames, old_decodes)));
}

fn set_status(message: impl Into<String>) {
    with_diagnostics(|state| state.status = Some(message.into()));
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum DebugTab {
    #[default]
    Overview,
    Startup,
    Performance,
    Graphics,
    Loading,
    Cache,
    EguiUi,
    EguiTools,
    TextureAllocations,
    EguiStyleDebug,
    System,
    Io,
    Logs,
}

impl DebugTab {
    const ALL: [(Self, &'static str); 13] = [
        (Self::Overview, "Overview"),
        (Self::Startup, "Startup timings"),
        (Self::Performance, "Performance"),
        (Self::Graphics, "Graphics"),
        (Self::Loading, "Image loading"),
        (Self::Cache, "Cache & workers"),
        (Self::EguiUi, "Window & UI"),
        (Self::EguiTools, "egui built-in tools"),
        (Self::TextureAllocations, "Texture allocations"),
        (Self::EguiStyleDebug, "egui > Style > Debug"),
        (Self::System, "System"),
        (Self::Io, "I/O diagnostics"),
        (Self::Logs, "Logs & errors"),
    ];
}

impl ViewerApp {
    pub(crate) fn toggle_debug_window(&mut self, ctx: &egui::Context) {
        let viewport_id = egui::ViewportId::from_hash_of(DEBUG_VIEWPORT_ID);
        if self.show_debug_window {
            self.show_debug_window = false;
            set_debug_window_open(false);
            ctx.send_viewport_cmd_to(viewport_id, egui::ViewportCommand::Close);
            ctx.data_mut(|data| {
                data.remove::<bool>(egui::Id::unique(DEBUG_INITIALIZED_ID));
                data.remove::<Arc<RwLock<AppReportSnapshot>>>(egui::Id::unique(
                    DEBUG_APP_SNAPSHOT_ID,
                ));
            });
        } else {
            // Geometry is initialized on each opening and never written to
            // settings, so the next opening starts at the default centered size.
            // Reset the inspection target too: every new Debug window session
            // starts by inspecting the main viewer, never the Debug window.
            ctx.data_mut(|data| {
                data.remove::<bool>(egui::Id::unique(DEBUG_INITIALIZED_ID));
                data.remove::<Arc<RwLock<AppReportSnapshot>>>(egui::Id::unique(
                    DEBUG_APP_SNAPSHOT_ID,
                ));
                data.insert_temp(egui::Id::unique(DEBUG_TARGET_ID), egui::ViewportId::ROOT);
            });
            DEBUG_CLOSE_REQUESTED.store(false, Ordering::Relaxed);
            self.show_debug_window = true;
            set_debug_window_open(true);
        }
        ctx.request_repaint();
    }

    pub(crate) fn render_debug_window(&mut self, ctx: &egui::Context) {
        deliver_pending_clipboard_reports(ctx);

        let initialized_id = egui::Id::unique(DEBUG_INITIALIZED_ID);
        if DEBUG_CLOSE_REQUESTED.swap(false, Ordering::Relaxed) {
            self.show_debug_window = false;
            set_debug_window_open(false);
            ctx.data_mut(|data| data.remove::<bool>(initialized_id));
            ctx.data_mut(|data| {
                data.remove::<Arc<RwLock<AppReportSnapshot>>>(egui::Id::unique(
                    DEBUG_APP_SNAPSHOT_ID,
                ))
            });
        }
        if !self.show_debug_window {
            return;
        }
        ensure_background_workers();

        let snapshot_id = egui::Id::unique(DEBUG_APP_SNAPSHOT_ID);
        let shared_snapshot =
            ctx.data(|data| data.get_temp::<Arc<RwLock<AppReportSnapshot>>>(snapshot_id));
        let shared_snapshot = if let Some(shared) = shared_snapshot {
            shared
        } else {
            let shared = Arc::new(RwLock::new(capture_debug_app_snapshot(self, ctx)));
            ctx.data_mut(|data| data.insert_temp(snapshot_id, Arc::clone(&shared)));
            shared
        };

        // The application state snapshot is refreshed once per second, not on
        // every main-viewer repaint. Deferred viewport rendering then proceeds
        // independently without forcing the viewer to repaint at the Debug
        // window's refresh rate.
        let refresh_due = match shared_snapshot.try_read() {
            Ok(current) => current.updated_at.elapsed() >= Duration::from_secs(1),
            Err(std::sync::TryLockError::Poisoned(poisoned)) => {
                poisoned.into_inner().updated_at.elapsed() >= Duration::from_secs(1)
            }
            Err(std::sync::TryLockError::WouldBlock) => false,
        };
        if refresh_due {
            let updated = capture_debug_app_snapshot(self, ctx);
            if let Ok(mut current) = shared_snapshot.try_write() {
                *current = updated;
            }
        }

        let viewport_id = egui::ViewportId::from_hash_of(DEBUG_VIEWPORT_ID);
        let default_size = egui::vec2(1_160.0, 780.0);
        let initialized = ctx.data(|data| data.get_temp::<bool>(initialized_id).unwrap_or(false));
        let mut builder = egui::ViewportBuilder::default()
            .with_app_id("com.jpegviewer.JpegViewer")
            .with_icon(crate::application_window_icon_data())
            .with_title("Debug & Diagnostics · JPEG Viewer")
            .with_min_inner_size([820.0, 560.0])
            .with_resizable(true)
            .with_decorations(true)
            .with_transparent(false)
            .with_clamp_size_to_monitor_size(true);
        if !initialized {
            builder = builder
                .with_inner_size(default_size)
                .with_position(crate::app::settings_menu::centered_on_main_monitor(
                    ctx,
                    default_size,
                ))
                .with_active(true);
            ctx.data_mut(|data| data.insert_temp(initialized_id, true));
        }

        let shared_snapshot = Arc::clone(&shared_snapshot);
        ctx.show_viewport_deferred(viewport_id, builder, move |ui, _class| {
            let viewport_ctx = ui.ctx().clone();
            crate::app::ui::render_visibility_recovery_shield(&viewport_ctx);
            let app_snapshot = match shared_snapshot.try_read() {
                Ok(snapshot) => snapshot.clone(),
                Err(std::sync::TryLockError::Poisoned(poisoned)) => poisoned.into_inner().clone(),
                Err(std::sync::TryLockError::WouldBlock) => {
                    ui.ctx().request_repaint_after(Duration::from_millis(16));
                    return;
                }
            };
            render_debug_window_contents(&app_snapshot, ui);
        });
    }
}

fn render_debug_window_contents(app: &AppReportSnapshot, ui: &mut egui::Ui) {
    let viewport_ctx = ui.ctx().clone();
    deliver_pending_clipboard_reports(&viewport_ctx);
    // egui Style::debug is shared by the main viewer. Keep the diagnostics
    // window itself free of the overlays it is configuring.
    ui.style_mut().debug = Default::default();
    if viewport_ctx
        .input(|input| input.viewport().close_requested() || input.key_pressed(egui::Key::F12))
    {
        DEBUG_CLOSE_REQUESTED.store(true, Ordering::Relaxed);
        viewport_ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        viewport_ctx.request_repaint();
        viewport_ctx.request_repaint_of(egui::ViewportId::ROOT);
        return;
    }

    let [r, g, b, _] = ui.visuals().panel_fill.to_srgba_unmultiplied();
    ui.painter().rect_filled(
        ui.max_rect(),
        crate::ui_theme::square_corner_radius(ui.ctx()),
        egui::Color32::from_rgb(r, g, b),
    );

    egui::Frame::new()
        .inner_margin(egui::Margin::same(14))
        .show(ui, |ui| {
            ui.horizontal(|header| {
                header.vertical(|brand| {
                    brand.label(
                        egui::RichText::new("JPEG Viewer · Debug & Diagnostics")
                            .size(18.0)
                            .strong(),
                    );
                    brand.label(
                        egui::RichText::new(format!(
                            "v{} · debug_assertions enabled · F12 to toggle",
                            env!("CARGO_PKG_VERSION")
                        ))
                        .small()
                        .weak(),
                    );
                });
                header.with_layout(egui::Layout::right_to_left(egui::Align::Center), |right| {
                    if right
                        .add(crate::app::ui::AppButton::new("×").min_size(egui::vec2(32.0, 30.0)))
                        .on_hover_text("Close Debug Window")
                        .clicked()
                    {
                        DEBUG_CLOSE_REQUESTED.store(true, Ordering::Relaxed);
                        right.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
                        right.ctx().request_repaint();
                        right.ctx().request_repaint_of(egui::ViewportId::ROOT);
                    }
                });
            });

            ui.add_space(8.0);
            let (target_viewport_id, target_label) = render_debug_toolbar(app, ui, &viewport_ctx);
            ui.add_space(7.0);
            ui.separator();
            ui.add_space(7.0);
            render_debug_tabs(app, ui, &viewport_ctx, target_viewport_id, &target_label);
        });

    // This repaint belongs to the deferred child viewport. It does not force
    // the main viewer to repaint just to refresh diagnostics.
    viewport_ctx.request_repaint_after(Duration::from_millis(250));
}

fn available_debug_targets(ctx: &egui::Context) -> Vec<(egui::ViewportId, String)> {
    let debug_viewport_id = egui::ViewportId::from_hash_of(DEBUG_VIEWPORT_ID);
    let mut targets = ctx.input_for(egui::ViewportId::ROOT, |input| {
        input
            .raw
            .viewports
            .iter()
            .filter(|(viewport_id, info)| {
                **viewport_id != debug_viewport_id && !info.close_requested()
            })
            .map(|(viewport_id, info)| {
                let label = if *viewport_id == egui::ViewportId::ROOT {
                    "Main viewer".to_owned()
                } else {
                    info.title
                        .clone()
                        .filter(|title| !title.trim().is_empty())
                        .unwrap_or_else(|| format!("Application window ({viewport_id:?})"))
                };
                (*viewport_id, label)
            })
            .collect::<Vec<_>>()
    });

    // The main viewer is the safe default and should remain selectable even if
    // a platform integration temporarily omits it from RawInput::viewports.
    if !targets
        .iter()
        .any(|(viewport_id, _)| *viewport_id == egui::ViewportId::ROOT)
    {
        targets.push((egui::ViewportId::ROOT, "Main viewer".to_owned()));
    }

    targets.sort_by_key(|(viewport_id, _)| {
        if *viewport_id == egui::ViewportId::ROOT {
            0
        } else {
            1
        }
    });
    targets
}

fn render_debug_toolbar(
    app: &AppReportSnapshot,
    ui: &mut egui::Ui,
    app_ctx: &egui::Context,
) -> (egui::ViewportId, String) {
    let targets = available_debug_targets(app_ctx);
    let target_state_id = egui::Id::unique(DEBUG_TARGET_ID);
    let mut target_viewport_id = app_ctx
        .data(|data| data.get_temp::<egui::ViewportId>(target_state_id))
        .unwrap_or(egui::ViewportId::ROOT);
    if !targets
        .iter()
        .any(|(viewport_id, _)| *viewport_id == target_viewport_id)
    {
        target_viewport_id = egui::ViewportId::ROOT;
    }

    let selected_label = targets
        .iter()
        .find(|(viewport_id, _)| *viewport_id == target_viewport_id)
        .map(|(_, label)| label.clone())
        .unwrap_or_else(|| "Main viewer".to_owned());

    ui.horizontal_wrapped(|ui| {
        ui.label(egui::RichText::new("Inspect window:").strong());
        egui::ComboBox::from_id_salt("jpeg_viewer_debug_target_window")
            .selected_text(&selected_label)
            .show_ui(ui, |ui| {
                for (viewport_id, label) in &targets {
                    ui.selectable_value(&mut target_viewport_id, *viewport_id, label);
                }
            });
        ui.label(
            egui::RichText::new("The Debug window is excluded.")
                .small()
                .weak(),
        );
    });
    app_ctx.data_mut(|data| data.insert_temp(target_state_id, target_viewport_id));

    let target_label = targets
        .iter()
        .find(|(viewport_id, _)| *viewport_id == target_viewport_id)
        .map(|(_, label)| label.clone())
        .unwrap_or_else(|| "Main viewer".to_owned());

    let current = snapshot();
    ui.horizontal_wrapped(|ui| {
        let monitoring_label = if current.monitoring {
            "Pause monitoring"
        } else {
            "Resume monitoring"
        };
        if crate::app::ui::button(ui, monitoring_label).clicked() {
            set_monitoring(!current.monitoring);
        }
        if crate::app::ui::button(ui, "Clear logs").clicked() {
            clear_logs();
        }
        if crate::app::ui::button(ui, "Reset diagnostic counters").clicked() {
            reset_counters();
        }
        let report_busy = REPORT_WORKER_RUNNING.load(Ordering::Relaxed);
        if ui
            .add(crate::app::ui::AppButton::new("Copy all diagnostics").enabled(!report_busy))
            .clicked()
            && REPORT_WORKER_RUNNING
                .compare_exchange(false, true, Ordering::Relaxed, Ordering::Relaxed)
                .is_ok()
        {
            let app_snapshot = app.clone();
            let report_ctx = app_ctx.clone();
            let report_target_label = target_label.clone();
            let repaint_ctx = ui.ctx().clone();
            let worker = std::thread::Builder::new()
                .name("jpeg-viewer-debug-report-copy".to_owned())
                .spawn(move || {
                    let _running = ReportWorkerGuard;
                    let report_snapshot = capture_report_snapshot(
                        &app_snapshot,
                        &report_ctx,
                        target_viewport_id,
                        &report_target_label,
                    );
                    let report = build_report(report_snapshot);
                    pending_clipboard_reports()
                        .lock()
                        .unwrap_or_else(|poisoned| poisoned.into_inner())
                        .push_back(report);
                    repaint_ctx.request_repaint();
                });
            if let Err(error) = worker {
                REPORT_WORKER_RUNNING.store(false, Ordering::Relaxed);
                set_status(format!("Could not start report worker: {error}"));
            } else {
                set_status("Preparing diagnostic report for the clipboard in the background…");
            }
        }
        if ui
            .add(crate::app::ui::AppButton::new("Export report…").enabled(!report_busy))
            .clicked()
        {
            let selected = rfd::FileDialog::new()
                .add_filter("Text report", &["txt"])
                .set_file_name("jpeg-viewer-debug-report.txt")
                .save_file();
            if let Some(path) = selected {
                if REPORT_WORKER_RUNNING
                    .compare_exchange(false, true, Ordering::Relaxed, Ordering::Relaxed)
                    .is_ok()
                {
                    let app_snapshot = app.clone();
                    let report_ctx = app_ctx.clone();
                    let report_target_label = target_label.clone();
                    let display_path = path.display().to_string();
                    let worker = std::thread::Builder::new()
                        .name("jpeg-viewer-debug-report-export".to_owned())
                        .spawn(move || {
                            let _running = ReportWorkerGuard;
                            let report_snapshot = capture_report_snapshot(
                                &app_snapshot,
                                &report_ctx,
                                target_viewport_id,
                                &report_target_label,
                            );
                            let report = build_report(report_snapshot);
                            let status = match std::fs::write(&path, report) {
                                Ok(()) => format!("Report exported to {display_path}"),
                                Err(error) => format!("Could not export report: {error}"),
                            };
                            set_status(status);
                        });
                    if let Err(error) = worker {
                        REPORT_WORKER_RUNNING.store(false, Ordering::Relaxed);
                        set_status(format!("Could not start report export worker: {error}"));
                    } else {
                        set_status("Generating and exporting diagnostic report in the background…");
                    }
                }
            }
        }
    });

    if let Some(status) = current.status {
        ui.label(egui::RichText::new(status).small().weak());
    }
    (target_viewport_id, target_label)
}

fn render_debug_tabs(
    app: &AppReportSnapshot,
    ui: &mut egui::Ui,
    app_ctx: &egui::Context,
    target_viewport_id: egui::ViewportId,
    target_label: &str,
) {
    let tab_id = egui::Id::unique(DEBUG_TAB_ID);
    let mut active_tab = ui
        .ctx()
        .data(|data| data.get_temp::<DebugTab>(tab_id).unwrap_or_default());

    let available_size = ui.available_size_before_wrap();
    let sidebar_width = (available_size.x * 0.24).clamp(164.0, 198.0);
    let content_height = available_size.y.max(0.0);

    ui.horizontal(|ui| {
        ui.allocate_ui_with_layout(
            egui::vec2(sidebar_width, content_height),
            egui::Layout::top_down(egui::Align::Min),
            |sidebar| {
                sidebar.set_width(sidebar_width);
                sidebar.label(
                    egui::RichText::new("DEBUG SECTIONS")
                        .strong()
                        .small()
                        .weak(),
                );
                sidebar.add_space(5.0);
                egui::ScrollArea::vertical()
                    .id_salt("jpeg_viewer_debug_tab_navigation")
                    .auto_shrink([false, false])
                    .show(sidebar, |tabs| {
                        tabs.set_width(sidebar_width);
                        for (tab, label) in DebugTab::ALL {
                            let tab_width = tabs.available_width();
                            let button = crate::app::ui::AppButton::new(label)
                                .selected(active_tab == tab)
                                .accessible_name(label)
                                .min_size(egui::vec2(tab_width, 31.0));
                            if tabs.add_sized([tab_width, 31.0], button).clicked() {
                                active_tab = tab;
                            }
                        }
                    });
            },
        );

        ui.separator();

        let content_width = ui.available_width().max(0.0);
        ui.allocate_ui_with_layout(
            egui::vec2(content_width, content_height),
            egui::Layout::top_down(egui::Align::Min),
            |content_area| {
                content_area.set_width(content_width);
                egui::ScrollArea::vertical()
                    .id_salt("jpeg_viewer_debug_content")
                    .auto_shrink([false, false])
                    .show(content_area, |content| match active_tab {
                        DebugTab::Overview => render_overview(app, content),
                        DebugTab::Startup => render_startup(content),
                        DebugTab::Performance => render_performance(app, content),
                        DebugTab::Graphics => render_graphics(app, content),
                        DebugTab::Loading => render_loading(app, content),
                        DebugTab::Cache => render_cache(app, content),
                        DebugTab::EguiUi => {
                            render_egui_ui(app, content, app_ctx, target_viewport_id, target_label)
                        }
                        DebugTab::EguiTools => {
                            render_egui_tools(app_ctx, content, target_viewport_id, target_label)
                        }
                        DebugTab::TextureAllocations => {
                            render_texture_allocations(app, content, app_ctx)
                        }
                        DebugTab::EguiStyleDebug => {
                            render_egui_style_debug(app_ctx, target_viewport_id, content)
                        }
                        DebugTab::System => render_system(content),
                        DebugTab::Io => render_io(content),
                        DebugTab::Logs => render_logs(content),
                    });
            },
        );
    });

    ui.ctx()
        .data_mut(|data| data.insert_temp(tab_id, active_tab));
}

fn render_overview(app: &AppReportSnapshot, ui: &mut egui::Ui) {
    let data = snapshot();
    let latest = latest_frame_snapshot();
    let fps = latest.map(|sample| sample.fps).unwrap_or(app.current_fps);
    let frame_ms = latest.map(|sample| sample.frame_interval_ms);
    let io = crate::io_metrics::snapshot();
    let image_texture_bytes = app.estimated_image_texture_bytes;

    ui.label(egui::RichText::new("Live status").strong().size(16.0));
    ui.add_space(7.0);
    ui.columns(4, |columns| {
        metric_card(&mut columns[0], "Frame rate", format_fps(fps));
        metric_card(
            &mut columns[1],
            "Frame interval",
            frame_ms
                .map(format_ms)
                .unwrap_or_else(|| "Waiting…".to_owned()),
        );
        metric_card(
            &mut columns[2],
            "Images in collection",
            app.collection_entries.to_string(),
        );
        metric_card(
            &mut columns[3],
            "Cached image textures",
            app.image_cache_textures.to_string(),
        );
    });
    ui.add_space(9.0);
    ui.columns(4, |columns| {
        metric_card(
            &mut columns[0],
            "Preload jobs",
            app.preload_tasks.to_string(),
        );
        metric_card(
            &mut columns[1],
            "Sidebar thumbnails",
            app.sidebar_thumbnail_textures.to_string(),
        );
        metric_card(
            &mut columns[2],
            "Estimated texture data",
            format_bytes(image_texture_bytes),
        );
        metric_card(
            &mut columns[3],
            "Source bytes read",
            format_bytes(io.source_bytes),
        );
    });

    ui.add_space(14.0);
    ui.label(
        egui::RichText::new("Current application state")
            .strong()
            .size(16.0),
    );
    egui::Grid::new("jpeg_viewer_debug_overview_grid")
        .num_columns(2)
        .striped(true)
        .spacing([16.0, 5.0])
        .show(ui, |ui| {
            metric_row(ui, "Workspace", app.workspace.clone());
            metric_row(ui, "Loading state", app.loading_state.clone());
            metric_row(ui, "Current index", app.current_index.clone());
            metric_row(ui, "Zoom", format!("{:.1}%", app.zoom * 100.0));
            metric_row(
                ui,
                "Pan",
                format!("x {:.1} · y {:.1}", app.pan_x, app.pan_y),
            );
            metric_row(ui, "Overlay visible", yes_no(app.overlay_visible));
            metric_row(ui, "Idle mode", yes_no(app.is_idle));
            metric_row(ui, "Animation active", yes_no(app.is_animating));
            metric_row(
                ui,
                "Monitoring",
                if data.monitoring { "Running" } else { "Paused" }.to_owned(),
            );
            metric_row(
                ui,
                "Diagnostic uptime",
                format_duration(data.started_at.elapsed()),
            );
            ui.end_row();
        });

    ui.add_space(12.0);
    if app.image_error != "None" {
        ui.label(egui::RichText::new("Current image error").strong());
        ui.colored_label(ui.visuals().error_fg_color, &app.image_error);
    }
}

fn render_startup(ui: &mut egui::Ui) {
    let measurements = startup_measurements_snapshot();
    let total_elapsed_ms = startup_elapsed_ms(Instant::now());
    let home_content_ms = measurements
        .iter()
        .find(|measurement| measurement.name == "Compose first Home UI pass")
        .map(|measurement| format!("{:.2} ms", measurement.completed_ms))
        .unwrap_or_else(|| "Pending".to_owned());
    let first_preview_ms = measurements
        .iter()
        .find(|measurement| measurement.name == "First Home preview texture available")
        .map(|measurement| format!("{:.2} ms", measurement.completed_ms))
        .unwrap_or_else(|| "Not reached".to_owned());
    let session_restore_ms = {
        let stage_duration = |name: &str| {
            measurements
                .iter()
                .find(|measurement| measurement.name == name)
                .map(|measurement| measurement.duration_ms)
        };
        let read = stage_duration("Read and parse workspace session (background)");
        let prepare = stage_duration("Prepare restored workspace in background");
        let apply = stage_duration("Apply prepared workspace session");
        if read.is_none() && prepare.is_none() && apply.is_none() {
            "Not reached".to_owned()
        } else {
            format!(
                "Read {} · prepare {} · apply {}",
                read.map(|value| format!("{value:.2} ms"))
                    .unwrap_or_else(|| "—".to_owned()),
                prepare
                    .map(|value| format!("{value:.2} ms"))
                    .unwrap_or_else(|| "—".to_owned()),
                apply
                    .map(|value| format!("{value:.2} ms"))
                    .unwrap_or_else(|| "—".to_owned()),
            )
        }
    };

    ui.heading("Startup timings");
    ui.label(
        egui::RichText::new(
            "Process-relative milestones and measured initialization spans. Collection is debug-build-only and does not depend on Debug-window monitoring.",
        )
        .small()
        .weak(),
    );
    ui.add_space(8.0);

    ui.columns(4, |columns| {
        metric_card(
            &mut columns[0],
            "Elapsed since application entry",
            format!("{total_elapsed_ms:.2} ms"),
        );
        metric_card(
            &mut columns[1],
            "Time to first Home content",
            home_content_ms,
        );
        metric_card(
            &mut columns[2],
            "Time to first Home preview",
            first_preview_ms,
        );
        metric_card(&mut columns[3], "Session restore work", session_restore_ms);
    });

    ui.add_space(10.0);
    ui.horizontal_wrapped(|ui| {
        if crate::app::ui::button(ui, "Copy startup timings").clicked() {
            ui.ctx().copy_text(startup_report_text(&measurements));
        }
        ui.label(
            egui::RichText::new(
                "Times are from main() entry. A zero duration indicates an event marker, not a measured operation.",
            )
            .small()
            .weak(),
        );
    });

    ui.add_space(8.0);
    if measurements.is_empty() {
        ui.label("No startup measurements have been recorded.");
        return;
    }

    egui::ScrollArea::horizontal()
        .id_salt("jpeg_viewer_startup_timing_table_horizontal")
        .show(ui, |ui| {
            egui::Grid::new("jpeg_viewer_startup_timing_table")
                .num_columns(5)
                .striped(true)
                .spacing([12.0, 6.0])
                .show(ui, |ui| {
                    for heading in ["Stage", "Start", "Duration", "Completed", "Result / notes"] {
                        ui.label(egui::RichText::new(heading).strong());
                    }
                    ui.end_row();
                    for measurement in &measurements {
                        ui.label(if measurement.is_event {
                            egui::RichText::new(&measurement.name).strong()
                        } else {
                            egui::RichText::new(&measurement.name)
                        });
                        ui.label(format!("{:.2} ms", measurement.started_ms));
                        ui.label(if measurement.is_event {
                            "—".to_owned()
                        } else {
                            format!("{:.2} ms", measurement.duration_ms)
                        });
                        ui.label(format!("{:.2} ms", measurement.completed_ms));
                        ui.label(&measurement.detail);
                        ui.end_row();
                    }
                });
        });

    ui.add_space(12.0);
    ui.label(egui::RichText::new("Measurement notes").strong());
    ui.label(
        egui::RichText::new(
            "The native-window/renderer-ready marker is recorded when eframe invokes the app creator, after renderer and viewport initialization. It is not a GPU-only timing. The Home marker records when Home content has been composed by egui; it cannot prove the compositor has presented the pixels. Background Home-link loading and first preview availability are recorded separately. Home folder preview search has its own nested measurement and stops at the first supported image in the same path order as a full folder listing. Settings parsing is also measured separately inside the overall settings-load span. Full installed-theme catalog discovery is measured here when Appearance settings are opened; it is deferred and is not part of the initial Home startup path.",
        )
        .small()
        .weak(),
    );
}

fn startup_report_text(measurements: &[StartupMeasurement]) -> String {
    let mut output = String::from(
        "JPEG Viewer startup timings\nTimes are milliseconds relative to main() entry.\n\n",
    );
    for measurement in measurements {
        let kind = if measurement.is_event {
            "event"
        } else {
            "span"
        };
        let duration = if measurement.is_event {
            "—".to_owned()
        } else {
            format!("{:.2} ms", measurement.duration_ms)
        };
        let _ = writeln!(
            output,
            "{kind} | {} | start {:.2} ms | duration {duration} | complete {:.2} ms | {}",
            measurement.name,
            measurement.started_ms,
            measurement.completed_ms,
            measurement.detail.replace('\n', " "),
        );
    }
    output
}

fn render_performance(app: &AppReportSnapshot, ui: &mut egui::Ui) {
    let data = snapshot();
    let frames = frame_graph_snapshot();
    let latest = frames.last();
    let fps = latest.map(|sample| sample.fps).unwrap_or(app.current_fps);
    let interval = latest.map(|sample| sample.frame_interval_ms);

    ui.label(egui::RichText::new("Live performance").strong().size(16.0));
    ui.columns(4, |columns| {
        metric_card(&mut columns[0], "FPS", format_fps(fps));
        metric_card(
            &mut columns[1],
            "Frame interval",
            interval
                .map(format_ms)
                .unwrap_or_else(|| "Waiting…".to_owned()),
        );
        metric_card(
            &mut columns[2],
            "System CPU",
            data.cpu_percent
                .map(|value| format!("{value:.1}%"))
                .unwrap_or_else(|| "Unavailable".to_owned()),
        );
        metric_card(
            &mut columns[3],
            "GPU utilization",
            data.gpu
                .as_ref()
                .and_then(|gpu| gpu.utilization_percent)
                .map(|value| format!("{value:.1}%"))
                .unwrap_or_else(|| "Unavailable".to_owned()),
        );
    });
    ui.add_space(8.0);
    ui.columns(3, |columns| {
        metric_card(
            &mut columns[0],
            "Process resident memory",
            data.process_memory_bytes
                .map(format_bytes)
                .unwrap_or_else(|| "Unavailable".to_owned()),
        );
        metric_card(
            &mut columns[1],
            "System RAM in use",
            data.system_memory_percent
                .map(|value| format!("{value:.1}%"))
                .unwrap_or_else(|| "Unavailable".to_owned()),
        );
        metric_card(
            &mut columns[2],
            "GPU memory",
            data.gpu
                .as_ref()
                .and_then(|gpu| Some((gpu.memory_used_mib?, gpu.memory_total_mib?)))
                .map(|(used, total)| format!("{used:.0} / {total:.0} MiB"))
                .unwrap_or_else(|| "Unavailable".to_owned()),
        );
    });
    ui.add_space(8.0);
    ui.label(
        egui::RichText::new(
            "The frame interval includes application repaint throttling and idle scheduling; it is not a pure CPU render-time measurement.",
        )
        .small()
        .weak(),
    );
    ui.add_space(12.0);
    render_history_graph(
        ui,
        "Frame interval · last 60 seconds",
        &frames,
        GraphValue::FrameMs,
    );
    ui.add_space(14.0);
    render_history_graph(
        ui,
        "Effective FPS · last 60 seconds",
        &frames,
        GraphValue::Fps,
    );
    if frames.iter().any(|sample| sample.cpu_percent.is_some()) {
        ui.add_space(14.0);
        render_history_graph(
            ui,
            "System CPU utilization · last 60 seconds",
            &frames,
            GraphValue::Cpu,
        );
    }
    if frames.iter().any(|sample| sample.gpu_percent.is_some()) {
        ui.add_space(14.0);
        render_history_graph(
            ui,
            "GPU utilization · last 60 seconds",
            &frames,
            GraphValue::Gpu,
        );
    }
    if frames
        .iter()
        .any(|sample| sample.process_memory_mib.is_some())
    {
        ui.add_space(14.0);
        render_history_graph(
            ui,
            "Process resident memory · MiB · last 60 seconds",
            &frames,
            GraphValue::ProcessMemory,
        );
    }
    if frames
        .iter()
        .any(|sample| sample.system_memory_percent.is_some())
    {
        ui.add_space(14.0);
        render_history_graph(
            ui,
            "System RAM utilization · last 60 seconds",
            &frames,
            GraphValue::SystemMemory,
        );
    }
    ui.add_space(8.0);
    ui.label(
        egui::RichText::new(format!(
            "{} samples retained · 60-second rolling history · {}",
            frames.len(),
            if data.monitoring {
                "monitoring active"
            } else {
                "monitoring paused"
            }
        ))
        .small()
        .weak(),
    );
}

#[derive(Clone, Copy)]
enum GraphValue {
    FrameMs,
    Fps,
    Cpu,
    Gpu,
    ProcessMemory,
    SystemMemory,
}

fn render_history_graph(
    ui: &mut egui::Ui,
    title: &str,
    samples: &[FrameSample],
    value: GraphValue,
) {
    ui.label(egui::RichText::new(title).strong());
    let desired_size = egui::vec2(ui.available_width().max(240.0), 190.0);
    let (rect, _) = ui.allocate_exact_size(desired_size, egui::Sense::hover());
    let visuals = ui.visuals().clone();
    let painter = ui.painter_at(rect);
    painter.rect_filled(
        rect,
        crate::ui_theme::widget_corner_radius(ui.ctx()),
        visuals.extreme_bg_color,
    );

    let plot = egui::Rect::from_min_max(
        egui::pos2(rect.left() + 46.0, rect.top() + 12.0),
        egui::pos2(rect.right() - 12.0, rect.bottom() - 26.0),
    );
    if !plot.is_positive() {
        return;
    }

    let now = Instant::now();
    let value_of = |sample: &FrameSample| match value {
        GraphValue::FrameMs => Some(sample.frame_interval_ms),
        GraphValue::Fps => Some(sample.fps),
        GraphValue::Cpu => sample.cpu_percent,
        GraphValue::Gpu => sample.gpu_percent,
        GraphValue::ProcessMemory => sample.process_memory_mib,
        GraphValue::SystemMemory => sample.system_memory_percent,
    };
    let max_value = samples
        .iter()
        .filter(|sample| now.duration_since(sample.at) <= HISTORY_WINDOW)
        .filter_map(value_of)
        .fold(0.0_f32, f32::max);
    let y_max = match value {
        GraphValue::FrameMs => (max_value * 1.15).clamp(16.7, 250.0),
        GraphValue::Fps => (max_value * 1.15).clamp(60.0, 300.0),
        GraphValue::Cpu | GraphValue::Gpu | GraphValue::SystemMemory => 100.0,
        GraphValue::ProcessMemory => (max_value * 1.15).max(1.0),
    };

    for step in 0..=4 {
        let fraction = step as f32 / 4.0;
        let y = egui::lerp(plot.bottom()..=plot.top(), fraction);
        painter.line_segment(
            [egui::pos2(plot.left(), y), egui::pos2(plot.right(), y)],
            egui::Stroke::new(0.6, visuals.widgets.noninteractive.bg_stroke.color),
        );
        let label_value = y_max * (1.0 - fraction);
        let label = match value {
            GraphValue::FrameMs => format!("{label_value:.0} ms"),
            GraphValue::Fps => format!("{label_value:.0}"),
            GraphValue::Cpu | GraphValue::Gpu | GraphValue::SystemMemory => {
                format!("{label_value:.0}%")
            }
            GraphValue::ProcessMemory => format!("{label_value:.0}"),
        };
        painter.text(
            egui::pos2(plot.left() - 7.0, y),
            egui::Align2::RIGHT_CENTER,
            label,
            egui::FontId::monospace(9.0),
            visuals.weak_text_color(),
        );
    }

    for (fraction, label) in [(0.0, "60s"), (0.5, "30s"), (1.0, "now")] {
        let x = egui::lerp(plot.left()..=plot.right(), fraction);
        painter.text(
            egui::pos2(x, plot.bottom() + 14.0),
            egui::Align2::CENTER_CENTER,
            label,
            egui::FontId::monospace(9.0),
            visuals.weak_text_color(),
        );
    }

    // A reference line marks the 60 FPS frame interval on the frame-time chart.
    if matches!(value, GraphValue::FrameMs) && y_max >= 16.7 {
        let y = plot.bottom() - (16.7 / y_max) * plot.height();
        painter.line_segment(
            [egui::pos2(plot.left(), y), egui::pos2(plot.right(), y)],
            egui::Stroke::new(1.0, visuals.weak_text_color()),
        );
    }

    // A 60-second history can contain tens of thousands of samples. Iterate
    // the full sequence to detect missing data and elapsed-time gaps, but only
    // emit around two points per horizontal pixel for drawing.
    let max_points = (plot.width().ceil() as usize * 2).clamp(2, 2_000);
    let stride = samples.len().div_ceil(max_points).max(1);
    let mut segments: Vec<Vec<egui::Pos2>> = Vec::new();
    let mut segment = Vec::new();
    let mut last_point: Option<egui::Pos2> = None;
    let mut previous_valid_at: Option<Instant> = None;

    let flush_segment = |segments: &mut Vec<Vec<egui::Pos2>>,
                         segment: &mut Vec<egui::Pos2>,
                         last_point: &mut Option<egui::Pos2>| {
        // Preserve the exact sample immediately before a missing value or gap,
        // even when it does not land on the downsampling stride.
        if let Some(point) = last_point.take()
            && segment.last().is_none_or(|existing| *existing != point)
        {
            segment.push(point);
        }
        if !segment.is_empty() {
            segments.push(std::mem::take(segment));
        }
    };

    for (index, sample) in samples.iter().enumerate() {
        let age = now.duration_since(sample.at).as_secs_f32();
        if age > HISTORY_WINDOW.as_secs_f32() {
            continue;
        }
        let Some(sample_value) = value_of(sample) else {
            flush_segment(&mut segments, &mut segment, &mut last_point);
            previous_valid_at = None;
            continue;
        };
        if previous_valid_at
            .is_some_and(|previous| sample.at.saturating_duration_since(previous) > MAX_GRAPH_GAP)
        {
            flush_segment(&mut segments, &mut segment, &mut last_point);
        }

        let x = plot.right() - (age / HISTORY_WINDOW.as_secs_f32()) * plot.width();
        let y = plot.bottom() - (sample_value.clamp(0.0, y_max) / y_max) * plot.height();
        let point = egui::pos2(x, y);
        last_point = Some(point);
        if segment.is_empty() || index % stride == 0 || index + 1 == samples.len() {
            segment.push(point);
        }
        previous_valid_at = Some(sample.at);
    }
    flush_segment(&mut segments, &mut segment, &mut last_point);

    if segments.is_empty() {
        painter.text(
            plot.center(),
            egui::Align2::CENTER_CENTER,
            "Waiting for viewer samples…",
            egui::FontId::proportional(12.0),
            visuals.weak_text_color(),
        );
    } else {
        for points in segments {
            if points.len() >= 2 {
                painter.add(egui::Shape::line(
                    points,
                    egui::Stroke::new(1.8, visuals.hyperlink_color),
                ));
            } else if let Some(point) = points.first() {
                painter.circle_filled(*point, 2.5, visuals.hyperlink_color);
            }
        }
    }
}

fn render_graphics(app: &AppReportSnapshot, ui: &mut egui::Ui) {
    let diagnostics = snapshot();

    ui.label(
        egui::RichText::new("Renderer and GPU telemetry")
            .strong()
            .size(16.0),
    );
    egui::Grid::new("jpeg_viewer_debug_graphics_grid")
        .num_columns(2)
        .striped(true)
        .spacing([18.0, 6.0])
        .show(ui, |ui| {
            let renderer_label = match app.active_graphics_renderer.as_str() {
                "wgpu" => "WGPU".to_owned(),
                "glow" => "Glow / OpenGL".to_owned(),
                other => format!("Unknown ({other})"),
            };
            metric_row(
                ui,
                "Preferred renderer",
                app.preferred_graphics_renderer.clone(),
            );
            metric_row(ui, "Active renderer", renderer_label);
            metric_row(
                ui,
                "Renderer fallback",
                app.graphics_renderer_fallback_reason
                    .clone()
                    .unwrap_or_else(|| "Not used".to_owned()),
            );
            metric_row(
                ui,
                "GPU model",
                diagnostics
                    .gpu
                    .as_ref()
                    .map(|gpu| gpu.name.clone())
                    .or_else(|| {
                        app.wgpu_diagnostics
                            .as_ref()
                            .map(|gpu| gpu.adapter_name.clone())
                    })
                    .unwrap_or_else(|| "GPU telemetry unavailable".to_owned()),
            );
            metric_row(
                ui,
                "Graphics driver",
                diagnostics
                    .gpu
                    .as_ref()
                    .map(|gpu| gpu.driver_version.clone())
                    .or_else(|| {
                        app.wgpu_diagnostics
                            .as_ref()
                            .map(|gpu| nonempty_or_unavailable(&gpu.driver))
                    })
                    .unwrap_or_else(|| "Unavailable from the active renderer".to_owned()),
            );
            metric_row(
                ui,
                "GPU utilization",
                diagnostics
                    .gpu
                    .as_ref()
                    .and_then(|gpu| gpu.utilization_percent)
                    .map(|value| format!("{value:.1}%"))
                    .unwrap_or_else(|| "Unavailable".to_owned()),
            );
            metric_row(
                ui,
                "GPU memory",
                diagnostics
                    .gpu
                    .as_ref()
                    .and_then(|gpu| Some((gpu.memory_used_mib?, gpu.memory_total_mib?)))
                    .map(|(used, total)| format!("{used:.0} / {total:.0} MiB"))
                    .unwrap_or_else(|| "Unavailable".to_owned()),
            );
            metric_row(
                ui,
                "GPU temperature",
                diagnostics
                    .gpu
                    .as_ref()
                    .and_then(|gpu| gpu.temperature_c)
                    .map(|value| format!("{value:.0} °C"))
                    .unwrap_or_else(|| "Unavailable".to_owned()),
            );
            ui.end_row();
        });

    if let Some(wgpu) = &app.wgpu_diagnostics {
        ui.add_space(10.0);
        ui.label(
            egui::RichText::new("WGPU adapter and device")
                .strong()
                .size(15.0),
        );
        egui::Grid::new("jpeg_viewer_debug_wgpu_grid")
            .num_columns(2)
            .striped(true)
            .spacing([18.0, 6.0])
            .show(ui, |ui| {
                metric_row(ui, "Adapter", wgpu.adapter_name.clone());
                metric_row(ui, "WGPU backend", wgpu.adapter_backend.clone());
                metric_row(ui, "Adapter type", wgpu.adapter_type.clone());
                metric_row(
                    ui,
                    "Vendor / device ID",
                    format!("{} / {}", wgpu.vendor_id, wgpu.device_id),
                );
                metric_row(ui, "Driver", nonempty_or_unavailable(&wgpu.driver));
                metric_row(
                    ui,
                    "Driver details",
                    nonempty_or_unavailable(&wgpu.driver_info),
                );
                metric_row(ui, "Surface format", wgpu.target_format.clone());
                metric_row(
                    ui,
                    "Maximum 2D texture dimension",
                    format!("{} px per dimension", wgpu.max_texture_dimension_2d),
                );
                metric_row(
                    ui,
                    "Maximum buffer size",
                    format_bytes(wgpu.max_buffer_size),
                );
                metric_row(
                    ui,
                    "Maximum storage binding",
                    format_bytes(wgpu.max_storage_buffer_binding_size),
                );
                let device_status = if let Some(details) = &wgpu.device_lost {
                    format!("Lost — {details}")
                } else if let Some(details) = &wgpu.fatal_error {
                    format!("Fatal GPU error — {details}")
                } else if wgpu.uncaptured_error_count > 0 {
                    format!(
                        "Available · {} uncaptured error(s)",
                        wgpu.uncaptured_error_count
                    )
                } else {
                    "Available · no uncaptured errors".to_owned()
                };
                metric_row(ui, "Device status", device_status);
                metric_row(
                    ui,
                    "Uncaptured errors",
                    wgpu.uncaptured_error_count.to_string(),
                );
                metric_row(
                    ui,
                    "WGPU allocator",
                    match (
                        wgpu.allocator_allocated_bytes,
                        wgpu.allocator_reserved_bytes,
                    ) {
                        (Some(allocated), Some(reserved)) => format!(
                            "{} allocated / {} reserved",
                            format_bytes(allocated),
                            format_bytes(reserved)
                        ),
                        _ => "Not exposed by this backend".to_owned(),
                    },
                );
                metric_row(
                    ui,
                    "Allocator allocations / blocks",
                    match (wgpu.allocator_allocation_count, wgpu.allocator_block_count) {
                        (Some(allocations), Some(blocks)) => format!("{allocations} / {blocks}"),
                        _ => "Unavailable".to_owned(),
                    },
                );
            });

        egui::CollapsingHeader::new(format!(
            "Available WGPU adapters ({})",
            wgpu.available_adapters.len()
        ))
        .default_open(false)
        .show(ui, |details| {
            if wgpu.available_adapters.is_empty() {
                details.label("Adapter enumeration is unavailable on this target.");
            } else {
                for adapter in &wgpu.available_adapters {
                    details.label(adapter);
                }
            }
        });
        egui::CollapsingHeader::new("Enabled WGPU device features")
            .default_open(false)
            .show(ui, |details| {
                details.label(
                    egui::RichText::new(&wgpu.enabled_features)
                        .monospace()
                        .small(),
                );
            });
        if !wgpu.recent_uncaptured_errors.is_empty() {
            egui::CollapsingHeader::new(format!(
                "Recent uncaptured WGPU errors ({})",
                wgpu.recent_uncaptured_errors.len()
            ))
            .default_open(true)
            .show(ui, |details| {
                let error_color = details.visuals().error_fg_color;
                for error in &wgpu.recent_uncaptured_errors {
                    details.colored_label(error_color, error);
                }
            });
        }
        if wgpu.device_lost.is_some() || wgpu.uncaptured_error_count > 0 {
            let error_color = ui.visuals().error_fg_color;
            ui.colored_label(
                error_color,
                "A device-loss event or uncaptured WGPU error was recorded. JPEG Viewer is closing this WGPU session and will restart with Glow automatically. The renderer preference is saved as Glow to prevent the same failure on the next launch.",
            );
        }
    }

    #[cfg(debug_assertions)]
    {
        if app.active_graphics_renderer == "wgpu"
            || app.wgpu_upload_performance.total_upload_bytes > 0
            || app.wgpu_upload_performance.tile_requests > 0
        {
            render_wgpu_upload_performance(
                &app.wgpu_upload_performance,
                app.active_graphics_renderer == "wgpu",
                ui,
            );
        }
    }

    #[cfg(not(debug_assertions))]
    if app.active_graphics_renderer == "wgpu" {
        ui.add_space(10.0);
        ui.label(
            egui::RichText::new(
                "Detailed WGPU performance measurements are disabled in release builds. Run `cargo run` to collect upload, mipmap and virtual-texture metrics.",
            )
            .small()
            .weak(),
        );
    }

    if app.active_graphics_renderer == "glow" && app.wgpu_diagnostics.is_none() {
        ui.add_space(6.0);
        ui.label(
            egui::RichText::new(
                "WGPU adapter details are unavailable in this session because the active renderer is Glow.",
            )
            .weak()
            .small(),
        );
    }

    if let Some(reason) = &app.graphics_renderer_fallback_reason {
        ui.add_space(6.0);
        let warning_color = ui.visuals().warn_fg_color;
        ui.colored_label(
            warning_color,
            format!(
                "WGPU failed during startup; this session is running on Glow. Reason: {reason}"
            ),
        );
    }

    ui.add_space(8.0);
    ui.label(
        egui::RichText::new(
            "Driver utilization, temperature, and total VRAM are supplied by available vendor telemetry. WGPU adapter capabilities and allocator figures are shown separately; allocator reports are backend-dependent.",
        )
        .small()
        .weak(),
    );
}

fn render_loading(app: &AppReportSnapshot, ui: &mut egui::Ui) {
    let decode_history = decode_history_snapshot();
    ui.label(
        egui::RichText::new("Current image and decoder pipeline")
            .strong()
            .size(16.0),
    );
    egui::Grid::new("jpeg_viewer_debug_loading_grid")
        .num_columns(2)
        .striped(true)
        .spacing([18.0, 6.0])
        .show(ui, |ui| {
            metric_row(ui, "Loading state", app.loading_state.clone());
            metric_row(ui, "Current path", app.current_path.clone());
            metric_row(ui, "File metadata name", app.file_metadata_name.clone());
            metric_row(ui, "Detected format", app.file_format.clone());
            metric_row(ui, "Original dimensions", app.original_dimensions.clone());
            metric_row(
                ui,
                "Current texture size",
                dimensions_text(app.active_texture_size),
            );
            metric_row(ui, "Source file size", app.source_file_size.clone());
            metric_row(
                ui,
                "Estimated decoded size",
                app.estimated_decoded_size.clone(),
            );
            metric_row(ui, "Animated", app.animated.clone());
            metric_row(ui, "Preview mode", yes_no(app.is_preview));
            metric_row(ui, "Active preload tasks", app.preload_tasks.to_string());
            metric_row(ui, "Preloading indices", app.preloading_indices.to_string());
            metric_row(ui, "Preload workers", app.preload_workers.to_string());
            metric_row(
                ui,
                "Preload scheduler active",
                yes_no(app.preload_scheduler_active),
            );
            metric_row(ui, "Image error", app.image_error.clone());
            if let Some(decode) = decode_history.last() {
                metric_row(ui, "Latest decoder", decode.decoder.clone());
                metric_row(ui, "Last decoded format", decode.format.clone());
                metric_row(
                    ui,
                    "Last decode duration",
                    format!("{:.2} ms", decode.duration_ms),
                );
                metric_row(
                    ui,
                    "Last decode source size",
                    format_bytes(decode.source_bytes as u64),
                );
                metric_row(
                    ui,
                    "Last decoded dimensions",
                    decode
                        .dimensions
                        .map(|(w, h)| format!("{w} × {h}"))
                        .unwrap_or_else(|| "Decode failed".to_owned()),
                );
                if let Some(error) = &decode.error {
                    metric_row(ui, "Last decoder error", error.clone());
                }
            } else {
                metric_row(ui, "Latest decoder", "No decode recorded yet".to_owned());
            }
            ui.end_row();
        });
    ui.add_space(6.0);
    ui.label(egui::RichText::new("Decoder history").strong());
    for decode in decode_history.iter().rev().take(10) {
        let when = chrono::DateTime::<chrono::Local>::from(decode.timestamp)
            .format("%H:%M:%S")
            .to_string();
        let result = decode
            .dimensions
            .map(|(w, h)| format!("{w} × {h}"))
            .unwrap_or_else(|| {
                decode
                    .error
                    .clone()
                    .unwrap_or_else(|| "No dimensions".to_owned())
            });
        ui.label(format!(
            "{when} · {} · {} · {:.2} ms · {} · {result}",
            decode.format,
            decode.decoder,
            decode.duration_ms,
            format_bytes(decode.source_bytes as u64),
        ));
    }
}

#[cfg(debug_assertions)]
fn format_optional_ms(value: Option<f64>) -> String {
    value
        .filter(|value| value.is_finite() && *value >= 0.0)
        .map(|value| format!("{value:.2} ms"))
        .unwrap_or_else(|| "—".to_owned())
}

#[cfg(debug_assertions)]
fn render_wgpu_upload_performance(
    performance: &crate::app::texture_mipmap::WgpuUploadPerformanceSnapshot,
    active: bool,
    ui: &mut egui::Ui,
) {
    ui.add_space(10.0);
    let title = if active {
        "WGPU upload performance (current session)"
    } else {
        "WGPU upload performance (last session before fallback)"
    };
    ui.label(egui::RichText::new(title).strong().size(15.0));
    egui::Grid::new("jpeg_viewer_debug_wgpu_upload_performance")
        .num_columns(2)
        .striped(true)
        .spacing([18.0, 6.0])
        .show(ui, |ui| {
            metric_row(
                ui,
                "Last frame supplemental uploads",
                format_bytes(performance.last_frame_upload_bytes),
            );
            metric_row(
                ui,
                "WGPU writes in last frame",
                performance.last_frame_upload_calls.to_string(),
            );
            metric_row(
                ui,
                "Average / peak (last 120 frames)",
                format!(
                    "{} / {}",
                    format_bytes(performance.average_frame_upload_bytes),
                    format_bytes(performance.peak_frame_upload_bytes)
                ),
            );
            metric_row(
                ui,
                "Total supplemental upload bytes",
                format_bytes(performance.total_upload_bytes),
            );
            metric_row(
                ui,
                "Queue write calls",
                performance.total_upload_calls.to_string(),
            );
            metric_row(
                ui,
                "Image mipmaps completed / failed",
                format!(
                    "{} / {}",
                    performance.image_mipmap_completed, performance.image_mipmap_failed
                ),
            );
            metric_row(
                ui,
                "Image mipmap time (last / average)",
                format!(
                    "{} / {}",
                    format_optional_ms(performance.last_image_mipmap_ms),
                    format_optional_ms(performance.average_image_mipmap_ms)
                ),
            );
            metric_row(
                ui,
                "Virtual tile requests / ready / failed",
                format!(
                    "{} / {} / {}",
                    performance.tile_requests, performance.tile_ready, performance.tile_failed
                ),
            );
            metric_row(
                ui,
                "Tile preparation (last / avg / p95)",
                format!(
                    "{} / {} / {}",
                    format_optional_ms(performance.last_tile_ready_ms),
                    format_optional_ms(performance.average_tile_ready_ms),
                    format_optional_ms(performance.p95_tile_ready_ms)
                ),
            );
            metric_row(
                ui,
                "Tile mipmaps completed / failed",
                format!(
                    "{} / {}",
                    performance.tile_mipmap_completed, performance.tile_mipmap_failed
                ),
            );
            metric_row(
                ui,
                "Tile request → mipmap complete (last / avg / p95)",
                format!(
                    "{} / {} / {}",
                    format_optional_ms(performance.last_tile_mipmap_ms),
                    format_optional_ms(performance.average_tile_mipmap_ms),
                    format_optional_ms(performance.p95_tile_mipmap_ms)
                ),
            );
            metric_row(
                ui,
                "Virtual-tile evictions (total / last minute)",
                format!(
                    "{} / {}",
                    performance.tile_evictions_total, performance.tile_evictions_last_minute
                ),
            );
            ui.end_row();
        });
    ui.label(
        egui::RichText::new(
            "Upload bytes count JPEG Viewer queue.write_texture calls for progressive mipmap textures only; egui's own managed texture uploads and other renderer traffic are excluded. Tile preparation time ends when the egui texture is queued, while tile mipmap completion includes extraction, mip generation and supplemental WGPU uploads.",
        )
        .small()
        .weak(),
    );
}

fn render_cache(app: &AppReportSnapshot, ui: &mut egui::Ui) {
    ui.label(
        egui::RichText::new("Cache inventory and background work")
            .strong()
            .size(16.0),
    );
    egui::Grid::new("jpeg_viewer_debug_cache_grid")
        .num_columns(2)
        .striped(true)
        .spacing([18.0, 6.0])
        .show(ui, |ui| {
            metric_row(
                ui,
                "Image cache entries",
                format!("{} / {}", app.image_cache_textures, app.max_cache_size),
            );
            metric_row(
                ui,
                "Estimated image cache bytes (including mipmaps)",
                format_bytes(app.estimated_image_texture_bytes),
            );
            metric_row(
                ui,
                "Estimated resident virtual-tile bytes",
                format_bytes(app.virtual_texture_estimated_bytes),
            );
            metric_row(
                ui,
                "Sidebar thumbnail entries",
                app.sidebar_thumbnail_textures.to_string(),
            );
            metric_row(
                ui,
                "Estimated sidebar thumbnail bytes",
                format_bytes(app.estimated_thumbnail_texture_bytes),
            );
            metric_row(
                ui,
                "Thumbnail jobs pending",
                app.sidebar_thumbnail_jobs_pending.to_string(),
            );
            metric_row(
                ui,
                "Thumbnail jobs failed",
                app.sidebar_thumbnail_jobs_failed.to_string(),
            );
            metric_row(
                ui,
                "Thumbnail sources visible",
                app.sidebar_visible_sources.to_string(),
            );
            metric_row(
                ui,
                "Thumbnail sources prefetched",
                app.sidebar_prefetch_sources.to_string(),
            );
            metric_row(ui, "Preload radius", app.cache_radius.to_string());
            metric_row(ui, "Preload generation", app.preload_generation.to_string());
            metric_row(
                ui,
                "Skipped preload entries",
                app.preload_skipped.to_string(),
            );
            metric_row(
                ui,
                "Pending sidebar thumbnail receivers",
                app.sidebar_thumbnail_receivers_pending.to_string(),
            );
            metric_row(
                ui,
                "Pending Home preview receivers",
                app.home_preview_receivers_pending.to_string(),
            );
            metric_row(
                ui,
                "Home cache writes pending",
                app.home_thumbnail_cache_writes_pending.to_string(),
            );
            ui.end_row();
        });
}

fn main_viewer_canvas_rect(app: &ViewerApp, ctx: &egui::Context) -> egui::Rect {
    // ViewerApp::main_view_rect reads the current viewport. The Debug window is
    // currently rendering, so query the root viewport explicitly instead.
    let root_viewport_rect = ctx.input_for(egui::ViewportId::ROOT, |input| {
        input
            .viewport()
            .inner_rect
            .map(|rect| egui::Rect::from_min_size(egui::Pos2::ZERO, rect.size()))
    });
    let central = app.central_panel_rect;
    if central.width().is_finite()
        && central.height().is_finite()
        && central.width() > 0.0
        && central.height() > 0.0
    {
        root_viewport_rect
            .map(|viewport| central.intersect(viewport))
            .unwrap_or(central)
    } else {
        root_viewport_rect.unwrap_or_else(|| {
            egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1280.0, 800.0))
        })
    }
}

fn render_egui_ui(
    app: &AppReportSnapshot,
    ui: &mut egui::Ui,
    app_ctx: &egui::Context,
    target_viewport_id: egui::ViewportId,
    target_label: &str,
) {
    // InputState and viewport counters are fetched for the selected native
    // viewport. Never use ui.ctx().input() here: that is the Debug window.
    let (
        inner_rect,
        outer_rect,
        focused,
        minimized,
        maximized,
        fullscreen,
        keys_down,
        hover_pos,
        pointer_delta,
        pointer_down,
        native_ppp,
        event_count,
    ) = app_ctx.input_for(target_viewport_id, |input| {
        let viewport = input.viewport();
        (
            viewport.inner_rect,
            viewport.outer_rect,
            viewport.focused.unwrap_or(false),
            viewport.minimized.unwrap_or(false),
            viewport.maximized.unwrap_or(false),
            viewport.fullscreen.unwrap_or(false),
            input.keys_down.len(),
            input.pointer.hover_pos(),
            input.pointer.delta(),
            input.pointer.any_down(),
            viewport.native_pixels_per_point,
            input.raw.events.len(),
        )
    });
    let target_frames = app_ctx.cumulative_frame_nr_for(target_viewport_id);
    let target_passes = app_ctx.cumulative_pass_nr_for(target_viewport_id);
    let repaint_requested = app_ctx.requested_repaint_last_pass_for(&target_viewport_id);
    let global_style = app_ctx.global_style();
    let spacing = &global_style.spacing;
    let target_is_main_viewer = target_viewport_id == egui::ViewportId::ROOT;
    let diagnostics = snapshot();

    ui.label(
        egui::RichText::new("Selected native window")
            .strong()
            .size(16.0),
    );
    ui.label(egui::RichText::new(target_label).strong());
    ui.label(
        egui::RichText::new(
            "Viewport-specific input, focus, geometry and frame counters below belong only to this selected window. The Debug window is never a target. CPU/GPU, texture, loader and egui memory resources are shared process/context diagnostics.",
        )
        .small()
        .weak(),
    );
    ui.add_space(8.0);

    ui.label(
        egui::RichText::new("Selected viewport runtime and input")
            .strong()
            .size(16.0),
    );
    egui::Grid::new("jpeg_viewer_debug_egui_grid")
        .num_columns(2)
        .striped(true)
        .spacing([18.0, 6.0])
        .show(ui, |ui| {
            metric_row(ui, "Selected window", target_label.to_owned());
            metric_row(ui, "Viewport ID", format!("{target_viewport_id:?}"));
            metric_row(ui, "egui version", "0.38.0 (Cargo.lock)".to_owned());
            metric_row(ui, "eframe version", "0.38.0 (Cargo.lock)".to_owned());
            metric_row(ui, "winit version", "0.30.13 (Cargo.lock)".to_owned());
            metric_row(
                ui,
                "Renderer",
                match app.active_graphics_renderer.as_str() {
                    "wgpu" => "WGPU".to_owned(),
                    "glow" => "Glow / OpenGL".to_owned(),
                    other => format!("Unknown ({other})"),
                },
            );
            metric_row(
                ui,
                "Application theme profile",
                crate::ui_theme::current_look_profile(app_ctx).to_owned(),
            );
            metric_row(
                ui,
                "Application dark mode",
                yes_no(global_style.visuals.dark_mode),
            );
            metric_row(
                ui,
                "Native pixels per point",
                native_ppp
                    .map(|v| format!("{v:.2}"))
                    .unwrap_or_else(|| "Unavailable".to_owned()),
            );
            metric_row(ui, "Viewport inner rect", rect_text(inner_rect));
            metric_row(ui, "Viewport outer rect", rect_text(outer_rect));
            metric_row(ui, "Viewport focused", yes_no(focused));
            metric_row(ui, "Viewport minimized", yes_no(minimized));
            metric_row(ui, "Viewport maximized", yes_no(maximized));
            metric_row(ui, "Viewport fullscreen", yes_no(fullscreen));
            metric_row(ui, "Keys held in selected window", keys_down.to_string());
            metric_row(
                ui,
                "Input events in current raw frame",
                event_count.to_string(),
            );
            metric_row(ui, "egui completed frames", target_frames.to_string());
            metric_row(ui, "egui completed passes", target_passes.to_string());
            metric_row(ui, "Repaint requested last pass", yes_no(repaint_requested));
            metric_row(
                ui,
                "Pointer hover position",
                hover_pos
                    .map(|p| format!("{:.1}, {:.1}", p.x, p.y))
                    .unwrap_or_else(|| "None".to_owned()),
            );
            metric_row(
                ui,
                "Pointer delta",
                format!("{:.2}, {:.2}", pointer_delta.x, pointer_delta.y),
            );
            metric_row(ui, "Pointer button down", yes_no(pointer_down));
            metric_row(
                ui,
                "Frame history samples",
                if target_is_main_viewer {
                    diagnostics.frame_count.to_string()
                } else {
                    "Main-viewer scoped".to_owned()
                },
            );
            metric_row(
                ui,
                "Selected viewport size",
                inner_rect
                    .map(|rect| format!("{:.1} × {:.1} pt", rect.width(), rect.height()))
                    .unwrap_or_else(|| "Unavailable".to_owned()),
            );
            metric_row(
                ui,
                "egui item spacing (shared style)",
                format!(
                    "{:.1} × {:.1}",
                    spacing.item_spacing.x, spacing.item_spacing.y
                ),
            );
            metric_row(
                ui,
                "egui button padding (shared style)",
                format!(
                    "{:.1} × {:.1}",
                    spacing.button_padding.x, spacing.button_padding.y
                ),
            );
            metric_row(
                ui,
                "Widget hover inspection (global)",
                yes_no(app_ctx.debug_on_hover()),
            );
            ui.end_row();
        });

    if target_is_main_viewer {
        ui.label(egui::RichText::new("Main viewer layout geometry").strong());
        egui::Grid::new("jpeg_viewer_debug_main_view_geometry")
            .num_columns(2)
            .striped(true)
            .spacing([18.0, 6.0])
            .show(ui, |ui| {
                metric_row(ui, "Main view rect", app.main_view_rect.clone());
                metric_row(ui, "Central panel rect", app.central_panel_rect.clone());
                ui.end_row();
            });
    }

    ui.add_space(12.0);
    ui.label(egui::RichText::new("Application UI state (main viewer)").strong());
    egui::Grid::new("jpeg_viewer_debug_ui_state_grid")
        .num_columns(2)
        .striped(true)
        .spacing([18.0, 6.0])
        .show(ui, |ui| {
            metric_row(ui, "Active workspace", app.workspace.clone());
            metric_row(ui, "Settings window", yes_no(app.settings_window_open));
            metric_row(ui, "Help window", yes_no(app.help_window_open));
            metric_row(
                ui,
                "Debug window",
                "Open (excluded from targets)".to_owned(),
            );
            metric_row(ui, "Hamburger menu open", yes_no(app.hamburger_open));
            metric_row(ui, "Overlay visible", yes_no(app.overlay_visible));
            metric_row(ui, "Editing panel visible", yes_no(app.edit_panel_open));
            metric_row(ui, "File metadata panel", yes_no(app.metadata_panel_open));
            metric_row(ui, "Dialog open", yes_no(app.dialog_open));
            metric_row(ui, "Compact UI", yes_no(app.compact_ui));
            metric_row(ui, "Sidebar queue tab", yes_no(app.sidebar_queue_tab));
            metric_row(
                ui,
                "Sidebar favorites tab",
                yes_no(app.sidebar_favorites_tab),
            );
            metric_row(ui, "Sidebar info tab", yes_no(app.sidebar_info_tab));
            metric_row(
                ui,
                "Sidebar resize active",
                yes_no(app.sidebar_resize_active),
            );
            metric_row(
                ui,
                "Right sidebar width",
                format!("{:.1} pt", app.right_sidebar_actual_width),
            );
            metric_row(
                ui,
                "Left sidebar width",
                format!("{:.1} pt", app.sidebar_actual_width),
            );
            ui.end_row();
        });

    ui.add_space(12.0);
    ui.label(
        egui::RichText::new("Selected window input inspector")
            .strong()
            .size(16.0),
    );
    ui.label(
        egui::RichText::new(
            "The input inspector below is explicitly bound to the selected native window. It does not show the Debug window's input or enumerate other windows' event streams.",
        )
        .small()
        .weak(),
    );
    ui.collapsing("Selected viewport input details", |ui| {
        let selected_input = app_ctx.input_for(target_viewport_id, |input| input.clone());
        egui::Grid::new("jpeg_viewer_debug_selected_input_grid")
            .num_columns(2)
            .striped(true)
            .spacing([18.0, 6.0])
            .show(ui, |ui| {
                metric_row(
                    ui,
                    "Viewport ID",
                    format!("{:?}", selected_input.raw.viewport_id),
                );
                metric_row(ui, "Focused", yes_no(selected_input.focused));
                metric_row(ui, "Modifiers", format!("{:?}", selected_input.modifiers));
                metric_row(ui, "Keys held", selected_input.keys_down.len().to_string());
                metric_row(
                    ui,
                    "Events this frame",
                    selected_input.raw.events.len().to_string(),
                );
                metric_row(
                    ui,
                    "Raw input time",
                    selected_input
                        .raw
                        .time
                        .map(|time| format!("{time:.3}s"))
                        .unwrap_or_else(|| "Unavailable".to_owned()),
                );
                metric_row(
                    ui,
                    "Predicted frame delta",
                    format!("{:.2} ms", selected_input.raw.predicted_dt * 1000.0),
                );
                metric_row(
                    ui,
                    "Smooth scroll delta",
                    format!(
                        "{:.2}, {:.2}",
                        selected_input.smooth_scroll_delta.x, selected_input.smooth_scroll_delta.y
                    ),
                );
                ui.end_row();
            });
        ui.collapsing("Pointer state", |ui| {
            selected_input.pointer.ui(ui);
        });
        ui.collapsing("Raw events", |ui| {
            egui::ScrollArea::vertical()
                .id_salt("jpeg_viewer_debug_selected_window_events")
                .max_height(220.0)
                .show(ui, |ui| {
                    ui.monospace(format!("{:#?}", selected_input.raw.events));
                });
        });
    });

    ui.add_space(12.0);
    ui.label(egui::RichText::new("Scope notes").strong());
    ui.label(
        egui::RichText::new(
            "CPU, GPU, process memory, image decoding, cache and I/O metrics describe the running JPEG Viewer process. The 60-second FPS/frame-time history is sampled from the main viewer update loop. Viewport input, focus, geometry and egui frame/pass counters above follow the selected native window only. Shared egui resources are labeled as application-global.",
        )
        .small()
        .weak(),
    );
}

fn render_egui_tools(
    app_ctx: &egui::Context,
    ui: &mut egui::Ui,
    target_viewport_id: egui::ViewportId,
    target_label: &str,
) {
    ui.label(
        egui::RichText::new("egui built-in tools")
            .strong()
            .size(17.0),
    );
    ui.label(
        egui::RichText::new(
            "These tools inspect shared egui context resources. Window-specific input and viewport statistics remain in the Window & UI tab and follow the Inspect window selector.",
        )
        .small()
        .weak(),
    );
    ui.add_space(8.0);

    let selected_event_count =
        app_ctx.input_for(target_viewport_id, |input| input.raw.events.len());
    let pending_images = app_ctx.has_pending_images();
    let text_galleys = app_ctx.fonts(|fonts| fonts.num_galleys_in_cache());
    ui.columns(4, |columns| {
        metric_card(
            &mut columns[0],
            "Selected viewport",
            target_label.to_owned(),
        );
        metric_card(
            &mut columns[1],
            "Selected-window events",
            selected_event_count.to_string(),
        );
        metric_card(
            &mut columns[2],
            "Pending egui images",
            yes_no(pending_images),
        );
        metric_card(
            &mut columns[3],
            "Text galley cache",
            text_galleys.to_string(),
        );
    });
    ui.add_space(12.0);

    ui.label(
        egui::RichText::new("Image loader diagnostics")
            .strong()
            .size(15.0),
    );
    egui::Frame::group(ui.style())
        .inner_margin(egui::Margin::same(10))
        .show(ui, |ui| {
            ui.label(
                egui::RichText::new(
                    "Built-in egui loader registry, activity and pending-load information.",
                )
                .small()
                .weak(),
            );
            ui.add_space(5.0);
            app_ctx.loaders_ui(ui);
        });

    ui.add_space(12.0);
    ui.label(
        egui::RichText::new("egui memory inspector")
            .strong()
            .size(15.0),
    );
    egui::Frame::group(ui.style())
        .inner_margin(egui::Margin::same(10))
        .show(ui, |ui| {
            ui.label(
                egui::RichText::new(
                    "Shared egui memory, widget state and interaction-related allocations.",
                )
                .small()
                .weak(),
            );
            ui.add_space(5.0);
            app_ctx.memory_ui(ui);
        });

    ui.add_space(12.0);
    egui::Frame::group(ui.style())
        .inner_margin(egui::Margin::same(10))
        .show(ui, |ui| {
            ui.label(egui::RichText::new("Inspector routing and scope").strong());
            ui.label(
                egui::RichText::new(
                    "egui's Context::inspection_ui reads the viewport currently rendering it. Calling it from this native Debug window would inspect the Debug window again, not the selected viewer. The selected-window input, pointer, events, focus and viewport metrics are therefore shown explicitly in Window & UI. The Style editor's Debug controls are kept exclusively in the egui > Style > Debug tab.",
                )
                .small()
                .weak(),
            );
        });
}

fn render_texture_allocations(app: &AppReportSnapshot, ui: &mut egui::Ui, app_ctx: &egui::Context) {
    let active_texture_size = app.active_texture_size;
    let active_texture_bytes = app
        .active_texture_size
        .map(|_| app.active_texture_estimated_bytes);
    let image_cache_bytes = app.estimated_image_texture_bytes;
    let thumbnail_bytes = app.estimated_thumbnail_texture_bytes;

    ui.label(
        egui::RichText::new("egui TextureManager allocation list")
            .strong()
            .size(18.0),
    );
    ui.label(
        egui::RichText::new(
            "The built-in inspector is the primary view in this tab. It lists allocations tracked by egui, including resources shared by the main viewer and utility windows; actual GPU-driver allocation sizes may differ.",
        )
        .small()
        .weak(),
    );
    ui.add_space(8.0);

    egui::Frame::group(ui.style())
        .inner_margin(egui::Margin::same(10))
        .show(ui, |inspector| {
            // Reserve enough height for the built-in allocation table instead
            // of squeezing it beneath several rows of application summaries.
            inspector.set_min_height(560.0);
            inspector.label(
                egui::RichText::new("Live egui texture allocations")
                    .strong()
                    .size(14.0),
            );
            inspector.add_space(6.0);
            app_ctx.texture_ui(inspector);
        });

    ui.add_space(12.0);
    egui::CollapsingHeader::new("JPEG Viewer texture estimates")
        .default_open(false)
        .show(ui, |details| {
            details.columns(4, |columns| {
                metric_card(
                    &mut columns[0],
                    "Active image",
                    dimensions_text(active_texture_size),
                );
                metric_card(
                    &mut columns[1],
                    "Image cache",
                    format!("{} textures", app.image_cache_textures),
                );
                metric_card(
                    &mut columns[2],
                    "Sidebar thumbnails",
                    app.sidebar_thumbnail_textures.to_string(),
                );
                metric_card(
                    &mut columns[3],
                    "Virtual texture",
                    yes_no(app.virtual_texture_active),
                );
            });
            details.add_space(8.0);
            details.columns(4, |columns| {
                metric_card(
                    &mut columns[0],
                    "Active image estimate",
                    active_texture_bytes
                        .map(format_bytes)
                        .unwrap_or_else(|| "—".to_owned()),
                );
                metric_card(
                    &mut columns[1],
                    "Image cache estimate",
                    format_bytes(image_cache_bytes),
                );
                metric_card(
                    &mut columns[2],
                    "Thumbnail estimate",
                    format_bytes(thumbnail_bytes),
                );
                metric_card(
                    &mut columns[3],
                    "Resident virtual tiles",
                    format_bytes(app.virtual_texture_estimated_bytes),
                );
            });
        });

    ui.add_space(6.0);
    egui::CollapsingHeader::new("JPEG Viewer texture inventory")
        .default_open(false)
        .show(ui, |details| {
            egui::Grid::new("jpeg_viewer_debug_texture_inventory")
                .num_columns(2)
                .striped(true)
                .spacing([20.0, 7.0])
                .show(details, |ui| {
                    metric_row(ui, "Active image texture ID", app.active_texture_id.clone());
                    metric_row(ui, "Active image dimensions", dimensions_text(active_texture_size));
                    metric_row(ui, "Active image pixel estimate", active_texture_bytes.map(format_bytes).unwrap_or_else(|| "—".to_owned()));
                    metric_row(ui, "Cached image textures", app.image_cache_textures.to_string());
                    metric_row(ui, "Estimated cached image memory", format_bytes(image_cache_bytes));
                    metric_row(ui, "Sidebar thumbnail textures", app.sidebar_thumbnail_textures.to_string());
                    metric_row(ui, "Estimated thumbnail memory", format_bytes(thumbnail_bytes));
                    metric_row(ui, "Texture filter", app.texture_filter.clone());
                    metric_row(ui, "Current image is GIF", yes_no(app.is_gif));
                    metric_row(ui, "Current image is preview", yes_no(app.is_preview));
                    metric_row(ui, "Virtual texture active", yes_no(app.virtual_texture_active));
                    if let Some((prepared_tiles, total_tiles)) = app.virtual_texture_progress {
                        metric_row(
                            ui,
                            "Virtual texture preparation",
                            format!("{} / {} tiles", prepared_tiles, total_tiles),
                        );
                    }
                    ui.end_row();
                });
            details.add_space(6.0);
            details.label(
                egui::RichText::new(
                    "JPEG Viewer estimates assume 4 bytes per pixel (RGBA8). They exclude mip chains, driver-side allocation padding, temporary upload buffers, and backend bookkeeping. Active image, cache and thumbnail estimates are kept separate to avoid silently double-counting cache entries.",
                )
                .small()
                .weak(),
            );
        });
}

fn render_egui_style_debug(
    app_ctx: &egui::Context,
    target_viewport_id: egui::ViewportId,
    ui: &mut egui::Ui,
) {
    ui.label(
        egui::RichText::new("egui · Style · Debug")
            .strong()
            .size(17.0),
    );
    ui.label(
        egui::RichText::new(
            "These are egui's built-in DebugOptions controls. They add visual overlays and hover diagnostics to help locate layout, sizing, hit-testing and focus problems. Hover callstacks are not included in this build.",
        )
        .small()
        .weak(),
    );
    ui.add_space(8.0);

    let active_style = app_ctx.global_style();
    let mut debug_options = active_style.debug;
    let active_theme = app_ctx.theme();
    ui.columns(4, |columns| {
        metric_card(&mut columns[0], "Active theme", format!("{active_theme:?}"));
        metric_card(
            &mut columns[1],
            "Debug overlays enabled",
            if debug_options == Default::default() {
                "None".to_owned()
            } else {
                "One or more".to_owned()
            },
        );
        metric_card(
            &mut columns[2],
            "Hover callstacks",
            "Not included".to_owned(),
        );
        metric_card(&mut columns[3], "Scope", "Shared egui style".to_owned());
    });
    ui.add_space(10.0);

    egui::Frame::group(ui.style())
        .inner_margin(egui::Margin::same(12))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(egui::RichText::new("Debug visualization options").strong());
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if crate::app::ui::button(ui, "Reset to defaults").clicked() {
                        debug_options = Default::default();
                    }
                });
            });
            ui.add_space(5.0);
            let previous = debug_options;
            debug_options.ui(ui);
            if debug_options != previous {
                ui.ctx().request_repaint();
            }
        });

    if debug_options != active_style.debug {
        app_ctx.global_style_mut(|style| style.debug = debug_options);
        // DebugOptions affect the selected application viewport, not just this
        // diagnostics child. Explicitly wake the target so overlays update even
        // when the main viewer is otherwise idle.
        app_ctx.request_repaint_of(target_viewport_id);
        app_ctx.request_repaint();
    }

    ui.add_space(10.0);
    egui::Frame::group(ui.style())
        .inner_margin(egui::Margin::same(10))
        .show(ui, |ui| {
            ui.label(egui::RichText::new("Important scope details").strong());
            ui.label(
                egui::RichText::new(
                    "Style::debug is part of egui's active global style, so these overlays affect application windows that use that style. The Debug window applies a local default DebugOptions override to keep its own controls and layout free of the inspection overlays. Window-specific metrics still follow the Inspect window selector.",
                )
                .small()
                .weak(),
            );
        });
}

fn render_system(ui: &mut egui::Ui) {
    let diagnostics = snapshot();
    let rustc = diagnostics
        .host_info
        .as_ref()
        .map(|host| host.rustc_version.clone())
        .unwrap_or_else(|| "Collecting in background…".to_owned());
    let cpu = diagnostics
        .host_info
        .as_ref()
        .map(|host| host.cpu_model.clone())
        .unwrap_or_else(|| "Collecting in background…".to_owned());
    let process_memory = diagnostics
        .process_memory_bytes
        .map(format_bytes)
        .unwrap_or_else(|| "Unavailable or sampling…".to_owned());
    let system_memory_total = diagnostics
        .host_info
        .as_ref()
        .and_then(|host| host.system_memory_total_bytes)
        .map(format_bytes)
        .unwrap_or_else(|| "Unavailable or sampling…".to_owned());
    let system_memory_available = diagnostics
        .system_memory_available_bytes
        .map(format_bytes)
        .unwrap_or_else(|| "Unavailable or sampling…".to_owned());

    ui.label(
        egui::RichText::new("Build and host information")
            .strong()
            .size(16.0),
    );
    egui::Grid::new("jpeg_viewer_debug_system_grid")
        .num_columns(2)
        .striped(true)
        .spacing([18.0, 6.0])
        .show(ui, |ui| {
            metric_row(
                ui,
                "Application",
                format!("JPEG Viewer {}", env!("CARGO_PKG_VERSION")),
            );
            metric_row(
                ui,
                "Build profile",
                "Debug (debug_assertions enabled)".to_owned(),
            );
            metric_row(ui, "Rust compiler", rustc);
            metric_row(
                ui,
                "Operating system",
                format!("{} ({})", std::env::consts::OS, std::env::consts::FAMILY),
            );
            metric_row(ui, "Architecture", std::env::consts::ARCH.to_owned());
            metric_row(ui, "CPU model", cpu);
            metric_row(ui, "System physical memory", system_memory_total);
            metric_row(ui, "System memory available", system_memory_available);
            metric_row(
                ui,
                "System memory utilization",
                diagnostics
                    .system_memory_percent
                    .map(|value| format!("{value:.1}%"))
                    .unwrap_or_else(|| "Unavailable".to_owned()),
            );
            metric_row(
                ui,
                "Target environment",
                option_env!("CARGO_CFG_TARGET_ENV")
                    .unwrap_or("not embedded")
                    .to_owned(),
            );
            metric_row(ui, "Process resident memory", process_memory);
            metric_row(
                ui,
                "CPU utilization",
                diagnostics
                    .cpu_percent
                    .map(|value| format!("{value:.1}%"))
                    .unwrap_or_else(|| "Unavailable on this platform".to_owned()),
            );
            metric_row(
                ui,
                "GPU model / driver",
                diagnostics
                    .gpu
                    .as_ref()
                    .map(|gpu| format!("{} · driver {}", gpu.name, gpu.driver_version))
                    .unwrap_or_else(|| "NVIDIA telemetry unavailable".to_owned()),
            );
            metric_row(
                ui,
                "GPU utilization",
                diagnostics
                    .gpu
                    .as_ref()
                    .and_then(|gpu| gpu.utilization_percent)
                    .map(|value| format!("{value:.1}%"))
                    .unwrap_or_else(|| "Unavailable".to_owned()),
            );
            ui.end_row();
        });
    ui.add_space(8.0);
    ui.label(
        egui::RichText::new(
            "OS counters, process memory, CPU identification, Rust version and NVIDIA telemetry are collected by background workers. Unsupported metrics are shown as unavailable rather than inferred values.",
        )
        .small()
        .weak(),
    );
}

fn render_io(ui: &mut egui::Ui) {
    let stats = crate::io_metrics::snapshot();
    ui.label(
        egui::RichText::new("Aggregate I/O instrumentation")
            .strong()
            .size(16.0),
    );
    egui::Grid::new("jpeg_viewer_debug_io_grid")
        .num_columns(2)
        .striped(true)
        .spacing([18.0, 6.0])
        .show(ui, |ui| {
            metric_row(ui, "Source opens", stats.source_opens.to_string());
            metric_row(ui, "Header probes", stats.header_probes.to_string());
            metric_row(ui, "Source reads", stats.source_reads.to_string());
            metric_row(ui, "Source bytes", format_bytes(stats.source_bytes));
            metric_row(ui, "Source cache hits", stats.source_cache_hits.to_string());
            metric_row(
                ui,
                "Source cache misses",
                stats.source_cache_misses.to_string(),
            );
            metric_row(
                ui,
                "Source cache waits",
                stats.source_cache_waits.to_string(),
            );
            metric_row(ui, "Archive opens", stats.archive_opens.to_string());
            metric_row(
                ui,
                "Archive extractions",
                stats.archive_extractions.to_string(),
            );
            metric_row(ui, "Archive bytes", format_bytes(stats.archive_bytes));
            metric_row(ui, "Metadata queries", stats.metadata_queries.to_string());
            metric_row(
                ui,
                "Thumbnail cache reads",
                stats.thumbnail_cache_reads.to_string(),
            );
            metric_row(
                ui,
                "Thumbnail cache bytes",
                format_bytes(stats.thumbnail_cache_bytes),
            );
            metric_row(
                ui,
                "Thumbnail cache writes",
                stats.thumbnail_cache_writes.to_string(),
            );
            metric_row(
                ui,
                "Thumbnail temporary reads",
                stats.thumbnail_temp_reads.to_string(),
            );
            metric_row(
                ui,
                "Thumbnail temporary bytes",
                format_bytes(stats.thumbnail_temp_bytes),
            );
            metric_row(ui, "Settings saves", stats.settings_saves.to_string());
            metric_row(ui, "Settings bytes", format_bytes(stats.settings_bytes));
            metric_row(
                ui,
                "Preload cancellations",
                stats.preload_cancellations.to_string(),
            );
            ui.end_row();
        });
}

fn render_logs(ui: &mut egui::Ui) {
    const MAX_VISIBLE_LOG_ROWS: usize = 1_000;
    let filter_id = egui::Id::unique(DEBUG_LOG_FILTER_ID);
    let mut filter = ui
        .ctx()
        .data(|data| data.get_temp::<String>(filter_id).unwrap_or_default());
    ui.horizontal(|ui| {
        ui.label(egui::RichText::new("Captured application output").strong().size(16.0));
        ui.label(
            egui::RichText::new("Search is case-insensitive; capture is best-effort to avoid blocking viewer threads.")
                .small()
                .weak(),
        );
    });
    ui.add(
        egui::TextEdit::singleline(&mut filter)
            .hint_text("Filter by message or source module…")
            .desired_width(ui.available_width()),
    );
    ui.ctx()
        .data_mut(|data| data.insert_temp(filter_id, filter.clone()));
    ui.add_space(4.0);

    let filter_lower = filter.to_lowercase();
    let (logs, total_logs, matching_logs, dropped_logs) =
        visible_log_history_snapshot(&filter_lower, MAX_VISIBLE_LOG_ROWS);
    ui.label(
        egui::RichText::new(format!(
            "{} matching · {} captured · {} skipped/discarded",
            matching_logs, total_logs, dropped_logs
        ))
        .small()
        .weak(),
    );
    if matching_logs > MAX_VISIBLE_LOG_ROWS {
        ui.label(
            egui::RichText::new(format!(
                "Showing the latest {MAX_VISIBLE_LOG_ROWS} matching entries. Copy/export includes all captured entries."
            ))
            .small()
            .weak(),
        );
    }
    ui.add_space(6.0);

    egui::ScrollArea::vertical()
        .id_salt("jpeg_viewer_debug_log_entries")
        .auto_shrink([false, false])
        .show(ui, |log_ui| {
            for entry in logs {
                let timestamp = chrono::DateTime::<chrono::Local>::from(entry.timestamp)
                    .format("%H:%M:%S%.3f")
                    .to_string();
                let (level, color) = match entry.level {
                    LogLevel::Info => ("INFO", log_ui.visuals().weak_text_color()),
                    LogLevel::Error => ("ERROR", log_ui.visuals().error_fg_color),
                };
                log_ui.horizontal_wrapped(|row| {
                    row.label(egui::RichText::new(timestamp).monospace().small().weak());
                    row.colored_label(color, egui::RichText::new(level).monospace().strong());
                    row.label(
                        egui::RichText::new(&entry.target)
                            .monospace()
                            .small()
                            .weak(),
                    );
                });
                log_ui.add(
                    egui::Label::new(egui::RichText::new(&entry.message).monospace().size(11.5))
                        .wrap(),
                );
                log_ui.separator();
            }
        });
}

fn metric_card(ui: &mut egui::Ui, label: &str, value: String) {
    egui::Frame::group(ui.style())
        .inner_margin(egui::Margin::same(9))
        .show(ui, |card| {
            card.set_min_width((card.available_width()).max(100.0));
            card.label(egui::RichText::new(label).small().weak());
            card.label(egui::RichText::new(value).strong().size(16.0));
        });
}

fn metric_row(ui: &mut egui::Ui, label: &str, value: String) {
    ui.label(egui::RichText::new(label).weak());
    ui.label(value);
    ui.end_row();
}

fn estimated_image_texture_bytes(app: &ViewerApp) -> u64 {
    app.image_cache.iter().fold(0_u64, |total, (_, cached)| {
        let [width, height] = cached.texture.resolution();
        let base_bytes = (width as u64)
            .saturating_mul(height as u64)
            .saturating_mul(4);
        let mip_bytes = cached
            .mipmap_state
            .as_ref()
            .map(crate::app::texture_mipmap::estimated_additional_gpu_bytes)
            .unwrap_or(0);
        total.saturating_add(base_bytes).saturating_add(mip_bytes)
    })
}

fn estimated_sidebar_texture_bytes(app: &ViewerApp) -> u64 {
    app.sidebar_thumbnails
        .iter()
        .fold(0_u64, |total, (_, texture)| {
            let [width, height] = texture.resolution();
            total.saturating_add(
                (width as u64)
                    .saturating_mul(height as u64)
                    .saturating_mul(4),
            )
        })
}

fn nonempty_or_unavailable(value: &str) -> String {
    if value.trim().is_empty() {
        "Unavailable".to_owned()
    } else {
        value.to_owned()
    }
}

fn dimensions_text(dimensions: Option<[usize; 2]>) -> String {
    dimensions
        .map(|[width, height]| format!("{width} × {height}"))
        .unwrap_or_else(|| "No active texture".to_owned())
}

fn rect_text(rect: Option<egui::Rect>) -> String {
    rect.map(|rect| {
        format!(
            "x {:.1}, y {:.1}, {:.1} × {:.1}",
            rect.min.x,
            rect.min.y,
            rect.width(),
            rect.height()
        )
    })
    .unwrap_or_else(|| "Unavailable".to_owned())
}

fn format_index(index: usize, total: usize) -> String {
    if total == 0 {
        "No images".to_owned()
    } else {
        format!("{} / {total}", index.saturating_add(1).min(total))
    }
}

fn format_fps(value: f32) -> String {
    if value.is_finite() && value > 0.0 {
        format!("{value:.1}")
    } else {
        "—".to_owned()
    }
}

fn format_ms(value: f32) -> String {
    if value.is_finite() && value >= 0.0 {
        format!("{value:.2} ms")
    } else {
        "—".to_owned()
    }
}

fn format_bytes(value: u64) -> String {
    const UNITS: [&str; 5] = ["B", "KiB", "MiB", "GiB", "TiB"];
    let mut scaled = value as f64;
    let mut unit = 0;
    while scaled >= 1024.0 && unit < UNITS.len() - 1 {
        scaled /= 1024.0;
        unit += 1;
    }
    if unit == 0 {
        format!("{} {}", value, UNITS[unit])
    } else {
        format!("{scaled:.2} {}", UNITS[unit])
    }
}

fn format_duration(duration: Duration) -> String {
    let seconds = duration.as_secs();
    let hours = seconds / 3_600;
    let minutes = (seconds % 3_600) / 60;
    let seconds = seconds % 60;
    format!("{hours:02}:{minutes:02}:{seconds:02}")
}

fn yes_no(value: bool) -> String {
    if value { "Yes" } else { "No" }.to_owned()
}

fn system_cpu_ticks() -> Option<(u64, u64)> {
    #[cfg(target_os = "linux")]
    {
        let contents = std::fs::read_to_string("/proc/stat").ok()?;
        let cpu_line = contents.lines().find(|line| line.starts_with("cpu "))?;
        let values = cpu_line
            .split_whitespace()
            .skip(1)
            .take(8)
            .map(str::parse::<u64>)
            .collect::<Result<Vec<_>, _>>()
            .ok()?;
        if values.len() < 5 {
            return None;
        }
        let total = values.iter().copied().sum::<u64>();
        let idle = values[3].saturating_add(values[4]);
        Some((total, idle))
    }
    #[cfg(target_os = "windows")]
    {
        use windows::Win32::Foundation::FILETIME;
        use windows::Win32::System::Threading::GetSystemTimes;

        let mut idle = FILETIME::default();
        let mut kernel = FILETIME::default();
        let mut user = FILETIME::default();
        unsafe {
            GetSystemTimes(
                Some(&mut idle as *mut FILETIME),
                Some(&mut kernel as *mut FILETIME),
                Some(&mut user as *mut FILETIME),
            )
            .ok()?;
        }
        let to_u64 = |time: &FILETIME| {
            (u64::from(time.dwHighDateTime) << 32) | u64::from(time.dwLowDateTime)
        };
        Some((to_u64(&kernel).saturating_add(to_u64(&user)), to_u64(&idle)))
    }
    #[cfg(not(any(target_os = "linux", target_os = "windows")))]
    {
        None
    }
}

fn query_nvidia_gpu() -> Option<GpuTelemetry> {
    use std::process::{Command, Stdio};

    let mut command = Command::new("nvidia-smi");
    command
        .args([
            "--query-gpu=name,driver_version,utilization.gpu,memory.used,memory.total,temperature.gpu",
            "--format=csv,noheader,nounits",
        ])
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        // Do not flash a console window for this background diagnostic query.
        command.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }

    let mut child = command.spawn().ok()?;
    let deadline = Instant::now() + Duration::from_secs(2);
    loop {
        match child.try_wait() {
            Ok(Some(status)) => {
                if !status.success() {
                    return None;
                }
                break;
            }
            Ok(None) if Instant::now() < deadline => {
                std::thread::sleep(Duration::from_millis(40));
            }
            Ok(None) | Err(_) => {
                let _ = child.kill();
                let _ = child.wait();
                return None;
            }
        }
    }
    let output = child.wait_with_output().ok()?;
    let line = String::from_utf8_lossy(&output.stdout)
        .lines()
        .next()?
        .to_owned();
    let fields = line.split(',').map(str::trim).collect::<Vec<_>>();
    if fields.len() < 6 {
        return None;
    }
    let parse_optional = |value: &str| {
        value
            .parse::<f32>()
            .ok()
            .filter(|number| number.is_finite())
    };
    Some(GpuTelemetry {
        name: fields[0].to_owned(),
        driver_version: fields[1].to_owned(),
        utilization_percent: parse_optional(fields[2]),
        memory_used_mib: parse_optional(fields[3]),
        memory_total_mib: parse_optional(fields[4]),
        temperature_c: parse_optional(fields[5]),
    })
}

fn rustc_version() -> String {
    static VERSION: OnceLock<String> = OnceLock::new();
    VERSION
        .get_or_init(|| {
            std::process::Command::new("rustc")
                .arg("--version")
                .output()
                .ok()
                .filter(|output| output.status.success())
                .map(|output| String::from_utf8_lossy(&output.stdout).trim().to_owned())
                .filter(|value| !value.is_empty())
                .unwrap_or_else(|| "rustc not found in PATH".to_owned())
        })
        .clone()
}

fn cpu_model() -> String {
    static MODEL: OnceLock<String> = OnceLock::new();
    MODEL
        .get_or_init(|| {
            #[cfg(target_os = "linux")]
            {
                std::fs::read_to_string("/proc/cpuinfo")
                    .ok()
                    .and_then(|contents| {
                        contents.lines().find_map(|line| {
                            let (key, value) = line.split_once(':')?;
                            matches!(key.trim(), "model name" | "Hardware")
                                .then(|| value.trim().to_owned())
                                .filter(|value| !value.is_empty())
                        })
                    })
                    .unwrap_or_else(|| "Unavailable".to_owned())
            }
            #[cfg(target_os = "windows")]
            {
                std::env::var("PROCESSOR_IDENTIFIER")
                    .ok()
                    .filter(|value| !value.trim().is_empty())
                    .unwrap_or_else(|| "Unavailable".to_owned())
            }
            #[cfg(target_os = "macos")]
            {
                std::process::Command::new("sysctl")
                    .args(["-n", "machdep.cpu.brand_string"])
                    .output()
                    .ok()
                    .filter(|output| output.status.success())
                    .map(|output| String::from_utf8_lossy(&output.stdout).trim().to_owned())
                    .filter(|value| !value.is_empty())
                    .unwrap_or_else(|| "Unavailable".to_owned())
            }
            #[cfg(not(any(target_os = "linux", target_os = "windows", target_os = "macos")))]
            {
                "Unavailable on this platform".to_owned()
            }
        })
        .clone()
}

fn system_memory_bytes() -> Option<(u64, Option<u64>)> {
    #[cfg(target_os = "linux")]
    {
        let contents = std::fs::read_to_string("/proc/meminfo").ok()?;
        let read_kib = |label: &str| {
            contents
                .lines()
                .find(|line| line.starts_with(label))?
                .split_whitespace()
                .nth(1)?
                .parse::<u64>()
                .ok()
        };
        let total = read_kib("MemTotal:")?.saturating_mul(1024);
        let available = read_kib("MemAvailable:").map(|kib| kib.saturating_mul(1024));
        Some((total, available))
    }
    #[cfg(target_os = "windows")]
    {
        use windows::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};

        let mut status = MEMORYSTATUSEX::default();
        status.dwLength = std::mem::size_of::<MEMORYSTATUSEX>() as u32;
        unsafe {
            GlobalMemoryStatusEx(&mut status).ok()?;
        }
        Some((status.ullTotalPhys, Some(status.ullAvailPhys)))
    }
    #[cfg(target_os = "macos")]
    {
        static TOTAL_MEMORY: OnceLock<Option<u64>> = OnceLock::new();
        let total = *TOTAL_MEMORY.get_or_init(|| {
            let output = std::process::Command::new("sysctl")
                .args(["-n", "hw.memsize"])
                .output()
                .ok()?;
            if !output.status.success() {
                return None;
            }
            String::from_utf8_lossy(&output.stdout)
                .trim()
                .parse::<u64>()
                .ok()
        });
        total.map(|total| (total, None))
    }
    #[cfg(not(any(target_os = "linux", target_os = "windows", target_os = "macos")))]
    {
        None
    }
}

#[cfg(target_os = "linux")]
fn process_memory_bytes() -> Option<u64> {
    let status = std::fs::read_to_string("/proc/self/status").ok()?;
    let line = status.lines().find(|line| line.starts_with("VmRSS:"))?;
    let kib = line.split_whitespace().nth(1)?.parse::<u64>().ok()?;
    Some(kib.saturating_mul(1024))
}

#[cfg(target_os = "windows")]
fn process_memory_bytes() -> Option<u64> {
    use windows::Win32::System::ProcessStatus::{GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS};
    use windows::Win32::System::Threading::GetCurrentProcess;

    let mut counters = PROCESS_MEMORY_COUNTERS::default();
    counters.cb = std::mem::size_of::<PROCESS_MEMORY_COUNTERS>() as u32;
    let process = unsafe { GetCurrentProcess() };
    let counters_size = counters.cb;
    unsafe {
        GetProcessMemoryInfo(process, &mut counters, counters_size).ok()?;
    }
    Some(counters.WorkingSetSize as u64)
}

#[cfg(not(any(target_os = "linux", target_os = "windows")))]
fn process_memory_bytes() -> Option<u64> {
    None
}

#[derive(Clone, Debug)]
struct AppReportSnapshot {
    updated_at: Instant,
    current_fps: f32,
    workspace: String,
    loading_state: String,
    collection_entries: usize,
    current_index: String,
    current_path: String,
    zoom: f32,
    pan_x: f32,
    pan_y: f32,
    is_idle: bool,
    is_animating: bool,
    is_gif: bool,
    is_preview: bool,
    image_error: String,
    current_texture_dimensions: String,
    active_texture_size: Option<[usize; 2]>,
    active_texture_id: String,
    active_texture_estimated_bytes: u64,
    preferred_graphics_renderer: String,
    active_graphics_renderer: String,
    graphics_renderer_fallback_reason: Option<String>,
    wgpu_diagnostics: Option<crate::app::graphics_diagnostics::WgpuRuntimeSnapshot>,
    wgpu_upload_performance: crate::app::texture_mipmap::WgpuUploadPerformanceSnapshot,
    image_cache_textures: usize,
    estimated_image_texture_bytes: u64,
    sidebar_thumbnail_textures: usize,
    estimated_thumbnail_texture_bytes: u64,
    virtual_texture_active: bool,
    virtual_texture_estimated_bytes: u64,
    virtual_texture_progress: Option<(usize, usize)>,
    file_metadata_name: String,
    file_format: String,
    original_dimensions: String,
    source_file_size: String,
    estimated_decoded_size: String,
    animated: String,
    max_cache_size: usize,
    sidebar_thumbnail_jobs_pending: usize,
    sidebar_thumbnail_jobs_failed: usize,
    sidebar_visible_sources: usize,
    sidebar_prefetch_sources: usize,
    sidebar_thumbnail_receivers_pending: usize,
    home_preview_receivers_pending: usize,
    home_thumbnail_cache_writes_pending: usize,
    preload_tasks: usize,
    preloading_indices: usize,
    preload_workers: usize,
    preload_scheduler_active: bool,
    cache_radius: usize,
    preload_generation: u64,
    preload_skipped: usize,
    texture_filter: String,
    theme_profile: String,
    selected_window_inner_rect: String,
    selected_window_focused: bool,
    selected_window_fullscreen: bool,
    selected_window_maximized: bool,
    keys_down: usize,
    raw_input_events: usize,
    egui_frames: u64,
    egui_passes: u64,
    repaint_requested_last_pass: bool,
    widget_hover_inspector: bool,
    main_view_rect: String,
    central_panel_rect: String,
    settings_window_open: bool,
    help_window_open: bool,
    debug_window_open: bool,
    overlay_visible: bool,
    edit_panel_open: bool,
    metadata_panel_open: bool,
    compact_ui: bool,
    hamburger_open: bool,
    dialog_open: bool,
    sidebar_resize_active: bool,
    sidebar_queue_tab: bool,
    sidebar_favorites_tab: bool,
    sidebar_info_tab: bool,
    right_sidebar_actual_width: f32,
    sidebar_actual_width: f32,
}

struct DebugReportSnapshot {
    generated_at: String,
    target_label: String,
    target_viewport_id: String,
    diagnostics: DiagnosticsSnapshot,
    frames: Vec<FrameSample>,
    decode_samples: Vec<DecodeSample>,
    logs: Vec<Arc<LogEntry>>,
    dropped_logs: u64,
    io: crate::io_metrics::Snapshot,
    startup: Vec<StartupMeasurement>,
    app: AppReportSnapshot,
}

fn capture_debug_app_snapshot(app: &ViewerApp, ctx: &egui::Context) -> AppReportSnapshot {
    let file_metadata = app.file_metadata.as_ref();
    let active_texture_size = app.texture.as_ref().map(|texture| texture.resolution());
    let active_texture_estimated_bytes = active_texture_size
        .map(|[width, height]| {
            let base_bytes = (width as u64)
                .saturating_mul(height as u64)
                .saturating_mul(4);
            let mip_bytes = app
                .current_mipmap_state
                .as_ref()
                .map(crate::app::texture_mipmap::estimated_additional_gpu_bytes)
                .unwrap_or(0);
            base_bytes.saturating_add(mip_bytes)
        })
        .unwrap_or(0);
    AppReportSnapshot {
        updated_at: Instant::now(),
        current_fps: app.current_fps,
        workspace: format!("{:?}", app.workspace.active_kind()),
        loading_state: format!("{:?}", app.loading_state),
        collection_entries: app.image_entries.len(),
        current_index: format_index(app.current_index, app.image_entries.len()),
        current_path: app
            .current_image_path
            .as_ref()
            .map(|path| path.display().to_string())
            .unwrap_or_else(|| "—".to_owned()),
        zoom: app.zoom,
        pan_x: app.pan.x,
        pan_y: app.pan.y,
        is_idle: app.is_idle,
        is_animating: app.is_animating,
        is_gif: app.is_gif,
        is_preview: app.is_preview,
        image_error: app.image_error.clone().unwrap_or_else(|| "None".to_owned()),
        current_texture_dimensions: dimensions_text(active_texture_size),
        active_texture_size,
        active_texture_id: app
            .texture
            .as_ref()
            .map(|texture| format!("{:?}", texture.id()))
            .unwrap_or_else(|| "No active texture".to_owned()),
        active_texture_estimated_bytes,
        preferred_graphics_renderer: match app.settings_manager.get().graphics_renderer.as_str() {
            "glow" => "Glow / OpenGL".to_owned(),
            _ => "WGPU".to_owned(),
        },
        active_graphics_renderer: app.active_graphics_renderer.clone(),
        graphics_renderer_fallback_reason: app.graphics_renderer_fallback_reason.clone(),
        wgpu_diagnostics: app
            .wgpu_graphics_diagnostics
            .as_ref()
            .map(|diagnostics| diagnostics.snapshot()),
        wgpu_upload_performance: crate::app::texture_mipmap::wgpu_upload_performance_snapshot(),
        image_cache_textures: app.image_cache.len(),
        estimated_image_texture_bytes: estimated_image_texture_bytes(app),
        sidebar_thumbnail_textures: app.sidebar_thumbnails.len(),
        estimated_thumbnail_texture_bytes: estimated_sidebar_texture_bytes(app),
        virtual_texture_active: app.virtual_texture.is_some(),
        virtual_texture_estimated_bytes: app
            .virtual_texture
            .as_ref()
            .map(|texture| texture.estimated_gpu_texture_bytes())
            .unwrap_or(0),
        virtual_texture_progress: app
            .vt_progress
            .map(|progress| (progress.prepared_tiles, progress.total_tiles)),
        file_metadata_name: file_metadata
            .and_then(|metadata| metadata.name.clone())
            .unwrap_or_else(|| "—".to_owned()),
        file_format: file_metadata
            .and_then(|metadata| metadata.format)
            .map(|format| format!("{format:?}"))
            .unwrap_or_else(|| "Not detected".to_owned()),
        original_dimensions: file_metadata
            .and_then(|metadata| metadata.dimensions)
            .map(|(width, height)| format!("{width} × {height}"))
            .unwrap_or_else(|| "—".to_owned()),
        source_file_size: file_metadata
            .and_then(|metadata| metadata.file_size)
            .map(format_bytes)
            .unwrap_or_else(|| "—".to_owned()),
        estimated_decoded_size: file_metadata
            .and_then(|metadata| metadata.estimated_uncompressed_size)
            .map(format_bytes)
            .unwrap_or_else(|| "—".to_owned()),
        animated: file_metadata
            .and_then(|metadata| metadata.animated)
            .map(yes_no)
            .unwrap_or_else(|| yes_no(app.is_gif)),
        max_cache_size: app.max_cache_size,
        sidebar_thumbnail_jobs_pending: app.sidebar_thumbnail_pending.len(),
        sidebar_thumbnail_jobs_failed: app.sidebar_thumbnail_failed.len(),
        sidebar_visible_sources: app.sidebar_visible_sources.len(),
        sidebar_prefetch_sources: app.sidebar_prefetch_sources.len(),
        sidebar_thumbnail_receivers_pending: app.sidebar_thumbnail_receivers.len(),
        home_preview_receivers_pending: app.home_preview_receivers.len(),
        home_thumbnail_cache_writes_pending: app.home_thumbnail_cache_writes.len(),
        preload_tasks: app.preload_tasks.len(),
        preloading_indices: app.preloading_indices.len(),
        preload_workers: app.preload_workers,
        preload_scheduler_active: app.preload_working,
        cache_radius: app.cache_radius,
        preload_generation: app.preload_generation,
        preload_skipped: app.preload_skipped.len(),
        texture_filter: app.settings_manager.get().texture_filter.clone(),
        theme_profile: crate::ui_theme::current_look_profile(ctx).to_owned(),
        selected_window_inner_rect: "Not sampled".to_owned(),
        selected_window_focused: false,
        selected_window_fullscreen: false,
        selected_window_maximized: false,
        keys_down: 0,
        raw_input_events: 0,
        egui_frames: 0,
        egui_passes: 0,
        repaint_requested_last_pass: false,
        widget_hover_inspector: ctx.debug_on_hover(),
        main_view_rect: rect_text(Some(main_viewer_canvas_rect(app, ctx))),
        central_panel_rect: rect_text(Some(app.central_panel_rect)),
        settings_window_open: app.show_settings_menu,
        help_window_open: app.show_help_menu,
        debug_window_open: app.show_debug_window,
        overlay_visible: app.overlay_visible,
        edit_panel_open: app.show_edit_menu,
        metadata_panel_open: app.file_metadata_open,
        compact_ui: app.compactui,
        hamburger_open: app.hamburger_menu_open,
        dialog_open: app.dialog_open,
        sidebar_resize_active: app.sidebar_resize_dragging,
        sidebar_queue_tab: app.sidebar_queue_tab,
        sidebar_favorites_tab: app.sidebar_favorites_tab,
        sidebar_info_tab: app.sidebar_info_tab,
        right_sidebar_actual_width: app.right_sidebar_actual_width,
        sidebar_actual_width: app.sidebar_actual_width,
    }
}

fn capture_report_snapshot(
    app: &AppReportSnapshot,
    ctx: &egui::Context,
    target_viewport_id: egui::ViewportId,
    target_label: &str,
) -> DebugReportSnapshot {
    let mut app_snapshot = app.clone();
    let (inner_rect, focused, fullscreen, maximized, keys_down, event_count) =
        ctx.input_for(target_viewport_id, |input| {
            let viewport = input.viewport();
            (
                viewport.inner_rect,
                viewport.focused.unwrap_or(false),
                viewport.fullscreen.unwrap_or(false),
                viewport.maximized.unwrap_or(false),
                input.keys_down.len(),
                input.raw.events.len(),
            )
        });
    app_snapshot.selected_window_inner_rect = rect_text(inner_rect);
    app_snapshot.selected_window_focused = focused;
    app_snapshot.selected_window_fullscreen = fullscreen;
    app_snapshot.selected_window_maximized = maximized;
    app_snapshot.keys_down = keys_down;
    app_snapshot.raw_input_events = event_count;
    app_snapshot.egui_frames = ctx.cumulative_frame_nr_for(target_viewport_id);
    app_snapshot.egui_passes = ctx.cumulative_pass_nr_for(target_viewport_id);
    app_snapshot.repaint_requested_last_pass =
        ctx.requested_repaint_last_pass_for(&target_viewport_id);
    app_snapshot.widget_hover_inspector = ctx.debug_on_hover();

    let (logs, dropped_logs) = log_history_snapshot();
    DebugReportSnapshot {
        generated_at: chrono::Local::now().to_rfc3339(),
        target_label: target_label.to_owned(),
        target_viewport_id: format!("{target_viewport_id:?}"),
        diagnostics: snapshot(),
        frames: full_frame_history_snapshot(),
        decode_samples: decode_history_snapshot(),
        logs,
        dropped_logs,
        io: crate::io_metrics::snapshot(),
        startup: startup_measurements_snapshot(),
        app: app_snapshot,
    }
}

fn pending_clipboard_reports() -> &'static Mutex<VecDeque<String>> {
    static PENDING: OnceLock<Mutex<VecDeque<String>>> = OnceLock::new();
    PENDING.get_or_init(|| Mutex::new(VecDeque::new()))
}

fn deliver_pending_clipboard_reports(ctx: &egui::Context) {
    let pending = {
        let mut pending = pending_clipboard_reports()
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        std::mem::take(&mut *pending)
    };
    if pending.is_empty() {
        return;
    }
    for report in pending {
        ctx.copy_text(report);
    }
    set_status("Diagnostic report copied to the clipboard.");
}

fn build_report(snapshot: DebugReportSnapshot) -> String {
    let diagnostics = snapshot.diagnostics;
    let app = snapshot.app;
    let mut report = String::new();

    let _ = writeln!(report, "JPEG Viewer Debug Report");
    let _ = writeln!(report, "Generated: {}", snapshot.generated_at);
    let _ = writeln!(report, "Application: {}", env!("CARGO_PKG_VERSION"));
    let _ = writeln!(report, "Build: debug_assertions enabled");
    let _ = writeln!(report);
    let _ = writeln!(
        report,
        "[Startup timings · milliseconds relative to main() entry]"
    );
    for measurement in &snapshot.startup {
        let kind = if measurement.is_event {
            "event"
        } else {
            "span"
        };
        let _ = writeln!(
            report,
            "{} | {} | start {:.2} | duration {:.2} | complete {:.2} | {}",
            kind,
            measurement.name,
            measurement.started_ms,
            measurement.duration_ms,
            measurement.completed_ms,
            measurement.detail.replace('\n', " "),
        );
    }
    if snapshot.startup.is_empty() {
        let _ = writeln!(report, "No startup measurements recorded.");
    }
    let _ = writeln!(report);
    let _ = writeln!(
        report,
        "Selected native window: {} ({})",
        snapshot.target_label, snapshot.target_viewport_id
    );
    let _ = writeln!(report, "Debug window excluded from selectable targets: yes");
    let _ = writeln!(
        report,
        "Rust: {}",
        diagnostics
            .host_info
            .as_ref()
            .map(|host| host.rustc_version.as_str())
            .unwrap_or("Unavailable")
    );
    let _ = writeln!(
        report,
        "OS: {} / {}",
        std::env::consts::OS,
        std::env::consts::ARCH
    );
    let _ = writeln!(
        report,
        "CPU model: {}",
        diagnostics
            .host_info
            .as_ref()
            .map(|host| host.cpu_model.as_str())
            .unwrap_or("Unavailable")
    );
    let _ = writeln!(
        report,
        "System physical memory: {}",
        diagnostics
            .host_info
            .as_ref()
            .and_then(|host| host.system_memory_total_bytes)
            .map(format_bytes)
            .unwrap_or_else(|| "Unavailable".to_owned())
    );
    let _ = writeln!(
        report,
        "System memory available: {}",
        diagnostics
            .system_memory_available_bytes
            .map(format_bytes)
            .unwrap_or_else(|| "Unavailable".to_owned())
    );
    let _ = writeln!(
        report,
        "System memory utilization: {}",
        diagnostics
            .system_memory_percent
            .map(|value| format!("{value:.1}%"))
            .unwrap_or_else(|| "Unavailable".to_owned())
    );
    let _ = writeln!(
        report,
        "Process resident memory: {}",
        diagnostics
            .process_memory_bytes
            .map(format_bytes)
            .unwrap_or_else(|| "Unavailable".to_owned())
    );
    let _ = writeln!(
        report,
        "System CPU utilization: {}",
        diagnostics
            .cpu_percent
            .map(|value| format!("{value:.1}%"))
            .unwrap_or_else(|| "Unavailable".to_owned())
    );
    let _ = writeln!(report);

    let _ = writeln!(report, "[Application state]");
    let _ = writeln!(report, "Workspace: {}", app.workspace);
    let _ = writeln!(report, "Loading state: {}", app.loading_state);
    let _ = writeln!(report, "Collection entries: {}", app.collection_entries);
    let _ = writeln!(report, "Current index: {}", app.current_index);
    let _ = writeln!(report, "Current path: {}", app.current_path);
    let _ = writeln!(report, "Zoom: {:.3}", app.zoom);
    let _ = writeln!(report, "Pan: {:.1}, {:.1}", app.pan_x, app.pan_y);
    let _ = writeln!(
        report,
        "Idle: {}; animating: {}; GIF: {}; preview: {}",
        app.is_idle, app.is_animating, app.is_gif, app.is_preview
    );
    let _ = writeln!(report, "Image error: {}", app.image_error);
    let _ = writeln!(report);

    let _ = writeln!(report, "[Graphics / rendering]");
    let renderer_label = match app.active_graphics_renderer.as_str() {
        "wgpu" => "WGPU",
        "glow" => "Glow / OpenGL",
        _ => "Unknown",
    };
    let _ = writeln!(
        report,
        "Preferred renderer: {}",
        app.preferred_graphics_renderer
    );
    let _ = writeln!(report, "Active renderer: {renderer_label}");
    if let Some(reason) = &app.graphics_renderer_fallback_reason {
        let _ = writeln!(report, "WGPU fallback reason: {reason}");
    }
    if let Some(wgpu) = &app.wgpu_diagnostics {
        let _ = writeln!(report, "WGPU adapter: {}", wgpu.adapter_name);
        let _ = writeln!(report, "WGPU backend: {}", wgpu.adapter_backend);
        let _ = writeln!(report, "WGPU adapter type: {}", wgpu.adapter_type);
        let _ = writeln!(
            report,
            "WGPU vendor/device ID: {} / {}",
            wgpu.vendor_id, wgpu.device_id
        );
        let _ = writeln!(report, "WGPU driver: {}", wgpu.driver);
        let _ = writeln!(report, "WGPU driver details: {}", wgpu.driver_info);
        let _ = writeln!(report, "WGPU surface format: {}", wgpu.target_format);
        let _ = writeln!(
            report,
            "WGPU max 2D texture dimension: {}",
            wgpu.max_texture_dimension_2d
        );
        let _ = writeln!(
            report,
            "WGPU max buffer size: {}",
            format_bytes(wgpu.max_buffer_size)
        );
        let _ = writeln!(
            report,
            "WGPU max storage binding: {}",
            format_bytes(wgpu.max_storage_buffer_binding_size)
        );
        let _ = writeln!(
            report,
            "WGPU enabled features: {}",
            wgpu.enabled_features.replace('\n', ", ")
        );
        let _ = writeln!(
            report,
            "WGPU device lost: {}",
            wgpu.device_lost.as_deref().unwrap_or("No")
        );
        let _ = writeln!(
            report,
            "WGPU fatal error: {}",
            wgpu.fatal_error.as_deref().unwrap_or("No")
        );
        let _ = writeln!(
            report,
            "WGPU uncaptured error count: {}",
            wgpu.uncaptured_error_count
        );
        let _ = writeln!(
            report,
            "WGPU allocator allocated bytes: {}",
            wgpu.allocator_allocated_bytes
                .map(format_bytes)
                .unwrap_or_else(|| "Unavailable".to_owned())
        );
        let _ = writeln!(
            report,
            "WGPU allocator reserved bytes: {}",
            wgpu.allocator_reserved_bytes
                .map(format_bytes)
                .unwrap_or_else(|| "Unavailable".to_owned())
        );
        let _ = writeln!(
            report,
            "WGPU allocator allocations / blocks: {} / {}",
            wgpu.allocator_allocation_count
                .map(|count| count.to_string())
                .unwrap_or_else(|| "Unavailable".to_owned()),
            wgpu.allocator_block_count
                .map(|count| count.to_string())
                .unwrap_or_else(|| "Unavailable".to_owned())
        );
        for (index, adapter) in wgpu.available_adapters.iter().enumerate() {
            let _ = writeln!(report, "WGPU available adapter {}: {}", index + 1, adapter);
        }
        for error in &wgpu.recent_uncaptured_errors {
            let _ = writeln!(report, "WGPU uncaptured error: {error}");
        }
    }
    #[cfg(debug_assertions)]
    {
        let performance = &app.wgpu_upload_performance;
        let _ = writeln!(
            report,
            "WGPU last-frame supplemental upload bytes / writes: {} / {}",
            format_bytes(performance.last_frame_upload_bytes),
            performance.last_frame_upload_calls
        );
        let _ = writeln!(
            report,
            "WGPU average / peak upload bytes (last 120 frames): {} / {}",
            format_bytes(performance.average_frame_upload_bytes),
            format_bytes(performance.peak_frame_upload_bytes)
        );
        let _ = writeln!(
            report,
            "WGPU total supplemental upload bytes / queue writes: {} / {}",
            format_bytes(performance.total_upload_bytes),
            performance.total_upload_calls
        );
        let _ = writeln!(
            report,
            "WGPU image mipmaps completed / failed: {} / {}",
            performance.image_mipmap_completed, performance.image_mipmap_failed
        );
        let _ = writeln!(
            report,
            "WGPU image mipmap last / average ms: {} / {}",
            format_optional_ms(performance.last_image_mipmap_ms),
            format_optional_ms(performance.average_image_mipmap_ms)
        );
        let _ = writeln!(
            report,
            "WGPU virtual tile requests / ready / failed: {} / {} / {}",
            performance.tile_requests, performance.tile_ready, performance.tile_failed
        );
        let _ = writeln!(
            report,
            "WGPU tile preparation last / average / p95 ms: {} / {} / {}",
            format_optional_ms(performance.last_tile_ready_ms),
            format_optional_ms(performance.average_tile_ready_ms),
            format_optional_ms(performance.p95_tile_ready_ms)
        );
        let _ = writeln!(
            report,
            "WGPU tile mipmaps completed / failed: {} / {}",
            performance.tile_mipmap_completed, performance.tile_mipmap_failed
        );
        let _ = writeln!(
            report,
            "WGPU tile mipmap completion last / average / p95 ms: {} / {} / {}",
            format_optional_ms(performance.last_tile_mipmap_ms),
            format_optional_ms(performance.average_tile_mipmap_ms),
            format_optional_ms(performance.p95_tile_mipmap_ms)
        );
        let _ = writeln!(
            report,
            "WGPU virtual-tile evictions total / last minute: {} / {}",
            performance.tile_evictions_total, performance.tile_evictions_last_minute
        );
    }
    #[cfg(not(debug_assertions))]
    let _ = writeln!(
        report,
        "WGPU performance measurements: disabled in release builds (debug_assertions is off)."
    );
    let _ = writeln!(
        report,
        "Current texture: {}",
        app.current_texture_dimensions
    );
    let _ = writeln!(report, "Image cache textures: {}", app.image_cache_textures);
    let _ = writeln!(
        report,
        "Estimated image cache texture memory (including mipmaps): {}",
        format_bytes(app.estimated_image_texture_bytes)
    );
    let _ = writeln!(
        report,
        "Sidebar thumbnail textures: {}",
        app.sidebar_thumbnail_textures
    );
    let _ = writeln!(
        report,
        "Estimated thumbnail texture memory: {}",
        format_bytes(app.estimated_thumbnail_texture_bytes)
    );
    let _ = writeln!(
        report,
        "Virtual texture active: {}",
        app.virtual_texture_active
    );
    let _ = writeln!(
        report,
        "Estimated resident virtual-tile texture memory: {}",
        format_bytes(app.virtual_texture_estimated_bytes)
    );
    if let Some((prepared, total)) = app.virtual_texture_progress {
        let _ = writeln!(
            report,
            "Virtual texture preparation: {} / {} tiles",
            prepared, total
        );
    }
    if let Some(gpu) = &diagnostics.gpu {
        let _ = writeln!(report, "GPU model: {}", gpu.name);
        let _ = writeln!(report, "GPU driver: {}", gpu.driver_version);
        let _ = writeln!(
            report,
            "GPU utilization: {}",
            gpu.utilization_percent
                .map(|value| format!("{value:.1}%"))
                .unwrap_or_else(|| "Unavailable".to_owned())
        );
        let _ = writeln!(
            report,
            "GPU memory: {} / {} MiB",
            gpu.memory_used_mib
                .map(|value| format!("{value:.0}"))
                .unwrap_or_else(|| "Unavailable".to_owned()),
            gpu.memory_total_mib
                .map(|value| format!("{value:.0}"))
                .unwrap_or_else(|| "Unavailable".to_owned())
        );
        let _ = writeln!(
            report,
            "GPU temperature: {}",
            gpu.temperature_c
                .map(|value| format!("{value:.0} °C"))
                .unwrap_or_else(|| "Unavailable".to_owned())
        );
    } else {
        let _ = writeln!(
            report,
            "GPU telemetry: nvidia-smi not available or no NVIDIA GPU detected"
        );
    }
    let _ = writeln!(report);

    let _ = writeln!(report, "[Image loading / decoding]");
    let _ = writeln!(report, "Detected format: {}", app.file_format);
    let _ = writeln!(report, "Original dimensions: {}", app.original_dimensions);
    let _ = writeln!(report, "Source file size: {}", app.source_file_size);
    let _ = writeln!(
        report,
        "Estimated decoded size: {}",
        app.estimated_decoded_size
    );
    let _ = writeln!(report, "Animated: {}", app.animated);
    let _ = writeln!(report, "Recent decoder operations:");
    for decode in snapshot.decode_samples.iter().rev().take(20) {
        let timestamp = chrono::DateTime::<chrono::Local>::from(decode.timestamp)
            .format("%Y-%m-%d %H:%M:%S%.3f");
        let dimensions = decode
            .dimensions
            .map(|(width, height)| format!("{width} × {height}"))
            .unwrap_or_else(|| "Unavailable".to_owned());
        let _ = writeln!(
            report,
            "[{timestamp}] {} via {} · {:.2} ms · {} · {}{}",
            decode.format,
            decode.decoder,
            decode.duration_ms,
            format_bytes(decode.source_bytes as u64),
            dimensions,
            decode
                .error
                .as_ref()
                .map(|error| format!(" · error: {error}"))
                .unwrap_or_default(),
        );
    }
    let _ = writeln!(report);

    let _ = writeln!(report, "[Cache / background workers]");
    let _ = writeln!(
        report,
        "Image cache: {} / {}",
        app.image_cache_textures, app.max_cache_size
    );
    let _ = writeln!(
        report,
        "Sidebar thumbnail cache: {}",
        app.sidebar_thumbnail_textures
    );
    let _ = writeln!(
        report,
        "Pending sidebar thumbnail jobs: {}",
        app.sidebar_thumbnail_jobs_pending
    );
    let _ = writeln!(
        report,
        "Failed sidebar thumbnail jobs: {}",
        app.sidebar_thumbnail_jobs_failed
    );
    let _ = writeln!(
        report,
        "Pending sidebar thumbnail receivers: {}",
        app.sidebar_thumbnail_receivers_pending
    );
    let _ = writeln!(
        report,
        "Pending Home preview receivers: {}",
        app.home_preview_receivers_pending
    );
    let _ = writeln!(
        report,
        "Home thumbnail cache writes pending: {}",
        app.home_thumbnail_cache_writes_pending
    );
    let _ = writeln!(
        report,
        "Preload tasks: {}; preload workers: {}; scheduler active: {}",
        app.preload_tasks, app.preload_workers, app.preload_scheduler_active
    );
    let _ = writeln!(
        report,
        "Preload radius: {}; generation: {}; skipped: {}",
        app.cache_radius, app.preload_generation, app.preload_skipped
    );
    let _ = writeln!(report);

    let _ = writeln!(report, "[egui / selected window]");
    let _ = writeln!(report, "egui: 0.38.0; eframe: 0.38.0; winit: 0.30.13");
    let _ = writeln!(
        report,
        "Selected window: {} ({})",
        snapshot.target_label, snapshot.target_viewport_id
    );
    let _ = writeln!(report, "Debug window excluded from target selection: yes");
    let _ = writeln!(
        report,
        "Theme profile (application-global): {}",
        app.theme_profile
    );
    let _ = writeln!(
        report,
        "Viewport inner rect: {}",
        app.selected_window_inner_rect
    );
    let _ = writeln!(
        report,
        "Focused: {}; maximized: {}; fullscreen: {}",
        app.selected_window_focused, app.selected_window_maximized, app.selected_window_fullscreen
    );
    let _ = writeln!(
        report,
        "Keys held: {}; raw input events: {}",
        app.keys_down, app.raw_input_events
    );
    let _ = writeln!(
        report,
        "egui frames: {}; passes: {}",
        app.egui_frames, app.egui_passes
    );
    let _ = writeln!(
        report,
        "Repaint requested last pass: {}",
        app.repaint_requested_last_pass
    );
    let _ = writeln!(
        report,
        "Widget hover inspector (application-global): {}",
        app.widget_hover_inspector
    );
    let _ = writeln!(report, "Main view rect: {}", app.main_view_rect);
    let _ = writeln!(report, "Central panel rect: {}", app.central_panel_rect);
    let _ = writeln!(
        report,
        "Settings window: {}; Help window: {}; Debug window: {}",
        app.settings_window_open, app.help_window_open, app.debug_window_open
    );
    let _ = writeln!(
        report,
        "Overlay: {}; edit panel: {}; metadata panel: {}; compact UI: {}; hamburger: {}",
        app.overlay_visible,
        app.edit_panel_open,
        app.metadata_panel_open,
        app.compact_ui,
        app.hamburger_open
    );
    let _ = writeln!(
        report,
        "Dialog open: {}; sidebar resize active: {}",
        app.dialog_open, app.sidebar_resize_active
    );
    let _ = writeln!(report, "Texture filter: {}", app.texture_filter);
    let _ = writeln!(report);

    let io = snapshot.io;
    let _ = writeln!(report, "[I/O counters]");
    let _ = writeln!(report, "Source opens: {}", io.source_opens);
    let _ = writeln!(report, "Header probes: {}", io.header_probes);
    let _ = writeln!(
        report,
        "Source reads: {} ({})",
        io.source_reads,
        format_bytes(io.source_bytes)
    );
    let _ = writeln!(
        report,
        "Source cache hits/misses/waits: {}/{}/{}",
        io.source_cache_hits, io.source_cache_misses, io.source_cache_waits
    );
    let _ = writeln!(
        report,
        "Archive opens/extractions: {}/{} ({})",
        io.archive_opens,
        io.archive_extractions,
        format_bytes(io.archive_bytes)
    );
    let _ = writeln!(report, "Metadata queries: {}", io.metadata_queries);
    let _ = writeln!(
        report,
        "Thumbnail cache reads/writes: {}/{} ({})",
        io.thumbnail_cache_reads,
        io.thumbnail_cache_writes,
        format_bytes(io.thumbnail_cache_bytes)
    );
    let _ = writeln!(
        report,
        "Thumbnail temporary reads: {} ({})",
        io.thumbnail_temp_reads,
        format_bytes(io.thumbnail_temp_bytes)
    );
    let _ = writeln!(
        report,
        "Settings saves: {} ({})",
        io.settings_saves,
        format_bytes(io.settings_bytes)
    );
    let _ = writeln!(
        report,
        "Preload cancellations: {}",
        io.preload_cancellations
    );
    let _ = writeln!(report);

    let _ = writeln!(report, "[Monitoring]");
    let _ = writeln!(report, "Monitoring enabled: {}", diagnostics.monitoring);
    let _ = writeln!(
        report,
        "Uptime: {}",
        format_duration(diagnostics.started_at.elapsed())
    );
    let _ = writeln!(
        report,
        "Frame samples in 60s history: {}",
        snapshot.frames.len()
    );
    let _ = writeln!(
        report,
        "Logs captured: {} ({} skipped/discarded)",
        snapshot.logs.len(),
        snapshot.dropped_logs
    );
    let _ = writeln!(report);

    let _ = writeln!(
        report,
        "[Performance history · seconds ago · frame ms · FPS · CPU % · GPU % · process MiB · system RAM %]"
    );
    let now = Instant::now();
    for sample in &snapshot.frames {
        let age = now.duration_since(sample.at).as_secs_f32();
        let _ = writeln!(
            report,
            "-{age:.2}s  {:.2} ms  {:.2} FPS  {}  {}  {}  {}",
            sample.frame_interval_ms,
            sample.fps,
            sample
                .cpu_percent
                .map(|value| format!("{value:.1}"))
                .unwrap_or_else(|| "N/A".to_owned()),
            sample
                .gpu_percent
                .map(|value| format!("{value:.1}"))
                .unwrap_or_else(|| "N/A".to_owned()),
            sample
                .process_memory_mib
                .map(|value| format!("{value:.1}"))
                .unwrap_or_else(|| "N/A".to_owned()),
            sample
                .system_memory_percent
                .map(|value| format!("{value:.1}"))
                .unwrap_or_else(|| "N/A".to_owned())
        );
    }
    let _ = writeln!(report);

    let _ = writeln!(report, "[Captured logs]");
    for entry in snapshot.logs {
        let timestamp = chrono::DateTime::<chrono::Local>::from(entry.timestamp)
            .format("%Y-%m-%d %H:%M:%S%.3f");
        let level = match entry.level {
            LogLevel::Info => "INFO",
            LogLevel::Error => "ERROR",
        };
        let _ = writeln!(
            report,
            "[{timestamp}] [{level}] [{}] {}",
            entry.target, entry.message
        );
    }

    report
}
