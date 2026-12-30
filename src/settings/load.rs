use super::{
    AppSettings, CURRENT_WINDOW_MONITOR_DEFAULT_SCHEMA, PROFILE_DERIVED_OVERRIDE_MARKERS_SCHEMA,
    SETTINGS_SCHEMA_VERSION, SHARED_THEME_SELECTION_SCHEMA, SettingsManager,
    THEME_PREFERENCE_OVERRIDE_MARKERS_SCHEMA, WINDOW_GEOMETRY_NORMALIZED_SCHEMA,
};
use ini::Ini;
use std::fs;
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

fn valid_navigation_transition(value: &str) -> bool {
    matches!(
        value,
        "none"
            | "fade"
            | "slide"
            | "dial-up"
            | "cyberpunk-glitch"
            | "dissolve-blocks"
            | "dither-gradient"
            | "book-page-flip"
            | "glass-shatter"
            | "random"
    )
}

fn load_transition_parameters(
    section: &ini::Properties,
    prefix: &str,
    settings: &mut super::AppSettings,
) {
    let read_u64 = |suffix: &str, default: u64, min: u64, max: u64| {
        section
            .get(&format!("{prefix}_{suffix}"))
            .and_then(|value| value.parse::<u64>().ok())
            .map(|value| value.clamp(min, max))
            .unwrap_or(default)
    };
    let read_u32 = |suffix: &str, default: u32, min: u32, max: u32| {
        section
            .get(&format!("{prefix}_{suffix}"))
            .and_then(|value| value.parse::<u32>().ok())
            .map(|value| value.clamp(min, max))
            .unwrap_or(default)
    };
    let read_f32 = |suffix: &str, default: f32, min: f32, max: f32| {
        section
            .get(&format!("{prefix}_{suffix}"))
            .and_then(|value| value.parse::<f32>().ok())
            .filter(|value| value.is_finite() && (min..=max).contains(value))
            .unwrap_or(default)
    };
    // Schema 21 stored a fixed entry direction. Schema 22 stores only the
    // movement axis; the actual entry side is derived from next/previous.
    let direction = match section.get(&format!("{prefix}_direction")) {
        Some("vertical" | "up" | "down") => "vertical",
        Some("horizontal" | "left" | "right") | None => "horizontal",
        Some(_) => "horizontal",
    }
    .to_owned();
    let dither_direction = section
        .get(&format!("{prefix}_dither_direction"))
        .filter(|value| matches!(*value, "left" | "right"))
        .unwrap_or("left")
        .to_string();

    if prefix == "main_view_transition" {
        settings.main_view_transition_duration_ms = read_u64("duration_ms", 450, 50, 2000);
        settings.main_view_transition_direction = direction;
        settings.main_view_transition_dither_direction = dither_direction;
        settings.main_view_transition_glitch_strength =
            read_f32("glitch_strength", 55.0, 10.0, 100.0);
        settings.main_view_transition_block_size = read_u32("block_size", 12, 4, 16);
        settings.main_view_transition_dither_size = read_u32("dither_size", 10, 4, 32);
        settings.main_view_transition_dialup_kbps = read_u32("dialup_kbps", 28, 1, 56);
    } else {
        settings.slideshow_transition_duration_ms = read_u64("duration_ms", 450, 50, 2000);
        settings.slideshow_transition_direction = direction;
        settings.slideshow_transition_dither_direction = dither_direction;
        settings.slideshow_transition_glitch_strength =
            read_f32("glitch_strength", 55.0, 10.0, 100.0);
        settings.slideshow_transition_block_size = read_u32("block_size", 12, 4, 16);
        settings.slideshow_transition_dither_size = read_u32("dither_size", 10, 4, 32);
        settings.slideshow_transition_dialup_kbps = read_u32("dialup_kbps", 28, 1, 56);
    }
}

impl SettingsManager {
    /// Compatibility wrapper used by settings tests and internal callers that
    /// only need the resulting settings, not the persisted schema version.
    #[allow(dead_code)] //This acctually gets used!
    pub(super) fn load_from_file(path: &PathBuf, error_out: &mut Option<String>) -> AppSettings {
        Self::load_from_file_with_schema(path, error_out).0
    }

    /// Load settings and return the schema version found in the same parsed INI
    /// document. This avoids parsing settings.ini twice during application startup.
    pub(super) fn load_from_file_with_schema(
        path: &PathBuf,
        error_out: &mut Option<String>,
    ) -> (AppSettings, u32) {
        #[cfg(debug_assertions)]
        let settings_parse_timer =
            crate::app::ui::debug_window::startup_timer("Read and parse settings.ini");

        if !path.exists() {
            #[cfg(debug_assertions)]
            settings_parse_timer
                .finish("No settings file existed; defaults selected without an INI read");
            return (AppSettings::default(), 0);
        }

        let result = match Ini::load_from_file(path) {
            Ok(conf) => {
                let mut settings = AppSettings::default();
                let mut loaded_schema_version = 0_u32;

                // Get the Settings section
                if let Some(section) = conf.section(Some("Settings")) {
                    // Older files without a version are treated as schema 0. Loading
                    // starts from defaults, so newly introduced keys migrate safely.
                    // Unknown future versions are still read conservatively by known key.
                    if let Some(version) = section.get("schema_version") {
                        match version.parse::<u32>() {
                            Ok(v) => {
                                loaded_schema_version = v;
                                if v > SETTINGS_SCHEMA_VERSION {
                                    eprintln!(
                                        "Settings file schema version {} is newer than supported version {}; known settings will be loaded.",
                                        v, SETTINGS_SCHEMA_VERSION
                                    );
                                }
                            }
                            Err(_) => eprintln!(
                                "Invalid settings schema_version; treating file as legacy settings."
                            ),
                        }
                    }
                    // Read b_ctrl_invert (boolean)
                    if let Some(value) = section.get("b_ctrl_invert") {
                        settings.b_ctrl_invert = Self::parse_bool(value);
                    }
                    if let Some(value) = section.get("window_move_mouse_shortcut_enabled") {
                        settings.window_move_mouse_shortcut_enabled = Self::parse_bool(value);
                    }
                    if let Some(value) = section.get("window_resize_mouse_shortcut_enabled") {
                        settings.window_resize_mouse_shortcut_enabled = Self::parse_bool(value);
                    }
                    if let Some(value) = section.get("zoom_step_mouse_right_button")
                        && let Ok(step_mouse_right_button) = value.parse::<f32>()
                        && step_mouse_right_button.is_finite()
                        && (1.05..=2.0).contains(&step_mouse_right_button)
                    {
                        settings.zoom_step_mouse_right_button = step_mouse_right_button;
                    }
                    if let Some(value) = section.get("zoom_step_mouse_wheel")
                        && let Ok(step_mouse_wheel) = value.parse::<f32>()
                        && step_mouse_wheel.is_finite()
                        && (1.05..=2.0).contains(&step_mouse_wheel)
                    {
                        settings.zoom_step_mouse_wheel = step_mouse_wheel;
                    }
                    if let Some(value) = section.get("show_side_navigation_buttons")
                        && let Ok(show) = value.parse::<bool>()
                    {
                        settings.show_side_navigation_buttons = show;
                    }
                    // Without a marker, only a value that differs from the
                    // application default is known to be the user's choice.
                    settings.show_side_navigation_buttons_preference_configured = section
                        .get("show_side_navigation_buttons_preference_configured")
                        .map_or_else(
                            || {
                                settings.show_side_navigation_buttons
                                    != AppSettings::default().show_side_navigation_buttons
                            },
                            Self::parse_bool,
                        );
                    if let Some(value) = section.get("show_slideshow_navigation_buttons")
                        && let Ok(show) = value.parse::<bool>()
                    {
                        settings.show_slideshow_navigation_buttons = show;
                    }
                    // Without a marker, only a value that differs from the
                    // application default is known to be the user's choice.
                    settings.show_slideshow_navigation_buttons_preference_configured = section
                        .get("show_slideshow_navigation_buttons_preference_configured")
                        .map_or_else(
                            || {
                                settings.show_slideshow_navigation_buttons
                                    != AppSettings::default().show_slideshow_navigation_buttons
                            },
                            Self::parse_bool,
                        );
                    if let Some(value) = section.get("tall_image_ratio")
                        && let Ok(ratio) = value.parse::<f32>()
                        && (1.5..=10.0).contains(&ratio)
                    {
                        settings.tall_image_ratio = ratio;
                    }
                    if let Some(value) = section.get("long_scroll_fraction")
                        && let Ok(fraction) = value.parse::<f32>()
                        && (0.1..=1.0).contains(&fraction)
                    {
                        settings.long_scroll_fraction = fraction;
                    }
                    if let Some(value) = section.get("zoom_step_keyboard")
                        && let Ok(step_keyboard) = value.parse::<f32>()
                        && step_keyboard.is_finite()
                        && (1.05..=2.0).contains(&step_keyboard)
                    {
                        settings.zoom_step_keyboard = step_keyboard;
                    }
                    // Read window position
                    if let Some(value) = section.get("window_pos")
                        && let Some((x, y)) = Self::parse_f32_pair(value)
                        && x.is_finite()
                        && y.is_finite()
                    {
                        settings.window_pos = Some([x, y]);
                    }
                    // Read window size
                    if let Some(value) = section.get("window_size")
                        && let Some((width, height)) = Self::parse_f32_pair(value)
                        && width.is_finite()
                        && height.is_finite()
                        && width > 100.0
                        && height > 100.0
                    {
                        settings.window_size = Some([width, height]);
                    }
                    // Read whether the previous normal window session ended maximized.
                    if let Some(value) = section.get("window_maximized") {
                        settings.window_maximized = Self::parse_bool(value);
                    }
                    // Read cache radius
                    if let Some(value) = section.get("cache_radius")
                        && let Ok(radius) = value.parse::<usize>()
                        && radius > 0
                        && radius <= 100
                    {
                        settings.cache_radius = radius;
                    }
                    // Read cache delta_factor
                    if let Some(value) = section.get("cache_delta_factor")
                        && let Ok(factor) = value.parse::<f32>()
                        && factor.is_finite()
                        && (0.0..=10.0).contains(&factor)
                        && factor > 0.0
                    {
                        settings.cache_delta_factor = factor;
                    }
                    // Read max_cache_task
                    if let Some(value) = section.get("max_cache_task")
                        && let Ok(tasks) = value.parse::<u8>()
                        && tasks > 0
                        && tasks <= 10
                    {
                        settings.max_cache_task = tasks;
                    }
                    if let Some(value) = section.get("thumbnail_workers")
                        && let Ok(workers) = value.parse::<usize>()
                        && (1..=8).contains(&workers)
                    {
                        settings.thumbnail_workers = workers;
                    }
                    if let Some(value) = section.get("publish_generated_thumbnails") {
                        settings.publish_generated_thumbnails = SettingsManager::parse_bool(value);
                    }
                    if let Some(value) = section.get("file_icons_enabled") {
                        settings.file_icons_enabled = SettingsManager::parse_bool(value);
                    }
                    if let Some(value) = section.get("file_icons_prefer_system") {
                        settings.file_icons_prefer_system = SettingsManager::parse_bool(value);
                    }
                    if let Some(value) = section.get("file_icons_only_associated") {
                        settings.file_icons_only_associated = SettingsManager::parse_bool(value);
                    }
                    if let Some(value) = section.get("update_check_last_attempt_unix")
                        && let Ok(timestamp) = value.parse::<i64>()
                        && timestamp >= 0
                    {
                        settings.update_check_last_attempt_unix = timestamp;
                    }
                    if let Some(value) = section.get("update_available_release_json")
                        && value.len() <= 4096
                    {
                        settings.update_available_release_json = value.to_owned();
                    }
                    // Read texture_filter
                    if let Some(value) = section.get("texture_filter")
                        && matches!(value, "nearest" | "linear" | "mipmap")
                    {
                        settings.texture_filter = value.to_string();
                    }
                    // Read preferred graphics renderer. Missing or invalid values keep the Glow default.
                    if let Some(value) = section.get("graphics_renderer")
                        && matches!(value, "wgpu" | "glow")
                    {
                        settings.graphics_renderer = value.to_string();
                    }
                    // WGPU was the previous default. Migrate pre-v25 settings to
                    // Glow once so existing installations also receive the new
                    // default. Users can opt back into WGPU (Experimental) in Settings.
                    if loaded_schema_version < 25 && settings.graphics_renderer == "wgpu" {
                        settings.graphics_renderer = "glow".to_owned();
                    }
                    // Read preload_throttle_ms
                    if let Some(value) = section.get("preload_throttle_ms")
                        && let Ok(throttle) = value.parse::<u64>()
                        && throttle >= 10
                    {
                        settings.preload_throttle_ms = throttle;
                    }
                    // Read max_fps
                    if let Some(value) = section.get("max_fps")
                        && let Ok(fps) = value.parse::<f32>()
                        && fps.is_finite()
                        && (0.0..=120.0).contains(&fps)
                    {
                        settings.max_fps = fps;
                    }
                    // Read idle_fps_limit
                    if let Some(value) = section.get("idle_fps_limit")
                        && let Ok(fps) = value.parse::<f32>()
                        && fps.is_finite()
                        && (0.0..=120.0).contains(&fps)
                    {
                        settings.idle_fps_limit = fps;
                    }
                    // Read idle_timeout_ms
                    if let Some(value) = section.get("idle_timeout_ms")
                        && let Ok(timeout) = value.parse::<u64>()
                        && (100..=10000).contains(&timeout)
                    {
                        settings.idle_timeout_ms = timeout;
                    }
                    // Read unfocused_idle_timeout_ms
                    if let Some(value) = section.get("unfocused_idle_timeout_ms")
                        && let Ok(timeout) = value.parse::<u64>()
                        && (50..=5000).contains(&timeout)
                    {
                        settings.unfocused_idle_timeout_ms = timeout;
                    }
                    // Read unfocused_idle_fps_limit
                    if let Some(value) = section.get("unfocused_idle_fps_limit")
                        && let Ok(fps) = value.parse::<f32>()
                        && fps.is_finite()
                        && (0.0..=120.0).contains(&fps)
                    {
                        settings.unfocused_idle_fps_limit = fps;
                    }
                    // Slideshow playback state is intentionally transient and is never restored.
                    if let Some(value) = section.get("prevent_sleep_during_slideshow") {
                        settings.prevent_sleep_during_slideshow = Self::parse_bool(value);
                    }
                    if let Some(value) = section.get("slideshow_interval_ms")
                        && let Ok(interval) = value.parse::<u64>()
                        && (500..=60000).contains(&interval)
                    {
                        settings.slideshow_interval_ms = interval;
                    }
                    if let Some(value) = section.get("slideshow_loop") {
                        settings.slideshow_loop = Self::parse_bool(value);
                    }
                    if let Some(value) = section.get("slideshow_random") {
                        settings.slideshow_random = Self::parse_bool(value);
                    }
                    if let Some(value) = section.get("main_view_transition")
                        && valid_navigation_transition(value)
                    {
                        settings.main_view_transition = value.to_string();
                    }
                    if let Some(value) = section.get("slideshow_transition")
                        && valid_navigation_transition(value)
                    {
                        settings.slideshow_transition = value.to_string();
                    }
                    settings.main_view_transition_exclusions = section
                        .get("main_view_transition_exclusions")
                        .map(super::normalize_transition_exclusions)
                        .unwrap_or_default();
                    settings.slideshow_transition_exclusions = section
                        .get("slideshow_transition_exclusions")
                        .map(super::normalize_transition_exclusions)
                        .unwrap_or_default();
                    load_transition_parameters(section, "main_view_transition", &mut settings);
                    load_transition_parameters(section, "slideshow_transition", &mut settings);
                    if let Some(value) = section.get("slideshow_motion")
                        && matches!(
                            value,
                            "none"
                                | "smart"
                                | "pan-horizontal"
                                | "pan-vertical"
                                | "zoom-in"
                                | "zoom-out"
                                | "random"
                        )
                    {
                        settings.slideshow_motion = value.to_string();
                    }
                    if let Some(value) = section.get("slideshow_motion_strength")
                        && let Ok(strength) = value.parse::<f32>()
                    {
                        settings.slideshow_motion_strength = strength.clamp(5.0, 40.0);
                    }
                    if let Some(value) = section.get("win98_dialup_enabled") {
                        settings.win98_dialup_enabled = Self::parse_bool(value);
                    }
                    let dialup_override_marker_present =
                        section.get("win98_dialup_preference_configured").is_some();
                    if let Some(value) = section.get("win98_dialup_preference_configured") {
                        settings.win98_dialup_preference_configured = Self::parse_bool(value);
                    }
                    // Earlier releases defaulted Dial-up to off and persisted that default.
                    // Migrate only files that predate the marker. The migrated value is a
                    // fallback, not an explicit user override; a current file with marker=false
                    // remains theme-controlled.
                    if !dialup_override_marker_present {
                        settings.win98_dialup_enabled = true;
                        settings.win98_dialup_preference_configured = false;
                    }
                    if let Some(value) = section.get("win98_dialup_connection_kbps")
                        && let Ok(speed) = value.parse::<u32>()
                        && (1..=56).contains(&speed)
                    {
                        settings.win98_dialup_connection_kbps = speed;
                    }
                    // Migrate the former shared Dial-up speed into both of the
                    // new independent transition profiles when no new speed exists.
                    if section.get("main_view_transition_dialup_kbps").is_none() {
                        settings.main_view_transition_dialup_kbps =
                            settings.win98_dialup_connection_kbps;
                    }
                    if section.get("slideshow_transition_dialup_kbps").is_none() {
                        settings.slideshow_transition_dialup_kbps =
                            settings.win98_dialup_connection_kbps;
                    }
                    // Read startup settings
                    if let Some(value) = section.get("start_fullscreen") {
                        settings.start_fullscreen = Self::parse_bool(value);
                    }
                    if let Some(value) = section.get("start_centered") {
                        settings.start_centered = Self::parse_bool(value);
                    }
                    // Read virtual_texture_threshold
                    if let Some(value) = section.get("virtual_texture_threshold")
                        && let Ok(v) = value.parse::<u32>()
                        && (1024..=16384).contains(&v)
                    {
                        settings.virtual_texture_threshold = v;
                    }
                    // Read tile_size
                    if let Some(value) = section.get("tile_size")
                        && let Ok(v) = value.parse::<u32>()
                        && [128, 256, 512].contains(&v)
                    {
                        settings.tile_size = v;
                    }
                    // Titlebar visibility
                    if let Some(value) = section.get("show_titlebar") {
                        settings.show_titlebar = Self::parse_bool(value);
                    }
                    if let Some(value) = section.get("window_frame_mode")
                        && matches!(value, "default" | "os_managed" | "application_managed")
                    {
                        settings.window_frame_mode = value.to_owned();
                    }
                    if let Some(value) = section.get("custom_titlebar_navigation") {
                        settings.custom_titlebar_navigation = Self::parse_bool(value);
                    }
                    if let Some(value) = section.get("workspace_tabs_in_titlebar") {
                        settings.workspace_tabs_in_titlebar = Self::parse_bool(value);
                    }
                    if let Some(value) =
                        section.get("workspace_tabs_in_titlebar_preference_configured")
                    {
                        settings.workspace_tabs_in_titlebar_preference_configured =
                            Self::parse_bool(value);
                    } else if loaded_schema_version < THEME_PREFERENCE_OVERRIDE_MARKERS_SCHEMA
                        && section.get("workspace_tabs_in_titlebar").is_some()
                    {
                        settings.workspace_tabs_in_titlebar_preference_configured = true;
                    }
                    if let Some(value) =
                        section.get("custom_titlebar_navigation_preference_configured")
                    {
                        settings.custom_titlebar_navigation_preference_configured =
                            Self::parse_bool(value);
                    } else if section.get("custom_titlebar_navigation").is_some() {
                        // Older releases stored this value before an explicit override marker
                        // existed. Preserve it as the user's existing choice rather than
                        // silently replacing it with a new theme default during upgrade.
                        settings.custom_titlebar_navigation_preference_configured = true;
                    }
                    if let Some(value) = section.get("title_bar_color_mode")
                        && matches!(value, "system" | "main_view" | "main_color")
                    {
                        settings.title_bar_color_mode = value.to_string();
                    }
                    if let Some(value) = section.get("title_bar_color_mode_preference_configured") {
                        settings.title_bar_color_mode_preference_configured =
                            Self::parse_bool(value);
                    } else if loaded_schema_version < THEME_PREFERENCE_OVERRIDE_MARKERS_SCHEMA
                        && section.get("title_bar_color_mode").is_some()
                    {
                        settings.title_bar_color_mode_preference_configured = true;
                    }
                    if let Some(value) = section.get("custom_window_frame_thickness")
                        && let Ok(thickness) = value.parse::<f32>()
                        && thickness.is_finite()
                    {
                        settings.custom_window_frame_thickness = thickness.clamp(2.0, 8.0);
                    }
                    if let Some(value) = section.get("center_custom_window_title") {
                        settings.center_custom_window_title = Self::parse_bool(value);
                    }
                    if let Some(value) =
                        section.get("center_custom_window_title_preference_configured")
                    {
                        settings.center_custom_window_title_preference_configured =
                            Self::parse_bool(value);
                    } else if loaded_schema_version < THEME_PREFERENCE_OVERRIDE_MARKERS_SCHEMA
                        && section.get("center_custom_window_title").is_some()
                    {
                        settings.center_custom_window_title_preference_configured = true;
                    }
                    if let Some(value) = section.get("rename_file_from_titlebar") {
                        settings.rename_file_from_titlebar = Self::parse_bool(value);
                    }
                    if let Some(value) = section.get("native_window_rounding") {
                        settings.native_window_rounding = Self::parse_bool(value);
                    }
                    if let Some(value) = section.get("native_window_rounding_preference_configured")
                    {
                        settings.native_window_rounding_preference_configured =
                            Self::parse_bool(value);
                    } else if loaded_schema_version < THEME_PREFERENCE_OVERRIDE_MARKERS_SCHEMA
                        && section.get("native_window_rounding").is_some()
                    {
                        settings.native_window_rounding_preference_configured = true;
                    }
                    if let Some(value) = section.get("show_file_sidebar") {
                        settings.show_file_sidebar = Self::parse_bool(value);
                    }
                    if let Some(value) = section.get("file_sidebar_width")
                        && let Ok(width) = value.parse::<f32>()
                        && width.is_finite()
                        && (90.0..=520.0).contains(&width)
                    {
                        settings.file_sidebar_width = width;
                    }
                    if let Some(value) = section.get("settings_sidebar_width")
                        && let Ok(width) = value.parse::<f32>()
                        && width.is_finite()
                        && (260.0..=640.0).contains(&width)
                    {
                        settings.settings_sidebar_width = width;
                    }
                    if let Some(value) = section.get("browse_repeat") {
                        settings.browse_repeat = Self::parse_bool(value);
                    }
                    if let Some(value) = section.get("map_theme")
                        && let Ok(theme) = value.parse()
                    {
                        settings.map_theme = theme;
                    }
                    if let Some(value) = section.get("list_end_sound") {
                        settings.list_end_sound = Self::parse_bool(value);
                    }
                    if let Some(value) = section.get("compact_mode") {
                        settings.compact_mode = Self::parse_bool(value);
                    }
                    for (key, target) in [
                        ("browse_entry_size", &mut settings.browse_entry_size),
                        ("queue_entry_size", &mut settings.queue_entry_size),
                        ("favorites_entry_size", &mut settings.favorites_entry_size),
                    ] {
                        if let Some(value) = section.get(key)
                            && let Ok(size) = value.parse::<f32>()
                            && size.is_finite()
                            && (64.0..=240.0).contains(&size)
                        {
                            *target = size;
                        }
                    }
                    if let Some(value) = section.get("single_instance_enabled") {
                        settings.single_instance_enabled = Self::parse_bool(value);
                    }
                    if let Some(value) = section.get("drag_drop_folders_recursive") {
                        settings.drag_drop_folders_recursive = Self::parse_bool(value);
                    }
                    if let Some(value) = section.get("session_restore_preference")
                        && matches!(value, "automatic" | "ask" | "never")
                    {
                        settings.session_restore_preference = value.to_string();
                    }
                    if let Some(value) = section.get("masonry_thumbnail_size")
                        && let Ok(size) = value.parse::<f32>()
                        && size.is_finite()
                        && (76.0..=512.0).contains(&size)
                    {
                        settings.masonry_thumbnail_size = size;
                    }
                    if let Some(value) = section.get("masonry_show_folder_headers") {
                        settings.masonry_show_folder_headers = Self::parse_bool(value);
                    }
                    if let Some(value) = section.get("masonry_grid_layout") {
                        settings.masonry_grid_layout = Self::parse_bool(value);
                    }
                    if let Some(value) = section.get("new_tab_recent_rows") {
                        if let Ok(rows) = value.parse::<usize>() {
                            settings.new_tab_recent_rows = rows.clamp(0, 2);
                        }
                    } else {
                        // Migrate the previous toggle + item-count controls. The
                        // New Tab grid now supports exactly six entries per row.
                        let was_enabled = section
                            .get("new_tab_show_recent")
                            .map(Self::parse_bool)
                            .unwrap_or(true);
                        if !was_enabled {
                            settings.new_tab_recent_rows = 0;
                        } else {
                            let old_count = section
                                .get("new_tab_recent_count")
                                .and_then(|value| value.parse::<usize>().ok())
                                .unwrap_or(50)
                                .clamp(1, 50);
                            settings.new_tab_recent_rows = old_count.saturating_add(5) / 6;
                            settings.new_tab_recent_rows = settings.new_tab_recent_rows.clamp(1, 2);
                        }
                    }
                    if let Some(value) = section.get("view_padding_mode")
                        && matches!(value, "look" | "fine_tune" | "custom")
                    {
                        settings.view_padding_mode = value.to_string();
                    }
                    let mut loaded_jpeg_viewer_padding = false;
                    let mut legacy_native_padding = None;
                    for (key, value) in section.iter() {
                        let Some(theme_id) = key.strip_prefix("view_padding_fine_tune_") else {
                            continue;
                        };
                        if theme_id.is_empty()
                            || theme_id.len() > 64
                            || !theme_id.bytes().enumerate().all(|(index, byte)| {
                                byte.is_ascii_lowercase()
                                    || byte.is_ascii_digit()
                                    || (index > 0 && matches!(byte, b'.' | b'_' | b'-'))
                            })
                        {
                            continue;
                        }
                        let Some(values) = Self::parse_f32_quad(value) else {
                            continue;
                        };
                        if !values
                            .iter()
                            .all(|v| v.is_finite() && (-300.0..=300.0).contains(v))
                        {
                            continue;
                        }
                        match theme_id {
                            "native" => legacy_native_padding = Some(values),
                            "jpeg-viewer" => {
                                loaded_jpeg_viewer_padding = true;
                                settings
                                    .view_padding_fine_tune
                                    .insert(theme_id.to_owned(), values);
                            }
                            _ => {
                                settings
                                    .view_padding_fine_tune
                                    .insert(theme_id.to_owned(), values);
                            }
                        }
                    }
                    if !loaded_jpeg_viewer_padding && let Some(values) = legacy_native_padding {
                        settings
                            .view_padding_fine_tune
                            .insert("jpeg-viewer".to_owned(), values);
                    }
                    if let Some(value) = section.get("view_padding_custom")
                        && let Some(values) = Self::parse_f32_quad(value)
                        && values
                            .iter()
                            .all(|v| v.is_finite() && (0.0..=400.0).contains(v))
                    {
                        settings.view_padding_custom = values;
                    }
                    if let Some(value) = section.get("image_fit_mode")
                        && matches!(value, "all" | "big_only")
                    {
                        settings.image_fit_mode = value.to_string();
                    }
                    if let Some(value) = section.get("fit_window_to_image") {
                        settings.fit_window_to_image = Self::parse_bool(value);
                    }
                    if let Some(value) = section.get("fit_window_limit")
                        && matches!(value, "monitor" | "custom")
                    {
                        settings.fit_window_limit = value.to_string();
                    }
                    if let Some(value) = section.get("window_default_monitor")
                        && !value.trim().is_empty()
                        && value.len() <= 256
                    {
                        settings.window_default_monitor = value.to_string();
                    }
                    if let Some(value) = section.get("fit_window_monitor_offset")
                        && let Ok(parsed) = value.parse::<f32>()
                        && parsed.is_finite()
                        && (0.0..=4096.0).contains(&parsed)
                    {
                        settings.fit_window_monitor_offset = parsed;
                    }
                    for (key, target, min, max) in [
                        (
                            "fit_window_min_width",
                            &mut settings.fit_window_min_width,
                            512.0,
                            8192.0,
                        ),
                        (
                            "fit_window_max_width",
                            &mut settings.fit_window_max_width,
                            512.0,
                            16384.0,
                        ),
                        (
                            "fit_window_min_height",
                            &mut settings.fit_window_min_height,
                            512.0,
                            8192.0,
                        ),
                        (
                            "fit_window_max_height",
                            &mut settings.fit_window_max_height,
                            512.0,
                            16384.0,
                        ),
                    ] {
                        if let Some(value) = section.get(key)
                            && let Ok(parsed) = value.parse::<f32>()
                            && parsed.is_finite()
                            && (min..=max).contains(&parsed)
                        {
                            *target = parsed;
                        }
                    }
                    if settings.fit_window_min_width > settings.fit_window_max_width {
                        settings.fit_window_min_width = settings.fit_window_max_width;
                    }
                    if settings.fit_window_min_height > settings.fit_window_max_height {
                        settings.fit_window_min_height = settings.fit_window_max_height;
                    }
                    if let Some(value) = section.get("fit_window_preserve_aspect") {
                        settings.fit_window_preserve_aspect = Self::parse_bool(value);
                    }
                    if let Some(value) = section.get("fit_window_center") {
                        settings.fit_window_center = Self::parse_bool(value);
                    }
                    if let Some(value) = section.get("ui_scale")
                        && let Ok(v) = value.parse::<f32>()
                        && v.is_finite()
                        && (0.75..=1.50).contains(&v)
                    {
                        settings.ui_scale = v;
                    }
                    if let Some(value) = section.get("ui_text_scale")
                        && let Ok(v) = value.parse::<f32>()
                        && v.is_finite()
                        && (0.80..=1.40).contains(&v)
                    {
                        settings.ui_text_scale = v;
                    }
                    if let Some(value) = section.get("ui_accent_color")
                        && ([
                            "auto",
                            "desktop",
                            "teal",
                            "blue",
                            "purple",
                            "orange",
                            "rose",
                            "green",
                            "yellow",
                            "red",
                            "win98blue",
                        ]
                        .contains(&value)
                            || (value.starts_with("custom:#")
                                && value.len() == 14
                                && value[8..].chars().all(|c| c.is_ascii_hexdigit())))
                    {
                        settings.ui_accent_color = value.to_string();
                    }
                    if let Some(value) = section.get("favorite_icon_style") {
                        // The former combined heart + star option is retired; keep
                        // older settings files usable by falling back to the star.
                        settings.favorite_icon_style = if value == "heart" {
                            "heart".to_string()
                        } else {
                            "star".to_string()
                        };
                    }
                    for (key, target) in [
                        (
                            "theme_corner_radius_subtle_override",
                            &mut settings.theme_corner_radius_subtle_override,
                        ),
                        (
                            "theme_corner_radius_rounded_override",
                            &mut settings.theme_corner_radius_rounded_override,
                        ),
                    ] {
                        if let Some(value) = section.get(key) {
                            *target = if value.eq_ignore_ascii_case("theme")
                                || value.eq_ignore_ascii_case("auto")
                            {
                                None
                            } else {
                                value.parse::<u8>().ok().filter(|radius| *radius <= 64)
                            };
                        }
                    }
                    if let Some(value) = section.get("main_view_background")
                        && (value == "dark"
                            || value == "light"
                            || value == "theme"
                            || (value.starts_with("custom:#")
                                && value.len() == 14
                                && value[8..].chars().all(|c| c.is_ascii_hexdigit())))
                    {
                        settings.main_view_background = value.to_string();
                    }
                    if let Some(value) = section.get("main_view_background_opacity")
                        && let Ok(v) = value.parse::<f32>()
                        && v.is_finite()
                    {
                        settings.main_view_background_opacity = v.clamp(0.15, 1.0);
                    }
                    if let Some(value) =
                        section.get("main_view_background_opacity_preference_configured")
                    {
                        settings.main_view_background_opacity_preference_configured =
                            Self::parse_bool(value);
                    } else if loaded_schema_version < THEME_PREFERENCE_OVERRIDE_MARKERS_SCHEMA
                        && section.get("main_view_background_opacity").is_some()
                    {
                        settings.main_view_background_opacity_preference_configured = true;
                    }
                    if let Some(value) = section.get("switch_style_preference")
                        && ["auto", "standard", "square", "japanese", "checkbox"].contains(&value)
                    {
                        settings.switch_style_preference = value.to_string();
                    }
                    if let Some(value) = section.get("show_alpha_checkerboard") {
                        settings.show_alpha_checkerboard = Self::parse_bool(value);
                    }
                    if let Some(value) = section.get("alpha_checkerboard_size")
                        && let Ok(v) = value.parse::<f32>()
                        && v.is_finite()
                    {
                        settings.alpha_checkerboard_size = v.clamp(8.0, 64.0);
                    }
                    if let Some(value) = section.get("alpha_checkerboard_brightness")
                        && let Ok(v) = value.parse::<f32>()
                        && v.is_finite()
                    {
                        settings.alpha_checkerboard_brightness = v.clamp(0.25, 1.5);
                    }
                    // Tricks decorative effects.
                    if let Some(value) = section.get("tricks_snow_enabled") {
                        settings.tricks_snow_enabled = Self::parse_bool(value);
                    }
                    if let Some(value) = section.get("tricks_snow_particle") {
                        let value = value.trim();
                        if value.chars().count() <= 8 {
                            settings.tricks_snow_particle = value.to_string();
                        }
                    }
                    if let Some(value) = section.get("tricks_snow_color")
                        && value.len() == 7
                        && value.starts_with('#')
                        && value[1..].chars().all(|c| c.is_ascii_hexdigit())
                    {
                        settings.tricks_snow_color = value.to_ascii_uppercase();
                    }
                    if let Some(value) = section.get("tricks_snow_speed")
                        && let Ok(v) = value.parse::<f32>()
                        && v.is_finite()
                    {
                        settings.tricks_snow_speed = v.clamp(0.1, 5.0);
                    }
                    if let Some(value) = section.get("tricks_snow_density")
                        && let Ok(v) = value.parse::<f32>()
                        && v.is_finite()
                    {
                        settings.tricks_snow_density = v.clamp(0.25, 2.5);
                    }
                    if let Some(value) = section.get("tricks_snow_above_image") {
                        settings.tricks_snow_above_image = Self::parse_bool(value);
                    }
                    if let Some(value) = section.get("tricks_watermark_enabled") {
                        settings.tricks_watermark_enabled = Self::parse_bool(value);
                    }
                    if let Some(value) = section.get("tricks_watermark_text") {
                        settings.tricks_watermark_text = value.to_string();
                    }
                    if let Some(value) = section.get("tricks_watermark_text_color")
                        && value.len() == 7
                        && value.starts_with('#')
                        && value[1..].chars().all(|c| c.is_ascii_hexdigit())
                    {
                        settings.tricks_watermark_text_color = value.to_ascii_uppercase();
                    }
                    if let Some(value) = section.get("tricks_watermark_image_path") {
                        settings.tricks_watermark_image_path = value.to_string();
                    }
                    if let Some(value) = section.get("tricks_watermark_mode")
                        && matches!(value, "anchored" | "bounce")
                    {
                        settings.tricks_watermark_mode = value.to_string();
                    }
                    for (key, target, min, max) in [
                        (
                            "tricks_watermark_x",
                            &mut settings.tricks_watermark_x,
                            0.0,
                            100.0,
                        ),
                        (
                            "tricks_watermark_y",
                            &mut settings.tricks_watermark_y,
                            0.0,
                            100.0,
                        ),
                        (
                            "tricks_watermark_speed",
                            &mut settings.tricks_watermark_speed,
                            0.1,
                            5.0,
                        ),
                        (
                            "tricks_watermark_opacity",
                            &mut settings.tricks_watermark_opacity,
                            0.05,
                            1.0,
                        ),
                        (
                            "tricks_watermark_size",
                            &mut settings.tricks_watermark_size,
                            32.0,
                            512.0,
                        ),
                        (
                            "tricks_backdrop_blur",
                            &mut settings.tricks_backdrop_blur,
                            8.0,
                            64.0,
                        ),
                        (
                            "tricks_backdrop_tint",
                            &mut settings.tricks_backdrop_tint,
                            0.0,
                            0.85,
                        ),
                        (
                            "tricks_backdrop_opacity",
                            &mut settings.tricks_backdrop_opacity,
                            0.0,
                            1.0,
                        ),
                    ] {
                        if let Some(value) = section.get(key)
                            && let Ok(v) = value.parse::<f32>()
                            && v.is_finite()
                        {
                            *target = v.clamp(min, max);
                        }
                    }
                    if let Some(value) = section.get("tricks_backdrop_enabled") {
                        settings.tricks_backdrop_enabled = Self::parse_bool(value);
                    }
                    // theme
                    if let Some(value) = section.get("theme_preference")
                        && (value == "system" || value == "light" || value == "dark")
                    {
                        settings.theme_preference = value.to_string();
                    }
                    // External theme IDs are stable schema IDs, never display names or paths.
                    // "auto" resolves to the current desktop's default bundled theme.
                    let valid_theme_id = |value: &str| {
                        value == "auto"
                            || (!value.is_empty()
                                && value.len() <= 64
                                && value.bytes().all(|byte| {
                                    byte.is_ascii_lowercase()
                                        || byte.is_ascii_digit()
                                        || byte == b'-'
                                        || byte == b'_'
                                }))
                    };
                    if let Some(value) = section.get("keep_viewer_look") {
                        settings.keep_viewer_look = Self::parse_bool(value);
                    }
                    if let Some(value) = section.get("external_theme_id")
                        && valid_theme_id(value)
                    {
                        settings.external_theme_id = value.to_string();
                    }
                    if let Some(value) = section.get("external_theme_light_id")
                        && valid_theme_id(value)
                    {
                        settings.external_theme_light_id = value.to_string();
                    }
                    if let Some(value) = section.get("external_theme_dark_id")
                        && valid_theme_id(value)
                    {
                        settings.external_theme_dark_id = value.to_string();
                    }
                    if let Some(value) = section.get("external_theme_use_separate_modes") {
                        settings.external_theme_use_separate_modes = Self::parse_bool(value);
                    }
                    if let Some(value) = section.get("auto_reload_external_themes") {
                        settings.auto_reload_external_themes = Self::parse_bool(value);
                    }
                    // Legacy look preference. Invalid or absent values safely fall back to automatic detection.
                    if let Some(value) = section.get("look_preference")
                        && ["auto", "native", "cosmic", "gnome", "win98"].contains(&value)
                    {
                        settings.look_preference = value.to_string();
                    }
                    // Desktop menu bar can follow the active theme or be explicitly enabled/disabled.
                    if let Some(value) = section.get("desktop_menu_bar_preference")
                        && ["auto", "on", "off"].contains(&value)
                    {
                        settings.desktop_menu_bar_preference = value.to_string();
                    }
                    // Read the newer three-state preference first. In older INI files,
                    // `true` was the default and maps to Automatic; an explicit `false`
                    // remains Off so a user's prior opt-out is preserved.
                    if let Some(value) = section.get("navigation_ui_auto_hide_preference") {
                        if ["auto", "on", "off"].contains(&value) {
                            settings.navigation_ui_auto_hide_preference = value.to_string();
                        }
                    } else if let Some(value) = section.get("navigation_ui_auto_hide") {
                        settings.navigation_ui_auto_hide_preference = if Self::parse_bool(value) {
                            "auto".to_string()
                        } else {
                            "off".to_string()
                        };
                    }
                    if let Some(value) = section.get("navigation_ui_auto_hide_ms")
                        && let Ok(ms) = value.parse::<u64>()
                        && (500..=5000).contains(&ms)
                    {
                        settings.navigation_ui_auto_hide_ms = ms;
                    }
                    if let Some(value) = section.get("navigation_ui_show_metadata") {
                        settings.navigation_ui_show_metadata = Self::parse_bool(value);
                    }
                    if let Some(value) =
                        section.get("navigation_ui_show_metadata_preference_configured")
                    {
                        settings.navigation_ui_show_metadata_preference_configured =
                            Self::parse_bool(value);
                    } else if loaded_schema_version < THEME_PREFERENCE_OVERRIDE_MARKERS_SCHEMA
                        && section.get("navigation_ui_show_metadata").is_some()
                    {
                        settings.navigation_ui_show_metadata_preference_configured = true;
                    }
                    if let Some(value) = section.get("navigation_ui_show_image_counter") {
                        settings.navigation_ui_show_image_counter = Self::parse_bool(value);
                    }
                    if let Some(value) =
                        section.get("navigation_ui_show_image_counter_preference_configured")
                    {
                        settings.navigation_ui_show_image_counter_preference_configured =
                            Self::parse_bool(value);
                    } else if loaded_schema_version < THEME_PREFERENCE_OVERRIDE_MARKERS_SCHEMA
                        && section.get("navigation_ui_show_image_counter").is_some()
                    {
                        settings.navigation_ui_show_image_counter_preference_configured = true;
                    }
                    if let Some(value) = section.get("os_background_blur") {
                        settings.os_background_blur = Self::parse_bool(value);
                    }
                    if let Some(value) = section.get("os_background_blur_preference_configured") {
                        settings.os_background_blur_preference_configured = Self::parse_bool(value);
                    } else if section.get("os_background_blur").is_some() {
                        // Older releases persisted this value without an override marker.
                        // Preserve the saved value as authoritative rather than allowing a
                        // newly introduced theme default to silently change an existing setup.
                        settings.os_background_blur_preference_configured = true;
                    }
                    if let Some(value) = section.get("disable_os_background_blur_in_fullscreen") {
                        settings.disable_os_background_blur_in_fullscreen = Self::parse_bool(value);
                    }
                    if let Some(value) = section.get("disable_os_background_blur_when_tiled") {
                        settings.disable_os_background_blur_when_tiled = Self::parse_bool(value);
                    }
                    // Main toolbar/navigation placement is independently selectable.
                    if let Some(value) = section.get("main_ui_placement_preference")
                        && [
                            "auto",
                            "native",
                            "floating_bottom",
                            "floating_top",
                            "full_width_top",
                            "cosmic",
                            "gnome",
                            "win98",
                        ]
                        .contains(&value)
                    {
                        settings.main_ui_placement_preference = value.to_string();
                    }
                }

                // Before schema 4, geometry was saved directly from egui's viewport
                // rectangles. Those coordinates are in UI points and include ui_scale,
                // while ViewportBuilder consumes native logical points. Convert existing
                // values once using the persisted scale to keep the user's current window
                // approximately where/what it was before the migration.
                if loaded_schema_version < WINDOW_GEOMETRY_NORMALIZED_SCHEMA {
                    let scale = settings.ui_scale.clamp(0.75, 1.50);
                    if (scale - 1.0).abs() > f32::EPSILON {
                        if let Some([x, y]) = settings.window_pos {
                            settings.window_pos = Some([x * scale, y * scale]);
                        }
                        if let Some([width, height]) = settings.window_size {
                            settings.window_size = Some([width * scale, height * scale]);
                        }
                    }
                }

                // Schema 13 changes the default from the system-primary monitor to
                // the display currently containing most of the window. Existing
                // schema-12 installs stored "primary" even when it was only the old
                // default, so migrate that value once. Later explicit user choices
                // of the primary display are preserved.
                if loaded_schema_version < CURRENT_WINDOW_MONITOR_DEFAULT_SCHEMA
                    && settings.window_default_monitor == "primary"
                {
                    settings.window_default_monitor = "current".to_owned();
                }

                // Stage 6 used the same `*_preference_configured` markers for both
                // explicit user overrides and values automatically derived from the
                // active Look profile at startup. Those profile-derived values were
                // therefore persisted as if the user had chosen them. Release only
                // values that exactly match the old built-in defaults; values that
                // differ are retained as explicit choices. The current schema keeps
                // these sources distinct and does not repeat this migration.
                if loaded_schema_version == PROFILE_DERIVED_OVERRIDE_MARKERS_SCHEMA {
                    let old_profile =
                        crate::ui_theme::resolve_look_profile(&settings.look_preference);
                    let legacy_titlebar_default =
                        !matches!(old_profile, "win98" | "cosmic" | "gnome");
                    if settings.custom_titlebar_navigation_preference_configured
                        && settings.custom_titlebar_navigation == legacy_titlebar_default
                    {
                        settings.custom_titlebar_navigation_preference_configured = false;
                    }
                    if settings.win98_dialup_preference_configured && settings.win98_dialup_enabled
                    {
                        settings.win98_dialup_preference_configured = false;
                    }
                }

                // Schema 26 replaces the separate legacy Look profile and
                // split Light/Dark selectors with one shared theme selection.
                // Preserve an explicitly chosen legacy profile by translating
                // it into the equivalent bundled theme when no shared theme had
                // already been selected. Then collapse old per-mode selections
                // to that shared value and leave the legacy field at Automatic.
                if loaded_schema_version < SHARED_THEME_SELECTION_SCHEMA {
                    if settings.external_theme_id == "auto" && settings.look_preference != "auto" {
                        settings.external_theme_id = match settings.look_preference.as_str() {
                            "cosmic" => "cosmic",
                            "gnome" => "gnome",
                            "win98" => "win98",
                            _ => "jpeg-viewer",
                        }
                        .to_owned();
                    }
                    settings.external_theme_use_separate_modes = false;
                    settings.external_theme_light_id = settings.external_theme_id.clone();
                    settings.external_theme_dark_id = settings.external_theme_id.clone();
                    settings.look_preference = "auto".to_owned();
                }

                (settings, loaded_schema_version)
            }
            Err(e) => {
                eprintln!("Error loading settings from {:?}: {}", path, e);
                *error_out = Some(format!("Could not read {}: {}", path.display(), e));
                // Preserve the unreadable file for diagnosis before starting with
                // defaults. The constructor will then create a fresh settings file.
                if path.exists() {
                    let stamp = SystemTime::now()
                        .duration_since(UNIX_EPOCH)
                        .map(|d| d.as_nanos())
                        .unwrap_or(0);
                    let backup = path.with_file_name(format!(
                        "{}.corrupt-{}",
                        path.file_name()
                            .and_then(|n| n.to_str())
                            .unwrap_or("settings.ini"),
                        stamp
                    ));
                    if let Err(rename_error) = fs::rename(path, &backup) {
                        eprintln!(
                            "Could not preserve malformed settings file at {:?}: {}",
                            path, rename_error
                        );
                    } else {
                        eprintln!("Preserved malformed settings file at {:?}", backup);
                    }
                }
                (AppSettings::default(), 0)
            }
        };

        #[cfg(debug_assertions)]
        settings_parse_timer.finish(
            "Existing settings file parsed or recovered; schema version returned with settings",
        );

        result
    }

    /// Parse a string to boolean (supports various formats)
    pub(super) fn parse_bool(value: &str) -> bool {
        let lower = value.to_lowercase();
        matches!(lower.as_str(), "true" | "1" | "yes" | "on")
    }

    fn parse_f32_quad(value: &str) -> Option<[f32; 4]> {
        let mut parts = value.split(',').map(str::trim).map(str::parse::<f32>);
        let values = [
            parts.next()?.ok()?,
            parts.next()?.ok()?,
            parts.next()?.ok()?,
            parts.next()?.ok()?,
        ];
        if parts.next().is_some() {
            return None;
        }
        Some(values)
    }

    fn parse_f32_pair(value: &str) -> Option<(f32, f32)> {
        let (a, b) = value.split_once(',')?;

        Some((a.trim().parse().ok()?, b.trim().parse().ok()?))
    }
}
