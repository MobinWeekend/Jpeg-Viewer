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
}
