//! Versioned validation for the application-owned theme schema v1.

use std::collections::BTreeSet;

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

pub(crate) const VARIANT_TABLE_KEYS: &[&str] = &[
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

const COMMON_KEYS: &[&str] = &[
    "density",
    "corner_style",
    "window_corner_style",
    "button_style",
    "context_menu_style",
];

const PREFERENCE_KEYS: &[&str] = KNOWN_PREFERENCES;
const GEOMETRY_KEYS: &[&str] = &["density", "corner_style", "window_corner_style"];
const WINDOW_KEYS: &[&str] = &["border_style", "shadow_style"];
const TITLEBAR_KEYS: &[&str] = &["style", "corner_style", "caption_button_style", "colors"];
const DESKTOP_MENU_KEYS: &[&str] = &["style", "colors"];
const SIDEBAR_KEYS: &[&str] = &["background_source"];
const TOOLBAR_KEYS: &[&str] = &[
    "style",
    "corner_style",
    "border_style",
    "shadow_style",
    "colors",
];
const TABS_KEYS: &[&str] = &["style", "shape", "colors"];
const MASONRY_KEYS: &[&str] = &["style", "corner_style", "border_style"];
const WIDGET_KEYS: &[&str] = &[
    "border_style",
    "slider_style",
    "switch_style",
    "colors",
    "foregrounds",
];
const BUTTON_KEYS: &[&str] = &["style", "shape", "border_style", "colors"];
const CONTEXT_MENU_KEYS: &[&str] = &["style", "corner_style", "border_style", "colors"];
const SHADOW_KEYS: &[&str] = &["window", "popup"];
const SHADOW_COMPONENT_KEYS: &[&str] = &["offset_x", "offset_y", "blur", "spread", "color"];
const BEVEL_KEYS: &[&str] = &[
    "highlight_outer",
    "highlight_inner",
    "shadow_inner",
    "shadow_outer",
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
        .map(|table| validate_variant(table, "light", &capabilities, origin, &mut warnings))
        .transpose()?;
    let dark = optional_table(root, "dark", origin, "root")?
        .map(|table| validate_variant(table, "dark", &capabilities, origin, &mut warnings))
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
        .filter(|value| *value == 1)
        .ok_or_else(|| {
            ThemeError::validation(
                origin,
                "theme.schema_version",
                "only schema version 1 is supported",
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
            &["auto", "native", "cosmic", "gnome", "win98"][..],
        ),
        ("desktop_menu_bar", &["auto", "on", "off"][..]),
        ("navigation_auto_hide", &["auto", "on", "off"][..]),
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

fn validate_variant(
    table: &Table,
    variant_name: &str,
    capabilities: &super::ThemeCapabilities,
    origin: &str,
    warnings: &mut Vec<ThemeWarning>,
) -> Result<Table, ThemeError> {
    let where_base = variant_name.to_owned();
    check_keys(table, VARIANT_TABLE_KEYS, origin, &where_base)?;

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
        check_keys(
            geometry,
            GEOMETRY_KEYS,
            origin,
            &format!("{variant_name}.geometry"),
        )?;
        for (key, allowed) in [
            ("density", &["compact", "normal", "comfortable"][..]),
            ("corner_style", &["square", "subtle", "rounded", "pill"][..]),
            ("window_corner_style", &["square", "subtle", "rounded"][..]),
        ] {
            validate_enum_if_present(
                geometry,
                key,
                allowed,
                origin,
                &format!("{variant_name}.geometry"),
            )?;
        }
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

    if let Some(bevel) = optional_table(table, "bevel", origin, variant_name)? {
        check_colors(bevel, BEVEL_KEYS, origin, &format!("{variant_name}.bevel"))?;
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
                &["standard", "classic"],
                origin,
                &location,
            )?;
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
    fn rejects_non_v1_schema() {
        let value = parse(&MINIMAL.replace("schema_version = 1", "schema_version = 2"));
        assert!(validate_document(&value, "test").is_err());
    }
}
