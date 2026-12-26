//! Folder listings made off the UI thread after visibility changes.

use crate::imaging::sort::SortMethod;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Mutex, MutexGuard};

pub(super) struct Listing {
    pub tab_id: u64,
    pub directory: PathBuf,
    pub recursive: bool,
    pub paths: Vec<PathBuf>,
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

pub(super) fn start(tab_id: u64, directory: PathBuf, recursive: bool, sort: SortMethod) {
    let request = {
        let mut guard = state();
        let state = guard.get_or_insert_default();
        state.next += 1;
        state.latest.insert(tab_id, state.next);
        state.next
    };
    std::thread::spawn(move || {
        let paths = if recursive {
            let mut paths = crate::app::queues::collect_folder_images(&directory);
            crate::imaging::sort::sort_images(&mut paths, sort);
            paths
        } else {
            crate::imaging::loader::load_directory_images(&directory, sort)
        };
        let mut guard = state();
        let state = guard.get_or_insert_default();
        if state.latest.get(&tab_id) == Some(&request) {
            state.latest.remove(&tab_id);
            state.done.push(Listing { tab_id, directory, recursive, paths });
        }
    });
}

pub(super) fn finished() -> Vec<Listing> {
    state().as_mut().map(|state| std::mem::take(&mut state.done)).unwrap_or_default()
}

pub(super) fn busy() -> bool {
    state()
        .as_ref()
        .is_some_and(|state| !state.latest.is_empty() || !state.done.is_empty())
}
