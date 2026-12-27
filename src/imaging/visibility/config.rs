//! The saved configuration model and its defaults.
use super::*;
use serde::Deserialize;
use std::path::Path;
use std::path::PathBuf;

#[derive(Clone, Deserialize)]
#[serde(default)]
pub struct Config {
    #[allow(dead_code)]
    #[serde(default = "current_config_version")]
    pub(super) version: u32,
    #[serde(default = "default_engine_enabled")]
    pub(super) enabled: bool,
    pub(super) watch_folders: bool,
    pub(super) watch_interval_secs: u64,
    pub(super) startup_mode: StartupMode,
    pub(super) startup_session: Session,
    pub(super) custom_startup_session: Session,
    pub(super) dot_hidden: bool,
    pub(super) os_hidden: bool,
    pub(super) windows_system: bool,
    pub(super) hidden_files: bool,
    pub(super) nomedia: bool,
    pub(super) hide_nomedia_folders: bool,
    pub(super) exclusions_enabled: bool,
    /// Whether items hidden by the system rules (not by a header) still load
    /// when opened directly, or appear in these lists.
    pub(super) system_when_opened: bool,
    pub(super) system_in_recent: bool,
    pub(super) system_in_favorites: bool,
    pub(super) system_in_queue: bool,
    pub(super) headers: Vec<Header>,
    pub(super) always_show: Vec<PathBuf>,
    pub(super) shortcut: String,
    pub(super) hide_all_shortcut: String,
    pub(super) show_all_shortcut: String,
    /// Whether Home shows one circle per header.
    pub(super) home_indicator: bool,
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

pub(super) fn default_engine_enabled() -> bool {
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
    pub(super) fn as_str(self) -> &'static str {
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
    pub(super) id: String,
    pub(super) name: String,
    pub(super) color: String,
    pub(super) enabled: bool,
    pub(super) files: Vec<PathBuf>,
    pub(super) folders: Vec<PathBuf>,
    /// Entries of `folders` that cover only their own files. Kept as a separate
    /// list so older versions still hide them, subfolders included.
    pub(super) folders_without_subfolders: Vec<PathBuf>,
    pub(super) keywords: Vec<Keyword>,
    pub(super) metadata_tags: MetadataTagRules,
    /// Whether this header's files still appear in these lists.
    pub(super) in_recent: bool,
    pub(super) in_favorites: bool,
    pub(super) in_queue: bool,
}

pub(super) const CONFIG_VERSION: u32 = 1;

pub(super) fn current_config_version() -> u32 {
    CONFIG_VERSION
}

pub(super) const HEADER_SENSITIVE_ID: &str = "header-sensitive";

pub(super) const HEADER_MODERATE_ID: &str = "header-moderate";

#[cfg(test)]
pub(super) const HEADER_PRIVATE_ID: &str = "header-private";

/// Written on first run so the three default headers exist and can be edited.
/// Every filtering layer starts off, so nothing is hidden until enabled.
pub(super) const DEFAULT_CONFIG: &str = r##"{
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

impl Header {
    pub(super) fn is_shallow(&self, folder: &Path) -> bool {
        self.folders_without_subfolders.iter().any(|p| p == folder)
            && self.folders.iter().any(|p| p == folder)
            && !crate::imaging::helpers::is_supported_archive(folder)
    }

    pub(super) fn display_color(&self) -> &str {
        match (self.color.as_str(), self.id.as_str()) {
            ("", "header-sensitive") => "#d93025",
            ("", "header-moderate") => "#e8901c",
            ("", "header-private") => "#8e44ad",
            (color, _) => color,
        }
    }
}
