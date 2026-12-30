//! Theme discovery, immutable caching, selection preparation, and atomic swaps.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use super::ThemeError;
use super::loader::{LoadedTheme, load_embedded_theme, load_theme_file};
use super::model::{ResolvedThemeVariant, ThemeDefinition, ThemeMode, ThemeOrigin};
use super::validation::ThemeWarning;

const MAX_THEME_DIRECTORIES_PER_ROOT: usize = 512;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ThemeDiagnosticLevel {
    Warning,
    Error,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ThemeDiagnostic {
    pub level: ThemeDiagnosticLevel,
    pub source: String,
    pub message: String,
}

#[derive(Debug, Clone, Default)]
pub struct DiscoveryReport {
    pub loaded_ids: Vec<String>,
    pub diagnostics: Vec<ThemeDiagnostic>,
}

#[derive(Debug, Clone, Default)]
pub struct ThemeSearchRoots {
    /// Roots are searched in order. Earlier roots take precedence when IDs
    /// collide, allowing a user-installed theme to override a bundled theme.
    pub roots: Vec<PathBuf>,
}

impl ThemeSearchRoots {
    pub fn new(roots: impl IntoIterator<Item = PathBuf>) -> Self {
        let mut unique = Vec::new();
        for root in roots {
            if !unique.contains(&root) {
                unique.push(root);
            }
        }
        Self { roots: unique }
    }

    pub fn for_current_installation() -> Self {
        let mut roots = Vec::new();

        roots.extend(crate::settings::location::portable_themes());
        if let Some(data_dir) = dirs::data_local_dir() {
            roots.push(data_dir.join("JPEG Viewer").join("themes"));
        }
        if let Some(config_dir) = dirs::config_dir() {
            roots.push(config_dir.join("JPEG Viewer").join("themes"));
        }

        if let Ok(executable) = std::env::current_exe() {
            if let Some(parent) = executable.parent() {
                roots.push(parent.join("themes"));
                // Conventional Linux package data location for an executable
                // installed in /usr/bin or /usr/local/bin.
                roots.push(
                    parent
                        .join("..")
                        .join("share")
                        .join("jpeg-viewer")
                        .join("themes"),
                );
                #[cfg(target_os = "macos")]
                {
                    // Resources directory inside a conventional .app bundle.
                    roots.push(parent.join("..").join("Resources").join("themes"));
                }
            }
        }

        // The manifest path is useful for development builds and is harmless
        // in installed builds when the checkout is no longer present.
        roots.push(PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("themes"));
        if let Ok(current_dir) = std::env::current_dir() {
            roots.push(current_dir.join("themes"));
        }
        Self::new(roots)
    }
}

/// Registry of fully parsed and validated themes.
///
/// Theme files and assets are read during discovery, explicit management actions,
/// or on the UI thread after a native filesystem notification when optional
/// auto-reload is enabled. The frame loop does not poll file metadata; its watcher
/// integration only drains queued events when no change notification is pending.
#[derive(Debug, Default)]
pub struct ThemeRegistry {
    themes: BTreeMap<String, Arc<ThemeDefinition>>,
    diagnostics: Vec<ThemeDiagnostic>,
    active_selection: Option<PreparedThemeSelection>,
    generation: u64,
    /// False for the startup registry, which contains only the selected theme
    /// and its fallback. The complete catalog is merged on demand.
    discovery_complete: bool,
}

/// A validated light/dark pairing ready for an atomic active-theme swap.
#[derive(Debug, Clone)]
pub struct PreparedThemeSelection {
    pub light_theme_id: String,
    pub dark_theme_id: String,
    pub active_mode: ThemeMode,
    #[allow(dead_code)] // Used by set_active_mode when switching without reloading assets.
    pub light: Arc<ResolvedThemeVariant>,
    #[allow(dead_code)] // Used by set_active_mode when switching without reloading assets.
    pub dark: Arc<ResolvedThemeVariant>,
    pub active: Arc<ResolvedThemeVariant>,
}

/// A fully parsed and resolved file replacement that has not yet mutated the
/// registry. The application can apply its active variant first and then commit
/// this value, keeping invalid or unrenderable edits away from the live theme.
#[derive(Debug)]
pub struct PreparedThemeReload {
    pub(crate) id: String,
    pub(crate) definition: Arc<ThemeDefinition>,
    pub(crate) selection: Option<PreparedThemeSelection>,
    pub(crate) expected_generation: u64,
    pub(crate) warnings: Vec<ThemeWarning>,
    pub(crate) source: String,
}

impl PreparedThemeReload {
    pub fn definition(&self) -> &Arc<ThemeDefinition> {
        &self.definition
    }

    pub fn selection(&self) -> Option<&PreparedThemeSelection> {
        self.selection.as_ref()
    }

    pub fn changes_active_variant(&self) -> bool {
        self.selection
            .as_ref()
            .is_some_and(|selection| selection.active.theme_id == self.id)
    }
}

impl ThemeRegistry {
    /// Validate a TOML working copy with the normal loader pipeline without
    /// registering it, changing the active selection, or writing to disk.
    /// `asset_root` is the directory against which relative asset paths are
    /// resolved; pass `None` for a new theme that has no external assets yet.
    pub fn validate_source(
        source: &str,
        asset_root: Option<&Path>,
    ) -> Result<Arc<ThemeDefinition>, ThemeError> {
        let loaded = super::loader::load_theme_source_for_editor(source, asset_root)?;
        Ok(Arc::new(loaded.definition))
    }

    pub fn discover_default() -> (Self, DiscoveryReport) {
        Self::discover(&ThemeSearchRoots::for_current_installation())
    }

    /// Load the requested external startup theme and all bundled definitions.
    /// Bundled themes are small, self-contained fallbacks and remain available
    /// for reset/settings changes. Other installed themes are discovered later
    /// when the user opens Appearance settings. Search-root precedence is kept.
    pub fn discover_default_for_startup(selected_ids: &[String]) -> Self {
        Self::discover_selected(&ThemeSearchRoots::for_current_installation(), selected_ids)
    }

    fn discover_selected(roots: &ThemeSearchRoots, selected_ids: &[String]) -> Self {
        let mut registry = Self::default();
        let mut report = DiscoveryReport::default();
        let selected_ids = selected_ids
            .iter()
            .cloned()
            .collect::<std::collections::HashSet<_>>();

        for root in &roots.roots {
            registry.discover_root_selected(root, &selected_ids, &mut report);
        }

        for (name, source) in embedded_theme_sources() {
            if registry.themes.contains_key(name) {
                continue;
            }
            match load_embedded_theme(name, source) {
                Ok(loaded) => {
                    registry.insert_loaded(loaded, format!("embedded:{name}"), &mut report)
                }
                Err(error) => report.diagnostics.push(ThemeDiagnostic {
                    level: ThemeDiagnosticLevel::Error,
                    source: format!("embedded:{name}"),
                    message: error.to_string(),
                }),
            }
        }

        registry
            .diagnostics
            .extend(report.diagnostics.iter().cloned());
        registry
    }

    pub fn discover(roots: &ThemeSearchRoots) -> (Self, DiscoveryReport) {
        let mut registry = Self::default();
        let mut report = DiscoveryReport::default();

        for root in &roots.roots {
            registry.discover_root(root, &mut report);
        }

        // Embedded definitions guarantee that the four bundled themes remain
        // available even if a package omitted the external themes directory.
        // Their source is still the corresponding external TOML file at build
        // time; there is no duplicate palette or profile implementation here.
        for (name, source) in embedded_theme_sources() {
            match load_embedded_theme(name, source) {
                Ok(loaded) => {
                    // Embedded themes are fallback copies of the bundled TOML
                    // files. A discovered file with the same ID intentionally
                    // takes precedence, so do not report that fallback as a
                    // duplicate/shadowing warning.
                    let id = loaded.definition.metadata.id.as_str();
                    if !registry.themes.contains_key(id) {
                        registry.insert_loaded(loaded, format!("embedded:{name}"), &mut report);
                    }
                }
                Err(error) => report.diagnostics.push(ThemeDiagnostic {
                    level: ThemeDiagnosticLevel::Error,
                    source: format!("embedded:{name}"),
                    message: error.to_string(),
                }),
            }
        }

        registry
            .diagnostics
            .extend(report.diagnostics.iter().cloned());
        registry.discovery_complete = true;
        report.loaded_ids.sort();
        (registry, report)
    }

    pub(crate) fn discovery_complete(&self) -> bool {
        self.discovery_complete
    }

    /// Merge a fully discovered catalog while preserving the active startup
    /// definitions. Unused embedded fallbacks may be upgraded to installed
    /// file-backed themes so normal search-root precedence is retained.
    pub(crate) fn merge_discovered(&mut self, discovered: Self) {
        let active_theme_ids = self
            .active_selection
            .as_ref()
            .map(|selection| {
                vec![
                    selection.light_theme_id.clone(),
                    selection.dark_theme_id.clone(),
                ]
            })
            .unwrap_or_default();
        for (id, definition) in discovered.themes {
            let replace_embedded_with_file = self.themes.get(&id).is_some_and(|existing| {
                !active_theme_ids.iter().any(|active_id| active_id == &id)
                    && matches!(&existing.origin, ThemeOrigin::Embedded(_))
                    && matches!(&definition.origin, ThemeOrigin::File(_))
            });
            if !self.themes.contains_key(&id) || replace_embedded_with_file {
                self.themes.insert(id, definition);
            }
        }
        for diagnostic in discovered.diagnostics {
            if !self.diagnostics.contains(&diagnostic) {
                self.diagnostics.push(diagnostic);
            }
        }
        self.discovery_complete = discovered.discovery_complete;
        self.generation = self.generation.wrapping_add(1);
    }

    #[allow(dead_code)] // Retained registry API; currently exercised by tests or future UI flows.
    pub fn len(&self) -> usize {
        self.themes.len()
    }

    /// Conventional collection query retained for callers that prefer an
    /// explicit emptiness check over comparing `len()` with zero.
    #[allow(dead_code)]
    pub fn is_empty(&self) -> bool {
        self.themes.is_empty()
    }

    #[allow(dead_code)] // Retained registry API; currently exercised by tests or future UI flows.
    pub fn generation(&self) -> u64 {
        self.generation
    }

    pub fn get(&self, id: &str) -> Option<&Arc<ThemeDefinition>> {
        self.themes.get(id)
    }

    pub fn iter(&self) -> impl Iterator<Item = (&str, &Arc<ThemeDefinition>)> {
        self.themes
            .iter()
            .map(|(id, definition)| (id.as_str(), definition))
    }

    pub fn diagnostics(&self) -> &[ThemeDiagnostic] {
        &self.diagnostics
    }

    #[allow(dead_code)] // Retained registry API; currently exercised by tests or future UI flows.
    pub fn active_variant(&self) -> Option<&Arc<ResolvedThemeVariant>> {
        self.active_selection
            .as_ref()
            .map(|selection| &selection.active)
    }

    pub fn active_selection(&self) -> Option<&PreparedThemeSelection> {
        self.active_selection.as_ref()
    }

    /// Load one user-selected theme file. An already-registered ID is not
    /// silently replaced; use `reload_file` for an explicit reload.
    pub fn load_file(&mut self, path: &Path) -> Result<Arc<ThemeDefinition>, ThemeError> {
        let loaded = load_theme_file(path)?;
        let id = loaded.definition.metadata.id.clone();
        if let Some(existing) = self.themes.get(&id) {
            return Err(ThemeError::DuplicateId {
                id,
                existing: existing.origin.label(),
            });
        }
        let warnings = loaded.warnings.clone();
        let definition = Arc::new(loaded.definition);
        self.push_warnings(&warnings, path.display().to_string());
        self.themes.insert(id, Arc::clone(&definition));
        self.generation = self.generation.wrapping_add(1);
        Ok(definition)
    }

    /// Remove a registered file theme after the caller has verified that its
    /// source belongs to the application's user theme directory. Embedded
    /// fallback themes cannot be removed. Any active selection referencing the
    /// removed ID is cleared and must be prepared again from saved settings.
    pub fn remove_file_theme(&mut self, id: &str) -> Result<Arc<ThemeDefinition>, ThemeError> {
        let existing = self
            .themes
            .get(id)
            .ok_or_else(|| ThemeError::NotFound(id.to_owned()))?;
        if matches!(&existing.origin, super::model::ThemeOrigin::Embedded(_)) {
            return Err(ThemeError::validation(
                format!("theme:{id}"),
                "delete",
                "bundled themes cannot be removed",
            ));
        }
        let removed = self
            .themes
            .remove(id)
            .ok_or_else(|| ThemeError::NotFound(id.to_owned()))?;
        if self.active_selection.as_ref().is_some_and(|selection| {
            selection.light_theme_id == id || selection.dark_theme_id == id
        }) {
            self.active_selection = None;
        }
        self.diagnostics.retain(|diagnostic| {
            !diagnostic.source.ends_with(&format!("/{id}/theme.toml"))
                && !diagnostic.source.ends_with(&format!("\\{id}\\theme.toml"))
        });
        self.generation = self.generation.wrapping_add(1);
        Ok(removed)
    }

    /// Parse and resolve an existing theme file without changing the registry.
    /// The caller can apply the candidate to egui before committing it.
    pub fn prepare_reload_file(&self, path: &Path) -> Result<PreparedThemeReload, ThemeError> {
        let loaded = load_theme_file(path)?;
        let id = loaded.definition.metadata.id.clone();
        let existing = self
            .themes
            .get(&id)
            .ok_or_else(|| ThemeError::NotFound(id.clone()))?;
        if !same_file_origin(&existing.origin, &loaded.definition.origin) {
            return Err(ThemeError::DuplicateId {
                id,
                existing: existing.origin.label(),
            });
        }

        let candidate = Arc::new(loaded.definition);
        let selection = self
            .active_selection
            .as_ref()
            .filter(|current| current.light_theme_id == id || current.dark_theme_id == id)
            .map(|current| prepare_with_candidate(&self.themes, current, &candidate))
            .transpose()?;

        Ok(PreparedThemeReload {
            id,
            definition: candidate,
            selection,
            expected_generation: self.generation,
            warnings: loaded.warnings,
            source: path.display().to_string(),
        })
    }

    /// Commit a previously prepared file replacement. A stale preparation is
    /// rejected rather than overwriting a more recent selection or registry edit.
    pub fn commit_reload(
        &mut self,
        prepared: PreparedThemeReload,
    ) -> Result<Arc<ThemeDefinition>, ThemeError> {
        if self.generation != prepared.expected_generation {
            return Err(ThemeError::validation(
                prepared.source,
                "reload",
                "theme registry changed while the replacement was being prepared; retry the reload",
            ));
        }
        let existing = self
            .themes
            .get(&prepared.id)
            .ok_or_else(|| ThemeError::NotFound(prepared.id.clone()))?;
        if !same_file_origin(&existing.origin, &prepared.definition.origin) {
            return Err(ThemeError::DuplicateId {
                id: prepared.id,
                existing: existing.origin.label(),
            });
        }

        self.themes
            .insert(prepared.id, Arc::clone(&prepared.definition));
        if let Some(selection) = prepared.selection {
            self.active_selection = Some(selection);
        }
        self.generation = self.generation.wrapping_add(1);
        self.push_warnings(&prepared.warnings, prepared.source);
        Ok(prepared.definition)
    }

    /// Explicitly reload an already-registered file.
    ///
    /// The new definition and any currently selected variants are prepared
    /// before the registry is mutated. If parsing, validation, asset loading,
    /// or active variant resolution fails, both the cached definition and the
    /// active theme remain unchanged.
    #[allow(dead_code)] // Retained registry API; currently exercised by tests or future UI flows.
    pub fn reload_file(&mut self, path: &Path) -> Result<Arc<ThemeDefinition>, ThemeError> {
        let prepared = self.prepare_reload_file(path)?;
        self.commit_reload(prepared)
    }

    /// Resolve both the selected light and dark themes without changing the
    /// currently active selection. Either failure leaves runtime state intact.
    pub fn prepare_selection(
        &self,
        light_theme_id: &str,
        dark_theme_id: &str,
        active_mode: ThemeMode,
    ) -> Result<PreparedThemeSelection, ThemeError> {
        let light_definition = self
            .themes
            .get(light_theme_id)
            .ok_or_else(|| ThemeError::NotFound(light_theme_id.to_owned()))?;
        let dark_definition = self
            .themes
            .get(dark_theme_id)
            .ok_or_else(|| ThemeError::NotFound(dark_theme_id.to_owned()))?;

        let light = Arc::new(light_definition.resolve_variant(ThemeMode::Light)?);
        let dark = Arc::new(dark_definition.resolve_variant(ThemeMode::Dark)?);
        let active = match active_mode {
            ThemeMode::Light => Arc::clone(&light),
            ThemeMode::Dark => Arc::clone(&dark),
        };

        Ok(PreparedThemeSelection {
            light_theme_id: light_theme_id.to_owned(),
            dark_theme_id: dark_theme_id.to_owned(),
            active_mode,
            light,
            dark,
            active,
        })
    }

    /// Commit an already prepared pair. This is a single in-memory swap; all
    /// fallible IO, parsing, validation, and resolution occurred beforehand.
    pub fn activate(&mut self, selection: PreparedThemeSelection) {
        self.active_selection = Some(selection);
        self.generation = self.generation.wrapping_add(1);
    }

    /// Switch appearance using the already resolved pair without rereading
    /// either theme file or any asset.
    #[allow(dead_code)] // Retained registry API; currently exercised by tests or future UI flows.
    pub fn set_active_mode(&mut self, mode: ThemeMode) -> Result<(), ThemeError> {
        let current = self
            .active_selection
            .as_ref()
            .ok_or_else(|| ThemeError::NotFound("active theme selection".to_owned()))?;
        let mut updated = current.clone();
        updated.active_mode = mode;
        updated.active = match mode {
            ThemeMode::Light => Arc::clone(&updated.light),
            ThemeMode::Dark => Arc::clone(&updated.dark),
        };
        self.active_selection = Some(updated);
        self.generation = self.generation.wrapping_add(1);
        Ok(())
    }

    fn discover_root_selected(
        &mut self,
        root: &Path,
        selected_ids: &std::collections::HashSet<String>,
        report: &mut DiscoveryReport,
    ) {
        if selected_ids.is_empty() || !root.exists() {
            return;
        }
        let canonical_root = match fs::canonicalize(root) {
            Ok(path) => path,
            Err(error) => {
                report.diagnostics.push(ThemeDiagnostic {
                    level: ThemeDiagnosticLevel::Warning,
                    source: root.display().to_string(),
                    message: format!("theme search root cannot be resolved: {error}"),
                });
                return;
            }
        };

        let direct_theme = canonical_root.join("theme.toml");
        if direct_theme.is_file() {
            self.try_selected_discovered_file(&direct_theme, selected_ids, report);
            return;
        }

        let entries = match fs::read_dir(&canonical_root) {
            Ok(entries) => entries,
            Err(error) => {
                report.diagnostics.push(ThemeDiagnostic {
                    level: ThemeDiagnosticLevel::Warning,
                    source: canonical_root.display().to_string(),
                    message: format!("cannot scan theme directory: {error}"),
                });
                return;
            }
        };

        let mut directories = Vec::new();
        for entry in entries.flatten() {
            if entry.file_type().is_ok_and(|kind| kind.is_dir()) {
                directories.push(entry.path());
            }
        }
        directories.sort();
        if directories.len() > MAX_THEME_DIRECTORIES_PER_ROOT {
            directories.truncate(MAX_THEME_DIRECTORIES_PER_ROOT);
            report.diagnostics.push(ThemeDiagnostic {
                level: ThemeDiagnosticLevel::Warning,
                source: canonical_root.display().to_string(),
                message: format!(
                    "startup theme lookup was limited to {MAX_THEME_DIRECTORIES_PER_ROOT} directories"
                ),
            });
        }

        for directory in directories {
            let canonical_directory = match fs::canonicalize(&directory) {
                Ok(path) if path.starts_with(&canonical_root) => path,
                _ => continue,
            };
            let file = canonical_directory.join("theme.toml");
            if !file.is_file() {
                continue;
            }
            let Some(id) = declared_theme_id(&file) else {
                // Non-selected malformed or unreadable themes are intentionally
                // deferred to full discovery, where their diagnostics are shown.
                continue;
            };
            if selected_ids.contains(&id) && !self.themes.contains_key(&id) {
                self.try_discovered_file(&file, report);
            }
        }
    }

    fn try_selected_discovered_file(
        &mut self,
        path: &Path,
        selected_ids: &std::collections::HashSet<String>,
        report: &mut DiscoveryReport,
    ) {
        let Some(id) = declared_theme_id(path) else {
            return;
        };
        if selected_ids.contains(&id) && !self.themes.contains_key(&id) {
            self.try_discovered_file(path, report);
        }
    }

    fn discover_root(&mut self, root: &Path, report: &mut DiscoveryReport) {
        if !root.exists() {
            return;
        }
        let canonical_root = match fs::canonicalize(root) {
            Ok(path) => path,
            Err(error) => {
                report.diagnostics.push(ThemeDiagnostic {
                    level: ThemeDiagnosticLevel::Warning,
                    source: root.display().to_string(),
                    message: format!("theme search root cannot be resolved: {error}"),
                });
                return;
            }
        };

        let direct_theme = canonical_root.join("theme.toml");
        if direct_theme.is_file() {
            self.try_discovered_file(&direct_theme, report);
            return;
        }

        let entries = match fs::read_dir(&canonical_root) {
            Ok(entries) => entries,
            Err(error) => {
                report.diagnostics.push(ThemeDiagnostic {
                    level: ThemeDiagnosticLevel::Warning,
                    source: canonical_root.display().to_string(),
                    message: format!("cannot scan theme directory: {error}"),
                });
                return;
            }
        };

        let mut directories = Vec::new();
        for entry in entries.flatten() {
            if entry.file_type().is_ok_and(|kind| kind.is_dir()) {
                directories.push(entry.path());
            }
        }
        directories.sort();
        if directories.len() > MAX_THEME_DIRECTORIES_PER_ROOT {
            directories.truncate(MAX_THEME_DIRECTORIES_PER_ROOT);
            report.diagnostics.push(ThemeDiagnostic {
                level: ThemeDiagnosticLevel::Warning,
                source: canonical_root.display().to_string(),
                message: format!(
                    "theme scan was limited to {MAX_THEME_DIRECTORIES_PER_ROOT} directories"
                ),
            });
        }

        for directory in directories {
            let canonical_directory = match fs::canonicalize(&directory) {
                Ok(path) if path.starts_with(&canonical_root) => path,
                Ok(_) => {
                    report.diagnostics.push(ThemeDiagnostic {
                        level: ThemeDiagnosticLevel::Warning,
                        source: directory.display().to_string(),
                        message: "theme directory symlink escapes its search root; ignored"
                            .to_owned(),
                    });
                    continue;
                }
                Err(_) => continue,
            };
            let file = canonical_directory.join("theme.toml");
            if file.is_file() {
                self.try_discovered_file(&file, report);
            }
        }
    }

    fn try_discovered_file(&mut self, path: &Path, report: &mut DiscoveryReport) {
        match load_theme_file(path) {
            Ok(loaded) => self.insert_loaded(loaded, path.display().to_string(), report),
            Err(error) => report.diagnostics.push(ThemeDiagnostic {
                level: ThemeDiagnosticLevel::Warning,
                source: path.display().to_string(),
                message: error.to_string(),
            }),
        }
    }

    fn insert_loaded(&mut self, loaded: LoadedTheme, source: String, report: &mut DiscoveryReport) {
        let id = loaded.definition.metadata.id.clone();
        if let Some(existing) = self.themes.get(&id) {
            report.diagnostics.push(ThemeDiagnostic {
                level: ThemeDiagnosticLevel::Warning,
                source,
                message: format!(
                    "theme ID '{id}' was shadowed by the higher-priority source '{}'",
                    existing.origin.label()
                ),
            });
            return;
        }
        for warning in &loaded.warnings {
            report.diagnostics.push(ThemeDiagnostic {
                level: ThemeDiagnosticLevel::Warning,
                source: format!("{}:{}", source, warning.location),
                message: warning.message.clone(),
            });
        }
        report.loaded_ids.push(id.clone());
        self.themes.insert(id, Arc::new(loaded.definition));
    }

    fn push_warnings(&mut self, warnings: &[super::validation::ThemeWarning], source: String) {
        for warning in warnings {
            self.diagnostics.push(ThemeDiagnostic {
                level: ThemeDiagnosticLevel::Warning,
                source: format!("{}:{}", source, warning.location),
                message: warning.message.clone(),
            });
        }
    }
}

/// Read only the TOML identity field while searching for one selected theme.
/// Full validation and asset resolution still happen through `load_theme_file`
/// once a matching ID is found.
fn declared_theme_id(path: &Path) -> Option<String> {
    const MAX_THEME_FILE_BYTES: u64 = 1024 * 1024;
    let supplied_parent = path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())?;
    let canonical_parent = fs::canonicalize(supplied_parent).ok()?;
    let canonical_path = fs::canonicalize(path).ok()?;
    if !canonical_path.starts_with(&canonical_parent) {
        return None;
    }
    let metadata = fs::metadata(&canonical_path).ok()?;
    if !metadata.is_file() || metadata.len() == 0 || metadata.len() > MAX_THEME_FILE_BYTES {
        return None;
    }
    let source = fs::read_to_string(canonical_path).ok()?;
    let document: toml::Value = toml::from_str(&source).ok()?;
    document
        .get("theme")
        .and_then(toml::Value::as_table)
        .and_then(|theme| theme.get("id"))
        .and_then(toml::Value::as_str)
        .map(str::to_owned)
}

fn prepare_with_candidate(
    themes: &BTreeMap<String, Arc<ThemeDefinition>>,
    current: &PreparedThemeSelection,
    candidate: &Arc<ThemeDefinition>,
) -> Result<PreparedThemeSelection, ThemeError> {
    let light_definition = if current.light_theme_id == candidate.metadata.id {
        Arc::clone(candidate)
    } else {
        Arc::clone(
            themes
                .get(&current.light_theme_id)
                .ok_or_else(|| ThemeError::NotFound(current.light_theme_id.clone()))?,
        )
    };
    let dark_definition = if current.dark_theme_id == candidate.metadata.id {
        Arc::clone(candidate)
    } else {
        Arc::clone(
            themes
                .get(&current.dark_theme_id)
                .ok_or_else(|| ThemeError::NotFound(current.dark_theme_id.clone()))?,
        )
    };

    let light = Arc::new(light_definition.resolve_variant(ThemeMode::Light)?);
    let dark = Arc::new(dark_definition.resolve_variant(ThemeMode::Dark)?);
    let active = match current.active_mode {
        ThemeMode::Light => Arc::clone(&light),
        ThemeMode::Dark => Arc::clone(&dark),
    };

    Ok(PreparedThemeSelection {
        light_theme_id: current.light_theme_id.clone(),
        dark_theme_id: current.dark_theme_id.clone(),
        active_mode: current.active_mode,
        light,
        dark,
        active,
    })
}

fn same_file_origin(left: &ThemeOrigin, right: &ThemeOrigin) -> bool {
    match (left, right) {
        (ThemeOrigin::File(left), ThemeOrigin::File(right)) => left == right,
        (ThemeOrigin::Embedded(left), ThemeOrigin::Embedded(right)) => left == right,
        _ => false,
    }
}

/// Return the source TOML for one built-in theme. This remains available in
/// installed builds, where the original repository directory may not exist.
pub fn embedded_theme_source(id: &str) -> Option<&'static str> {
    embedded_theme_sources()
        .into_iter()
        .find_map(|(theme_id, source)| (theme_id == id).then_some(source))
}

fn embedded_theme_sources() -> [(&'static str, &'static str); 4] {
    [
        (
            "jpeg-viewer",
            include_str!("../../../themes/jpeg-viewer/theme.toml"),
        ),
        ("cosmic", include_str!("../../../themes/cosmic/theme.toml")),
        ("gnome", include_str!("../../../themes/gnome/theme.toml")),
        ("win98", include_str!("../../../themes/win98/theme.toml")),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn editor_validation_does_not_register_or_activate_a_working_copy() {
        let source = r##"
[theme]
id = "editor-preview"
name = "Editor Preview"
version = "1.0.0"
schema_version = 1

[light.colors]
window = "#FFFFFF"
panel = "#EEEEEE"
surface = "#FFFFFF"
text = "#111111"
accent = "#00857B"
"##;
        let registry = ThemeRegistry::default();
        let before = registry.generation();
        let definition =
            ThemeRegistry::validate_source(source, None).expect("editor source should validate");
        assert_eq!(definition.metadata.id, "editor-preview");
        assert!(registry.get("editor-preview").is_none());
        assert!(registry.active_selection().is_none());
        assert_eq!(registry.generation(), before);
    }

    #[test]
    fn discovers_embedded_bundled_themes_without_filesystem_root() {
        let (registry, report) = ThemeRegistry::discover(&ThemeSearchRoots::default());
        for id in ["jpeg-viewer", "cosmic", "gnome", "win98"] {
            assert!(registry.get(id).is_some(), "missing embedded theme {id}");
        }
        assert_eq!(registry.len(), 4);
        assert_eq!(report.loaded_ids.len(), 4);

        let startup =
            ThemeRegistry::discover_selected(&ThemeSearchRoots::default(), &["cosmic".to_owned()]);
        assert!(!startup.discovery_complete());
        assert_eq!(startup.len(), 4);
        for id in ["jpeg-viewer", "cosmic", "gnome", "win98"] {
            assert!(startup.get(id).is_some(), "missing bundled fallback {id}");
        }
    }

    #[test]
    fn startup_discovery_loads_only_selected_theme_and_full_discovery_merges_safely() {
        use std::fs;
        use std::sync::atomic::{AtomicUsize, Ordering};

        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let unique = NEXT.fetch_add(1, Ordering::Relaxed);
        let directory = std::env::temp_dir().join(format!(
            "jpeg-viewer-theme-selected-discovery-{}-{unique}",
            std::process::id()
        ));
        let selected_directory = directory.join("selected");
        let deferred_directory = directory.join("deferred");
        let override_directory = directory.join("cosmic-override");
        fs::create_dir_all(&selected_directory).unwrap();
        fs::create_dir_all(&deferred_directory).unwrap();
        fs::create_dir_all(&override_directory).unwrap();
        let selected_source = include_str!("../../../themes/jpeg-viewer/theme.toml")
            .replace("id = \"jpeg-viewer\"", "id = \"selected-external\"");
        let deferred_source = include_str!("../../../themes/gnome/theme.toml")
            .replace("id = \"gnome\"", "id = \"deferred-external\"");
        fs::write(selected_directory.join("theme.toml"), selected_source).unwrap();
        fs::write(deferred_directory.join("theme.toml"), deferred_source).unwrap();
        fs::write(
            override_directory.join("theme.toml"),
            include_str!("../../../themes/cosmic/theme.toml"),
        )
        .unwrap();

        let roots = ThemeSearchRoots::new([directory.clone()]);
        let mut registry =
            ThemeRegistry::discover_selected(&roots, &["selected-external".to_owned()]);
        assert!(!registry.discovery_complete());
        assert!(registry.get("selected-external").is_some());
        assert!(registry.get("deferred-external").is_none());
        assert!(matches!(
            &registry.get("cosmic").unwrap().origin,
            ThemeOrigin::Embedded(_)
        ));

        let selected_definition = Arc::clone(registry.get("selected-external").unwrap());
        let selection = registry
            .prepare_selection("selected-external", "selected-external", ThemeMode::Light)
            .unwrap();
        registry.activate(selection);

        let (complete, _) = ThemeRegistry::discover(&roots);
        registry.merge_discovered(complete);

        assert!(registry.discovery_complete());
        assert!(registry.get("deferred-external").is_some());
        assert!(matches!(
            &registry.get("cosmic").unwrap().origin,
            ThemeOrigin::File(_)
        ));
        assert!(Arc::ptr_eq(
            registry.get("selected-external").unwrap(),
            &selected_definition
        ));
        assert_eq!(
            registry.active_selection().unwrap().active.theme_id,
            "selected-external"
        );

        let _ = fs::remove_dir_all(directory);
    }

    #[test]
    fn discovered_bundled_files_do_not_warn_about_embedded_fallback_copies() {
        use std::fs;
        use std::sync::atomic::{AtomicUsize, Ordering};

        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let unique = NEXT.fetch_add(1, Ordering::Relaxed);
        let directory = std::env::temp_dir().join(format!(
            "jpeg-viewer-theme-discovery-fallback-{}-{unique}",
            std::process::id()
        ));
        let bundled_directory = directory.join("jpeg-viewer");
        fs::create_dir_all(&bundled_directory).unwrap();
        let bundled_file = bundled_directory.join("theme.toml");
        fs::write(
            &bundled_file,
            include_str!("../../../themes/jpeg-viewer/theme.toml"),
        )
        .unwrap();

        let (registry, report) =
            ThemeRegistry::discover(&ThemeSearchRoots::new([directory.clone()]));

        let discovered = registry.get("jpeg-viewer").expect("file theme should load");
        assert_eq!(
            discovered.origin,
            ThemeOrigin::File(fs::canonicalize(&bundled_file).unwrap())
        );
        assert!(
            report
                .diagnostics
                .iter()
                .all(|diagnostic| !diagnostic.message.contains("shadowed")),
            "embedded fallback copies must not produce shadowing warnings: {:?}",
            report.diagnostics
        );

        fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn duplicate_filesystem_theme_ids_still_report_real_shadowing() {
        use std::fs;
        use std::sync::atomic::{AtomicUsize, Ordering};

        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let unique = NEXT.fetch_add(1, Ordering::Relaxed);
        let directory = std::env::temp_dir().join(format!(
            "jpeg-viewer-theme-discovery-duplicate-{}-{unique}",
            std::process::id()
        ));
        let first_directory = directory.join("first").join("jpeg-viewer");
        let second_directory = directory.join("second").join("jpeg-viewer");
        fs::create_dir_all(&first_directory).unwrap();
        fs::create_dir_all(&second_directory).unwrap();
        let source = include_str!("../../../themes/jpeg-viewer/theme.toml");
        let first_file = first_directory.join("theme.toml");
        let second_file = second_directory.join("theme.toml");
        fs::write(&first_file, source).unwrap();
        fs::write(&second_file, source).unwrap();

        let (registry, report) = ThemeRegistry::discover(&ThemeSearchRoots::new([
            directory.join("first"),
            directory.join("second"),
        ]));

        assert!(registry.get("jpeg-viewer").is_some());
        let shadowing: Vec<_> = report
            .diagnostics
            .iter()
            .filter(|diagnostic| diagnostic.message.contains("shadowed"))
            .collect();
        assert_eq!(shadowing.len(), 1, "expected one real duplicate warning");
        assert_eq!(
            shadowing[0].source,
            fs::canonicalize(&second_file)
                .unwrap()
                .display()
                .to_string()
        );
        assert!(
            shadowing[0]
                .message
                .contains(&fs::canonicalize(&first_file).unwrap().display().to_string())
        );

        fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn prepares_and_switches_cached_light_dark_variants() {
        let (mut registry, _) = ThemeRegistry::discover(&ThemeSearchRoots::default());
        let selection = registry
            .prepare_selection("win98", "cosmic", ThemeMode::Light)
            .expect("both chosen variants should exist");
        registry.activate(selection);
        assert_eq!(
            registry
                .active_variant()
                .map(|active| active.theme_id.as_str()),
            Some("win98")
        );
        let generation = registry.generation();
        registry
            .set_active_mode(ThemeMode::Dark)
            .expect("cached dark variant should switch without loading");
        assert_eq!(registry.generation(), generation + 1);
        assert_eq!(
            registry
                .active_variant()
                .map(|active| active.theme_id.as_str()),
            Some("cosmic")
        );
    }

    #[test]
    fn failed_prepare_does_not_change_active_theme() {
        let (mut registry, _) = ThemeRegistry::discover(&ThemeSearchRoots::default());
        let selection = registry
            .prepare_selection("jpeg-viewer", "jpeg-viewer", ThemeMode::Light)
            .unwrap();
        registry.activate(selection);
        let generation = registry.generation();
        assert!(
            registry
                .prepare_selection("win98", "missing-theme", ThemeMode::Dark)
                .is_err()
        );
        assert_eq!(registry.generation(), generation);
        assert_eq!(
            registry
                .active_variant()
                .map(|active| active.theme_id.as_str()),
            Some("jpeg-viewer")
        );
    }

    #[test]
    fn failed_reload_keeps_cached_definition_and_active_variant() {
        use std::fs;
        use std::sync::atomic::{AtomicUsize, Ordering};

        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let unique = NEXT.fetch_add(1, Ordering::Relaxed);
        let directory = std::env::temp_dir().join(format!(
            "jpeg-viewer-theme-reload-{}-{unique}",
            std::process::id()
        ));
        fs::create_dir_all(&directory).unwrap();
        let file = directory.join("theme.toml");
        let valid = r##"
[theme]
id = "reload-test"
name = "Reload Test"
version = "1.0.0"
schema_version = 1
[light.colors]
window = "#FFFFFF"
panel = "#EEEEEE"
surface = "#FFFFFF"
text = "#111111"
accent = "#00857B"
[dark.colors]
window = "#222222"
panel = "#202020"
surface = "#282828"
text = "#EEEEEE"
accent = "#5DDCCA"
"##;
        fs::write(&file, valid).unwrap();

        let mut registry = ThemeRegistry::default();
        registry.load_file(&file).unwrap();
        let selection = registry
            .prepare_selection("reload-test", "reload-test", ThemeMode::Light)
            .unwrap();
        registry.activate(selection);
        let generation = registry.generation();
        let original = Arc::clone(registry.get("reload-test").unwrap());

        fs::write(&file, "[theme\nid = ").unwrap();
        assert!(registry.reload_file(&file).is_err());
        assert_eq!(registry.generation(), generation);
        assert!(Arc::ptr_eq(registry.get("reload-test").unwrap(), &original));
        assert_eq!(
            registry
                .active_variant()
                .map(|active| active.theme_id.as_str()),
            Some("reload-test")
        );

        let _ = fs::remove_dir_all(directory);
    }

    #[test]
    fn prepared_reload_does_not_mutate_registry_until_commit() {
        use std::fs;
        use std::sync::atomic::{AtomicUsize, Ordering};

        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let unique = NEXT.fetch_add(1, Ordering::Relaxed);
        let directory = std::env::temp_dir().join(format!(
            "jpeg-viewer-theme-prepared-reload-{}-{unique}",
            std::process::id()
        ));
        fs::create_dir_all(&directory).unwrap();
        let file = directory.join("theme.toml");
        let source = |window: &str| {
            format!(
                r##"
[theme]
id = "prepared-reload-test"
name = "Prepared Reload Test"
version = "1.0.0"
schema_version = 1
[light.colors]
window = "{window}"
panel = "#EEEEEE"
surface = "#FFFFFF"
text = "#111111"
accent = "#00857B"
[dark.colors]
window = "#222222"
panel = "#202020"
surface = "#282828"
text = "#EEEEEE"
accent = "#5DDCCA"
"##
            )
        };
        fs::write(&file, source("#FFFFFF")).unwrap();

        let mut registry = ThemeRegistry::default();
        registry.load_file(&file).unwrap();
        let initial = registry.get("prepared-reload-test").unwrap().clone();
        let selection = registry
            .prepare_selection(
                "prepared-reload-test",
                "prepared-reload-test",
                ThemeMode::Light,
            )
            .unwrap();
        registry.activate(selection);
        let generation = registry.generation();

        fs::write(&file, source("#FAFAFA")).unwrap();
        let prepared = registry.prepare_reload_file(&file).unwrap();
        assert!(prepared.changes_active_variant());
        assert_eq!(registry.generation(), generation);
        assert!(Arc::ptr_eq(
            registry.get("prepared-reload-test").unwrap(),
            &initial
        ));

        let candidate = prepared.definition().clone();
        registry.commit_reload(prepared).unwrap();
        assert_eq!(registry.generation(), generation + 1);
        assert!(Arc::ptr_eq(
            registry.get("prepared-reload-test").unwrap(),
            &candidate
        ));
        assert_eq!(
            registry
                .active_variant()
                .map(|active| active.theme_id.as_str()),
            Some("prepared-reload-test")
        );

        let _ = fs::remove_dir_all(directory);
    }

    #[test]
    fn stale_prepared_reload_cannot_overwrite_a_newer_registry_generation() {
        use std::fs;
        use std::sync::atomic::{AtomicUsize, Ordering};

        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let unique = NEXT.fetch_add(1, Ordering::Relaxed);
        let directory = std::env::temp_dir().join(format!(
            "jpeg-viewer-theme-stale-reload-{}-{unique}",
            std::process::id()
        ));
        fs::create_dir_all(&directory).unwrap();
        let file = directory.join("theme.toml");
        let source = r##"
[theme]
id = "stale-reload-test"
name = "Stale Reload Test"
version = "1.0.0"
schema_version = 1
[light.colors]
window = "#FFFFFF"
panel = "#EEEEEE"
surface = "#FFFFFF"
text = "#111111"
accent = "#00857B"
[dark.colors]
window = "#222222"
panel = "#202020"
surface = "#282828"
text = "#EEEEEE"
accent = "#5DDCCA"
"##;
        fs::write(&file, source).unwrap();
        let mut registry = ThemeRegistry::default();
        registry.load_file(&file).unwrap();
        let prepared = registry.prepare_reload_file(&file).unwrap();
        let selection = registry
            .prepare_selection("stale-reload-test", "stale-reload-test", ThemeMode::Light)
            .unwrap();
        registry.activate(selection);
        let generation = registry.generation();
        assert!(registry.commit_reload(prepared).is_err());
        assert_eq!(registry.generation(), generation);

        let _ = fs::remove_dir_all(directory);
    }
}
