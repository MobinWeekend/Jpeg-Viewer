//! Unsaved Settings changes and config file edits.
use super::*;
use serde_json::Value;
use std::fs;
use std::path::Path;
use std::sync::Mutex;
use std::time::Duration;
use std::time::Instant;

pub(super) fn edit_config_file(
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

pub(super) fn reload_soon() {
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
pub(super) struct Draft {
    pub(super) base: Vec<u8>,
    pub(super) bytes: Vec<u8>,
    pub(super) config: &'static Config,
}

pub(super) static DRAFT: Mutex<Option<Draft>> = Mutex::new(None);

thread_local! {
    pub(super) static EDITING: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

pub(super) fn draft_config() -> Option<&'static Config> {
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
pub(super) fn merge_changes(base: &Value, draft: &Value, current: &Value) -> Value {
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
