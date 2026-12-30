mod aspect_ratio;
mod blocked;
mod cache;
mod commands;
pub(crate) mod constants;
pub(crate) mod edit;
pub(crate) mod exif_edit;
mod external_open;
pub(crate) mod edge_button;
mod long_view;
mod tall_preview;
mod feedback;
mod file_detection;
mod file_ops;
mod frame_limiter;
mod graphics_diagnostics;
mod hardcoded_input;
mod home_thumbnail_cache;
mod image_metadata;
pub(crate) mod inspect;
mod loading;
mod navigation;
pub(crate) mod popout;
mod preload;
mod printing;
pub(crate) mod data_ui;
pub(crate) mod queues;
pub(crate) mod settings_menu;
mod sharing;
pub(crate) mod slideshow;
mod svg_view;
mod tag_badges;
mod texture_mipmap;
mod theme_editor;
pub(crate) mod theme_management;
mod theme_watcher;
pub(crate) mod transition;
pub mod types;
pub(crate) mod ui;
mod update;
mod virtual_texture;
mod visibility_watcher;
mod window_sizing;
pub(crate) mod workspace;

pub use types::ViewerApp;

pub(crate) fn set_mipmap_backend(renderer: &str) {
    texture_mipmap::set_mipmap_backend(renderer);
}

/// Capture WGPU diagnostics and install runtime error/fallback handlers.
pub(crate) fn capture_wgpu_graphics_diagnostics(
    render_state: &egui_wgpu::RenderState,
    ctx: eframe::egui::Context,
    runtime_fallback_signal: std::sync::Arc<std::sync::Mutex<Option<String>>>,
) -> graphics_diagnostics::WgpuRuntimeDiagnostics {
    graphics_diagnostics::WgpuRuntimeDiagnostics::capture(
        render_state,
        ctx,
        runtime_fallback_signal,
    )
}
