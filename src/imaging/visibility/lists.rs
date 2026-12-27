//! Separate filtering for Recent, Favorites and Queue.
use super::*;
use crate::app::workspace::tag_index;
use std::collections::HashMap;
use std::path::Path;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::Mutex;
use std::sync::OnceLock;
use std::time::Duration;
use std::time::Instant;

/// Lists with their own per-header setting, independent of the header's main
/// "Show" box.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub enum ListKind {
    Recent,
    Favorites,
    Queue,
}

impl ListKind {
    pub const ALL: [Self; 3] = [Self::Recent, Self::Favorites, Self::Queue];

    pub fn label(self) -> &'static str {
        match self {
            Self::Recent => "Show in recent files",
            Self::Favorites => "Show in favorites",
            Self::Queue => "Show in queues",
        }
    }

    pub(super) fn key(self) -> &'static str {
        match self {
            Self::Recent => "in_recent",
            Self::Favorites => "in_favorites",
            Self::Queue => "in_queue",
        }
    }

    pub(super) fn shows_system(self, config: &Config) -> bool {
        match self {
            Self::Recent => config.system_in_recent,
            Self::Favorites => config.system_in_favorites,
            Self::Queue => config.system_in_queue,
        }
    }

    pub(super) fn allows(self, header: &Header) -> bool {
        match self {
            Self::Recent => header.in_recent,
            Self::Favorites => header.in_favorites,
            Self::Queue => header.in_queue,
        }
    }
}

/// The rules as one list sees them: each header hides unless that list shows it.
pub(super) fn list_config(mut config: Config, kind: ListKind) -> Config {
    if kind.shows_system(&config) {
        config.dot_hidden = false;
        config.os_hidden = false;
        config.windows_system = false;
        config.hidden_files = false;
        config.nomedia = false;
    }
    for header in &mut config.headers {
        header.enabled = !kind.allows(header);
    }
    config
}

pub fn header_in_list(id: &str, kind: ListKind) -> bool {
    config();
    base_config()
        .headers
        .iter()
        .any(|h| h.id == id && kind.allows(h))
}

pub fn set_header_in_list(id: &str, kind: ListKind, on: bool) -> Result<(), String> {
    save_flag(Some(id), kind.key(), on)
}

pub fn system_in_list(kind: ListKind) -> bool {
    config();
    kind.shows_system(base_config())
}

pub fn set_system_in_list(kind: ListKind, on: bool) -> Result<(), String> {
    let key = match kind {
        ListKind::Recent => "system_in_recent",
        ListKind::Favorites => "system_in_favorites",
        ListKind::Queue => "system_in_queue",
    };
    save_flag(None, key, on)
}

pub fn system_when_opened() -> bool {
    config();
    base_config().system_when_opened
}

pub fn set_system_when_opened(on: bool) -> Result<(), String> {
    save_flag(None, "system_when_opened", on)
}

/// Whether a hidden file may still load because the user opened it: only when
/// that is switched on and no header contributes to hiding it.
pub fn opens_directly(path: &Path) -> bool {
    config().system_when_opened && only_system_reasons(&path_reasons(path))
}

/// Empty reasons mean "not established" (for example a damaged config), so they
/// never allow anything.
pub(super) fn only_system_reasons(reasons: &[Reason]) -> bool {
    !reasons.is_empty()
        && reasons
            .iter()
            .all(|reason| !matches!(reason, Reason::List { .. }))
}

/// The entries of `paths` that a list may show. Cached briefly because the UI
/// asks every frame.
pub fn paths_in(paths: &[PathBuf], kind: ListKind) -> Vec<PathBuf> {
    paths
        .iter()
        .filter(|p| is_in_list(p, kind))
        .cloned()
        .collect()
}

pub(super) type SavedListVisibility = HashMap<(PathBuf, ListKind), (Instant, u64, u64, bool)>;

pub(super) fn list_visibility_cache() -> &'static Mutex<SavedListVisibility> {
    static SAVED: OnceLock<Mutex<SavedListVisibility>> = OnceLock::new();
    SAVED.get_or_init(Default::default)
}

pub fn is_in_list(path: &Path, kind: ListKind) -> bool {
    let base = config();
    if should_block_loading() {
        return false;
    }
    // Each list has a no-op fast path of its own because a header can be enabled
    // for the main viewer while disabled for Recent, Favorites, or Queue.
    if !base.has_active_filters_for_list(kind) {
        return true;
    }
    let current = revision();
    // Metadata-tag results arrive asynchronously. Include their generation so
    // a list item first seen as visible is rechecked as soon as its tags land,
    // rather than waiting for the ordinary five-second path-cache expiry.
    let tag_generation = needs_tag_index()
        .then(tag_index::generation)
        .unwrap_or_default();
    let mut saved = list_visibility_cache()
        .lock()
        .unwrap_or_else(|p| p.into_inner());
    let key = (path.to_path_buf(), kind);
    if let Some((at, at_revision, at_tag_generation, shown)) = saved.get(&key)
        && *at_revision == current
        && *at_tag_generation == tag_generation
        && at.elapsed() < Duration::from_secs(5)
    {
        return *shown;
    }
    static RULES: Mutex<Vec<(ListKind, u64, Arc<Config>)>> = Mutex::new(Vec::new());
    let mut cached = RULES.lock().unwrap_or_else(|p| p.into_inner());
    cached.retain(|(_, at, _)| *at == current);
    let rules = match cached.iter().find(|(saved_kind, ..)| *saved_kind == kind) {
        Some((_, _, rules)) => rules.clone(),
        None => {
            let rules = Arc::new(list_config(base.clone(), kind));
            cached.push((kind, current, rules.clone()));
            rules
        }
    };
    let shown = collect_reasons(&rules, path).is_empty();
    saved.insert(key, (Instant::now(), current, tag_generation, shown));
    shown
}

pub fn visible_paths(paths: &[PathBuf]) -> Vec<PathBuf> {
    paths
        .iter()
        .filter(|p| is_path_visible(p))
        .cloned()
        .collect()
}
