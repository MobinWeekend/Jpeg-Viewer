//! Adding and removing rules for selected files.
use super::*;
use serde_json::Value;
use std::collections::HashMap;
use std::path::Path;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::Mutex;
use std::sync::OnceLock;
use std::time::Duration;
use std::time::Instant;

/// One marker on a thumbnail.
pub struct ItemTag {
    pub name: String,
    pub color: String,
    /// Stable exclusion-header identity, when this tag came from a header.
    pub header_id: Option<String>,
    /// From the exclusion list, so "Unhide" can lift it.
    pub from_list: bool,
}

/// Everything that tags a file, whether or not it is currently being shown.
/// Cached because thumbnails ask every frame.
pub fn item_tags(path: &Path) -> Arc<Vec<ItemTag>> {
    #[derive(Default)]
    struct Cache {
        rules: Option<(u64, Config)>,
        items: HashMap<PathBuf, (Instant, Arc<Vec<ItemTag>>)>,
    }
    static CACHE: OnceLock<Mutex<Cache>> = OnceLock::new();
    config();
    let current = revision();
    let mut cache = CACHE
        .get_or_init(Default::default)
        .lock()
        .unwrap_or_else(|p| p.into_inner());
    if cache.rules.as_ref().is_none_or(|(at, _)| *at != current) {
        let mut rules = base_config().clone();
        rules.dot_hidden = true;
        rules.os_hidden = true;
        rules.hidden_files = true;
        rules.nomedia = true;
        rules.exclusions_enabled = true;
        rules
            .headers
            .iter_mut()
            .for_each(|header| header.enabled = true);
        cache.rules = Some((current, rules));
        cache.items.clear();
    }
    if let Some((at, tags)) = cache.items.get(path)
        && at.elapsed() < Duration::from_secs(10)
    {
        return tags.clone();
    }
    let Some((_, rules)) = &cache.rules else {
        return Arc::default();
    };
    let mut tags: Vec<ItemTag> = Vec::new();
    for reason in collect_reasons(rules, path) {
        let tag = match reason {
            Reason::List {
                header_id, header, ..
            } => {
                let color = header_states()
                    .1
                    .into_iter()
                    .find(|(id, ..)| *id == header_id)
                    .map(|(_, _, color, _)| color)
                    .unwrap_or_default();
                ItemTag {
                    name: header,
                    color,
                    header_id: Some(header_id),
                    from_list: true,
                }
            }
            _ => ItemTag {
                name: "System".into(),
                color: "#8a8a8a".into(),
                header_id: None,
                from_list: false,
            },
        };
        if !tags.iter().any(|seen| {
            seen.name == tag.name && seen.header_id == tag.header_id
        }) {
            tags.push(tag);
        }
    }
    let tags = Arc::new(tags);
    cache
        .items
        .insert(path.to_path_buf(), (Instant::now(), tags.clone()));
    tags
}

/// Removes exact path rules for `paths`. An item still tagged by an inherited
/// folder or keyword rule is added to "Always Show".
pub fn unhide_paths(paths: &[PathBuf]) -> Result<(), String> {
    for path in paths {
        let text = path.display().to_string();
        while let Some(rule) = hidden_rules()
            .into_iter()
            .find(|rule| rule.path == text && rule.list != "keywords")
        {
            unhide(&rule)?;
        }
        if item_tags(path).iter().any(|tag| tag.from_list) {
            set_always_show(path, true)?;
        }
    }
    Ok(())
}

/// How one header relates to a set of items.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum RuleState {
    Off,
    /// Every item has its own rule, which can be removed.
    Own,
    /// Tagged by a folder or keyword rule that covers more than these items.
    Inherited,
}

pub fn rule_state(header_id: &str, paths: &[PathBuf]) -> RuleState {
    let rules = hidden_rules();
    let own = |path: &PathBuf| {
        let text = path.display().to_string();
        rules
            .iter()
            .any(|rule| rule.header_id == header_id && rule.path == text)
    };
    if !paths.is_empty() && paths.iter().all(own) {
        return RuleState::Own;
    }
    let name = saved_headers()
        .into_iter()
        .find(|h| h.0 == header_id)
        .map(|h| h.1);
    let tagged = |path: &PathBuf| {
        item_tags(path)
            .iter()
            .any(|tag| tag.from_list && Some(&tag.name) == name.as_ref())
    };
    // A partly tagged selection stays unticked, so ticking covers the rest.
    if !paths.is_empty() && paths.iter().all(tagged) && !paths.iter().any(own) {
        RuleState::Inherited
    } else {
        RuleState::Off
    }
}

/// Removes this header's own file and folder rules for `paths`.
pub fn remove_rules(header_id: &str, paths: &[PathBuf]) -> Result<(), String> {
    for path in paths {
        let text = path.display().to_string();
        while let Some(rule) = hidden_rules()
            .into_iter()
            .find(|rule| rule.header_id == header_id && rule.path == text)
        {
            unhide(&rule)?;
        }
    }
    Ok(())
}

/// Adds exact file rules to a header. Show settings are left as they are.
/// Works on raw JSON so fields this version does not know are kept.
pub(super) fn add_file_rules(
    bytes: &[u8],
    header_id: &str,
    paths: &[PathBuf],
) -> Result<Vec<u8>, String> {
    let mut root: Value = serde_json::from_slice(bytes).map_err(|e| e.to_string())?;
    let target = root
        .get_mut("headers")
        .and_then(Value::as_array_mut)
        .and_then(|headers| headers.iter_mut().find(|h| h["id"] == header_id))
        .and_then(Value::as_object_mut)
        .ok_or("header not found in visibility.json")?;
    for path in paths {
        // Archives are folder-like visibility containers even though their
        // backing path is a regular filesystem file. Save one rule for the
        // archive itself, never rules for its virtual member paths.
        let list = if path.is_dir() || crate::imaging::helpers::is_supported_archive(path) {
            "folders"
        } else {
            "files"
        };
        let rules = target
            .entry(list)
            .or_insert_with(|| Value::Array(Vec::new()))
            .as_array_mut()
            .ok_or("a rule list has an unexpected shape")?;
        let rule = Value::from(path.to_str().ok_or("path is not valid Unicode")?);
        if !rules.contains(&rule) {
            rules.push(rule);
        }
        // Hiding a folder from elsewhere in the app covers its subfolders.
        if let Some(shallow) = target.get_mut(SHALLOW).and_then(Value::as_array_mut) {
            shallow.retain(|saved| saved.as_str() != path.to_str());
        }
    }
    if let Some(shown) = root["always_show"].as_array_mut() {
        shown.retain(|saved| !paths.iter().any(|path| saved.as_str() == path.to_str()));
    }
    serde_json::to_vec_pretty(&root).map_err(|e| e.to_string())
}

pub fn hide(header_id: &str, paths: &[PathBuf]) -> Result<(), String> {
    if paths.is_empty() {
        return Err("only files can be hidden".into());
    }
    config();
    let file = config_file().ok_or("no config directory")?;
    let edit = edit_config_file(&file, |before| add_file_rules(before, header_id, paths))?;
    push_undo(&mut UNDO.lock().unwrap_or_else(|p| p.into_inner()), edit);
    Ok(())
}
