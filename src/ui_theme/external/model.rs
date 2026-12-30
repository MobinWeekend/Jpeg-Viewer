//! Application-owned model for externally defined JPEG Viewer themes.
//!
//! This module deliberately has no dependency on `egui`. The stored TOML values
//! describe the application theme schema and are translated by a later adapter.

use std::collections::BTreeSet;
use std::path::PathBuf;
use std::sync::Arc;

use toml::{Table, Value};

use super::ThemeError;
use super::assets::ThemeAssets;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ThemeMode {
    Light,
    Dark,
}

impl ThemeMode {
    pub(crate) const fn table_name(self) -> &'static str {
        match self {
            Self::Light => "light",
            Self::Dark => "dark",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ThemeMetadata {
    pub id: String,
    pub name: String,
    pub author: Option<String>,
    pub version: String,
    pub schema_version: u32,
    pub description: Option<String>,
    pub license: Option<String>,
    pub homepage: Option<String>,
    pub preview: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ThemeCapabilities {
    pub features: BTreeSet<String>,
    pub preferences: BTreeSet<String>,
    pub assets: BTreeSet<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ThemeOrigin {
    File(PathBuf),
    Embedded(&'static str),
}

impl ThemeOrigin {
    pub fn label(&self) -> String {
        match self {
            Self::File(path) => path.display().to_string(),
            Self::Embedded(name) => format!("embedded theme '{name}'"),
        }
    }
}

#[derive(Debug, Clone)]
pub struct ThemeVariant {
    /// Validated application-level theme tables for this appearance variant.
    /// Values are TOML data, never framework structs or executable content.
    pub(crate) data: Table,
}

#[derive(Debug, Clone)]
pub struct ThemeDefinition {
    pub metadata: ThemeMetadata,
    pub capabilities: ThemeCapabilities,
    /// Optional non-binding feature defaults from `[preferences]`.
    pub preferences: Table,
    /// Variant-independent semantic defaults from `[common]`.
    pub common: Table,
    pub light: Option<ThemeVariant>,
    pub dark: Option<ThemeVariant>,
    /// Opaque, non-executable metadata retained from `[extensions]` for
    /// forward-compatible theme tooling. The current renderer does not inspect it.
    #[allow(dead_code)]
    pub extensions: Table,
    pub assets: Arc<ThemeAssets>,
    pub origin: ThemeOrigin,
}

impl ThemeDefinition {
    pub fn supports(&self, mode: ThemeMode) -> bool {
        match mode {
            ThemeMode::Light => self.light.is_some(),
            ThemeMode::Dark => self.dark.is_some(),
        }
    }

    pub fn resolve_variant(&self, mode: ThemeMode) -> Result<ResolvedThemeVariant, ThemeError> {
        let source = match mode {
            ThemeMode::Light => self.light.as_ref(),
            ThemeMode::Dark => self.dark.as_ref(),
        }
        .ok_or_else(|| ThemeError::MissingVariant {
            id: self.metadata.id.clone(),
            variant: mode.table_name().to_owned(),
        })?;

        let mut data = source.data.clone();
        apply_common_defaults(&mut data, &self.common);
        apply_schema_defaults(&mut data);

        Ok(ResolvedThemeVariant {
            theme_id: self.metadata.id.clone(),
            theme_name: self.metadata.name.clone(),
            mode,
            capabilities: self.capabilities.clone(),
            data,
            assets: Arc::clone(&self.assets),
        })
    }
}

/// Tokens that decide sizes and positions, as opposed to colors, borders,
/// corners, fonts and other styling.
const LAYOUT_TOKENS: &[(&str, &[&str])] = &[
    (
        "geometry",
        &["density", "image_viewport_padding", "fit_window_padding"],
    ),
    ("titlebar", &["navigation_slot_width"]),
    (
        "desktop_menu_bar",
        &[
            "horizontal_padding",
            "item_spacing",
            "compact_item_spacing",
            "button_padding_x",
            "compact_button_padding_x",
        ],
    ),
    (
        "toolbar",
        &[
            "padding_x",
            "padding_y",
            "compact_padding_x",
            "compact_padding_y",
            "content_margin_x",
            "compact_content_margin_x",
            "slideshow_options_position",
        ],
    ),
    (
        "menus",
        &[
            "item_min_height",
            "horizontal_padding",
            "item_spacing",
            "popup_margin",
            "submenu_gap",
            "icon_size",
            "icon_action_size",
        ],
    ),
];

impl ResolvedThemeVariant {
    /// This theme's styling with the sizes and positions of `layout`.
    pub fn with_layout_of(&self, layout: &Self) -> Self {
        let mut merged = self.clone();
        for (section, keys) in LAYOUT_TOKENS {
            let source = layout.data.get(*section).and_then(Value::as_table);
            let target = merged
                .data
                .entry((*section).to_owned())
                .or_insert_with(|| Value::Table(Table::new()));
            let Some(target) = target.as_table_mut() else {
                continue;
            };
            for key in *keys {
                match source.and_then(|table| table.get(*key)) {
                    Some(value) => {
                        target.insert((*key).to_owned(), value.clone());
                    }
                    None => {
                        target.remove(*key);
                    }
                }
            }
        }
        merged
    }
}

/// Fully resolved, immutable data for one appearance mode.
///
/// The application may keep this behind an `Arc` and swap it atomically when a
/// prepared selection is committed. Parsing and asset reads have already ended.
#[derive(Debug, Clone)]
pub struct ResolvedThemeVariant {
    pub theme_id: String,
    /// Human-readable name kept with the resolved snapshot for diagnostics and
    /// future theme-aware surfaces that do not hold the registry metadata.
    #[allow(dead_code)]
    pub theme_name: String,
    pub mode: ThemeMode,
    /// Validated feature and asset capabilities from the source definition.
    pub capabilities: ThemeCapabilities,
    pub(crate) data: Table,
    pub assets: Arc<ThemeAssets>,
}

impl ResolvedThemeVariant {
    /// Borrow a named top-level table such as `colors`, `buttons`, or `toolbar`.
    pub fn table(&self, name: &str) -> Option<&Table> {
        self.data.get(name).and_then(Value::as_table)
    }

    /// Borrow a string value from a named table.
    pub fn string(&self, table: &str, key: &str) -> Option<&str> {
        self.table(table)?.get(key)?.as_str()
    }

    /// Borrow a numeric value from a named table.
    pub fn number(&self, table: &str, key: &str) -> Option<f64> {
        self.table(table)?.get(key)?.as_float().or_else(|| {
            self.table(table)?
                .get(key)?
                .as_integer()
                .map(|value| value as f64)
        })
    }
}

fn apply_common_defaults(target: &mut Table, common: &Table) {
    let mut geometry = target
        .get("geometry")
        .and_then(Value::as_table)
        .cloned()
        .unwrap_or_default();

    for key in ["density", "corner_style", "window_corner_style"] {
        if !geometry.contains_key(key) {
            if let Some(value) = common.get(key) {
                geometry.insert(key.to_owned(), value.clone());
            }
        }
    }
    target.insert("geometry".to_owned(), Value::Table(geometry));

    let mut buttons = target
        .get("buttons")
        .and_then(Value::as_table)
        .cloned()
        .unwrap_or_default();
    if !buttons.contains_key("style") {
        if let Some(value) = common.get("button_style") {
            buttons.insert("style".to_owned(), value.clone());
        }
    }
    target.insert("buttons".to_owned(), Value::Table(buttons));

    let mut context_menus = target
        .get("context_menus")
        .and_then(Value::as_table)
        .cloned()
        .unwrap_or_default();
    if !context_menus.contains_key("style") {
        if let Some(value) = common.get("context_menu_style") {
            context_menus.insert("style".to_owned(), value.clone());
        }
    }
    target.insert("context_menus".to_owned(), Value::Table(context_menus));
}

fn apply_schema_defaults(target: &mut Table) {
    // These are neutral schema defaults, not a second copy of JPEG Viewer's
    // former native profile. The bundled native appearance remains in TOML.
    let mut geometry = target
        .get("geometry")
        .and_then(Value::as_table)
        .cloned()
        .unwrap_or_default();
    geometry
        .entry("density".to_owned())
        .or_insert_with(|| Value::String("normal".to_owned()));
    geometry
        .entry("corner_style".to_owned())
        .or_insert_with(|| Value::String("rounded".to_owned()));
    geometry
        .entry("window_corner_style".to_owned())
        .or_insert_with(|| Value::String("rounded".to_owned()));

    // Schema-v1 themes predate theme-owned numeric corner radii. Populate the
    // documented compatibility defaults during normalization so the adapter
    // always receives a complete radius set without consulting app constants.
    let mut corner_radii = geometry
        .get("corner_radii")
        .and_then(Value::as_table)
        .cloned()
        .unwrap_or_default();
    for (key, value) in [("square", 0), ("subtle", 4), ("rounded", 10)] {
        corner_radii
            .entry(key.to_owned())
            .or_insert_with(|| Value::Integer(value));
    }
    geometry.insert("corner_radii".to_owned(), Value::Table(corner_radii));
    geometry
        .entry("image_viewport_padding".to_owned())
        .or_insert_with(|| Value::Array((0..4).map(|_| Value::Float(0.0)).collect()));
    geometry
        .entry("fit_window_padding".to_owned())
        .or_insert_with(|| Value::String("none".to_owned()));
    target.insert("geometry".to_owned(), Value::Table(geometry));

    let mut buttons = target
        .get("buttons")
        .and_then(Value::as_table)
        .cloned()
        .unwrap_or_default();
    buttons
        .entry("style".to_owned())
        .or_insert_with(|| Value::String("standard".to_owned()));
    target.insert("buttons".to_owned(), Value::Table(buttons));

    let mut context_menus = target
        .get("context_menus")
        .and_then(Value::as_table)
        .cloned()
        .unwrap_or_default();
    context_menus
        .entry("style".to_owned())
        .or_insert_with(|| Value::String("standard".to_owned()));
    target.insert("context_menus".to_owned(), Value::Table(context_menus));

    // Compatibility defaults for theme variants created before menu geometry
    // became theme-configurable. The renderer consumes this normalized table
    // and never reads application-wide menu constants.
    let mut menus = target
        .get("menus")
        .and_then(Value::as_table)
        .cloned()
        .unwrap_or_default();
    for (key, value) in [
        ("item_min_height", Value::Float(24.0)),
        ("horizontal_padding", Value::Float(8.0)),
        ("item_spacing", Value::Float(0.0)),
        ("popup_margin", Value::Integer(5)),
        ("submenu_gap", Value::Float(2.0)),
        ("icon_size", Value::Float(16.0)),
        ("icon_action_size", Value::Float(34.0)),
        ("border_stroke", Value::Float(1.0)),
        ("bevel_stroke", Value::Float(1.0)),
        ("separator_stroke", Value::Float(1.0)),
    ] {
        menus.entry(key.to_owned()).or_insert(value);
    }
    target.insert("menus".to_owned(), Value::Table(menus));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn schema_normalization_supplies_legacy_corner_radius_defaults() {
        let mut data = Table::new();
        apply_schema_defaults(&mut data);

        let geometry = data
            .get("geometry")
            .and_then(Value::as_table)
            .expect("geometry defaults should be present");
        let radii = geometry
            .get("corner_radii")
            .and_then(Value::as_table)
            .expect("corner-radius defaults should be present");

        assert_eq!(radii.get("square").and_then(Value::as_integer), Some(0));
        assert_eq!(radii.get("subtle").and_then(Value::as_integer), Some(4));
        assert_eq!(radii.get("rounded").and_then(Value::as_integer), Some(10));
        assert_eq!(
            geometry.get("fit_window_padding").and_then(Value::as_str),
            Some("none")
        );
        assert_eq!(
            geometry
                .get("image_viewport_padding")
                .and_then(Value::as_array)
                .map(Vec::len),
            Some(4)
        );
    }

    #[test]
    fn schema_normalization_preserves_theme_defined_corner_radius_values() {
        let mut radii = Table::new();
        radii.insert("square".to_owned(), Value::Integer(0));
        radii.insert("subtle".to_owned(), Value::Integer(6));
        radii.insert("rounded".to_owned(), Value::Integer(13));
        let mut geometry = Table::new();
        geometry.insert("corner_radii".to_owned(), Value::Table(radii));
        let mut data = Table::new();
        data.insert("geometry".to_owned(), Value::Table(geometry));

        apply_schema_defaults(&mut data);

        let actual = data
            .get("geometry")
            .and_then(Value::as_table)
            .and_then(|geometry| geometry.get("corner_radii"))
            .and_then(Value::as_table)
            .expect("theme-defined corner radii should remain present");
        assert_eq!(actual.get("square").and_then(Value::as_integer), Some(0));
        assert_eq!(actual.get("subtle").and_then(Value::as_integer), Some(6));
        assert_eq!(actual.get("rounded").and_then(Value::as_integer), Some(13));
    }

    #[test]
    fn schema_normalization_supplies_legacy_menu_metrics() {
        let mut data = Table::new();
        apply_schema_defaults(&mut data);

        let menus = data
            .get("menus")
            .and_then(Value::as_table)
            .expect("menu defaults should be present");
        assert_eq!(
            menus.get("item_min_height").and_then(Value::as_float),
            Some(24.0)
        );
        assert_eq!(
            menus.get("horizontal_padding").and_then(Value::as_float),
            Some(8.0)
        );
        assert_eq!(
            menus.get("item_spacing").and_then(Value::as_float),
            Some(0.0)
        );
        assert_eq!(
            menus.get("popup_margin").and_then(Value::as_integer),
            Some(5)
        );
        assert_eq!(
            menus.get("submenu_gap").and_then(Value::as_float),
            Some(2.0)
        );
        assert_eq!(menus.get("icon_size").and_then(Value::as_float), Some(16.0));
        assert_eq!(
            menus.get("icon_action_size").and_then(Value::as_float),
            Some(34.0)
        );
        assert_eq!(
            menus.get("border_stroke").and_then(Value::as_float),
            Some(1.0)
        );
        assert_eq!(
            menus.get("bevel_stroke").and_then(Value::as_float),
            Some(1.0)
        );
        assert_eq!(
            menus.get("separator_stroke").and_then(Value::as_float),
            Some(1.0)
        );
    }

    #[test]
    fn schema_normalization_preserves_theme_defined_menu_metrics() {
        let mut menus = Table::new();
        menus.insert("item_min_height".to_owned(), Value::Float(28.0));
        menus.insert("popup_margin".to_owned(), Value::Integer(7));
        let mut data = Table::new();
        data.insert("menus".to_owned(), Value::Table(menus));

        apply_schema_defaults(&mut data);

        let actual = data
            .get("menus")
            .and_then(Value::as_table)
            .expect("menu table should remain present");
        assert_eq!(
            actual.get("item_min_height").and_then(Value::as_float),
            Some(28.0)
        );
        assert_eq!(
            actual.get("popup_margin").and_then(Value::as_integer),
            Some(7)
        );
        assert_eq!(
            actual.get("icon_size").and_then(Value::as_float),
            Some(16.0)
        );
    }
}
