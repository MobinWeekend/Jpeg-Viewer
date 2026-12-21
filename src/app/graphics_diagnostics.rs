//! Runtime diagnostics and fatal-error handoff for the active WGPU device.
//!
//! eframe owns the surface and renderer, so a failed WGPU device cannot be
//! replaced in-place. Fatal runtime errors request the root viewport to close;
//! `main` then starts a fresh eframe run with Glow using the reusable native
//! event loop.

use eframe::egui;
use egui_wgpu::RenderState;
#[cfg(debug_assertions)]
use std::collections::VecDeque;
use std::sync::{Arc, Mutex};

#[cfg(debug_assertions)]
const MAX_RECORDED_ERRORS: usize = 16;

#[derive(Clone, Debug, Default)]
pub(crate) struct WgpuRuntimeHealth {
    pub device_lost: Option<String>,
    /// Out-of-memory and internal errors can leave rendering unusable even
    /// when the device-loss callback has not fired yet.
    pub fatal_error: Option<String>,
    pub uncaptured_error_count: u64,
    #[cfg(debug_assertions)]
    pub recent_uncaptured_errors: VecDeque<String>,
}

#[cfg(debug_assertions)]
#[derive(Clone, Debug)]
pub(crate) struct WgpuRuntimeSnapshot {
    pub adapter_name: String,
    pub adapter_backend: String,
    pub adapter_type: String,
    pub vendor_id: String,
    pub device_id: String,
    pub driver: String,
    pub driver_info: String,
    pub target_format: String,
    pub max_texture_dimension_2d: u32,
    pub max_buffer_size: u64,
    pub max_storage_buffer_binding_size: u64,
    pub enabled_features: String,
    pub available_adapters: Vec<String>,
    pub allocator_allocated_bytes: Option<u64>,
    pub allocator_reserved_bytes: Option<u64>,
    pub allocator_allocation_count: Option<usize>,
    pub allocator_block_count: Option<usize>,
    pub device_lost: Option<String>,
    pub fatal_error: Option<String>,
    pub uncaptured_error_count: u64,
    pub recent_uncaptured_errors: Vec<String>,
}

/// Static adapter/device information plus shared state updated by WGPU's
/// callbacks. The device is retained only so the diagnostics window can query
/// the backend's optional allocator report on its normal one-second refresh.
#[derive(Clone)]
pub(crate) struct WgpuRuntimeDiagnostics {
    #[cfg(debug_assertions)]
    adapter_name: String,
    #[cfg(debug_assertions)]
    adapter_backend: String,
    #[cfg(debug_assertions)]
    adapter_type: String,
    #[cfg(debug_assertions)]
    vendor_id: String,
    #[cfg(debug_assertions)]
    device_id: String,
    #[cfg(debug_assertions)]
    driver: String,
    #[cfg(debug_assertions)]
    driver_info: String,
    #[cfg(debug_assertions)]
    target_format: String,
    max_texture_dimension_2d: u32,
    #[cfg(debug_assertions)]
    max_buffer_size: u64,
    #[cfg(debug_assertions)]
    max_storage_buffer_binding_size: u64,
    #[cfg(debug_assertions)]
    enabled_features: String,
    #[cfg(debug_assertions)]
    available_adapters: Vec<String>,
    #[cfg(debug_assertions)]
    device: egui_wgpu::wgpu::Device,
    health: Arc<Mutex<WgpuRuntimeHealth>>,
}

impl WgpuRuntimeDiagnostics {
    /// Maximum 2D texture dimension supported by the active WGPU device.
    pub(crate) fn max_texture_dimension_2d(&self) -> u32 {
        self.max_texture_dimension_2d
    }

    /// Whether any uncaptured WGPU error or unexpected device loss was recorded.
    pub(crate) fn should_recommend_glow_restart(&self) -> bool {
        self.health
            .lock()
            .map(|health| health.device_lost.is_some() || health.uncaptured_error_count > 0)
            .unwrap_or_else(|poisoned| {
                let health = poisoned.into_inner();
                health.device_lost.is_some() || health.uncaptured_error_count > 0
            })
    }

    pub(crate) fn capture(
        render_state: &RenderState,
        ctx: egui::Context,
        runtime_fallback_signal: Arc<Mutex<Option<String>>>,
    ) -> Self {
        #[cfg(debug_assertions)]
        let info = render_state.adapter.get_info();
        let device_limits = render_state.device.limits();

        #[cfg(all(debug_assertions, not(target_arch = "wasm32")))]
        let available_adapters = render_state
            .available_adapters
            .iter()
            .map(|adapter| {
                let info = adapter.get_info();
                format!(
                    "{} · {:?} · {:?}",
                    info.name, info.backend, info.device_type
                )
            })
            .collect::<Vec<_>>();
        #[cfg(all(debug_assertions, target_arch = "wasm32"))]
        let available_adapters = Vec::new();

        let health = Arc::new(Mutex::new(WgpuRuntimeHealth::default()));

        let lost_health = Arc::clone(&health);
        let lost_ctx = ctx.clone();
        let lost_fallback_signal = Arc::clone(&runtime_fallback_signal);
        render_state
            .device
            .set_device_lost_callback(move |reason, message| {
                // eframe/device teardown reports Destroyed during normal shutdown.
                // Only an unexpected loss is a runtime fault worth surfacing.
                if reason == egui_wgpu::wgpu::DeviceLostReason::Destroyed {
                    return;
                }

                let details = format!("{reason:?}: {message}");
                eprintln!("WGPU device lost: {details}");
                let mut health = lost_health
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner);
                health.device_lost = Some(details.clone());
                drop(health);
                request_runtime_glow_fallback(
                    &lost_fallback_signal,
                    &lost_ctx,
                    format!("WGPU device lost: {details}"),
                );
            });

        let error_health = Arc::clone(&health);
        let error_ctx = ctx;
        let error_fallback_signal = runtime_fallback_signal;
        render_state
            .device
            .on_uncaptured_error(Arc::new(move |error| {
                // Installing an uncaptured-error handler replaces wgpu's
                // default panic handler. Preserve the severity distinction in
                // diagnostics rather than silently treating every error as a
                // non-fatal validation warning.
                let (category, fatal) = match &error {
                    egui_wgpu::wgpu::Error::OutOfMemory { .. } => ("Out of memory", true),
                    egui_wgpu::wgpu::Error::Internal { .. } => ("Internal GPU error", true),
                    egui_wgpu::wgpu::Error::Validation { .. } => ("Validation error", false),
                };
                let details = format!("{category}: {error}");
                eprintln!("Uncaptured WGPU error: {details}");
                let mut health = error_health
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner);
                health.uncaptured_error_count = health.uncaptured_error_count.saturating_add(1);
                if fatal {
                    health.fatal_error = Some(details.clone());
                }
                #[cfg(debug_assertions)]
                {
                    health.recent_uncaptured_errors.push_back(details.clone());
                    while health.recent_uncaptured_errors.len() > MAX_RECORDED_ERRORS {
                        health.recent_uncaptured_errors.pop_front();
                    }
                }
                drop(health);

                // The user requested Glow as a fallback for any WGPU error.
                // Validation errors are still classified separately above, but
                // every uncaptured error closes this session and retries Glow.
                request_runtime_glow_fallback(&error_fallback_signal, &error_ctx, details);
            }));

        Self {
            #[cfg(debug_assertions)]
            adapter_name: info.name,
            #[cfg(debug_assertions)]
            adapter_backend: format!("{:?}", info.backend),
            #[cfg(debug_assertions)]
            adapter_type: format!("{:?}", info.device_type),
            #[cfg(debug_assertions)]
            vendor_id: format!("0x{:04X}", info.vendor),
            #[cfg(debug_assertions)]
            device_id: format!("0x{:04X}", info.device),
            #[cfg(debug_assertions)]
            driver: info.driver,
            #[cfg(debug_assertions)]
            driver_info: info.driver_info,
            #[cfg(debug_assertions)]
            target_format: format!("{:?}", render_state.target_format),
            max_texture_dimension_2d: device_limits.max_texture_dimension_2d,
            #[cfg(debug_assertions)]
            max_buffer_size: device_limits.max_buffer_size,
            #[cfg(debug_assertions)]
            max_storage_buffer_binding_size: device_limits.max_storage_buffer_binding_size,
            #[cfg(debug_assertions)]
            enabled_features: format!("{:#?}", render_state.device.features()),
            #[cfg(debug_assertions)]
            available_adapters,
            #[cfg(debug_assertions)]
            device: render_state.device.clone(),
            health,
        }
    }

    #[cfg(debug_assertions)]
    pub(crate) fn snapshot(&self) -> WgpuRuntimeSnapshot {
        let (device_lost, fatal_error, uncaptured_error_count, recent_uncaptured_errors) = self
            .health
            .lock()
            .map(|health| {
                (
                    health.device_lost.clone(),
                    health.fatal_error.clone(),
                    health.uncaptured_error_count,
                    health.recent_uncaptured_errors.iter().cloned().collect(),
                )
            })
            .unwrap_or_else(|poisoned| {
                let health = poisoned.into_inner();
                (
                    health.device_lost.clone(),
                    health.fatal_error.clone(),
                    health.uncaptured_error_count,
                    health.recent_uncaptured_errors.iter().cloned().collect(),
                )
            });

        // Avoid querying allocator internals after a device-loss or fatal GPU
        // error. Some native backends cannot produce a meaningful report once
        // the device is no longer operational.
        let allocator_report = if device_lost.is_none() && fatal_error.is_none() {
            self.device.generate_allocator_report()
        } else {
            None
        };
        WgpuRuntimeSnapshot {
            adapter_name: self.adapter_name.clone(),
            adapter_backend: self.adapter_backend.clone(),
            adapter_type: self.adapter_type.clone(),
            vendor_id: self.vendor_id.clone(),
            device_id: self.device_id.clone(),
            driver: self.driver.clone(),
            driver_info: self.driver_info.clone(),
            target_format: self.target_format.clone(),
            max_texture_dimension_2d: self.max_texture_dimension_2d,
            max_buffer_size: self.max_buffer_size,
            max_storage_buffer_binding_size: self.max_storage_buffer_binding_size,
            enabled_features: self.enabled_features.clone(),
            available_adapters: self.available_adapters.clone(),
            allocator_allocated_bytes: allocator_report
                .as_ref()
                .map(|report| report.total_allocated_bytes),
            allocator_reserved_bytes: allocator_report
                .as_ref()
                .map(|report| report.total_reserved_bytes),
            allocator_allocation_count: allocator_report
                .as_ref()
                .map(|report| report.allocations.len()),
            allocator_block_count: allocator_report.as_ref().map(|report| report.blocks.len()),
            device_lost,
            fatal_error,
            uncaptured_error_count,
            recent_uncaptured_errors,
        }
    }
}

/// Ask the native runner to tear down the failed WGPU session. `main` observes
/// the recorded reason after `run_native` returns and starts a new Glow session.
fn request_runtime_glow_fallback(
    signal: &Arc<Mutex<Option<String>>>,
    ctx: &egui::Context,
    reason: String,
) {
    let mut signal = signal
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    if signal.is_none() {
        *signal = Some(reason);
    }
    drop(signal);

    // Context is Send + Sync; callbacks may be invoked from the GPU worker
    // thread. Viewport commands are queued and processed by the UI event loop.
    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
    ctx.request_repaint();
}
