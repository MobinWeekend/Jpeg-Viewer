//! Editing headers and their rules.
use super::*;
use serde_json::Value;
use std::path::Path;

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
pub(super) fn tag_settings(
    header: &mut Value,
) -> Result<&mut serde_json::Map<String, Value>, String> {
    header
        .as_object_mut()
        .ok_or("header has an unexpected shape")?
        .entry("metadata_tags")
        .or_insert_with(|| Value::Object(serde_json::Map::new()))
        .as_object_mut()
        .ok_or_else(|| "tag rules have an unexpected shape".to_owned())
}

pub(super) const SHALLOW: &str = "folders_without_subfolders";

pub(super) fn set_shallow(header: &mut Value, path: &Value, shallow: bool) {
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
pub(super) fn apply_header_edit(
    bytes: &[u8],
    id: &str,
    edit: HeaderEdit,
) -> Result<Vec<u8>, String> {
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
pub(super) fn keyword_rule_index(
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

pub(super) fn tag_rule_index(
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
