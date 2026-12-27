//! Top-level and per-header on/off settings.
use super::*;
use serde_json::Value;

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
    pub(super) const ALL: [Self; 8] = [
        Self::Engine,
        Self::DotHidden,
        Self::OsHidden,
        Self::WindowsSystem,
        Self::HiddenFiles,
        Self::Nomedia,
        Self::HideNomediaFolders,
        Self::Exclusions,
    ];

    pub(super) fn key(self) -> &'static str {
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

    pub(super) fn get(self, config: &Config) -> bool {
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

/// Changes one boolean at the top level, or `enabled` on the header with this ID.
/// Works on raw JSON so every other field is kept.
pub(super) fn set_flag(
    bytes: &[u8],
    header: Option<&str>,
    key: &str,
    value: bool,
) -> Result<Vec<u8>, String> {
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

pub(super) fn save_flag(header_id: Option<&str>, key: &str, value: bool) -> Result<(), String> {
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
