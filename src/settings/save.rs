use super::{AppSettings, SETTINGS_SCHEMA_VERSION, SettingsManager};
use ini::Ini;
use std::fs::{self, OpenOptions};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

fn transition_parameter_values(prefix: &str, settings: &AppSettings) -> [(String, String); 7] {
    let (duration, direction, dither_direction, glitch, block, dither, dialup) =
        if prefix == "main_view_transition" {
            (
                settings.main_view_transition_duration_ms,
                &settings.main_view_transition_direction,
                &settings.main_view_transition_dither_direction,
                settings.main_view_transition_glitch_strength,
                settings.main_view_transition_block_size,
                settings.main_view_transition_dither_size,
                settings.main_view_transition_dialup_kbps,
            )
        } else {
            (
                settings.slideshow_transition_duration_ms,
                &settings.slideshow_transition_direction,
                &settings.slideshow_transition_dither_direction,
                settings.slideshow_transition_glitch_strength,
                settings.slideshow_transition_block_size,
                settings.slideshow_transition_dither_size,
                settings.slideshow_transition_dialup_kbps,
            )
        };
    [
        (
            format!("{prefix}_duration_ms"),
            duration.clamp(50, 2000).to_string(),
        ),
        (format!("{prefix}_direction"), direction.to_owned()),
        (
            format!("{prefix}_dither_direction"),
            dither_direction.to_owned(),
        ),
        (format!("{prefix}_glitch_strength"), glitch.to_string()),
        (
            format!("{prefix}_block_size"),
            block.clamp(4, 16).to_string(),
        ),
        (format!("{prefix}_dither_size"), dither.to_string()),
        (format!("{prefix}_dialup_kbps"), dialup.to_string()),
    ]
}

impl SettingsManager {
    /// Save settings to an INI file
    pub(super) fn save_to_file(path: &PathBuf, settings: &AppSettings) -> Result<(), String> {
        // Start from the existing INI when it is readable so unknown keys and
        // unrelated sections survive an update by an older application version.
        let mut conf = Ini::load_from_file(path).unwrap_or_else(|_| Ini::new());
        let stored_version = conf
            .section(Some("Settings"))
            .and_then(|section| section.get("schema_version"))
            .and_then(|value| value.parse::<u32>().ok())
            .unwrap_or(0);

        // Versioned, additive schema: absent keys in old files retain defaults.
        // Do not downgrade a file written by a newer version of the application.
        let mut section = conf.with_section(Some("Settings"));
        section.set(
            "schema_version",
            stored_version.max(SETTINGS_SCHEMA_VERSION).to_string(),
        );

        section.set(
            "b_ctrl_invert",
            if settings.b_ctrl_invert {
                "true"
            } else {
                "false"
            },
        );
        section.set(
            "window_move_mouse_shortcut_enabled",
            if settings.window_move_mouse_shortcut_enabled {
                "true"
            } else {
                "false"
            },
        );
        section.set(
            "window_resize_mouse_shortcut_enabled",
            if settings.window_resize_mouse_shortcut_enabled {
                "true"
            } else {
                "false"
            },
        );
        section.set(
            "zoom_step_mouse_right_button",
            settings
                .zoom_step_mouse_right_button
                .clamp(1.05, 2.0)
                .to_string(),
        );
        section.set(
            "zoom_step_mouse_wheel",
            settings.zoom_step_mouse_wheel.clamp(1.05, 2.0).to_string(),
        );
        section.set(
            "show_side_navigation_buttons",
            settings.show_side_navigation_buttons.to_string(),
        );
        section.set(
            "show_side_navigation_buttons_preference_configured",
            settings
                .show_side_navigation_buttons_preference_configured
                .to_string(),
        );
        section.set(
            "show_slideshow_navigation_buttons",
            settings.show_slideshow_navigation_buttons.to_string(),
        );
        section.set(
            "show_slideshow_navigation_buttons_preference_configured",
            settings
                .show_slideshow_navigation_buttons_preference_configured
                .to_string(),
        );
        section.set(
            "tall_image_ratio",
            settings.tall_image_ratio.clamp(1.5, 10.0).to_string(),
        );
        section.set(
            "long_scroll_fraction",
            settings.long_scroll_fraction.clamp(0.1, 1.0).to_string(),
        );
        section.set(
            "zoom_step_keyboard",
            settings.zoom_step_keyboard.clamp(1.05, 2.0).to_string(),
        );

        if let Some([x, y]) = settings.window_pos {
            section.set("window_pos", format!("{},{}", x, y));
        }

        if let Some([w, h]) = settings.window_size {
            section.set("window_size", format!("{},{}", w, h));
        }

        section.set(
            "window_maximized",
            if settings.window_maximized {
                "true"
            } else {
                "false"
            },
        );

        section.set("cache_radius", settings.cache_radius.to_string());
        section.set(
            "cache_delta_factor",
            settings.cache_delta_factor.to_string(),
        );
        section.set("max_cache_task", settings.max_cache_task.to_string());
        section.set("thumbnail_workers", settings.thumbnail_workers.to_string());
        section.set(
            "file_icons_enabled",
            settings.file_icons_enabled.to_string(),
        );
        section.set(
            "file_icons_prefer_system",
            settings.file_icons_prefer_system.to_string(),
        );
        section.set(
            "file_icons_only_associated",
            settings.file_icons_only_associated.to_string(),
        );
        section.set(
            "publish_generated_thumbnails",
            if settings.publish_generated_thumbnails {
                "true"
            } else {
                "false"
            },
        );
        section.set(
            "update_check_last_attempt_unix",
            settings.update_check_last_attempt_unix.max(0).to_string(),
        );
        section.set(
            "update_available_release_json",
            &settings.update_available_release_json,
        );
        section.set("texture_filter", &settings.texture_filter);
        section.set(
            "graphics_renderer",
            if settings.graphics_renderer == "glow" {
                "glow"
            } else {
                "wgpu"
            },
        );
        section.set(
            "preload_throttle_ms",
            settings.preload_throttle_ms.to_string(),
        );

        // Frame limiter settings
        section.set("max_fps", settings.max_fps.to_string());
        section.set("idle_fps_limit", settings.idle_fps_limit.to_string());
        section.set("idle_timeout_ms", settings.idle_timeout_ms.to_string());
        section.set(
            "unfocused_idle_timeout_ms",
            settings.unfocused_idle_timeout_ms.to_string(),
        );
        section.set(
            "unfocused_idle_fps_limit",
            settings.unfocused_idle_fps_limit.to_string(),
        );

        // Slideshow settings
        section.set(
            "prevent_sleep_during_slideshow",
            if settings.prevent_sleep_during_slideshow {
                "true"
            } else {
                "false"
            },
        );
        section.set(
            "slideshow_interval_ms",
            settings.slideshow_interval_ms.to_string(),
        );
        section.set(
            "slideshow_loop",
            if settings.slideshow_loop {
                "true"
            } else {
                "false"
            },
        );
        section.set(
            "slideshow_random",
            if settings.slideshow_random {
                "true"
            } else {
                "false"
            },
        );
        section.set(
            "main_view_transition",
            settings.main_view_transition.clone(),
        );
        section.set(
            "slideshow_transition",
            settings.slideshow_transition.clone(),
        );
        section.set(
            "main_view_transition_exclusions",
            super::normalize_transition_exclusions(&settings.main_view_transition_exclusions),
        );
        section.set(
            "slideshow_transition_exclusions",
            super::normalize_transition_exclusions(&settings.slideshow_transition_exclusions),
        );
        for (key, value) in transition_parameter_values("main_view_transition", settings)
            .into_iter()
            .chain(transition_parameter_values(
                "slideshow_transition",
                settings,
            ))
        {
            section.set(key, value);
        }
        section.set("slideshow_motion", settings.slideshow_motion.clone());
        section.set(
            "slideshow_motion_strength",
            settings.slideshow_motion_strength.to_string(),
        );
        section.set(
            "win98_dialup_enabled",
            if settings.win98_dialup_enabled {
                "true"
            } else {
                "false"
            },
        );
        section.set(
            "win98_dialup_preference_configured",
            if settings.win98_dialup_preference_configured {
                "true"
            } else {
                "false"
            },
        );
        section.set(
            "win98_dialup_connection_kbps",
            settings.win98_dialup_connection_kbps.to_string(),
        );
        section.set(
            "start_centered",
            if settings.start_centered {
                "true"
            } else {
                "false"
            },
        );
        section.set(
            "start_fullscreen",
            if settings.start_fullscreen {
                "true"
            } else {
                "false"
            },
        );
        section.set(
            "virtual_texture_threshold",
            settings.virtual_texture_threshold.to_string(),
        );
        section.set("tile_size", settings.tile_size.to_string());
        section.set(
            "show_titlebar",
            if settings.show_titlebar {
                "true"
            } else {
                "false"
            },
        );
        section.set(
            "window_frame_mode",
            match settings.window_frame_mode.as_str() {
                "os_managed" => "os_managed",
                "application_managed" => "application_managed",
                _ => "default",
            },
        );
        section.set(
            "custom_titlebar_navigation",
            if settings.custom_titlebar_navigation {
                "true"
            } else {
                "false"
            },
        );
        section.set(
            "workspace_tabs_in_titlebar",
            if settings.workspace_tabs_in_titlebar {
                "true"
            } else {
                "false"
            },
        );
        section.set(
            "workspace_tabs_in_titlebar_preference_configured",
            if settings.workspace_tabs_in_titlebar_preference_configured {
                "true"
            } else {
                "false"
            },
        );
        section.set(
            "custom_titlebar_navigation_preference_configured",
            if settings.custom_titlebar_navigation_preference_configured {
                "true"
            } else {
                "false"
            },
        );
        section.set("title_bar_color_mode", &settings.title_bar_color_mode);
        section.set(
            "title_bar_color_mode_preference_configured",
            if settings.title_bar_color_mode_preference_configured {
                "true"
            } else {
                "false"
            },
        );
        section.set(
            "custom_window_frame_thickness",
            settings
                .custom_window_frame_thickness
                .clamp(4.0, 16.0)
                .to_string(),
        );
        section.set(
            "center_custom_window_title",
            if settings.center_custom_window_title {
                "true"
            } else {
                "false"
            },
        );
        section.set(
            "center_custom_window_title_preference_configured",
            if settings.center_custom_window_title_preference_configured {
                "true"
            } else {
                "false"
            },
        );
        section.set(
            "rename_file_from_titlebar",
            if settings.rename_file_from_titlebar {
                "true"
            } else {
                "false"
            },
        );
        section.set(
            "native_window_rounding",
            if settings.native_window_rounding {
                "true"
            } else {
                "false"
            },
        );
        section.set(
            "native_window_rounding_preference_configured",
            if settings.native_window_rounding_preference_configured {
                "true"
            } else {
                "false"
            },
        );
        section.set("theme_preference", &settings.theme_preference);
        section.set("external_theme_id", &settings.external_theme_id);
        section.set("keep_viewer_look", settings.keep_viewer_look.to_string());
        section.set("external_theme_light_id", &settings.external_theme_light_id);
        section.set("external_theme_dark_id", &settings.external_theme_dark_id);
        section.set(
            "external_theme_use_separate_modes",
            if settings.external_theme_use_separate_modes {
                "true"
            } else {
                "false"
            },
        );
        section.set(
            "auto_reload_external_themes",
            if settings.auto_reload_external_themes {
                "true"
            } else {
                "false"
            },
        );
        section.set("look_preference", &settings.look_preference);
        section.set(
            "main_ui_placement_preference",
            &settings.main_ui_placement_preference,
        );
        section.set(
            "desktop_menu_bar_preference",
            &settings.desktop_menu_bar_preference,
        );
        section.set(
            "navigation_ui_auto_hide_preference",
            &settings.navigation_ui_auto_hide_preference,
        );
        section.set(
            "navigation_ui_auto_hide_ms",
            settings.navigation_ui_auto_hide_ms.to_string(),
        );
        section.set(
            "navigation_ui_show_metadata",
            if settings.navigation_ui_show_metadata {
                "true"
            } else {
                "false"
            },
        );
        section.set(
            "navigation_ui_show_metadata_preference_configured",
            if settings.navigation_ui_show_metadata_preference_configured {
                "true"
            } else {
                "false"
            },
        );
        section.set(
            "navigation_ui_show_image_counter",
            if settings.navigation_ui_show_image_counter {
                "true"
            } else {
                "false"
            },
        );
        section.set(
            "navigation_ui_show_image_counter_preference_configured",
            if settings.navigation_ui_show_image_counter_preference_configured {
                "true"
            } else {
                "false"
            },
        );
        section.set(
            "os_background_blur",
            if settings.os_background_blur {
                "true"
            } else {
                "false"
            },
        );
        section.set(
            "os_background_blur_preference_configured",
            if settings.os_background_blur_preference_configured {
                "true"
            } else {
                "false"
            },
        );
        section.set(
            "disable_os_background_blur_in_fullscreen",
            if settings.disable_os_background_blur_in_fullscreen {
                "true"
            } else {
                "false"
            },
        );
        section.set(
            "disable_os_background_blur_when_tiled",
            if settings.disable_os_background_blur_when_tiled {
                "true"
            } else {
                "false"
            },
        );
        section.set("ui_scale", settings.ui_scale.to_string());
        section.set("ui_text_scale", settings.ui_text_scale.to_string());
        section.set("ui_accent_color", &settings.ui_accent_color);
        section.set("favorite_icon_style", &settings.favorite_icon_style);
        section.set(
            "theme_corner_radius_subtle_override",
            settings
                .theme_corner_radius_subtle_override
                .map(|value| value.to_string())
                .unwrap_or_else(|| "theme".to_owned()),
        );
        section.set(
            "theme_corner_radius_rounded_override",
            settings
                .theme_corner_radius_rounded_override
                .map(|value| value.to_string())
                .unwrap_or_else(|| "theme".to_owned()),
        );
        section.set("main_view_background", &settings.main_view_background);
        section.set(
            "main_view_background_opacity",
            settings.main_view_background_opacity.to_string(),
        );
        section.set(
            "main_view_background_opacity_preference_configured",
            if settings.main_view_background_opacity_preference_configured {
                "true"
            } else {
                "false"
            },
        );
        section.set("switch_style_preference", &settings.switch_style_preference);
        section.set(
            "show_alpha_checkerboard",
            if settings.show_alpha_checkerboard {
                "true"
            } else {
                "false"
            },
        );
        section.set(
            "alpha_checkerboard_size",
            settings.alpha_checkerboard_size.to_string(),
        );
        section.set(
            "alpha_checkerboard_brightness",
            settings.alpha_checkerboard_brightness.to_string(),
        );
        section.set(
            "tricks_snow_enabled",
            if settings.tricks_snow_enabled {
                "true"
            } else {
                "false"
            },
        );
        section.set("tricks_snow_particle", &settings.tricks_snow_particle);
        section.set("tricks_snow_color", &settings.tricks_snow_color);
        section.set("tricks_snow_speed", settings.tricks_snow_speed.to_string());
        section.set(
            "tricks_snow_density",
            settings.tricks_snow_density.to_string(),
        );
        section.set(
            "tricks_snow_above_image",
            if settings.tricks_snow_above_image {
                "true"
            } else {
                "false"
            },
        );
        section.set(
            "tricks_watermark_enabled",
            if settings.tricks_watermark_enabled {
                "true"
            } else {
                "false"
            },
        );
        section.set("tricks_watermark_text", &settings.tricks_watermark_text);
        section.set(
            "tricks_watermark_text_color",
            &settings.tricks_watermark_text_color,
        );
        section.set(
            "tricks_watermark_image_path",
            &settings.tricks_watermark_image_path,
        );
        section.set("tricks_watermark_mode", &settings.tricks_watermark_mode);
        section.set(
            "tricks_watermark_x",
            settings.tricks_watermark_x.to_string(),
        );
        section.set(
            "tricks_watermark_y",
            settings.tricks_watermark_y.to_string(),
        );
        section.set(
            "tricks_watermark_speed",
            settings.tricks_watermark_speed.to_string(),
        );
        section.set(
            "tricks_watermark_opacity",
            settings.tricks_watermark_opacity.to_string(),
        );
        section.set(
            "tricks_watermark_size",
            settings.tricks_watermark_size.to_string(),
        );
        section.set(
            "tricks_backdrop_enabled",
            if settings.tricks_backdrop_enabled {
                "true"
            } else {
                "false"
            },
        );
        section.set(
            "tricks_backdrop_blur",
            settings.tricks_backdrop_blur.to_string(),
        );
        section.set(
            "tricks_backdrop_tint",
            settings.tricks_backdrop_tint.to_string(),
        );
        section.set(
            "tricks_backdrop_opacity",
            settings.tricks_backdrop_opacity.to_string(),
        );
        section.set(
            "show_file_sidebar",
            if settings.show_file_sidebar {
                "true"
            } else {
                "false"
            },
        );
        section.set(
            "file_sidebar_width",
            settings.file_sidebar_width.to_string(),
        );
        section.set(
            "settings_sidebar_width",
            settings.settings_sidebar_width.to_string(),
        );
        section.set("browse_repeat", settings.browse_repeat.to_string());
        section.set("list_end_sound", settings.list_end_sound.to_string());
        section.set("map_theme", settings.map_theme.to_string());
        section.set(
            "compact_mode",
            if settings.compact_mode {
                "true"
            } else {
                "false"
            },
        );
        section.set("browse_entry_size", settings.browse_entry_size.to_string());
        section.set("queue_entry_size", settings.queue_entry_size.to_string());
        section.set(
            "favorites_entry_size",
            settings.favorites_entry_size.to_string(),
        );
        section.set(
            "single_instance_enabled",
            if settings.single_instance_enabled {
                "true"
            } else {
                "false"
            },
        );
        section.set(
            "drag_drop_folders_recursive",
            if settings.drag_drop_folders_recursive {
                "true"
            } else {
                "false"
            },
        );
        section.set(
            "session_restore_preference",
            &settings.session_restore_preference,
        );
        section.set(
            "masonry_thumbnail_size",
            settings.masonry_thumbnail_size.to_string(),
        );
        section.set(
            "masonry_grid_layout",
            if settings.masonry_grid_layout {
                "true"
            } else {
                "false"
            },
        );
        section.set(
            "masonry_show_folder_headers",
            if settings.masonry_show_folder_headers {
                "true"
            } else {
                "false"
            },
        );
        section.set(
            "new_tab_recent_rows",
            settings.new_tab_recent_rows.clamp(0, 2).to_string(),
        );
        section.set("view_padding_mode", &settings.view_padding_mode);
        for (theme_id, values) in &settings.view_padding_fine_tune {
            let valid_id = !theme_id.is_empty()
                && theme_id.len() <= 64
                && theme_id.bytes().enumerate().all(|(index, byte)| {
                    byte.is_ascii_lowercase()
                        || byte.is_ascii_digit()
                        || (index > 0 && matches!(byte, b'.' | b'_' | b'-'))
                });
            if valid_id
                && values
                    .iter()
                    .all(|value| value.is_finite() && (-300.0..=300.0).contains(value))
            {
                section.set(
                    format!("view_padding_fine_tune_{theme_id}"),
                    format!("{},{},{},{}", values[0], values[1], values[2], values[3]),
                );
            }
        }
        // Retain the old native alias so older installations can still read the JPEG Viewer value.
        let native_values = settings
            .view_padding_fine_tune
            .get("jpeg-viewer")
            .copied()
            .unwrap_or([0.0; 4]);
        section.set(
            "view_padding_fine_tune_native",
            format!(
                "{},{},{},{}",
                native_values[0], native_values[1], native_values[2], native_values[3]
            ),
        );
        section.set(
            "view_padding_custom",
            format!(
                "{},{},{},{}",
                settings.view_padding_custom[0],
                settings.view_padding_custom[1],
                settings.view_padding_custom[2],
                settings.view_padding_custom[3]
            ),
        );
        section.set(
            "image_fit_mode",
            if settings.image_fit_mode == "all" {
                "all"
            } else {
                "big_only"
            },
        );
        section.set(
            "fit_window_to_image",
            if settings.fit_window_to_image {
                "true"
            } else {
                "false"
            },
        );
        section.set("fit_window_limit", &settings.fit_window_limit);
        section.set("window_default_monitor", &settings.window_default_monitor);
        section.set(
            "fit_window_monitor_offset",
            settings
                .fit_window_monitor_offset
                .clamp(0.0, 4096.0)
                .to_string(),
        );
        section.set(
            "fit_window_min_width",
            settings.fit_window_min_width.to_string(),
        );
        section.set(
            "fit_window_max_width",
            settings.fit_window_max_width.to_string(),
        );
        section.set(
            "fit_window_min_height",
            settings.fit_window_min_height.to_string(),
        );
        section.set(
            "fit_window_max_height",
            settings.fit_window_max_height.to_string(),
        );
        section.set(
            "fit_window_preserve_aspect",
            if settings.fit_window_preserve_aspect {
                "true"
            } else {
                "false"
            },
        );
        section.set(
            "fit_window_center",
            if settings.fit_window_center {
                "true"
            } else {
                "false"
            },
        );

        Self::write_ini_safely(path, &conf)
    }

    /// Stage settings in a sibling temporary file and flush it before replacing the
    /// old file. A backup protects the previous copy during replacement. This is a
    /// recoverable replacement strategy, not a guarantee of atomicity on every OS/filesystem.
    fn write_ini_safely(path: &Path, conf: &Ini) -> Result<(), String> {
        let parent = path
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or(Path::new("."));
        fs::create_dir_all(parent)
            .map_err(|e| format!("Could not create settings directory {:?}: {}", parent, e))?;

        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let file_name = path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("settings.ini");
        let temp_path = parent.join(format!(".{}.{}.tmp", file_name, stamp));
        let backup_path = parent.join(format!(".{}.{}.bak", file_name, stamp));

        let result = (|| -> Result<(), String> {
            let mut file = OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&temp_path)
                .map_err(|e| {
                    format!(
                        "Could not create temporary settings file {:?}: {}",
                        temp_path, e
                    )
                })?;
            conf.write_to(&mut file)
                .map_err(|e| format!("Could not write temporary settings file: {}", e))?;
            file.sync_all()
                .map_err(|e| format!("Could not flush temporary settings file: {}", e))?;
            drop(file);

            let had_original = path.exists();
            if had_original {
                fs::rename(path, &backup_path).map_err(|e| {
                    format!(
                        "Could not preserve existing settings file {:?}: {}",
                        path, e
                    )
                })?;
            }

            if let Err(e) = fs::rename(&temp_path, path) {
                if had_original && let Err(restore_error) = fs::rename(&backup_path, path) {
                    return Err(format!(
                        "Could not install new settings file: {}; restoring the previous file also failed: {} (backup at {:?})",
                        e, restore_error, backup_path
                    ));
                }
                return Err(format!("Could not install new settings file: {}", e));
            }

            if had_original && let Err(e) = fs::remove_file(&backup_path) {
                eprintln!(
                    "Warning: settings saved, but could not remove backup {:?}: {}",
                    backup_path, e
                );
            }
            Ok(())
        })();

        if temp_path.exists()
            && let Err(e) = fs::remove_file(&temp_path)
        {
            eprintln!(
                "Warning: could not remove temporary settings file {:?}: {}",
                temp_path, e
            );
        }
        result
    }
}
