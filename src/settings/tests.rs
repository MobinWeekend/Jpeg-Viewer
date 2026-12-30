use super::{AppSettings, SETTINGS_SCHEMA_VERSION, SettingsManager};
use std::fs;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

#[test]
fn settings_loader_returns_schema_version_from_the_same_parse() {
    let unique = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let path = std::env::temp_dir().join(format!("jpeg-viewer-settings-schema-once-{unique}.ini"));
    fs::write(
        &path,
        format!(
            "[Settings]\nschema_version={}\nb_ctrl_invert=true\n",
            SETTINGS_SCHEMA_VERSION - 1
        ),
    )
    .unwrap();

    let mut error = None;
    let (loaded, stored_schema_version) =
        SettingsManager::load_from_file_with_schema(&path, &mut error);

    assert!(error.is_none());
    assert!(loaded.b_ctrl_invert);
    assert_eq!(stored_schema_version, SETTINGS_SCHEMA_VERSION - 1);
    let _ = fs::remove_file(path);
}

#[test]
fn native_tiling_blur_suppression_defaults_to_enabled() {
    assert!(AppSettings::default().disable_os_background_blur_when_tiled);
}

#[test]
fn test_parse_bool() {
    assert!(SettingsManager::parse_bool("true"));
    assert!(SettingsManager::parse_bool("TRUE"));
    assert!(SettingsManager::parse_bool("1"));
    assert!(SettingsManager::parse_bool("yes"));
    assert!(SettingsManager::parse_bool("on"));
    assert!(!SettingsManager::parse_bool("false"));
    assert!(!SettingsManager::parse_bool("0"));
    assert!(!SettingsManager::parse_bool("no"));
    assert!(!SettingsManager::parse_bool("off"));
    assert!(!SettingsManager::parse_bool("random"));
}

#[test]
fn legacy_settings_load_with_defaults_and_are_versioned_on_save() {
    let unique = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let path = std::env::temp_dir().join(format!("jpeg-viewer-settings-test-{}.ini", unique));
    fs::write(&path, "[Settings]\nb_ctrl_invert=true\ncache_radius=12\n").unwrap();

    let mut error: Option<String> = None;
    let loaded = SettingsManager::load_from_file(&path, &mut error);
    assert!(error.is_none());
    assert!(loaded.b_ctrl_invert);
    assert!((loaded.zoom_step_mouse_right_button - 1.2).abs() < f32::EPSILON);
    assert!((loaded.zoom_step_mouse_wheel - 1.2).abs() < f32::EPSILON);
    assert!((loaded.zoom_step_keyboard - 1.2).abs() < f32::EPSILON);
    assert_eq!(loaded.cache_radius, 12);
    assert_eq!(loaded.tile_size, AppSettings::default().tile_size);
    assert_eq!(loaded.graphics_renderer, "glow");

    SettingsManager::save_to_file(&path, &loaded).unwrap();
    let saved = fs::read_to_string(&path).unwrap();
    assert!(saved.contains(&format!("schema_version={SETTINGS_SCHEMA_VERSION}")));
    let _ = fs::remove_file(path);
}

#[test]
fn graphics_renderer_preference_round_trips_and_invalid_values_default_to_glow() {
    let unique = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let path = std::env::temp_dir().join(format!("jpeg-viewer-renderer-settings-{unique}.ini"));

    let defaults = AppSettings::default();
    assert_eq!(defaults.graphics_renderer, "glow");

    let mut settings = defaults.clone();
    settings.graphics_renderer = "glow".to_owned();
    SettingsManager::save_to_file(&path, &settings).unwrap();

    let mut error = None;
    let loaded = SettingsManager::load_from_file(&path, &mut error);
    assert!(error.is_none());
    assert_eq!(loaded.graphics_renderer, "glow");

    // An explicitly saved WGPU preference remains supported.
    settings.graphics_renderer = "wgpu".to_owned();
    SettingsManager::save_to_file(&path, &settings).unwrap();
    let loaded = SettingsManager::load_from_file(&path, &mut error);
    assert!(error.is_none());
    assert_eq!(loaded.graphics_renderer, "wgpu");

    // A WGPU value written by the previous schema represented the old default.
    // Migrate it to Glow once; after schema 25, explicit WGPU selection persists.
    fs::write(
        &path,
        "[Settings]\nschema_version=24\ngraphics_renderer=wgpu\n",
    )
    .unwrap();
    let loaded = SettingsManager::load_from_file(&path, &mut error);
    assert!(error.is_none());
    assert_eq!(loaded.graphics_renderer, "glow");

    fs::write(&path, "[Settings]\ngraphics_renderer=unknown\n").unwrap();
    let loaded = SettingsManager::load_from_file(&path, &mut error);
    assert!(error.is_none());
    assert_eq!(loaded.graphics_renderer, "glow");

    let _ = fs::remove_file(path);
}

#[test]
fn window_frame_ownership_round_trips_and_invalid_values_default() {
    let unique = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let path = std::env::temp_dir().join(format!("jpeg-viewer-frame-mode-{unique}.ini"));

    let defaults = AppSettings::default();
    assert_eq!(defaults.window_frame_mode, "default");

    for mode in ["default", "os_managed", "application_managed"] {
        let mut settings = defaults.clone();
        settings.window_frame_mode = mode.to_owned();
        SettingsManager::save_to_file(&path, &settings).unwrap();

        let mut error = None;
        let loaded = SettingsManager::load_from_file(&path, &mut error);
        assert!(error.is_none());
        assert_eq!(loaded.window_frame_mode, mode);
    }

    fs::write(
        &path,
        "[Settings]\nschema_version=27\nwindow_frame_mode=invalid\n",
    )
    .unwrap();
    let mut error = None;
    let loaded = SettingsManager::load_from_file(&path, &mut error);
    assert!(error.is_none());
    assert_eq!(loaded.window_frame_mode, "default");

    let _ = fs::remove_file(path);
}

#[test]
fn navigation_transition_settings_round_trip_independently() {
    let unique = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let path = std::env::temp_dir().join(format!("jpeg-viewer-transition-settings-{unique}.ini"));
    let mut settings = AppSettings::default();
    settings.main_view_transition = "cyberpunk-glitch".to_owned();
    settings.main_view_transition_exclusions = "slide,fade,slide,invalid".to_owned();
    settings.main_view_transition_duration_ms = 900;
    settings.main_view_transition_glitch_strength = 82.0;
    settings.main_view_transition_block_size = 12;
    settings.main_view_transition_dither_size = 12;
    settings.main_view_transition_direction = "horizontal".to_owned();
    settings.main_view_transition_dither_direction = "left".to_owned();
    settings.main_view_transition_dialup_kbps = 14;
    settings.slideshow_transition = "dither-gradient".to_owned();
    settings.slideshow_transition_exclusions = "glass-shatter".to_owned();
    settings.slideshow_transition_duration_ms = 1250;
    settings.slideshow_transition_direction = "vertical".to_owned();
    settings.slideshow_transition_dither_direction = "right".to_owned();
    settings.slideshow_transition_glitch_strength = 33.0;
    settings.slideshow_transition_block_size = 14;
    settings.slideshow_transition_dither_size = 18;
    settings.slideshow_transition_dialup_kbps = 42;

    SettingsManager::save_to_file(&path, &settings).unwrap();
    let mut error = None;
    let loaded = SettingsManager::load_from_file(&path, &mut error);
    assert!(error.is_none());
    assert_eq!(loaded.main_view_transition, "cyberpunk-glitch");
    assert_eq!(loaded.main_view_transition_exclusions, "slide,fade");
    assert_eq!(loaded.main_view_transition_duration_ms, 900);
    assert!((loaded.main_view_transition_glitch_strength - 82.0).abs() < f32::EPSILON);
    assert_eq!(loaded.main_view_transition_block_size, 12);
    assert_eq!(loaded.main_view_transition_dither_size, 12);
    assert_eq!(loaded.main_view_transition_direction, "horizontal");
    assert_eq!(loaded.main_view_transition_dither_direction, "left");
    assert_eq!(loaded.main_view_transition_dialup_kbps, 14);
    assert_eq!(loaded.slideshow_transition, "dither-gradient");
    assert_eq!(loaded.slideshow_transition_exclusions, "glass-shatter");
    assert_eq!(loaded.slideshow_transition_duration_ms, 1250);
    assert_eq!(loaded.slideshow_transition_direction, "vertical");
    assert_eq!(loaded.slideshow_transition_dither_direction, "right");
    assert!((loaded.slideshow_transition_glitch_strength - 33.0).abs() < f32::EPSILON);
    assert_eq!(loaded.slideshow_transition_block_size, 14);
    assert_eq!(loaded.slideshow_transition_dither_size, 18);
    assert_eq!(loaded.slideshow_transition_dialup_kbps, 42);
    let _ = fs::remove_file(path);
}

#[test]
fn navigation_transition_settings_accept_new_effects_and_clamp_ranges() {
    let unique = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let path = std::env::temp_dir().join(format!("jpeg-viewer-transition-bounds-{unique}.ini"));
    fs::write(
        &path,
        concat!(
            "[Settings]\n",
            "schema_version=23\n",
            "main_view_transition=book-page-flip\n",
            "slideshow_transition=glass-shatter\n",
            "main_view_transition_duration_ms=3000\n",
            "slideshow_transition_duration_ms=1\n",
            "main_view_transition_block_size=160\n",
            "slideshow_transition_block_size=2\n",
        ),
    )
    .unwrap();

    let mut error = None;
    let loaded = SettingsManager::load_from_file(&path, &mut error);
    assert!(error.is_none());
    assert_eq!(loaded.main_view_transition, "book-page-flip");
    assert_eq!(loaded.slideshow_transition, "glass-shatter");
    assert_eq!(loaded.main_view_transition_duration_ms, 2000);
    assert_eq!(loaded.slideshow_transition_duration_ms, 50);
    assert_eq!(loaded.main_view_transition_block_size, 16);
    assert_eq!(loaded.slideshow_transition_block_size, 4);
    let _ = fs::remove_file(path);
}

#[test]
fn navigation_transition_settings_are_clamped_before_saving() {
    let unique = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let path =
        std::env::temp_dir().join(format!("jpeg-viewer-transition-save-bounds-{unique}.ini"));
    let mut settings = AppSettings::default();
    settings.main_view_transition_duration_ms = 3000;
    settings.slideshow_transition_duration_ms = 1;
    settings.main_view_transition_block_size = 32;
    settings.slideshow_transition_block_size = 2;

    SettingsManager::save_to_file(&path, &settings).unwrap();
    let saved = fs::read_to_string(&path).unwrap();
    assert!(saved.contains("main_view_transition_duration_ms=2000"));
    assert!(saved.contains("slideshow_transition_duration_ms=50"));
    assert!(saved.contains("main_view_transition_block_size=16"));
    assert!(saved.contains("slideshow_transition_block_size=4"));
    let mut error = None;
    let loaded = SettingsManager::load_from_file(&path, &mut error);
    assert!(error.is_none());
    assert_eq!(loaded.main_view_transition_duration_ms, 2000);
    assert_eq!(loaded.slideshow_transition_duration_ms, 50);
    assert_eq!(loaded.main_view_transition_block_size, 16);
    assert_eq!(loaded.slideshow_transition_block_size, 4);
    let _ = fs::remove_file(path);
}

#[test]
fn legacy_slide_directions_migrate_to_horizontal_or_vertical_axes() {
    let unique = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let path = std::env::temp_dir().join(format!("jpeg-viewer-slide-axis-migration-{unique}.ini"));
    fs::write(
        &path,
        concat!(
            "[Settings]\n",
            "schema_version=21\n",
            "main_view_transition_direction=right\n",
            "slideshow_transition_direction=up\n",
        ),
    )
    .unwrap();
    let mut error = None;
    let loaded = SettingsManager::load_from_file(&path, &mut error);
    assert!(error.is_none());
    assert_eq!(loaded.main_view_transition_direction, "horizontal");
    assert_eq!(loaded.slideshow_transition_direction, "vertical");
    let _ = fs::remove_file(path);
}

#[test]
fn schema_20_theme_preference_markers_are_not_re_migrated_by_schema_22() {
    let unique = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let path =
        std::env::temp_dir().join(format!("jpeg-viewer-schema-20-theme-markers-{unique}.ini"));
    fs::write(
        &path,
        concat!(
            "[Settings]\n",
            "schema_version=20\n",
            "workspace_tabs_in_titlebar=true\n",
            "title_bar_color_mode=main_color\n",
            "center_custom_window_title=true\n",
            "native_window_rounding=false\n",
            "main_view_background_opacity=0.75\n",
            "navigation_ui_show_metadata=false\n",
            "navigation_ui_show_image_counter=false\n",
        ),
    )
    .unwrap();

    let mut error = None;
    let loaded = SettingsManager::load_from_file(&path, &mut error);
    assert!(error.is_none());
    assert!(!loaded.workspace_tabs_in_titlebar_preference_configured);
    assert!(!loaded.title_bar_color_mode_preference_configured);
    assert!(!loaded.center_custom_window_title_preference_configured);
    assert!(!loaded.native_window_rounding_preference_configured);
    assert!(!loaded.main_view_background_opacity_preference_configured);
    assert!(!loaded.navigation_ui_show_metadata_preference_configured);
    assert!(!loaded.navigation_ui_show_image_counter_preference_configured);
    let _ = fs::remove_file(path);
}

#[test]
fn migrates_old_primary_monitor_default_to_current_window_position() {
    let unique = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let path = std::env::temp_dir().join(format!("jpeg-viewer-monitor-default-{}.ini", unique));
    fs::write(
        &path,
        "[Settings]\nschema_version=12\nwindow_default_monitor=primary\n",
    )
    .unwrap();

    let mut error = None;
    let loaded = SettingsManager::load_from_file(&path, &mut error);
    assert!(error.is_none());
    assert_eq!(loaded.window_default_monitor, "current");
    let _ = fs::remove_file(path);
}

#[test]
fn new_tab_recent_rows_round_trip_and_migrate_legacy_options() {
    let unique = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let path = std::env::temp_dir().join(format!("jpeg-viewer-settings-new-tab-{}.ini", unique));
    let mut settings = AppSettings::default();
    settings.new_tab_recent_rows = 0;
    settings.window_move_mouse_shortcut_enabled = false;
    settings.window_resize_mouse_shortcut_enabled = false;
    settings.zoom_step_mouse_right_button = 1.5;
    settings.zoom_step_mouse_wheel = 1.5;
    settings.zoom_step_keyboard = 1.5;

    SettingsManager::save_to_file(&path, &settings).unwrap();
    let mut error: Option<String> = None;
    let loaded = SettingsManager::load_from_file(&path, &mut error);
    assert!(error.is_none());
    assert_eq!(loaded.new_tab_recent_rows, 0);
    assert!(!loaded.window_move_mouse_shortcut_enabled);
    assert!(!loaded.window_resize_mouse_shortcut_enabled);
    assert!((loaded.zoom_step_mouse_right_button - 1.5).abs() < f32::EPSILON);
    assert!((loaded.zoom_step_mouse_wheel - 1.5).abs() < f32::EPSILON);
    assert!((loaded.zoom_step_keyboard - 1.5).abs() < f32::EPSILON);

    fs::write(
        &path,
        "[Settings]\nnew_tab_show_recent=true\nnew_tab_recent_count=6\n",
    )
    .unwrap();
    let loaded = SettingsManager::load_from_file(&path, &mut error);
    assert!(error.is_none());
    assert_eq!(loaded.new_tab_recent_rows, 1);

    fs::write(
        &path,
        "[Settings]\nnew_tab_show_recent=true\nnew_tab_recent_count=50\n",
    )
    .unwrap();
    let loaded = SettingsManager::load_from_file(&path, &mut error);
    assert!(error.is_none());
    assert_eq!(loaded.new_tab_recent_rows, 2);

    fs::write(
        &path,
        "[Settings]\nnew_tab_show_recent=false\nnew_tab_recent_count=6\n",
    )
    .unwrap();
    let loaded = SettingsManager::load_from_file(&path, &mut error);
    assert!(error.is_none());
    assert_eq!(loaded.new_tab_recent_rows, 0);

    fs::write(&path, "[Settings]\nnew_tab_recent_rows=500\n").unwrap();
    let loaded = SettingsManager::load_from_file(&path, &mut error);
    assert!(error.is_none());
    assert_eq!(loaded.new_tab_recent_rows, 2);
    let _ = fs::remove_file(path);
}

#[test]
fn legacy_window_geometry_is_normalized_once_for_saved_ui_scale() {
    let unique = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let path = std::env::temp_dir().join(format!(
        "jpeg-viewer-window-geometry-migration-{}.ini",
        unique
    ));
    fs::write(
        &path,
        "[Settings]\nschema_version=3\nui_scale=0.75\nwindow_pos=400,200\nwindow_size=1200,800\n",
    )
    .unwrap();

    let mut error: Option<String> = None;
    let loaded = SettingsManager::load_from_file(&path, &mut error);
    assert!(error.is_none());
    assert_eq!(loaded.window_pos, Some([300.0, 150.0]));
    assert_eq!(loaded.window_size, Some([900.0, 600.0]));

    // Once written with the current schema, the normalized geometry must not be scaled again.
    SettingsManager::save_to_file(&path, &loaded).unwrap();
    let loaded_again = SettingsManager::load_from_file(&path, &mut error);
    assert!(error.is_none());
    assert_eq!(loaded_again.window_pos, Some([300.0, 150.0]));
    assert_eq!(loaded_again.window_size, Some([900.0, 600.0]));
    let _ = fs::remove_file(path);
}

#[test]
fn main_ui_placement_preference_round_trips() {
    let unique = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let path = std::env::temp_dir().join(format!("jpeg-viewer-settings-placement-{}.ini", unique));
    let mut settings = AppSettings::default();
    settings.main_ui_placement_preference = "cosmic".to_string();
    settings.desktop_menu_bar_preference = "off".to_string();
    settings.look_preference = "auto".to_string();
    settings.external_theme_id = "win98".to_string();
    settings.main_view_background_opacity = 0.45;
    settings.win98_dialup_enabled = false;
    settings.win98_dialup_preference_configured = true;
    settings.win98_dialup_connection_kbps = 56;
    settings.center_custom_window_title = true;
    settings.rename_file_from_titlebar = true;
    settings.native_window_rounding = false;
    settings.window_maximized = true;

    SettingsManager::save_to_file(&path, &settings).unwrap();
    let mut error: Option<String> = None;
    let loaded = SettingsManager::load_from_file(&path, &mut error);
    assert!(error.is_none());
    assert_eq!(loaded.main_ui_placement_preference, "cosmic");
    assert_eq!(loaded.desktop_menu_bar_preference, "off");
    assert_eq!(loaded.look_preference, "auto");
    assert_eq!(loaded.external_theme_id, "win98");
    assert_eq!(loaded.main_view_background_opacity, 0.45);
    assert!(!loaded.win98_dialup_enabled);
    assert!(loaded.win98_dialup_preference_configured);
    assert_eq!(loaded.win98_dialup_connection_kbps, 56);
    assert!(loaded.center_custom_window_title);
    assert!(loaded.rename_file_from_titlebar);
    assert!(!loaded.native_window_rounding);
    assert!(loaded.window_maximized);
    settings.navigation_ui_auto_hide_preference = "off".to_string();
    settings.navigation_ui_auto_hide_ms = 2300;
    settings.navigation_ui_show_metadata = false;
    settings.navigation_ui_show_image_counter = false;
    settings.os_background_blur = false;
    settings.os_background_blur_preference_configured = true;
    settings.disable_os_background_blur_in_fullscreen = false;
    settings.disable_os_background_blur_when_tiled = false;
    SettingsManager::save_to_file(&path, &settings).unwrap();
    let loaded = SettingsManager::load_from_file(&path, &mut error);
    assert!(error.is_none());
    assert_eq!(loaded.navigation_ui_auto_hide_preference, "off");
    assert_eq!(loaded.navigation_ui_auto_hide_ms, 2300);
    assert!(!loaded.navigation_ui_show_metadata);
    assert!(!loaded.navigation_ui_show_image_counter);
    assert!(!loaded.os_background_blur);
    assert!(loaded.os_background_blur_preference_configured);
    assert!(!loaded.disable_os_background_blur_in_fullscreen);
    assert!(!loaded.disable_os_background_blur_when_tiled);

    let _ = fs::remove_file(path);
}

#[test]
fn save_preserves_unknown_keys_and_future_schema_version() {
    let unique = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let path = std::env::temp_dir().join(format!("jpeg-viewer-settings-future-{}.ini", unique));
    fs::write(
        &path,
        "[Settings]\nschema_version=99\nfuture_option=keep-me\n[OtherSection]\ncustom=value\n",
    )
    .unwrap();

    SettingsManager::save_to_file(&path, &AppSettings::default()).unwrap();
    let saved = fs::read_to_string(&path).unwrap();
    assert!(saved.contains("schema_version=99"));
    assert!(saved.contains("future_option=keep-me"));
    assert!(saved.contains("custom=value"));
    let _ = fs::remove_file(path);
}

#[test]
fn new_theme_default_markers_round_trip_without_becoming_user_overrides() {
    let unique = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let path =
        std::env::temp_dir().join(format!("jpeg-viewer-theme-default-markers-{}.ini", unique));
    let mut settings = AppSettings::default();
    settings.os_background_blur = true;
    settings.os_background_blur_preference_configured = false;
    settings.win98_dialup_enabled = true;
    settings.win98_dialup_preference_configured = false;
    settings.custom_titlebar_navigation_preference_configured = false;
    settings.navigation_ui_show_metadata_preference_configured = false;
    settings.navigation_ui_show_image_counter_preference_configured = false;
    settings.workspace_tabs_in_titlebar_preference_configured = false;
    settings.title_bar_color_mode_preference_configured = false;
    settings.center_custom_window_title_preference_configured = false;
    settings.native_window_rounding_preference_configured = false;
    settings.main_view_background_opacity_preference_configured = false;
    settings.switch_style_preference = "japanese".to_owned();

    SettingsManager::save_to_file(&path, &settings).unwrap();
    let mut error = None;
    let loaded = SettingsManager::load_from_file(&path, &mut error);
    assert!(error.is_none());
    assert!(!loaded.os_background_blur_preference_configured);
    assert!(!loaded.win98_dialup_preference_configured);
    assert!(!loaded.custom_titlebar_navigation_preference_configured);
    assert!(!loaded.navigation_ui_show_metadata_preference_configured);
    assert!(!loaded.navigation_ui_show_image_counter_preference_configured);
    assert!(!loaded.workspace_tabs_in_titlebar_preference_configured);
    assert!(!loaded.title_bar_color_mode_preference_configured);
    assert!(!loaded.center_custom_window_title_preference_configured);
    assert!(!loaded.native_window_rounding_preference_configured);
    assert!(!loaded.main_view_background_opacity_preference_configured);
    assert_eq!(loaded.switch_style_preference, "japanese");
    let _ = fs::remove_file(path);
}

#[test]
fn legacy_blur_value_is_preserved_as_an_override_when_marker_was_absent() {
    let unique = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let path =
        std::env::temp_dir().join(format!("jpeg-viewer-legacy-blur-override-{}.ini", unique));
    fs::write(&path, "[Settings]\nos_background_blur=false\n").unwrap();

    let mut error = None;
    let loaded = SettingsManager::load_from_file(&path, &mut error);
    assert!(error.is_none());
    assert!(!loaded.os_background_blur);
    assert!(loaded.os_background_blur_preference_configured);
    let _ = fs::remove_file(path);
}

#[test]
fn schema_15_profile_derived_markers_are_released_but_distinct_user_choices_survive() {
    let unique = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let path = std::env::temp_dir().join(format!(
        "jpeg-viewer-theme-preference-migration-{}.ini",
        unique
    ));
    fs::write(
        &path,
        "[Settings]\nschema_version=15\nlook_preference=cosmic\ncustom_titlebar_navigation=false\ncustom_titlebar_navigation_preference_configured=true\nwin98_dialup_enabled=true\nwin98_dialup_preference_configured=true\n",
    )
    .unwrap();

    let mut error = None;
    let loaded = SettingsManager::load_from_file(&path, &mut error);
    assert!(error.is_none());
    assert!(!loaded.custom_titlebar_navigation);
    assert!(!loaded.custom_titlebar_navigation_preference_configured);
    assert!(loaded.win98_dialup_enabled);
    assert!(!loaded.win98_dialup_preference_configured);

    fs::write(
        &path,
        "[Settings]\nschema_version=15\nlook_preference=cosmic\ncustom_titlebar_navigation=true\ncustom_titlebar_navigation_preference_configured=true\nwin98_dialup_enabled=false\nwin98_dialup_preference_configured=true\n",
    )
    .unwrap();
    let loaded = SettingsManager::load_from_file(&path, &mut error);
    assert!(error.is_none());
    assert!(loaded.custom_titlebar_navigation);
    assert!(loaded.custom_titlebar_navigation_preference_configured);
    assert!(!loaded.win98_dialup_enabled);
    assert!(loaded.win98_dialup_preference_configured);
    let _ = fs::remove_file(path);
}

#[test]
fn pre_stage_6_explicit_overrides_are_not_released_by_schema_15_migration() {
    let unique = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let path =
        std::env::temp_dir().join(format!("jpeg-viewer-pre-stage-6-overrides-{}.ini", unique));
    fs::write(
        &path,
        "[Settings]\nschema_version=14\nlook_preference=cosmic\ncustom_titlebar_navigation=false\ncustom_titlebar_navigation_preference_configured=true\nwin98_dialup_enabled=true\nwin98_dialup_preference_configured=true\n",
    )
    .unwrap();

    let mut error = None;
    let loaded = SettingsManager::load_from_file(&path, &mut error);
    assert!(error.is_none());
    assert!(!loaded.custom_titlebar_navigation);
    assert!(loaded.custom_titlebar_navigation_preference_configured);
    assert!(loaded.win98_dialup_enabled);
    assert!(loaded.win98_dialup_preference_configured);
    let _ = fs::remove_file(path);
}

#[test]
fn schema_19_values_migrate_to_explicit_overrides_without_changing_user_choices() {
    let unique = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let path = std::env::temp_dir().join(format!(
        "jpeg-viewer-theme-preference-schema-19-migration-{}.ini",
        unique
    ));
    fs::write(
        &path,
        concat!(
            "[Settings]\n",
            "schema_version=19\n",
            "navigation_ui_show_metadata=false\n",
            "navigation_ui_show_image_counter=false\n",
            "workspace_tabs_in_titlebar=false\n",
            "center_custom_window_title=false\n",
            "native_window_rounding=false\n",
            "title_bar_color_mode=main_color\n",
            "main_view_background_opacity=0.75\n",
        ),
    )
    .unwrap();

    let mut error = None;
    let loaded = SettingsManager::load_from_file(&path, &mut error);
    assert!(error.is_none());
    assert!(!loaded.navigation_ui_show_metadata);
    assert!(loaded.navigation_ui_show_metadata_preference_configured);
    assert!(!loaded.navigation_ui_show_image_counter);
    assert!(loaded.navigation_ui_show_image_counter_preference_configured);
    assert!(!loaded.workspace_tabs_in_titlebar);
    assert!(loaded.workspace_tabs_in_titlebar_preference_configured);
    assert!(!loaded.center_custom_window_title);
    assert!(loaded.center_custom_window_title_preference_configured);
    assert!(!loaded.native_window_rounding);
    assert!(loaded.native_window_rounding_preference_configured);
    assert_eq!(loaded.title_bar_color_mode, "main_color");
    assert!(loaded.title_bar_color_mode_preference_configured);
    assert!((loaded.main_view_background_opacity - 0.75).abs() < f32::EPSILON);
    assert!(loaded.main_view_background_opacity_preference_configured);
    let _ = fs::remove_file(path);
}

#[test]
fn legacy_titlebar_navigation_value_without_marker_is_preserved_as_override() {
    let unique = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let path = std::env::temp_dir().join(format!(
        "jpeg-viewer-legacy-titlebar-navigation-{}.ini",
        unique
    ));
    fs::write(&path, "[Settings]\ncustom_titlebar_navigation=false\n").unwrap();

    let mut error = None;
    let loaded = SettingsManager::load_from_file(&path, &mut error);
    assert!(error.is_none());
    assert!(!loaded.custom_titlebar_navigation);
    assert!(loaded.custom_titlebar_navigation_preference_configured);
    let _ = fs::remove_file(path);
}

#[test]
fn invalid_values_fall_back_to_safe_defaults() {
    let unique = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let path = std::env::temp_dir().join(format!("jpeg-viewer-settings-invalid-{}.ini", unique));
    fs::write(
        &path,
        "[Settings]\ntexture_filter=unexpected\nmax_fps=NaN\ncache_delta_factor=inf\n",
    )
    .unwrap();

    let mut error: Option<String> = None;
    let loaded = SettingsManager::load_from_file(&path, &mut error);
    assert!(error.is_none());
    assert_eq!(loaded.texture_filter, "mipmap");
    assert_eq!(loaded.max_fps, AppSettings::default().max_fps);
    assert_eq!(
        loaded.cache_delta_factor,
        AppSettings::default().cache_delta_factor
    );
    let _ = fs::remove_file(path);
}

#[test]
fn legacy_navigation_auto_hide_setting_is_migrated() {
    for (legacy, expected) in [("true", "auto"), ("false", "off")] {
        let unique = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let path = std::env::temp_dir().join(format!(
            "jpeg-viewer-settings-auto-hide-{}-{}.ini",
            legacy, unique
        ));
        fs::write(
            &path,
            format!("[Settings]\nnavigation_ui_auto_hide={}\n", legacy),
        )
        .unwrap();
        let mut error: Option<String> = None;
        let loaded = SettingsManager::load_from_file(&path, &mut error);
        assert!(error.is_none());
        assert_eq!(loaded.navigation_ui_auto_hide_preference, expected);
        let _ = fs::remove_file(path);
    }
}

#[test]
fn legacy_dialup_default_migrates_to_enabled_without_becoming_override() {
    let unique = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let path = std::env::temp_dir().join(format!(
        "jpeg-viewer-settings-dialup-migration-{}.ini",
        unique
    ));
    fs::write(
        &path,
        "[Settings]\nschema_version=2\nwin98_dialup_enabled=false\nwin98_dialup_connection_kbps=28\n",
    )
    .unwrap();

    let mut error = None;
    let loaded = SettingsManager::load_from_file(&path, &mut error);
    assert!(error.is_none());
    assert!(loaded.win98_dialup_enabled);
    assert!(!loaded.win98_dialup_preference_configured);
    SettingsManager::save_to_file(&path, &loaded).unwrap();
    let saved = fs::read_to_string(&path).unwrap();
    assert!(saved.contains("win98_dialup_preference_configured=false"));
    let _ = fs::remove_file(path);
}

#[test]
fn external_theme_selection_settings_round_trip_and_reject_invalid_ids() {
    let unique = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let path = std::env::temp_dir().join(format!("jpeg-viewer-theme-settings-{}.ini", unique));
    fs::write(
        &path,
        "[Settings]\nschema_version=26\nexternal_theme_id=cosmic\nexternal_theme_light_id=cosmic\nexternal_theme_dark_id=cosmic\nexternal_theme_use_separate_modes=false\nauto_reload_external_themes=true\n",
    )
    .unwrap();

    let mut error = None;
    let loaded = SettingsManager::load_from_file(&path, &mut error);
    assert!(error.is_none());
    assert_eq!(loaded.external_theme_id, "cosmic");
    assert_eq!(loaded.external_theme_light_id, "cosmic");
    assert_eq!(loaded.external_theme_dark_id, "cosmic");
    assert!(!loaded.external_theme_use_separate_modes);
    assert!(loaded.auto_reload_external_themes);

    SettingsManager::save_to_file(&path, &loaded).unwrap();
    let saved = fs::read_to_string(&path).unwrap();
    assert!(saved.contains("external_theme_id=cosmic"));
    assert!(saved.contains("external_theme_use_separate_modes=false"));
    assert!(saved.contains("auto_reload_external_themes=true"));

    fs::write(
        &path,
        "[Settings]\nschema_version=26\nexternal_theme_id=../unsafe\nexternal_theme_light_id=UpperCase\nexternal_theme_dark_id=dark\n",
    )
    .unwrap();
    let mut error = None;
    let invalid = SettingsManager::load_from_file(&path, &mut error);
    assert_eq!(invalid.external_theme_id, "auto");
    assert_eq!(invalid.external_theme_light_id, "auto");
    assert_eq!(invalid.external_theme_dark_id, "dark");
    let _ = fs::remove_file(path);
}

#[test]
fn legacy_look_profile_and_split_themes_migrate_to_one_shared_theme() {
    let unique = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let path =
        std::env::temp_dir().join(format!("jpeg-viewer-shared-theme-migration-{unique}.ini"));
    fs::write(
        &path,
        "[Settings]\nschema_version=25\nlook_preference=cosmic\nexternal_theme_id=auto\nexternal_theme_light_id=gnome\nexternal_theme_dark_id=win98\nexternal_theme_use_separate_modes=true\n",
    )
    .unwrap();

    let mut error = None;
    let loaded = SettingsManager::load_from_file(&path, &mut error);
    assert!(error.is_none());
    assert_eq!(loaded.external_theme_id, "cosmic");
    assert_eq!(loaded.external_theme_light_id, "cosmic");
    assert_eq!(loaded.external_theme_dark_id, "cosmic");
    assert!(!loaded.external_theme_use_separate_modes);
    assert_eq!(loaded.look_preference, "auto");

    // An explicit shared theme takes precedence over an old Look profile.
    fs::write(
        &path,
        "[Settings]\nschema_version=25\nlook_preference=cosmic\nexternal_theme_id=gnome\nexternal_theme_light_id=cosmic\nexternal_theme_dark_id=win98\nexternal_theme_use_separate_modes=true\n",
    )
    .unwrap();
    let loaded = SettingsManager::load_from_file(&path, &mut error);
    assert!(error.is_none());
    assert_eq!(loaded.external_theme_id, "gnome");
    assert_eq!(loaded.external_theme_light_id, "gnome");
    assert_eq!(loaded.external_theme_dark_id, "gnome");
    assert!(!loaded.external_theme_use_separate_modes);
    assert_eq!(loaded.look_preference, "auto");

    let _ = fs::remove_file(path);
}

#[test]
fn test_default_settings() {
    let settings = AppSettings::default();
    assert!(!settings.b_ctrl_invert);
    assert!(settings.window_move_mouse_shortcut_enabled);
    assert!(settings.window_resize_mouse_shortcut_enabled);
    assert!(settings.window_pos.is_none());
    assert!(settings.window_size.is_none());
    assert_eq!(settings.window_default_monitor, "current");
    assert!(!settings.window_maximized);
    assert_eq!(settings.cache_radius, 6);
    assert_eq!(settings.cache_delta_factor, 0.6);
    assert_eq!(settings.max_cache_task, 4);
    assert_eq!(settings.texture_filter, "mipmap");
    assert_eq!(settings.preload_throttle_ms, 100);
    assert_eq!(settings.max_fps, 30.0);
    assert_eq!(settings.idle_fps_limit, 0.0);
    assert_eq!(settings.idle_timeout_ms, 1000);
    assert_eq!(settings.unfocused_idle_timeout_ms, 500);
    assert_eq!(settings.unfocused_idle_fps_limit, 0.0);
    assert!(settings.prevent_sleep_during_slideshow);
    assert_eq!(settings.external_theme_id, "auto");
    assert_eq!(settings.external_theme_light_id, "auto");
    assert_eq!(settings.external_theme_dark_id, "auto");
    assert!(!settings.external_theme_use_separate_modes);
    assert!(!settings.auto_reload_external_themes);
    assert_eq!(settings.look_preference, "auto");
    assert_eq!(settings.main_ui_placement_preference, "auto");
    assert_eq!(settings.desktop_menu_bar_preference, "auto");
    assert_eq!(settings.navigation_ui_auto_hide_preference, "auto");
    assert_eq!(settings.navigation_ui_auto_hide_ms, 1400);
    assert_eq!(settings.main_view_background_opacity, 0.35);
    assert!(settings.os_background_blur);
    assert!(!settings.os_background_blur_preference_configured);
    assert!(settings.win98_dialup_enabled);
    assert!(!settings.win98_dialup_preference_configured);
    assert_eq!(settings.win98_dialup_connection_kbps, 28);
    assert_eq!(settings.slideshow_interval_ms, 3000);
    assert!(settings.slideshow_loop);
    assert!(!settings.slideshow_random);
    assert!(!settings.start_fullscreen);
    assert_eq!(settings.session_restore_preference, "never");
    assert_eq!(settings.new_tab_recent_rows, 1);
    assert_eq!(settings.fit_window_monitor_offset, 72.0);
}

#[test]
fn viewing_and_single_instance_settings_round_trip() {
    let unique = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let path = std::env::temp_dir().join(format!("jpeg-viewer-viewing-settings-{}.ini", unique));
    let mut settings = AppSettings::default();
    settings.single_instance_enabled = true;
    settings.drag_drop_folders_recursive = true;
    settings.view_padding_mode = "fine_tune".to_string();
    settings
        .view_padding_fine_tune
        .insert("cosmic".to_string(), [2.0, 4.0, 6.0, 8.0]);
    settings
        .view_padding_fine_tune
        .insert("third-party-theme".to_string(), [3.0, 5.0, 7.0, 9.0]);
    settings.view_padding_custom = [10.0, 20.0, 30.0, 40.0];
    settings.image_fit_mode = "all".to_string();
    settings.fit_window_to_image = true;
    settings.fit_window_limit = "custom".to_string();
    settings.window_default_monitor = "DISPLAY-2".to_string();
    settings.fit_window_monitor_offset = 72.0;
    settings.fit_window_min_width = 640.0;
    settings.fit_window_max_width = 1800.0;
    settings.fit_window_min_height = 512.0;
    settings.fit_window_max_height = 1200.0;
    settings.fit_window_preserve_aspect = false;
    settings.fit_window_center = false;

    SettingsManager::save_to_file(&path, &settings).unwrap();
    let mut error = None;
    let loaded = SettingsManager::load_from_file(&path, &mut error);
    assert!(error.is_none());
    assert!(loaded.single_instance_enabled);
    assert!(loaded.drag_drop_folders_recursive);
    assert_eq!(loaded.view_padding_mode, "fine_tune");
    assert_eq!(
        loaded.view_padding_fine_tune.get("cosmic"),
        Some(&[2.0, 4.0, 6.0, 8.0])
    );
    assert_eq!(
        loaded.view_padding_fine_tune.get("third-party-theme"),
        Some(&[3.0, 5.0, 7.0, 9.0])
    );
    assert_eq!(loaded.view_padding_custom, [10.0, 20.0, 30.0, 40.0]);
    assert_eq!(loaded.image_fit_mode, "all");
    assert!(loaded.fit_window_to_image);
    assert_eq!(loaded.fit_window_limit, "custom");
    assert_eq!(loaded.window_default_monitor, "DISPLAY-2");
    assert_eq!(loaded.fit_window_monitor_offset, 72.0);
    assert_eq!(loaded.fit_window_min_width, 640.0);
    assert_eq!(loaded.fit_window_max_width, 1800.0);
    assert_eq!(loaded.fit_window_min_height, 512.0);
    assert_eq!(loaded.fit_window_max_height, 1200.0);
    assert!(!loaded.fit_window_preserve_aspect);
    assert!(!loaded.fit_window_center);
    let _ = fs::remove_file(path);
}

#[test]
fn theme_corner_radius_overrides_round_trip_and_accept_theme_defaults() {
    let unique = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let path =
        std::env::temp_dir().join(format!("jpeg-viewer-corner-radius-settings-{}.ini", unique));
    let mut settings = AppSettings::default();
    settings.theme_corner_radius_subtle_override = Some(7);
    settings.theme_corner_radius_rounded_override = Some(18);

    SettingsManager::save_to_file(&path, &settings).unwrap();
    let mut error = None;
    let loaded = SettingsManager::load_from_file(&path, &mut error);
    assert!(error.is_none());
    assert_eq!(loaded.theme_corner_radius_subtle_override, Some(7));
    assert_eq!(loaded.theme_corner_radius_rounded_override, Some(18));

    fs::write(
        &path,
        "[Settings]\nschema_version=19\ntheme_corner_radius_square_override=22\ntheme_corner_radius_subtle_override=auto\ntheme_corner_radius_rounded_override=65\n",
    )
    .unwrap();
    let loaded = SettingsManager::load_from_file(&path, &mut error);
    assert_eq!(loaded.theme_corner_radius_subtle_override, None);
    assert_eq!(loaded.theme_corner_radius_rounded_override, None);
    let _ = fs::remove_file(path);
}

#[test]
fn settings_updates_are_debounced_and_unchanged_updates_stay_clean() {
    let unique = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let path = std::env::temp_dir().join(format!("jpeg-viewer-settings-debounce-{}.ini", unique));
    let mut manager = SettingsManager {
        path: path.clone(),
        settings: AppSettings::default(),
        last_error: None,
        dirty: false,
        dirty_since: None,
    };

    manager
        .update(|settings| settings.cache_radius = 9)
        .unwrap();
    assert!(manager.is_dirty());
    assert!(manager.time_until_save().is_some());
    assert!(manager.save_if_due().is_none());
    assert!(
        !path.exists(),
        "debounced updates must not write immediately"
    );

    // An update that does not change the serialized settings should not
    // restart the debounce timer or cause a needless rewrite.
    manager
        .update(|settings| settings.cache_radius = 9)
        .unwrap();
    assert!(manager.is_dirty());
    manager.dirty_since = Some(Instant::now() - Duration::from_secs(1));
    assert!(manager.save_if_due().is_some());
    assert!(!manager.is_dirty());
    assert!(path.exists());

    let _ = fs::remove_file(path);
}

#[test]
fn unchanged_settings_updates_do_not_mark_the_file_dirty() {
    let path = std::env::temp_dir().join(format!(
        "jpeg-viewer-settings-clean-{}.ini",
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    let mut manager = SettingsManager {
        path: path.clone(),
        settings: AppSettings::default(),
        last_error: None,
        dirty: false,
        dirty_since: None,
    };
    manager.update(|_| {}).unwrap();
    assert!(!manager.is_dirty());
    assert!(manager.time_until_save().is_none());
    assert!(!path.exists());
}

#[test]
fn legacy_native_padding_is_migrated_to_jpeg_viewer_theme_id() {
    let unique = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let path = std::env::temp_dir().join(format!("jpeg-viewer-legacy-padding-{}.ini", unique));
    fs::write(
        &path,
        "[Settings]\nschema_version=18\nview_padding_mode=fine_tune\nview_padding_fine_tune_native=7,8,9,10\n",
    )
    .unwrap();
    let mut error = None;
    let loaded = SettingsManager::load_from_file(&path, &mut error);
    assert!(error.is_none());
    assert_eq!(
        loaded.view_padding_fine_tune.get("jpeg-viewer"),
        Some(&[7.0, 8.0, 9.0, 10.0])
    );
    let _ = fs::remove_file(path);
}


#[test]
fn slideshow_navigation_visibility_preference_round_trips() {
    let unique = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let path = std::env::temp_dir().join(format!("jpeg-viewer-slideshow-nav-{unique}.ini"));
    let mut settings = AppSettings::default();
    settings.show_slideshow_navigation_buttons = false;
    SettingsManager::save_to_file(&path, &settings).unwrap();

    let mut error = None;
    let loaded = SettingsManager::load_from_file(&path, &mut error);
    assert!(error.is_none());
    assert!(!loaded.show_slideshow_navigation_buttons);
    let _ = fs::remove_file(path);
}

#[test]
fn old_map_theme_file_moves_into_settings() {
    let dir = std::env::temp_dir().join(format!("jv-map-theme-{:x}", rand::random::<u64>()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("map-theme.txt"), "2").unwrap();
    let mut manager = SettingsManager {
        path: dir.join("settings.ini"),
        settings: AppSettings::default(),
        last_error: None,
        dirty: false,
        dirty_since: None,
    };

    manager.import_map_theme();

    assert!(!dir.join("map-theme.txt").exists());
    let saved = std::fs::read_to_string(dir.join("settings.ini")).unwrap();
    assert!(saved.contains("map_theme=2"));
    std::fs::remove_dir_all(dir).unwrap();
}
