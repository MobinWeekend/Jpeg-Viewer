//! Temporary overrides and the startup mode.
use super::*;
use serde::Deserialize;
use serde_json::Value;
use std::collections::HashMap;
use std::sync::Mutex;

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

pub(super) static SESSION: Mutex<Option<(u64, Session)>> = Mutex::new(None);

pub(super) fn current_session() -> (u64, Session) {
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

pub(super) fn initialize_startup_session(config: &Config) {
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

pub(super) fn apply(mut config: Config, session: &Session) -> Config {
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

pub(super) fn persist_session_if_remember(session: &Session) -> Result<(), String> {
    if startup_mode() == StartupMode::Remember {
        save_session_field("startup_session", session)?;
    }
    Ok(())
}

pub(super) fn save_session_field(key: &str, session: &Session) -> Result<(), String> {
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
