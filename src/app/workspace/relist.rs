//! Folder and collection listings made off the UI thread after visibility changes.

use crate::imaging::entry::ImageEntry;
use crate::imaging::sort::SortMethod;
use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::PathBuf;
use std::sync::{Mutex, MutexGuard};

pub(super) enum Listing {
    Folder {
        tab_id: u64,
        directory: PathBuf,
        recursive: bool,
        paths: Vec<PathBuf>,
    },
    Sources {
        tab_id: u64,
        directories: Vec<PathBuf>,
        recursive: bool,
        entries: Vec<ImageEntry>,
    },
}

#[derive(Default)]
struct State {
    /// The newest request for each tab; older results are dropped.
    latest: HashMap<u64, u64>,
    done: Vec<Listing>,
    next: u64,
}

static STATE: Mutex<Option<State>> = Mutex::new(None);

fn state() -> MutexGuard<'static, Option<State>> {
    STATE.lock().unwrap_or_else(|p| p.into_inner())
}

fn next_request(tab_id: u64) -> u64 {
    let mut guard = state();
    let state = guard.get_or_insert_default();
    state.next = state.next.wrapping_add(1).max(1);
    state.latest.insert(tab_id, state.next);
    state.next
}

fn publish_if_latest(tab_id: u64, request: u64, listing: Listing) {
    let mut guard = state();
    let state = guard.get_or_insert_default();
    if state.latest.get(&tab_id) == Some(&request) {
        state.latest.remove(&tab_id);
        state.done.push(listing);
    }
}

pub(super) fn start(tab_id: u64, directory: PathBuf, recursive: bool, sort: SortMethod) {
    let request = next_request(tab_id);
    std::thread::spawn(move || {
        let paths = if recursive {
            let mut paths = crate::app::queues::collect_folder_images(&directory);
            crate::imaging::sort::sort_images(&mut paths, sort);
            paths
        } else {
            crate::imaging::loader::load_directory_images(&directory, sort)
        };
        publish_if_latest(
            tab_id,
            request,
            Listing::Folder {
                tab_id,
                directory,
                recursive,
                paths,
            },
        );
    });
}

/// Rebuild a local Masonry collection from its distinct source directories.
/// Unlike Queue/Favorites expansion, this uses the main Masonry visibility rules.
pub(super) fn start_sources(
    tab_id: u64,
    mut directories: Vec<PathBuf>,
    recursive: bool,
    sort: SortMethod,
) {
    directories.sort();
    directories.dedup();
    if directories.is_empty() {
        return;
    }
    let request = next_request(tab_id);
    std::thread::spawn(move || {
        let entries = scan_masonry_sources(&directories, recursive, sort);
        publish_if_latest(
            tab_id,
            request,
            Listing::Sources {
                tab_id,
                directories,
                recursive,
                entries,
            },
        );
    });
}

fn scan_masonry_sources(
    roots: &[PathBuf],
    recursive: bool,
    sort: SortMethod,
) -> Vec<ImageEntry> {
    let mut entries = Vec::new();
    let mut seen_entries = HashSet::new();
    let mut seen_directories = HashSet::new();
    let mut pending = roots.to_vec();

    while let Some(directory) = pending.pop() {
        if !directory.is_dir() {
            continue;
        }
        // Canonical identities keep recursive directory symlinks from causing
        // an infinite traversal while retaining the user's original path in entries.
        let identity = fs::canonicalize(&directory).unwrap_or_else(|_| directory.clone());
        if !seen_directories.insert(identity) {
            continue;
        }

        for path in crate::imaging::loader::load_directory_images(&directory, sort) {
            let entry = ImageEntry::File(path);
            if seen_entries.insert(entry.get_id()) {
                entries.push(entry);
            }
        }

        // Only recurse into child directories when the original collection
        // was opened recursively. Supported physical image files are supplied
        // by the same loader used to create the Viewer collection. Archives are
        // not part of that folder listing, so do not expand them here: an
        // archive opened as its own collection has no filesystem source roots.
        if !recursive {
            continue;
        }
        let Ok(children) = fs::read_dir(&directory) else {
            continue;
        };
        for child in children.flatten() {
            let path = child.path();
            let Ok(metadata) = child.metadata() else {
                continue;
            };
            if metadata.is_dir() && crate::imaging::visibility::is_path_visible(&path) {
                pending.push(path);
            }
        }
    }

    crate::imaging::sort::sort_images(&mut entries, sort);
    entries
}

pub(super) fn finished() -> Vec<Listing> {
    state()
        .as_mut()
        .map(|state| std::mem::take(&mut state.done))
        .unwrap_or_default()
}

pub(super) fn busy() -> bool {
    state()
        .as_ref()
        .is_some_and(|state| !state.latest.is_empty() || !state.done.is_empty())
}

