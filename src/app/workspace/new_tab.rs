//! Home shortcuts, recently opened paths, pinning, and persisted link data.

use super::helpers::*;
use super::session::*;
use super::*;

fn read_welcome_data(path: &Path) -> (Vec<PathBuf>, Vec<PathBuf>, bool) {
    let Ok(contents) = fs::read_to_string(path) else {
        return (Vec::new(), Vec::new(), false);
    };
    let mut recent: Vec<PathBuf> = Vec::new();
    let mut pinned: Vec<PathBuf> = Vec::new();
    for line in contents.lines() {
        let Some((kind, encoded)) = line.split_once('|') else {
            continue;
        };
        let decoded = decode_field(encoded);
        if decoded.is_empty() {
            continue;
        }
        let item = PathBuf::from(decoded);
        match kind {
            "R" if !recent.iter().any(|path| welcome_paths_equal(path, &item)) => {
                recent.push(item);
            }
            "P" if !pinned.iter().any(|path| welcome_paths_equal(path, &item)) => {
                pinned.push(item);
            }
            _ => {}
        }
    }
    let original_recent_len = recent.len();
    recent.retain(|item| is_welcome_recent_path(item));
    recent.truncate(WELCOME_RECENT_LIMIT);
    pinned.truncate(24);
    let recent_was_cleaned = recent.len() != original_recent_len;
    (recent, pinned, recent_was_cleaned)
}

impl crate::app::types::ViewerApp {
    pub(super) fn welcome_data_path(&self) -> PathBuf {
        self.settings_manager
            .path()
            .with_file_name("welcome_links.txt")
    }

    pub(super) fn ensure_welcome_data_loaded(&mut self) {
        if self.workspace.welcome_data_loaded {
            return;
        }
        // Mutating Home actions still need an immediate, authoritative list.
        // If the first-frame background load is running, abandon its receiver
        // and perform this rare action-path fallback synchronously.
        self.workspace.welcome_data_receiver = None;
        self.workspace.welcome_data_pending = false;
        self.workspace.welcome_data_loaded = true;
        let path = self.welcome_data_path();
        let (recent, pinned, recent_was_cleaned) = read_welcome_data(&path);
        self.workspace.welcome_recent = recent;
        self.workspace.welcome_pinned = pinned;
        if recent_was_cleaned {
            self.save_welcome_data();
        }
    }

    /// Start loading saved Home links without blocking the first Home frame.
    /// File parsing and checking stale recent paths happen on a worker because
    /// those paths may point to a removable or network-backed location.
    pub(crate) fn request_welcome_data_load(&mut self, ctx: &egui::Context) {
        if self.workspace.welcome_data_loaded || self.workspace.welcome_data_pending {
            return;
        }
        self.workspace.welcome_data_pending = true;
        let path = self.welcome_data_path();
        let repaint_ctx = ctx.clone();
        let (tx, rx) = std::sync::mpsc::channel();
        #[cfg(debug_assertions)]
        let home_data_timer =
            crate::app::ui::debug_window::startup_timer("Load Home saved links in background");
        #[cfg(debug_assertions)]
        crate::app::ui::debug_window::record_startup_event_once(
            "Home saved-link worker started",
            "Started after the first Home UI pass",
        );
        crate::app::home_thumbnail_cache::spawn(move || {
            let result = read_welcome_data(&path);
            #[cfg(debug_assertions)]
            home_data_timer.finish(format!(
                "Background Home-link read and recent-path validation completed: {} recent, {} pinned",
                result.0.len(),
                result.1.len()
            ));
            let _ = tx.send(result);
            repaint_ctx.request_repaint();
        });
        self.workspace.welcome_data_receiver = Some(rx);
    }

    /// Install the saved lists when the worker finishes. Until then Home can
    /// render its basic launch surface without waiting for path metadata I/O.
    pub(crate) fn collect_welcome_data_load(&mut self) {
        let result = self
            .workspace
            .welcome_data_receiver
            .as_ref()
            .map(|receiver| receiver.try_recv());
        match result {
            None => {}
            Some(Ok((recent, pinned, recent_was_cleaned))) => {
                self.workspace.welcome_recent = recent;
                self.workspace.welcome_pinned = pinned;
                self.workspace.welcome_data_loaded = true;
                self.workspace.welcome_data_pending = false;
                self.workspace.welcome_data_receiver = None;
                #[cfg(debug_assertions)]
                crate::app::ui::debug_window::record_startup_event_once(
                    "Home saved links installed",
                    format!(
                        "{} recent item(s), {} pinned item(s)",
                        self.workspace.welcome_recent.len(),
                        self.workspace.welcome_pinned.len()
                    ),
                );
                if recent_was_cleaned {
                    self.save_welcome_data();
                }
            }
            Some(Err(std::sync::mpsc::TryRecvError::Empty)) => {}
            Some(Err(std::sync::mpsc::TryRecvError::Disconnected)) => {
                self.workspace.welcome_data_loaded = true;
                self.workspace.welcome_data_pending = false;
                self.workspace.welcome_data_receiver = None;
                #[cfg(debug_assertions)]
                crate::app::ui::debug_window::record_startup_event_once(
                    "Home saved-link worker disconnected",
                    "The worker ended without returning its saved Home-link data",
                );
            }
        }
    }

    pub(super) fn save_welcome_data(&self) {
        let path = self.welcome_data_path();
        if let Some(parent) = path.parent()
            && let Err(error) = fs::create_dir_all(parent)
        {
            eprintln!("Could not create Home data directory: {error}");
            return;
        }
        let mut output = String::new();
        for item in self
            .workspace
            .welcome_recent
            .iter()
            .take(WELCOME_RECENT_LIMIT)
        {
            output.push_str(&format!("R|{}\n", encode_field(&item.to_string_lossy())));
        }
        for item in self.workspace.welcome_pinned.iter().take(24) {
            output.push_str(&format!("P|{}\n", encode_field(&item.to_string_lossy())));
        }
        let temporary = path.with_extension("txt.tmp");
        if fs::write(&temporary, output).is_ok() && fs::rename(&temporary, &path).is_err() {
            // Windows does not replace an existing file on rename. Fall back
            // to a direct write so Welcome links remain available next launch.
            let _ = fs::write(&path, fs::read_to_string(&temporary).unwrap_or_default());
            let _ = fs::remove_file(temporary);
        }
    }

    pub(crate) fn welcome_recent_paths(&mut self) -> Vec<PathBuf> {
        crate::imaging::visibility::paths_in(
            &self.workspace.welcome_recent,
            crate::imaging::visibility::ListKind::Recent,
        )
    }

    pub(crate) fn welcome_pinned_paths(&mut self) -> Vec<PathBuf> {
        crate::imaging::visibility::visible_paths(&self.workspace.welcome_pinned)
    }

    pub(crate) fn record_welcome_recent_path(&mut self, path: PathBuf) {
        if !is_welcome_recent_path(&path)
            || !crate::imaging::visibility::is_in_list(
                &path,
                crate::imaging::visibility::ListKind::Recent,
            )
        {
            return;
        }
        self.ensure_welcome_data_loaded();
        if self
            .workspace
            .welcome_recent
            .first()
            .is_some_and(|first| welcome_paths_equal(first, &path))
        {
            return;
        }
        self.workspace
            .welcome_recent
            .retain(|existing| !welcome_paths_equal(existing, &path));
        self.workspace.welcome_thumbnail_sources.remove(&path);
        self.workspace.welcome_recent.insert(0, path);
        self.workspace.welcome_recent.truncate(WELCOME_RECENT_LIMIT);
        self.prune_welcome_thumbnail_sources();
        self.save_welcome_data();
    }

    pub(super) fn prune_welcome_thumbnail_sources(&mut self) {
        let retained_paths = self
            .workspace
            .welcome_recent
            .iter()
            .chain(self.workspace.welcome_pinned.iter())
            .cloned()
            .collect::<HashSet<_>>();
        self.workspace
            .welcome_thumbnail_sources
            .retain(|path, _| retained_paths.contains(path));
    }

    pub(crate) fn add_welcome_pin(&mut self, path: PathBuf) {
        self.ensure_welcome_data_loaded();
        if !self
            .workspace
            .welcome_pinned
            .iter()
            .any(|existing| welcome_paths_equal(existing, &path))
        {
            self.workspace.welcome_thumbnail_sources.remove(&path);
            self.workspace.welcome_pinned.push(path);
            self.workspace.welcome_pinned.truncate(24);
            self.prune_welcome_thumbnail_sources();
            self.save_welcome_data();
        }
    }

    pub(crate) fn reorder_welcome_pins(&mut self, from: &Path, to: &Path, before: bool) {
        self.ensure_welcome_data_loaded();
        let Some(from_index) = self
            .workspace
            .welcome_pinned
            .iter()
            .position(|path| welcome_paths_equal(path, from))
        else {
            return;
        };
        let Some(_) = self
            .workspace
            .welcome_pinned
            .iter()
            .position(|path| welcome_paths_equal(path, to))
        else {
            return;
        };
        if welcome_paths_equal(from, to) {
            return;
        }
        let item = self.workspace.welcome_pinned.remove(from_index);
        let target_index = self
            .workspace
            .welcome_pinned
            .iter()
            .position(|path| welcome_paths_equal(path, to))
            .unwrap_or(self.workspace.welcome_pinned.len());
        let insert_at = if before {
            target_index
        } else {
            target_index
                .saturating_add(1)
                .min(self.workspace.welcome_pinned.len())
        };
        self.workspace.welcome_pinned.insert(insert_at, item);
        self.save_welcome_data();
    }

    pub(crate) fn remove_welcome_pin(&mut self, path: &Path) {
        self.ensure_welcome_data_loaded();
        self.workspace
            .welcome_pinned
            .retain(|existing| !welcome_paths_equal(existing, path));
        self.workspace.welcome_thumbnail_sources.remove(path);
        self.prune_welcome_thumbnail_sources();
        self.save_welcome_data();
    }

    pub(crate) fn open_welcome_shortcut(&mut self, path: PathBuf, ctx: &egui::Context) {
        if path.is_dir()
            || crate::imaging::helpers::is_supported_image(&path)
            || matches!(
                path.extension()
                    .and_then(|ext| ext.to_str())
                    .unwrap_or("")
                    .to_ascii_lowercase()
                    .as_str(),
                "zip" | "7z" | "rar"
            )
        {
            self.open_path(path);
            return;
        }

        let extension = path
            .extension()
            .and_then(|ext| ext.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        if extension != "jvq" && extension != "txt" {
            self.queue_status =
                Some("Home shortcuts support image files, folders, and .jvq playlists.".into());
            return;
        }
        let paths = match crate::app::queues::read_queue(&path) {
            Ok((paths, _)) => {
                self.record_welcome_recent_path(path.clone());
                paths
            }
            Err(error) => {
                self.queue_status = Some(format!("Could not open playlist: {error}"));
                return;
            }
        };
        let mut image_paths = Vec::new();
        let mut seen = HashSet::new();
        for item in crate::imaging::visibility::paths_in(
            &paths,
            crate::imaging::visibility::ListKind::Queue,
        ) {
            let expanded = if item.is_dir() {
                crate::app::queues::collect_folder_images(&item)
            } else if item.is_file() && crate::imaging::helpers::is_supported_image(&item) {
                vec![item]
            } else {
                Vec::new()
            };
            for image in expanded {
                if seen.insert(image.clone()) {
                    image_paths.push(image);
                }
            }
        }
        if image_paths.is_empty() {
            self.queue_status =
                Some("This playlist contains no available supported images.".into());
            return;
        }
        self.open_playlist_image_paths(image_paths, ctx);
    }

    fn open_playlist_image_paths(&mut self, image_paths: Vec<PathBuf>, ctx: &egui::Context) {
        if !self.prepare_for_image_change_with_action(
            "Opening this playlist will replace the current image collection.",
            {
                let deferred_paths = image_paths.clone();
                move |app, ctx| app.open_playlist_image_paths(deferred_paths, ctx)
            },
        ) {
            return;
        }
        let entries = image_paths
            .into_iter()
            .map(ImageEntry::File)
            .collect::<Vec<_>>();
        let directory = entries.first().and_then(entry_parent);
        self.activate_primary_viewer_tab();
        if let Some(tab) = self.workspace.active_tab_mut() {
            tab.set_masonry_source_directories(Vec::new(), false);
        }
        self.current_directory = directory.clone();
        self.set_image_entries(entries.clone(), 0);
        if let Some(tab) = self
            .workspace
            .tabs
            .iter_mut()
            .find(|tab| tab.kind == WorkspaceTabKind::Viewer)
        {
            tab.entries = entries;
            tab.current_index = 0;
            tab.directory = directory;
            tab.zoom = 1.0;
            tab.pan = egui::Vec2::ZERO;
            tab.fit_to_window = true;
            tab.zoom_used = false;
        }
        self.should_stop_caching = false;
        ctx.request_repaint();
    }

    pub(crate) fn remove_welcome_recent(&mut self, path: &Path) {
        self.ensure_welcome_data_loaded();
        self.workspace
            .welcome_recent
            .retain(|existing| !welcome_paths_equal(existing, path));
        self.workspace.welcome_thumbnail_sources.remove(path);
        self.prune_welcome_thumbnail_sources();
        self.save_welcome_data();
    }

    pub(crate) fn open_welcome_path_in_masonry(&mut self, path: PathBuf) {
        let title = format!(
            "Masonry · {}",
            path.file_name()
                .and_then(|name| name.to_str())
                .unwrap_or("Collection")
        );
        self.open_masonry_from_paths(std::slice::from_ref(&path), &title);
    }

    pub(crate) fn load_favorites_from_welcome(&mut self) {
        self.ensure_favorites_loaded();
        let paths = crate::imaging::visibility::visible_paths(&self.favorite_paths);
        if paths.is_empty() {
            self.queue_status = Some("Your Favorites list is empty.".into());
            return;
        }
        self.open_masonry_from_paths(&paths, "Masonry · Favorites");
    }

    /// Show the single Home surface inside the primary Viewer workspace.
    /// Repeated invocations simply return to that same surface.
    pub(crate) fn open_home_page(&mut self) {
        self.activate_primary_viewer_tab();
        self.workspace.home_page_visible = true;
        // Home is a navigation surface, never an editing canvas. Keep a working
        // copy intact so it can be resumed after returning to an image, but hide
        // its controls while Home is visible.
        self.show_edit_menu = false;
        self.crop_tool_active = false;
        self.crop_drag_start_image = None;
        self.crop_selection = None;
        self.crop_rotation_deg = 0.0;
        self.crop_drag_state = None;
        self.perspective_tool_active = false;
        self.perspective_corners = None;
        self.perspective_drag_state = None;
    }

    pub(crate) fn active_workspace_hides_image_navigation(&self) -> bool {
        matches!(
            self.workspace.active_kind(),
            WorkspaceTabKind::Masonry | WorkspaceTabKind::Compare
        ) || self.is_home_surface_active()
    }
}
