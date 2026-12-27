//! Parsing and upgrading older config files.
use super::*;
use serde_json::Value;
use std::collections::HashSet;

pub(super) fn parse_config(bytes: &[u8]) -> Result<Config, String> {
    serde_json::from_slice(bytes).map_err(|error| error.to_string())
}

/// Adds the current schema version and stable IDs to older files. Existing IDs
/// are retained, and duplicate or empty IDs are replaced exactly once on disk.
pub(super) fn migrate_config(bytes: &[u8]) -> Result<(Vec<u8>, bool), String> {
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
pub(super) fn rename_legacy_headers(root: &mut Value) -> bool {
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

pub(super) fn builtin_header_id(name: &str) -> Option<&'static str> {
    match name {
        "NSFW" | "Sensitive" => Some("header-sensitive"),
        "Sketchy" | "Moderate" => Some("header-moderate"),
        "Private" => Some("header-private"),
        _ => None,
    }
}

pub(super) fn generate_header_id(used_ids: &mut HashSet<String>) -> String {
    loop {
        let id = format!("header-{:032x}", rand::random::<u128>());
        if used_ids.insert(id.clone()) {
            return id;
        }
    }
}
