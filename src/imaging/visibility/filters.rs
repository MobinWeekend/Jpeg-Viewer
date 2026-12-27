//! Whether any filtering layer is currently active.

use super::*;

impl Config {
    pub(super) fn needs_tag_index(&self) -> bool {
        self.enabled
            && self.exclusions_enabled
            && self.headers.iter().any(|header| {
                (header.enabled || !header.in_recent || !header.in_favorites || !header.in_queue)
                    && !header.metadata_tags.rules.is_empty()
            })
    }
}

/// Whether active exclusion rules need the background metadata-tag index.
pub fn needs_tag_index() -> bool {
    config().needs_tag_index()
}

impl Header {
    pub(super) fn has_visibility_rules(&self) -> bool {
        !self.files.is_empty()
            || !self.folders.is_empty()
            || !self.keywords.is_empty()
            || !self.metadata_tags.rules.is_empty()
    }
}

impl Config {
    pub(super) fn has_active_exclusion_filters(&self) -> bool {
        self.enabled
            && self.exclusions_enabled
            && self
                .headers
                .iter()
                .any(|header| header.enabled && header.has_visibility_rules())
    }

    pub(super) fn has_active_exclusion_filters_for_list(&self, kind: ListKind) -> bool {
        self.enabled
            && self.exclusions_enabled
            && self
                .headers
                .iter()
                .any(|header| !kind.allows(header) && header.has_visibility_rules())
    }

    pub(super) fn has_active_os_filters(&self) -> bool {
        (cfg!(any(windows, target_os = "macos")) && self.os_hidden)
            || (cfg!(windows) && self.windows_system)
    }

    pub(super) fn has_active_filters(&self) -> bool {
        self.enabled
            && (self.dot_hidden
                || self.has_active_os_filters()
                || self.hidden_files
                || self.nomedia
                || self.has_active_exclusion_filters())
    }

    pub(super) fn has_active_filters_for_list(&self, kind: ListKind) -> bool {
        let system = !kind.shows_system(self)
            && (self.dot_hidden
                || self.has_active_os_filters()
                || self.hidden_files
                || self.nomedia);
        self.enabled && (system || self.has_active_exclusion_filters_for_list(kind))
    }
}

/// Whether any effective visibility layer can currently hide a filesystem path.
/// Masonry uses this to keep its no-filter fast path when all layers are off.
pub fn has_active_filters() -> bool {
    config().has_active_filters()
}

/// Whether any visibility rule can affect a main view or one of the separately
/// filtered Recent, Favorites, or Queue lists.
pub fn has_active_visibility_filters() -> bool {
    let config = config();
    config.has_active_filters()
        || ListKind::ALL
            .iter()
            .any(|&kind| config.has_active_filters_for_list(kind))
}
