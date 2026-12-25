//! Central visibility rules from `visibility.json` in the app config
//! directory. Nothing here modifies user files or filesystem attributes.
use serde::Deserialize;
use serde_json::Value;
use std::{
    collections::{HashMap, HashSet},
    fs,
    path::{Path, PathBuf},
    sync::{Mutex, OnceLock},
    time::{Duration, Instant, SystemTime},
};

#[derive(Clone, Default, Deserialize)]
#[serde(default)]
pub struct Config {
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
    name: String,
    color: String,
    enabled: bool,
    files: Vec<PathBuf>,
    folders: Vec<PathBuf>,
    keywords: Vec<Keyword>,
}

#[derive(Clone, Default, Deserialize)]
#[serde(default)]
pub struct Keyword {
    text: String,
    exact: bool,
    /// "files", "folders", or empty for both.
    applies_to: String,
}

impl Keyword {
    fn matches(&self, path: &Path, is_dir: bool) -> bool {
        let skipped = if is_dir { "files" } else { "folders" };
        if self.text.is_empty() || self.applies_to == skipped {
            return false;
        }
        let Some(name) = path.file_name() else { return false };
        let name = name.to_string_lossy().to_lowercase();
        let text = self.text.to_lowercase();
        if self.exact { name == text } else { name.contains(&text) }
    }
}

/// Written on first run so the three default headers exist and can be edited.
/// Every layer starts off, so nothing is filtered until the user enables it.
const DEFAULT_CONFIG: &str = r##"{
  "dot_hidden": false, "os_hidden": false, "windows_system": false,
  "hidden_files": false, "nomedia": false, "hide_nomedia_folders": false,
  "exclusions_enabled": false,
  "headers": [
    { "name": "NSFW", "color": "#d93025", "enabled": true, "files": [], "folders": [], "keywords": [] },
    { "name": "Sketchy", "color": "#e8901c", "enabled": true, "files": [], "folders": [], "keywords": [] },
    { "name": "Private", "color": "#8e44ad", "enabled": true, "files": [], "folders": [], "keywords": [] }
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
}

/// Temporary quick-control overrides. Never written to disk.
#[derive(Clone, Default)]
pub struct Session {
    pub show_all: bool,
    pub show_os: bool,
    pub show_markers: bool,
    pub list: Option<bool>,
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
        if let Some(enabled) = session.headers.get(&header.name) {
            header.enabled = *enabled;
        }
    }
    config
}

/// For the quick controls: whether the list is on, then each header's name,
/// hex color and state.
pub fn header_states() -> (bool, Vec<(String, String, bool)>) {
    config();
    let session = session();
    let base = base_config();
    let headers = base.headers.iter().map(|header| {
        let color = match (header.color.as_str(), header.name.as_str()) {
            ("", "NSFW") => "#d93025",
            ("", "Sketchy") => "#e8901c",
            ("", "Private") => "#8e44ad",
            (color, _) => color,
        };
        let enabled = session.headers.get(&header.name).copied().unwrap_or(header.enabled);
        (header.name.clone(), color.to_owned(), enabled)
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

fn read_config(path: &Path) -> Option<Config> {
    let bytes = fs::read(path).ok()?;
    serde_json::from_slice(&bytes)
        .map_err(|error| eprintln!("Invalid visibility.json: {error}"))
        .ok()
}

fn create_default(path: &Path) {
    if path.exists() {
        return;
    }
    let written = path
        .parent()
        .map_or(Ok(()), fs::create_dir_all)
        .and_then(|()| fs::write(path, DEFAULT_CONFIG));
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
        state.config = Box::leak(Box::new(apply(state.base.clone(), &session)));
    }
    state.config
}

static STATE: OnceLock<Mutex<Loaded>> = OnceLock::new();

/// The saved rules without quick-control overrides. Call `config` first.
fn base_config() -> &'static Config {
    STATE
        .get()
        .map_or_else(config, |state| state.lock().unwrap_or_else(|p| p.into_inner()).base)
}

/// Contents of the config file before and after the last hide.
static UNDO: Mutex<Option<(Vec<u8>, Vec<u8>)>> = Mutex::new(None);

/// Adds exact file rules to a header and turns that header and the list on.
/// Works on raw JSON so fields this version does not know are kept.
fn add_file_rules(bytes: &[u8], header: &str, paths: &[PathBuf]) -> Result<Vec<u8>, String> {
    let mut root: Value = serde_json::from_slice(bytes).map_err(|e| e.to_string())?;
    let target = root
        .get_mut("headers")
        .and_then(Value::as_array_mut)
        .and_then(|headers| headers.iter_mut().find(|h| h["name"] == header))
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

/// Replaces the file atomically and makes the next `config` call reread it.
fn save(path: &Path, bytes: &[u8]) -> Result<(), String> {
    let temporary = path.with_extension("json.tmp");
    fs::write(&temporary, bytes)
        .and_then(|()| fs::rename(&temporary, path))
        .map_err(|e| e.to_string())?;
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

pub fn hide(header: &str, paths: &[PathBuf]) -> Result<(), String> {
    config();
    let file = config_file().ok_or("no config directory")?;
    let before = fs::read(&file).map_err(|e| e.to_string())?;
    let after = add_file_rules(&before, header, paths)?;
    save(&file, &after)?;
    *UNDO.lock().unwrap_or_else(|p| p.into_inner()) = Some((before, after));
    Ok(())
}

pub fn can_undo() -> bool {
    UNDO.lock().unwrap_or_else(|p| p.into_inner()).is_some()
}

/// Reverts the last hide, unless the file has been edited since.
pub fn undo_hide() -> Result<(), String> {
    let (before, after) = UNDO
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .take()
        .ok_or("nothing to undo")?;
    let file = config_file().ok_or("no config directory")?;
    if fs::read(&file).map_err(|e| e.to_string())? != after {
        return Err("visibility.json changed since".into());
    }
    save(&file, &before)
}

impl Config {
    /// Exclusion-list matches for one path component, as "header / list / rule".
    fn list_reasons(&self, path: &Path, is_dir: bool, out: &mut Vec<String>) {
        if !self.exclusions_enabled {
            return;
        }
        for header in self.headers.iter().filter(|h| h.enabled) {
            let (list, rules) = if is_dir { ("folder", &header.folders) } else { ("file", &header.files) };
            if rules.iter().any(|rule| rule == path) {
                out.push(format!("{} / {list} / {}", header.name, path.display()));
            }
            for keyword in header.keywords.iter().filter(|k| k.matches(path, is_dir)) {
                out.push(format!("{} / keyword / {}", header.name, keyword.text));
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
    ancestor_reasons: Vec<String>,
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
    pub fn reasons(&self, path: &Path, is_dir: bool) -> Vec<String> {
        let mut out = Vec::new();
        if self.config.os_hidden(path) {
            out.push("operating system hidden".to_owned());
        }
        if path.file_name().is_some_and(|n| self.listed.contains(&*n.to_string_lossy())) {
            out.push(".hidden".to_owned());
        }
        if (!is_dir && self.nomedia)
            || (is_dir && self.config.nomedia && self.config.hide_nomedia_folders && path.join(".nomedia").is_file())
        {
            out.push(".nomedia".to_owned());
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

fn check_path(config: &Config, path: &Path) -> bool {
    let is_dir = path.is_dir();
    path.ancestors().all(|child| match child.parent() {
        Some(parent) => DirFilter::new(config, parent)
            .is_visible(child, child != path || is_dir),
        None => true,
    })
}

type PathCache = Mutex<HashMap<PathBuf, (Instant, bool)>>;

fn path_cache() -> &'static PathCache {
    static CACHE: OnceLock<PathCache> = OnceLock::new();
    CACHE.get_or_init(PathCache::default)
}

/// Visibility of a stored path (recent, pinned, favorite), including hidden
/// parent folders. Cached briefly because the UI asks every frame; the expiry
/// also picks up marker file changes.
pub fn is_path_visible(path: &Path) -> bool {
    let mut cache = path_cache()
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    if let Some((checked, visible)) = cache.get(path)
        && checked.elapsed() < Duration::from_secs(5)
    {
        return *visible;
    }
    let visible = check_path(config(), path);
    cache.insert(path.to_path_buf(), (Instant::now(), visible));
    visible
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
            "Private",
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
