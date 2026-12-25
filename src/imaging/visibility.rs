//! Central visibility rules from `visibility.json` in the app config
//! directory. Nothing here modifies user files or filesystem attributes.
use crate::app::workspace::tag_index;
use serde::Deserialize;
use serde_json::Value;
use std::{
    collections::{HashMap, HashSet},
    fmt, fs,
    path::{Path, PathBuf},
    sync::{Mutex, OnceLock},
    time::{Duration, Instant, SystemTime},
};

#[derive(Clone, Default, Deserialize)]
#[serde(default)]
pub struct Config {
    #[allow(dead_code)]
    #[serde(default = "current_config_version")]
    version: u32,
    dot_hidden: bool,
    os_hidden: bool,
    windows_system: bool,
    hidden_files: bool,
    nomedia: bool,
    hide_nomedia_folders: bool,
    exclusions_enabled: bool,
    headers: Vec<Header>,
    always_show: Vec<PathBuf>,
}

#[derive(Clone, Default, Deserialize)]
#[serde(default)]
pub struct Header {
    id: String,
    name: String,
    color: String,
    enabled: bool,
    files: Vec<PathBuf>,
    folders: Vec<PathBuf>,
    keywords: Vec<Keyword>,
    metadata_tags: MetadataTagRules,
}

/// Metadata rules attached to one exclusion header.
#[derive(Clone, Default, Deserialize)]
#[serde(default)]
struct MetadataTagRules {
    /// Whether one matching rule is enough, or every rule must match.
    mode: TagMatchMode,
    rules: Vec<MetadataTagRule>,
}

#[derive(Clone, Copy, Default, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
enum TagMatchMode {
    #[default]
    Any,
    All,
}

#[derive(Clone, Default, Deserialize)]
#[serde(default)]
struct MetadataTagRule {
    /// Lowercase metadata field name as exposed by the tag index, e.g. `keyword`.
    field: String,
    /// Value to find in that field.
    value: String,
    /// When true, the complete metadata value must match.
    exact: bool,
}

impl MetadataTagRule {
    fn matches(&self, tags: &[(String, String)]) -> bool {
        let field = self.field.trim();
        let value = self.value.trim().to_lowercase();
        if field.is_empty() || value.is_empty() {
            return false;
        }
        tags.iter().any(|(name, actual)| {
            name.eq_ignore_ascii_case(field)
                && if self.exact {
                    actual == &value
                } else {
                    actual.contains(value.as_str())
                }
        })
    }
}

impl MetadataTagRules {
    fn matching_rules(&self, tags: &[(String, String)]) -> Vec<&MetadataTagRule> {
        if self.rules.is_empty() {
            return Vec::new();
        }
        let matched = self
            .rules
            .iter()
            .map(|rule| rule.matches(tags))
            .collect::<Vec<_>>();
        let applies = match self.mode {
            TagMatchMode::Any => matched.iter().any(|matched| *matched),
            TagMatchMode::All => matched.iter().all(|matched| *matched),
        };
        if !applies {
            return Vec::new();
        }
        self.rules
            .iter()
            .zip(matched)
            .filter_map(|(rule, matched)| matched.then_some(rule))
            .collect()
    }
}

#[derive(Clone, Default, Deserialize)]
#[serde(default)]
pub struct Keyword {
    text: String,
    exact: bool,
    /// "files", "folders", or empty for both.
    applies_to: String,
    /// `text` prepared for matching on first use.
    #[serde(skip)]
    pattern: OnceLock<Pattern>,
}

#[derive(Clone)]
enum Pattern {
    Plain(String),
    Wildcard(Vec<char>),
}

impl Pattern {
    /// `*` matches any run of characters and `?` exactly one. Without `exact`,
    /// the pattern may match anywhere in the name.
    fn new(text: &str, exact: bool) -> Self {
        let text = text.to_lowercase();
        if !text.contains(['*', '?']) {
            Self::Plain(text)
        } else if exact {
            Self::Wildcard(text.chars().collect())
        } else {
            Self::Wildcard(format!("*{text}*").chars().collect())
        }
    }
}

fn wildcard_matches(pattern: &[char], name: &[char]) -> bool {
    let (mut p, mut n) = (0, 0);
    // The last `*` seen and how far into the name it currently reaches.
    let mut star: Option<(usize, usize)> = None;
    while n < name.len() {
        if pattern.get(p) == Some(&'*') {
            star = Some((p, n));
            p += 1;
        } else if pattern.get(p).is_some_and(|&c| c == '?' || c == name[n]) {
            p += 1;
            n += 1;
        } else if let Some((star_p, star_n)) = star {
            p = star_p + 1;
            n = star_n + 1;
            star = Some((star_p, n));
        } else {
            return false;
        }
    }
    pattern[p..].iter().all(|&c| c == '*')
}

impl Keyword {
    fn matches(&self, path: &Path, is_dir: bool) -> bool {
        let skipped = if is_dir { "files" } else { "folders" };
        if self.text.is_empty() || self.applies_to == skipped {
            return false;
        }
        let Some(name) = path.file_name() else { return false };
        let name = name.to_string_lossy().to_lowercase();
        match self.pattern.get_or_init(|| Pattern::new(&self.text, self.exact)) {
            Pattern::Plain(text) if self.exact => name == *text,
            Pattern::Plain(text) => name.contains(text.as_str()),
            Pattern::Wildcard(pattern) => {
                wildcard_matches(pattern, &name.chars().collect::<Vec<_>>())
            }
        }
    }
}

/// The exclusion-list rule that matched.
#[derive(Clone, Debug, PartialEq)]
pub enum Rule {
    File(PathBuf),
    Folder(PathBuf),
    Keyword(String),
    MetadataTag {
        field: String,
        value: String,
        exact: bool,
    },
}

/// Why an item is hidden.
#[derive(Clone, Debug, PartialEq)]
pub enum Reason {
    OsHidden,
    HiddenFile,
    NoMedia,
    List {
        header_id: String,
        header: String,
        rule: Rule,
    },
}

impl Reason {
    /// Position of the layer that produced this reason.
    fn layer(&self) -> u8 {
        match self {
            Self::OsHidden => 0,
            Self::HiddenFile => 1,
            Self::NoMedia => 2,
            Self::List { .. } => 3,
        }
    }
}

impl fmt::Display for Reason {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::OsHidden => f.write_str("operating system hidden"),
            Self::HiddenFile => f.write_str(".hidden"),
            Self::NoMedia => f.write_str(".nomedia"),
            Self::List { header, rule, .. } => match rule {
                Rule::File(path) => write!(f, "{header} / file / {}", path.display()),
                Rule::Folder(path) => write!(f, "{header} / folder / {}", path.display()),
                Rule::Keyword(text) => write!(f, "{header} / keyword / {text}"),
                Rule::MetadataTag { field, value, exact } => {
                    if *exact {
                        write!(f, "{header} / metadata tag / {field} = {value}")
                    } else {
                        write!(f, "{header} / metadata tag / {field} contains {value}")
                    }
                }
            },
        }
    }
}

const CONFIG_VERSION: u32 = 1;

fn current_config_version() -> u32 {
    CONFIG_VERSION
}

#[cfg(test)]
const HEADER_NSFW_ID: &str = "header-nsfw";
#[cfg(test)]
const HEADER_SKETCHY_ID: &str = "header-sketchy";
#[cfg(test)]
const HEADER_PRIVATE_ID: &str = "header-private";

/// Written on first run so the three default headers exist and can be edited.
/// Every filtering layer starts off, so nothing is hidden until enabled.
const DEFAULT_CONFIG: &str = r##"{
  "version": 1,
  "dot_hidden": false, "os_hidden": false, "windows_system": false,
  "hidden_files": false, "nomedia": false, "hide_nomedia_folders": false,
  "exclusions_enabled": false,
  "headers": [
    { "id": "header-nsfw", "name": "NSFW", "color": "#d93025", "enabled": true, "files": [], "folders": [], "keywords": [], "metadata_tags": { "mode": "any", "rules": [] } },
    { "id": "header-sketchy", "name": "Sketchy", "color": "#e8901c", "enabled": true, "files": [], "folders": [], "keywords": [], "metadata_tags": { "mode": "any", "rules": [] } },
    { "id": "header-private", "name": "Private", "color": "#8e44ad", "enabled": true, "files": [], "folders": [], "keywords": [], "metadata_tags": { "mode": "any", "rules": [] } }
  ],
  "always_show": []
}
"##;

struct Loaded {
    checked: Instant,
    modified: Option<SystemTime>,
    base: &'static Config,
    config: &'static Config,
    generation: u64,
    /// Changes whenever the effective rules are reloaded or session overrides change.
    revision: u64,
}

/// Temporary quick-control overrides. Never written to disk.
#[derive(Clone, Default)]
pub struct Session {
    pub show_all: bool,
    pub show_os: bool,
    pub show_markers: bool,
    pub list: Option<bool>,
    /// Session-only enabled overrides, keyed by stable header ID.
    pub headers: HashMap<String, bool>,
}

static SESSION: Mutex<Option<(u64, Session)>> = Mutex::new(None);

fn current_session() -> (u64, Session) {
    SESSION.lock().unwrap_or_else(|p| p.into_inner()).clone().unwrap_or_default()
}

pub fn session() -> Session {
    current_session().1
}

pub fn set_session(session: Session) {
    let generation = current_session().0 + 1;
    *SESSION.lock().unwrap_or_else(|p| p.into_inner()) = Some((generation, session));
    path_cache().lock().unwrap_or_else(|p| p.into_inner()).clear();
}

fn apply(mut config: Config, session: &Session) -> Config {
    if session.show_all || session.show_os {
        config.dot_hidden = false;
        config.os_hidden = false;
        config.windows_system = false;
    }
    if session.show_all || session.show_markers {
        config.hidden_files = false;
        config.nomedia = false;
    }
    config.exclusions_enabled =
        !session.show_all && session.list.unwrap_or(config.exclusions_enabled);
    for header in &mut config.headers {
        if let Some(enabled) = session.headers.get(&header.id) {
            header.enabled = *enabled;
        }
    }
    config
}

/// A saved top-level switch.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Switch {
    DotHidden,
    OsHidden,
    WindowsSystem,
    HiddenFiles,
    Nomedia,
    HideNomediaFolders,
    Exclusions,
}

impl Switch {
    const ALL: [Self; 7] = [
        Self::DotHidden,
        Self::OsHidden,
        Self::WindowsSystem,
        Self::HiddenFiles,
        Self::Nomedia,
        Self::HideNomediaFolders,
        Self::Exclusions,
    ];

    fn key(self) -> &'static str {
        match self {
            Self::DotHidden => "dot_hidden",
            Self::OsHidden => "os_hidden",
            Self::WindowsSystem => "windows_system",
            Self::HiddenFiles => "hidden_files",
            Self::Nomedia => "nomedia",
            Self::HideNomediaFolders => "hide_nomedia_folders",
            Self::Exclusions => "exclusions_enabled",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::DotHidden => "Hide names that start with a dot",
            Self::OsHidden => "Hide items marked Hidden by the operating system",
            Self::WindowsSystem => "Hide Windows system items",
            Self::HiddenFiles => "Follow .hidden files",
            Self::Nomedia => "Hide images in folders with a .nomedia file",
            Self::HideNomediaFolders => "Also hide the .nomedia folders themselves",
            Self::Exclusions => "Apply the exclusion list",
        }
    }

    /// Whether this switch can have an effect on the current platform.
    pub fn applies_here(self) -> bool {
        match self {
            Self::OsHidden => cfg!(any(windows, target_os = "macos")),
            Self::WindowsSystem => cfg!(windows),
            _ => true,
        }
    }

    fn get(self, config: &Config) -> bool {
        match self {
            Self::DotHidden => config.dot_hidden,
            Self::OsHidden => config.os_hidden,
            Self::WindowsSystem => config.windows_system,
            Self::HiddenFiles => config.hidden_files,
            Self::Nomedia => config.nomedia,
            Self::HideNomediaFolders => config.hide_nomedia_folders,
            Self::Exclusions => config.exclusions_enabled,
        }
    }
}

/// The saved state of each switch, ignoring temporary overrides.
pub fn saved_switches() -> Vec<(Switch, bool)> {
    config();
    let base = base_config();
    Switch::ALL.iter().map(|&switch| (switch, switch.get(base))).collect()
}

/// Each header's stable ID, name, hex color and saved state.
pub fn saved_headers() -> Vec<(String, String, String, bool)> {
    config();
    base_config()
        .headers
        .iter()
        .map(|header| {
            (
                header.id.clone(),
                header.name.clone(),
                header.display_color().to_owned(),
                header.enabled,
            )
        })
        .collect()
}

impl Header {
    fn display_color(&self) -> &str {
        match (self.color.as_str(), self.id.as_str()) {
            ("", "header-nsfw") => "#d93025",
            ("", "header-sketchy") => "#e8901c",
            ("", "header-private") => "#8e44ad",
            (color, _) => color,
        }
    }
}

/// Changes one boolean at the top level, or `enabled` on the header with this ID.
/// Works on raw JSON so every other field is kept.
fn set_flag(bytes: &[u8], header: Option<&str>, key: &str, value: bool) -> Result<Vec<u8>, String> {
    let mut root: Value = serde_json::from_slice(bytes).map_err(|e| e.to_string())?;
    let target = match header {
        Some(id) => root
            .get_mut("headers")
            .and_then(Value::as_array_mut)
            .and_then(|headers| headers.iter_mut().find(|h| h["id"] == id))
            .ok_or("header not found in visibility.json")?,
        None => &mut root,
    };
    target
        .as_object_mut()
        .ok_or("visibility.json has an unexpected shape")?
        .insert(key.into(), value.into());
    serde_json::to_vec_pretty(&root).map_err(|e| e.to_string())
}

fn edit_config_file(
    path: &Path,
    update: impl FnOnce(&[u8]) -> Result<Vec<u8>, String>,
) -> Result<Edit, String> {
    let raw = fs::read(path).map_err(|error| error.to_string())?;
    let (before, _) = migrate_config(&raw)?;
    let after = update(&before)?;
    save(path, &after)?;
    Ok((before, after))
}

fn save_flag(header_id: Option<&str>, key: &str, value: bool) -> Result<(), String> {
    config();
    let file = config_file().ok_or("no config directory")?;
    edit_config_file(&file, |before| set_flag(before, header_id, key, value))?;
    // Older hides can no longer be undone safely once the file has moved on.
    UNDO.lock().unwrap_or_else(|p| p.into_inner()).clear();
    Ok(())
}

/// Saves a switch and drops any temporary override that would mask it.
pub fn set_switch(switch: Switch, value: bool) -> Result<(), String> {
    save_flag(None, switch.key(), value)?;
    if switch == Switch::Exclusions {
        let mut temporary = session();
        if temporary.list.take().is_some() {
            set_session(temporary);
        }
    }
    Ok(())
}

/// Saves whether a header is on and drops its temporary override.
pub fn set_header(id: &str, value: bool) -> Result<(), String> {
    save_flag(Some(id), "enabled", value)?;
    let mut temporary = session();
    if temporary.headers.remove(id).is_some() {
        set_session(temporary);
    }
    Ok(())
}

/// For the quick controls: whether the list is on, then each header's stable ID,
/// name, hex color and effective state.
pub fn header_states() -> (bool, Vec<(String, String, String, bool)>) {
    config();
    let session = session();
    let base = base_config();
    let headers = base.headers.iter().map(|header| {
        let enabled = session.headers.get(&header.id).copied().unwrap_or(header.enabled);
        (
            header.id.clone(),
            header.name.clone(),
            header.display_color().to_owned(),
            enabled,
        )
    });
    (session.list.unwrap_or(base.exclusions_enabled), headers.collect())
}

fn config_file() -> Option<PathBuf> {
    // Tests must not read or create the real user's file.
    if cfg!(test) {
        return None;
    }
    dirs::config_dir().map(|dir| dir.join("Jpeg Viewer").join("visibility.json"))
}

/// Why the last attempt to load `visibility.json` failed, if it did.
static PROBLEM: Mutex<Option<String>> = Mutex::new(None);

fn parse_config(bytes: &[u8]) -> Result<Config, String> {
    serde_json::from_slice(bytes).map_err(|error| error.to_string())
}

/// Adds the current schema version and stable IDs to older files. Existing IDs
/// are retained, and duplicate or empty IDs are replaced exactly once on disk.
fn migrate_config(bytes: &[u8]) -> Result<(Vec<u8>, bool), String> {
    let mut root: Value = serde_json::from_slice(bytes).map_err(|error| error.to_string())?;
    let object = root
        .as_object_mut()
        .ok_or("visibility.json must contain a JSON object")?;
    let version = object.get("version").and_then(Value::as_u64).unwrap_or(0);
    if version > u64::from(CONFIG_VERSION) {
        return Err(format!(
            "visibility.json uses version {version}, newer than supported version {CONFIG_VERSION}"
        ));
    }

    let mut changed = false;
    if version < u64::from(CONFIG_VERSION) {
        object.insert("version".into(), CONFIG_VERSION.into());
        changed = true;
    }

    let mut used_ids = HashSet::new();
    if let Some(headers) = object.get_mut("headers").and_then(Value::as_array_mut) {
        for header in headers {
            let Some(header_object) = header.as_object_mut() else {
                continue;
            };
            let existing = header_object
                .get("id")
                .and_then(Value::as_str)
                .filter(|id| !id.trim().is_empty());
            if let Some(id) = existing
                && used_ids.insert(id.to_owned())
            {
                continue;
            }
            let suggested_id = header_object
                .get("name")
                .and_then(Value::as_str)
                .and_then(builtin_header_id);
            let id = match suggested_id {
                Some(id) if used_ids.insert(id.to_owned()) => id.to_owned(),
                _ => generate_header_id(&mut used_ids),
            };
            header_object.insert("id".into(), id.into());
            changed = true;
        }
    }

    if changed {
        serde_json::to_vec_pretty(&root)
            .map(|updated| (updated, true))
            .map_err(|error| error.to_string())
    } else {
        Ok((bytes.to_vec(), false))
    }
}

fn builtin_header_id(name: &str) -> Option<&'static str> {
    match name {
        "NSFW" => Some("header-nsfw"),
        "Sketchy" => Some("header-sketchy"),
        "Private" => Some("header-private"),
        _ => None,
    }
}

fn generate_header_id(used_ids: &mut HashSet<String>) -> String {
    loop {
        let id = format!("header-{:032x}", rand::random::<u128>());
        if used_ids.insert(id.clone()) {
            return id;
        }
    }
}

fn read_config(path: &Path) -> Option<Config> {
    let parsed = fs::read(path)
        .map_err(|error| error.to_string())
        .and_then(|bytes| {
            let (migrated, changed) = migrate_config(&bytes)?;
            if changed {
                atomic_write(path, &migrated)?;
            }
            parse_config(&migrated)
        });
    if let Err(error) = &parsed {
        eprintln!("Could not load visibility.json: {error}");
    }
    *PROBLEM.lock().unwrap_or_else(|p| p.into_inner()) = parsed.as_ref().err().cloned();
    parsed.ok()
}

/// A load failure to show in the UI. While it lasts, the last valid rules stay
/// in force, which means none if the file was already invalid at startup.
pub fn problem() -> Option<String> {
    config();
    PROBLEM.lock().unwrap_or_else(|p| p.into_inner()).clone()
}

fn create_default(path: &Path) {
    if path.exists() {
        return;
    }
    let written = path
        .parent()
        .map_or(Ok(()), |parent| {
            fs::create_dir_all(parent).map_err(|error| error.to_string())
        })
        .and_then(|()| atomic_write(path, DEFAULT_CONFIG.as_bytes()));
    if let Err(error) = written {
        eprintln!("Could not create visibility.json: {error}");
    }
}

/// Current rules, reloaded when the file changes (checked every 2 seconds).
/// Each accepted edit is leaked so scans in progress keep a stable reference;
/// the cost is a few kilobytes per manual edit.
pub fn config() -> &'static Config {
    let file = config_file();
    let modified = || file.as_deref().and_then(|p| fs::metadata(p).ok()?.modified().ok());
    let mut state = STATE
        .get_or_init(|| {
            if let Some(path) = &file {
                create_default(path);
            }
            let config = file.as_deref().and_then(read_config).unwrap_or_default();
            let base: &'static Config = Box::leak(Box::new(config));
            Mutex::new(Loaded {
                checked: Instant::now(),
                modified: modified(),
                base,
                config: base,
                generation: 0,
                revision: 0,
            })
        })
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    let mut changed = false;
    if state.checked.elapsed() >= Duration::from_secs(2) {
        state.checked = Instant::now();
        let latest = modified();
        if latest != state.modified {
            state.modified = latest;
            // An invalid or half-saved edit keeps the previous rules.
            if let Some(config) = file.as_deref().and_then(read_config) {
                state.base = Box::leak(Box::new(config));
                changed = true;
            }
        }
    }
    let (generation, session) = current_session();
    if changed || generation != state.generation {
        state.generation = generation;
        state.revision = state.revision.wrapping_add(1);
        state.config = Box::leak(Box::new(apply(state.base.clone(), &session)));
    }
    let config = state.config;
    drop(state);
    // External edits are detected here. Discard cached path decisions at the
    // same time so search and other open views see the newly loaded rules.
    if changed {
        path_cache().lock().unwrap_or_else(|p| p.into_inner()).clear();
    }
    config
}

static STATE: OnceLock<Mutex<Loaded>> = OnceLock::new();

/// The saved rules without quick-control overrides. Call `config` first.
fn base_config() -> &'static Config {
    STATE
        .get()
        .map_or_else(config, |state| state.lock().unwrap_or_else(|p| p.into_inner()).base)
}

/// Contents of the config file before and after one hide.
type Edit = (Vec<u8>, Vec<u8>);

/// Hides that can still be reverted, newest last.
static UNDO: Mutex<Vec<Edit>> = Mutex::new(Vec::new());

const UNDO_LIMIT: usize = 20;

fn push_undo(stack: &mut Vec<Edit>, edit: Edit) {
    // Hiding something that was already hidden changes nothing to revert.
    if edit.0 == edit.1 {
        return;
    }
    if stack.len() == UNDO_LIMIT {
        stack.remove(0);
    }
    stack.push(edit);
}

/// Takes the newest hide, unless the file has been edited since. After an
/// outside edit no older entry is safe to restore, so all are dropped.
fn pop_undo(stack: &mut Vec<Edit>, current: &[u8]) -> Result<Edit, String> {
    let edit = stack.pop().ok_or("nothing to undo")?;
    if edit.1 != current {
        stack.clear();
        return Err("visibility.json changed since".into());
    }
    Ok(edit)
}

/// Adds exact file rules to a header and turns that header and the list on.
/// Works on raw JSON so fields this version does not know are kept.
fn add_file_rules(bytes: &[u8], header_id: &str, paths: &[PathBuf]) -> Result<Vec<u8>, String> {
    let mut root: Value = serde_json::from_slice(bytes).map_err(|e| e.to_string())?;
    let target = root
        .get_mut("headers")
        .and_then(Value::as_array_mut)
        .and_then(|headers| headers.iter_mut().find(|h| h["id"] == header_id))
        .and_then(Value::as_object_mut)
        .ok_or("header not found in visibility.json")?;
    target.insert("enabled".into(), true.into());
    let files = target
        .entry("files")
        .or_insert_with(|| Value::Array(Vec::new()))
        .as_array_mut()
        .ok_or("\"files\" is not a list")?;
    for path in paths {
        let rule = Value::from(path.to_str().ok_or("path is not valid Unicode")?);
        if !files.contains(&rule) {
            files.push(rule);
        }
    }
    root["exclusions_enabled"] = true.into();
    serde_json::to_vec_pretty(&root).map_err(|e| e.to_string())
}

/// Writes a replacement through a sibling temporary file.
fn atomic_write(path: &Path, bytes: &[u8]) -> Result<(), String> {
    let temporary = path.with_extension("json.tmp");
    fs::write(&temporary, bytes)
        .and_then(|()| fs::rename(&temporary, path))
        .map_err(|e| e.to_string())
}

/// Replaces the file atomically and makes the next `config` call reread it.
fn save(path: &Path, bytes: &[u8]) -> Result<(), String> {
    atomic_write(path, bytes)?;
    if let Some(state) = STATE.get() {
        let mut state = state.lock().unwrap_or_else(|p| p.into_inner());
        state.modified = None;
        state.checked = Instant::now()
            .checked_sub(Duration::from_secs(3))
            .unwrap_or(state.checked);
    }
    path_cache().lock().unwrap_or_else(|p| p.into_inner()).clear();
    Ok(())
}

/// Drops temporary switches that would stop a new rule from applying. "Show all"
/// stays, because it asks to see everything. Returns true if anything was off.
fn release_overrides(session: &mut Session, header_id: &str) -> bool {
    let list_off = session.list.take() == Some(false);
    let header_off = session.headers.remove(header_id) == Some(false);
    list_off || header_off
}

pub fn hide(header_id: &str, paths: &[PathBuf]) -> Result<(), String> {
    if paths.is_empty() {
        return Err("only files can be hidden".into());
    }
    config();
    let file = config_file().ok_or("no config directory")?;
    let edit = edit_config_file(&file, |before| add_file_rules(before, header_id, paths))?;
    push_undo(&mut UNDO.lock().unwrap_or_else(|p| p.into_inner()), edit);
    let mut temporary = session();
    if release_overrides(&mut temporary, header_id) {
        set_session(temporary);
    }
    Ok(())
}

pub fn can_undo() -> bool {
    !UNDO.lock().unwrap_or_else(|p| p.into_inner()).is_empty()
}

/// Reverts the newest hide. Call again to go further back.
pub fn undo_hide() -> Result<(), String> {
    let file = config_file().ok_or("no config directory")?;
    let current = fs::read(&file).map_err(|e| e.to_string())?;
    let mut stack = UNDO.lock().unwrap_or_else(|p| p.into_inner());
    let edit = pop_undo(&mut stack, &current)?;
    if let Err(error) = save(&file, &edit.0) {
        stack.push(edit);
        return Err(error);
    }
    Ok(())
}

impl Config {
    /// Visibility of an image inside an archive, judged by the names on its
    /// path there. Only the dot-prefix layer and keyword rules apply: marker
    /// files and exact path rules refer to the filesystem.
    pub fn member_visible(&self, name: &str) -> bool {
        let mut parts = name
            .split(['/', '\\'])
            .filter(|part| !matches!(*part, "" | "." | ".."))
            .peekable();
        while let Some(part) = parts.next() {
            let is_dir = parts.peek().is_some();
            if self.dot_hidden && part.starts_with('.') {
                return false;
            }
            let listed = self.exclusions_enabled
                && self.headers.iter().filter(|h| h.enabled).any(|header| {
                    header.keywords.iter().any(|k| k.matches(Path::new(part), is_dir))
                });
            if listed {
                return false;
            }
        }
        true
    }

    /// Exclusion-list matches for one path component, including indexed metadata.
    fn list_reasons(&self, path: &Path, is_dir: bool, out: &mut Vec<Reason>) {
        let needs_tags = self.exclusions_enabled
            && self.headers.iter().any(|header| {
                header.enabled && !header.metadata_tags.rules.is_empty()
            });
        let tags = if !is_dir && needs_tags {
            tag_index::lookup(path)
        } else {
            None
        };
        self.list_reasons_with_tags(
            path,
            is_dir,
            tags.as_deref().map(|tags| tags.as_slice()),
            out,
        );
    }

    fn list_reasons_with_tags(
        &self,
        path: &Path,
        is_dir: bool,
        tags: Option<&[(String, String)]>,
        out: &mut Vec<Reason>,
    ) {
        if !self.exclusions_enabled {
            return;
        }
        for header in self.headers.iter().filter(|h| h.enabled) {
            let mut push = |rule| {
                out.push(Reason::List {
                    header_id: header.id.clone(),
                    header: header.name.clone(),
                    rule,
                });
            };
            let rules = if is_dir { &header.folders } else { &header.files };
            if rules.iter().any(|rule| rule == path) {
                let found = path.to_path_buf();
                push(if is_dir { Rule::Folder(found) } else { Rule::File(found) });
            }
            for keyword in header.keywords.iter().filter(|k| k.matches(path, is_dir)) {
                push(Rule::Keyword(keyword.text.clone()));
            }
            if !is_dir {
                for rule in header
                    .metadata_tags
                    .matching_rules(tags.unwrap_or_default())
                {
                    push(Rule::MetadataTag {
                        field: rule.field.clone(),
                        value: rule.value.clone(),
                        exact: rule.exact,
                    });
                }
            }
        }
    }

    #[allow(unused_variables)]
    fn os_hidden(&self, path: &Path) -> bool {
        if self.dot_hidden && path.file_name().is_some_and(|n| n.to_string_lossy().starts_with('.')) {
            return true;
        }
        #[cfg(windows)]
        {
            use std::os::windows::fs::MetadataExt;
            let mask = if self.os_hidden { 0x2 } else { 0 } | if self.windows_system { 0x4 } else { 0 };
            if mask != 0 && fs::metadata(path).is_ok_and(|m| m.file_attributes() & mask != 0) {
                return true;
            }
        }
        #[cfg(target_os = "macos")]
        {
            use std::os::macos::fs::MetadataExt;
            if self.os_hidden && fs::metadata(path).is_ok_and(|m| m.st_flags() & 0x8000 != 0) {
                return true;
            }
        }
        false
    }
}

/// Per-directory state, so markers and ancestors are checked once per scan.
pub struct DirFilter<'a> {
    config: &'a Config,
    listed: HashSet<String>,
    nomedia: bool,
    ancestor_reasons: Vec<Reason>,
}

impl<'a> DirFilter<'a> {
    pub fn new(config: &'a Config, dir: &Path) -> Self {
        let listed = config
            .hidden_files
            .then(|| fs::read_to_string(dir.join(".hidden")).ok())
            .flatten()
            .map(|text| text.lines().filter(|l| !l.is_empty()).map(str::to_owned).collect())
            .unwrap_or_default();
        let nomedia = config.nomedia && dir.ancestors().any(|a| a.join(".nomedia").is_file());
        let mut ancestor_reasons = Vec::new();
        for ancestor in dir.ancestors() {
            if !config.always_show.iter().any(|p| p == ancestor) {
                config.list_reasons(ancestor, true, &mut ancestor_reasons);
            }
        }
        Self { config, listed, nomedia, ancestor_reasons }
    }

    /// Every reason this child is hidden, in layer order. Empty means visible.
    pub fn reasons(&self, path: &Path, is_dir: bool) -> Vec<Reason> {
        let mut out = Vec::new();
        if self.config.os_hidden(path) {
            out.push(Reason::OsHidden);
        }
        if path.file_name().is_some_and(|n| self.listed.contains(&*n.to_string_lossy())) {
            out.push(Reason::HiddenFile);
        }
        if (!is_dir && self.nomedia)
            || (is_dir && self.config.nomedia && self.config.hide_nomedia_folders && path.join(".nomedia").is_file())
        {
            out.push(Reason::NoMedia);
        }
        // "Always show" overrides only the JPEG Viewer exclusion list.
        if !self.config.always_show.iter().any(|p| p == path) {
            out.extend(self.ancestor_reasons.iter().cloned());
            self.config.list_reasons(path, is_dir, &mut out);
        }
        out
    }

    pub fn is_visible(&self, path: &Path, is_dir: bool) -> bool {
        self.reasons(path, is_dir).is_empty()
    }
}

/// Every reason a path is hidden, counting its parent folders, without repeats
/// and in layer order.
fn collect_reasons(config: &Config, path: &Path) -> Vec<Reason> {
    // "Always show" also lifts exclusions inherited from parent folders, so
    // stored paths agree with what `DirFilter` shows in a folder listing.
    let unlisted;
    let config = if config.always_show.iter().any(|p| p == path) {
        unlisted = Config { exclusions_enabled: false, ..config.clone() };
        &unlisted
    } else {
        config
    };
    let is_dir = path.is_dir();
    let mut out: Vec<Reason> = Vec::new();
    for child in path.ancestors() {
        let Some(parent) = child.parent() else { continue };
        for reason in DirFilter::new(config, parent).reasons(child, child != path || is_dir) {
            if !out.contains(&reason) {
                out.push(reason);
            }
        }
    }
    out.sort_by_key(Reason::layer);
    out
}

#[cfg(test)]
fn check_path(config: &Config, path: &Path) -> bool {
    collect_reasons(config, path).is_empty()
}

type PathCache = Mutex<HashMap<PathBuf, (Instant, Option<u64>, Vec<Reason>)>>;

fn path_cache() -> &'static PathCache {
    static CACHE: OnceLock<PathCache> = OnceLock::new();
    CACHE.get_or_init(PathCache::default)
}

/// Cached briefly because the UI asks every frame; the expiry also picks up
/// marker file changes.
fn with_reasons<T>(path: &Path, read: impl FnOnce(&[Reason]) -> T) -> T {
    let config = config();
    let tag_generation = config.needs_tag_index().then(tag_index::generation);
    let mut cache = path_cache()
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    if let Some((checked, cached_generation, reasons)) = cache.get(path)
        && *cached_generation == tag_generation
        && checked.elapsed() < Duration::from_secs(5)
    {
        return read(reasons);
    }
    let reasons = collect_reasons(config, path);
    let result = read(&reasons);
    cache.insert(
        path.to_path_buf(),
        (Instant::now(), tag_generation, reasons),
    );
    result
}

impl Config {
    fn needs_tag_index(&self) -> bool {
        self.exclusions_enabled
            && self.headers.iter().any(|header| {
                header.enabled && !header.metadata_tags.rules.is_empty()
            })
    }
}

/// Whether active exclusion rules need the background metadata-tag index.
pub fn needs_tag_index() -> bool {
    config().needs_tag_index()
}

impl Config {
    fn has_active_filters(&self) -> bool {
        self.dot_hidden
            || self.os_hidden
            || self.windows_system
            || self.hidden_files
            || self.nomedia
            || (self.exclusions_enabled
                && self.headers.iter().any(|header| {
                    header.enabled
                        && (!header.files.is_empty()
                            || !header.folders.is_empty()
                            || !header.keywords.is_empty()
                            || !header.metadata_tags.rules.is_empty())
                }))
    }
}

/// Whether any effective visibility layer can currently hide a filesystem path.
/// Masonry uses this to keep its no-filter fast path when all layers are off.
pub fn has_active_filters() -> bool {
    config().has_active_filters()
}

/// Process-local revision of the effective visibility rules.
/// It changes after a saved-config reload or a session quick-control change.
pub fn revision() -> u64 {
    config();
    STATE
        .get()
        .map(|state| state.lock().unwrap_or_else(|p| p.into_inner()).revision)
        .unwrap_or_default()
}

/// Visibility of a stored path (recent, pinned, favorite), including hidden
/// parent folders. Metadata-tag results participate once indexed.
pub fn is_path_visible(path: &Path) -> bool {
    with_reasons(path, <[Reason]>::is_empty)
}

/// Why a stored or explicitly opened path is excluded. Empty means visible.
pub fn path_reasons(path: &Path) -> Vec<Reason> {
    with_reasons(path, <[Reason]>::to_vec)
}

pub fn visible_paths(paths: &[PathBuf]) -> Vec<PathBuf> {
    paths.iter().filter(|p| is_path_visible(p)).cloned().collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_config_has_three_headers_and_filters_nothing() {
        let config: Config = serde_json::from_str(DEFAULT_CONFIG).unwrap();
        assert_eq!(config.headers.len(), 3);
        assert!(!config.exclusions_enabled && !config.dot_hidden);
        assert!(!config.needs_tag_index());
        assert!(!config.has_active_filters());
    }

    #[test]
    fn active_filter_detection_ignores_empty_or_disabled_headers() {
        let empty_list = Config {
            exclusions_enabled: true,
            ..Default::default()
        };
        assert!(!empty_list.has_active_filters());

        let disabled_header = Config {
            exclusions_enabled: true,
            headers: vec![Header {
                enabled: false,
                files: vec![PathBuf::from("/private/a.jpg")],
                ..Default::default()
            }],
            ..Default::default()
        };
        assert!(!disabled_header.has_active_filters());

        let enabled_header = Config {
            exclusions_enabled: true,
            headers: vec![Header {
                enabled: true,
                files: vec![PathBuf::from("/private/a.jpg")],
                ..Default::default()
            }],
            ..Default::default()
        };
        assert!(enabled_header.has_active_filters());
    }

    #[test]
    fn keywords_match_plain_text_and_wildcards() {
        let matches = |text: &str, exact: bool, name: &str| {
            let keyword = Keyword { text: text.into(), exact, ..Default::default() };
            keyword.matches(Path::new(name), false)
        };
        assert!(matches("NSFW", false, "my-nsfw-pic.jpg"));
        assert!(!matches("nsfw", true, "nsfw.jpg"));
        assert!(matches("img_??.jpg", true, "IMG_07.jpg"));
        assert!(!matches("img_??.jpg", true, "img_007.jpg"));
        assert!(matches("trip*raw", false, "trip-2026-raw.jpg"));
        assert!(!matches("trip*raw", true, "trip-2026-raw.jpg"));
        assert!(matches("*a*ab", true, "aaab"));
        assert!(!matches("a?c", false, "ac"));
    }

    #[test]
    fn metadata_tag_rules_support_any_and_all_matching() {
        let tags = vec![
            ("keyword".to_owned(), "private beach".to_owned()),
            ("artist".to_owned(), "alice".to_owned()),
        ];
        let rule = |field: &str, value: &str, exact| MetadataTagRule {
            field: field.into(),
            value: value.into(),
            exact,
        };
        let any = MetadataTagRules {
            mode: TagMatchMode::Any,
            rules: vec![
                rule("keyword", "beach", false),
                rule("title", "confidential", true),
            ],
        };
        let all = MetadataTagRules {
            mode: TagMatchMode::All,
            rules: vec![
                rule("keyword", "private beach", true),
                rule("artist", "alice", true),
            ],
        };
        let all_missing_one = MetadataTagRules {
            mode: TagMatchMode::All,
            rules: vec![
                rule("keyword", "private beach", true),
                rule("artist", "bob", true),
            ],
        };

        assert_eq!(any.matching_rules(&tags).len(), 1);
        assert_eq!(all.matching_rules(&tags).len(), 2);
        assert!(all_missing_one.matching_rules(&tags).is_empty());
        assert!(!rule("keyword", "beach", true).matches(&tags));
    }

    #[test]
    fn metadata_tag_rules_deserialize_from_a_header() {
        let config: Config = serde_json::from_str(
            r#"{
                "exclusions_enabled": true,
                "headers": [{
                    "id": "header-private",
                    "name": "Private",
                    "enabled": true,
                    "metadata_tags": {
                        "mode": "all",
                        "rules": [{ "field": "keyword", "value": "private" }]
                    }
                }]
            }"#,
        )
        .unwrap();
        assert!(config.needs_tag_index());
        assert_eq!(config.headers[0].metadata_tags.mode, TagMatchMode::All);
        assert_eq!(config.headers[0].metadata_tags.rules.len(), 1);
    }

    #[test]
    fn metadata_tag_reasons_are_attached_to_the_matching_header() {
        let config = Config {
            exclusions_enabled: true,
            headers: vec![Header {
                id: "header-private".into(),
                name: "Private".into(),
                enabled: true,
                metadata_tags: MetadataTagRules {
                    mode: TagMatchMode::All,
                    rules: vec![
                        MetadataTagRule {
                            field: "keyword".into(),
                            value: "private".into(),
                            exact: false,
                        },
                        MetadataTagRule {
                            field: "artist".into(),
                            value: "alice".into(),
                            exact: true,
                        },
                    ],
                },
                ..Default::default()
            }],
            ..Default::default()
        };
        let tags = vec![
            ("keyword".to_owned(), "private collection".to_owned()),
            ("artist".to_owned(), "alice".to_owned()),
        ];
        let mut reasons = Vec::new();
        config.list_reasons_with_tags(
            Path::new("/photos/a.jpg"),
            false,
            Some(&tags),
            &mut reasons,
        );
        assert_eq!(reasons.len(), 2);
        assert!(reasons.iter().all(|reason| matches!(
            reason,
            Reason::List { header_id, rule: Rule::MetadataTag { .. }, .. }
                if header_id == "header-private"
        )));
    }

    #[test]
    fn invalid_config_reports_why() {
        let error = parse_config(b"{ \"headers\": [").err().unwrap();
        assert!(error.contains("line 1"), "{error}");
    }

    #[test]
    fn legacy_config_migration_adds_version_and_unique_stable_header_ids() {
        let legacy = br#"{
            "extra": "preserve me",
            "headers": [
                { "name": "Private", "enabled": true },
                { "id": "custom-id", "name": "NSFW", "enabled": false },
                { "id": "custom-id", "name": "Duplicate", "enabled": true }
            ]
        }"#;
        let (updated, changed) = migrate_config(legacy).unwrap();
        assert!(changed);
        let value: Value = serde_json::from_slice(&updated).unwrap();
        assert_eq!(value["version"], CONFIG_VERSION);
        assert_eq!(value["extra"], "preserve me");
        let headers = value["headers"].as_array().unwrap();
        let ids = headers
            .iter()
            .map(|header| header["id"].as_str().unwrap())
            .collect::<HashSet<_>>();
        assert_eq!(ids.len(), headers.len());
        assert!(headers
            .iter()
            .all(|header| !header["id"].as_str().unwrap().is_empty()));
        assert_eq!(headers[0]["id"], "header-private");
        assert_eq!(headers[1]["id"], "custom-id");

        let (again, changed_again) = migrate_config(&updated).unwrap();
        assert!(!changed_again);
        assert_eq!(again, updated);
    }

    #[test]
    fn migration_rejects_a_newer_config_version_without_rewriting_it() {
        let future = br#"{ "version": 2, "headers": [] }"#;
        assert!(migrate_config(future).is_err());
    }

    #[test]
    fn session_header_overrides_are_keyed_by_stable_id() {
        let id = "header-id-that-survives-renames";
        let config = Config {
            headers: vec![Header {
                id: id.into(),
                name: "Renamed header".into(),
                enabled: true,
                ..Default::default()
            }],
            ..Default::default()
        };
        let session = Session {
            headers: HashMap::from([(id.into(), false)]),
            ..Default::default()
        };
        let applied = apply(config, &session);
        assert!(!applied.headers[0].enabled);
    }

    #[test]
    fn default_header_colors_follow_ids_after_renaming() {
        let header = Header {
            id: HEADER_PRIVATE_ID.into(),
            name: "My private items".into(),
            ..Default::default()
        };
        assert_eq!(header.display_color(), "#8e44ad");
    }

    #[test]
    fn default_config_has_version_and_stable_default_header_ids() {
        let config = parse_config(DEFAULT_CONFIG.as_bytes()).unwrap();
        assert_eq!(config.version, CONFIG_VERSION);
        assert_eq!(config.headers[0].id, HEADER_NSFW_ID);
        assert_eq!(config.headers[1].id, HEADER_SKETCHY_ID);
        assert_eq!(config.headers[2].id, HEADER_PRIVATE_ID);
    }

    #[test]
    fn show_all_reveals_without_editing_rules() {
        let base = Config {
            dot_hidden: true,
            exclusions_enabled: true,
            ..Default::default()
        };
        let session = Session { show_all: true, ..Default::default() };
        let shown = apply(base.clone(), &session);
        assert!(!shown.dot_hidden && !shown.exclusions_enabled);
        assert!(base.dot_hidden && base.exclusions_enabled);
    }

    #[test]
    fn hiding_adds_a_rule_and_keeps_unknown_fields() {
        let bytes = add_file_rules(
            DEFAULT_CONFIG.replace("{\n  \"dot", "{\n  \"extra\": 1, \"dot").as_bytes(),
            HEADER_PRIVATE_ID,
            &[PathBuf::from("/photos/a.jpg")],
        )
        .unwrap();
        let value: Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(value["extra"], 1);
        let config: Config = serde_json::from_slice(&bytes).unwrap();
        assert!(!check_path(&config, Path::new("/photos/a.jpg")));
        assert!(check_path(&config, Path::new("/photos/b.jpg")));
    }

    #[test]
    fn always_show_overrides_an_excluded_parent_folder() {
        let config = Config {
            exclusions_enabled: true,
            headers: vec![Header {
                enabled: true,
                folders: vec![PathBuf::from("/photos/secret")],
                ..Default::default()
            }],
            always_show: vec![PathBuf::from("/photos/secret/a.jpg")],
            ..Default::default()
        };
        assert!(check_path(&config, Path::new("/photos/secret/a.jpg")));
        assert!(!check_path(&config, Path::new("/photos/secret/b.jpg")));
    }

    #[test]
    fn reasons_from_a_parent_folder_are_listed_once() {
        let config = Config {
            exclusions_enabled: true,
            headers: vec![Header {
                id: HEADER_PRIVATE_ID.into(),
                name: "Private".into(),
                enabled: true,
                folders: vec![PathBuf::from("/photos/secret")],
                ..Default::default()
            }],
            ..Default::default()
        };
        let reasons = collect_reasons(&config, Path::new("/photos/secret/trip/a.jpg"));
        assert_eq!(reasons.len(), 1, "{reasons:?}");
        let expected = Reason::List {
            header_id: HEADER_PRIVATE_ID.into(),
            header: "Private".into(),
            rule: Rule::Folder(PathBuf::from("/photos/secret")),
        };
        assert_eq!(reasons, [expected]);
    }

    #[test]
    fn reasons_are_in_layer_order() {
        let config = Config {
            dot_hidden: true,
            exclusions_enabled: true,
            headers: vec![Header {
                id: HEADER_PRIVATE_ID.into(),
                name: "Private".into(),
                enabled: true,
                folders: vec![PathBuf::from("/photos/secret")],
                ..Default::default()
            }],
            ..Default::default()
        };
        let reasons = collect_reasons(&config, Path::new("/photos/secret/.a.jpg"));
        assert_eq!(reasons.len(), 2, "{reasons:?}");
        assert_eq!(reasons[0], Reason::OsHidden);
        assert_eq!(reasons[1].to_string(), "Private / folder / /photos/secret");
    }

    #[test]
    fn undo_steps_back_until_an_outside_edit() {
        let edit = |before: &str, after: &str| (before.as_bytes().to_vec(), after.as_bytes().to_vec());
        let mut stack = Vec::new();
        push_undo(&mut stack, edit("a", "b"));
        push_undo(&mut stack, edit("b", "b"));
        push_undo(&mut stack, edit("b", "c"));
        assert_eq!(pop_undo(&mut stack, b"c").unwrap().0, b"b");
        assert_eq!(pop_undo(&mut stack, b"b").unwrap().0, b"a");
        assert!(pop_undo(&mut stack, b"a").is_err());

        push_undo(&mut stack, edit("a", "b"));
        push_undo(&mut stack, edit("b", "c"));
        assert!(pop_undo(&mut stack, b"edited").is_err());
        assert!(stack.is_empty());
    }

    #[test]
    fn archive_members_follow_dot_and_keyword_rules() {
        let mut config = Config {
            dot_hidden: true,
            exclusions_enabled: true,
            headers: vec![Header {
                enabled: true,
                keywords: vec![Keyword {
                    text: "private".into(),
                    exact: true,
                    applies_to: "folders".into(),
                    ..Default::default()
                }],
                ..Default::default()
            }],
            ..Default::default()
        };
        assert!(config.member_visible("trip/a.jpg"));
        assert!(config.member_visible("trip/private"));
        assert!(!config.member_visible("trip/Private/a.jpg"));
        assert!(!config.member_visible("trip\\private\\a.jpg"));
        assert!(!config.member_visible("__MACOSX/._a.jpg"));
        assert!(config.member_visible("./a.jpg"));
        config.dot_hidden = false;
        config.exclusions_enabled = false;
        assert!(config.member_visible(".private/a.jpg"));
    }

    #[test]
    fn saving_a_switch_keeps_rules_and_unknown_fields() {
        let legacy = br#"{ "extra": 1, "headers": [{ "name": "Private", "enabled": true, "files": ["/a.jpg"] }] }"#;
        let (start, migrated) = migrate_config(legacy).unwrap();
        assert!(migrated);
        let id = serde_json::from_slice::<Value>(&start).unwrap()["headers"][0]["id"]
            .as_str()
            .unwrap()
            .to_owned();
        let on = set_flag(&start, None, Switch::Exclusions.key(), true).unwrap();
        let off = set_flag(&on, Some(&id), "enabled", false).unwrap();
        let value: Value = serde_json::from_slice(&off).unwrap();
        assert_eq!(value["extra"], 1);
        assert_eq!(value["exclusions_enabled"], true);
        assert_eq!(value["headers"][0]["enabled"], false);
        assert_eq!(value["headers"][0]["files"][0], "/a.jpg");
        assert!(set_flag(&start, Some("missing-header"), "enabled", true).is_err());
    }

    #[test]
    fn every_switch_reads_the_field_it_writes() {
        for switch in Switch::ALL {
            let bytes = set_flag(b"{}", None, switch.key(), true).unwrap();
            let config = parse_config(&bytes).unwrap();
            for other in Switch::ALL {
                assert_eq!(other.get(&config), other == switch, "{switch:?} {other:?}");
            }
        }
    }

    #[test]
    fn hiding_releases_only_the_switches_that_would_reveal_it() {
        let mut session = Session {
            show_all: true,
            list: Some(false),
            headers: HashMap::from([(HEADER_PRIVATE_ID.into(), false), (HEADER_NSFW_ID.into(), false)]),
            ..Default::default()
        };
        assert!(release_overrides(&mut session, HEADER_PRIVATE_ID));
        assert!(session.show_all && session.list.is_none());
        assert_eq!(session.headers, HashMap::from([(HEADER_NSFW_ID.to_owned(), false)]));
        assert!(!release_overrides(&mut session, HEADER_PRIVATE_ID));
    }

    #[test]
    fn excluded_folder_hides_descendants_unless_disabled() {
        let mut config = Config {
            exclusions_enabled: true,
            headers: vec![Header {
                name: "Private".into(),
                enabled: true,
                folders: vec![PathBuf::from("/photos/secret")],
                ..Default::default()
            }],
            ..Default::default()
        };
        let path = Path::new("/photos/secret/trip/a.jpg");
        assert!(!check_path(&config, path));
        config.headers[0].enabled = false;
        assert!(check_path(&config, path));
    }
}
