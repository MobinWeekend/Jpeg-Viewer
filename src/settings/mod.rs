use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};

const SETTINGS_SCHEMA_VERSION: u32 = 28;
// These preference markers were introduced in schema 20. Keep their one-time
// migration boundary stable when later settings schemas are added.
const THEME_PREFERENCE_OVERRIDE_MARKERS_SCHEMA: u32 = 20;
const PROFILE_DERIVED_OVERRIDE_MARKERS_SCHEMA: u32 = 15;
const SHARED_THEME_SELECTION_SCHEMA: u32 = 26;
const CURRENT_WINDOW_MONITOR_DEFAULT_SCHEMA: u32 = 14;
const WINDOW_GEOMETRY_NORMALIZED_SCHEMA: u32 = 4;

/// Effects available to the Random navigation-transition profile, in selection order.
pub(crate) const RANDOM_TRANSITION_EFFECTS: [&str; 8] = [
    "fade",
    "slide",
    "dial-up",
    "cyberpunk-glitch",
    "dissolve-blocks",
    "dither-gradient",
    "book-page-flip",
    "glass-shatter",
];

/// Keep persisted exclusion lists limited to known effect IDs and remove duplicates.
pub(crate) fn normalize_transition_exclusions(value: &str) -> String {
    let mut excluded = Vec::new();
    for candidate in value.split(',').map(str::trim) {
        if RANDOM_TRANSITION_EFFECTS.contains(&candidate) && !excluded.contains(&candidate) {
            excluded.push(candidate);
        }
    }
    excluded.join(",")
}

mod load;
pub mod backup;
pub mod instances;
pub mod location;
mod save;

#[cfg(test)]
mod tests;

/// Application settings stored in INI format
#[derive(Debug, Clone, PartialEq)]
pub struct AppSettings {
    pub b_ctrl_invert: bool,
    /// Enable Alt + left-drag anywhere in the app to move the window.
    pub window_move_mouse_shortcut_enabled: bool,
    /// Enable Shift + left-drag anywhere in the app to resize the nearest corner.
    pub window_resize_mouse_shortcut_enabled: bool,
    /// Multiplicative zoom factor applied by keyboard and wheel zoom commands.
    pub zoom_step_mouse_right_button: f32,
    pub zoom_step_mouse_wheel: f32,
    pub zoom_step_keyboard: f32,
    /// Long side / short side from which an image is treated as tall (or wide).
    pub tall_image_ratio: f32,
    /// Part of the view one wheel notch scrolls a tall or wide image.
    pub long_scroll_fraction: f32,
    /// Themes change only the look; layout stays that of the JPEG Viewer theme.
    pub keep_viewer_look: bool,
    /// Previous/next buttons at the left and right of the view.
    pub show_side_navigation_buttons: bool,
    pub show_side_navigation_buttons_preference_configured: bool,
    /// Whether Previous/Next controls appear beside the slideshow control.
    pub show_slideshow_navigation_buttons: bool,
    pub show_slideshow_navigation_buttons_preference_configured: bool,
    pub window_pos: Option<[f32; 2]>,
    pub window_size: Option<[f32; 2]>,
    /// Preferred display identifier, "primary" for the primary display, or "current"
    /// to select whichever monitor contains the largest part of the current window.
    pub window_default_monitor: String,
    /// Restore the window maximized when it was maximized on the last normal exit.
    pub window_maximized: bool,
    pub cache_radius: usize,
    pub cache_delta_factor: f32,
    pub max_cache_task: u8,
    /// Thumbnail worker multiplier (1-8): 3x dimensions, 2x native OS/DE, and 1x Jpeg-Viewer decoder workers.
    pub thumbnail_workers: usize,
    /// Publish Jpeg-Viewer-generated thumbnails into the shared Linux XDG cache.
    /// Existing shared-cache thumbnails are still read when publishing is disabled.
    pub publish_generated_thumbnails: bool,
    /// Show JPEG Viewer's per-format file icons in the system file manager.
    pub file_icons_enabled: bool,
    /// Keep the OS or icon theme's own icon for a format when it has one.
    pub file_icons_prefer_system: bool,
    /// Only use JPEG Viewer icons for formats it is the default application for.
    pub file_icons_only_associated: bool,
    /// Unix timestamp of the most recent automatic or manual update-check attempt.
    pub update_check_last_attempt_unix: i64,
    /// Small validated release reference, retained until a later check confirms the app is current.
    pub update_available_release_json: String,
    pub texture_filter: String, // "nearest", "linear", "mipmap"
    /// Preferred native graphics renderer: "glow" (default) or experimental "wgpu".
    pub graphics_renderer: String,
    pub preload_throttle_ms: u64, // Delay between preload batches
    // Frame limiter settings
    pub max_fps: f32,                   // Maximum FPS (0 = unlimited)
    pub idle_fps_limit: f32,            // FPS limit when idle (0 = unlimited)
    pub idle_timeout_ms: u64,           // Time of inactivity before entering idle mode
    pub unfocused_idle_timeout_ms: u64, // Timeout when window is unfocused
    pub unfocused_idle_fps_limit: f32,  // FPS limit when window is unfocused and idle
    // Slideshow settings
    /// Whether slideshow playback should inhibit system sleep.
    pub prevent_sleep_during_slideshow: bool,
    pub slideshow_interval_ms: u64,
    pub slideshow_loop: bool,
    pub slideshow_random: bool,
    /// Transition used when navigating manually in the main image viewer.
    pub main_view_transition: String,
    /// Comma-separated effect IDs excluded from the main-view Random pool.
    pub main_view_transition_exclusions: String,
    /// Transition used by automatic slideshow advancement.
    pub slideshow_transition: String,
    /// Comma-separated effect IDs excluded from the slideshow Random pool.
    pub slideshow_transition_exclusions: String,
    /// Shared per-mode transition timing and effect parameters.
    pub main_view_transition_duration_ms: u64,
    /// Slide movement axis: horizontal or vertical; the entry side follows next/previous.
    pub main_view_transition_direction: String,
    pub main_view_transition_dither_direction: String,
    pub main_view_transition_glitch_strength: f32,
    pub main_view_transition_block_size: u32,
    pub main_view_transition_dither_size: u32,
    pub main_view_transition_dialup_kbps: u32,
    pub slideshow_transition_duration_ms: u64,
    /// Slide movement axis: horizontal or vertical; slideshow advances are forward.
    pub slideshow_transition_direction: String,
    pub slideshow_transition_dither_direction: String,
    pub slideshow_transition_glitch_strength: f32,
    pub slideshow_transition_block_size: u32,
    pub slideshow_transition_dither_size: u32,
    pub slideshow_transition_dialup_kbps: u32,
    pub slideshow_motion: String,
    pub slideshow_motion_strength: f32,
    /// Enables the Windows 98-inspired modem-style image reveal animation.
    pub win98_dialup_enabled: bool,
    /// True only when the user explicitly overrides the active theme's dial-up default.
    pub win98_dialup_preference_configured: bool,
    /// Simulated modem connection speed in kbps (1-56).
    pub win98_dialup_connection_kbps: u32,
    // Startup settings
    pub start_fullscreen: bool,
    pub start_centered: bool,
    pub theme_preference: String,
    /// Theme used for both appearance modes, or "auto" to use the desktop-selected default.
    pub external_theme_id: String,
    /// Deprecated compatibility mirror of `external_theme_id`.
    pub external_theme_light_id: String,
    /// Deprecated compatibility mirror of `external_theme_id`.
    pub external_theme_dark_id: String,
    /// Deprecated compatibility flag; current settings use one theme for both modes.
    pub external_theme_use_separate_modes: bool,
    /// Reload selected external theme files after native filesystem change notifications.
    pub auto_reload_external_themes: bool,
    /// Legacy visual design profile retained for settings-file compatibility.
    pub look_preference: String,
    /// Main toolbar layout: auto, native, floating_bottom, floating_top, or full_width_top.
    /// Legacy cosmic/gnome/win98 values remain readable as compatibility aliases.
    pub main_ui_placement_preference: String,
    /// Desktop-style application menu bar preference: auto, on, or off.
    pub desktop_menu_bar_preference: String,
    /// Auto-hide mode for navigation overlays: auto, on, or off.
    /// Automatic hides controls only when the main toolbar uses native/original placement.
    pub navigation_ui_auto_hide_preference: String,
    /// Inactivity delay before navigation/overlay controls are hidden (500–5000 ms).
    pub navigation_ui_auto_hide_ms: u64,
    /// Show file metadata in the navigation toolbar.
    pub navigation_ui_show_metadata: bool,
    /// Whether the metadata visibility value explicitly overrides the active theme.
    pub navigation_ui_show_metadata_preference_configured: bool,
    /// Show the current image index/total counter in the navigation UI.
    pub navigation_ui_show_image_counter: bool,
    /// Whether the image-counter visibility value explicitly overrides the active theme.
    pub navigation_ui_show_image_counter_preference_configured: bool,
    /// Enables native window backdrop effects when supported, plus translucent UI fallbacks.
    pub os_background_blur: bool,
    /// True only when the user explicitly chose the blur preference. Otherwise the active
    /// theme may supply a non-binding default without changing this stored value.
    pub os_background_blur_preference_configured: bool,
    /// Temporarily disable OS/DE blur while fullscreen to reduce visual overhead.
    pub disable_os_background_blur_in_fullscreen: bool,
    /// Temporarily disable OS/DE blur while the OS reports the window as snapped/arranged.
    pub disable_os_background_blur_when_tiled: bool,
    /// Global UI zoom factor (0.75–1.50).
    pub ui_scale: f32,
    /// Text-only scale multiplier (0.80–1.40).
    pub ui_text_scale: f32,
    /// Accent color preset: auto, teal, blue, purple, orange, rose, green, yellow, red.
    pub ui_accent_color: String,
    /// Favorite marker: colored star or colored heart.
    pub favorite_icon_style: String,
    /// Optional per-user overrides for the active theme's Subtle and Rounded radii.
    /// Square is always zero; None uses the active Light/Dark theme value.
    pub theme_corner_radius_subtle_override: Option<u8>,
    pub theme_corner_radius_rounded_override: Option<u8>,
    /// Switch renderer override: auto, standard, square, japanese, or checkbox.
    pub switch_style_preference: String,
    /// Main image-view background: dark, light, or custom:#RRGGBB.
    pub main_view_background: String,
    /// Main image-view background opacity when OS/DE glass is enabled (0.15-1.0).
    pub main_view_background_opacity: f32,
    /// Whether the main-view opacity explicitly overrides the active theme.
    pub main_view_background_opacity_preference_configured: bool,
    /// Show a checkerboard behind images to reveal transparent pixels.
    pub show_alpha_checkerboard: bool,
    /// Checkerboard tile size in logical points (8-64).
    pub alpha_checkerboard_size: f32,
    /// Checkerboard contrast multiplier (0.25-1.5).
    pub alpha_checkerboard_brightness: f32,
    // Tricks: decorative effects confined to the main image viewport.
    pub tricks_snow_enabled: bool,
    pub tricks_snow_particle: String,
    /// Particle color in #RRGGBB format.
    pub tricks_snow_color: String,
    pub tricks_snow_speed: f32,
    pub tricks_snow_density: f32,
    pub tricks_snow_size: f32,
    pub tricks_snow_above_image: bool,
    pub tricks_watermark_enabled: bool,
    pub tricks_watermark_text: String,
    /// Watermark text color in #RRGGBB format.
    pub tricks_watermark_text_color: String,
    pub tricks_watermark_image_path: String,
    pub tricks_watermark_mode: String,
    pub tricks_watermark_x: f32,
    pub tricks_watermark_y: f32,
    pub tricks_watermark_speed: f32,
    pub tricks_watermark_opacity: f32,
    pub tricks_watermark_size: f32,
    pub tricks_backdrop_enabled: bool,
    pub tricks_backdrop_blur: f32,
    pub tricks_backdrop_tint: f32,
    /// Opacity of the blurred image backdrop (0.05-1.0).
    pub tricks_backdrop_opacity: f32,
    // virtual texture
    pub virtual_texture_threshold: u32,
    pub tile_size: u32,
    pub show_titlebar: bool,
    /// Window frame ownership: default, os_managed, or application_managed.
    pub window_frame_mode: String,
    /// Integrate primary navigation controls into the custom title bar when enabled.
    pub custom_titlebar_navigation: bool,
    /// Render workspace tabs inline in the custom title-bar row.
    pub workspace_tabs_in_titlebar: bool,
    /// Whether workspace-tab visibility explicitly overrides the active theme.
    pub workspace_tabs_in_titlebar_preference_configured: bool,
    /// True only when the user explicitly overrides the active theme's title-bar navigation default.
    pub custom_titlebar_navigation_preference_configured: bool,
    /// Title-bar color source: system, main_view, or main_color.
    pub title_bar_color_mode: String,
    /// Whether title-bar color explicitly overrides the active theme.
    pub title_bar_color_mode_preference_configured: bool,
    /// Thickness in logical points of the resize hit area around the custom window surface (2-8).
    pub custom_window_frame_thickness: f32, // Resize hit area thickness (2–8 px)
    /// Center the custom title-bar caption in the remaining space between controls.
    pub center_custom_window_title: bool,
    /// Whether title centering explicitly overrides the active theme.
    pub center_custom_window_title_preference_configured: bool,
    /// Allow clicking the custom title to open the existing file rename dialog.
    pub rename_file_from_titlebar: bool,
    /// Request OS-managed rounded corners and native shadow where supported.
    pub native_window_rounding: bool,
    /// Whether native window rounding explicitly overrides the active theme.
    pub native_window_rounding_preference_configured: bool,
    // Sidebar and compact-view preferences
    pub show_file_sidebar: bool,
    pub file_sidebar_width: f32,
    pub settings_sidebar_width: f32,
    pub compact_mode: bool,
    /// Thumbnail entry size for the Browse, Queue, and Favorites lists.
    pub browse_entry_size: f32,
    /// Whether navigating past either end of the Browse list wraps around.
    pub browse_repeat: bool,
    /// Play the desktop notice sound when navigating past an end of the list.
    pub list_end_sound: bool,
    /// Index of the chosen map theme.
    pub map_theme: u8,
    pub queue_entry_size: f32,
    pub favorites_entry_size: f32,
    /// Forward subsequent launches to the existing application process.
    pub single_instance_enabled: bool,
    /// Recursively include images from subfolders when a folder is dropped onto the viewer.
    pub drag_drop_folders_recursive: bool,
    /// Restore workspace tabs at startup: automatic, ask, or never.
    pub session_restore_preference: String,
    /// Preferred Masonry tile width in logical points; columns fill available width automatically.
    pub masonry_thumbnail_size: f32,
    /// Show a full-width folder heading before each recursive Folder Masonry group.
    pub masonry_show_folder_headers: bool,
    /// Show Masonry as equal square tiles instead of staggered columns.
    pub masonry_grid_layout: bool,
    /// Number of Recently opened rows on the Home page (0 = disabled, 1-2 rows).
    pub new_tab_recent_rows: usize,
    // Viewing padding mode: theme defaults (`look` is retained for INI compatibility), fine_tune, or custom.
    pub view_padding_mode: String,
    /// Per-theme adjustments in [top, right, bottom, left] order, keyed by theme ID.
    pub view_padding_fine_tune: HashMap<String, [f32; 4]>,
    /// Explicit custom padding in [top, right, bottom, left] order.
    pub view_padding_custom: [f32; 4],
    /// Image fitting policy: "big_only" (default) or "all" (also enlarge small images).
    pub image_fit_mode: String,
    // Window sizing around the currently viewed image.
    pub fit_window_to_image: bool,
    /// monitor or custom.
    pub fit_window_limit: String,
    /// Insets the usable monitor area by this many logical points on each edge
    /// when the monitor-size window limit is selected.
    pub fit_window_monitor_offset: f32,
    pub fit_window_min_width: f32,
    pub fit_window_max_width: f32,
    pub fit_window_min_height: f32,
    pub fit_window_max_height: f32,
    pub fit_window_preserve_aspect: bool,
    pub fit_window_center: bool,
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            b_ctrl_invert: false,
            window_move_mouse_shortcut_enabled: true,
            window_resize_mouse_shortcut_enabled: true,
            zoom_step_mouse_right_button: 1.2,
            zoom_step_mouse_wheel: 1.2,
            zoom_step_keyboard: 1.2,
            tall_image_ratio: 4.0,
            long_scroll_fraction: 1.0 / 3.0,
            keep_viewer_look: true,
            show_side_navigation_buttons: true,
            show_side_navigation_buttons_preference_configured: false,
            show_slideshow_navigation_buttons: true,
            show_slideshow_navigation_buttons_preference_configured: false,
            window_pos: None,
            window_size: None,
            window_default_monitor: "current".to_string(),
            window_maximized: false,
            cache_radius: 6,
            cache_delta_factor: 0.6,
            max_cache_task: 4,
            thumbnail_workers: 3,
            publish_generated_thumbnails: true,
            file_icons_enabled: true,
            file_icons_prefer_system: true,
            file_icons_only_associated: true,
            update_check_last_attempt_unix: 0,
            update_available_release_json: String::new(),
            texture_filter: "mipmap".to_string(),
            graphics_renderer: "glow".to_string(),
            preload_throttle_ms: 100,
            max_fps: 30.0,
            idle_fps_limit: 0.0,
            idle_timeout_ms: 1000,
            unfocused_idle_timeout_ms: 500,
            unfocused_idle_fps_limit: 0.0,
            prevent_sleep_during_slideshow: true,
            slideshow_interval_ms: 3000,
            slideshow_loop: true,
            slideshow_random: false,
            main_view_transition: "none".to_string(),
            main_view_transition_exclusions: String::new(),
            slideshow_transition: "fade".to_string(),
            slideshow_transition_exclusions: String::new(),
            main_view_transition_duration_ms: 450,
            main_view_transition_direction: "horizontal".to_string(),
            main_view_transition_dither_direction: "left".to_string(),
            main_view_transition_glitch_strength: 55.0,
            main_view_transition_block_size: 12,
            main_view_transition_dither_size: 10,
            main_view_transition_dialup_kbps: 28,
            slideshow_transition_duration_ms: 450,
            slideshow_transition_direction: "horizontal".to_string(),
            slideshow_transition_dither_direction: "left".to_string(),
            slideshow_transition_glitch_strength: 55.0,
            slideshow_transition_block_size: 12,
            slideshow_transition_dither_size: 10,
            slideshow_transition_dialup_kbps: 28,
            slideshow_motion: "smart".to_string(),
            slideshow_motion_strength: 20.0,
            win98_dialup_enabled: true,
            win98_dialup_preference_configured: false,
            win98_dialup_connection_kbps: 28,
            start_fullscreen: false,
            start_centered: false,
            theme_preference: "system".to_string(),
            external_theme_id: "auto".to_string(),
            external_theme_light_id: "auto".to_string(),
            external_theme_dark_id: "auto".to_string(),
            external_theme_use_separate_modes: false,
            auto_reload_external_themes: false,
            look_preference: "auto".to_string(),
            main_ui_placement_preference: "auto".to_string(),
            desktop_menu_bar_preference: "auto".to_string(),
            navigation_ui_auto_hide_preference: "auto".to_string(),
            navigation_ui_auto_hide_ms: 1400,
            navigation_ui_show_metadata: true,
            navigation_ui_show_metadata_preference_configured: false,
            navigation_ui_show_image_counter: true,
            navigation_ui_show_image_counter_preference_configured: false,
            os_background_blur: true,
            os_background_blur_preference_configured: false,
            disable_os_background_blur_in_fullscreen: true,
            disable_os_background_blur_when_tiled: true,
            ui_scale: 1.0,
            ui_text_scale: 1.0,
            ui_accent_color: "auto".to_string(),
            favorite_icon_style: "star".to_string(),
            theme_corner_radius_subtle_override: None,
            theme_corner_radius_rounded_override: None,
            switch_style_preference: "auto".to_string(),
            main_view_background: "theme".to_string(),
            main_view_background_opacity: 0.35,
            main_view_background_opacity_preference_configured: false,
            show_alpha_checkerboard: false,
            alpha_checkerboard_size: 18.0,
            alpha_checkerboard_brightness: 1.0,
            tricks_snow_enabled: false,
            tricks_snow_particle: "❄".to_string(),
            tricks_snow_color: "#FFFFFF".to_string(),
            tricks_snow_speed: 1.0,
            tricks_snow_density: 1.0,
            tricks_snow_size: 12.0,
            tricks_snow_above_image: true,
            tricks_watermark_enabled: false,
            tricks_watermark_text: String::new(),
            tricks_watermark_text_color: "#FFFFFF".to_string(),
            tricks_watermark_image_path: String::new(),
            tricks_watermark_mode: "anchored".to_string(),
            tricks_watermark_x: 50.0,
            tricks_watermark_y: 50.0,
            tricks_watermark_speed: 1.0,
            tricks_watermark_opacity: 0.55,
            tricks_watermark_size: 128.0,
            tricks_backdrop_enabled: false,
            tricks_backdrop_blur: 8.0,
            tricks_backdrop_tint: 0.30,
            tricks_backdrop_opacity: 0.80,
            virtual_texture_threshold: 8192,
            tile_size: 1024,
            show_titlebar: false,
            window_frame_mode: "default".to_string(),
            custom_titlebar_navigation: true,
            workspace_tabs_in_titlebar: true,
            workspace_tabs_in_titlebar_preference_configured: false,
            custom_titlebar_navigation_preference_configured: false,
            title_bar_color_mode: "main_view".to_string(),
            title_bar_color_mode_preference_configured: false,
            custom_window_frame_thickness: 6.0,
            center_custom_window_title: true,
            center_custom_window_title_preference_configured: false,
            rename_file_from_titlebar: false,
            native_window_rounding: true,
            native_window_rounding_preference_configured: false,
            show_file_sidebar: true,
            file_sidebar_width: 250.0,
            settings_sidebar_width: 360.0,
            compact_mode: false,
            browse_entry_size: 176.0,
            browse_repeat: true,
            list_end_sound: false,
            map_theme: 0,
            queue_entry_size: 176.0,
            favorites_entry_size: 176.0,
            single_instance_enabled: false,
            drag_drop_folders_recursive: false,
            session_restore_preference: "never".to_string(),
            masonry_thumbnail_size: 220.0,
            masonry_show_folder_headers: true,
            masonry_grid_layout: false,
            new_tab_recent_rows: 1,
            view_padding_mode: "look".to_string(),
            view_padding_fine_tune: HashMap::from([
                ("jpeg-viewer".to_string(), [0.0; 4]),
                ("cosmic".to_string(), [0.0; 4]),
                ("gnome".to_string(), [0.0; 4]),
                ("win98".to_string(), [0.0; 4]),
            ]),
            view_padding_custom: [0.0; 4],
            image_fit_mode: "big_only".to_string(),
            fit_window_to_image: false,
            fit_window_limit: "monitor".to_string(),
            fit_window_monitor_offset: 72.0,
            fit_window_min_width: 512.0,
            fit_window_max_width: 1600.0,
            fit_window_min_height: 512.0,
            fit_window_max_height: 1000.0,
            fit_window_preserve_aspect: true,
            fit_window_center: true,
        }
    }
}

/// Manages loading and saving settings to an INI file
pub struct SettingsManager {
    path: PathBuf,
    pub settings: AppSettings,
    /// Last read/write error, if any. Cleared on a successful save.
    last_error: Option<String>,
    /// Settings mutations are kept in memory and coalesced into one atomic save.
    dirty: bool,
    dirty_since: Option<std::time::Instant>,
}

impl SettingsManager {
    /// Create a new SettingsManager that loads settings from the default location
    pub fn new() -> Self {
        let path = Self::get_settings_path();
        // Parse the INI once and return the stored schema version alongside the
        // migrated in-memory settings. The original schema is needed to decide
        // whether a migration should be persisted, but does not require a second
        // read and parse of the same file.
        let mut error: Option<String> = None;
        let (settings, stored_schema_version) = Self::load_from_file_with_schema(&path, &mut error);
        // Create a settings file on first run, and recover from a malformed file
        // without silently destroying the user's original configuration.
        if !path.exists() {
            #[cfg(debug_assertions)]
            let settings_write_timer =
                crate::app::ui::debug_window::startup_timer("Create initial settings.ini");
            if let Err(e) = Self::save_to_file(&path, &settings) {
                eprintln!("Warning: Could not save default settings: {}", e);
                error = Some(format!("Could not save default settings: {}", e));
            }
            #[cfg(debug_assertions)]
            settings_write_timer.finish("Initial settings file creation completed");
        } else if stored_schema_version < SETTINGS_SCHEMA_VERSION {
            // Persist one-time settings migrations. save_to_file rereads the file
            // so unknown keys and unrelated sections remain intact.
            #[cfg(debug_assertions)]
            let settings_write_timer =
                crate::app::ui::debug_window::startup_timer("Persist settings schema migration");
            if let Err(e) = Self::save_to_file(&path, &settings) {
                eprintln!("Warning: Could not persist migrated settings: {}", e);
                error = Some(format!("Could not persist migrated settings: {}", e));
            }
            #[cfg(debug_assertions)]
            settings_write_timer.finish("Settings schema migration persistence completed");
        }

        let mut manager = Self {
            path,
            settings,
            last_error: error,
            dirty: false,
            dirty_since: None,
        };
        // Not after a load error: saving would replace the file that failed.
        if manager.last_error.is_none() {
            manager.import_map_theme();
        }
        manager
    }

    /// The map theme used to have its own file. Moves it into the settings and
    /// removes the file once they are saved.
    fn import_map_theme(&mut self) {
        let old = self.path.with_file_name("map-theme.txt");
        let Ok(text) = fs::read_to_string(&old) else {
            return;
        };
        if let Ok(theme) = text.trim().parse() {
            self.settings.map_theme = theme;
            if let Err(error) = self.save() {
                eprintln!("Could not move the map theme into settings.ini: {error}");
                return;
            }
        }
        let _ = fs::remove_file(old);
    }

    /// Get the per-user settings path, using the platform's standard config directory.
    /// Existing portable settings are migrated on first launch when possible.
    fn get_settings_path() -> PathBuf {
        let filename = "settings.ini";
        let app_dir = location::data_dir();
        let target = app_dir.join(filename);

        if !target.exists()
            && let Ok(exe_path) = std::env::current_exe()
            && let Some(parent) = exe_path.parent()
        {
            for legacy_name in ["jpeg_viewer settings.ini", "settings.ini"] {
                let legacy = parent.join(legacy_name);
                if legacy.is_file()
                    && fs::create_dir_all(&app_dir).is_ok()
                    && fs::copy(&legacy, &target).is_ok()
                {
                    break;
                }
            }
        }
        target
    }

    // ===== Public API =====

    /// Get a reference to the current settings
    pub fn get(&self) -> &AppSettings {
        &self.settings
    }

    /// Path to the persisted settings `.ini` file.
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Last read/write error, or `None` if the last operation succeeded.
    pub fn last_error(&self) -> Option<&str> {
        self.last_error.as_deref()
    }

    /// Save current settings to disk. Records/clears `last_error` accordingly.
    pub fn save(&mut self) -> Result<(), String> {
        let result = Self::save_to_file(&self.path, &self.settings);
        match &result {
            Ok(()) => {
                self.last_error = None;
                self.dirty = false;
                self.dirty_since = None;
                // Instrumentation must not add a metadata query to every
                // ordinary settings save when the counters are disabled.
                #[cfg(debug_assertions)]
                if crate::io_metrics::enabled() {
                    crate::io_metrics::metadata_query();
                    let bytes = std::fs::metadata(&self.path)
                        .map(|metadata| metadata.len() as usize)
                        .unwrap_or(0);
                    crate::io_metrics::settings_save(bytes);
                }
            }
            Err(e) => {
                self.last_error = Some(format!("Could not write {}: {}", self.path.display(), e));
                self.dirty = true;
                // Back off after a failed save instead of scheduling an
                // immediate retry on every repaint.
                self.dirty_since = Some(std::time::Instant::now());
            }
        }
        result
    }

    /// Update in-memory settings and schedule one persistence operation after
    /// the user has stopped changing controls for the debounce interval.
    pub fn update<F>(&mut self, f: F) -> Result<(), String>
    where
        F: FnOnce(&mut AppSettings),
    {
        let previous = self.settings.clone();
        f(&mut self.settings);
        if self.settings != previous {
            self.dirty = true;
            self.dirty_since = Some(std::time::Instant::now());
        }
        Ok(())
    }

    /// Persist pending updates once the debounce interval has elapsed.
    /// Returns `None` when no save was due, otherwise the save result.
    pub fn save_if_due(&mut self) -> Option<Result<(), String>> {
        const DEBOUNCE: std::time::Duration = std::time::Duration::from_millis(750);
        let due = self.dirty
            && self
                .dirty_since
                .is_some_and(|since| since.elapsed() >= DEBOUNCE);
        due.then(|| self.save())
    }

    /// Time until the debounced save should run. The app uses this to request
    /// one repaint even when the window becomes otherwise idle after an edit.
    pub fn time_until_save(&self) -> Option<std::time::Duration> {
        const DEBOUNCE: std::time::Duration = std::time::Duration::from_millis(750);
        if !self.dirty {
            return None;
        }
        self.dirty_since
            .map(|since| DEBOUNCE.saturating_sub(since.elapsed()))
    }

    /// Flush pending settings immediately, but do not rewrite a clean file.
    pub fn save_if_dirty(&mut self) -> Result<(), String> {
        if self.is_dirty() { self.save() } else { Ok(()) }
    }

    pub fn is_dirty(&self) -> bool {
        self.dirty
    }

    /// Restore an in-memory settings snapshot without writing it to disk.
    /// This is used when a live-preview Settings session is discarded.
    pub fn restore_in_memory(&mut self, settings: AppSettings, was_dirty: bool) {
        self.settings = settings;
        self.dirty = was_dirty;
        self.dirty_since = was_dirty.then(std::time::Instant::now);
    }

    pub fn update_window_state(&mut self, pos: [f32; 2], size: [f32; 2]) -> Result<(), String> {
        // Clamp to reasonable values (prevent off-screen)
        if !pos[0].is_finite()
            || !pos[1].is_finite()
            || !size[0].is_finite()
            || !size[1].is_finite()
        {
            return Err("Window position and size must contain finite numbers".to_string());
        }
        let size = [size[0].max(100.0), size[1].max(100.0)];

        self.update(|settings| {
            settings.window_pos = Some(pos);
            settings.window_size = Some(size);
        })?;
        // Window geometry is persisted at shutdown, but do not rewrite an
        // unchanged settings file merely because the window was closed.
        self.save_if_dirty()
    }
}

impl Default for SettingsManager {
    fn default() -> Self {
        Self::new()
    }
}
