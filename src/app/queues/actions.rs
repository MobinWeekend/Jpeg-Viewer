//! Queue operations, navigation, and queue-file dialogs.
use super::super::types::ViewerApp;
use super::entry_path;
use super::storage::{absolute_path, paths_equal, read_queue, remap_paths, write_queue};
use crate::imaging::entry::ImageEntry;
use crate::imaging::helpers::is_supported_image;
use eframe::egui;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

/// Collect supported images recursively from a folder in stable path order.
pub(crate) fn collect_folder_images(root: &Path) -> Vec<PathBuf> {
    collect_folder_images_impl(root, None).unwrap_or_default()
}

/// Find the same first image that `collect_folder_images(root).into_iter().next()`
/// would return, without collecting every image path or building metadata-cache
/// entries for the entire folder. Entries are visited in path order, and the
/// search stops as soon as the first supported image is found.
pub(crate) fn find_first_folder_image(root: &Path) -> Option<PathBuf> {
    #[cfg(debug_assertions)]
    static FIRST_HOME_FOLDER_PREVIEW_SCAN: AtomicBool = AtomicBool::new(false);
    #[cfg(debug_assertions)]
    let preview_scan_timer =
        (!FIRST_HOME_FOLDER_PREVIEW_SCAN.swap(true, Ordering::Relaxed)).then(|| {
            crate::app::ui::debug_window::startup_timer(
                "Find first sorted image in first Home folder preview",
            )
        });

    let mut directories_visited = 0usize;
    let mut entries_examined = 0usize;
    let mut stack = vec![sorted_directory_entries(root)];

    let result = loop {
        let next_entry = match stack.last_mut() {
            Some(entries) => entries.next(),
            None => break None,
        };
        let Some(entry) = next_entry else {
            stack.pop();
            continue;
        };
        entries_examined = entries_examined.saturating_add(1);

        let path = entry.path();
        // Use the same DirEntry metadata semantics as the existing recursive
        // collector so linked entries are treated consistently.
        #[cfg(debug_assertions)]
        crate::io_metrics::metadata_query();
        let Ok(metadata) = entry.metadata() else {
            continue;
        };

        if metadata.is_dir() {
            directories_visited = directories_visited.saturating_add(1);
            let children = sorted_directory_entries(&path);
            if !children.as_slice().is_empty() {
                stack.push(children);
            }
        } else if metadata.is_file() && is_supported_image(&path) {
            let info = crate::imaging::source_info::IndexedFileInfo::from_path_and_metadata(
                path.clone(),
                &metadata,
            );
            crate::imaging::source_info::insert(info);
            break Some(path);
        }
    };

    #[cfg(debug_assertions)]
    if let Some(timer) = preview_scan_timer {
        let first_image = result
            .as_ref()
            .map(|path| path.display().to_string())
            .unwrap_or_else(|| "none".to_owned());
        timer.finish(format!(
            "Visited {directories_visited} directories and examined {entries_examined} entries; first image: {first_image}"
        ));
    }

    result
}

/// Read one directory and sort only its immediate entries. Depth-first traversal
/// in this order matches the global PathBuf ordering used by collect_folder_images,
/// while allowing the preview lookup to stop at the first supported image.
fn sorted_directory_entries(folder: &Path) -> std::vec::IntoIter<fs::DirEntry> {
    let mut entries: Vec<fs::DirEntry> = fs::read_dir(folder)
        .into_iter()
        .flatten()
        .filter_map(Result::ok)
        .collect();
    let filter = crate::imaging::visibility::DirFilter::new(crate::imaging::visibility::config(), folder);
    entries.retain(|e| filter.is_visible(&e.path(), e.path().is_dir()));
    entries.sort_by_key(|entry| entry.path());
    entries.into_iter()
}

/// Cancellable variant used by startup session restoration. `None` means the
/// caller requested cancellation; inaccessible directories remain non-fatal.
pub(crate) fn collect_folder_images_cancellable(
    root: &Path,
    cancellation: &AtomicBool,
) -> Option<Vec<PathBuf>> {
    collect_folder_images_impl(root, Some(cancellation))
}

fn collect_folder_images_impl(
    root: &Path,
    cancellation: Option<&AtomicBool>,
) -> Option<Vec<PathBuf>> {
    let mut stack = vec![root.to_path_buf()];
    let mut found = Vec::new();
    while let Some(folder) = stack.pop() {
        if cancellation.is_some_and(|flag| flag.load(Ordering::Acquire)) {
            return None;
        }
        let Ok(entries) = fs::read_dir(&folder) else {
            continue;
        };
        let filter = crate::imaging::visibility::DirFilter::new(crate::imaging::visibility::config(), &folder);
        for entry in entries {
            if cancellation.is_some_and(|flag| flag.load(Ordering::Acquire)) {
                return None;
            }
            let Ok(entry) = entry else {
                continue;
            };
            let path = entry.path();
            // One directory-entry metadata snapshot supplies both the type
            // decision and the filesystem fields retained for sorting/UI.
            #[cfg(debug_assertions)]
            crate::io_metrics::metadata_query();
            let Ok(metadata) = entry.metadata() else {
                continue;
            };
            if !filter.is_visible(&path, metadata.is_dir()) {
                continue;
            }
            if metadata.is_dir() {
                stack.push(path);
            } else if metadata.is_file() && is_supported_image(&path) {
                let info = crate::imaging::source_info::IndexedFileInfo::from_path_and_metadata(
                    path.clone(),
                    &metadata,
                );
                crate::imaging::source_info::insert(info);
                found.push(path);
            }
        }
    }
    if cancellation.is_some_and(|flag| flag.load(Ordering::Acquire)) {
        return None;
    }
    found.sort();
    if cancellation.is_some_and(|flag| flag.load(Ordering::Acquire)) {
        return None;
    }
    Some(found)
}

impl ViewerApp {
    /// Show a folder's current images in Browse without adding the folder itself as a Browse entry.
    pub(super) fn show_folder_contents(&mut self, folder: &Path, ctx: &egui::Context) {
        let paths = collect_folder_images(folder);
        if paths.is_empty() {
            self.queue_status = Some(format!(
                "No supported images found in {}.",
                folder.display()
            ));
            return;
        }
        if !self.prepare_for_image_change_with_action(
            "Opening this folder will replace the current image collection.",
            {
                let deferred_folder = folder.to_path_buf();
                move |app, ctx| app.show_folder_contents(&deferred_folder, ctx)
            },
        ) {
            return;
        }
        self.sidebar_queue_tab = false;
        self.sidebar_favorites_tab = false;
        self.sidebar_info_tab = false;
        self.queue_drop_rect = None;
        self.queue_mode = false;
        let count = paths.len();
        self.current_directory = Some(folder.to_path_buf());
        self.load_dropped_files(paths);
        self.sync_current_entry_after_collection_change(ctx);
        self.queue_status = Some(format!(
            "Showing {count} image(s) from {}.",
            folder.display()
        ));
        ctx.request_repaint();
    }

    pub(crate) fn open_favorites_in_viewer(&mut self, selected_path: PathBuf, ctx: &egui::Context) {
        if !self.prepare_for_image_change_with_action(
            "Opening favorites will replace the current image collection.",
            {
                let deferred_path = selected_path.clone();
                move |app, ctx| app.open_favorites_in_viewer(deferred_path, ctx)
            },
        ) {
            return;
        }
        let mut entries = Vec::new();
        let mut selected_index = 0usize;
        for favorite in &self.favorite_paths {
            if paths_equal(favorite, &selected_path) {
                selected_index = entries.len();
            } else if !crate::imaging::visibility::is_in_list(favorite, crate::imaging::visibility::ListKind::Favorites) {
                continue;
            }
            if favorite.is_dir() {
                entries.extend(
                    collect_folder_images(favorite)
                        .into_iter()
                        .map(ImageEntry::File),
                );
            } else {
                entries.push(ImageEntry::File(favorite.clone()));
            }
        }
        if entries.is_empty() {
            self.queue_status = Some("Favorites contain no available images.".into());
            return;
        }
        let selected_index = selected_index.min(entries.len().saturating_sub(1));
        self.queue_mode = false;
        self.activate_primary_viewer_tab();
        let directory = if selected_path.is_dir() {
            Some(selected_path.clone())
        } else {
            selected_path.parent().map(Path::to_path_buf)
        };
        self.current_directory = directory.clone();
        self.zoom = 1.0;
        self.pan = egui::Vec2::ZERO;
        self.b_fit_to_window = true;
        self.b_zoom_used = false;
        self.set_image_entries(entries, selected_index);
        if let Some(viewer_tab) = self.workspace.active_tab_mut()
            && viewer_tab.kind == crate::app::workspace::WorkspaceTabKind::Viewer
        {
            viewer_tab.entries = self.image_entries.clone();
            viewer_tab.current_index = self.current_index;
            viewer_tab.directory = directory;
            viewer_tab.zoom = 1.0;
            viewer_tab.pan = egui::Vec2::ZERO;
            viewer_tab.fit_to_window = true;
            viewer_tab.zoom_used = false;
        }
        self.sync_current_entry_after_collection_change(ctx);
        self.queue_status = Some("Opened favorites in the viewer.".into());
    }

    pub fn begin_rename(&mut self, path: &Path) {
        if self.is_home_surface_active() {
            return;
        }
        if !path.is_file() {
            self.queue_status = Some("Only existing filesystem files can be renamed.".into());
            return;
        }
        let stem = path
            .file_stem()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned();
        self.rename_dialog = Some((path.to_path_buf(), stem));
    }

    pub fn begin_rename_current(&mut self) {
        if self.is_home_surface_active() {
            return;
        }
        let path = self
            .image_entries
            .get(self.current_index)
            .and_then(entry_path)
            .cloned();
        if let Some(path) = path {
            self.begin_rename(&path);
        } else {
            self.queue_status =
                Some("The current entry cannot be renamed as a filesystem file.".into());
        }
    }

    fn favorites_file_path(&self) -> PathBuf {
        self.settings_manager
            .path()
            .parent()
            .unwrap_or_else(|| Path::new("."))
            .join("favorites.jvq")
    }

    pub fn ensure_favorites_loaded(&mut self) {
        if self.favorites_loaded {
            return;
        }
        self.favorites_loaded = true;
        let path = self.favorites_file_path();
        if path.is_file() {
            match read_queue(&path) {
                Ok((paths, _)) => self.favorite_paths = paths,
                Err(error) => {
                    self.queue_status = Some(format!("Could not load favorites: {error}"))
                }
            }
        }
    }

    pub(crate) fn save_favorites_for_ui(&mut self) {
        self.save_favorites();
    }

    fn save_favorites(&mut self) {
        let path = self.favorites_file_path();
        if let Some(parent) = path.parent()
            && let Err(error) = fs::create_dir_all(parent)
        {
            self.queue_status = Some(format!("Could not create favorites directory: {error}"));
            return;
        }
        match write_queue(&path, &self.favorite_paths, None) {
            Ok(()) => {
                self.queue_status =
                    Some(format!("Saved {} favorite(s).", self.favorite_paths.len()))
            }
            Err(error) => self.queue_status = Some(format!("Could not save favorites: {error}")),
        }
    }

    pub fn add_current_image_to_favorites(&mut self) {
        let path = self
            .image_entries
            .get(self.current_index)
            .and_then(entry_path)
            .cloned();
        if let Some(path) = path {
            self.toggle_favorite_path(path);
        } else {
            self.queue_status = Some("Only filesystem images can be favorites.".into());
        }
    }

    pub fn add_favorite_path(&mut self, path: PathBuf) {
        let normalized = absolute_path(&path);
        if !self
            .favorite_paths
            .iter()
            .any(|p| paths_equal(p, &normalized))
        {
            self.favorite_paths.push(normalized);
            self.queue_status = Some("Added to favorites.".into());
            self.save_favorites();
        } else {
            self.queue_status = Some("Image is already in favorites.".into());
        }
    }

    pub fn toggle_favorite_path(&mut self, path: PathBuf) {
        let normalized = absolute_path(&path);
        if let Some(index) = self
            .favorite_paths
            .iter()
            .position(|p| paths_equal(p, &normalized))
        {
            self.favorite_paths.remove(index);
            self.queue_status = Some("Removed from favorites.".into());
            self.save_favorites();
        } else {
            self.add_favorite_path(normalized);
        }
    }

    pub fn remove_favorite_path(&mut self, path: &Path) {
        self.favorite_paths.retain(|p| !paths_equal(p, path));
        self.queue_status = Some("Removed from favorites.".into());
        self.save_favorites();
    }
    pub fn add_current_image_to_queue(&mut self) {
        let path = self
            .image_entries
            .get(self.current_index)
            .and_then(entry_path)
            .cloned();
        if let Some(path) = path {
            let added = self.add_queue_path(path);
            self.queue_status = Some(
                if added {
                    "Added current image to queue."
                } else {
                    "Current image is already in the queue."
                }
                .into(),
            );
        } else {
            self.queue_status = Some(
                "Only filesystem image files can be queued; archive entries are not supported yet."
                    .into(),
            );
        }
    }

    pub fn add_current_folder_images(&mut self) {
        let paths: Vec<PathBuf> = self
            .image_entries
            .iter()
            .filter_map(entry_path)
            .cloned()
            .collect();
        let mut count = 0;
        for path in paths {
            count += usize::from(self.add_queue_path(path));
        }
        self.queue_status = Some(format!("Added {count} image(s) from the current view."));
    }

    pub fn add_folder_recursively(&mut self, root: &Path) -> usize {
        collect_folder_images(root)
            .into_iter()
            .map(|path| usize::from(self.add_queue_path(path)))
            .sum()
    }

    pub fn add_queue_path(&mut self, path: PathBuf) -> bool {
        let normalized = absolute_path(&path);
        if self
            .queue_paths
            .iter()
            .any(|existing| paths_equal(existing, &normalized))
        {
            return false;
        }
        self.queue_paths.push(normalized);
        true
    }

    pub fn open_queue_in_viewer(&mut self, ctx: &egui::Context) -> bool {
        self.play_queue(ctx, 0, false)
    }

    pub(super) fn open_queue_in_viewer_at(&mut self, ctx: &egui::Context, index: usize) -> bool {
        self.play_queue(ctx, index, true)
    }

    /// `picked` is true when the person chose the item at `index`, rather than
    /// playing the queue from the start.
    fn play_queue(&mut self, ctx: &egui::Context, index: usize, picked: bool) -> bool {
        if self.queue_paths.is_empty() {
            return false;
        }
        // Build and validate the next collection before touching the current edit
        // session or queue-mode state. Empty folder-only queues must be a no-op.
        let mut entries = Vec::new();
        let mut target_index = 0usize;
        for (queue_index, path) in self.queue_paths.iter().enumerate() {
            // Excluded items stay in the queue but are skipped during playback,
            // except the one that was picked.
            if !(picked && queue_index == index) && !crate::imaging::visibility::is_in_list(path, crate::imaging::visibility::ListKind::Queue) {
                continue;
            }
            let folder_images = if path.is_dir() {
                collect_folder_images(path)
            } else {
                Vec::new()
            };
            if queue_index < index {
                target_index += if path.is_dir() {
                    folder_images.len()
                } else {
                    1
                };
            }
            if path.is_dir() {
                entries.extend(folder_images.into_iter().map(ImageEntry::File));
            } else {
                entries.push(ImageEntry::File(path.clone()));
            }
        }
        if entries.is_empty() {
            self.queue_status = Some(
                "Queue has no readable images. Entries may be empty, unavailable or excluded.".into(),
            );
            return false;
        }
        if !self.prepare_for_image_change_with_action(
            "Opening the queue will replace the current image collection.",
            move |app, ctx| {
                app.play_queue(ctx, index, picked);
            },
        ) {
            return false;
        }
        if !self.queue_mode {
            self.queue_previous_entries = Some(self.image_entries.clone());
            self.queue_previous_index = self.current_index;
        }
        self.queue_mode = true;
        let target_index = target_index.min(entries.len().saturating_sub(1));
        self.set_image_entries(entries, target_index);
        self.sync_current_entry_after_collection_change(ctx);
        self.queue_status = Some(
            "Browsing queue order. Missing files remain in the queue and show an unavailable warning."
                .into(),
        );
        ctx.request_repaint();
        true
    }

    pub fn return_to_previous_view(&mut self, ctx: &egui::Context) -> bool {
        if !self.prepare_for_image_change_with_action(
            "Returning to the previous view will change the current image collection.",
            |app, ctx| {
                app.return_to_previous_view(ctx);
            },
        ) {
            return false;
        }
        let Some(entries) = self.queue_previous_entries.take() else {
            self.queue_status = Some("There is no previous view to restore.".into());
            return false;
        };
        self.queue_mode = false;
        let index = self
            .queue_previous_index
            .min(entries.len().saturating_sub(1));
        self.set_image_entries(entries, index);
        self.sync_current_entry_after_collection_change(ctx);
        self.queue_status = Some("Returned to the previous browsing view.".into());
        ctx.request_repaint();
        true
    }

    pub fn save_queue_dialog(&mut self) {
        let Some(path) = rfd::FileDialog::new()
            .add_filter("JPEG Viewer queue", &["jvq"])
            .set_file_name("image-queue.jvq")
            .save_file()
        else {
            return;
        };
        match write_queue(&path, &self.queue_paths, self.current_directory.as_deref()) {
            Ok(()) => self.queue_status = Some(format!("Saved queue to {}", path.display())),
            Err(error) => self.queue_status = Some(format!("Could not save queue: {error}")),
        }
    }

    /// Open a saved queue file. When dropped onto the queue editor, defer the
    /// import until the user chooses whether to append or replace.
    pub fn open_queue_file(&mut self, path: &Path, ctx: &egui::Context, prompt: bool) {
        match read_queue(path) {
            Ok((paths, root)) => {
                self.record_welcome_recent_path(path.to_path_buf());
                if prompt {
                    self.queue_import_prompt = Some((paths, root));
                    self.queue_status = Some(
                        "Choose whether to add this saved queue or replace the current queue."
                            .into(),
                    );
                } else {
                    self.queue_paths = paths;
                    self.queue_root = root;
                    self.open_queue_in_viewer(ctx);
                    let missing = self
                        .queue_paths
                        .iter()
                        .filter(|path| !path.exists())
                        .count();
                    self.queue_status = Some(format!(
                        "Opened {} queue item(s); {missing} unavailable.",
                        self.queue_paths.len()
                    ));
                }
            }
            Err(error) => self.queue_status = Some(format!("Could not open queue: {error}")),
        }
    }

    pub fn load_queue_dialog(&mut self) {
        let Some(path) = rfd::FileDialog::new()
            .add_filter("JPEG Viewer queue", &["jvq", "txt"])
            .pick_file()
        else {
            return;
        };
        match read_queue(&path) {
            Ok((paths, root)) => {
                self.record_welcome_recent_path(path.clone());
                self.queue_paths = paths;
                self.queue_root = root;
                let missing = self
                    .queue_paths
                    .iter()
                    .filter(|path| !path.exists())
                    .count();
                self.queue_status = Some(format!(
                    "Loaded {} item(s); {missing} unavailable. Missing entries were preserved.",
                    self.queue_paths.len()
                ));
            }
            Err(error) => self.queue_status = Some(format!("Could not load queue: {error}")),
        }
    }

    pub fn export_queue_paths(&mut self) {
        let Some(path) = rfd::FileDialog::new()
            .add_filter("Path list", &["txt"])
            .set_file_name("image-paths.txt")
            .save_file()
        else {
            return;
        };
        let contents = self
            .queue_paths
            .iter()
            .map(|p| p.to_string_lossy().into_owned())
            .collect::<Vec<_>>()
            .join("\n");
        match fs::write(&path, contents) {
            Ok(()) => {
                self.queue_status = Some(format!("Exported {} path(s).", self.queue_paths.len()))
            }
            Err(error) => self.queue_status = Some(format!("Could not export paths: {error}")),
        }
    }

    pub fn remap_missing_queue_root(&mut self) {
        let Some(old_root) = self.queue_root.clone() else {
            self.queue_status =
                Some("Load a saved queue first; it must contain a root path to remap.".into());
            return;
        };
        let Some(new_root) = rfd::FileDialog::new().pick_folder() else {
            return;
        };
        let remapped = remap_paths(&mut self.queue_paths, &old_root, &new_root);
        self.queue_root = Some(new_root);
        let still_missing = self
            .queue_paths
            .iter()
            .filter(|path| !path.exists())
            .count();
        self.queue_status = Some(format!(
            "Remapped {remapped} item(s); {still_missing} remain unavailable."
        ));
    }
}

#[cfg(test)]
mod startup_restore_cancellation_tests {
    use super::{
        collect_folder_images, collect_folder_images_cancellable, find_first_folder_image,
    };
    use std::fs;
    use std::path::{Path, PathBuf};
    use std::sync::atomic::AtomicBool;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn unique_temp_dir(label: &str) -> PathBuf {
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        std::env::temp_dir().join(format!("jpeg-viewer-{label}-{stamp}"))
    }

    #[test]
    fn recursive_folder_scan_stops_before_filesystem_access_when_cancelled() {
        let cancellation = AtomicBool::new(true);
        assert!(collect_folder_images_cancellable(Path::new("."), &cancellation).is_none());
    }

    #[test]
    fn first_folder_preview_matches_global_path_sort_order() {
        let root = unique_temp_dir("home-preview-order");
        let nested = root.join("a-folder");
        let deeper = nested.join("subfolder");
        fs::create_dir_all(&deeper).unwrap();
        fs::write(root.join("later.jpg"), b"").unwrap();
        fs::write(root.join("a-image.jpg"), b"").unwrap();
        fs::write(nested.join("z.jpg"), b"").unwrap();
        fs::write(deeper.join("first-in-depth.jpg"), b"").unwrap();
        fs::write(nested.join("a.jpg"), b"").unwrap();

        let expected = collect_folder_images(&root).into_iter().next();
        let actual = find_first_folder_image(&root);
        assert_eq!(actual, expected);
        assert_eq!(actual, Some(nested.join("a.jpg")));

        let _ = fs::remove_dir_all(root);
    }
}
