//! "Always show" rules and the search for hidden items.
use super::*;
use serde_json::Value;
use std::fs;
use std::path::Path;
use std::path::PathBuf;

pub(super) fn set_always_show_rule(bytes: &[u8], path: &Path, on: bool) -> Result<Vec<u8>, String> {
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
pub(super) fn find_hidden_with(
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
