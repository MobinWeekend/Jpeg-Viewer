//! Cached visibility lookups used by the rest of the app.
use super::*;
use crate::app::workspace::tag_index;
use std::collections::HashMap;
use std::path::Path;
use std::path::PathBuf;
use std::sync::Mutex;
use std::sync::OnceLock;
use std::time::Duration;
use std::time::Instant;

pub(super) type PathCache = Mutex<HashMap<PathBuf, (Instant, Option<u64>, Vec<Reason>)>>;

pub(super) fn path_cache() -> &'static PathCache {
    static CACHE: OnceLock<PathCache> = OnceLock::new();
    CACHE.get_or_init(PathCache::default)
}

/// Discard cached path and per-list decisions after an external marker or
/// filesystem change. Queue/Favorites/Recent use a separate short-lived cache.
pub fn invalidate_path_cache() {
    path_cache()
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .clear();
    list_visibility_cache()
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .clear();
}

/// Cached briefly because the UI asks every frame; the expiry also picks up
/// marker file changes.
pub(super) fn with_reasons<T>(path: &Path, read: impl FnOnce(&[Reason]) -> T) -> T {
    let config = config();
    // When every visibility layer is off (or the master switch is off), skip
    // path-cache locking, archive checks, marker reads and tag-index lookups.
    if !config.has_active_filters() {
        return read(&[]);
    }
    let tag_generation = config.needs_tag_index().then(tag_index::generation);
    let mut cache = path_cache()
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    if let Some((checked, cached_generation, reasons)) = cache.get(path)
        && *cached_generation == tag_generation
        && checked.elapsed() < Duration::from_secs(5)
    {
        return read(reasons);
    }
    let reasons = collect_reasons(config, path);
    let result = read(&reasons);
    cache.insert(
        path.to_path_buf(),
        (Instant::now(), tag_generation, reasons),
    );
    result
}

/// Process-local revision of the effective visibility rules.
/// It changes after a saved-config reload or a session quick-control change.
pub fn revision() -> u64 {
    config();
    STATE
        .get()
        .map(|state| state.lock().unwrap_or_else(|p| p.into_inner()).revision)
        .unwrap_or_default()
}

/// Visibility of a stored path (recent, pinned, favorite), including hidden
/// parent folders. Metadata-tag results participate once indexed.
pub(super) fn should_block_loading() -> bool {
    // Do not load anything behind the recovery overlay, even when a backup is
    // available. The user must explicitly choose to continue with those rules.
    PROBLEM.lock().unwrap_or_else(|p| p.into_inner()).is_some()
}

pub fn is_path_visible(path: &Path) -> bool {
    // Initialize the on-disk state before checking the recovery gate. This keeps
    // the very first visibility query fail-closed when startup JSON is damaged.
    config();
    if should_block_loading() {
        return false;
    }
    with_reasons(path, <[Reason]>::is_empty)
}

/// Why a stored or explicitly opened path is excluded. Empty means visible.
pub fn path_reasons(path: &Path) -> Vec<Reason> {
    with_reasons(path, <[Reason]>::to_vec)
}

/// A saved exact-path rule, for listing what the user has hidden.
pub struct HiddenRule {
    pub header_id: String,
    pub header: String,
    pub list: &'static str,
    pub index: usize,
    pub path: String,
}

/// Every file and folder rule, newest first within each header.
pub fn hidden_rules() -> Vec<HiddenRule> {
    let mut rules = Vec::new();
    for (header_id, header, _, _) in saved_headers() {
        for (list, index, path) in saved_rules(&header_id).into_iter().rev() {
            if list != "keywords" {
                let (header_id, header) = (header_id.clone(), header.clone());
                rules.push(HiddenRule {
                    header_id,
                    header,
                    list,
                    index,
                    path,
                });
            }
        }
    }
    rules
}

pub fn unhide(rule: &HiddenRule) -> Result<(), String> {
    edit_header(
        &rule.header_id,
        HeaderEdit::RemoveRule {
            list: rule.list,
            index: rule.index,
        },
    )
}
