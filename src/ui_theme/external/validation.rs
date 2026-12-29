//! Versioned validation for the application-owned theme schemas v1 and v2.

use std::collections::{BTreeMap, BTreeSet};

use toml::{Table, Value};

use super::ThemeError;

pub(crate) const TOP_LEVEL_KEYS: &[&str] = &[
    "theme",
    "capabilities",
    "preferences",
    "common",
    "light",
    "dark",
    "extensions",
];

pub(crate) const KNOWN_FEATURES: &[&str] = &[
    "custom_titlebar_styling",
    "desktop_menu_bar_styling",
    "window_transparency",
    "button_animations",
    "dialup_reveal",
];

pub(crate) const KNOWN_PREFERENCES: &[&str] = &[
    "main_ui_placement",
    "desktop_menu_bar",
    "navigation_auto_hide",
    "custom_titlebar_navigation",
    "dialup_reveal",
    "os_background_blur",
    "navigation_ui_show_metadata",
    "navigation_ui_show_image_counter",
    "show_side_navigation_buttons",
    "show_slideshow_navigation_buttons",
    "navigation_ui_show_fullscreen_button",
    "main_view_background_opacity",
    "workspace_tabs_in_titlebar",
    "center_custom_window_title",
    "native_window_rounding",
    "title_bar_color_mode",
    "button_animations",
];

pub(crate) const KNOWN_ASSET_CAPABILITIES: &[&str] = &["fonts", "icons", "textures"];

pub(crate) const COLOR_KEYS: &[&str] = &[
    "window",
    "panel",
    "surface",
    "surface_alt",
    "surface_sunken",
    "code_background",
    "text",
    "text_muted",
    "text_disabled",
    "border",
    "border_subtle",
    "border_strong",
    "accent",
    "accent_text",
    "selection",
    "selection_text",
    "focus",
    "link",
    "danger",
    "warning",
    "success",
];

const VARIANT_TABLE_KEYS_V1: &[&str] = &[
    "colors",
    "geometry",
    "windows",
    "titlebar",
    "desktop_menu_bar",
    "toolbar",
    "tabs",
    "masonry_dock",
    "sidebar",
    "bevel",
    "widgets",
    "buttons",
    "context_menus",
    "shadows",
    "fonts",
    "icons",
    "textures",
    "effects",
];
const VARIANT_TABLE_KEYS_V2: &[&str] = &[
    "colors",
    "geometry",
    "windows",
    "titlebar",
    "desktop_menu_bar",
    "toolbar",
    "tabs",
    "masonry_dock",
    "sidebar",
    "bevel",
    "widgets",
    "buttons",
    "context_menus",
    "menus",
    "shadows",
    "fonts",
    "icons",
    "textures",
    "effects",
];

const COMMON_KEYS: &[&str] = &[
    "density",
    "corner_style",
    "window_corner_style",
    "button_style",
    "context_menu_style",
];

const PREFERENCE_KEYS: &[&str] = KNOWN_PREFERENCES;
const GEOMETRY_KEYS_V1: &[&str] = &["density", "corner_style", "window_corner_style"];
const GEOMETRY_KEYS_V2: &[&str] = &[
    "density",
    "corner_style",
    "window_corner_style",
    "corner_radii",
    "image_viewport_padding",
    "fit_window_padding",
];
const CORNER_RADIUS_KEYS: &[&str] = &["square", "subtle", "rounded"];
const MAX_THEME_CORNER_RADIUS: i64 = 64;
const WINDOW_KEYS: &[&str] = &["border_style", "shadow_style"];
const TITLEBAR_KEYS: &[&str] = &[
    "style",
    "corner_style",
    "caption_button_style",
    "navigation_slot_width",
    "colors",
];
const DESKTOP_MENU_KEYS: &[&str] = &[
    "style",
    "horizontal_padding",
    "item_spacing",
    "compact_item_spacing",
    "button_padding_x",
    "compact_button_padding_x",
    "colors",
];
const SIDEBAR_KEYS: &[&str] = &["background_source"];
const TOOLBAR_KEYS: &[&str] = &[
    "style",
    "corner_style",
    "border_style",
    "shadow_style",
    "padding_x",
    "padding_y",
    "compact_padding_x",
    "compact_padding_y",
    "content_margin_x",
    "compact_content_margin_x",
    "slideshow_options_position",
    "colors",
];
const TABS_KEYS: &[&str] = &["style", "shape", "colors"];
const MASONRY_KEYS: &[&str] = &["style", "corner_style", "border_style"];
const WIDGET_KEYS: &[&str] = &[
    "border_style",
    "slider_style",
    "switch_style",
    "accent_hover_mix",
    "accent_pressed_mix",
    "colors",
    "foregrounds",
];
const BUTTON_KEYS: &[&str] = &["style", "shape", "border_style", "colors"];
const CONTEXT_MENU_KEYS: &[&str] = &["style", "corner_style", "border_style", "colors"];
const MENU_METRIC_KEYS: &[&str] = &[
    "item_min_height",
    "horizontal_padding",
    "item_spacing",
    "popup_margin",
    "submenu_gap",
    "icon_size",
    "icon_action_size",
    "border_stroke",
    "bevel_stroke",
    "separator_stroke",
];
const SHADOW_KEYS: &[&str] = &["window", "popup"];
const SHADOW_COMPONENT_KEYS: &[&str] = &["offset_x", "offset_y", "blur", "spread", "color"];
const BEVEL_KEYS: &[&str] = &[
    "highlight_outer",
    "highlight_inner",
    "shadow_inner",
    "shadow_outer",
    "stroke",
];
const FONT_KEYS: &[&str] = &[
    "ui_family",
    "monospace_family",
    "ui_regular",
    "ui_bold",
    "monospace",
    "emoji",
    "fallback_families",
];
const EFFECT_KEYS: &[&str] = &[
    "panel_opacity",
    "window_opacity",
    "popup_opacity",
    "toolbar_opacity",
    "toolbar_opacity_compact",
    "titlebar_opacity",
    "button_animation",
    "button_transition_ms",
];

const TITLEBAR_COLOR_KEYS: &[&str] = &[
    "background",
    "foreground",
    "border",
    "caption_hover",
    "caption_pressed",
    "caption_close_hover",
    "active_tab",
    "inactive_tab",
];
const DESKTOP_MENU_COLOR_KEYS: &[&str] = &[
    "background",
    "foreground",
    "border",
    "item_hover",
    "item_open",
    "disabled_foreground",
    "shortcut_foreground",
];
const TOOLBAR_COLOR_KEYS: &[&str] = &["background", "foreground", "border"];
const TAB_COLOR_KEYS: &[&str] = &[
    "strip_background",
    "active_background",
    "active_foreground",
    "inactive_background",
    "inactive_foreground",
    "hover_background",
    "border",
];
const WIDGET_COLOR_KEYS: &[&str] = &[
    "inactive",
    "hovered",
    "active",
    "open",
    "disabled",
    "slider_rail_border",
];
const BUTTON_COLOR_KEYS: &[&str] = &[
    "background",
    "foreground",
    "hovered_background",
    "pressed_background",
    "selected_background",
    "disabled_background",
    "disabled_foreground",
];
const CONTEXT_MENU_COLOR_KEYS: &[&str] = &[
    "background",
    "foreground",
    "border",
    "separator",
    "item_hover",
    "item_hover_foreground",
    "item_selected",
    "item_selected_foreground",
    "disabled_foreground",
    "shortcut_foreground",
];

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ThemeWarning {
    pub location: String,
    pub message: String,
}

#[derive(Debug, Clone)]
pub(crate) struct ValidatedTheme {
    pub metadata: super::ThemeMetadata,
    pub capabilities: super::ThemeCapabilities,
    pub preferences: Table,
    pub common: Table,
    pub light: Option<Table>,
    pub dark: Option<Table>,
    pub extensions: Table,
    pub warnings: Vec<ThemeWarning>,
}

pub(crate) fn validate_document(
    document: &Value,
    origin: &str,
) -> Result<ValidatedTheme, ThemeError> {
    let root = as_table(document, origin, "root")?;
    check_keys(root, TOP_LEVEL_KEYS, origin, "root")?;

    let metadata_table = required_table(root, "theme", origin, "root")?;
    let metadata = validate_metadata(metadata_table, origin)?;

    let mut warnings = Vec::new();
    let capabilities_table = optional_table(root, "capabilities", origin, "root")?;
    let capabilities = validate_capabilities(capabilities_table, origin, &mut warnings)?;

    let preferences = optional_table(root, "preferences", origin, "root")?
        .cloned()
        .unwrap_or_default();
    validate_preferences(&preferences, &capabilities, origin)?;

    let common = optional_table(root, "common", origin, "root")?
        .cloned()
        .unwrap_or_default();
    validate_common(&common, origin)?;

    let light = optional_table(root, "light", origin, "root")?
        .map(|table| {
            validate_variant(
                table,
                "light",
                metadata.schema_version,
                &capabilities,
                origin,
                &mut warnings,
            )
        })
        .transpose()?;
    let dark = optional_table(root, "dark", origin, "root")?
        .map(|table| {
            validate_variant(
                table,
                "dark",
                metadata.schema_version,
                &capabilities,
                origin,
                &mut warnings,
            )
        })
        .transpose()?;

    if light.is_none() && dark.is_none() {
        return Err(ThemeError::validation(
            origin,
            "root",
            "at least one of [light] or [dark] is required",
        ));
    }

    let extensions = optional_table(root, "extensions", origin, "root")?
        .cloned()
        .unwrap_or_default();

    Ok(ValidatedTheme {
        metadata,
        capabilities,
        preferences,
        common,
        light,
        dark,
        extensions,
        warnings,
    })
}

fn validate_metadata(table: &Table, origin: &str) -> Result<super::ThemeMetadata, ThemeError> {
    const KEYS: &[&str] = &[
        "id",
        "name",
        "author",
        "version",
        "schema_version",
        "description",
        "license",
        "homepage",
        "preview",
    ];
    check_keys(table, KEYS, origin, "theme")?;

    let id = required_string(table, "id", origin, "theme")?;
    if !valid_id(id) {
        return Err(ThemeError::validation(
            origin,
            "theme.id",
            "expected 1-64 lowercase ASCII letters, digits, '.', '_' or '-', starting with a letter or digit",
        ));
    }
    let name = required_string(table, "name", origin, "theme")?.to_owned();
    if name.trim().is_empty() {
        return Err(ThemeError::validation(
            origin,
            "theme.name",
            "must not be empty",
        ));
    }
    let version = required_string(table, "version", origin, "theme")?.to_owned();
    if semver::Version::parse(&version).is_err() {
        return Err(ThemeError::validation(
            origin,
            "theme.version",
            "must be a valid semantic version (for example 1.0.0)",
        ));
    }
    let schema_version = table
        .get("schema_version")
        .and_then(Value::as_integer)
        .filter(|value| matches!(*value, 1 | 2))
        .ok_or_else(|| {
            ThemeError::validation(
                origin,
                "theme.schema_version",
                "supported schema versions are 1 and 2",
            )
        })? as u32;

    Ok(super::ThemeMetadata {
        id: id.to_owned(),
        name,
        author: optional_string(table, "author", origin, "theme")?,
        version,
        schema_version,
        description: optional_string(table, "description", origin, "theme")?,
        license: optional_string(table, "license", origin, "theme")?,
        homepage: optional_string(table, "homepage", origin, "theme")?,
        preview: optional_string(table, "preview", origin, "theme")?,
    })
}

fn validate_capabilities(
    table: Option<&Table>,
    origin: &str,
    warnings: &mut Vec<ThemeWarning>,
) -> Result<super::ThemeCapabilities, ThemeError> {
    let Some(table) = table else {
        return Ok(super::ThemeCapabilities::default());
    };
    check_keys(
        table,
        &["features", "preferences", "assets"],
        origin,
        "capabilities",
    )?;

    let features = capability_list(table, "features", KNOWN_FEATURES, origin, warnings)?;
    let preferences = capability_list(table, "preferences", PREFERENCE_KEYS, origin, warnings)?;
    let assets = capability_list(table, "assets", KNOWN_ASSET_CAPABILITIES, origin, warnings)?;

    Ok(super::ThemeCapabilities {
        features,
        preferences,
        assets,
    })
}

fn capability_list(
    table: &Table,
    key: &str,
    known: &[&str],
    origin: &str,
    warnings: &mut Vec<ThemeWarning>,
) -> Result<BTreeSet<String>, ThemeError> {
    let Some(value) = table.get(key) else {
        return Ok(BTreeSet::new());
    };
    let values = value.as_array().ok_or_else(|| {
        ThemeError::validation(
            origin,
            format!("capabilities.{key}"),
            "must be an array of strings",
        )
    })?;

    let mut recognized = BTreeSet::new();
    for (index, value) in values.iter().enumerate() {
        let name = value.as_str().ok_or_else(|| {
            ThemeError::validation(
                origin,
                format!("capabilities.{key}[{index}]"),
                "must be a string",
            )
        })?;
        if known.contains(&name) {
            recognized.insert(name.to_owned());
        } else {
            warnings.push(ThemeWarning {
                location: format!("capabilities.{key}[{index}]"),
                message: format!("unsupported capability '{name}' is ignored"),
            });
        }
    }
    Ok(recognized)
}

fn validate_preferences(
    table: &Table,
    capabilities: &super::ThemeCapabilities,
    origin: &str,
) -> Result<(), ThemeError> {
    check_keys(table, PREFERENCE_KEYS, origin, "preferences")?;
    for key in table.keys() {
        if !capabilities.preferences.contains(key) {
            return Err(ThemeError::validation(
                origin,
                format!("preferences.{key}"),
                "preference must also be declared in capabilities.preferences",
            ));
        }
    }

    for (key, allowed) in [
        (
            "main_ui_placement",
            &[
                "auto",
                "native",
                "floating_bottom",
                "floating_top",
                "full_width_top",
                "cosmic",
                "gnome",
                "win98",
            ][..],
        ),
        ("desktop_menu_bar", &["auto", "on", "off"][..]),
        ("navigation_auto_hide", &["auto", "on", "off"][..]),
        (
            "title_bar_color_mode",
            &["system", "main_view", "main_color"][..],
        ),
    ] {
        if let Some(value) = table.get(key) {
            let value = value.as_str().ok_or_else(|| {
                ThemeError::validation(origin, format!("preferences.{key}"), "must be a string")
            })?;
            if !allowed.contains(&value) {
                return Err(ThemeError::validation(
                    origin,
                    format!("preferences.{key}"),
                    format!("unsupported value '{value}'"),
                ));
            }
        }
    }
    for key in [
        "custom_titlebar_navigation",
        "dialup_reveal",
        "os_background_blur",
        "navigation_ui_show_metadata",
        "navigation_ui_show_image_counter",
        "show_side_navigation_buttons",
        "show_slideshow_navigation_buttons",
        "navigation_ui_show_fullscreen_button",
        "workspace_tabs_in_titlebar",
        "center_custom_window_title",
        "native_window_rounding",
        "button_animations",
    ] {
        if let Some(value) = table.get(key) {
            if value.as_bool().is_none() {
                return Err(ThemeError::validation(
                    origin,
                    format!("preferences.{key}"),
                    "must be a boolean",
                ));
            }
        }
    }
    if let Some(value) = table.get("main_view_background_opacity") {
        let number = value
            .as_float()
            .or_else(|| value.as_integer().map(|number| number as f64));
        if !number.is_some_and(|number| number.is_finite() && (0.15..=1.0).contains(&number)) {
            return Err(ThemeError::validation(
                origin,
                "preferences.main_view_background_opacity",
                "must be a finite number between 0.15 and 1.0",
            ));
        }
        if !capabilities.features.contains("window_transparency") {
            return Err(ThemeError::validation(
                origin,
                "preferences.main_view_background_opacity",
                "requires capability 'window_transparency'",
            ));
        }
    }
    Ok(())
}

fn validate_common(table: &Table, origin: &str) -> Result<(), ThemeError> {
    check_keys(table, COMMON_KEYS, origin, "common")?;
    for (key, allowed) in [
        ("density", &["compact", "normal", "comfortable"][..]),
        ("corner_style", &["square", "subtle", "rounded", "pill"][..]),
        ("window_corner_style", &["square", "subtle", "rounded"][..]),
        (
            "button_style",
            &["standard", "flat", "outlined", "raised", "classic"][..],
        ),
        ("context_menu_style", &["standard", "flat", "classic"][..]),
    ] {
        validate_enum_if_present(table, key, allowed, origin, "common")?;
    }
    Ok(())
}

fn validate_corner_radii(table: &Table, origin: &str, path: &str) -> Result<(), ThemeError> {
    check_keys(table, CORNER_RADIUS_KEYS, origin, path)?;

    let mut values = BTreeMap::new();
    for key in CORNER_RADIUS_KEYS {
        let value = table.get(*key).and_then(Value::as_integer).ok_or_else(|| {
            ThemeError::validation(
                origin,
                format!("{path}.{key}"),
                "must be an integer between 0 and 64",
            )
        })?;
        if !(0..=MAX_THEME_CORNER_RADIUS).contains(&value) {
            return Err(ThemeError::validation(
                origin,
                format!("{path}.{key}"),
                "must be between 0 and 64",
            ));
        }
        values.insert(*key, value);
    }

    if values.get("square") != Some(&0) {
        return Err(ThemeError::validation(
            origin,
            format!("{path}.square"),
            "must be 0 because the square preset has no rounded corners",
        ));
    }
    if values.get("subtle") > values.get("rounded") {
        return Err(ThemeError::validation(
            origin,
            path,
            "subtle must not exceed rounded",
        ));
    }
    Ok(())
}

fn validate_variant(
    table: &Table,
    variant_name: &str,
    schema_version: u32,
    capabilities: &super::ThemeCapabilities,
    origin: &str,
    warnings: &mut Vec<ThemeWarning>,
) -> Result<Table, ThemeError> {
    let where_base = variant_name.to_owned();
    let allowed_variant_keys = if schema_version >= 2 {
        VARIANT_TABLE_KEYS_V2
    } else {
        VARIANT_TABLE_KEYS_V1
    };
    check_keys(table, allowed_variant_keys, origin, &where_base)?;

    let colors = required_table(table, "colors", origin, variant_name)?;
    check_colors(
        colors,
        COLOR_KEYS,
        origin,
        &format!("{variant_name}.colors"),
    )?;
    for key in ["window", "panel", "surface", "text", "accent"] {
        if !colors.contains_key(key) {
            return Err(ThemeError::validation(
                origin,
                format!("{variant_name}.colors"),
                format!("missing required color role '{key}'"),
            ));
        }
    }

    if let Some(geometry) = optional_table(table, "geometry", origin, variant_name)? {
        let geometry_keys = if schema_version >= 2 {
            GEOMETRY_KEYS_V2
        } else {
            GEOMETRY_KEYS_V1
        };
        check_keys(
            geometry,
            geometry_keys,
            origin,
            &format!("{variant_name}.geometry"),
        )?;
        for (key, allowed) in [
            ("density", &["compact", "normal", "comfortable"][..]),
            ("corner_style", &["square", "subtle", "rounded", "pill"][..]),
            ("window_corner_style", &["square", "subtle", "rounded"][..]),
            ("fit_window_padding", &["none", "top_only", "all"][..]),
        ] {
            validate_enum_if_present(
                geometry,
                key,
                allowed,
                origin,
                &format!("{variant_name}.geometry"),
            )?;
        }
        if schema_version >= 2 {
            let radii = required_table(
                geometry,
                "corner_radii",
                origin,
                &format!("{variant_name}.geometry"),
            )?;
            validate_corner_radii(
                radii,
                origin,
                &format!("{variant_name}.geometry.corner_radii"),
            )?;
            validate_numeric_quad(
                geometry,
                "image_viewport_padding",
                0.0,
                400.0,
                origin,
                &format!("{variant_name}.geometry"),
            )?;
        }
    } else if schema_version >= 2 {
        return Err(ThemeError::validation(
            origin,
            format!("{variant_name}.geometry"),
            "is required by schema version 2",
        ));
    }

    if let Some(windows) = optional_table(table, "windows", origin, variant_name)? {
        check_keys(
            windows,
            WINDOW_KEYS,
            origin,
            &format!("{variant_name}.windows"),
        )?;
        validate_enum_if_present(
            windows,
            "border_style",
            &["none", "solid", "beveled", "inherit"],
            origin,
            &format!("{variant_name}.windows"),
        )?;
        validate_enum_if_present(
            windows,
            "shadow_style",
            &["none", "soft", "raised", "system"],
            origin,
            &format!("{variant_name}.windows"),
        )?;
    }

    validate_component(
        table,
        "titlebar",
        TITLEBAR_KEYS,
        Some("custom_titlebar_styling"),
        capabilities,
        origin,
        variant_name,
        warnings,
    )?;
    validate_component(
        table,
        "desktop_menu_bar",
        DESKTOP_MENU_KEYS,
        Some("desktop_menu_bar_styling"),
        capabilities,
        origin,
        variant_name,
        warnings,
    )?;
    validate_component(
        table,
        "toolbar",
        TOOLBAR_KEYS,
        None,
        capabilities,
        origin,
        variant_name,
        warnings,
    )?;
    validate_component(
        table,
        "tabs",
        TABS_KEYS,
        None,
        capabilities,
        origin,
        variant_name,
        warnings,
    )?;
    validate_component(
        table,
        "masonry_dock",
        MASONRY_KEYS,
        None,
        capabilities,
        origin,
        variant_name,
        warnings,
    )?;
    validate_component(
        table,
        "sidebar",
        SIDEBAR_KEYS,
        None,
        capabilities,
        origin,
        variant_name,
        warnings,
    )?;
    validate_component(
        table,
        "widgets",
        WIDGET_KEYS,
        None,
        capabilities,
        origin,
        variant_name,
        warnings,
    )?;
    validate_component(
        table,
        "buttons",
        BUTTON_KEYS,
        None,
        capabilities,
        origin,
        variant_name,
        warnings,
    )?;
    validate_component(
        table,
        "context_menus",
        CONTEXT_MENU_KEYS,
        None,
        capabilities,
        origin,
        variant_name,
        warnings,
    )?;

    if let Some(menus) = optional_table(table, "menus", origin, variant_name)? {
        validate_menu_metrics(menus, origin, &format!("{variant_name}.menus"))?;
    }

    if let Some(bevel) = optional_table(table, "bevel", origin, variant_name)? {
        let location = format!("{variant_name}.bevel");
        check_keys(bevel, BEVEL_KEYS, origin, &location)?;
        for (key, value) in bevel {
            if key != "stroke" {
                validate_color_value(value, origin, &format!("{location}.{key}"))?;
            }
        }
        if let Some(value) = bevel.get("stroke") {
            let Some(number) = finite_number(value) else {
                return Err(ThemeError::validation(
                    origin,
                    format!("{location}.stroke"),
                    "must be a finite number between 0 and 8",
                ));
            };
            if !(0.0..=8.0).contains(&number) {
                return Err(ThemeError::validation(
                    origin,
                    format!("{location}.stroke"),
                    "must be between 0 and 8",
                ));
            }
        }
    }
    if let Some(shadows) = optional_table(table, "shadows", origin, variant_name)? {
        check_keys(
            shadows,
            SHADOW_KEYS,
            origin,
            &format!("{variant_name}.shadows"),
        )?;
        for (name, value) in shadows {
            let shadow = as_table(value, origin, &format!("{variant_name}.shadows.{name}"))?;
            check_keys(
                shadow,
                SHADOW_COMPONENT_KEYS,
                origin,
                &format!("{variant_name}.shadows.{name}"),
            )?;
            if let Some(color) = shadow.get("color") {
                validate_color_value(
                    color,
                    origin,
                    &format!("{variant_name}.shadows.{name}.color"),
                )?;
            }
            for key in ["offset_x", "offset_y", "blur", "spread"] {
                if let Some(value) = shadow.get(key) {
                    let number = finite_number(value).ok_or_else(|| {
                        ThemeError::validation(
                            origin,
                            format!("{variant_name}.shadows.{name}.{key}"),
                            "must be a finite number",
                        )
                    })?;
                    if matches!(key, "offset_x" | "offset_y") && number.abs() > 2048.0 {
                        return Err(ThemeError::validation(
                            origin,
                            format!("{variant_name}.shadows.{name}.{key}"),
                            "must be in [-2048, 2048]",
                        ));
                    }
                    if matches!(key, "blur" | "spread") && number < 0.0 {
                        return Err(ThemeError::validation(
                            origin,
                            format!("{variant_name}.shadows.{name}.{key}"),
                            "must be non-negative",
                        ));
                    }
                }
            }
        }
    }

    if let Some(fonts) = optional_table(table, "fonts", origin, variant_name)? {
        check_keys(fonts, FONT_KEYS, origin, &format!("{variant_name}.fonts"))?;
        for (key, value) in fonts {
            if key == "fallback_families" {
                validate_string_array(value, origin, &format!("{variant_name}.fonts.{key}"))?;
            } else {
                validate_string(value, origin, &format!("{variant_name}.fonts.{key}"))?;
            }
        }
    }

    validate_asset_table(
        table,
        "icons",
        "icons",
        capabilities,
        origin,
        variant_name,
        warnings,
    )?;
    validate_asset_table(
        table,
        "textures",
        "textures",
        capabilities,
        origin,
        variant_name,
        warnings,
    )?;

    if let Some(effects) = optional_table(table, "effects", origin, variant_name)? {
        check_keys(
            effects,
            EFFECT_KEYS,
            origin,
            &format!("{variant_name}.effects"),
        )?;
        let has_opacity = effects
            .keys()
            .any(|key| key.ends_with("_opacity") || key == "toolbar_opacity_compact");
        if has_opacity && !capabilities.features.contains("window_transparency") {
            return Err(ThemeError::validation(
                origin,
                format!("{variant_name}.effects"),
                "opacity values require capability 'window_transparency'",
            ));
        }
        for (key, value) in effects {
            if key.ends_with("_opacity") || key == "toolbar_opacity_compact" {
                let number = finite_number(value).ok_or_else(|| {
                    ThemeError::validation(
                        origin,
                        format!("{variant_name}.effects.{key}"),
                        "must be a finite number in [0, 1]",
                    )
                })?;
                if !(0.0..=1.0).contains(&number) {
                    return Err(ThemeError::validation(
                        origin,
                        format!("{variant_name}.effects.{key}"),
                        "must be in [0, 1]",
                    ));
                }
            }
        }
        validate_enum_if_present(
            effects,
            "button_animation",
            &["none", "subtle", "full"],
            origin,
            &format!("{variant_name}.effects"),
        )?;
        if let Some(value) = effects.get("button_transition_ms") {
            let number = value.as_integer().ok_or_else(|| {
                ThemeError::validation(
                    origin,
                    format!("{variant_name}.effects.button_transition_ms"),
                    "must be an integer in [0, 1000]",
                )
            })?;
            if !(0..=1000).contains(&number) {
                return Err(ThemeError::validation(
                    origin,
                    format!("{variant_name}.effects.button_transition_ms"),
                    "must be in [0, 1000]",
                ));
            }
        }
        if effects.contains_key("button_animation") || effects.contains_key("button_transition_ms")
        {
            if !capabilities.features.contains("button_animations") {
                return Err(ThemeError::validation(
                    origin,
                    format!("{variant_name}.effects"),
                    "button animation values require capability 'button_animations'",
                ));
            }
        }
    }

    // Any fonts/icons/textures tables carrying file paths require the matching
    // asset capability. Family-name-only font tables remain valid without it.
    if table.contains_key("fonts") {
        if let Some(fonts) = optional_table(table, "fonts", origin, variant_name)? {
            if ["ui_regular", "ui_bold", "monospace", "emoji"]
                .iter()
                .any(|key| fonts.contains_key(*key))
                && !capabilities.assets.contains("fonts")
            {
                return Err(ThemeError::validation(
                    origin,
                    format!("{variant_name}.fonts"),
                    "font files require capability 'fonts'",
                ));
            }
        }
    }

    Ok(table.clone())
}

fn validate_menu_metrics(table: &Table, origin: &str, location: &str) -> Result<(), ThemeError> {
    check_keys(table, MENU_METRIC_KEYS, origin, location)?;

    let numeric_ranges = [
        ("item_min_height", 1.0, 128.0),
        ("horizontal_padding", 0.0, 64.0),
        ("item_spacing", 0.0, 32.0),
        ("submenu_gap", 0.0, 32.0),
        ("icon_size", 1.0, 64.0),
        ("icon_action_size", 1.0, 128.0),
        ("border_stroke", 0.0, 8.0),
        ("bevel_stroke", 0.0, 8.0),
        ("separator_stroke", 0.0, 8.0),
    ];

    for (key, min, max) in numeric_ranges {
        let Some(value) = table.get(key) else {
            continue;
        };
        let Some(number) = finite_number(value) else {
            return Err(ThemeError::validation(
                origin,
                format!("{location}.{key}"),
                "must be a finite number",
            ));
        };
        if !(min..=max).contains(&number) {
            return Err(ThemeError::validation(
                origin,
                format!("{location}.{key}"),
                format!("must be between {min} and {max}"),
            ));
        }
    }

    if let Some(value) = table.get("popup_margin") {
        let Some(margin) = value.as_integer() else {
            return Err(ThemeError::validation(
                origin,
                format!("{location}.popup_margin"),
                "must be an integer between 0 and 32",
            ));
        };
        if !(0..=32).contains(&margin) {
            return Err(ThemeError::validation(
                origin,
                format!("{location}.popup_margin"),
                "must be between 0 and 32",
            ));
        }
    }

    // The icon-only action hitbox must not be smaller than the icon it contains.
    let icon_size = table
        .get("icon_size")
        .and_then(finite_number)
        .unwrap_or(16.0);
    let icon_action_size = table
        .get("icon_action_size")
        .and_then(finite_number)
        .unwrap_or(34.0);
    if icon_action_size < icon_size {
        return Err(ThemeError::validation(
            origin,
            location,
            "icon_action_size must be greater than or equal to icon_size",
        ));
    }

    Ok(())
}

fn validate_component(
    variant: &Table,
    name: &str,
    allowed: &[&str],
    required_feature: Option<&str>,
    capabilities: &super::ThemeCapabilities,
    origin: &str,
    variant_name: &str,
    _warnings: &mut Vec<ThemeWarning>,
) -> Result<(), ThemeError> {
    let Some(component) = optional_table(variant, name, origin, variant_name)? else {
        return Ok(());
    };
    let location = format!("{variant_name}.{name}");
    check_keys(component, allowed, origin, &location)?;
    if let Some(feature) = required_feature {
        if !capabilities.features.contains(feature) {
            return Err(ThemeError::validation(
                origin,
                &location,
                format!("requires capability '{feature}'"),
            ));
        }
    }

    match name {
        "titlebar" => {
            validate_enum_if_present(
                component,
                "style",
                &["standard", "flat", "classic"],
                origin,
                &location,
            )?;
            validate_enum_if_present(
                component,
                "corner_style",
                &["inherit", "square", "subtle", "rounded"],
                origin,
                &location,
            )?;
            validate_enum_if_present(
                component,
                "caption_button_style",
                &["integrated", "classic"],
                origin,
                &location,
            )?;
            validate_bounded_number(
                component,
                "navigation_slot_width",
                0.0,
                160.0,
                origin,
                &location,
            )?;
            validate_nested_colors(component, "colors", TITLEBAR_COLOR_KEYS, origin, &location)?;
        }
        "desktop_menu_bar" => {
            validate_enum_if_present(
                component,
                "style",
                &["standard", "flat", "classic"],
                origin,
                &location,
            )?;
            for key in [
                "horizontal_padding",
                "item_spacing",
                "compact_item_spacing",
                "button_padding_x",
                "compact_button_padding_x",
            ] {
                validate_bounded_number(component, key, 0.0, 40.0, origin, &location)?;
            }
            validate_nested_colors(
                component,
                "colors",
                DESKTOP_MENU_COLOR_KEYS,
                origin,
                &location,
            )?;
        }
        "toolbar" => {
            validate_enum_if_present(
                component,
                "style",
                &["floating", "flat", "classic"],
                origin,
                &location,
            )?;
            validate_enum_if_present(
                component,
                "corner_style",
                &["square", "subtle", "rounded", "pill"],
                origin,
                &location,
            )?;
            validate_enum_if_present(
                component,
                "border_style",
                &["none", "solid", "beveled", "inherit"],
                origin,
                &location,
            )?;
            validate_enum_if_present(
                component,
                "shadow_style",
                &["none", "soft", "raised", "system"],
                origin,
                &location,
            )?;
            for key in [
                "padding_x",
                "compact_padding_x",
                "content_margin_x",
                "compact_content_margin_x",
            ] {
                validate_bounded_number(component, key, 0.0, 40.0, origin, &location)?;
            }
            for key in ["padding_y", "compact_padding_y"] {
                validate_bounded_number(component, key, -8.0, 40.0, origin, &location)?;
            }
            validate_enum_if_present(
                component,
                "slideshow_options_position",
                &["before_primary", "after_primary"],
                origin,
                &location,
            )?;
            validate_nested_colors(component, "colors", TOOLBAR_COLOR_KEYS, origin, &location)?;
        }
        "tabs" => {
            validate_enum_if_present(
                component,
                "style",
                &["standard", "flat", "classic"],
                origin,
                &location,
            )?;
            validate_enum_if_present(
                component,
                "shape",
                &["inherit", "square", "subtle", "rounded"],
                origin,
                &location,
            )?;
            validate_nested_colors(component, "colors", TAB_COLOR_KEYS, origin, &location)?;
        }
        "masonry_dock" => {
            validate_enum_if_present(
                component,
                "style",
                &["floating", "classic"],
                origin,
                &location,
            )?;
            validate_enum_if_present(
                component,
                "corner_style",
                &["square", "subtle", "rounded"],
                origin,
                &location,
            )?;
            validate_enum_if_present(
                component,
                "border_style",
                &["none", "solid", "beveled", "inherit"],
                origin,
                &location,
            )?;
        }
        "sidebar" => validate_enum_if_present(
            component,
            "background_source",
            &["main_view", "panel"],
            origin,
            &location,
        )?,
        "widgets" => {
            validate_enum_if_present(
                component,
                "border_style",
                &["none", "solid", "beveled", "inherit"],
                origin,
                &location,
            )?;
            validate_enum_if_present(
                component,
                "slider_style",
                &["standard", "bordered", "classic"],
                origin,
                &location,
            )?;
            validate_enum_if_present(
                component,
                "switch_style",
                &["standard", "square", "classic", "japanese", "checkbox"],
                origin,
                &location,
            )?;
            validate_bounded_number(component, "accent_hover_mix", 0.0, 1.0, origin, &location)?;
            validate_bounded_number(component, "accent_pressed_mix", 0.0, 1.0, origin, &location)?;
            validate_nested_colors(component, "colors", WIDGET_COLOR_KEYS, origin, &location)?;
            validate_nested_colors(
                component,
                "foregrounds",
                &["inactive", "active", "open", "disabled"],
                origin,
                &location,
            )?;
        }
        "buttons" => {
            validate_enum_if_present(
                component,
                "style",
                &["standard", "flat", "outlined", "raised", "classic"],
                origin,
                &location,
            )?;
            validate_enum_if_present(
                component,
                "shape",
                &["inherit", "square", "subtle", "rounded", "pill"],
                origin,
                &location,
            )?;
            validate_enum_if_present(
                component,
                "border_style",
                &["none", "solid", "beveled", "inherit"],
                origin,
                &location,
            )?;
            validate_nested_colors(component, "colors", BUTTON_COLOR_KEYS, origin, &location)?;
        }
        "context_menus" => {
            validate_enum_if_present(
                component,
                "style",
                &["standard", "flat", "classic"],
                origin,
                &location,
            )?;
            validate_enum_if_present(
                component,
                "corner_style",
                &["inherit", "square", "subtle", "rounded"],
                origin,
                &location,
            )?;
            validate_enum_if_present(
                component,
                "border_style",
                &["none", "solid", "beveled", "inherit"],
                origin,
                &location,
            )?;
            validate_nested_colors(
                component,
                "colors",
                CONTEXT_MENU_COLOR_KEYS,
                origin,
                &location,
            )?;
        }
        _ => {}
    }
    Ok(())
}

fn validate_asset_table(
    variant: &Table,
    table_name: &str,
    capability: &str,
    capabilities: &super::ThemeCapabilities,
    origin: &str,
    variant_name: &str,
    warnings: &mut Vec<ThemeWarning>,
) -> Result<(), ThemeError> {
    let Some(table) = optional_table(variant, table_name, origin, variant_name)? else {
        return Ok(());
    };
    if !capabilities.assets.contains(capability) {
        return Err(ThemeError::validation(
            origin,
            format!("{variant_name}.{table_name}"),
            format!("requires asset capability '{capability}'"),
        ));
    }
    for (key, value) in table {
        validate_string(value, origin, &format!("{variant_name}.{table_name}.{key}"))?;
        if table_name == "icons" && !known_semantic_icon(key) {
            warnings.push(ThemeWarning {
                location: format!("{variant_name}.icons.{key}"),
                message: format!(
                    "unknown semantic icon '{key}' is ignored by this application version"
                ),
            });
        }
    }
    Ok(())
}

fn known_semantic_icon(name: &str) -> bool {
    // This is the stable v1 semantic icon vocabulary, not a list of framework
    // icon names. New application releases may add names without changing v1.
    matches!(
        name,
        "open"
            | "folder"
            | "close"
            | "save"
            | "settings"
            | "help"
            | "back"
            | "forward"
            | "play"
            | "pause"
            | "stop"
            | "next"
            | "previous"
            | "zoom_in"
            | "zoom_out"
            | "fit"
            | "maximize"
            | "minimize"
            | "restore"
            | "menu"
            | "search"
            | "refresh"
            | "favorite"
            | "compare"
            | "delete"
            | "copy"
            | "information"
            | "warning"
            | "error"
    )
}

fn validate_nested_colors(
    parent: &Table,
    name: &str,
    allowed: &[&str],
    origin: &str,
    parent_location: &str,
) -> Result<(), ThemeError> {
    if let Some(table) = optional_table(parent, name, origin, parent_location)? {
        check_colors(table, allowed, origin, &format!("{parent_location}.{name}"))?;
    }
    Ok(())
}

fn check_colors(
    table: &Table,
    allowed: &[&str],
    origin: &str,
    location: &str,
) -> Result<(), ThemeError> {
    check_keys(table, allowed, origin, location)?;
    for (key, value) in table {
        validate_color_value(value, origin, &format!("{location}.{key}"))?;
    }
    Ok(())
}

fn validate_color_value(value: &Value, origin: &str, location: &str) -> Result<(), ThemeError> {
    let text = value.as_str().ok_or_else(|| {
        ThemeError::validation(origin, location, "must be a #RRGGBB or #RRGGBBAA string")
    })?;
    let digits = text.strip_prefix('#').ok_or_else(|| {
        ThemeError::validation(
            origin,
            location,
            "must start with '#' and use hexadecimal RGB or RGBA",
        )
    })?;
    if !matches!(digits.len(), 6 | 8) || !digits.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return Err(ThemeError::validation(
            origin,
            location,
            "must be a #RRGGBB or #RRGGBBAA string",
        ));
    }
    Ok(())
}

fn validate_bounded_number(
    table: &Table,
    key: &str,
    min: f64,
    max: f64,
    origin: &str,
    location: &str,
) -> Result<(), ThemeError> {
    let Some(value) = table.get(key) else {
        return Ok(());
    };
    let number = finite_number(value).ok_or_else(|| {
        ThemeError::validation(
            origin,
            format!("{location}.{key}"),
            "must be a finite number",
        )
    })?;
    if !(min..=max).contains(&number) {
        return Err(ThemeError::validation(
            origin,
            format!("{location}.{key}"),
            format!("must be between {min} and {max}"),
        ));
    }
    Ok(())
}

fn validate_enum_if_present(
    table: &Table,
    key: &str,
    allowed: &[&str],
    origin: &str,
    location: &str,
) -> Result<(), ThemeError> {
    if let Some(value) = table.get(key) {
        let value = value.as_str().ok_or_else(|| {
            ThemeError::validation(origin, format!("{location}.{key}"), "must be a string")
        })?;
        if !allowed.contains(&value) {
            return Err(ThemeError::validation(
                origin,
                format!("{location}.{key}"),
                format!("unsupported value '{value}'"),
            ));
        }
    }
    Ok(())
}

fn validate_string(value: &Value, origin: &str, location: &str) -> Result<(), ThemeError> {
    if value.as_str().is_none() {
        return Err(ThemeError::validation(origin, location, "must be a string"));
    }
    Ok(())
}

fn validate_string_array(value: &Value, origin: &str, location: &str) -> Result<(), ThemeError> {
    let values = value
        .as_array()
        .ok_or_else(|| ThemeError::validation(origin, location, "must be an array of strings"))?;
    for (index, value) in values.iter().enumerate() {
        if value.as_str().is_none() {
            return Err(ThemeError::validation(
                origin,
                format!("{location}[{index}]"),
                "must be a string",
            ));
        }
    }
    Ok(())
}

fn as_table<'a>(value: &'a Value, origin: &str, location: &str) -> Result<&'a Table, ThemeError> {
    value
        .as_table()
        .ok_or_else(|| ThemeError::validation(origin, location, "must be a TOML table"))
}

fn required_table<'a>(
    table: &'a Table,
    key: &str,
    origin: &str,
    parent: &str,
) -> Result<&'a Table, ThemeError> {
    let value = table.get(key).ok_or_else(|| {
        ThemeError::validation(
            origin,
            format!("{parent}.{key}"),
            "required table is missing",
        )
    })?;
    as_table(value, origin, &format!("{parent}.{key}"))
}

fn optional_table<'a>(
    table: &'a Table,
    key: &str,
    origin: &str,
    parent: &str,
) -> Result<Option<&'a Table>, ThemeError> {
    table
        .get(key)
        .map(|value| as_table(value, origin, &format!("{parent}.{key}")))
        .transpose()
}

fn required_string<'a>(
    table: &'a Table,
    key: &str,
    origin: &str,
    parent: &str,
) -> Result<&'a str, ThemeError> {
    table.get(key).and_then(Value::as_str).ok_or_else(|| {
        ThemeError::validation(
            origin,
            format!("{parent}.{key}"),
            "required non-empty string is missing",
        )
    })
}

fn optional_string(
    table: &Table,
    key: &str,
    origin: &str,
    parent: &str,
) -> Result<Option<String>, ThemeError> {
    table
        .get(key)
        .map(|value| {
            value.as_str().map(ToOwned::to_owned).ok_or_else(|| {
                ThemeError::validation(origin, format!("{parent}.{key}"), "must be a string")
            })
        })
        .transpose()
}

fn check_keys(
    table: &Table,
    allowed: &[&str],
    origin: &str,
    location: &str,
) -> Result<(), ThemeError> {
    let unknown: Vec<_> = table
        .keys()
        .filter(|key| !allowed.contains(&key.as_str()))
        .cloned()
        .collect();
    if !unknown.is_empty() {
        return Err(ThemeError::validation(
            origin,
            location,
            format!("unknown key(s): {}", unknown.join(", ")),
        ));
    }
    Ok(())
}

fn valid_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 64
        && id.bytes().enumerate().all(|(index, byte)| {
            byte.is_ascii_lowercase()
                || byte.is_ascii_digit()
                || (index > 0 && matches!(byte, b'.' | b'_' | b'-'))
        })
        && id
            .bytes()
            .next()
            .is_some_and(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit())
}

fn validate_numeric_quad(
    table: &Table,
    key: &str,
    min: f64,
    max: f64,
    origin: &str,
    location: &str,
) -> Result<(), ThemeError> {
    let Some(value) = table.get(key) else {
        return Ok(());
    };
    let Some(values) = value.as_array() else {
        return Err(ThemeError::validation(
            origin,
            format!("{location}.{key}"),
            "must be an array of exactly four numbers in top, right, bottom, left order",
        ));
    };
    if values.len() != 4
        || values
            .iter()
            .any(|value| finite_number(value).is_none_or(|number| number < min || number > max))
    {
        return Err(ThemeError::validation(
            origin,
            format!("{location}.{key}"),
            format!("must contain exactly four finite numbers between {min} and {max}"),
        ));
    }
    Ok(())
}

fn finite_number(value: &Value) -> Option<f64> {
    if let Some(number) = value.as_float() {
        number.is_finite().then_some(number)
    } else {
        value.as_integer().map(|number| number as f64)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(source: &str) -> Value {
        toml::from_str(source).expect("test TOML must parse")
    }

    fn minimal_v2_with_geometry() -> String {
        format!(
            "{}\n[light.geometry.corner_radii]\nsquare = 0\nsubtle = 4\nrounded = 10\n",
            MINIMAL.replace("schema_version = 1", "schema_version = 2")
        )
    }

    const MINIMAL: &str = r##"
[theme]
id = "test-theme"
name = "Test Theme"
version = "1.0.0"
schema_version = 1

[light.colors]
window = "#FFFFFF"
panel = "#F0F0F0"
surface = "#FFFFFF"
text = "#111111"
accent = "#00857B"
"##;

    #[test]
    fn accepts_minimal_light_theme_and_defaults_optional_tables() {
        let value = parse(MINIMAL);
        let valid = validate_document(&value, "test").expect("valid minimal theme");
        assert_eq!(valid.metadata.id, "test-theme");
        assert!(valid.light.is_some());
        assert!(valid.dark.is_none());
    }

    #[test]
    fn rejects_unknown_top_level_keys() {
        let value = parse(&format!("{MINIMAL}\n[unexpected]\nvalue = true\n"));
        assert!(validate_document(&value, "test").is_err());
    }

    #[test]
    fn rejects_preference_not_declared_as_capability() {
        let value = parse(&format!(
            "{MINIMAL}\n[preferences]\nos_background_blur = true\n"
        ));
        assert!(validate_document(&value, "test").is_err());
    }

    #[test]
    fn rejects_invalid_required_color() {
        let value = parse(&MINIMAL.replace("#FFFFFF", "white"));
        assert!(validate_document(&value, "test").is_err());
    }

    #[test]
    fn rejects_opacity_without_transparency_capability() {
        let source = format!("{MINIMAL}\n[light.effects]\npanel_opacity = 0.8\n");
        let value = parse(&source);
        let error =
            validate_document(&value, "test").expect_err("opacity needs transparency capability");
        assert!(error.to_string().contains("window_transparency"));
    }

    #[test]
    fn accepts_button_animation_without_transparency_capability() {
        let source = format!(
            "{MINIMAL}\n[capabilities]\nfeatures = [\"button_animations\"]\n[light.effects]\nbutton_animation = \"subtle\"\nbutton_transition_ms = 120\n"
        );
        let value = parse(&source);
        validate_document(&value, "test")
            .expect("button animation is independent from window transparency");
    }

    #[test]
    fn rejects_button_animation_without_animation_capability() {
        let source = format!("{MINIMAL}\n[light.effects]\nbutton_animation = \"subtle\"\n");
        let value = parse(&source);
        let error = validate_document(&value, "test").expect_err("animation needs its capability");
        assert!(error.to_string().contains("button_animations"));
    }

    #[test]
    fn accepts_schema_v2_with_complete_corner_radii() {
        let source = format!(
            "{}\n[light.geometry]\ndensity = \"normal\"\ncorner_style = \"rounded\"\nwindow_corner_style = \"rounded\"\n[light.geometry.corner_radii]\nsquare = 0\nsubtle = 5\nrounded = 12\n",
            MINIMAL.replace("schema_version = 1", "schema_version = 2")
        );
        let value = parse(&source);
        validate_document(&value, "test").expect("valid schema-v2 geometry should validate");
    }

    #[test]
    fn rejects_schema_v2_without_all_corner_radii() {
        let source = format!(
            "{}\n[light.geometry]\n[light.geometry.corner_radii]\nsquare = 0\nsubtle = 4\n",
            MINIMAL.replace("schema_version = 1", "schema_version = 2")
        );
        let value = parse(&source);
        let error = validate_document(&value, "test")
            .expect_err("schema v2 must define all three semantic radii");
        assert!(error.to_string().contains("rounded"));
    }

    #[test]
    fn rejects_invalid_corner_radius_values() {
        let source = format!(
            "{}\n[light.geometry]\n[light.geometry.corner_radii]\nsquare = 1\nsubtle = 4\nrounded = 10\n",
            MINIMAL.replace("schema_version = 1", "schema_version = 2")
        );
        let value = parse(&source);
        let error =
            validate_document(&value, "test").expect_err("square radius must remain exactly zero");
        assert!(error.to_string().contains("square"));
    }

    #[test]
    fn rejects_subtle_radius_larger_than_rounded() {
        let source = format!(
            "{}\n[light.geometry]\n[light.geometry.corner_radii]\nsquare = 0\nsubtle = 12\nrounded = 10\n",
            MINIMAL.replace("schema_version = 1", "schema_version = 2")
        );
        let value = parse(&source);
        let error = validate_document(&value, "test")
            .expect_err("subtle radius must not exceed rounded radius");
        assert!(error.to_string().contains("subtle must not exceed rounded"));
    }

    #[test]
    fn rejects_out_of_range_corner_radius() {
        let source = format!(
            "{}\n[light.geometry]\n[light.geometry.corner_radii]\nsquare = 0\nsubtle = 4\nrounded = 65\n",
            MINIMAL.replace("schema_version = 1", "schema_version = 2")
        );
        let value = parse(&source);
        let error = validate_document(&value, "test")
            .expect_err("corner radius must remain within the supported range");
        assert!(error.to_string().contains("between 0 and 64"));
    }

    #[test]
    fn accepts_theme_bevel_stroke_alongside_bevel_colors() {
        let source = format!(
            "{}\n[light.bevel]\nstroke = 1.75\nhighlight_outer = \"#FFFFFF\"\nhighlight_inner = \"#DFDFDF\"\nshadow_inner = \"#808080\"\nshadow_outer = \"#000000\"\n",
            minimal_v2_with_geometry()
        );
        let value = parse(&source);
        validate_document(&value, "test").expect("theme bevel stroke should validate");
    }

    #[test]
    fn rejects_invalid_theme_bevel_stroke() {
        for value in ["-0.1", "8.1", "nan", "\"thick\""] {
            let source = format!(
                "{}\n[light.bevel]\nstroke = {}\nhighlight_outer = \"#FFFFFF\"\nhighlight_inner = \"#DFDFDF\"\nshadow_inner = \"#808080\"\nshadow_outer = \"#000000\"\n",
                minimal_v2_with_geometry(),
                value
            );
            let parsed = toml::from_str::<Value>(&source);
            let Ok(parsed) = parsed else { continue };
            let error = validate_document(&parsed, "test")
                .expect_err("invalid bevel stroke must be rejected");
            assert!(error.to_string().contains("bevel.stroke"));
        }
    }

    #[test]
    fn schema_v2_accepts_and_validates_image_viewport_geometry() {
        let source = minimal_v2_with_geometry().replace(
            "[light.geometry.corner_radii]",
            "[light.geometry]\nimage_viewport_padding = [4.0, 8.0, 12.0, 16.0]\nfit_window_padding = \"top_only\"\n\n[light.geometry.corner_radii]",
        );
        let parsed = parse(&source);
        validate_document(&parsed, "viewport-test").expect("valid viewport geometry should pass");

        let invalid = source.replace("[4.0, 8.0, 12.0, 16.0]", "[4.0, 8.0, -1.0, 16.0]");
        let parsed = parse(&invalid);
        assert!(validate_document(&parsed, "viewport-test").is_err());

        let wrong_length = source.replace("[4.0, 8.0, 12.0, 16.0]", "[4.0, 8.0, 12.0]");
        let parsed = parse(&wrong_length);
        assert!(validate_document(&parsed, "viewport-test").is_err());
    }

    #[test]
    fn schema_v1_keeps_its_original_variant_key_allowlist() {
        let source = format!("{}\n[light.menus]\nitem_min_height = 24.0\n", MINIMAL);
        let parsed = parse(&source);
        let error = validate_document(&parsed, "test")
            .expect_err("schema v1 must not accept schema-v2 menu geometry");
        assert!(error.to_string().contains("menus"));
    }

    #[test]
    fn accepts_theme_owned_menu_metrics() {
        let source = format!(
            "{}\n[light.geometry.corner_radii]\nsquare = 0\nsubtle = 4\nrounded = 10\n[light.menus]\nitem_min_height = 28.0\nhorizontal_padding = 10.0\nitem_spacing = 1.5\npopup_margin = 7\nsubmenu_gap = 3.0\nicon_size = 18.0\nicon_action_size = 36.0\nborder_stroke = 1.5\nbevel_stroke = 2.0\nseparator_stroke = 0.75\n",
            MINIMAL.replace("schema_version = 1", "schema_version = 2")
        );
        let value = parse(&source);
        validate_document(&value, "test").expect("valid menu metrics should validate");
    }

    #[test]
    fn accepts_partial_menu_metrics_for_compatibility() {
        let source = format!(
            "{}\n[light.menus]\nitem_min_height = 26.0\n",
            minimal_v2_with_geometry()
        );
        let value = parse(&source);
        validate_document(&value, "test")
            .expect("a partial menu table should retain documented defaults for omitted values");
    }

    #[test]
    fn rejects_unknown_menu_metric_keys() {
        let source = format!(
            "{}\n[light.menus]\nitem_min_height = 24.0\nunknown = 1.0\n",
            minimal_v2_with_geometry()
        );
        let value = parse(&source);
        let error = validate_document(&value, "test").expect_err("unknown menu keys must fail");
        assert!(error.to_string().contains("unknown"));
    }

    #[test]
    fn rejects_invalid_menu_metric_ranges_and_types() {
        for (key, value) in [
            ("item_min_height", "0.0"),
            ("horizontal_padding", "65.0"),
            ("item_spacing", "-1.0"),
            ("popup_margin", "1.5"),
            ("submenu_gap", "33.0"),
            ("icon_size", "65.0"),
            ("icon_action_size", "129.0"),
            ("border_stroke", "9.0"),
            ("bevel_stroke", "-0.1"),
            ("separator_stroke", "9.0"),
        ] {
            let source = format!(
                "{}\n[light.menus]\n{key} = {value}\n",
                minimal_v2_with_geometry()
            );
            let parsed = parse(&source);
            assert!(
                validate_document(&parsed, "test").is_err(),
                "{key} = {value} should fail"
            );
        }
    }

    #[test]
    fn rejects_icon_action_smaller_than_icon() {
        let source = format!(
            "{}\n[light.menus]\nicon_size = 24.0\nicon_action_size = 20.0\n",
            minimal_v2_with_geometry()
        );
        let parsed = parse(&source);
        let error =
            validate_document(&parsed, "test").expect_err("icon action must contain its icon");
        assert!(error.to_string().contains("icon_action_size"));
    }

    #[test]
    fn rejects_unsupported_schema_versions() {
        for version in [0, 3] {
            let source =
                MINIMAL.replace("schema_version = 1", &format!("schema_version = {version}"));
            let value = parse(&source);
            assert!(validate_document(&value, "test").is_err());
        }
    }
}
