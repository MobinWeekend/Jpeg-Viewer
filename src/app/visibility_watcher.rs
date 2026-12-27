//! Background monitoring for filesystem roots currently represented in open views.
//!
//! Directory and marker metadata is inspected off the UI thread. The watcher
//! does not traverse image files, decode content, or modify filesystem state.

use super::types::ViewerApp;
use eframe::egui;
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant, SystemTime};

const ROOTS_REFRESH_INTERVAL: Duration = Duration::from_secs(2);
const WATCH_RETRY_DELAY: Duration = Duration::from_secs(10);
const STOP_CHECK_INTERVAL: Duration = Duration::from_millis(100);

#[derive(Clone, Debug, PartialEq, Eq)]
struct WatchRoot {
    path: PathBuf,
    recursive: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct MetadataStamp {
    modified: Option<SystemTime>,
    len: u64,
    is_dir: bool,
    read_only: bool,
    #[cfg(windows)]
    attributes: u32,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct DirectorySignature {
    directory: MetadataStamp,
    hidden_marker: Option<MetadataStamp>,
    nomedia_marker: Option<MetadataStamp>,
}

#[derive(Clone)]
struct WatchedDirectory {
    signature: Option<DirectorySignature>,
    recursive: bool,
}

type Snapshot = HashMap<PathBuf, WatchedDirectory>;

#[derive(Default)]
pub(crate) struct VisibilityAutoReload {
    roots: Vec<WatchRoot>,
    generation: Arc<AtomicU64>,
    receiver: Option<Receiver<(u64, Vec<PathBuf>)>>,
    worker: Option<JoinHandle<()>>,
    last_roots_refresh: Option<Instant>,
    last_start_attempt: Option<Instant>,
    watch_interval_secs: u64,
}

impl VisibilityAutoReload {
    /// Avoid rebuilding root candidates from every open collection on every UI frame.
    pub(crate) fn should_refresh_roots(&self) -> bool {
        self.last_roots_refresh
            .as_ref()
            .is_none_or(|last| last.elapsed() >= ROOTS_REFRESH_INTERVAL)
    }

    /// Replace the monitored roots only when the set represented by open views changes.
    pub(crate) fn configure(
        &mut self,
        roots: Vec<(PathBuf, bool)>,
        watch_interval_secs: u64,
        ctx: &egui::Context,
    ) {
        let roots = normalize_roots(roots);
        let watch_interval_secs = watch_interval_secs.clamp(3, 120);
        self.last_roots_refresh = Some(Instant::now());
        if self.roots == roots && self.watch_interval_secs == watch_interval_secs {
            if roots.is_empty()
                || self
                    .worker
                    .as_ref()
                    .is_some_and(|worker| !worker.is_finished())
                || self
                    .last_start_attempt
                    .as_ref()
                    .is_some_and(|last| last.elapsed() < WATCH_RETRY_DELAY)
            {
                return;
            }
        }

        let generation = self.generation.fetch_add(1, Ordering::AcqRel) + 1;
        self.worker.take(); // The previous worker observes the generation change and exits.
        self.roots = roots.clone();
        self.watch_interval_secs = watch_interval_secs;
        if roots.is_empty() {
            self.receiver = None;
            self.last_start_attempt = None;
            return;
        }
        self.last_start_attempt = Some(Instant::now());

        let (sender, receiver) = mpsc::channel();
        self.receiver = Some(receiver);
        let shared_generation = Arc::clone(&self.generation);
        let repaint = ctx.clone();
        match thread::Builder::new()
            .name("jpeg-viewer-visibility-watch".to_owned())
            .spawn(move || {
                let mut snapshot = build_snapshot(&roots, &shared_generation, generation);
                let interval = Duration::from_secs(watch_interval_secs);
                while shared_generation.load(Ordering::Acquire) == generation {
                    if !wait_for_poll(&shared_generation, generation, interval) {
                        break;
                    }
                    let changed =
                        update_snapshot(&roots, &mut snapshot, &shared_generation, generation);
                    if !changed.is_empty() {
                        let _ = sender.send((generation, changed));
                        repaint.request_repaint();
                    }
                }
            }) {
            Ok(worker) => self.worker = Some(worker),
            Err(error) => eprintln!("Could not start visibility filesystem watcher: {error}"),
        }
    }

    /// Stop the worker immediately when watching is disabled or no visibility
    /// rule can currently hide anything.
    pub(crate) fn stop(&mut self) {
        if self.roots.is_empty() && self.worker.is_none() {
            return;
        }
        self.generation.fetch_add(1, Ordering::AcqRel);
        self.roots.clear();
        self.receiver = None;
        self.worker.take();
        // If watching is enabled again, rebuild roots immediately rather than
        // waiting for the normal periodic root-refresh interval.
        self.last_roots_refresh = None;
        self.last_start_attempt = None;
    }

    pub(crate) fn drain_events(&mut self) -> Vec<PathBuf> {
        let current = self.generation.load(Ordering::Acquire);
        let Some(receiver) = &self.receiver else {
            return Vec::new();
        };
        let mut changed = receiver
            .try_iter()
            .filter(|(generation, _)| *generation == current)
            .flat_map(|(_, paths)| paths)
            .collect::<Vec<_>>();
        changed.sort();
        changed.dedup();
        changed
    }
}

impl Drop for VisibilityAutoReload {
    fn drop(&mut self) {
        self.generation.fetch_add(1, Ordering::AcqRel);
        // Filesystem metadata calls can block on network drives. Do not join the
        // worker on the UI thread; it owns no app state and exits after the call.
        self.worker.take();
    }
}

impl ViewerApp {
    /// Refresh every open surface when a watched directory/marker or the saved
    /// visibility configuration changes outside the application.
    pub(crate) fn poll_visibility_auto_reload(&mut self, ctx: &egui::Context) {
        // Directory metadata polling is explicitly opt-in. Ordinary indexing and
        // session restoration always apply the current rules when they enumerate
        // sources, without a background watcher touching local or network drives.
        if crate::imaging::visibility::problem().is_none()
            && crate::imaging::visibility::folder_watching_enabled()
            && crate::imaging::visibility::has_active_visibility_filters()
        {
            if self.visibility_auto_reload.should_refresh_roots() {
                let roots = collect_watch_roots(self);
                self.visibility_auto_reload.configure(
                    roots,
                    crate::imaging::visibility::folder_watch_interval_secs(),
                    ctx,
                );
            }
        } else {
            self.visibility_auto_reload.stop();
        }
        let changed_directories = self.visibility_auto_reload.drain_events();
        let revision = crate::imaging::visibility::revision();
        let config_changed = self
            .last_visibility_revision
            .is_some_and(|previous| previous != revision);
        if self.last_visibility_revision.is_none() {
            self.last_visibility_revision = Some(revision);
        }
        if changed_directories.is_empty() && !config_changed {
            return;
        }

        let targets = if config_changed {
            self.visibility_auto_reload
                .roots
                .iter()
                .map(|root| root.path.clone())
                .collect::<Vec<_>>()
        } else {
            changed_directories
        };
        crate::imaging::visibility::invalidate_path_cache();
        self.drop_hidden_entries(&targets);
        self.apply_visibility_change();
        self.reindex_viewer(ctx);
        ctx.request_repaint();
    }
}

fn collect_watch_roots(app: &ViewerApp) -> Vec<(PathBuf, bool)> {
    let mut roots = Vec::new();
    let mut add = |path: &Path, recursive: bool| {
        if !path.as_os_str().is_empty() {
            roots.push((path.to_path_buf(), recursive));
        }
    };

    for tab in &app.workspace.tabs {
        if tab.folder_masonry {
            if let Some(directory) = &tab.directory {
                add(directory, tab.recursive);
            }
        }
        for directory in &tab.masonry_source_directories {
            add(directory, tab.masonry_source_recursive);
        }
        if let Some(directory) = &tab.directory {
            add(directory, false);
        }
        // A known directory/source root already covers every entry in that
        // collection. Avoid walking thousands of entries on the UI thread just
        // to reconstruct duplicate parent roots. Exact lists without a source
        // directory (notably Compare and selected-file collections) still need
        // their distinct parent directories monitored.
        if tab.directory.is_none() && tab.masonry_source_directories.is_empty() {
            for entry in &tab.entries {
                if let Some(parent) = entry.visibility_path().parent() {
                    add(parent, false);
                }
            }
        }
    }

    if let Some(directory) = &app.current_directory {
        add(directory, false);
    }
    if let Some(root) = &app.queue_root {
        add(root, false);
    }
    for path in app
        .workspace
        .welcome_recent
        .iter()
        .chain(&app.workspace.welcome_pinned)
        .chain(&app.queue_paths)
        .chain(&app.favorite_paths)
    {
        if let Some(parent) = path.parent() {
            add(parent, false);
        }
        // Queue/Favorites may contain a directory as a top-level row.
        add(path, false);
    }
    roots
}

fn normalize_roots(roots: Vec<(PathBuf, bool)>) -> Vec<WatchRoot> {
    let mut merged = HashMap::<PathBuf, bool>::new();
    for (path, recursive) in roots {
        merged
            .entry(path)
            .and_modify(|saved| *saved |= recursive)
            .or_insert(recursive);
    }
    let mut roots = merged
        .into_iter()
        .map(|(path, recursive)| WatchRoot { path, recursive })
        .collect::<Vec<_>>();
    roots.sort_by(|left, right| {
        left.path
            .components()
            .count()
            .cmp(&right.path.components().count())
            .then_with(|| left.path.cmp(&right.path))
    });
    let mut normalized: Vec<WatchRoot> = Vec::new();
    for root in roots {
        if normalized.iter().any(|parent| {
            parent.recursive && root.path != parent.path && root.path.starts_with(&parent.path)
        }) {
            continue;
        }
        normalized.push(root);
    }
    normalized
}

fn wait_for_poll(generation: &AtomicU64, expected: u64, interval: Duration) -> bool {
    let steps = interval
        .as_millis()
        .div_ceil(STOP_CHECK_INTERVAL.as_millis());
    for _ in 0..steps.max(1) {
        if generation.load(Ordering::Acquire) != expected {
            return false;
        }
        thread::sleep(STOP_CHECK_INTERVAL);
    }
    generation.load(Ordering::Acquire) == expected
}

fn metadata_stamp(path: &Path) -> Option<MetadataStamp> {
    let metadata = fs::metadata(path).ok()?;
    Some(MetadataStamp {
        modified: metadata.modified().ok(),
        len: metadata.len(),
        is_dir: metadata.is_dir(),
        read_only: metadata.permissions().readonly(),
        #[cfg(windows)]
        attributes: {
            use std::os::windows::fs::MetadataExt;
            metadata.file_attributes()
        },
    })
}

fn directory_signature(path: &Path) -> Option<DirectorySignature> {
    let directory = metadata_stamp(path)?;
    if !directory.is_dir {
        return None;
    }
    Some(DirectorySignature {
        directory,
        hidden_marker: metadata_stamp(&path.join(".hidden")),
        nomedia_marker: metadata_stamp(&path.join(".nomedia")),
    })
}

fn build_snapshot(roots: &[WatchRoot], generation: &AtomicU64, expected: u64) -> Snapshot {
    let mut snapshot = Snapshot::new();
    for root in roots {
        if generation.load(Ordering::Acquire) != expected {
            break;
        }
        refresh_subtree(
            &root.path,
            root.recursive,
            &mut snapshot,
            generation,
            expected,
        );
    }
    snapshot
}

fn refresh_subtree(
    root: &Path,
    recursive: bool,
    snapshot: &mut Snapshot,
    generation: &AtomicU64,
    expected: u64,
) {
    snapshot.retain(|path, _| !path.starts_with(root));
    let mut pending = vec![root.to_path_buf()];
    while let Some(directory) = pending.pop() {
        if generation.load(Ordering::Acquire) != expected {
            return;
        }
        let signature = directory_signature(&directory);
        snapshot.insert(
            directory.clone(),
            WatchedDirectory {
                signature: signature.clone(),
                recursive,
            },
        );
        if !recursive || signature.is_none() {
            continue;
        }
        let Ok(entries) = fs::read_dir(&directory) else {
            continue;
        };
        for entry in entries.flatten() {
            if entry.file_type().is_ok_and(|kind| kind.is_dir()) {
                pending.push(entry.path());
            }
        }
    }
}

fn update_snapshot(
    roots: &[WatchRoot],
    snapshot: &mut Snapshot,
    generation: &AtomicU64,
    expected: u64,
) -> Vec<PathBuf> {
    let paths = snapshot.keys().cloned().collect::<Vec<_>>();
    let mut changed = Vec::new();
    let mut refresh = Vec::<(PathBuf, bool)>::new();
    for path in paths {
        if generation.load(Ordering::Acquire) != expected {
            return Vec::new();
        }
        let Some(previous) = snapshot.get(&path).cloned() else {
            continue;
        };
        let latest = directory_signature(&path);
        if previous.signature == latest {
            continue;
        }
        changed.push(path.clone());
        let old_directory = previous.signature.as_ref().map(|value| &value.directory);
        let new_directory = latest.as_ref().map(|value| &value.directory);
        if old_directory != new_directory && previous.recursive {
            refresh.push((path.clone(), true));
        }
        if let Some(current) = snapshot.get_mut(&path) {
            current.signature = latest;
        }
    }

    // Detect roots that were initially unavailable but have since appeared.
    for root in roots {
        if generation.load(Ordering::Acquire) != expected {
            return Vec::new();
        }
        if !snapshot.contains_key(&root.path) {
            changed.push(root.path.clone());
            refresh.push((root.path.clone(), root.recursive));
        }
    }

    refresh.sort_by(|left, right| {
        left.0
            .components()
            .count()
            .cmp(&right.0.components().count())
    });
    refresh.dedup_by(|left, right| left.0 == right.0);
    for (path, recursive) in refresh {
        if generation.load(Ordering::Acquire) != expected {
            return Vec::new();
        }
        refresh_subtree(&path, recursive, snapshot, generation, expected);
    }
    changed.sort();
    changed.dedup();
    changed
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::UNIX_EPOCH;

    fn temp_directory(label: &str) -> PathBuf {
        let path = std::env::temp_dir().join(format!(
            "jpeg-viewer-visibility-watch-{label}-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap_or_default()
                .as_nanos()
        ));
        fs::create_dir_all(&path).unwrap();
        path
    }

    /// A directory only looks changed once its modified time moves on. That time
    /// is coarse (about 16 ms on Windows), so let the clock advance before
    /// changing a directory that was just read.
    fn wait_for_new_timestamp() {
        thread::sleep(Duration::from_millis(100));
    }

    #[test]
    fn normalization_merges_duplicate_roots_and_drops_nested_roots() {
        let root = PathBuf::from("visibility-watch-root");
        let nested = root.join("nested");
        let normalized = normalize_roots(vec![
            (root.clone(), false),
            (root.clone(), true),
            (nested, false),
        ]);
        assert_eq!(
            normalized,
            vec![WatchRoot {
                path: root,
                recursive: true
            }]
        );
    }

    #[test]
    fn marker_creation_and_removal_are_detected() {
        let root = temp_directory("marker");
        let generation = AtomicU64::new(1);
        let roots = vec![WatchRoot {
            path: root.clone(),
            recursive: false,
        }];
        let mut snapshot = build_snapshot(&roots, &generation, 1);
        fs::write(root.join(".hidden"), "image.jpg\n").unwrap();
        assert_eq!(
            update_snapshot(&roots, &mut snapshot, &generation, 1),
            vec![root.clone()]
        );
        fs::remove_file(root.join(".hidden")).unwrap();
        assert_eq!(
            update_snapshot(&roots, &mut snapshot, &generation, 1),
            vec![root.clone()]
        );
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn directory_entry_creation_and_removal_are_detected() {
        let root = temp_directory("directory-entry");
        let generation = AtomicU64::new(1);
        let roots = vec![WatchRoot {
            path: root.clone(),
            recursive: false,
        }];
        let mut snapshot = build_snapshot(&roots, &generation, 1);
        let image = root.join("new-image.jpg");
        wait_for_new_timestamp();
        fs::write(&image, b"image placeholder").unwrap();
        assert_eq!(
            update_snapshot(&roots, &mut snapshot, &generation, 1),
            vec![root.clone()]
        );
        wait_for_new_timestamp();
        fs::remove_file(image).unwrap();
        assert_eq!(
            update_snapshot(&roots, &mut snapshot, &generation, 1),
            vec![root.clone()]
        );
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn recursive_snapshot_detects_nested_nomedia_changes() {
        let root = temp_directory("recursive-marker");
        let nested = root.join("nested");
        fs::create_dir_all(&nested).unwrap();
        let generation = AtomicU64::new(1);
        let roots = vec![WatchRoot {
            path: root.clone(),
            recursive: true,
        }];
        let mut snapshot = build_snapshot(&roots, &generation, 1);
        fs::write(nested.join(".nomedia"), "").unwrap();
        assert_eq!(
            update_snapshot(&roots, &mut snapshot, &generation, 1),
            vec![nested]
        );
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn recursive_snapshot_discovers_new_subdirectories() {
        let root = temp_directory("new-subdirectory");
        let generation = AtomicU64::new(1);
        let roots = vec![WatchRoot {
            path: root.clone(),
            recursive: true,
        }];
        let mut snapshot = build_snapshot(&roots, &generation, 1);
        let nested = root.join("new");
        wait_for_new_timestamp();
        fs::create_dir(&nested).unwrap();
        fs::write(nested.join(".hidden"), "new.jpg\n").unwrap();
        assert_eq!(
            update_snapshot(&roots, &mut snapshot, &generation, 1),
            vec![root.clone()]
        );
        assert!(snapshot.contains_key(&nested));
        fs::remove_dir_all(root).unwrap();
    }
}
