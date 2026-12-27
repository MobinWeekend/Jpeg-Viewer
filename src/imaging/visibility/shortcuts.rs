//! Configurable visibility shortcuts.
use super::*;
use serde_json::Value;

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

    pub(super) fn key(self) -> &'static str {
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
