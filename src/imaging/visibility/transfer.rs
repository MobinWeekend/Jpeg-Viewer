//! Import and export of the rules.
use super::*;
use serde_json::Value;
use std::collections::HashSet;
use std::fs;
use std::path::Path;
use std::path::PathBuf;
use std::sync::Arc;

/// Which imported path collection contains a saved path rule.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ImportPathList {
    Files,
    Folders,
    AlwaysShow,
}

impl ImportPathList {
    pub fn label(self) -> &'static str {
        match self {
            Self::Files => "File rules",
            Self::Folders => "Folder rules",
            Self::AlwaysShow => "Always Show",
        }
    }

    pub(super) fn json_key(self) -> &'static str {
        match self {
            Self::Files => "files",
            Self::Folders => "folders",
            Self::AlwaysShow => "always_show",
        }
    }
}

/// One imported path group that needs review on this computer.
#[derive(Clone, Debug)]
pub struct ImportPathIssue {
    pub path: String,
    pub list: ImportPathList,
    pub references: usize,
    pub problem: String,
}

/// A validated import that can be reviewed before it changes the live config.
/// The original bytes are retained so the source file cannot change between
/// preview and confirmation.
#[derive(Clone)]
pub struct ImportPreview {
    pub(super) source: PathBuf,
    pub(super) bytes: Arc<Vec<u8>>,
    pub(super) issues: Arc<Vec<ImportPathIssue>>,
    pub(super) header_count: usize,
    pub(super) reviewed_path_count: usize,
    pub(super) source_platform: Option<String>,
}

impl ImportPreview {
    pub fn source(&self) -> &Path {
        &self.source
    }

    pub fn issues(&self) -> &[ImportPathIssue] {
        &self.issues
    }

    pub fn header_count(&self) -> usize {
        self.header_count
    }

    pub fn reviewed_path_count(&self) -> usize {
        self.reviewed_path_count
    }

    pub fn source_platform(&self) -> Option<&str> {
        self.source_platform.as_deref()
    }
}

/// Replaces occurrences of one imported path in the selected rule collection.
#[derive(Clone, Debug)]
pub struct ImportPathMapping {
    pub list: ImportPathList,
    pub original: String,
    pub replacement: PathBuf,
}

/// The parts of the configuration that belong to the exclusion list.
pub(super) const LIST_KEYS: [&str; 4] = ["version", "exclusions_enabled", "headers", "always_show"];

pub(super) fn current_platform_name() -> &'static str {
    if cfg!(target_os = "windows") {
        "windows"
    } else if cfg!(target_os = "macos") {
        "macos"
    } else if cfg!(target_os = "linux") {
        "linux"
    } else {
        "other"
    }
}

pub(super) fn export_list(bytes: &[u8]) -> Result<Vec<u8>, String> {
    let root: Value = serde_json::from_slice(bytes).map_err(|e| e.to_string())?;
    let mut out = serde_json::Map::new();
    for key in LIST_KEYS {
        if let Some(value) = root.get(key) {
            out.insert(key.into(), value.clone());
        }
    }
    // This export-only field helps review POSIX paths when moving between
    // Linux and macOS, where the path syntax itself does not identify the OS.
    out.insert("source_platform".into(), current_platform_name().into());
    serde_json::to_vec_pretty(&out).map_err(|e| e.to_string())
}

/// Adds the items of `from` that `into` lacks.
pub(super) fn union(into: &mut Value, from: &Value) {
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
pub(super) fn import_list(
    current: &[u8],
    imported: &[u8],
    replace: bool,
) -> Result<Vec<u8>, String> {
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
                    // A folder stays shallow only if no side includes its subfolders.
                    let has = |h: &Value, key: &str, p: &Value| {
                        h[key].as_array().is_some_and(|l| l.contains(p))
                    };
                    let deep = |h: &Value, p: &Value| has(h, "folders", p) && !has(h, SHALLOW, p);
                    let mut shallow = Vec::new();
                    for (from, other) in [(&*existing, header), (header, &*existing)] {
                        for p in from[SHALLOW].as_array().into_iter().flatten() {
                            if !deep(other, p) && !shallow.contains(p) {
                                shallow.push(p.clone());
                            }
                        }
                    }
                    if !shallow.is_empty() || !existing[SHALLOW].is_null() {
                        existing[SHALLOW] = Value::Array(shallow);
                    }
                    for list in ["files", "folders", "keywords"] {
                        union(&mut existing[list], &header[list]);
                    }
                    let tags = &header["metadata_tags"];
                    if existing["metadata_tags"]["rules"]
                        .as_array()
                        .is_none_or(Vec::is_empty)
                    {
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

pub(super) fn foreign_path_style(path: &str, host_is_windows: bool) -> bool {
    let bytes = path.as_bytes();
    let windows_drive = bytes.len() >= 3
        && bytes[0].is_ascii_alphabetic()
        && bytes[1] == b':'
        && matches!(bytes[2], b'/' | b'\\');
    let windows_unc = path.starts_with("\\\\") || path.starts_with("//");
    if host_is_windows {
        path.starts_with('/') && !path.starts_with("//")
    } else {
        windows_drive || windows_unc
    }
}

pub(super) fn import_path_problem(
    path: &str,
    list: ImportPathList,
    host_is_windows: bool,
    source_platform: Option<&str>,
) -> Option<String> {
    if foreign_path_style(path, host_is_windows) {
        return Some(if host_is_windows {
            "POSIX-style path from another platform".into()
        } else {
            "Windows drive/UNC path from another platform".into()
        });
    }

    let path_ref = Path::new(path);
    if !path_ref.exists() {
        return Some(
            match source_platform.filter(|source| *source != current_platform_name()) {
                Some(source) => {
                    format!("path is unavailable here; this export was created on {source}")
                }
                None => "path is not available on this computer".into(),
            },
        );
    }
    match list {
        ImportPathList::Files if !path_ref.is_file() => {
            Some("this rule expects a file, but the path is not a file".into())
        }
        ImportPathList::Folders
            if !path_ref.is_dir() && !crate::imaging::helpers::is_supported_archive(path_ref) =>
        {
            Some("this rule expects a folder or archive container, but the path is neither".into())
        }
        _ => None,
    }
}

pub(super) fn add_import_path_group(
    groups: &mut Vec<(ImportPathList, String, usize)>,
    list: ImportPathList,
    value: &Value,
) {
    let Some(path) = value.as_str() else { return };
    if let Some((_, _, count)) = groups
        .iter_mut()
        .find(|(existing_list, existing_path, _)| *existing_list == list && existing_path == path)
    {
        *count += 1;
    } else {
        groups.push((list, path.to_owned(), 1));
    }
}

pub(super) fn import_path_issues(
    root: &Value,
    host_is_windows: bool,
    source_platform: Option<&str>,
) -> (Vec<ImportPathIssue>, usize) {
    let mut groups: Vec<(ImportPathList, String, usize)> = Vec::new();
    if let Some(headers) = root.get("headers").and_then(Value::as_array) {
        for header in headers {
            for (list, key) in [
                (ImportPathList::Files, "files"),
                (ImportPathList::Folders, "folders"),
            ] {
                if let Some(paths) = header.get(key).and_then(Value::as_array) {
                    for path in paths {
                        add_import_path_group(&mut groups, list, path);
                    }
                }
            }
        }
    }
    if let Some(paths) = root.get("always_show").and_then(Value::as_array) {
        for path in paths {
            add_import_path_group(&mut groups, ImportPathList::AlwaysShow, path);
        }
    }

    let reviewed = groups.len();
    let issues = groups
        .into_iter()
        .filter_map(|(list, path, references)| {
            import_path_problem(&path, list, host_is_windows, source_platform).map(|problem| {
                ImportPathIssue {
                    path,
                    list,
                    references,
                    problem,
                }
            })
        })
        .collect();
    (issues, reviewed)
}

pub(super) fn preview_import_bytes(
    source: PathBuf,
    bytes: &[u8],
    host_is_windows: bool,
) -> Result<ImportPreview, String> {
    let (migrated, _) = migrate_config(bytes)?;
    let _: Config = serde_json::from_slice(&migrated).map_err(|error| error.to_string())?;
    let root: Value = serde_json::from_slice(&migrated).map_err(|error| error.to_string())?;
    let source_platform = root.get("source_platform").and_then(Value::as_str);
    let headers = root
        .get("headers")
        .and_then(Value::as_array)
        .ok_or("this file has no exclusion headers")?;
    let (issues, reviewed_path_count) = import_path_issues(&root, host_is_windows, source_platform);
    Ok(ImportPreview {
        source,
        bytes: Arc::new(migrated),
        issues: Arc::new(issues),
        header_count: headers.len(),
        reviewed_path_count,
        source_platform: source_platform.map(str::to_owned),
    })
}

/// Reads and validates an import file without changing the active settings.
pub fn inspect_import(source: &Path) -> Result<ImportPreview, String> {
    let bytes = fs::read(source).map_err(|error| error.to_string())?;
    preview_import_bytes(source.to_path_buf(), &bytes, cfg!(windows))
}

pub(super) fn remap_import_paths(
    imported: &[u8],
    mappings: &[ImportPathMapping],
) -> Result<Vec<u8>, String> {
    let mut root: Value = serde_json::from_slice(imported).map_err(|error| error.to_string())?;
    for mapping in mappings {
        let replacement = mapping
            .replacement
            .to_str()
            .ok_or("replacement path is not valid Unicode")?;
        if !mapping.replacement.exists() {
            return Err(format!("replacement path does not exist: {replacement}"));
        }
        match mapping.list {
            ImportPathList::Files if !mapping.replacement.is_file() => {
                return Err(format!("replacement must be a file: {replacement}"));
            }
            ImportPathList::Folders
                if !mapping.replacement.is_dir()
                    && !crate::imaging::helpers::is_supported_archive(&mapping.replacement) =>
            {
                return Err(format!(
                    "replacement must be a folder or archive: {replacement}"
                ));
            }
            _ => {}
        }

        if mapping.list == ImportPathList::AlwaysShow {
            if let Some(paths) = root.get_mut("always_show").and_then(Value::as_array_mut) {
                for path in paths {
                    if path.as_str() == Some(mapping.original.as_str()) {
                        *path = Value::String(replacement.to_owned());
                    }
                }
            }
        } else if let Some(headers) = root.get_mut("headers").and_then(Value::as_array_mut) {
            let key = mapping.list.json_key();
            for header in headers {
                for key in [Some(key), (key == "folders").then_some(SHALLOW)]
                    .into_iter()
                    .flatten()
                {
                    if let Some(paths) = header.get_mut(key).and_then(Value::as_array_mut) {
                        for path in paths {
                            if path.as_str() == Some(mapping.original.as_str()) {
                                *path = Value::String(replacement.to_owned());
                            }
                        }
                    }
                }
            }
        }
    }
    serde_json::to_vec_pretty(&root).map_err(|error| error.to_string())
}

pub(super) fn missing_import_path_count(config: &Config) -> usize {
    config
        .headers
        .iter()
        .flat_map(|header| header.files.iter().chain(&header.folders))
        .chain(config.always_show.iter())
        .filter(|path| !path.exists())
        .count()
}

pub fn export_to(destination: &Path) -> Result<(), String> {
    config();
    let file = config_file().ok_or("no config directory")?;
    let bytes = fs::read(file).map_err(|error| error.to_string())?;
    fs::write(destination, export_list(&bytes)?).map_err(|error| error.to_string())
}

/// Applies a reviewed import. Unmapped paths are intentionally kept verbatim.
/// A selected replacement changes only the matching rule collection and never
/// changes or moves anything on the filesystem.
pub fn import_reviewed(
    preview: &ImportPreview,
    replace: bool,
    mappings: &[ImportPathMapping],
) -> Result<usize, String> {
    config();
    let file = config_file().ok_or("no config directory")?;
    let remapped = remap_import_paths(&preview.bytes, mappings)?;
    edit_config_file(&file, |before| import_list(before, &remapped, replace))?;
    UNDO.lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .clear();
    config();
    Ok(missing_import_path_count(base_config()))
}
