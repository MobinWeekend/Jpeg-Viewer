#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

#[cfg(debug_assertions)]
#[macro_use]
mod debug_logging;

mod app;
mod decoder;
mod imaging;
mod input;
#[cfg(debug_assertions)]
mod io_metrics;
mod platform;
mod settings;
mod ui_theme;

use app::ViewerApp;
use eframe::egui;
use raw_window_handle::{HasDisplayHandle, HasWindowHandle};
use std::sync::{Arc, Mutex};

fn open_startup_paths(
    app: &mut ViewerApp,
    startup_paths: Vec<std::path::PathBuf>,
    ctx: &egui::Context,
) {
    if startup_paths.len() == 1
        && startup_paths[0]
            .extension()
            .is_some_and(|ext| ext.to_string_lossy().eq_ignore_ascii_case("jvq"))
    {
        app.open_queue_file(&startup_paths[0], ctx, false);
    } else if startup_paths.len() == 1 {
        app.open_path(startup_paths[0].clone());
    } else if !startup_paths.is_empty() {
        app.load_dropped_files(startup_paths);
    }
}

/// Shared application icon data for the root and utility native viewports.
pub(crate) fn application_window_icon_data() -> egui::IconData {
    static ICON: std::sync::OnceLock<egui::IconData> = std::sync::OnceLock::new();
    ICON.get_or_init(|| {
        let image = image::load_from_memory(include_bytes!("../assets/icons/icon.png"))
            .expect("Failed to load JPEG Viewer window icon")
            .into_rgba8();
        let (width, height) = image.dimensions();
        egui::IconData {
            rgba: image.into_raw(),
            width,
            height,
        }
    })
    .clone()
}

fn native_options(
    viewport: egui::ViewportBuilder,
    renderer: eframe::Renderer,
) -> eframe::NativeOptions {
    eframe::NativeOptions {
        viewport,
        // Progressive mipmaps use GL callbacks under Glow and native multi-level
        // textures under WGPU; both paths share the same per-frame upload budget.
        renderer,
        // Keep the native event loop reusable so a fatal WGPU runtime error can
        // close the failed session and restart the app with Glow.
        run_and_return: true,
        // Geometry is persisted in settings.ini by save_window_state(), which
        // normalizes egui's zoom-scaled viewport coordinates before saving. Disable
        // eframe's separate persistence path to avoid competing geometry restorations.
        persist_window: false,
        ..Default::default()
    }
}

fn app_creator(
    startup_paths: Vec<std::path::PathBuf>,
    settings_manager: Arc<Mutex<Option<settings::SettingsManager>>>,
    instance_server: Arc<Mutex<Option<crate::platform::instance::InstanceServer>>>,
    active_graphics_renderer: &'static str,
    fallback_reason: Option<String>,
    runtime_fallback_signal: Arc<Mutex<Option<String>>>,
) -> impl FnOnce(
    &eframe::CreationContext<'_>,
) -> Result<Box<dyn eframe::App>, Box<dyn std::error::Error + Send + Sync>> {
    move |cc| {
        #[cfg(debug_assertions)]
        crate::app::ui::debug_window::finish_native_startup_measurement(format!(
            "{} renderer and native viewport ready; eframe invoked the app creator",
            active_graphics_renderer
        ));
        #[cfg(debug_assertions)]
        crate::app::ui::debug_window::record_startup_event_once(
            "Application creator entered",
            format!("active renderer: {active_graphics_renderer}"),
        );

        // Do not install a generic platform font set here. The selected theme is
        // applied before this creator returns, and its complete font definitions
        // include the platform fallback. Building them there avoids resolving
        // system fonts once here and then resolving them again for the active theme.

        #[cfg(debug_assertions)]
        let platform_window_timer = crate::app::ui::debug_window::startup_timer(
            "Initialize native platform window integration",
        );
        let raw_display_handle = cc.display_handle().ok().map(|display| display.as_raw());
        #[cfg(target_os = "linux")]
        crate::platform::linux_pointer_recovery::initialize(raw_display_handle.clone());

        crate::ui_theme::platform_backdrop::initialize(
            cc.window_handle().ok().map(|window| window.as_raw()),
            raw_display_handle,
        );
        #[cfg(debug_assertions)]
        platform_window_timer
            .finish("Platform pointer recovery and backdrop initialization completed");

        #[cfg(debug_assertions)]
        let settings_transfer_timer =
            crate::app::ui::debug_window::startup_timer("Acquire initialized settings manager");
        let settings_manager = settings_manager
            .lock()
            .ok()
            .and_then(|mut manager| manager.take())
            .unwrap_or_else(settings::SettingsManager::new);
        #[cfg(debug_assertions)]
        settings_transfer_timer.finish("Settings manager transferred into app creator");

        let initial_window_maximized_or_fullscreen = {
            let settings = settings_manager.get();
            settings.window_maximized || settings.start_fullscreen
        };
        crate::ui_theme::platform_backdrop::set_native_window_shape(
            settings_manager.get().native_window_rounding,
            initial_window_maximized_or_fullscreen,
        );

        #[cfg(debug_assertions)]
        let app_construction_timer =
            crate::app::ui::debug_window::startup_timer("Construct ViewerApp");
        // Reapplied on every start: installers, default apps, and icon themes change.
        platform::file_icons::apply_in_background(app::settings_menu::general::file_icon_policy(
            settings_manager.get(),
        ));
        let mut app = ViewerApp::new(settings_manager);
        #[cfg(debug_assertions)]
        app_construction_timer.finish(
            "ViewerApp::new completed; includes theme discovery and app state construction",
        );
        app.active_graphics_renderer = active_graphics_renderer.to_owned();
        app.graphics_renderer_fallback_reason = fallback_reason;
        app.wgpu_graphics_diagnostics = cc.wgpu_render_state.as_ref().map(|render_state| {
            crate::app::capture_wgpu_graphics_diagnostics(
                render_state,
                cc.egui_ctx.clone(),
                Arc::clone(&runtime_fallback_signal),
            )
        });

        app.instance_server = instance_server
            .lock()
            .ok()
            .and_then(|mut server| server.take());
        // Reacquire the single-instance lock if a renderer startup attempt reached
        // app creation but subsequently failed before the event loop became active.
        if app.instance_server.is_none() && app.settings_manager.get().single_instance_enabled {
            match crate::platform::instance::launch_or_forward(
                app.settings_manager.path(),
                Vec::new(),
            ) {
                Ok(crate::platform::instance::LaunchOutcome::Primary(server)) => {
                    app.instance_server = Some(server);
                }
                Ok(crate::platform::instance::LaunchOutcome::Forwarded) => {
                    eprintln!(
                        "Could not reacquire the single-instance lock after renderer startup failure"
                    );
                }
                Err(error) => {
                    eprintln!("Could not reacquire the single-instance lock: {error}");
                }
            }
        }

        if let Some(server) = app.instance_server.as_ref() {
            // Wake the event loop when another process forwards an open request.
            server.set_repaint_context(cc.egui_ctx.clone());
        }
        #[cfg(debug_assertions)]
        let startup_paths_timer =
            crate::app::ui::debug_window::startup_timer("Process command-line startup paths");
        if app.instance_server.is_some() {
            // Delay startup processing slightly so separate file-manager
            // activations can be combined with this process's first path.
            app.enqueue_external_open_paths(startup_paths, &cc.egui_ctx);
        } else {
            open_startup_paths(&mut app, startup_paths, &cc.egui_ctx);
        }
        #[cfg(debug_assertions)]
        startup_paths_timer
            .finish("Startup path dispatch completed; any image decoding continues asynchronously");

        // Apply saved theme.
        #[cfg(debug_assertions)]
        let saved_theme_timer = crate::app::ui::debug_window::startup_timer(
            "Apply saved appearance and external theme",
        );
        let saved_settings = app.settings_manager.get().clone();
        let theme_pref = crate::ui_theme::effective_theme_preference(
            &saved_settings.theme_preference,
            &saved_settings.look_preference,
        );
        // "System" must not turn dark just because the OS reports nothing.
        let fallback = crate::ui_theme::fallback_appearance();
        cc.egui_ctx
            .options_mut(|options| options.fallback_theme = fallback);
        cc.egui_ctx.set_theme(theme_pref);
        {
            let settings = app.settings_manager.get().clone();
            crate::ui_theme::set_look_profile(&cc.egui_ctx, &settings.look_preference);
            // Apply the master setting first to avoid briefly enabling a backdrop
            // for users who have explicitly disabled it in their saved preferences.
            crate::ui_theme::set_os_background_blur_preference(&cc.egui_ctx, &settings);
            crate::ui_theme::set_disable_os_background_blur_in_fullscreen(
                &cc.egui_ctx,
                settings.disable_os_background_blur_in_fullscreen,
            );
            crate::ui_theme::set_disable_os_background_blur_when_tiled(
                &cc.egui_ctx,
                settings.disable_os_background_blur_when_tiled,
            );
            crate::app::ui::set_desktop_menu_bar_preference(
                &cc.egui_ctx,
                &settings.desktop_menu_bar_preference,
            );
            crate::ui_theme::apply_polished_style_with_options(
                &cc.egui_ctx,
                &settings.ui_accent_color,
                settings.ui_scale,
                settings.ui_text_scale,
            );
            app.apply_external_theme_from_settings(&cc.egui_ctx, &settings);
        }
        #[cfg(debug_assertions)]
        saved_theme_timer.finish("Saved look profile, style and selected external theme applied");
        #[cfg(debug_assertions)]
        crate::app::ui::debug_window::record_startup_event_once(
            "Initial application setup completed",
            "ViewerApp constructed and saved appearance applied",
        );

        Ok(Box::new(app))
    }
}

fn main() -> eframe::Result<()> {
    let result = run();
    // The app and its settings are dropped, so the data is safe to move.
    settings::location::finish_pending_job();
    result
}

fn run() -> eframe::Result<()> {
    #[cfg(debug_assertions)]
    crate::app::ui::debug_window::initialize_startup_metrics();

    #[cfg(debug_assertions)]
    let settings_timer = crate::app::ui::debug_window::startup_timer("Load application settings");
    let settings_manager = settings::SettingsManager::new();
    #[cfg(debug_assertions)]
    settings_timer.finish("SettingsManager::new completed");
    let app_settings = settings_manager.get().clone();
    let startup_paths: Vec<std::path::PathBuf> =
        std::env::args_os().skip(1).map(Into::into).collect();
    #[cfg(debug_assertions)]
    crate::app::ui::debug_window::record_startup_event_once(
        "Command-line arguments parsed",
        format!("{} startup argument(s)", startup_paths.len()),
    );
    #[cfg(debug_assertions)]
    let single_instance_timer =
        crate::app::ui::debug_window::startup_timer("Single-instance arbitration");
    let instance_server = if app_settings.single_instance_enabled {
        match crate::platform::instance::launch_or_forward(
            settings_manager.path(),
            startup_paths.clone(),
        ) {
            Ok(crate::platform::instance::LaunchOutcome::Primary(server)) => Some(server),
            Ok(crate::platform::instance::LaunchOutcome::Forwarded) => return Ok(()),
            Err(error) => {
                eprintln!("Could not contact the running JPEG Viewer instance: {error}");
                // Do not start a second process when the single-instance lock is held
                // but the local forwarding endpoint is temporarily unavailable.
                return Ok(());
            }
        }
    } else {
        None
    };
    #[cfg(debug_assertions)]
    single_instance_timer.finish(if app_settings.single_instance_enabled {
        if instance_server.is_some() {
            "This process owns the single-instance endpoint"
        } else {
            "No server retained (forwarded or startup exited)"
        }
    } else {
        "Single-instance mode disabled"
    });

    settings::instances::register();

    #[cfg(debug_assertions)]
    let icon_timer = crate::app::ui::debug_window::startup_timer("Load application window icon");
    let icon = application_window_icon_data();
    #[cfg(debug_assertions)]
    icon_timer.finish("Embedded PNG decoded and converted to icon data");

    #[cfg(debug_assertions)]
    let viewport_timer = crate::app::ui::debug_window::startup_timer(
        "Prepare native window and viewport configuration",
    );

    let mut viewport = egui::ViewportBuilder::default()
        // Match the Linux desktop entry ID so Wayland compositors (including COSMIC)
        // associate the window with its launcher and can restore minimized windows.
        .with_app_id("com.jpegviewer.JpegViewer")
        .with_icon(icon)
        .with_decorations(crate::app::ui::native_decorations_enabled(&app_settings))
        // Keep an alpha-capable native surface on all desktop platforms. Linux
        // Wayland uses ext-background-effect-v1 when supported; other platforms
        // retain an opaque clear color unless their native backdrop is active.
        .with_transparent(true)
        // Keep file drops enabled for platform backends. On native Wayland,
        // the pinned winit patch below supplies the missing data-device events.
        .with_drag_and_drop(true)
        .with_resizable(true)
        .with_min_inner_size(crate::app::ui::MAIN_WINDOW_MIN_INNER_SIZE);

    // A maximized Win32 window must let the window manager calculate its
    // monitor/work-area bounds. Combining a restored inner size (and position)
    // with `with_maximized(true)` can leave a decorated window partially sized
    // on Windows 10/11, with unused strips of the monitor exposed. Saved geometry
    // is only applied when starting in the restored state.
    let start_maximized = app_settings.window_maximized && !app_settings.start_fullscreen;
    if !start_maximized {
        if !app_settings.start_centered
            && let Some(pos) = app_settings.window_pos
        {
            viewport = viewport.with_position(pos);
        }
        // A fresh installation has no saved geometry yet. Start at a useful
        // 800x600 client size instead of relying on the platform's arbitrary
        // default; saved user geometry always takes precedence.
        viewport = viewport.with_inner_size(
            app_settings
                .window_size
                .unwrap_or(crate::app::ui::MAIN_WINDOW_DEFAULT_INNER_SIZE),
        );
    } else {
        // Place the initial native window on the selected display before asking
        // the window manager to maximize it. Moving an already-maximized window
        // is not reliable across all desktop environments.
        let monitors = crate::platform::monitors::available_monitors();
        let saved_window_rect =
            app_settings
                .window_pos
                .zip(app_settings.window_size)
                .map(|(position, size)| {
                    egui::Rect::from_min_size(
                        egui::pos2(position[0], position[1]),
                        egui::vec2(size[0], size[1]),
                    )
                });
        if let Some(monitor) = crate::platform::monitors::resolve_default_monitor_at(
            &monitors,
            &app_settings.window_default_monitor,
            saved_window_rect,
        ) {
            viewport = viewport.with_position(egui::pos2(monitor.x + 24.0, monitor.y + 24.0));
        }
        viewport = viewport.with_maximized(true);
    }

    #[cfg(debug_assertions)]
    viewport_timer
        .finish("Window decorations, geometry, monitor placement and viewport options prepared");

    // Keep move-only startup resources available for a second run_native call
    // after either WGPU initialization failure or an uncaptured runtime WGPU error.
    let settings_manager_slot = Arc::new(Mutex::new(Some(settings_manager)));
    let instance_server_slot = Arc::new(Mutex::new(instance_server));

    let runtime_fallback_signal = Arc::new(Mutex::new(None::<String>));
    let run_with_renderer = |renderer: eframe::Renderer, fallback_reason: Option<String>| {
        let renderer_name = match &renderer {
            eframe::Renderer::Glow => "glow",
            eframe::Renderer::Wgpu => "wgpu",
        };
        crate::app::set_mipmap_backend(renderer_name);

        #[cfg(debug_assertions)]
        crate::app::ui::debug_window::begin_native_startup_measurement(format!(
            "Initialize native window and {renderer_name} renderer"
        ));
        #[cfg(debug_assertions)]
        crate::app::ui::debug_window::record_startup_event_once(
            "Native event-loop startup requested",
            format!("renderer attempt: {renderer_name}"),
        );

        let result = eframe::run_native(
            "JPEG Viewer",
            native_options(viewport.clone(), renderer),
            Box::new(app_creator(
                startup_paths.clone(),
                Arc::clone(&settings_manager_slot),
                Arc::clone(&instance_server_slot),
                renderer_name,
                fallback_reason,
                Arc::clone(&runtime_fallback_signal),
            )),
        );

        #[cfg(debug_assertions)]
        if result.is_err() {
            crate::app::ui::debug_window::finish_native_startup_measurement(
                "Renderer/native initialization failed before app creator entry",
            );
        } else {
            crate::app::ui::debug_window::finish_native_startup_measurement(
                "eframe returned without consuming the native startup timer",
            );
        }

        result
    };

    if app_settings.graphics_renderer == "glow" {
        return run_with_renderer(eframe::Renderer::Glow, None);
    }

    match run_with_renderer(eframe::Renderer::Wgpu, None) {
        Err(wgpu_error) => {
            eprintln!("WGPU renderer initialization failed; retrying with Glow: {wgpu_error}");
            match run_with_renderer(eframe::Renderer::Glow, Some(wgpu_error.to_string())) {
                Ok(()) => Ok(()),
                Err(glow_error) => {
                    eprintln!("Glow fallback also failed to start: {glow_error}");
                    Err(glow_error)
                }
            }
        }
        Ok(()) => {
            let runtime_failure = runtime_fallback_signal
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .take();

            let Some(reason) = runtime_failure else {
                return Ok(());
            };

            eprintln!("WGPU failed at runtime; restarting JPEG Viewer with Glow: {reason}");

            // Persist Glow as the new preference to prevent a failing WGPU backend
            // from causing the same failure on every subsequent launch. The
            // user can switch back to WGPU in Settings -> Advanced.
            let mut manager = settings::SettingsManager::new();
            if let Err(error) = manager.update(|settings| {
                settings.graphics_renderer = "glow".to_owned();
            }) {
                eprintln!("Could not update renderer preference after WGPU failure: {error}");
            }
            if let Err(error) = manager.save_if_dirty() {
                eprintln!("Could not persist Glow fallback preference: {error}");
            }
            *settings_manager_slot
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner) = Some(manager);

            match run_with_renderer(
                eframe::Renderer::Glow,
                Some(format!("WGPU runtime failure: {reason}")),
            ) {
                Ok(()) => Ok(()),
                Err(glow_error) => {
                    eprintln!("Glow fallback also failed to start: {glow_error}");
                    Err(glow_error)
                }
            }
        }
    }
}
