//! Central visibility rules from `visibility.json` in the app config
//! directory. Nothing here modifies user files or filesystem attributes.
use crate::app::workspace::tag_index;
use serde::Deserialize;
use serde_json::Value;
use std::{
    collections::{HashMap, HashSet},
    fmt, fs,
    path::{Path, PathBuf},
    sync::atomic::{AtomicBool, Ordering},
    sync::{Arc, Mutex, OnceLock},
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

#[derive(Clone, Deserialize)]
#[serde(default)]
pub struct Config {
    #[allow(dead_code)]
    #[serde(default = "current_config_version")]
    version: u32,
    #[serde(default = "default_engine_enabled")]
    enabled: bool,
    watch_folders: bool,
    watch_interval_secs: u64,
    startup_mode: StartupMode,
    startup_session: Session,
    custom_startup_session: Session,
    dot_hidden: bool,
    os_hidden: bool,
    windows_system: bool,
    hidden_files: bool,
    nomedia: bool,
    hide_nomedia_folders: bool,
    exclusions_enabled: bool,
    /// Whether items hidden by the system rules (not by a header) still load
    /// when opened directly, or appear in these lists.
    system_when_opened: bool,
    system_in_recent: bool,
    system_in_favorites: bool,
    system_in_queue: bool,
    headers: Vec<Header>,
    always_show: Vec<PathBuf>,
    shortcut: String,
    hide_all_shortcut: String,
    show_all_shortcut: String,
    /// Whether Home shows one circle per header.
    home_indicator: bool,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            version: CONFIG_VERSION,
            enabled: true,
            watch_folders: false,
            watch_interval_secs: 3,
            startup_mode: StartupMode::Remember,
            startup_session: Session::default(),
            custom_startup_session: Session::default(),
            dot_hidden: false,
            os_hidden: false,
            windows_system: false,
            hidden_files: false,
            nomedia: false,
            hide_nomedia_folders: false,
            exclusions_enabled: false,
            system_when_opened: false,
            system_in_recent: false,
            system_in_favorites: false,
            system_in_queue: false,
            headers: Vec::new(),
            always_show: Vec::new(),
            shortcut: String::new(),
            hide_all_shortcut: String::new(),
            show_all_shortcut: String::new(),
            home_indicator: true,
        }
    }
}

fn default_engine_enabled() -> bool {
    true
}

#[derive(Clone, Copy, Debug, Default, Deserialize, serde::Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum StartupMode {
    /// Restore the last quick-control state from the previous run.
    #[default]
    Remember,
    /// Start with every visibility layer bypassed.
    ShowAll,
    /// Restore the separately saved custom startup state.
    Custom,
}

impl StartupMode {
    fn as_str(self) -> &'static str {
        match self {
            Self::Remember => "remember",
            Self::ShowAll => "show_all",
            Self::Custom => "custom",
        }
    }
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
    /// Entries of `folders` that cover only their own files. Kept as a separate
    /// list so older versions still hide them, subfolders included.
    folders_without_subfolders: Vec<PathBuf>,
    keywords: Vec<Keyword>,
    metadata_tags: MetadataTagRules,
    /// Whether this header's files still appear in these lists.
    in_recent: bool,
    in_favorites: bool,
    in_queue: bool,
}

/// Metadata rules attached to one exclusion header.
#[derive(Clone, Default, Deserialize)]
#[serde(default)]
struct MetadataTagRules {
    /// Whether one matching rule is enough, or every rule must match.
    mode: TagMatchMode,
    rules: Vec<MetadataTagRule>,
}

#[derive(Debug, Clone, Copy, Default, Deserialize, PartialEq, Eq)]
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
        let Some(name) = path.file_name() else {
            return false;
        };
        let name = name.to_string_lossy().to_lowercase();
        match self
            .pattern
            .get_or_init(|| Pattern::new(&self.text, self.exact))
        {
            Pattern::Plain(text) if self.exact => name == *text,
            Pattern::Plain(text) => name.contains(text.as_str()),
            Pattern::Wildcard(pattern) => {
                wildcard_matches(pattern, &name.chars().collect::<Vec<_>>())
            }
        }
    }
}

/// The exclusion-list rule that matched.
#[derive(Clone, Debug, PartialEq, Hash)]
pub enum Rule {
    File(PathBuf),
    Folder(PathBuf),
    Keyword {
        text: String,
        exact: bool,
        applies_to: String,
    },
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
                Rule::Keyword { text, .. } => write!(f, "{header} / keyword / {text}"),
                Rule::MetadataTag {
                    field,
                    value,
                    exact,
                } => {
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

const HEADER_SENSITIVE_ID: &str = "header-sensitive";
const HEADER_MODERATE_ID: &str = "header-moderate";
#[cfg(test)]
const HEADER_PRIVATE_ID: &str = "header-private";

/// Written on first run so the three default headers exist and can be edited.
/// Every filtering layer starts off, so nothing is hidden until enabled.
const DEFAULT_CONFIG: &str = r##"{
  "version": 1,
  "enabled": false,
  "watch_folders": false,
  "watch_interval_secs": 3,
  "startup_mode": "remember",
  "startup_session": {},
  "custom_startup_session": {},
  "dot_hidden": false, "os_hidden": false, "windows_system": false,
  "hidden_files": false, "nomedia": false, "hide_nomedia_folders": false,
  "exclusions_enabled": false,
  "headers": [
    { "id": "header-sensitive", "name": "Sensitive", "color": "#d93025", "enabled": true, "files": [], "folders": [], "keywords": [], "metadata_tags": { "mode": "any", "rules": [] } },
    { "id": "header-moderate", "name": "Moderate", "color": "#e8901c", "enabled": true, "files": [], "folders": [], "keywords": [], "metadata_tags": { "mode": "any", "rules": [] } },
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

/// Quick-control overrides, persisted inside the visibility config when the
/// selected startup mode is Remember or when saved as the custom startup state.
#[derive(Clone, Default, Deserialize, serde::Serialize)]
#[serde(default)]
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
    SESSION
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .clone()
        .unwrap_or_default()
}

pub fn session() -> Session {
    current_session().1
}

pub fn set_session(session: Session) {
    // Settings edits must not change what is shown before Save.
    if EDITING.get() {
        return;
    }
    let generation = current_session().0 + 1;
    *SESSION.lock().unwrap_or_else(|p| p.into_inner()) = Some((generation, session));
    path_cache()
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .clear();
}

/// Update quick controls and persist them when startup mode is set to Remember.
pub fn set_session_and_remember(session: Session) {
    set_session(session.clone());
    if startup_mode() == StartupMode::Remember
        && let Err(error) = save_session_field("startup_session", &session)
    {
        eprintln!("Could not remember visibility settings: {error}");
    }
}

fn initialize_startup_session(config: &Config) {
    let mut saved = SESSION
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    if saved.is_some() {
        return;
    }
    let initial = match config.startup_mode {
        StartupMode::Remember => config.startup_session.clone(),
        StartupMode::ShowAll => Session {
            show_all: true,
            ..Session::default()
        },
        StartupMode::Custom => config.custom_startup_session.clone(),
    };
    *saved = Some((1, initial));
}

fn apply(mut config: Config, session: &Session) -> Config {
    // Keep saved filter switches intact while the engine is disabled. The
    // evaluation paths short-circuit on `enabled`, so re-enabling restores the
    // user's settings without requiring them to configure everything again.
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
    Engine,
    DotHidden,
    OsHidden,
    WindowsSystem,
    HiddenFiles,
    Nomedia,
    HideNomediaFolders,
    Exclusions,
}

impl Switch {
    const ALL: [Self; 8] = [
        Self::Engine,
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
            Self::Engine => "enabled",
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
            Self::Engine => "Enable visibility filtering",
            Self::DotHidden => "Hide names that start with a dot",
            Self::OsHidden => "Hide items marked Hidden by the operating system",
            Self::WindowsSystem => "Hide Windows system items",
            Self::HiddenFiles => "Hide .hidden folders",
            Self::Nomedia => "Hide images in folders with a .nomedia file",
            Self::HideNomediaFolders => "Hide .nomedia folders",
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
            Self::Engine => config.enabled,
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
    Switch::ALL
        .iter()
        .map(|&switch| (switch, switch.get(base)))
        .collect()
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
    fn is_shallow(&self, folder: &Path) -> bool {
        self.folders_without_subfolders.iter().any(|p| p == folder)
            && self.folders.iter().any(|p| p == folder)
            && !crate::imaging::helpers::is_supported_archive(folder)
    }

    fn display_color(&self) -> &str {
        match (self.color.as_str(), self.id.as_str()) {
            ("", "header-sensitive") => "#d93025",
            ("", "header-moderate") => "#e8901c",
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

pub enum HeaderEdit {
    Add(String),
    Remove,
    Update {
        name: String,
        color: String,
    },
    /// `list` is "keywords", "files" or "folders".
    AddRule {
        list: &'static str,
        value: String,
    },
    /// Adds a folder rule, or changes whether an existing one covers subfolders.
    SetFolderRule {
        path: String,
        include_subfolders: bool,
    },
    RemoveRule {
        list: &'static str,
        index: usize,
    },
    /// Edit a path rule without replacing surrounding header data.
    UpdateRule {
        list: &'static str,
        index: usize,
        value: String,
    },
    /// Edit all matching options of a keyword without replacing unknown fields.
    UpdateKeywordRule {
        index: usize,
        text: String,
        exact: bool,
        applies_to: String,
    },
    AddTagRule {
        field: String,
        value: String,
        exact: bool,
    },
    RemoveTagRule {
        index: usize,
    },
    /// Edit an existing metadata rule while preserving any unrecognized keys.
    UpdateTagRule {
        index: usize,
        field: String,
        value: String,
        exact: bool,
    },
    /// Whether every tag rule must match, or any one of them.
    SetTagMode {
        all: bool,
    },
}

/// The `metadata_tags` object of a raw header, created if it is missing.
fn tag_settings(header: &mut Value) -> Result<&mut serde_json::Map<String, Value>, String> {
    header
        .as_object_mut()
        .ok_or("header has an unexpected shape")?
        .entry("metadata_tags")
        .or_insert_with(|| Value::Object(serde_json::Map::new()))
        .as_object_mut()
        .ok_or_else(|| "tag rules have an unexpected shape".to_owned())
}

const SHALLOW: &str = "folders_without_subfolders";

fn set_shallow(header: &mut Value, path: &Value, shallow: bool) {
    if let Some(list) = header.get_mut(SHALLOW).and_then(Value::as_array_mut) {
        list.retain(|p| p != path);
    }
    if shallow && let Some(object) = header.as_object_mut() {
        let list = object
            .entry(SHALLOW)
            .or_insert_with(|| Value::Array(Vec::new()));
        if let Some(list) = list.as_array_mut() {
            list.push(path.clone());
        }
    }
}

/// Applies one header edit to the raw JSON, keeping unknown fields.
fn apply_header_edit(bytes: &[u8], id: &str, edit: HeaderEdit) -> Result<Vec<u8>, String> {
    let mut root: Value = serde_json::from_slice(bytes).map_err(|e| e.to_string())?;
    let headers = root
        .get_mut("headers")
        .and_then(Value::as_array_mut)
        .ok_or("visibility.json has no header list")?;
    if let HeaderEdit::Add(name) = edit {
        let name = name.trim();
        if name.is_empty() {
            return Err("enter a name".into());
        }
        if name.eq_ignore_ascii_case("System") {
            return Err("System is reserved for the built-in visibility settings tab".into());
        }
        let mut used = headers
            .iter()
            .filter_map(|h| h["id"].as_str().map(str::to_owned))
            .collect();
        headers.push(serde_json::json!({
            "id": generate_header_id(&mut used),
            "name": name,
            "color": "#2f80ed",
            "enabled": true,
        }));
    } else {
        let position = headers
            .iter()
            .position(|h| h["id"] == id)
            .ok_or("header not found in visibility.json")?;
        match edit {
            HeaderEdit::Add(_) => {}
            HeaderEdit::Remove => {
                headers.remove(position);
            }
            HeaderEdit::Update { name, color } => {
                let hex = color.strip_prefix('#').unwrap_or_default();
                if name.trim().is_empty()
                    || hex.len() != 6
                    || !hex.chars().all(|c| c.is_ascii_hexdigit())
                {
                    return Err("enter a name and a color such as #d93025".into());
                }
                if name.trim().eq_ignore_ascii_case("System") {
                    return Err(
                        "System is reserved for the built-in visibility settings tab".into(),
                    );
                }
                headers[position]["name"] = name.trim().into();
                headers[position]["color"] = color.into();
            }
            HeaderEdit::AddRule { list, value } => {
                if value.trim().is_empty() {
                    return Err("enter a value".into());
                }
                let rule = if list == "keywords" {
                    serde_json::json!({ "text": value.trim() })
                } else {
                    Value::from(value)
                };
                let rules = headers[position]
                    .as_object_mut()
                    .ok_or("header has an unexpected shape")?
                    .entry(list)
                    .or_insert_with(|| Value::Array(Vec::new()))
                    .as_array_mut()
                    .ok_or("rule list has an unexpected shape")?;
                if !rules.contains(&rule) {
                    rules.push(rule);
                }
            }
            HeaderEdit::SetFolderRule {
                path,
                include_subfolders,
            } => {
                if path.trim().is_empty() {
                    return Err("enter a folder path".into());
                }
                let path = Value::from(path);
                let rules = headers[position]
                    .as_object_mut()
                    .ok_or("header has an unexpected shape")?
                    .entry("folders")
                    .or_insert_with(|| Value::Array(Vec::new()))
                    .as_array_mut()
                    .ok_or("rule list has an unexpected shape")?;
                if !rules.contains(&path) {
                    rules.push(path.clone());
                }
                set_shallow(&mut headers[position], &path, !include_subfolders);
            }
            HeaderEdit::RemoveRule { list, index } => {
                let rules = headers[position][list]
                    .as_array_mut()
                    .ok_or("rule list not found")?;
                if index >= rules.len() {
                    return Err("rule not found".into());
                }
                let removed = rules.remove(index);
                if list == "folders" {
                    set_shallow(&mut headers[position], &removed, false);
                }
            }
            HeaderEdit::UpdateRule { list, index, value } => {
                if !matches!(list, "files" | "folders") {
                    return Err(
                        "only file and folder paths can be edited with this operation".into(),
                    );
                }
                if value.trim().is_empty() {
                    return Err("enter a value".into());
                }
                let rules = headers[position][list]
                    .as_array_mut()
                    .ok_or("rule list not found")?;
                let rule = rules.get_mut(index).ok_or("rule not found")?;
                let old = std::mem::replace(rule, Value::String(value.clone()));
                let shallow = headers[position][SHALLOW]
                    .as_array()
                    .is_some_and(|l| l.contains(&old));
                if list == "folders" && shallow {
                    set_shallow(&mut headers[position], &old, false);
                    set_shallow(&mut headers[position], &Value::String(value), true);
                }
            }
            HeaderEdit::UpdateKeywordRule {
                index,
                text,
                exact,
                applies_to,
            } => {
                let text = text.trim();
                if text.is_empty() {
                    return Err("enter a keyword".into());
                }
                if !matches!(applies_to.as_str(), "" | "files" | "folders") {
                    return Err("keyword applies-to must be files, folders, or both".into());
                }
                let rules = headers[position]["keywords"]
                    .as_array_mut()
                    .ok_or("keyword rules not found")?;
                let rule = rules.get_mut(index).ok_or("rule not found")?;
                let object = rule
                    .as_object_mut()
                    .ok_or("keyword rule has an unexpected shape")?;
                object.insert("text".into(), text.into());
                object.insert("exact".into(), exact.into());
                object.insert("applies_to".into(), applies_to.into());
            }
            HeaderEdit::AddTagRule {
                field,
                value,
                exact,
            } => {
                let (field, value) = (field.trim(), value.trim());
                if field.is_empty() || value.is_empty() {
                    return Err("choose a field and enter a value".into());
                }
                let rule = serde_json::json!({ "field": field, "value": value, "exact": exact });
                let rules = tag_settings(&mut headers[position])?
                    .entry("rules")
                    .or_insert_with(|| Value::Array(Vec::new()))
                    .as_array_mut()
                    .ok_or("tag rules have an unexpected shape")?;
                if !rules.contains(&rule) {
                    rules.push(rule);
                }
            }
            HeaderEdit::RemoveTagRule { index } => {
                let rules = tag_settings(&mut headers[position])?
                    .get_mut("rules")
                    .and_then(Value::as_array_mut)
                    .ok_or("rule list not found")?;
                if index >= rules.len() {
                    return Err("rule not found".into());
                }
                rules.remove(index);
            }
            HeaderEdit::UpdateTagRule {
                index,
                field,
                value,
                exact,
            } => {
                let (field, value) = (field.trim(), value.trim());
                if field.is_empty() || value.is_empty() {
                    return Err("choose a field and enter a value".into());
                }
                let rules = tag_settings(&mut headers[position])?
                    .get_mut("rules")
                    .and_then(Value::as_array_mut)
                    .ok_or("tag rules have an unexpected shape")?;
                let rule = rules.get_mut(index).ok_or("rule not found")?;
                let object = rule
                    .as_object_mut()
                    .ok_or("tag rule has an unexpected shape")?;
                object.insert("field".into(), field.into());
                object.insert("value".into(), value.into());
                object.insert("exact".into(), exact.into());
            }
            HeaderEdit::SetTagMode { all } => {
                let mode = if all { "all" } else { "any" };
                tag_settings(&mut headers[position])?.insert("mode".into(), mode.into());
            }
        }
    }
    serde_json::to_vec_pretty(&root).map_err(|e| e.to_string())
}

pub fn edit_header(id: &str, edit: HeaderEdit) -> Result<(), String> {
    config();
    let file = config_file().ok_or("no config directory")?;
    edit_config_file(&file, |before| apply_header_edit(before, id, edit))?;
    UNDO.lock().unwrap_or_else(|p| p.into_inner()).clear();
    Ok(())
}

/// Whether this header's rule for `folder` also covers its subfolders.
pub fn folder_includes_subfolders(id: &str, folder: &str) -> bool {
    config();
    !base_config()
        .headers
        .iter()
        .any(|h| h.id == id && h.is_shallow(Path::new(folder)))
}

/// A header's saved rules as (list, index in that list, text).
pub fn saved_rules(id: &str) -> Vec<(&'static str, usize, String)> {
    config();
    let Some(header) = base_config().headers.iter().find(|h| h.id == id) else {
        return Vec::new();
    };
    let keywords = header.keywords.iter().enumerate();
    let files = header.files.iter().enumerate();
    let folders = header.folders.iter().enumerate();
    keywords
        .map(|(i, k)| ("keywords", i, k.text.clone()))
        .chain(files.map(|(i, p)| ("files", i, p.display().to_string())))
        .chain(folders.map(|(i, p)| ("folders", i, p.display().to_string())))
        .collect()
}

/// Finds a keyword by all matching options, not only its visible text.
/// Different rules may intentionally share text while targeting different names.
fn keyword_rule_index(
    rules: &[Keyword],
    text: &str,
    exact: bool,
    applies_to: &str,
) -> Option<usize> {
    rules
        .iter()
        .position(|rule| rule.text == text && rule.exact == exact && rule.applies_to == applies_to)
}

pub fn saved_keyword_rule_index(
    id: &str,
    text: &str,
    exact: bool,
    applies_to: &str,
) -> Option<usize> {
    config();
    let header = base_config()
        .headers
        .iter()
        .find(|header| header.id == id)?;
    keyword_rule_index(&header.keywords, text, exact, applies_to)
}

fn tag_rule_index(
    rules: &[MetadataTagRule],
    field: &str,
    value: &str,
    exact: bool,
) -> Option<usize> {
    rules
        .iter()
        .position(|rule| rule.field == field && rule.value == value && rule.exact == exact)
}

/// The saved index of a metadata rule with the same match criteria.
/// The index is suitable for `HeaderEdit::RemoveTagRule`.
pub fn saved_tag_rule_index(id: &str, field: &str, value: &str, exact: bool) -> Option<usize> {
    config();
    let header = base_config()
        .headers
        .iter()
        .find(|header| header.id == id)?;
    tag_rule_index(&header.metadata_tags.rules, field, value, exact)
}

/// Whether a header needs every tag rule to match, and each rule as text.
/// A rule's position in the list is its index for `HeaderEdit::RemoveTagRule`.
pub fn saved_tag_rules(id: &str) -> (bool, Vec<String>) {
    config();
    let Some(header) = base_config().headers.iter().find(|h| h.id == id) else {
        return (false, Vec::new());
    };
    let tags = &header.metadata_tags;
    let rules = tags.rules.iter().map(|rule| {
        let relation = if rule.exact { "is" } else { "contains" };
        format!("{} {relation} \"{}\"", rule.field, rule.value)
    });
    (tags.mode == TagMatchMode::All, rules.collect())
}

/// Which imported path collection contains a saved path rule.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ImportPathList {
    Files,
    Folders,
    AlwaysShow,
}

impl ImportPathList {
    pub fn label(self) -> &'static str {
        match self {
            Self::Files => "File rules",
            Self::Folders => "Folder rules",
            Self::AlwaysShow => "Always Show",
        }
    }

    fn json_key(self) -> &'static str {
        match self {
            Self::Files => "files",
            Self::Folders => "folders",
            Self::AlwaysShow => "always_show",
        }
    }
}

/// One imported path group that needs review on this computer.
#[derive(Clone, Debug)]
pub struct ImportPathIssue {
    pub path: String,
    pub list: ImportPathList,
    pub references: usize,
    pub problem: String,
}

/// A validated import that can be reviewed before it changes the live config.
/// The original bytes are retained so the source file cannot change between
/// preview and confirmation.
#[derive(Clone)]
pub struct ImportPreview {
    source: PathBuf,
    bytes: Arc<Vec<u8>>,
    issues: Arc<Vec<ImportPathIssue>>,
    header_count: usize,
    reviewed_path_count: usize,
    source_platform: Option<String>,
}

impl ImportPreview {
    pub fn source(&self) -> &Path {
        &self.source
    }

    pub fn issues(&self) -> &[ImportPathIssue] {
        &self.issues
    }

    pub fn header_count(&self) -> usize {
        self.header_count
    }

    pub fn reviewed_path_count(&self) -> usize {
        self.reviewed_path_count
    }

    pub fn source_platform(&self) -> Option<&str> {
        self.source_platform.as_deref()
    }
}

/// Replaces occurrences of one imported path in the selected rule collection.
#[derive(Clone, Debug)]
pub struct ImportPathMapping {
    pub list: ImportPathList,
    pub original: String,
    pub replacement: PathBuf,
}

/// The parts of the configuration that belong to the exclusion list.
const LIST_KEYS: [&str; 4] = ["version", "exclusions_enabled", "headers", "always_show"];

fn current_platform_name() -> &'static str {
    if cfg!(target_os = "windows") {
        "windows"
    } else if cfg!(target_os = "macos") {
        "macos"
    } else if cfg!(target_os = "linux") {
        "linux"
    } else {
        "other"
    }
}

fn export_list(bytes: &[u8]) -> Result<Vec<u8>, String> {
    let root: Value = serde_json::from_slice(bytes).map_err(|e| e.to_string())?;
    let mut out = serde_json::Map::new();
    for key in LIST_KEYS {
        if let Some(value) = root.get(key) {
            out.insert(key.into(), value.clone());
        }
    }
    // This export-only field helps review POSIX paths when moving between
    // Linux and macOS, where the path syntax itself does not identify the OS.
    out.insert("source_platform".into(), current_platform_name().into());
    serde_json::to_vec_pretty(&out).map_err(|e| e.to_string())
}

/// Adds the items of `from` that `into` lacks.
fn union(into: &mut Value, from: &Value) {
    let Some(from) = from.as_array() else { return };
    if !into.is_array() {
        *into = Value::Array(Vec::new());
    }
    if let Some(into) = into.as_array_mut() {
        for item in from {
            if !into.contains(item) {
                into.push(item.clone());
            }
        }
    }
}

/// Merges headers that share both ID and name. A shared ID with a different
/// name is an unrelated header and gets a new ID.
fn import_list(current: &[u8], imported: &[u8], replace: bool) -> Result<Vec<u8>, String> {
    let (imported, _) = migrate_config(imported)?;
    serde_json::from_slice::<Config>(&imported).map_err(|e| e.to_string())?;
    let imported: Value = serde_json::from_slice(&imported).map_err(|e| e.to_string())?;
    let incoming = imported["headers"]
        .as_array()
        .ok_or("this file has no exclusion headers")?;
    let mut root: Value = serde_json::from_slice(current).map_err(|e| e.to_string())?;
    if replace {
        for key in LIST_KEYS {
            if let Some(value) = imported.get(key) {
                root[key] = value.clone();
            }
        }
    } else {
        union(&mut root["always_show"], &imported["always_show"]);
        let headers = root["headers"]
            .as_array_mut()
            .ok_or("visibility.json has no header list")?;
        let mut used: HashSet<String> = headers
            .iter()
            .chain(incoming)
            .filter_map(|h| h["id"].as_str().map(str::to_owned))
            .collect();
        for header in incoming {
            match headers.iter_mut().find(|h| h["id"] == header["id"]) {
                Some(existing) if existing["name"] == header["name"] => {
                    // A folder stays shallow only if no side includes its subfolders.
                    let has = |h: &Value, key: &str, p: &Value| {
                        h[key].as_array().is_some_and(|l| l.contains(p))
                    };
                    let deep = |h: &Value, p: &Value| has(h, "folders", p) && !has(h, SHALLOW, p);
                    let mut shallow = Vec::new();
                    for (from, other) in [(&*existing, header), (header, &*existing)] {
                        for p in from[SHALLOW].as_array().into_iter().flatten() {
                            if !deep(other, p) && !shallow.contains(p) {
                                shallow.push(p.clone());
                            }
                        }
                    }
                    if !shallow.is_empty() || !existing[SHALLOW].is_null() {
                        existing[SHALLOW] = Value::Array(shallow);
                    }
                    for list in ["files", "folders", "keywords"] {
                        union(&mut existing[list], &header[list]);
                    }
                    let tags = &header["metadata_tags"];
                    if existing["metadata_tags"]["rules"]
                        .as_array()
                        .is_none_or(Vec::is_empty)
                    {
                        if !tags.is_null() {
                            existing["metadata_tags"] = tags.clone();
                        }
                    } else {
                        union(&mut existing["metadata_tags"]["rules"], &tags["rules"]);
                    }
                }
                Some(_) => {
                    let mut renamed = header.clone();
                    renamed["id"] = generate_header_id(&mut used).into();
                    headers.push(renamed);
                }
                None => headers.push(header.clone()),
            }
        }
    }
    serde_json::to_vec_pretty(&root).map_err(|e| e.to_string())
}

fn foreign_path_style(path: &str, host_is_windows: bool) -> bool {
    let bytes = path.as_bytes();
    let windows_drive = bytes.len() >= 3
        && bytes[0].is_ascii_alphabetic()
        && bytes[1] == b':'
        && matches!(bytes[2], b'/' | b'\\');
    let windows_unc = path.starts_with("\\\\") || path.starts_with("//");
    if host_is_windows {
        path.starts_with('/') && !path.starts_with("//")
    } else {
        windows_drive || windows_unc
    }
}

fn import_path_problem(
    path: &str,
    list: ImportPathList,
    host_is_windows: bool,
    source_platform: Option<&str>,
) -> Option<String> {
    if foreign_path_style(path, host_is_windows) {
        return Some(if host_is_windows {
            "POSIX-style path from another platform".into()
        } else {
            "Windows drive/UNC path from another platform".into()
        });
    }

    let path_ref = Path::new(path);
    if !path_ref.exists() {
        return Some(
            match source_platform.filter(|source| *source != current_platform_name()) {
                Some(source) => {
                    format!("path is unavailable here; this export was created on {source}")
                }
                None => "path is not available on this computer".into(),
            },
        );
    }
    match list {
        ImportPathList::Files if !path_ref.is_file() => {
            Some("this rule expects a file, but the path is not a file".into())
        }
        ImportPathList::Folders
            if !path_ref.is_dir() && !crate::imaging::helpers::is_supported_archive(path_ref) =>
        {
            Some("this rule expects a folder or archive container, but the path is neither".into())
        }
        _ => None,
    }
}

fn add_import_path_group(
    groups: &mut Vec<(ImportPathList, String, usize)>,
    list: ImportPathList,
    value: &Value,
) {
    let Some(path) = value.as_str() else { return };
    if let Some((_, _, count)) = groups
        .iter_mut()
        .find(|(existing_list, existing_path, _)| *existing_list == list && existing_path == path)
    {
        *count += 1;
    } else {
        groups.push((list, path.to_owned(), 1));
    }
}

fn import_path_issues(
    root: &Value,
    host_is_windows: bool,
    source_platform: Option<&str>,
) -> (Vec<ImportPathIssue>, usize) {
    let mut groups: Vec<(ImportPathList, String, usize)> = Vec::new();
    if let Some(headers) = root.get("headers").and_then(Value::as_array) {
        for header in headers {
            for (list, key) in [
                (ImportPathList::Files, "files"),
                (ImportPathList::Folders, "folders"),
            ] {
                if let Some(paths) = header.get(key).and_then(Value::as_array) {
                    for path in paths {
                        add_import_path_group(&mut groups, list, path);
                    }
                }
            }
        }
    }
    if let Some(paths) = root.get("always_show").and_then(Value::as_array) {
        for path in paths {
            add_import_path_group(&mut groups, ImportPathList::AlwaysShow, path);
        }
    }

    let reviewed = groups.len();
    let issues = groups
        .into_iter()
        .filter_map(|(list, path, references)| {
            import_path_problem(&path, list, host_is_windows, source_platform).map(|problem| {
                ImportPathIssue {
                    path,
                    list,
                    references,
                    problem,
                }
            })
        })
        .collect();
    (issues, reviewed)
}

fn preview_import_bytes(
    source: PathBuf,
    bytes: &[u8],
    host_is_windows: bool,
) -> Result<ImportPreview, String> {
    let (migrated, _) = migrate_config(bytes)?;
    let _: Config = serde_json::from_slice(&migrated).map_err(|error| error.to_string())?;
    let root: Value = serde_json::from_slice(&migrated).map_err(|error| error.to_string())?;
    let source_platform = root.get("source_platform").and_then(Value::as_str);
    let headers = root
        .get("headers")
        .and_then(Value::as_array)
        .ok_or("this file has no exclusion headers")?;
    let (issues, reviewed_path_count) = import_path_issues(&root, host_is_windows, source_platform);
    Ok(ImportPreview {
        source,
        bytes: Arc::new(migrated),
        issues: Arc::new(issues),
        header_count: headers.len(),
        reviewed_path_count,
        source_platform: source_platform.map(str::to_owned),
    })
}

/// Reads and validates an import file without changing the active settings.
pub fn inspect_import(source: &Path) -> Result<ImportPreview, String> {
    let bytes = fs::read(source).map_err(|error| error.to_string())?;
    preview_import_bytes(source.to_path_buf(), &bytes, cfg!(windows))
}

fn remap_import_paths(imported: &[u8], mappings: &[ImportPathMapping]) -> Result<Vec<u8>, String> {
    let mut root: Value = serde_json::from_slice(imported).map_err(|error| error.to_string())?;
    for mapping in mappings {
        let replacement = mapping
            .replacement
            .to_str()
            .ok_or("replacement path is not valid Unicode")?;
        if !mapping.replacement.exists() {
            return Err(format!("replacement path does not exist: {replacement}"));
        }
        match mapping.list {
            ImportPathList::Files if !mapping.replacement.is_file() => {
                return Err(format!("replacement must be a file: {replacement}"));
            }
            ImportPathList::Folders
                if !mapping.replacement.is_dir()
                    && !crate::imaging::helpers::is_supported_archive(&mapping.replacement) =>
            {
                return Err(format!(
                    "replacement must be a folder or archive: {replacement}"
                ));
            }
            _ => {}
        }

        if mapping.list == ImportPathList::AlwaysShow {
            if let Some(paths) = root.get_mut("always_show").and_then(Value::as_array_mut) {
                for path in paths {
                    if path.as_str() == Some(mapping.original.as_str()) {
                        *path = Value::String(replacement.to_owned());
                    }
                }
            }
        } else if let Some(headers) = root.get_mut("headers").and_then(Value::as_array_mut) {
            let key = mapping.list.json_key();
            for header in headers {
                for key in [Some(key), (key == "folders").then_some(SHALLOW)]
                    .into_iter()
                    .flatten()
                {
                    if let Some(paths) = header.get_mut(key).and_then(Value::as_array_mut) {
                        for path in paths {
                            if path.as_str() == Some(mapping.original.as_str()) {
                                *path = Value::String(replacement.to_owned());
                            }
                        }
                    }
                }
            }
        }
    }
    serde_json::to_vec_pretty(&root).map_err(|error| error.to_string())
}

fn missing_import_path_count(config: &Config) -> usize {
    config
        .headers
        .iter()
        .flat_map(|header| header.files.iter().chain(&header.folders))
        .chain(config.always_show.iter())
        .filter(|path| !path.exists())
        .count()
}

pub fn export_to(destination: &Path) -> Result<(), String> {
    config();
    let file = config_file().ok_or("no config directory")?;
    let bytes = fs::read(file).map_err(|error| error.to_string())?;
    fs::write(destination, export_list(&bytes)?).map_err(|error| error.to_string())
}

/// Applies a reviewed import. Unmapped paths are intentionally kept verbatim.
/// A selected replacement changes only the matching rule collection and never
/// changes or moves anything on the filesystem.
pub fn import_reviewed(
    preview: &ImportPreview,
    replace: bool,
    mappings: &[ImportPathMapping],
) -> Result<usize, String> {
    config();
    let file = config_file().ok_or("no config directory")?;
    let remapped = remap_import_paths(&preview.bytes, mappings)?;
    edit_config_file(&file, |before| import_list(before, &remapped, replace))?;
    UNDO.lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .clear();
    config();
    Ok(missing_import_path_count(base_config()))
}

fn set_always_show_rule(bytes: &[u8], path: &Path, on: bool) -> Result<Vec<u8>, String> {
    let mut root: Value = serde_json::from_slice(bytes).map_err(|e| e.to_string())?;
    let item = Value::from(path.to_str().ok_or("path is not valid Unicode")?);
    if on {
        union(&mut root["always_show"], &Value::Array(vec![item]));
    } else if let Some(list) = root["always_show"].as_array_mut() {
        list.retain(|saved| *saved != item);
    }
    serde_json::to_vec_pretty(&root).map_err(|e| e.to_string())
}

pub fn set_always_show(path: &Path, on: bool) -> Result<(), String> {
    config();
    let file = config_file().ok_or("no config directory")?;
    edit_config_file(&file, |before| set_always_show_rule(before, path, on))?;
    UNDO.lock().unwrap_or_else(|p| p.into_inner()).clear();
    Ok(())
}

pub fn always_show() -> Vec<PathBuf> {
    config();
    base_config().always_show.clone()
}

pub type HiddenItem = (PathBuf, Vec<Reason>);

/// Hidden folders and images under `root`, without descending into hidden
/// folders. The flag is true when a limit stopped the search early.
fn find_hidden_with(
    config: &Config,
    root: &Path,
    should_stop: impl Fn() -> bool,
) -> (Vec<HiddenItem>, bool) {
    let (mut found, mut visited) = (Vec::new(), 0_usize);
    let mut stack = vec![root.to_path_buf()];
    while let Some(folder) = stack.pop() {
        if should_stop() {
            return (found, false);
        }
        let Ok(entries) = fs::read_dir(&folder) else {
            continue;
        };
        let filter = DirFilter::new(config, &folder);
        for entry in entries.flatten() {
            if should_stop() {
                return (found, false);
            }
            visited += 1;
            if visited > 20_000 || found.len() >= 500 {
                return (found, true);
            }
            // `file_type` does not follow links, so link loops are not entered.
            let Ok(kind) = entry.file_type() else {
                continue;
            };
            let path = entry.path();
            if !kind.is_dir()
                && !crate::imaging::helpers::is_supported_image(&path)
                && !crate::imaging::helpers::is_supported_archive(&path)
            {
                continue;
            }
            let reasons = filter.reasons(&path, kind.is_dir());
            if !reasons.is_empty() {
                found.push((path, reasons));
            } else if kind.is_dir() {
                stack.push(path);
            }
        }
    }
    (found, false)
}

/// The same hidden-item search, stopping when the caller says its request is
/// stale. Used to end superseded Settings searches without delaying new ones.
pub fn find_hidden_until(root: &Path, should_stop: impl Fn() -> bool) -> (Vec<HiddenItem>, bool) {
    find_hidden_with(config(), root, should_stop)
}

pub const DEFAULT_SHORTCUT: &str = "Ctrl+Shift+H";

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Shortcut {
    QuickControls,
    HideAll,
    ShowAll,
}

impl Shortcut {
    pub const ALL: [Self; 3] = [Self::QuickControls, Self::HideAll, Self::ShowAll];

    pub fn label(self) -> &'static str {
        match self {
            Self::QuickControls => "Open quick controls",
            Self::HideAll => "Hide every header",
            Self::ShowAll => "Show all headers / restore",
        }
    }

    fn key(self) -> &'static str {
        match self {
            Self::QuickControls => "shortcut",
            Self::HideAll => "hide_all_shortcut",
            Self::ShowAll => "show_all_shortcut",
        }
    }
}

/// The saved key combination, or an empty string when it was cleared.
pub fn shortcut(action: Shortcut) -> String {
    config();
    let config = base_config();
    let (saved, default) = match action {
        Shortcut::QuickControls => (&config.shortcut, DEFAULT_SHORTCUT),
        Shortcut::HideAll => (&config.hide_all_shortcut, "Ctrl+H"),
        Shortcut::ShowAll => (&config.show_all_shortcut, "Ctrl+Shift+E"),
    };
    match saved.as_str() {
        "" => default.to_owned(),
        "none" => String::new(),
        saved => saved.to_owned(),
    }
}

/// An empty `text` clears the shortcut.
pub fn set_shortcut(action: Shortcut, text: &str) -> Result<(), String> {
    config();
    let file = config_file().ok_or("no config directory")?;
    edit_config_file(&file, |before| {
        let mut root: Value = serde_json::from_slice(before).map_err(|e| e.to_string())?;
        root[action.key()] = if text.is_empty() { "none" } else { text }.into();
        serde_json::to_vec_pretty(&root).map_err(|e| e.to_string())
    })?;
    Ok(())
}

/// One marker on a thumbnail.
pub struct ItemTag {
    pub name: String,
    pub color: String,
    /// From the exclusion list, so "Unhide" can lift it.
    pub from_list: bool,
}

/// Everything that tags a file, whether or not it is currently being shown.
/// Cached because thumbnails ask every frame.
pub fn item_tags(path: &Path) -> Arc<Vec<ItemTag>> {
    #[derive(Default)]
    struct Cache {
        rules: Option<(u64, Config)>,
        items: HashMap<PathBuf, (Instant, Arc<Vec<ItemTag>>)>,
    }
    static CACHE: OnceLock<Mutex<Cache>> = OnceLock::new();
    config();
    let current = revision();
    let mut cache = CACHE
        .get_or_init(Default::default)
        .lock()
        .unwrap_or_else(|p| p.into_inner());
    if cache.rules.as_ref().is_none_or(|(at, _)| *at != current) {
        let mut rules = base_config().clone();
        rules.dot_hidden = true;
        rules.os_hidden = true;
        rules.hidden_files = true;
        rules.nomedia = true;
        rules.exclusions_enabled = true;
        rules
            .headers
            .iter_mut()
            .for_each(|header| header.enabled = true);
        cache.rules = Some((current, rules));
        cache.items.clear();
    }
    if let Some((at, tags)) = cache.items.get(path)
        && at.elapsed() < Duration::from_secs(10)
    {
        return tags.clone();
    }
    let Some((_, rules)) = &cache.rules else {
        return Arc::default();
    };
    let mut tags: Vec<ItemTag> = Vec::new();
    for reason in collect_reasons(rules, path) {
        let tag = match reason {
            Reason::List {
                header_id, header, ..
            } => {
                let color = header_states()
                    .1
                    .into_iter()
                    .find(|(id, ..)| *id == header_id)
                    .map(|(_, _, color, _)| color)
                    .unwrap_or_default();
                ItemTag {
                    name: header,
                    color,
                    from_list: true,
                }
            }
            _ => ItemTag {
                name: "System".into(),
                color: "#8a8a8a".into(),
                from_list: false,
            },
        };
        if !tags.iter().any(|seen| seen.name == tag.name) {
            tags.push(tag);
        }
    }
    let tags = Arc::new(tags);
    cache
        .items
        .insert(path.to_path_buf(), (Instant::now(), tags.clone()));
    tags
}

/// Removes exact path rules for `paths`. An item still tagged by an inherited
/// folder or keyword rule is added to "Always Show".
pub fn unhide_paths(paths: &[PathBuf]) -> Result<(), String> {
    for path in paths {
        let text = path.display().to_string();
        while let Some(rule) = hidden_rules()
            .into_iter()
            .find(|rule| rule.path == text && rule.list != "keywords")
        {
            unhide(&rule)?;
        }
        if item_tags(path).iter().any(|tag| tag.from_list) {
            set_always_show(path, true)?;
        }
    }
    Ok(())
}

/// How one header relates to a set of items.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum RuleState {
    Off,
    /// Every item has its own rule, which can be removed.
    Own,
    /// Tagged by a folder or keyword rule that covers more than these items.
    Inherited,
}

pub fn rule_state(header_id: &str, paths: &[PathBuf]) -> RuleState {
    let rules = hidden_rules();
    let own = |path: &PathBuf| {
        let text = path.display().to_string();
        rules
            .iter()
            .any(|rule| rule.header_id == header_id && rule.path == text)
    };
    if !paths.is_empty() && paths.iter().all(own) {
        return RuleState::Own;
    }
    let name = saved_headers()
        .into_iter()
        .find(|h| h.0 == header_id)
        .map(|h| h.1);
    let tagged = |path: &PathBuf| {
        item_tags(path)
            .iter()
            .any(|tag| tag.from_list && Some(&tag.name) == name.as_ref())
    };
    // A partly tagged selection stays unticked, so ticking covers the rest.
    if !paths.is_empty() && paths.iter().all(tagged) && !paths.iter().any(own) {
        RuleState::Inherited
    } else {
        RuleState::Off
    }
}

/// Removes this header's own file and folder rules for `paths`.
pub fn remove_rules(header_id: &str, paths: &[PathBuf]) -> Result<(), String> {
    for path in paths {
        let text = path.display().to_string();
        while let Some(rule) = hidden_rules()
            .into_iter()
            .find(|rule| rule.header_id == header_id && rule.path == text)
        {
            unhide(&rule)?;
        }
    }
    Ok(())
}

fn edit_config_file(
    path: &Path,
    update: impl FnOnce(&[u8]) -> Result<Vec<u8>, String>,
) -> Result<Edit, String> {
    let raw = fs::read(path).map_err(|error| error.to_string())?;
    let (before, _) = migrate_config(&raw)?;
    if EDITING.get() {
        let mut draft = DRAFT.lock().unwrap_or_else(|p| p.into_inner());
        let (base, current) = match draft.as_ref() {
            Some(d) => (d.base.clone(), d.bytes.clone()),
            None => (before.clone(), before),
        };
        let after = update(&current)?;
        let config = Box::leak(Box::new(parse_config(&after)?));
        *draft = Some(Draft {
            base,
            bytes: after.clone(),
            config,
        });
        return Ok((current, after));
    }
    let after = update(&before)?;
    save(path, &after)?;
    reload_soon();
    Ok((before, after))
}

fn reload_soon() {
    if let Some(state) = STATE.get() {
        let mut state = state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let now = Instant::now();
        // Force the next config() call to reload the bytes just written even on
        // filesystems whose modification timestamps have coarse precision.
        state.modified = None;
        state.checked = now.checked_sub(Duration::from_secs(3)).unwrap_or(now);
    }
}

/// Unsaved Settings edits: the file when editing began, and the edited copy.
struct Draft {
    base: Vec<u8>,
    bytes: Vec<u8>,
    config: &'static Config,
}

static DRAFT: Mutex<Option<Draft>> = Mutex::new(None);

thread_local! {
    static EDITING: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

fn draft_config() -> Option<&'static Config> {
    if !EDITING.get() {
        return None;
    }
    DRAFT
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .as_ref()
        .map(|d| d.config)
}

/// Runs the Settings page so that its edits go to the draft.
pub fn draft_scope<R>(run: impl FnOnce() -> R) -> R {
    EDITING.set(true);
    let result = run();
    EDITING.set(false);
    result
}

pub fn has_draft_changes() -> bool {
    DRAFT
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .as_ref()
        .is_some_and(|d| d.base != d.bytes)
}

pub fn discard_draft() {
    DRAFT.lock().unwrap_or_else(|p| p.into_inner()).take();
}

/// Applies `draft`'s changes since `base` on top of `current`, so that rules
/// added elsewhere while Settings was open are kept.
fn merge_changes(base: &Value, draft: &Value, current: &Value) -> Value {
    if draft == base {
        return current.clone();
    }
    if current == base {
        return draft.clone();
    }
    match (draft, current) {
        (Value::Object(d), Value::Object(c)) => {
            let mut out = serde_json::Map::new();
            for key in c.keys().chain(d.keys()) {
                let value = merge_changes(
                    &base[key.as_str()],
                    &draft[key.as_str()],
                    &current[key.as_str()],
                );
                if !value.is_null() {
                    out.insert(key.clone(), value);
                }
            }
            Value::Object(out)
        }
        (Value::Array(d), Value::Array(c)) => {
            let same = |a: &Value, b: &Value| match (a.get("id"), b.get("id")) {
                (Some(a), Some(b)) => a == b,
                _ => a == b,
            };
            let empty = Vec::new();
            let b = base.as_array().unwrap_or(&empty);
            let mut out = Vec::new();
            for item in c {
                let before = b.iter().find(|x| same(x, item));
                let after = d.iter().find(|x| same(x, item));
                match (before, after) {
                    (Some(_), None) => {}
                    (Some(before), Some(after)) => out.push(merge_changes(before, after, item)),
                    _ => out.push(item.clone()),
                }
            }
            for item in d {
                if !b.iter().any(|x| same(x, item)) && !c.iter().any(|x| same(x, item)) {
                    out.push(item.clone());
                }
            }
            Value::Array(out)
        }
        _ => draft.clone(),
    }
}

/// Writes the draft to disk. The draft is kept if writing fails.
pub fn commit_draft() -> Result<(), String> {
    if !has_draft_changes() {
        discard_draft();
        return Ok(());
    }
    let (base, bytes) = {
        let draft = DRAFT.lock().unwrap_or_else(|p| p.into_inner());
        let Some(d) = draft.as_ref() else {
            return Ok(());
        };
        (d.base.clone(), d.bytes.clone())
    };
    let json = |b: &[u8]| serde_json::from_slice::<Value>(b).map_err(|e| e.to_string());
    let (base, edited) = (json(&base)?, json(&bytes)?);
    let file = config_file().ok_or("no config directory")?;
    edit_config_file(&file, |current| {
        let merged = merge_changes(&base, &edited, &json(current)?);
        serde_json::to_vec_pretty(&merged).map_err(|e| e.to_string())
    })?;
    discard_draft();
    UNDO.lock().unwrap_or_else(|p| p.into_inner()).clear();

    // Saved switches replace any temporary override that would mask them.
    let changed = |key: &str| base[key] != edited[key];
    let mut next = session();
    if changed("exclusions_enabled") {
        next.list = None;
        next.show_all = false;
    }
    if changed("dot_hidden") || changed("os_hidden") || changed("windows_system") {
        next.show_os = false;
        next.show_all = false;
    }
    if changed("hidden_files") || changed("nomedia") || changed("hide_nomedia_folders") {
        next.show_markers = false;
        next.show_all = false;
    }
    for header in edited["headers"].as_array().into_iter().flatten() {
        let old = base["headers"]
            .as_array()
            .into_iter()
            .flatten()
            .find(|h| h["id"] == header["id"]);
        if old.is_some_and(|old| old["enabled"] != header["enabled"])
            && let Some(id) = header["id"].as_str()
        {
            next.headers.remove(id);
            next.show_all = false;
        }
    }
    set_session_and_remember(next);
    Ok(())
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
    let mut temporary = session();
    let override_changed = match switch {
        Switch::DotHidden | Switch::OsHidden | Switch::WindowsSystem => {
            let changed = temporary.show_os;
            temporary.show_os = false;
            changed
        }
        Switch::HiddenFiles | Switch::Nomedia | Switch::HideNomediaFolders => {
            let changed = temporary.show_markers;
            temporary.show_markers = false;
            changed
        }
        Switch::Exclusions => temporary.list.take().is_some(),
        Switch::Engine => false,
    };
    if override_changed {
        set_session(temporary.clone());
    }
    persist_session_if_remember(&temporary)?;
    Ok(())
}

/// Saves whether a header is on and drops its temporary override.
pub fn set_header(id: &str, value: bool) -> Result<(), String> {
    save_flag(Some(id), "enabled", value)?;
    let mut temporary = session();
    temporary.headers.remove(id);
    set_session(temporary.clone());
    persist_session_if_remember(&temporary)?;
    Ok(())
}

fn persist_session_if_remember(session: &Session) -> Result<(), String> {
    if startup_mode() == StartupMode::Remember {
        save_session_field("startup_session", session)?;
    }
    Ok(())
}

fn save_session_field(key: &str, session: &Session) -> Result<(), String> {
    let file = config_file().ok_or("no config directory")?;
    let serialized = serde_json::to_value(session).map_err(|error| error.to_string())?;
    edit_config_file(&file, |bytes| {
        let mut root: Value = serde_json::from_slice(bytes).map_err(|error| error.to_string())?;
        let object = root
            .as_object_mut()
            .ok_or("visibility.json must contain a JSON object")?;
        object.insert(key.to_owned(), serialized);
        serde_json::to_vec_pretty(&root).map_err(|error| error.to_string())
    })?;
    Ok(())
}

pub fn startup_mode() -> StartupMode {
    config().startup_mode
}

pub fn set_startup_mode(mode: StartupMode) -> Result<(), String> {
    config();
    let file = config_file().ok_or("no config directory")?;
    // Selecting a startup mode only changes the next launch; it must not
    // unexpectedly alter the visibility state of the current workspace. When
    // switching to Remember, capture the current state as the new remembered
    // baseline so the next launch starts exactly where the user is now.
    let remembered = if mode == StartupMode::Remember {
        Some(serde_json::to_value(session()).map_err(|error| error.to_string())?)
    } else {
        None
    };
    edit_config_file(&file, |bytes| {
        let mut root: Value = serde_json::from_slice(bytes).map_err(|error| error.to_string())?;
        let object = root
            .as_object_mut()
            .ok_or("visibility.json must contain a JSON object")?;
        object.insert(
            "startup_mode".into(),
            Value::String(mode.as_str().to_owned()),
        );
        if let Some(remembered) = remembered {
            object.insert("startup_session".into(), remembered);
        }
        serde_json::to_vec_pretty(&root).map_err(|error| error.to_string())
    })?;
    Ok(())
}

pub fn save_custom_startup_session(session: &Session) -> Result<(), String> {
    save_session_field("custom_startup_session", session)
}

/// One Home circle: System first, then each header.
pub struct HomeIndicator {
    pub name: String,
    pub color: String,
    /// Drawn as a ring instead of a disc.
    pub hollow: bool,
    /// Tooltip wording.
    pub state: &'static str,
}

pub fn home_indicators() -> Vec<HomeIndicator> {
    let config = config();
    home_indicators_for(config, base_config())
}

/// `config` is what applies now; `saved` ignores temporary overrides.
fn home_indicators_for(config: &Config, saved: &Config) -> Vec<HomeIndicator> {
    let on = config.enabled && config.exclusions_enabled;
    let uses_system = |config: &Config| {
        [
            Switch::DotHidden,
            Switch::OsHidden,
            Switch::WindowsSystem,
            Switch::HiddenFiles,
            Switch::Nomedia,
        ]
        .into_iter()
        .any(|switch| switch.applies_here() && switch.get(config))
    };
    let state = |hiding: bool| if hiding { "hidden" } else { "shown" };
    let configured = uses_system(saved);
    let hiding = config.enabled && uses_system(config);
    std::iter::once(HomeIndicator {
        name: "System".to_owned(),
        color: "#8a8a8a".to_owned(),
        hollow: hiding || !configured,
        state: if configured {
            state(hiding)
        } else {
            "nothing set to hide"
        },
    })
    .chain(config.headers.iter().map(|h| HomeIndicator {
        name: h.name.clone(),
        color: h.display_color().to_owned(),
        hollow: on && h.enabled,
        state: state(on && h.enabled),
    }))
    .collect()
}

pub fn home_indicator_enabled() -> bool {
    config().home_indicator
}

pub fn set_home_indicator(on: bool) -> Result<(), String> {
    save_flag(None, "home_indicator", on)
}

pub fn engine_enabled() -> bool {
    config();
    base_config().enabled
}

/// Turns on every header and drops temporary "show" overrides.
pub fn hide_all_headers() -> Result<(), String> {
    set_switch(Switch::Exclusions, true)?;
    for (id, ..) in saved_headers() {
        set_header(&id, true)?;
    }
    set_session_and_remember(Session::default());
    Ok(())
}

/// Shows everything the headers hide, or restores them. Each header keeps its
/// own state, so restoring brings back what was there before.
pub fn toggle_show_all_headers() {
    let hiding = config().exclusions_enabled;
    let mut next = session();
    next.show_all = false;
    next.list = Some(!hiding);
    set_session_and_remember(next);
}

/// Whether the optional directory/marker watcher is enabled in the saved config.
pub fn folder_watching_enabled() -> bool {
    config().watch_folders
}

pub fn set_folder_watching(enabled: bool) -> Result<(), String> {
    save_flag(None, "watch_folders", enabled)
}

/// Polling interval used by the optional folder watcher, constrained to 3–120 seconds.
pub fn folder_watch_interval_secs() -> u64 {
    config().watch_interval_secs.clamp(3, 120)
}

pub fn set_folder_watch_interval_secs(seconds: u64) -> Result<(), String> {
    let seconds = seconds.clamp(3, 120);
    config();
    let file = config_file().ok_or("no config directory")?;
    edit_config_file(&file, |bytes| {
        let mut root: Value = serde_json::from_slice(bytes).map_err(|error| error.to_string())?;
        let object = root
            .as_object_mut()
            .ok_or("visibility.json must contain a JSON object")?;
        object.insert("watch_interval_secs".into(), Value::from(seconds));
        serde_json::to_vec_pretty(&root).map_err(|error| error.to_string())
    })?;
    Ok(())
}

/// For the quick controls: whether the list is on, then each header's stable ID,
/// name, hex color and effective state.
pub fn header_states() -> (bool, Vec<(String, String, String, bool)>) {
    config();
    let session = session();
    let base = base_config();
    let headers = base.headers.iter().map(|header| {
        let enabled = session
            .headers
            .get(&header.id)
            .copied()
            .unwrap_or(header.enabled);
        (
            header.id.clone(),
            header.name.clone(),
            header.display_color().to_owned(),
            enabled,
        )
    });
    (
        session.list.unwrap_or(base.exclusions_enabled),
        headers.collect(),
    )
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
/// Serialized last-good bytes. This distinguishes a real prior configuration
/// from the default in-memory fallback used when startup parsing fails.
static LAST_GOOD_BYTES: Mutex<Option<Vec<u8>>> = Mutex::new(None);
/// True only when a valid on-disk or in-memory last-good configuration exists.
static RECOVERY_AVAILABLE: AtomicBool = AtomicBool::new(false);

fn remember_last_good_bytes(bytes: &[u8]) {
    *LAST_GOOD_BYTES.lock().unwrap_or_else(|p| p.into_inner()) = Some(bytes.to_vec());
    RECOVERY_AVAILABLE.store(true, Ordering::Release);
}

fn last_good_bytes() -> Option<Vec<u8>> {
    LAST_GOOD_BYTES
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .clone()
}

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

    changed |= rename_legacy_headers(&mut root);

    if changed {
        serde_json::to_vec_pretty(&root)
            .map(|updated| (updated, true))
            .map_err(|error| error.to_string())
    } else {
        Ok((bytes.to_vec(), false))
    }
}

/// Moves the old built-in headers to their new IDs and names.
fn rename_legacy_headers(root: &mut Value) -> bool {
    let mut changed = false;
    for (old_id, id, old_name, name) in [
        ("header-nsfw", HEADER_SENSITIVE_ID, "NSFW", "Sensitive"),
        ("header-sketchy", HEADER_MODERATE_ID, "Sketchy", "Moderate"),
    ] {
        let Some(headers) = root.get_mut("headers").and_then(Value::as_array_mut) else {
            break;
        };
        if headers.iter().any(|h| h["id"] == id) {
            continue;
        }
        let Some(header) = headers.iter_mut().find(|h| h["id"] == old_id) else {
            continue;
        };
        header["id"] = id.into();
        if header["name"] == old_name {
            header["name"] = name.into();
        }
        for session in ["startup_session", "custom_startup_session"] {
            if let Some(map) = root
                .get_mut(session)
                .and_then(|s| s.get_mut("headers"))
                .and_then(Value::as_object_mut)
                && let Some(value) = map.remove(old_id)
            {
                map.insert(id.into(), value);
            }
        }
        changed = true;
    }
    changed
}

fn builtin_header_id(name: &str) -> Option<&'static str> {
    match name {
        "NSFW" | "Sensitive" => Some("header-sensitive"),
        "Sketchy" | "Moderate" => Some("header-moderate"),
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

fn backup_file(path: &Path) -> PathBuf {
    path.with_extension("json.bak")
}

fn damaged_file_archive_path(path: &Path) -> PathBuf {
    let file_name = path
        .file_name()
        .unwrap_or(std::ffi::OsStr::new("visibility.json"))
        .to_string_lossy();
    let first = path.with_file_name(format!("{file_name}.corrupt"));
    if !first.exists() {
        return first;
    }

    let timestamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let mut suffix = 0_u32;
    loop {
        let candidate = path.with_file_name(format!("{file_name}.corrupt.{timestamp}.{suffix}"));
        if !candidate.exists() {
            return candidate;
        }
        suffix = suffix.wrapping_add(1);
    }
}

fn read_valid_config(path: &Path) -> Result<(Config, Vec<u8>, bool), String> {
    let bytes = fs::read(path).map_err(|error| error.to_string())?;
    let (migrated, changed) = migrate_config(&bytes)?;
    let config = parse_config(&migrated)?;
    Ok((config, migrated, changed))
}

fn read_config(path: &Path) -> Option<Config> {
    match read_valid_config(path) {
        Ok((config, migrated, changed)) => {
            if changed && let Err(error) = atomic_write(path, &migrated) {
                eprintln!("Could not migrate visibility.json: {error}");
            }
            // Refresh the backup only from a successfully parsed configuration.
            if let Err(error) = atomic_write(&backup_file(path), &migrated) {
                eprintln!("Could not update visibility.json backup: {error}");
            }
            remember_last_good_bytes(&migrated);
            *PROBLEM.lock().unwrap_or_else(|p| p.into_inner()) = None;
            Some(config)
        }
        Err(error) => {
            eprintln!("Could not load visibility.json: {error}");
            *PROBLEM.lock().unwrap_or_else(|p| p.into_inner()) = Some(error);

            // While the app is running, prefer the exact configuration that was
            // already loaded successfully. The disk backup can be older when a
            // backup write previously failed.
            if let Some(previous) = last_good_bytes()
                && let Ok((migrated, changed)) = migrate_config(&previous)
                && let Ok(config) = parse_config(&migrated)
            {
                if let Err(error) = atomic_write(&backup_file(path), &migrated) {
                    eprintln!("Could not refresh visibility.json backup: {error}");
                }
                if changed {
                    remember_last_good_bytes(&migrated);
                }
                RECOVERY_AVAILABLE.store(true, Ordering::Release);
                return Some(config);
            }

            // At startup there is no in-memory last-good value yet, so use the
            // durable backup. A default fallback is never considered a recovery.
            let backup = backup_file(path);
            match read_valid_config(&backup) {
                Ok((config, migrated, changed)) => {
                    if changed {
                        let _ = atomic_write(&backup, &migrated);
                    }
                    remember_last_good_bytes(&migrated);
                    Some(config)
                }
                Err(_) => {
                    RECOVERY_AVAILABLE.store(last_good_bytes().is_some(), Ordering::Release);
                    None
                }
            }
        }
    }
}

/// A load failure to show in the UI. Content loading remains paused until the
/// user explicitly continues with a last-good configuration or resets the file.
pub fn problem() -> Option<String> {
    config();
    PROBLEM.lock().unwrap_or_else(|p| p.into_inner()).clone()
}

pub fn recovery_has_last_good_config() -> bool {
    config();
    RECOVERY_AVAILABLE.load(Ordering::Acquire)
}

/// Continue with the last known-good rules and dismiss the recovery prompt.
pub fn keep_last_good_config() -> Result<(), String> {
    if !recovery_has_last_good_config() {
        return Err("no valid last-good visibility configuration is available".into());
    }

    let path = config_file();
    if let Some(path) = path.as_deref() {
        let backup = backup_file(path);
        let (last_good, bytes) = if let Some(bytes) = last_good_bytes() {
            // Prefer the exact in-memory version already used by the app. It
            // may be newer than the disk backup if a previous backup write failed.
            let (migrated, _) = migrate_config(&bytes)?;
            let config = parse_config(&migrated)?;
            (config, migrated)
        } else {
            let (config, bytes, _) = read_valid_config(&backup)?;
            (config, bytes)
        };

        // Restore the durable copy too, so the same damaged file does not
        // trigger recovery on every launch. Keep the original for inspection.
        let archived_main = if path.exists() {
            let archived = damaged_file_archive_path(path);
            fs::rename(path, &archived).map_err(|error| {
                format!("could not preserve the damaged settings file: {error}")
            })?;
            Some(archived)
        } else {
            None
        };
        let archived_backup = if backup.exists() && read_valid_config(&backup).is_err() {
            let archived = damaged_file_archive_path(&backup);
            if let Err(error) = fs::rename(&backup, &archived) {
                if let Some(main_archive) = archived_main.as_ref() {
                    let _ = fs::rename(main_archive, path);
                }
                return Err(format!("could not preserve the damaged backup: {error}"));
            }
            Some(archived)
        } else {
            None
        };
        if let Err(error) = atomic_write(path, &bytes) {
            if let Some(archived) = archived_main {
                let _ = fs::rename(archived, path);
            }
            if let Some(archived) = archived_backup {
                let _ = fs::rename(archived, &backup);
            }
            return Err(error);
        }
        if let Err(error) = atomic_write(&backup, &bytes) {
            eprintln!("Could not update visibility.json backup: {error}");
        }
        remember_last_good_bytes(&bytes);
        if let Some(state) = STATE.get() {
            let mut state = state.lock().unwrap_or_else(|p| p.into_inner());
            let (generation, session) = current_session();
            state.base = Box::leak(Box::new(last_good));
            state.config = Box::leak(Box::new(apply(state.base.clone(), &session)));
            state.generation = generation;
            state.modified = fs::metadata(path)
                .ok()
                .and_then(|metadata| metadata.modified().ok());
            state.checked = Instant::now();
            state.revision = state.revision.wrapping_add(1);
        }
    }

    *PROBLEM.lock().unwrap_or_else(|p| p.into_inner()) = None;
    RECOVERY_AVAILABLE.store(true, Ordering::Release);
    path_cache()
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .clear();
    Ok(())
}

/// Preserve the damaged file for manual recovery, reset the active config, and
/// continue with every visibility layer disabled.
pub fn discard_damaged_config_and_show_all() -> Result<(), String> {
    let path = config_file().ok_or("no config directory")?;
    let preserved_damaged = if path.exists() {
        let damaged = damaged_file_archive_path(&path);
        fs::rename(&path, &damaged)
            .map_err(|error| format!("could not preserve the damaged settings file: {error}"))?;
        Some(damaged)
    } else {
        None
    };
    let backup = backup_file(&path);
    let preserved_damaged_backup = if backup.exists() && read_valid_config(&backup).is_err() {
        let damaged = damaged_file_archive_path(&backup);
        if let Err(error) = fs::rename(&backup, &damaged) {
            if let Some(main_archive) = preserved_damaged.as_ref() {
                let _ = fs::rename(main_archive, &path);
            }
            return Err(format!("could not preserve the damaged backup: {error}"));
        }
        Some(damaged)
    } else {
        None
    };
    if let Err(error) = atomic_write(&path, DEFAULT_CONFIG.as_bytes()) {
        if let Some(damaged) = preserved_damaged {
            let _ = fs::rename(damaged, &path);
        }
        if let Some(damaged) = preserved_damaged_backup {
            let _ = fs::rename(damaged, &backup);
        }
        return Err(error);
    }
    if let Err(error) = atomic_write(&backup_file(&path), DEFAULT_CONFIG.as_bytes()) {
        eprintln!("Could not update visibility.json backup after reset: {error}");
    }
    let base = parse_config(DEFAULT_CONFIG.as_bytes())?;
    remember_last_good_bytes(DEFAULT_CONFIG.as_bytes());
    set_session(Session {
        show_all: true,
        ..Session::default()
    });
    if let Some(state) = STATE.get() {
        let mut state = state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let (generation, session) = current_session();
        state.base = Box::leak(Box::new(base));
        state.config = Box::leak(Box::new(apply(state.base.clone(), &session)));
        state.generation = generation;
        state.modified = fs::metadata(&path)
            .ok()
            .and_then(|metadata| metadata.modified().ok());
        state.checked = Instant::now();
        state.revision = state.revision.wrapping_add(1);
    }
    *PROBLEM.lock().unwrap_or_else(|p| p.into_inner()) = None;
    RECOVERY_AVAILABLE.store(true, Ordering::Release);
    path_cache()
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .clear();
    Ok(())
}

fn create_default(path: &Path) {
    if path.exists() {
        return;
    }
    let backup = backup_file(path);
    if backup.exists() {
        // A missing main file should not destroy the only valid copy. An
        // existing but damaged backup is also a recovery failure, not a first run.
        match read_valid_config(&backup) {
            Ok((_, bytes, changed)) => {
                if let Err(error) = atomic_write(path, &bytes) {
                    eprintln!("Could not restore visibility.json from its backup: {error}");
                } else if changed && let Err(error) = atomic_write(&backup, &bytes) {
                    eprintln!("Could not update migrated visibility.json backup: {error}");
                }
            }
            Err(error) => {
                eprintln!("Could not read visibility.json backup: {error}");
            }
        }
        return;
    }
    let written = path
        .parent()
        .map_or(Ok(()), |parent| {
            fs::create_dir_all(parent).map_err(|error| error.to_string())
        })
        .and_then(|()| atomic_write(path, DEFAULT_CONFIG.as_bytes()))
        .and_then(|()| atomic_write(&backup, DEFAULT_CONFIG.as_bytes()));
    if let Err(error) = written {
        eprintln!("Could not create visibility.json: {error}");
    }
}

/// Current rules, reloaded when the file changes (checked every 2 seconds).
/// Each accepted edit is leaked so scans in progress keep a stable reference;
/// the cost is a few kilobytes per manual edit.
pub fn config() -> &'static Config {
    if let Some(draft) = draft_config() {
        return draft;
    }
    let file = config_file();
    let modified = || {
        file.as_deref()
            .and_then(|p| fs::metadata(p).ok()?.modified().ok())
    };
    let mut state = STATE
        .get_or_init(|| {
            if let Some(path) = &file {
                create_default(path);
            }
            let base_config = file.as_deref().and_then(read_config).unwrap_or_default();
            initialize_startup_session(&base_config);
            let (generation, session) = current_session();
            let base: &'static Config = Box::leak(Box::new(base_config));
            let config: &'static Config = Box::leak(Box::new(apply(base.clone(), &session)));
            Mutex::new(Loaded {
                checked: Instant::now(),
                modified: modified(),
                base,
                config,
                generation,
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
            // An invalid or half-saved edit keeps the previous rules. At startup,
            // read_config falls back to the durable last-good backup when possible.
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
    if changed {
        path_cache()
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .clear();
    }
    config
}

static STATE: OnceLock<Mutex<Loaded>> = OnceLock::new();

/// The saved rules without quick-control overrides. Call `config` first.
fn base_config() -> &'static Config {
    if let Some(draft) = draft_config() {
        return draft;
    }
    STATE.get().map_or_else(config, |state| {
        state.lock().unwrap_or_else(|p| p.into_inner()).base
    })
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

/// Adds exact file rules to a header. Show settings are left as they are.
/// Works on raw JSON so fields this version does not know are kept.
fn add_file_rules(bytes: &[u8], header_id: &str, paths: &[PathBuf]) -> Result<Vec<u8>, String> {
    let mut root: Value = serde_json::from_slice(bytes).map_err(|e| e.to_string())?;
    let target = root
        .get_mut("headers")
        .and_then(Value::as_array_mut)
        .and_then(|headers| headers.iter_mut().find(|h| h["id"] == header_id))
        .and_then(Value::as_object_mut)
        .ok_or("header not found in visibility.json")?;
    for path in paths {
        // Archives are folder-like visibility containers even though their
        // backing path is a regular filesystem file. Save one rule for the
        // archive itself, never rules for its virtual member paths.
        let list = if path.is_dir() || crate::imaging::helpers::is_supported_archive(path) {
            "folders"
        } else {
            "files"
        };
        let rules = target
            .entry(list)
            .or_insert_with(|| Value::Array(Vec::new()))
            .as_array_mut()
            .ok_or("a rule list has an unexpected shape")?;
        let rule = Value::from(path.to_str().ok_or("path is not valid Unicode")?);
        if !rules.contains(&rule) {
            rules.push(rule);
        }
        // Hiding a folder from elsewhere in the app covers its subfolders.
        if let Some(shallow) = target.get_mut(SHALLOW).and_then(Value::as_array_mut) {
            shallow.retain(|saved| saved.as_str() != path.to_str());
        }
    }
    if let Some(shown) = root["always_show"].as_array_mut() {
        shown.retain(|saved| !paths.iter().any(|path| saved.as_str() == path.to_str()));
    }
    serde_json::to_vec_pretty(&root).map_err(|e| e.to_string())
}

/// Writes a replacement through a unique sibling temporary file.
///
/// `std::fs::rename` replaces an existing destination on Unix, but not on
/// Windows. Use `MoveFileExW(REPLACE_EXISTING)` there so repeated visibility
/// edits can atomically replace an existing `visibility.json` on every OS.
fn atomic_write(path: &Path, bytes: &[u8]) -> Result<(), String> {
    use std::{
        fs::OpenOptions,
        io::{self, Write},
        sync::atomic::{AtomicUsize, Ordering},
    };

    static NEXT_TEMPORARY_ID: AtomicUsize = AtomicUsize::new(0);

    let parent = path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let file_name = path
        .file_name()
        .unwrap_or(std::ffi::OsStr::new("visibility"))
        .to_string_lossy();
    let (temporary, mut file) = loop {
        let id = NEXT_TEMPORARY_ID.fetch_add(1, Ordering::Relaxed);
        let temporary = parent.join(format!(".{file_name}.{}.{}.tmp", std::process::id(), id));
        match OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&temporary)
        {
            Ok(file) => break (temporary, file),
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(error) => return Err(error.to_string()),
        }
    };

    let result = (|| -> io::Result<()> {
        file.write_all(bytes)?;
        file.sync_all()?;
        drop(file);
        replace_file_atomically(&temporary, path)
    })();

    if result.is_err() {
        let _ = fs::remove_file(&temporary);
    }

    result.map_err(|error| error.to_string())
}

#[cfg(windows)]
fn replace_file_atomically(source: &Path, destination: &Path) -> std::io::Result<()> {
    use std::os::windows::ffi::OsStrExt;

    const MOVEFILE_REPLACE_EXISTING: u32 = 0x0000_0001;
    const MOVEFILE_WRITE_THROUGH: u32 = 0x0000_0008;

    #[link(name = "kernel32")]
    unsafe extern "system" {
        #[link_name = "MoveFileExW"]
        fn move_file_ex_w(
            existing_file_name: *const u16,
            new_file_name: *const u16,
            flags: u32,
        ) -> i32;
    }

    let source_wide: Vec<u16> = source
        .as_os_str()
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();
    let destination_wide: Vec<u16> = destination
        .as_os_str()
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();

    // Both paths are in the same directory, so replacement stays on one volume.
    let succeeded = unsafe {
        move_file_ex_w(
            source_wide.as_ptr(),
            destination_wide.as_ptr(),
            MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH,
        )
    };
    if succeeded == 0 {
        Err(std::io::Error::last_os_error())
    } else {
        Ok(())
    }
}

#[cfg(not(windows))]
fn replace_file_atomically(source: &Path, destination: &Path) -> std::io::Result<()> {
    fs::rename(source, destination)
}

/// Replaces the file atomically and makes the next `config` call reread it.
fn save(path: &Path, bytes: &[u8]) -> Result<(), String> {
    // Validate before touching either the main file or its recovery copy.
    let (validated, _) = migrate_config(bytes)?;
    parse_config(&validated)?;
    // Never replace the last-good backup with unreadable or malformed bytes.
    if let Ok((_, previous, _)) = read_valid_config(path) {
        atomic_write(&backup_file(path), &previous)?;
    }
    atomic_write(path, bytes)?;
    // The replacement itself is validated by callers. A backup failure must not
    // report the already-committed main-file edit as failed.
    if let Err(error) = atomic_write(&backup_file(path), bytes) {
        eprintln!("Could not update visibility.json backup: {error}");
    }
    remember_last_good_bytes(&validated);
    if let Some(state) = STATE.get() {
        let mut state = state.lock().unwrap_or_else(|p| p.into_inner());
        state.modified = None;
        state.checked = Instant::now()
            .checked_sub(Duration::from_secs(3))
            .unwrap_or(state.checked);
    }
    path_cache()
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .clear();
    Ok(())
}

pub fn hide(header_id: &str, paths: &[PathBuf]) -> Result<(), String> {
    if paths.is_empty() {
        return Err("only files can be hidden".into());
    }
    config();
    let file = config_file().ok_or("no config directory")?;
    let edit = edit_config_file(&file, |before| add_file_rules(before, header_id, paths))?;
    push_undo(&mut UNDO.lock().unwrap_or_else(|p| p.into_inner()), edit);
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
    /// An always-shown folder or file overrides every list rule, for itself and
    /// its contents, except a file or folder rule set deeper inside it. Parent
    /// folders stay reachable without revealing their other contents.
    fn apply_always_show(&self, path: &Path, is_dir: bool, reasons: &mut Vec<Reason>) {
        if is_dir
            && self
                .always_show
                .iter()
                .any(|p| p != path && p.starts_with(path))
        {
            reasons.clear();
            return;
        }
        let shown = self
            .always_show
            .iter()
            .filter(|p| path.starts_with(p))
            .max_by_key(|p| p.components().count());
        if let Some(shown) = shown {
            reasons.retain(|reason| {
                matches!(
                    reason,
                    Reason::List { rule: Rule::File(rule) | Rule::Folder(rule), .. }
                        if rule != shown && rule.starts_with(shown)
                )
            });
        }
    }

    /// Exclusion-list matches for one path component, including indexed metadata.
    fn list_reasons(&self, path: &Path, is_dir: bool, out: &mut Vec<Reason>) {
        let needs_tags = self.exclusions_enabled
            && self
                .headers
                .iter()
                .any(|header| header.enabled && !header.metadata_tags.rules.is_empty());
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

    /// Older configurations could contain an exact file rule for an archive.
    /// Keep honoring those rules while new Hide actions save archive paths as
    /// folder/container rules. Both kinds still target only the archive file.
    fn archive_file_reasons(&self, path: &Path, out: &mut Vec<Reason>) {
        if !self.exclusions_enabled {
            return;
        }
        for header in self.headers.iter().filter(|header| header.enabled) {
            if header.files.iter().any(|rule| rule == path) {
                out.push(Reason::List {
                    header_id: header.id.clone(),
                    header: header.name.clone(),
                    rule: Rule::File(path.to_path_buf()),
                });
            }
        }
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
            let rules = if is_dir {
                &header.folders
            } else {
                &header.files
            };
            if rules
                .iter()
                .any(|rule| rule == path && !(is_dir && header.is_shallow(rule)))
            {
                let found = path.to_path_buf();
                push(if is_dir {
                    Rule::Folder(found)
                } else {
                    Rule::File(found)
                });
            }
            for keyword in header.keywords.iter().filter(|k| k.matches(path, is_dir)) {
                push(Rule::Keyword {
                    text: keyword.text.clone(),
                    exact: keyword.exact,
                    applies_to: keyword.applies_to.clone(),
                });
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
        if self.dot_hidden
            && path
                .file_name()
                .is_some_and(|n| n.to_string_lossy().starts_with('.'))
        {
            return true;
        }
        #[cfg(windows)]
        {
            use std::os::windows::fs::MetadataExt;
            let mask =
                if self.os_hidden { 0x2 } else { 0 } | if self.windows_system { 0x4 } else { 0 };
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
    active: bool,
    exclusions_active: bool,
    listed: HashSet<String>,
    nomedia: bool,
    ancestor_reasons: Vec<Reason>,
}

impl<'a> DirFilter<'a> {
    pub fn new(config: &'a Config, dir: &Path) -> Self {
        let active = config.has_active_filters();
        let exclusions_active = config.has_active_exclusion_filters();
        let listed = (active && config.hidden_files)
            .then(|| fs::read_to_string(dir.join(".hidden")).ok())
            .flatten()
            .map(|text| {
                text.lines()
                    .filter(|l| !l.is_empty())
                    .map(str::to_owned)
                    .collect()
            })
            .unwrap_or_default();
        let nomedia =
            active && config.nomedia && dir.ancestors().any(|a| a.join(".nomedia").is_file());
        let mut ancestor_reasons = Vec::new();
        if exclusions_active {
            for ancestor in dir.ancestors() {
                config.list_reasons(ancestor, true, &mut ancestor_reasons);
            }
        }
        Self {
            config,
            active,
            exclusions_active,
            listed,
            nomedia,
            ancestor_reasons,
        }
    }

    /// Every reason this child is hidden, in layer order. Empty means visible.
    pub fn reasons(&self, path: &Path, is_dir: bool) -> Vec<Reason> {
        if !self.active || should_block_loading() {
            return Vec::new();
        }
        let mut out = Vec::new();
        if self.config.os_hidden(path) {
            out.push(Reason::OsHidden);
        }
        if path
            .file_name()
            .is_some_and(|n| self.listed.contains(&*n.to_string_lossy()))
        {
            out.push(Reason::HiddenFile);
        }
        if (!is_dir && self.nomedia)
            || (is_dir
                && self.config.nomedia
                && self.config.hide_nomedia_folders
                && path.join(".nomedia").is_file())
        {
            out.push(Reason::NoMedia);
        }
        if !self.exclusions_active {
            return out;
        }
        // Archives are single folder-like containers for visibility purposes.
        // Their physical file path is evaluated once; no member name or virtual
        // archive path is passed through the visibility engine.
        let archive = crate::imaging::helpers::is_supported_archive(path);
        let list_is_dir = is_dir || archive;

        // "Always show" overrides only the JPEG Viewer exclusion list.
        let mut listed = self.ancestor_reasons.clone();
        self.config.list_reasons(path, list_is_dir, &mut listed);
        if archive {
            self.config.archive_file_reasons(path, &mut listed);
        }
        if !is_dir && let Some(parent) = path.parent() {
            for header in self
                .config
                .headers
                .iter()
                .filter(|h| h.enabled && h.is_shallow(parent))
            {
                listed.push(Reason::List {
                    header_id: header.id.clone(),
                    header: header.name.clone(),
                    rule: Rule::Folder(parent.to_path_buf()),
                });
            }
        }
        self.config
            .apply_always_show(path, list_is_dir, &mut listed);
        out.extend(listed);
        out
    }

    pub fn is_visible(&self, path: &Path, is_dir: bool) -> bool {
        !should_block_loading() && (!self.active || self.reasons(path, is_dir).is_empty())
    }
}

/// Every reason a path is hidden, counting its parent folders, without repeats
/// and in layer order.
fn collect_reasons(config: &Config, path: &Path) -> Vec<Reason> {
    if !config.has_active_filters() || should_block_loading() {
        return Vec::new();
    }
    let is_dir = path.is_dir();
    let mut out: Vec<Reason> = Vec::new();
    for child in path.ancestors() {
        let Some(parent) = child.parent() else {
            continue;
        };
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

/// Discard cached path and per-list decisions after an external marker or
/// filesystem change. Queue/Favorites/Recent use a separate short-lived cache.
pub fn invalidate_path_cache() {
    path_cache()
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .clear();
    list_visibility_cache()
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .clear();
}

/// Cached briefly because the UI asks every frame; the expiry also picks up
/// marker file changes.
fn with_reasons<T>(path: &Path, read: impl FnOnce(&[Reason]) -> T) -> T {
    let config = config();
    // When every visibility layer is off (or the master switch is off), skip
    // path-cache locking, archive checks, marker reads and tag-index lookups.
    if !config.has_active_filters() {
        return read(&[]);
    }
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
        self.enabled
            && self.exclusions_enabled
            && self.headers.iter().any(|header| {
                (header.enabled || !header.in_recent || !header.in_favorites || !header.in_queue)
                    && !header.metadata_tags.rules.is_empty()
            })
    }
}

/// Whether active exclusion rules need the background metadata-tag index.
pub fn needs_tag_index() -> bool {
    config().needs_tag_index()
}

impl Header {
    fn has_visibility_rules(&self) -> bool {
        !self.files.is_empty()
            || !self.folders.is_empty()
            || !self.keywords.is_empty()
            || !self.metadata_tags.rules.is_empty()
    }
}

impl Config {
    fn has_active_exclusion_filters(&self) -> bool {
        self.enabled
            && self.exclusions_enabled
            && self
                .headers
                .iter()
                .any(|header| header.enabled && header.has_visibility_rules())
    }

    fn has_active_exclusion_filters_for_list(&self, kind: ListKind) -> bool {
        self.enabled
            && self.exclusions_enabled
            && self
                .headers
                .iter()
                .any(|header| !kind.allows(header) && header.has_visibility_rules())
    }

    fn has_active_os_filters(&self) -> bool {
        (cfg!(any(windows, target_os = "macos")) && self.os_hidden)
            || (cfg!(windows) && self.windows_system)
    }

    fn has_active_filters(&self) -> bool {
        self.enabled
            && (self.dot_hidden
                || self.has_active_os_filters()
                || self.hidden_files
                || self.nomedia
                || self.has_active_exclusion_filters())
    }

    fn has_active_filters_for_list(&self, kind: ListKind) -> bool {
        let system = !kind.shows_system(self)
            && (self.dot_hidden
                || self.has_active_os_filters()
                || self.hidden_files
                || self.nomedia);
        self.enabled && (system || self.has_active_exclusion_filters_for_list(kind))
    }
}

/// Whether any effective visibility layer can currently hide a filesystem path.
/// Masonry uses this to keep its no-filter fast path when all layers are off.
pub fn has_active_filters() -> bool {
    config().has_active_filters()
}

/// Whether any visibility rule can affect a main view or one of the separately
/// filtered Recent, Favorites, or Queue lists.
pub fn has_active_visibility_filters() -> bool {
    let config = config();
    config.has_active_filters()
        || ListKind::ALL
            .iter()
            .any(|&kind| config.has_active_filters_for_list(kind))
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
fn should_block_loading() -> bool {
    // Do not load anything behind the recovery overlay, even when a backup is
    // available. The user must explicitly choose to continue with those rules.
    PROBLEM.lock().unwrap_or_else(|p| p.into_inner()).is_some()
}

pub fn is_path_visible(path: &Path) -> bool {
    // Initialize the on-disk state before checking the recovery gate. This keeps
    // the very first visibility query fail-closed when startup JSON is damaged.
    config();
    if should_block_loading() {
        return false;
    }
    with_reasons(path, <[Reason]>::is_empty)
}

/// Why a stored or explicitly opened path is excluded. Empty means visible.
pub fn path_reasons(path: &Path) -> Vec<Reason> {
    with_reasons(path, <[Reason]>::to_vec)
}

/// A saved exact-path rule, for listing what the user has hidden.
pub struct HiddenRule {
    pub header_id: String,
    pub header: String,
    pub list: &'static str,
    pub index: usize,
    pub path: String,
}

/// Every file and folder rule, newest first within each header.
pub fn hidden_rules() -> Vec<HiddenRule> {
    let mut rules = Vec::new();
    for (header_id, header, _, _) in saved_headers() {
        for (list, index, path) in saved_rules(&header_id).into_iter().rev() {
            if list != "keywords" {
                let (header_id, header) = (header_id.clone(), header.clone());
                rules.push(HiddenRule {
                    header_id,
                    header,
                    list,
                    index,
                    path,
                });
            }
        }
    }
    rules
}

pub fn unhide(rule: &HiddenRule) -> Result<(), String> {
    edit_header(
        &rule.header_id,
        HeaderEdit::RemoveRule {
            list: rule.list,
            index: rule.index,
        },
    )
}

/// Lists with their own per-header setting, independent of the header's main
/// "Show" box.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub enum ListKind {
    Recent,
    Favorites,
    Queue,
}

impl ListKind {
    pub const ALL: [Self; 3] = [Self::Recent, Self::Favorites, Self::Queue];

    pub fn label(self) -> &'static str {
        match self {
            Self::Recent => "Show in recent files",
            Self::Favorites => "Show in favorites",
            Self::Queue => "Show in queues",
        }
    }

    fn key(self) -> &'static str {
        match self {
            Self::Recent => "in_recent",
            Self::Favorites => "in_favorites",
            Self::Queue => "in_queue",
        }
    }

    fn shows_system(self, config: &Config) -> bool {
        match self {
            Self::Recent => config.system_in_recent,
            Self::Favorites => config.system_in_favorites,
            Self::Queue => config.system_in_queue,
        }
    }

    fn allows(self, header: &Header) -> bool {
        match self {
            Self::Recent => header.in_recent,
            Self::Favorites => header.in_favorites,
            Self::Queue => header.in_queue,
        }
    }
}

/// The rules as one list sees them: each header hides unless that list shows it.
fn list_config(mut config: Config, kind: ListKind) -> Config {
    if kind.shows_system(&config) {
        config.dot_hidden = false;
        config.os_hidden = false;
        config.windows_system = false;
        config.hidden_files = false;
        config.nomedia = false;
    }
    for header in &mut config.headers {
        header.enabled = !kind.allows(header);
    }
    config
}

pub fn header_in_list(id: &str, kind: ListKind) -> bool {
    config();
    base_config()
        .headers
        .iter()
        .any(|h| h.id == id && kind.allows(h))
}

pub fn set_header_in_list(id: &str, kind: ListKind, on: bool) -> Result<(), String> {
    save_flag(Some(id), kind.key(), on)
}

pub fn system_in_list(kind: ListKind) -> bool {
    config();
    kind.shows_system(base_config())
}

pub fn set_system_in_list(kind: ListKind, on: bool) -> Result<(), String> {
    let key = match kind {
        ListKind::Recent => "system_in_recent",
        ListKind::Favorites => "system_in_favorites",
        ListKind::Queue => "system_in_queue",
    };
    save_flag(None, key, on)
}

pub fn system_when_opened() -> bool {
    config();
    base_config().system_when_opened
}

pub fn set_system_when_opened(on: bool) -> Result<(), String> {
    save_flag(None, "system_when_opened", on)
}

/// Whether a hidden file may still load because the user opened it: only when
/// that is switched on and no header contributes to hiding it.
pub fn opens_directly(path: &Path) -> bool {
    config().system_when_opened && only_system_reasons(&path_reasons(path))
}

/// Empty reasons mean "not established" (for example a damaged config), so they
/// never allow anything.
fn only_system_reasons(reasons: &[Reason]) -> bool {
    !reasons.is_empty()
        && reasons
            .iter()
            .all(|reason| !matches!(reason, Reason::List { .. }))
}

/// The entries of `paths` that a list may show. Cached briefly because the UI
/// asks every frame.
pub fn paths_in(paths: &[PathBuf], kind: ListKind) -> Vec<PathBuf> {
    paths
        .iter()
        .filter(|p| is_in_list(p, kind))
        .cloned()
        .collect()
}

type SavedListVisibility = HashMap<(PathBuf, ListKind), (Instant, u64, u64, bool)>;

fn list_visibility_cache() -> &'static Mutex<SavedListVisibility> {
    static SAVED: OnceLock<Mutex<SavedListVisibility>> = OnceLock::new();
    SAVED.get_or_init(Default::default)
}

pub fn is_in_list(path: &Path, kind: ListKind) -> bool {
    let base = config();
    if should_block_loading() {
        return false;
    }
    // Each list has a no-op fast path of its own because a header can be enabled
    // for the main viewer while disabled for Recent, Favorites, or Queue.
    if !base.has_active_filters_for_list(kind) {
        return true;
    }
    let current = revision();
    // Metadata-tag results arrive asynchronously. Include their generation so
    // a list item first seen as visible is rechecked as soon as its tags land,
    // rather than waiting for the ordinary five-second path-cache expiry.
    let tag_generation = needs_tag_index()
        .then(tag_index::generation)
        .unwrap_or_default();
    let mut saved = list_visibility_cache()
        .lock()
        .unwrap_or_else(|p| p.into_inner());
    let key = (path.to_path_buf(), kind);
    if let Some((at, at_revision, at_tag_generation, shown)) = saved.get(&key)
        && *at_revision == current
        && *at_tag_generation == tag_generation
        && at.elapsed() < Duration::from_secs(5)
    {
        return *shown;
    }
    static RULES: Mutex<Vec<(ListKind, u64, Arc<Config>)>> = Mutex::new(Vec::new());
    let mut cached = RULES.lock().unwrap_or_else(|p| p.into_inner());
    cached.retain(|(_, at, _)| *at == current);
    let rules = match cached.iter().find(|(saved_kind, ..)| *saved_kind == kind) {
        Some((_, _, rules)) => rules.clone(),
        None => {
            let rules = Arc::new(list_config(base.clone(), kind));
            cached.push((kind, current, rules.clone()));
            rules
        }
    };
    let shown = collect_reasons(&rules, path).is_empty();
    saved.insert(key, (Instant::now(), current, tag_generation, shown));
    shown
}

pub fn visible_paths(paths: &[PathBuf]) -> Vec<PathBuf> {
    paths
        .iter()
        .filter(|p| is_path_visible(p))
        .cloned()
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn atomic_write_replaces_existing_config_and_cleans_up_temporary_files() {
        use std::time::UNIX_EPOCH;

        let unique = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("system clock is after the Unix epoch")
            .as_nanos();
        let directory = std::env::temp_dir().join(format!(
            "jpeg-viewer-visibility-atomic-write-{}-{unique}",
            std::process::id()
        ));
        fs::create_dir(&directory).unwrap();
        let config = directory.join("visibility.json");

        fs::write(&config, b"first").unwrap();
        atomic_write(&config, b"second").unwrap();
        assert_eq!(fs::read(&config).unwrap(), b"second");

        // A second replacement catches Windows' rename-over-existing behavior.
        atomic_write(&config, b"third").unwrap();
        assert_eq!(fs::read(&config).unwrap(), b"third");
        assert_eq!(fs::read_dir(&directory).unwrap().count(), 1);

        fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn system_list_switches_lift_only_the_system_rules() {
        let config = Config {
            enabled: true,
            dot_hidden: true,
            system_in_recent: true,
            ..Config::default()
        };
        let path = Path::new("/photos/.secret.jpg");
        assert!(!config.has_active_filters_for_list(ListKind::Recent));
        assert!(config.has_active_filters_for_list(ListKind::Queue));
        assert!(check_path(
            &list_config(config.clone(), ListKind::Recent),
            path
        ));
        assert!(!check_path(&list_config(config, ListKind::Queue), path));
    }

    #[test]
    fn opening_directly_never_overrides_a_header() {
        let header = Reason::List {
            header_id: "a".into(),
            header: "A".into(),
            rule: Rule::Folder(PathBuf::from("/photos")),
        };
        assert!(only_system_reasons(&[Reason::NoMedia, Reason::HiddenFile]));
        assert!(!only_system_reasons(&[Reason::NoMedia, header]));
        assert!(!only_system_reasons(&[]));
    }

    #[test]
    fn system_home_circle_is_hollow_when_unused_or_hiding() {
        let unused = Config {
            enabled: true,
            ..Config::default()
        };
        let used = Config {
            dot_hidden: true,
            ..unused.clone()
        };
        assert!(home_indicators_for(&unused, &unused)[0].hollow);
        assert!(home_indicators_for(&used, &used)[0].hollow);
        // Temporarily shown: in use, but not hiding right now.
        assert!(!home_indicators_for(&unused, &used)[0].hollow);
    }

    #[test]
    fn invalidating_path_cache_also_clears_per_list_results() {
        let path = std::env::temp_dir().join(format!(
            "jpeg-viewer-list-cache-invalidation-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap_or_default()
                .as_nanos()
        ));
        let key = (path.clone(), ListKind::Queue);
        list_visibility_cache()
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .insert(key.clone(), (Instant::now(), 1, 1, false));

        invalidate_path_cache();

        assert!(
            !list_visibility_cache()
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .contains_key(&key)
        );
    }

    #[test]
    fn default_config_has_three_headers_and_filters_nothing() {
        let config: Config = serde_json::from_str(DEFAULT_CONFIG).unwrap();
        assert_eq!(config.headers.len(), 3);
        assert!(!config.enabled);
        assert!(!config.watch_folders);
        assert_eq!(config.watch_interval_secs, 3);
        assert_eq!(config.startup_mode, StartupMode::Remember);
        assert!(!config.exclusions_enabled && !config.dot_hidden);
        assert!(!config.needs_tag_index());
        assert!(!config.has_active_filters());

        let disabled_engine = Config {
            enabled: false,
            dot_hidden: true,
            hidden_files: true,
            exclusions_enabled: true,
            ..Default::default()
        };
        assert!(!disabled_engine.has_active_filters());
    }

    #[test]
    fn legacy_config_without_watcher_interval_defaults_to_three_seconds() {
        let legacy = DEFAULT_CONFIG.replace("  \"watch_interval_secs\": 3,\n", "");
        let config: Config = serde_json::from_str(&legacy).unwrap();
        assert_eq!(config.watch_interval_secs, 3);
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

        let list_only_header = Config {
            exclusions_enabled: true,
            headers: vec![Header {
                enabled: false,
                in_recent: false,
                in_favorites: true,
                in_queue: true,
                files: vec![PathBuf::from("/private/recent-only.jpg")],
                ..Default::default()
            }],
            ..Default::default()
        };
        assert!(!list_only_header.has_active_filters());
        assert!(list_only_header.has_active_filters_for_list(ListKind::Recent));
        assert!(!list_only_header.has_active_filters_for_list(ListKind::Favorites));
    }

    #[test]
    fn keywords_match_plain_text_and_wildcards() {
        let matches = |text: &str, exact: bool, name: &str| {
            let keyword = Keyword {
                text: text.into(),
                exact,
                ..Default::default()
            };
            keyword.matches(Path::new(name), false)
        };
        assert!(matches("Sensitive", false, "my-nsfw-pic.jpg"));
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
    fn metadata_tag_rule_index_matches_all_rule_fields() {
        let rules = vec![
            MetadataTagRule {
                field: "keyword".into(),
                value: "family".into(),
                exact: false,
            },
            MetadataTagRule {
                field: "keyword".into(),
                value: "family".into(),
                exact: true,
            },
            MetadataTagRule {
                field: "artist".into(),
                value: "alice".into(),
                exact: true,
            },
        ];

        assert_eq!(tag_rule_index(&rules, "keyword", "family", false), Some(0));
        assert_eq!(tag_rule_index(&rules, "keyword", "family", true), Some(1));
        assert_eq!(tag_rule_index(&rules, "artist", "alice", true), Some(2));
        assert_eq!(tag_rule_index(&rules, "artist", "bob", true), None);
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
        config.list_reasons_with_tags(Path::new("/photos/a.jpg"), false, Some(&tags), &mut reasons);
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
    fn tag_rules_can_be_added_matched_and_removed() {
        let start =
            br#"{ "headers": [{ "id": "h", "name": "Private", "enabled": true, "extra": 1 }] }"#;
        let edit = |bytes: &[u8], edit: HeaderEdit| apply_header_edit(bytes, "h", edit).unwrap();
        let add = |field: &str, value: &str| HeaderEdit::AddTagRule {
            field: field.into(),
            value: value.into(),
            exact: false,
        };
        let one = edit(start, add("keyword", " Family "));
        let two = edit(
            &edit(&one, add("rating", "1")),
            HeaderEdit::SetTagMode { all: true },
        );
        let config = parse_config(&two).unwrap();
        let tags = &config.headers[0].metadata_tags;
        assert_eq!(tags.mode, TagMatchMode::All);
        let found = [("keyword".to_owned(), "my family".to_owned())];
        assert!(tags.matching_rules(&found).is_empty());
        let left = edit(&two, HeaderEdit::RemoveTagRule { index: 1 });
        let config = parse_config(&left).unwrap();
        assert_eq!(
            config.headers[0].metadata_tags.matching_rules(&found).len(),
            1
        );
        let value: Value = serde_json::from_slice(&left).unwrap();
        assert_eq!(value["headers"][0]["extra"], 1);
        assert!(apply_header_edit(start, "h", add("keyword", " ")).is_err());
        assert!(apply_header_edit(start, "h", HeaderEdit::RemoveTagRule { index: 0 }).is_err());
    }

    #[test]
    fn updating_keyword_rules_preserves_rule_and_config_fields() {
        let start = br#"{
            "unknown_top_level": true,
            "headers": [{
                "id": "h",
                "name": "Private",
                "unknown_header": 17,
                "keywords": [{
                    "text": "draft",
                    "exact": true,
                    "applies_to": "folders",
                    "unknown_rule": "keep"
                }]
            }]
        }"#;
        let updated = apply_header_edit(
            start,
            "h",
            HeaderEdit::UpdateKeywordRule {
                index: 0,
                text: "private".into(),
                exact: false,
                applies_to: "files".into(),
            },
        )
        .unwrap();
        let value: Value = serde_json::from_slice(&updated).unwrap();
        assert_eq!(value["unknown_top_level"], true);
        assert_eq!(value["headers"][0]["unknown_header"], 17);
        assert_eq!(value["headers"][0]["keywords"][0]["text"], "private");
        assert_eq!(value["headers"][0]["keywords"][0]["exact"], false);
        assert_eq!(value["headers"][0]["keywords"][0]["applies_to"], "files");
        assert_eq!(value["headers"][0]["keywords"][0]["unknown_rule"], "keep");
        assert!(
            apply_header_edit(
                &updated,
                "h",
                HeaderEdit::UpdateKeywordRule {
                    index: 3,
                    text: "x".into(),
                    exact: false,
                    applies_to: String::new(),
                }
            )
            .is_err()
        );
    }

    #[test]
    fn updating_keyword_rules_edits_all_match_options() {
        let start = br#"{
            "headers": [{
                "id": "h",
                "name": "Private",
                "keywords": [
                    {"text":"tag", "exact":true, "applies_to":"files", "keep":1},
                    {"text":"tag", "exact":false, "applies_to":"folders", "keep":2}
                ]
            }]
        }"#;
        let updated = apply_header_edit(
            start,
            "h",
            HeaderEdit::UpdateKeywordRule {
                index: 1,
                text: "private".into(),
                exact: true,
                applies_to: "files".into(),
            },
        )
        .unwrap();
        let value: Value = serde_json::from_slice(&updated).unwrap();
        assert_eq!(value["headers"][0]["keywords"][0]["text"], "tag");
        assert_eq!(value["headers"][0]["keywords"][1]["text"], "private");
        assert_eq!(value["headers"][0]["keywords"][1]["exact"], true);
        assert_eq!(value["headers"][0]["keywords"][1]["applies_to"], "files");
        assert_eq!(value["headers"][0]["keywords"][1]["keep"], 2);
    }

    #[test]
    fn keyword_rule_lookup_distinguishes_same_text_with_different_options() {
        let rules = vec![
            Keyword {
                text: "private".into(),
                exact: true,
                applies_to: "files".into(),
                pattern: OnceLock::new(),
            },
            Keyword {
                text: "private".into(),
                exact: false,
                applies_to: "folders".into(),
                pattern: OnceLock::new(),
            },
        ];
        assert_eq!(
            keyword_rule_index(&rules, "private", false, "folders"),
            Some(1)
        );
        assert_eq!(
            keyword_rule_index(&rules, "private", true, "files"),
            Some(0)
        );
        assert_eq!(keyword_rule_index(&rules, "private", false, "files"), None);
    }

    #[test]
    fn updating_path_rules_replaces_only_the_selected_path() {
        let start = br#"{
            "headers": [{
                "id": "h",
                "name": "Private",
                "files": ["/old/a.jpg", "/keep/b.jpg"],
                "folders": ["/old/folder"]
            }]
        }"#;
        let updated = apply_header_edit(
            start,
            "h",
            HeaderEdit::UpdateRule {
                list: "files",
                index: 0,
                value: "/new/a.jpg".into(),
            },
        )
        .unwrap();
        let value: Value = serde_json::from_slice(&updated).unwrap();
        assert_eq!(value["headers"][0]["files"][0], "/new/a.jpg");
        assert_eq!(value["headers"][0]["files"][1], "/keep/b.jpg");
        assert_eq!(value["headers"][0]["folders"][0], "/old/folder");
    }

    #[test]
    fn updating_metadata_rules_preserves_unknown_fields() {
        let start = br#"{
            "headers": [{
                "id": "h",
                "name": "Private",
                "metadata_tags": {
                    "rules": [{
                        "field": "artist",
                        "value": "alice",
                        "exact": true,
                        "unknown_rule": "keep"
                    }]
                }
            }]
        }"#;
        let updated = apply_header_edit(
            start,
            "h",
            HeaderEdit::UpdateTagRule {
                index: 0,
                field: "keyword".into(),
                value: "private".into(),
                exact: false,
            },
        )
        .unwrap();
        let value: Value = serde_json::from_slice(&updated).unwrap();
        assert_eq!(
            value["headers"][0]["metadata_tags"]["rules"][0]["field"],
            "keyword"
        );
        assert_eq!(
            value["headers"][0]["metadata_tags"]["rules"][0]["value"],
            "private"
        );
        assert_eq!(
            value["headers"][0]["metadata_tags"]["rules"][0]["exact"],
            false
        );
        assert_eq!(
            value["headers"][0]["metadata_tags"]["rules"][0]["unknown_rule"],
            "keep"
        );
        assert!(
            apply_header_edit(
                &updated,
                "h",
                HeaderEdit::UpdateTagRule {
                    index: 9,
                    field: "keyword".into(),
                    value: "private".into(),
                    exact: false,
                }
            )
            .is_err()
        );
    }

    #[test]
    fn legacy_config_migration_adds_version_and_unique_stable_header_ids() {
        let legacy = br#"{
            "extra": "preserve me",
            "headers": [
                { "name": "Private", "enabled": true },
                { "id": "custom-id", "name": "Sensitive", "enabled": false },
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
        assert!(
            headers
                .iter()
                .all(|header| !header["id"].as_str().unwrap().is_empty())
        );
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
    fn user_headers_cannot_take_the_reserved_system_tab_name() {
        assert!(
            apply_header_edit(
                DEFAULT_CONFIG.as_bytes(),
                "",
                HeaderEdit::Add("System".into()),
            )
            .is_err()
        );

        let config: Config = serde_json::from_str(DEFAULT_CONFIG).unwrap();
        let header_id = config.headers[0].id.clone();
        let update = apply_header_edit(
            DEFAULT_CONFIG.as_bytes(),
            &header_id,
            HeaderEdit::Update {
                name: "system".into(),
                color: "#d93025".into(),
            },
        );
        assert!(update.is_err());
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
        assert_eq!(config.headers[0].id, HEADER_SENSITIVE_ID);
        assert_eq!(config.headers[1].id, HEADER_MODERATE_ID);
        assert_eq!(config.headers[2].id, HEADER_PRIVATE_ID);
    }

    #[test]
    fn show_all_reveals_without_editing_rules() {
        let base = Config {
            dot_hidden: true,
            exclusions_enabled: true,
            ..Default::default()
        };
        let session = Session {
            show_all: true,
            ..Default::default()
        };
        let shown = apply(base.clone(), &session);
        assert!(!shown.dot_hidden && !shown.exclusions_enabled);
        assert!(base.dot_hidden && base.exclusions_enabled);
    }

    #[test]
    fn headers_can_be_added_edited_and_removed() {
        let edit = |bytes: &[u8], id: &str, change| apply_header_edit(bytes, id, change).unwrap();
        let added = edit(
            DEFAULT_CONFIG.as_bytes(),
            "",
            HeaderEdit::Add("Work".into()),
        );
        let config: Config = serde_json::from_slice(&added).unwrap();
        assert_eq!(config.headers.len(), 4);
        let id = config.headers[3].id.clone();
        let ruled = edit(
            &added,
            &id,
            HeaderEdit::AddRule {
                list: "keywords",
                value: "draft".into(),
            },
        );
        let config: Config = serde_json::from_slice(&ruled).unwrap();
        assert_eq!(config.headers[3].keywords.len(), 1);
        let cleared = edit(
            &ruled,
            &id,
            HeaderEdit::RemoveRule {
                list: "keywords",
                index: 0,
            },
        );
        let removed = edit(&cleared, "header-sensitive", HeaderEdit::Remove);
        let config: Config = serde_json::from_slice(&removed).unwrap();
        assert_eq!(config.headers.len(), 3);
        assert!(config.headers[2].keywords.is_empty());
        let bad = HeaderEdit::Update {
            name: "x".into(),
            color: "red".into(),
        };
        assert!(apply_header_edit(&removed, &id, bad).is_err());
    }

    #[test]
    fn import_merges_by_id_and_name_or_replaces() {
        let file = br##"{"version":1,"headers":[
            {"id":"header-sensitive","name":"Sensitive","keywords":[{"text":"a"}]},
            {"id":"header-private","name":"Other","color":"#000000"}]}"##;
        let current = DEFAULT_CONFIG.as_bytes();
        let merged = import_list(current, file, false).unwrap();
        let twice = import_list(&merged, file, false).unwrap();
        let config: Config = serde_json::from_slice(&merged).unwrap();
        assert_eq!(config.headers.len(), 4);
        assert_eq!(config.headers[0].keywords.len(), 1);
        assert_ne!(config.headers[3].id, "header-private");
        let again: Config = serde_json::from_slice(&twice).unwrap();
        assert_eq!(again.headers[0].keywords.len(), 1);
        let replaced = import_list(current, file, true).unwrap();
        let config: Config = serde_json::from_slice(&replaced).unwrap();
        assert_eq!(config.headers.len(), 2);
        assert!(import_list(current, b"{}", true).is_err());
        let exported: Value = serde_json::from_slice(&export_list(current).unwrap()).unwrap();
        assert!(exported.get("dot_hidden").is_none());
        assert_eq!(exported["source_platform"], current_platform_name());
    }

    #[test]
    fn import_does_not_store_export_platform_marker_in_live_config() {
        let file = br#"{
            "version": 1,
            "source_platform": "windows",
            "headers": [],
            "always_show": []
        }"#;
        let imported = import_list(DEFAULT_CONFIG.as_bytes(), file, true).unwrap();
        let value: Value = serde_json::from_slice(&imported).unwrap();
        assert!(value.get("source_platform").is_none());
    }

    #[test]
    fn import_review_detects_foreign_path_syntax() {
        assert!(foreign_path_style(r"C:\Photos\a.jpg", false));
        assert!(foreign_path_style(r"\\server\share\a.jpg", false));
        assert!(!foreign_path_style("/mnt/photos/a.jpg", false));
        assert!(foreign_path_style("/home/user/photos/a.jpg", true));
        assert!(!foreign_path_style(r"C:\Photos\a.jpg", true));
        assert!(!foreign_path_style(r"\\server\share\a.jpg", true));
    }

    #[test]
    fn import_path_review_reports_source_platform_for_unavailable_paths() {
        let missing =
            std::env::temp_dir().join(format!("jv-import-platform-{}", rand::random::<u64>()));
        let path = missing.to_string_lossy();
        let problem = import_path_problem(
            &path,
            ImportPathList::Files,
            cfg!(windows),
            Some(if cfg!(target_os = "windows") {
                "linux"
            } else {
                "windows"
            }),
        )
        .unwrap();
        assert!(problem.contains("export was created on"), "{problem}");
    }

    #[test]
    fn import_path_review_groups_same_path_by_rule_collection() {
        let missing =
            std::env::temp_dir().join(format!("jv-import-missing-{}", rand::random::<u64>()));
        let path = missing.to_string_lossy().into_owned();
        let root = serde_json::json!({
            "headers": [
                { "files": [path.clone()] },
                { "files": [path.clone()], "folders": [path.clone()] }
            ],
            "always_show": [path.clone()]
        });
        let (issues, reviewed) = import_path_issues(&root, cfg!(windows), None);
        assert_eq!(reviewed, 3);
        assert_eq!(issues.len(), 3);
        assert_eq!(
            issues
                .iter()
                .find(|issue| issue.list == ImportPathList::Files)
                .unwrap()
                .references,
            2
        );
        assert_eq!(
            issues
                .iter()
                .find(|issue| issue.list == ImportPathList::Folders)
                .unwrap()
                .references,
            1
        );
        assert_eq!(
            issues
                .iter()
                .find(|issue| issue.list == ImportPathList::AlwaysShow)
                .unwrap()
                .references,
            1
        );
    }

    #[test]
    fn import_path_remapping_changes_only_the_selected_collection() {
        let root = std::env::temp_dir().join(format!("jv-import-map-{}", rand::random::<u64>()));
        fs::create_dir_all(&root).unwrap();
        let replacement = root.join("replacement.jpg");
        fs::write(&replacement, b"test").unwrap();
        let replacement_text = replacement.to_str().unwrap();
        let start = br#"{
            "unknown_top_level": true,
            "headers": [{
                "id": "h",
                "files": ["/old/shared", "/old/shared", "/old/other"],
                "folders": ["/old/shared"],
                "unknown_header": 7
            }],
            "always_show": ["/old/shared"]
        }"#;
        let remapped = remap_import_paths(
            start,
            &[ImportPathMapping {
                list: ImportPathList::Files,
                original: "/old/shared".into(),
                replacement: replacement.clone(),
            }],
        )
        .unwrap();
        let value: Value = serde_json::from_slice(&remapped).unwrap();
        assert_eq!(value["unknown_top_level"], true);
        assert_eq!(value["headers"][0]["unknown_header"], 7);
        assert_eq!(value["headers"][0]["files"][0], replacement_text);
        assert_eq!(value["headers"][0]["files"][1], replacement_text);
        assert_eq!(value["headers"][0]["files"][2], "/old/other");
        assert_eq!(value["headers"][0]["folders"][0], "/old/shared");
        assert_eq!(value["always_show"][0], "/old/shared");
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn import_folder_rule_accepts_archive_container_paths() {
        let root =
            std::env::temp_dir().join(format!("jv-import-archive-{}", rand::random::<u64>()));
        fs::create_dir_all(&root).unwrap();
        let archive = root.join("photos.ZIP");
        fs::write(&archive, b"not opened by path review").unwrap();
        assert!(
            import_path_problem(
                archive.to_str().unwrap(),
                ImportPathList::Folders,
                cfg!(windows),
                Some(current_platform_name()),
            )
            .is_none()
        );
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn hidden_item_search_stops_when_superseded() {
        let (found, truncated) = find_hidden_with(
            &Config::default(),
            Path::new("/this-path-must-not-be-read"),
            || true,
        );
        assert!(found.is_empty());
        assert!(!truncated);
    }

    #[test]
    fn hidden_items_are_found_and_can_be_always_shown() {
        let root = std::env::temp_dir().join(format!("jv-hidden-{}", rand::random::<u64>()));
        fs::create_dir_all(root.join(".secret")).unwrap();
        fs::write(root.join(".secret/a.jpg"), b"").unwrap();
        fs::write(root.join("b.jpg"), b"").unwrap();
        let config = Config {
            dot_hidden: true,
            ..Default::default()
        };
        let (found, truncated) = find_hidden_with(&config, &root, || false);
        fs::remove_dir_all(&root).unwrap();
        assert!(!truncated);
        assert_eq!(found, vec![(root.join(".secret"), vec![Reason::OsHidden])]);

        let added = set_always_show_rule(b"{}", Path::new("/a.jpg"), true).unwrap();
        let config: Config = serde_json::from_slice(&added).unwrap();
        assert_eq!(config.always_show, vec![PathBuf::from("/a.jpg")]);
        let removed = set_always_show_rule(&added, Path::new("/a.jpg"), false).unwrap();
        let config: Config = serde_json::from_slice(&removed).unwrap();
        assert!(config.always_show.is_empty());
    }

    #[test]
    fn always_shown_folder_overrules_list_rules() {
        let file = |p: &str| Reason::List {
            header_id: "h".into(),
            header: "h".into(),
            rule: Rule::File(p.into()),
        };
        let config = Config {
            exclusions_enabled: true,
            headers: vec![Header {
                name: "Private".into(),
                enabled: true,
                folders: vec!["/p/secret".into(), "/p/secret/trip".into()],
                files: vec!["/p/secret/trip/no.jpg".into()],
                ..Default::default()
            }],
            always_show: vec!["/p/secret/trip".into()],
            ..Default::default()
        };
        assert!(check_path(&config, Path::new("/p/secret/trip/a.jpg")));
        assert!(check_path(&config, Path::new("/p/secret/trip/sub/a.jpg")));
        assert!(!check_path(&config, Path::new("/p/secret/other.jpg")));
        assert!(!check_path(&config, Path::new("/p/secret/trip/no.jpg")));
        let mut passage = vec![file("/p/secret")];
        config.apply_always_show(Path::new("/p/secret"), true, &mut passage);
        assert!(passage.is_empty());
    }

    #[test]
    fn each_list_has_its_own_header_setting() {
        let config = Config {
            exclusions_enabled: true,
            headers: vec![Header {
                name: "Private".into(),
                enabled: false,
                files: vec!["/p/a.jpg".into()],
                in_queue: true,
                ..Default::default()
            }],
            ..Default::default()
        };
        let path = Path::new("/p/a.jpg");
        assert!(check_path(
            &list_config(config.clone(), ListKind::Queue),
            path
        ));
        assert!(!check_path(&list_config(config, ListKind::Recent), path));
    }

    #[test]
    fn hiding_adds_a_rule_and_keeps_unknown_fields() {
        let bytes = add_file_rules(
            DEFAULT_CONFIG.replacen('{', "{\"extra\": 1,", 1).as_bytes(),
            HEADER_PRIVATE_ID,
            &[PathBuf::from("/photos/a.jpg")],
        )
        .unwrap();
        let value: Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(value["extra"], 1);
        let mut config: Config = serde_json::from_slice(&bytes).unwrap();
        // Hiding records a rule; the show settings decide whether it applies.
        config.enabled = true;
        config.exclusions_enabled = true;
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
        let edit =
            |before: &str, after: &str| (before.as_bytes().to_vec(), after.as_bytes().to_vec());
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
    fn hiding_an_archive_saves_one_folder_rule_for_the_archive_path() {
        let bytes = add_file_rules(
            DEFAULT_CONFIG.as_bytes(),
            HEADER_PRIVATE_ID,
            &[PathBuf::from("/photos/private.zip")],
        )
        .unwrap();
        let value: Value = serde_json::from_slice(&bytes).unwrap();
        let private = value["headers"]
            .as_array()
            .unwrap()
            .iter()
            .find(|header| header["id"] == HEADER_PRIVATE_ID)
            .unwrap();
        assert_eq!(private["folders"][0], "/photos/private.zip");
        assert!(private["files"].as_array().is_none_or(Vec::is_empty));
    }

    #[test]
    fn archive_paths_use_folder_rules_as_single_containers() {
        let config = Config {
            exclusions_enabled: true,
            headers: vec![Header {
                enabled: true,
                folders: vec![PathBuf::from("/photos/private.zip")],
                ..Default::default()
            }],
            ..Default::default()
        };

        assert!(!check_path(&config, Path::new("/photos/private.zip")));
        assert!(check_path(&config, Path::new("/photos/public.zip")));
    }

    #[test]
    fn archive_keyword_rules_match_the_archive_name_not_member_names() {
        let config = Config {
            exclusions_enabled: true,
            headers: vec![Header {
                enabled: true,
                keywords: vec![Keyword {
                    text: "private".into(),
                    exact: false,
                    applies_to: "folders".into(),
                    ..Default::default()
                }],
                ..Default::default()
            }],
            ..Default::default()
        };

        assert!(!check_path(&config, Path::new("/photos/private-trip.zip")));
        assert!(check_path(&config, Path::new("/photos/public-trip.zip")));
    }

    #[test]
    fn archive_paths_keep_legacy_exact_file_rules_working() {
        let config = Config {
            exclusions_enabled: true,
            headers: vec![Header {
                enabled: true,
                files: vec![PathBuf::from("/photos/private.zip")],
                ..Default::default()
            }],
            ..Default::default()
        };

        assert!(!check_path(&config, Path::new("/photos/private.zip")));
        assert!(check_path(&config, Path::new("/photos/public.zip")));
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

    #[test]
    fn folder_without_subfolders_hides_only_its_own_files() {
        let config = Config {
            exclusions_enabled: true,
            headers: vec![Header {
                enabled: true,
                folders: vec![PathBuf::from("/photos/secret")],
                folders_without_subfolders: vec![PathBuf::from("/photos/secret")],
                ..Default::default()
            }],
            ..Default::default()
        };
        assert!(!check_path(&config, Path::new("/photos/secret/a.jpg")));
        assert!(check_path(&config, Path::new("/photos/secret/trip/a.jpg")));
    }

    #[test]
    fn saving_a_draft_keeps_rules_added_elsewhere() {
        let base = serde_json::json!({"headers": [{"id": "a", "name": "A", "files": ["1"]}]});
        let draft = serde_json::json!({"headers": [{"id": "a", "name": "B", "files": []}]});
        let current =
            serde_json::json!({"headers": [{"id": "a", "name": "A", "files": ["1", "2"]}]});
        let merged = merge_changes(&base, &draft, &current);
        assert_eq!(merged["headers"][0]["name"], "B");
        assert_eq!(merged["headers"][0]["files"], serde_json::json!(["2"]));
    }
}
