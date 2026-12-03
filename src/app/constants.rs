pub const ARCHIVE_EXT: &[&str] = &["zip", "7z", "rar"];

/// Maximum tile size that this application will generate.
pub const MAX_TILE_SIZE: u32 = 16384;

/// Button global size
pub const BTN_GSIZE: f32 = 25.0;

/// Icon rasterization size, a bit higher than global button size to be sharper at higher dpi
pub const ICON_RASTER_SIZE: u32 = 30;

// Shared ordinary-button sizing policy. Theme files control visual appearance;
// these application-owned values control physical sizing.
pub const BTN_STANDARD_HEIGHT_MULTIPLIER: f32 = 1.0;
pub const BTN_COMPACT_HEIGHT_MULTIPLIER: f32 = 0.84;
pub const BTN_COMPACT_PADDING_MULTIPLIER: f32 = 0.75;
pub const BTN_TOUCH_TARGET_MULTIPLIER: f32 = 1.0;
pub const BTN_ICON_SIZE_MULTIPLIER: f32 = 0.68;
pub const BTN_HOME_SHORTCUT_ICON_SIZE_MULTIPLIER: f32 = 1.1;
pub const BTN_ICON_ONLY_WIDTH_MULTIPLIER: f32 = 1.25;
pub const BTN_COMPACT_ICON_ONLY_WIDTH_MULTIPLIER: f32 = 1.0;
pub const BTN_HOME_SHORTCUT_WIDTH_MULTIPLIER: f32 = 6.0;
pub const BTN_HOME_SHORTCUT_HEIGHT_MULTIPLIER: f32 = 1.5;
pub const BTN_EDIT_ACTION_MIN_WIDTH_MULTIPLIER: f32 = 64.0 / BTN_GSIZE;
pub const BTN_EDIT_ACTION_HEIGHT_MULTIPLIER: f32 = 28.0 / BTN_GSIZE;
pub const BTN_EDIT_ICON_ONLY_SIZE: f32 = 26.0;
pub const BTN_SETTINGS_COPY_MIN_WIDTH: f32 = 112.0;
pub const BTN_SETTINGS_COPY_MAX_WIDTH: f32 = 160.0;
pub const BTN_SETTINGS_COPY_HEIGHT_MULTIPLIER: f32 = 28.0 / BTN_GSIZE;
pub const BTN_SETTINGS_ACTION_ICON_SIZE: f32 = 16.0;
pub const BTN_SETTINGS_ACTION_ICON_LABEL_GAP: f32 = 7.0;
pub const BTN_SETTINGS_ACTION_HORIZONTAL_PADDING: f32 = 20.0;
pub const BTN_SETTINGS_ACTION_MIN_HEIGHT: f32 = 32.0;
pub const BTN_METADATA_MIN_WIDTH: f32 = 28.0;
pub const BTN_METADATA_HEIGHT: f32 = 28.0;
