//! Central visibility rules from `visibility.json` in the app config
//! directory. Nothing here modifies user files or filesystem attributes.
use crate::app::workspace::tag_index;
use serde::Deserialize;
use serde_json::Value;
use std::{
    sync::Arc,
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
    shortcut: String,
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

pub enum HeaderEdit {
    Add(String),
    Remove,
    Update { name: String, color: String },
    /// `list` is "keywords", "files" or "folders".
    AddRule { list: &'static str, value: String },
    RemoveRule { list: &'static str, index: usize },
    AddTagRule { field: String, value: String, exact: bool },
    RemoveTagRule { index: usize },
    /// Whether every tag rule must match, or any one of them.
    SetTagMode { all: bool },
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
                if name.trim().is_empty() || hex.len() != 6 || !hex.chars().all(|c| c.is_ascii_hexdigit()) {
                    return Err("enter a name and a color such as #d93025".into());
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
            HeaderEdit::RemoveRule { list, index } => {
                let rules = headers[position][list]
                    .as_array_mut()
                    .ok_or("rule list not found")?;
                if index >= rules.len() {
                    return Err("rule not found".into());
                }
                rules.remove(index);
            }
            HeaderEdit::AddTagRule { field, value, exact } => {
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

/// The parts of the configuration that belong to the exclusion list.
const LIST_KEYS: [&str; 4] = ["version", "exclusions_enabled", "headers", "always_show"];

fn export_list(bytes: &[u8]) -> Result<Vec<u8>, String> {
    let root: Value = serde_json::from_slice(bytes).map_err(|e| e.to_string())?;
    let mut out = serde_json::Map::new();
    for key in LIST_KEYS {
        if let Some(value) = root.get(key) {
            out.insert(key.into(), value.clone());
        }
    }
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
                    for list in ["files", "folders", "keywords"] {
                        union(&mut existing[list], &header[list]);
                    }
                    let tags = &header["metadata_tags"];
                    if existing["metadata_tags"]["rules"].as_array().is_none_or(Vec::is_empty) {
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

pub fn export_to(destination: &Path) -> Result<(), String> {
    config();
    let file = config_file().ok_or("no config directory")?;
    let bytes = fs::read(file).map_err(|e| e.to_string())?;
    fs::write(destination, export_list(&bytes)?).map_err(|e| e.to_string())
}

/// Returns how many file and folder rules point to paths not found here.
/// Those rules are kept.
pub fn import_from(source: &Path, replace: bool) -> Result<usize, String> {
    config();
    let file = config_file().ok_or("no config directory")?;
    let imported = fs::read(source).map_err(|e| e.to_string())?;
    edit_config_file(&file, |before| import_list(before, &imported, replace))?;
    UNDO.lock().unwrap_or_else(|p| p.into_inner()).clear();
    config();
    Ok(base_config()
        .headers
        .iter()
        .flat_map(|h| h.files.iter().chain(&h.folders))
        .filter(|path| !path.exists())
        .count())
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
fn find_hidden_with(config: &Config, root: &Path) -> (Vec<HiddenItem>, bool) {
    let (mut found, mut visited) = (Vec::new(), 0_usize);
    let mut stack = vec![root.to_path_buf()];
    while let Some(folder) = stack.pop() {
        let Ok(entries) = fs::read_dir(&folder) else { continue };
        let filter = DirFilter::new(config, &folder);
        for entry in entries.flatten() {
            visited += 1;
            if visited > 20_000 || found.len() >= 500 {
                return (found, true);
            }
            // `file_type` does not follow links, so link loops are not entered.
            let Ok(kind) = entry.file_type() else { continue };
            let path = entry.path();
            if !kind.is_dir() && !crate::imaging::helpers::is_supported_image(&path) {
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

pub fn find_hidden(root: &Path) -> (Vec<HiddenItem>, bool) {
    find_hidden_with(config(), root)
}

pub const DEFAULT_SHORTCUT: &str = "Ctrl+Shift+H";

pub fn shortcut() -> String {
    config();
    match base_config().shortcut.as_str() {
        "" => DEFAULT_SHORTCUT.to_owned(),
        saved => saved.to_owned(),
    }
}

pub fn set_shortcut(text: &str) -> Result<(), String> {
    config();
    let file = config_file().ok_or("no config directory")?;
    edit_config_file(&file, |before| {
        let mut root: Value = serde_json::from_slice(before).map_err(|e| e.to_string())?;
        root["shortcut"] = text.into();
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
        rules.headers.iter_mut().for_each(|header| header.enabled = true);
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
            Reason::List { header_id, header, .. } => {
                let color = header_states()
                    .1
                    .into_iter()
                    .find(|(id, ..)| *id == header_id)
                    .map(|(_, _, color, _)| color)
                    .unwrap_or_default();
                ItemTag { name: header, color, from_list: true }
            }
            _ => ItemTag { name: "System".into(), color: "#8a8a8a".into(), from_list: false },
        };
        if !tags.iter().any(|seen| seen.name == tag.name) {
            tags.push(tag);
        }
    }
    let tags = Arc::new(tags);
    cache.items.insert(path.to_path_buf(), (Instant::now(), tags.clone()));
    tags
}

/// Removes the exact file rules for `paths`. A file that a folder or keyword
/// rule still tags is added to "Always Show".
pub fn unhide_paths(paths: &[PathBuf]) -> Result<(), String> {
    for path in paths {
        let text = path.display().to_string();
        while let Some(rule) = hidden_rules()
            .into_iter()
            .find(|rule| rule.list == "files" && rule.path == text)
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
        rules.iter().any(|rule| rule.header_id == header_id && rule.path == text)
    };
    if !paths.is_empty() && paths.iter().all(own) {
        return RuleState::Own;
    }
    let name = saved_headers().into_iter().find(|h| h.0 == header_id).map(|h| h.1);
    let tagged = |path: &PathBuf| {
        item_tags(path).iter().any(|tag| tag.from_list && Some(&tag.name) == name.as_ref())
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
        let list = if path.is_dir() { "folders" } else { "files" };
        let rules = target
            .entry(list)
            .or_insert_with(|| Value::Array(Vec::new()))
            .as_array_mut()
            .ok_or("a rule list has an unexpected shape")?;
        let rule = Value::from(path.to_str().ok_or("path is not valid Unicode")?);
        if !rules.contains(&rule) {
            rules.push(rule);
        }
    }
    if let Some(shown) = root["always_show"].as_array_mut() {
        shown.retain(|saved| {
            !paths.iter().any(|path| saved.as_str() == path.to_str())
        });
    }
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

    /// An always-shown folder or file overrides every list rule, for itself and
    /// its contents, except a file or folder rule set deeper inside it. Parent
    /// folders stay reachable without revealing their other contents.
    fn apply_always_show(&self, path: &Path, is_dir: bool, reasons: &mut Vec<Reason>) {
        if is_dir && self.always_show.iter().any(|p| p != path && p.starts_with(path)) {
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
            config.list_reasons(ancestor, true, &mut ancestor_reasons);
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
        let mut listed = self.ancestor_reasons.clone();
        self.config.list_reasons(path, is_dir, &mut listed);
        self.config.apply_always_show(path, is_dir, &mut listed);
        out.extend(listed);
        out
    }

    pub fn is_visible(&self, path: &Path, is_dir: bool) -> bool {
        self.reasons(path, is_dir).is_empty()
    }
}

/// Every reason a path is hidden, counting its parent folders, without repeats
/// and in layer order.
fn collect_reasons(config: &Config, path: &Path) -> Vec<Reason> {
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
                rules.push(HiddenRule { header_id, header, list, index, path });
            }
        }
    }
    rules
}

pub fn unhide(rule: &HiddenRule) -> Result<(), String> {
    edit_header(
        &rule.header_id,
        HeaderEdit::RemoveRule { list: rule.list, index: rule.index },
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
    for header in &mut config.headers {
        header.enabled = !kind.allows(header);
    }
    config
}

pub fn header_in_list(id: &str, kind: ListKind) -> bool {
    config();
    base_config().headers.iter().any(|h| h.id == id && kind.allows(h))
}

pub fn set_header_in_list(id: &str, kind: ListKind, on: bool) -> Result<(), String> {
    save_flag(Some(id), kind.key(), on)
}

/// The entries of `paths` that a list may show. Cached briefly because the UI
/// asks every frame.
pub fn paths_in(paths: &[PathBuf], kind: ListKind) -> Vec<PathBuf> {
    paths.iter().filter(|p| is_in_list(p, kind)).cloned().collect()
}

pub fn is_in_list(path: &Path, kind: ListKind) -> bool {
    type Saved = HashMap<(PathBuf, ListKind), (Instant, u64, bool)>;
    static SAVED: OnceLock<Mutex<Saved>> = OnceLock::new();
    let current = revision();
    let mut saved = SAVED
        .get_or_init(Default::default)
        .lock()
        .unwrap_or_else(|p| p.into_inner());
    let key = (path.to_path_buf(), kind);
    if let Some((at, at_revision, shown)) = saved.get(&key)
        && *at_revision == current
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
            let rules = Arc::new(list_config(config().clone(), kind));
            cached.push((kind, current, rules.clone()));
            rules
        }
    };
    let shown = collect_reasons(&rules, path).is_empty();
    saved.insert(key, (Instant::now(), current, shown));
    shown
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
    fn tag_rules_can_be_added_matched_and_removed() {
        let start = br#"{ "headers": [{ "id": "h", "name": "Private", "enabled": true, "extra": 1 }] }"#;
        let edit = |bytes: &[u8], edit: HeaderEdit| apply_header_edit(bytes, "h", edit).unwrap();
        let add = |field: &str, value: &str| HeaderEdit::AddTagRule {
            field: field.into(),
            value: value.into(),
            exact: false,
        };
        let one = edit(start, add("keyword", " Family "));
        let two = edit(&edit(&one, add("rating", "1")), HeaderEdit::SetTagMode { all: true });
        let config = parse_config(&two).unwrap();
        let tags = &config.headers[0].metadata_tags;
        assert_eq!(tags.mode, TagMatchMode::All);
        let found = [("keyword".to_owned(), "my family".to_owned())];
        assert!(tags.matching_rules(&found).is_empty());
        let left = edit(&two, HeaderEdit::RemoveTagRule { index: 1 });
        let config = parse_config(&left).unwrap();
        assert_eq!(config.headers[0].metadata_tags.matching_rules(&found).len(), 1);
        let value: Value = serde_json::from_slice(&left).unwrap();
        assert_eq!(value["headers"][0]["extra"], 1);
        assert!(apply_header_edit(start, "h", add("keyword", " ")).is_err());
        assert!(apply_header_edit(start, "h", HeaderEdit::RemoveTagRule { index: 0 }).is_err());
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
    fn headers_can_be_added_edited_and_removed() {
        let edit = |bytes: &[u8], id: &str, change| apply_header_edit(bytes, id, change).unwrap();
        let added = edit(DEFAULT_CONFIG.as_bytes(), "", HeaderEdit::Add("Work".into()));
        let config: Config = serde_json::from_slice(&added).unwrap();
        assert_eq!(config.headers.len(), 4);
        let id = config.headers[3].id.clone();
        let ruled = edit(&added, &id, HeaderEdit::AddRule { list: "keywords", value: "draft".into() });
        let config: Config = serde_json::from_slice(&ruled).unwrap();
        assert_eq!(config.headers[3].keywords.len(), 1);
        let cleared = edit(&ruled, &id, HeaderEdit::RemoveRule { list: "keywords", index: 0 });
        let removed = edit(&cleared, "header-nsfw", HeaderEdit::Remove);
        let config: Config = serde_json::from_slice(&removed).unwrap();
        assert_eq!(config.headers.len(), 3);
        assert!(config.headers[2].keywords.is_empty());
        let bad = HeaderEdit::Update { name: "x".into(), color: "red".into() };
        assert!(apply_header_edit(&removed, &id, bad).is_err());
    }

    #[test]
    fn import_merges_by_id_and_name_or_replaces() {
        let file = br##"{"version":1,"headers":[
            {"id":"header-nsfw","name":"NSFW","keywords":[{"text":"a"}]},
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
    }

    #[test]
    fn hidden_items_are_found_and_can_be_always_shown() {
        let root = std::env::temp_dir().join(format!("jv-hidden-{}", rand::random::<u64>()));
        fs::create_dir_all(root.join(".secret")).unwrap();
        fs::write(root.join(".secret/a.jpg"), b"").unwrap();
        fs::write(root.join("b.jpg"), b"").unwrap();
        let config = Config { dot_hidden: true, ..Default::default() };
        let (found, truncated) = find_hidden_with(&config, &root);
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
        assert!(check_path(&list_config(config.clone(), ListKind::Queue), path));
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
