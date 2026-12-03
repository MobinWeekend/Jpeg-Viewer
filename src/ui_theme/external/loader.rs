//! Event-driven theme file parsing, validation, and asset resolution.

use std::fs;
use std::io::Read;
use std::path::Path;

use toml::Value;

use super::ThemeError;
use super::assets::resolve_theme_assets;
use super::model::{ThemeDefinition, ThemeOrigin, ThemeVariant};
use super::validation::{ThemeWarning, validate_document};

const MAX_THEME_FILE_BYTES: u64 = 1024 * 1024;

#[derive(Debug)]
pub(crate) struct LoadedTheme {
    pub definition: ThemeDefinition,
    pub warnings: Vec<ThemeWarning>,
}

pub(crate) fn load_theme_file(path: &Path) -> Result<LoadedTheme, ThemeError> {
    let display_path = path.to_path_buf();
    let supplied_parent = path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let canonical_parent = fs::canonicalize(supplied_parent).map_err(|source| ThemeError::Io {
        path: supplied_parent.to_path_buf(),
        source,
    })?;
    let canonical_path = fs::canonicalize(path).map_err(|source| ThemeError::Io {
        path: display_path.clone(),
        source,
    })?;
    if !canonical_path.starts_with(&canonical_parent) {
        return Err(ThemeError::validation(
            display_path.display().to_string(),
            "path",
            "theme file symlink escapes its containing directory",
        ));
    }
    let metadata = fs::metadata(&canonical_path).map_err(|source| ThemeError::Io {
        path: display_path.clone(),
        source,
    })?;
    if !metadata.is_file() {
        return Err(ThemeError::validation(
            canonical_path.display().to_string(),
            "path",
            "theme source must be a regular file",
        ));
    }
    if metadata.len() == 0 || metadata.len() > MAX_THEME_FILE_BYTES {
        return Err(ThemeError::validation(
            canonical_path.display().to_string(),
            "file",
            format!("theme file must be between 1 byte and {MAX_THEME_FILE_BYTES} bytes"),
        ));
    }

    let file = fs::File::open(&canonical_path).map_err(|source| ThemeError::Io {
        path: canonical_path.clone(),
        source,
    })?;
    let mut bytes = Vec::new();
    file.take(MAX_THEME_FILE_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(|source| ThemeError::Io {
            path: canonical_path.clone(),
            source,
        })?;
    if bytes.is_empty() || bytes.len() as u64 > MAX_THEME_FILE_BYTES {
        return Err(ThemeError::validation(
            canonical_path.display().to_string(),
            "file",
            format!("theme file must be between 1 byte and {MAX_THEME_FILE_BYTES} bytes"),
        ));
    }
    let source = String::from_utf8(bytes).map_err(|source| ThemeError::Utf8 {
        path: canonical_path.clone(),
        source,
    })?;
    let origin = ThemeOrigin::File(canonical_path.clone());
    load_theme_source(&source, origin, canonical_path.parent())
}

pub(crate) fn load_embedded_theme(
    name: &'static str,
    source: &str,
) -> Result<LoadedTheme, ThemeError> {
    load_theme_source(source, ThemeOrigin::Embedded(name), None)
}

/// Validate an editor working copy through the same parser, schema validator,
/// and asset resolver used by installed themes. The returned definition is
/// deliberately not inserted into a registry or made active.
pub(crate) fn load_theme_source_for_editor(
    source: &str,
    asset_root: Option<&Path>,
) -> Result<LoadedTheme, ThemeError> {
    if source.is_empty() || source.len() as u64 > MAX_THEME_FILE_BYTES {
        return Err(ThemeError::validation(
            "theme editor working copy",
            "file",
            format!("theme file must be between 1 byte and {MAX_THEME_FILE_BYTES} bytes"),
        ));
    }
    let origin = match asset_root {
        Some(root) => ThemeOrigin::File(root.join("theme.toml")),
        None => ThemeOrigin::Embedded("theme editor working copy"),
    };
    load_theme_source(source, origin, asset_root)
}

fn load_theme_source(
    source: &str,
    origin: ThemeOrigin,
    asset_root: Option<&Path>,
) -> Result<LoadedTheme, ThemeError> {
    let origin_label = origin.label();
    let document: Value = toml::from_str(source).map_err(|error| ThemeError::Parse {
        origin: origin_label.clone(),
        message: error.to_string(),
    })?;
    let validated = validate_document(&document, &origin_label)?;

    let assets = resolve_theme_assets(
        &validated.metadata,
        validated.light.as_ref(),
        validated.dark.as_ref(),
        asset_root,
        &origin_label,
    )?;
    let warnings = validated.warnings;

    let definition = ThemeDefinition {
        metadata: validated.metadata,
        capabilities: validated.capabilities,
        preferences: validated.preferences,
        common: validated.common,
        light: validated.light.map(|data| ThemeVariant { data }),
        dark: validated.dark.map(|data| ThemeVariant { data }),
        extensions: validated.extensions,
        assets,
        origin,
    };

    Ok(LoadedTheme {
        definition,
        warnings,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const LIGHT_ONLY: &str = r##"
[theme]
id = "loader-test"
name = "Loader Test"
version = "1.0.0"
schema_version = 1

[light.colors]
window = "#FFFFFF"
panel = "#EEEEEE"
surface = "#FFFFFF"
text = "#111111"
accent = "#00857B"
"##;

    #[test]
    fn parses_and_validates_standalone_theme() {
        let loaded = load_theme_source(LIGHT_ONLY, ThemeOrigin::Embedded("unit-test"), None)
            .expect("minimal light theme should load");
        assert_eq!(loaded.definition.metadata.id, "loader-test");
        assert!(loaded.definition.light.is_some());
        assert!(loaded.definition.dark.is_none());
    }

    #[test]
    fn light_only_theme_does_not_generate_a_dark_variant() {
        let loaded = load_theme_source(LIGHT_ONLY, ThemeOrigin::Embedded("light-only"), None)
            .expect("light-only theme should load");
        assert!(
            loaded
                .definition
                .resolve_variant(super::super::model::ThemeMode::Dark)
                .is_err()
        );
    }

    #[test]
    fn malformed_toml_has_contextual_error() {
        let error = load_theme_source("[theme\nid =", ThemeOrigin::Embedded("broken"), None)
            .expect_err("malformed TOML must fail");
        assert!(error.to_string().contains("embedded theme 'broken'"));
    }
}
