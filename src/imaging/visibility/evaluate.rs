//! Deciding which rules hide a given path.
use super::*;
use crate::app::workspace::tag_index;
use std::collections::HashSet;
use std::fs;
use std::path::Path;

impl Config {
    /// An always-shown folder or file overrides every list rule, for itself and
    /// its contents, except a file or folder rule set deeper inside it. Parent
    /// folders stay reachable without revealing their other contents.
    pub(super) fn apply_always_show(&self, path: &Path, is_dir: bool, reasons: &mut Vec<Reason>) {
        if is_dir
            && self
                .always_show
                .iter()
                .any(|p| p != path && p.starts_with(path))
        {
            reasons.clear();
            return;
        }
        let shown = self
            .always_show
            .iter()
            .filter(|p| path.starts_with(p))
            .max_by_key(|p| p.components().count());
        if let Some(shown) = shown {
            reasons.retain(|reason| {
                matches!(
                    reason,
                    Reason::List { rule: Rule::File(rule) | Rule::Folder(rule), .. }
                        if rule != shown && rule.starts_with(shown)
                )
            });
        }
    }

    /// Exclusion-list matches for one path component, including indexed metadata.
    pub(super) fn list_reasons(&self, path: &Path, is_dir: bool, out: &mut Vec<Reason>) {
        let needs_tags = self.exclusions_enabled
            && self
                .headers
                .iter()
                .any(|header| header.enabled && !header.metadata_tags.rules.is_empty());
        let tags = if !is_dir && needs_tags {
            tag_index::lookup(path)
        } else {
            None
        };
        self.list_reasons_with_tags(
            path,
            is_dir,
            tags.as_deref().map(|tags| tags.as_slice()),
            out,
        );
    }

    /// Older configurations could contain an exact file rule for an archive.
    /// Keep honoring those rules while new Hide actions save archive paths as
    /// folder/container rules. Both kinds still target only the archive file.
    pub(super) fn archive_file_reasons(&self, path: &Path, out: &mut Vec<Reason>) {
        if !self.exclusions_enabled {
            return;
        }
        for header in self.headers.iter().filter(|header| header.enabled) {
            if header.files.iter().any(|rule| rule == path) {
                out.push(Reason::List {
                    header_id: header.id.clone(),
                    header: header.name.clone(),
                    rule: Rule::File(path.to_path_buf()),
                });
            }
        }
    }

    pub(super) fn list_reasons_with_tags(
        &self,
        path: &Path,
        is_dir: bool,
        tags: Option<&[(String, String)]>,
        out: &mut Vec<Reason>,
    ) {
        if !self.exclusions_enabled {
            return;
        }
        for header in self.headers.iter().filter(|h| h.enabled) {
            let mut push = |rule| {
                out.push(Reason::List {
                    header_id: header.id.clone(),
                    header: header.name.clone(),
                    rule,
                });
            };
            let rules = if is_dir {
                &header.folders
            } else {
                &header.files
            };
            if rules
                .iter()
                .any(|rule| rule == path && !(is_dir && header.is_shallow(rule)))
            {
                let found = path.to_path_buf();
                push(if is_dir {
                    Rule::Folder(found)
                } else {
                    Rule::File(found)
                });
            }
            for keyword in header.keywords.iter().filter(|k| k.matches(path, is_dir)) {
                push(Rule::Keyword {
                    text: keyword.text.clone(),
                    exact: keyword.exact,
                    applies_to: keyword.applies_to.clone(),
                });
            }
            if !is_dir {
                for rule in header
                    .metadata_tags
                    .matching_rules(tags.unwrap_or_default())
                {
                    push(Rule::MetadataTag {
                        field: rule.field.clone(),
                        value: rule.value.clone(),
                        exact: rule.exact,
                    });
                }
            }
        }
    }

    #[allow(unused_variables)]
    pub(super) fn os_hidden(&self, path: &Path) -> bool {
        if self.dot_hidden
            && path
                .file_name()
                .is_some_and(|n| n.to_string_lossy().starts_with('.'))
        {
            return true;
        }
        #[cfg(windows)]
        {
            use std::os::windows::fs::MetadataExt;
            let mask =
                if self.os_hidden { 0x2 } else { 0 } | if self.windows_system { 0x4 } else { 0 };
            if mask != 0 && fs::metadata(path).is_ok_and(|m| m.file_attributes() & mask != 0) {
                return true;
            }
        }
        #[cfg(target_os = "macos")]
        {
            use std::os::macos::fs::MetadataExt;
            if self.os_hidden && fs::metadata(path).is_ok_and(|m| m.st_flags() & 0x8000 != 0) {
                return true;
            }
        }
        false
    }
}

/// Per-directory state, so markers and ancestors are checked once per scan.
pub struct DirFilter<'a> {
    pub(super) config: &'a Config,
    pub(super) active: bool,
    pub(super) exclusions_active: bool,
    pub(super) listed: HashSet<String>,
    pub(super) nomedia: bool,
    pub(super) ancestor_reasons: Vec<Reason>,
}

impl<'a> DirFilter<'a> {
    pub fn new(config: &'a Config, dir: &Path) -> Self {
        let active = config.has_active_filters();
        let exclusions_active = config.has_active_exclusion_filters();
        let listed = (active && config.hidden_files)
            .then(|| fs::read_to_string(dir.join(".hidden")).ok())
            .flatten()
            .map(|text| {
                text.lines()
                    .filter(|l| !l.is_empty())
                    .map(str::to_owned)
                    .collect()
            })
            .unwrap_or_default();
        let nomedia =
            active && config.nomedia && dir.ancestors().any(|a| a.join(".nomedia").is_file());
        let mut ancestor_reasons = Vec::new();
        if exclusions_active {
            for ancestor in dir.ancestors() {
                config.list_reasons(ancestor, true, &mut ancestor_reasons);
            }
        }
        Self {
            config,
            active,
            exclusions_active,
            listed,
            nomedia,
            ancestor_reasons,
        }
    }

    /// Every reason this child is hidden, in layer order. Empty means visible.
    pub fn reasons(&self, path: &Path, is_dir: bool) -> Vec<Reason> {
        if !self.active || should_block_loading() {
            return Vec::new();
        }
        let mut out = Vec::new();
        if self.config.os_hidden(path) {
            out.push(Reason::OsHidden);
        }
        if path
            .file_name()
            .is_some_and(|n| self.listed.contains(&*n.to_string_lossy()))
        {
            out.push(Reason::HiddenFile);
        }
        if (!is_dir && self.nomedia)
            || (is_dir
                && self.config.nomedia
                && self.config.hide_nomedia_folders
                && path.join(".nomedia").is_file())
        {
            out.push(Reason::NoMedia);
        }
        if !self.exclusions_active {
            return out;
        }
        // Archives are single folder-like containers for visibility purposes.
        // Their physical file path is evaluated once; no member name or virtual
        // archive path is passed through the visibility engine.
        let archive = crate::imaging::helpers::is_supported_archive(path);
        let list_is_dir = is_dir || archive;

        // "Always show" overrides only the JPEG Viewer exclusion list.
        let mut listed = self.ancestor_reasons.clone();
        self.config.list_reasons(path, list_is_dir, &mut listed);
        if archive {
            self.config.archive_file_reasons(path, &mut listed);
        }
        if !is_dir && let Some(parent) = path.parent() {
            for header in self
                .config
                .headers
                .iter()
                .filter(|h| h.enabled && h.is_shallow(parent))
            {
                listed.push(Reason::List {
                    header_id: header.id.clone(),
                    header: header.name.clone(),
                    rule: Rule::Folder(parent.to_path_buf()),
                });
            }
        }
        self.config
            .apply_always_show(path, list_is_dir, &mut listed);
        out.extend(listed);
        out
    }

    pub fn is_visible(&self, path: &Path, is_dir: bool) -> bool {
        !should_block_loading() && (!self.active || self.reasons(path, is_dir).is_empty())
    }
}

/// Every reason a path is hidden, counting its parent folders, without repeats
/// and in layer order.
pub(super) fn collect_reasons(config: &Config, path: &Path) -> Vec<Reason> {
    if !config.has_active_filters() || should_block_loading() {
        return Vec::new();
    }
    let is_dir = path.is_dir();
    let mut out: Vec<Reason> = Vec::new();
    for child in path.ancestors() {
        let Some(parent) = child.parent() else {
            continue;
        };
        for reason in DirFilter::new(config, parent).reasons(child, child != path || is_dir) {
            if !out.contains(&reason) {
                out.push(reason);
            }
        }
    }
    out.sort_by_key(Reason::layer);
    out
}

#[cfg(test)]
pub(super) fn check_path(config: &Config, path: &Path) -> bool {
    collect_reasons(config, path).is_empty()
}
