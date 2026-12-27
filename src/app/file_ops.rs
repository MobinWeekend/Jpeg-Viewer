use super::types::{LoadingState, ViewerApp};
use crate::app::constants::ARCHIVE_EXT;
use crate::imaging::core::ImageFormat;
use crate::imaging::entry::ImageEntry;
use crate::imaging::helpers::{get_extension, is_supported_image};
use arboard::Clipboard;
use eframe::egui;
use std::path::PathBuf;
use std::time::{Duration, Instant};

/// Group closely timed process launches from file managers into one selection.
const OPEN_REQUEST_QUIET_PERIOD: Duration = Duration::from_millis(450);
/// Some Windows shell integrations launch selected files a little apart. Retain
/// the most recent same-folder open briefly so late process activations can join it.
const OPEN_REQUEST_GROUP_WINDOW: Duration = Duration::from_millis(1_500);

impl ViewerApp {
    pub fn open_path(&mut self, path: PathBuf) {
        let is_archive = matches!(
            path.extension()
                .and_then(|ext| ext.to_str())
                .unwrap_or("")
                .to_ascii_lowercase()
                .as_str(),
            "zip" | "7z" | "rar"
        );
        if !self.prepare_for_image_change_with_action(
            "Save or discard the unsaved working copy before opening another path.",
            {
                let deferred_path = path.clone();
                move |app, _ctx| app.open_path(deferred_path)
            },
        ) {
            return;
        }
        // File-open actions always target the primary collection Viewer, not a
        // background Image/Masonry/Compare workspace left active from the session.
        self.activate_primary_viewer_tab();
        if let Some(tab) = self.workspace.active_tab_mut() {
            tab.set_masonry_source_directories(Vec::new(), false);
        }
        self.queue_mode = false;
        self.queue_previous_entries = None;
        if self.edit_session.is_some() {
            self.edit_session = None;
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
        self.b_zoom_used = false;
        self.b_fit_to_window = true;
        self.image_rect = None;
        self.gif_animation = None;
        self.full_gif_source = None;
        self.is_gif = false;
        self.is_preview = false;
        self.texture = None;
        self.texture_image_id = None;
        self.current_mipmap_state = None;
        self.full_image_receiver = None;
        self.full_gif_receiver = None;
        self.set_file_type_detection(None); // Clear file extension detection
        self.set_loading_state(LoadingState::Idle);

        // Reset preload state – discard all pending tasks and invalidate results.
        self.retain_open_image_tab_cache();
        self.preloading_indices.clear();
        self.cancel_all_preload_tasks();

        self.preload_generation = self.preload_generation.wrapping_add(1);
        self.preloading_indices.clear();
        self.should_stop_caching = false; // ensure caching is re-enabled

        if is_archive && !crate::app::blocked::admit(&path) {
            self.indexing_receiver = None;
            self.image_entries.clear();
            self.current_index = 0;
            self.current_image_path = None;
            self.current_directory = None;
            self.workspace.home_page_visible = false;
            return;
        }
        if path.is_dir() || is_archive {
            self.record_welcome_recent_path(path.clone());
        }

        if path.is_dir() {
            self.load_directory(&path, self.sort_method);
            return;
        }

        match get_extension(&path).as_deref() {
            Some("zip") => {
                self.set_image_entries(crate::imaging::archive::scan_zip_after_admit(&path), 0);
            }
            Some("7z") => {
                self.set_image_entries(crate::imaging::archive::scan_7z_after_admit(&path), 0);
            }
            Some("rar") => {
                self.set_image_entries(crate::imaging::archive::scan_rar_after_admit(&path), 0);
            }
            Some(_) if is_supported_image(&path) => {
                self.load_image(path, self.sort_method);
            }
            _ => {
                println!("Unsupported file: {:?}", path);
            }
        }
    }

    fn stop_slideshow(&mut self) {
        if self.slideshow_enabled {
            self.slideshow_enabled = false;
        }
    }

    pub fn open_file_dialog(&mut self) {
        self.stop_slideshow();

        let mut extensions = ImageFormat::all_extensions();

        extensions.extend(ARCHIVE_EXT.iter().map(|ext| (*ext).to_string()));

        let dialog = rfd::FileDialog::new().add_filter("Images and Archives", &extensions);

        self.dialog_open = true;
        let path = dialog.pick_file();
        self.dialog_open = false;

        if let Some(path) = path {
            self.open_path(path);
        }
    }

    pub fn open_folder_dialog(&mut self) {
        self.stop_slideshow();

        self.dialog_open = true;
        let path = rfd::FileDialog::new().pick_folder();
        self.dialog_open = false;

        if let Some(path) = path {
            self.open_path(path);
        }
    }

    /// Open every supported image in a selected folder and its subfolders.
    pub fn open_folder_recursively_dialog(&mut self) {
        self.stop_slideshow();

        self.dialog_open = true;
        let folder = rfd::FileDialog::new().pick_folder();
        self.dialog_open = false;

        let Some(folder) = folder else { return };
        self.open_folder_recursively(folder);
    }

    fn open_folder_recursively(&mut self, folder: PathBuf) {
        if !self.prepare_for_image_change_with_action(
            "Save or discard unsaved edits before opening this folder.",
            {
                let deferred_folder = folder.clone();
                move |app, _ctx| app.open_folder_recursively(deferred_folder)
            },
        ) {
            return;
        }
        let paths = crate::app::queues::collect_folder_images(&folder);
        if paths.is_empty() {
            self.queue_status = Some(format!(
                "No supported images found in {} or its subfolders.",
                folder.display()
            ));
            return;
        }
        self.sidebar_queue_tab = false;
        self.sidebar_favorites_tab = false;
        self.sidebar_info_tab = false;
        self.queue_drop_rect = None;
        self.queue_mode = false;
        self.queue_previous_entries = None;
        let count = paths.len();
        self.load_dropped_files(paths);
        self.current_directory = Some(folder.clone());
        if let Some(tab) = self.workspace.active_tab_mut() {
            tab.set_masonry_source_directories(vec![folder.clone()], true);
        }
        self.record_welcome_recent_path(folder.clone());
        self.queue_status = Some(format!(
            "Opened {count} image(s) from {} and its subfolders.",
            folder.display()
        ));
    }

    pub fn toggle_fullscreen(&self, ctx: &egui::Context) {
        let is_fullscreen = ctx.input(|i| i.viewport().fullscreen.unwrap_or(false));
        ctx.send_viewport_cmd(egui::ViewportCommand::Maximized(false));
        ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(!is_fullscreen));
    }

    pub fn save_window_state(&mut self, ctx: &egui::Context) {
        // Closing the main viewer does not implicitly commit a separate Settings
        // editing session. Roll back its preview before persisting window state.
        if self.show_settings_menu {
            if let Some(snapshot) = self.settings_session_snapshot.take() {
                self.settings_manager
                    .restore_in_memory(snapshot, self.settings_session_was_dirty);
            }
            self.finish_settings_window();
        }
        if self.preserve_reset_window_geometry {
            // Reset All cleared the persisted window geometry. Do not overwrite
            // those defaults with the old in-session native window bounds. Any
            // other pending preferences are still flushed before closing.
            if let Err(error) = self.settings_manager.save_if_dirty() {
                eprintln!("Failed to save settings after window-geometry reset: {error}");
            }
            return;
        }

        // ViewportInfo geometry is reported in egui UI points, which include the
        // global egui zoom factor. ViewportBuilder::with_position/with_inner_size
        // expects native logical points (excluding that egui zoom). Normalize here
        // before persisting, otherwise a UI scale other than 1.0 compounds the
        // size and position error every time the app is restarted.
        let current_zoom = ctx.zoom_factor();
        let zoom = if current_zoom.is_finite() && current_zoom > 0.0 {
            current_zoom
        } else {
            1.0
        };
        let (pos, size) = ctx.input(|i| {
            let outer_pos = i.viewport().outer_rect.map(|rect| rect.min * zoom);
            let inner_size = i.viewport().inner_rect.map(|rect| rect.size() * zoom);
            (outer_pos, inner_size)
        });

        // Preserve the last normal geometry. Maximized/fullscreen dimensions should
        // never replace the user's normal client size.
        let (is_fullscreen, is_maximized) = ctx.input(|i| {
            (
                i.viewport().fullscreen.unwrap_or(false),
                i.viewport().maximized.unwrap_or(false),
            )
        });
        let mut geometry_was_saved = false;
        if !is_fullscreen {
            if !self.startup_restore_maximize_pending {
                let _ = self.settings_manager.update(|settings| {
                    settings.window_maximized = is_maximized;
                });
            }
            if !is_maximized
                && !self.startup_restore_maximize_pending
                && let (Some(pos), Some(size)) = (pos, size)
                && size.x > 100.0
                && size.y > 100.0
            {
                let pos_arr = [pos.x, pos.y];
                let size_arr = [size.x, size.y];
                if let Err(e) = self.settings_manager.update_window_state(pos_arr, size_arr) {
                    eprintln!("Failed to save window state: {}", e);
                } else {
                    geometry_was_saved = true;
                }
            }
        }
        // If maximized (or closing from fullscreen), preserve the last normal
        // geometry. Flush only when a setting or geometry value actually changed.
        if !geometry_was_saved && let Err(error) = self.settings_manager.save_if_dirty() {
            eprintln!("Failed to save window state: {}", error);
        }
    }

    pub fn delete_current_image(&mut self, _ctx: &egui::Context) {
        if !self.prepare_for_image_change_with_action(
            "Save or discard the unsaved working copy before deleting the current image.",
            |app, ctx| app.delete_current_image(ctx),
        ) {
            return;
        }
        if self.is_home_surface_active() {
            return;
        }
        if self.image_entries.is_empty() {
            return;
        }

        let entry = match self.image_entries.get(self.current_index) {
            Some(entry) => entry.clone(),
            None => return,
        };

        let file_path = match entry {
            ImageEntry::File(path) => path,
            _ => {
                crate::app::ui::notify("Cannot delete images inside archives directly.");
                return;
            }
        };

        if !file_path.exists() {
            crate::app::ui::notify("The file no longer exists on disk.");
            self.image_entries.remove(self.current_index);
            if self.current_index >= self.image_entries.len() {
                self.current_index = 0;
            }
            if !self.image_entries.is_empty() {
                self.load_current_image();
            } else {
                self.texture = None;
                self.texture_image_id = None;
                self.current_mipmap_state = None;
            }
            return;
        }

        match trash::delete(&file_path) {
            Ok(_) => {
                crate::app::ui::notify(format!(
                    "Moved {} to the trash.",
                    file_path.file_name().unwrap_or_default().to_string_lossy()
                ));
                self.image_entries.remove(self.current_index);
                if self.image_entries.is_empty() {
                    self.texture = None;
                    self.texture_image_id = None;
                    self.current_mipmap_state = None;
                    self.current_index = 0;
                } else if self.current_index >= self.image_entries.len() {
                    self.current_index = self.image_entries.len() - 1;
                    self.load_current_image();
                } else {
                    self.load_current_image();
                }
                self.b_fit_to_window = true;
                self.image_rect = None;
                self.b_zoom_used = false;

                // Reset preload state
                self.retain_open_image_tab_cache();
                self.preloading_indices.clear();
                self.cancel_all_preload_tasks();

                self.preload_generation = self.preload_generation.wrapping_add(1);
                self.preloading_indices.clear();
                self.should_stop_caching = false;
                self.file_type_detection = None; // Clear file extension detection
            }
            Err(e) => {
                crate::app::ui::notify(format!("Failed to move to trash: {e}"));
            }
        }
    }

    pub fn load_dropped_files(&mut self, paths: Vec<PathBuf>) {
        if paths.is_empty() {
            return;
        }
        if !self.prepare_for_image_change_with_action(
            "Save or discard the unsaved working copy before opening dropped files.",
            {
                let deferred_paths = paths.clone();
                move |app, _ctx| app.load_dropped_files(deferred_paths)
            },
        ) {
            return;
        }

        // Dropped multi-selections and explicit file lists belong to the normal
        // collection Viewer even when a Masonry or Compare workspace was active.
        self.activate_primary_viewer_tab();
        if let Some(tab) = self.workspace.active_tab_mut() {
            tab.set_masonry_source_directories(Vec::new(), false);
        }
        self.b_zoom_used = false;
        self.b_fit_to_window = true;
        self.image_rect = None;
        self.gif_animation = None;
        self.full_gif_source = None;
        self.is_gif = false;
        self.is_preview = false;
        self.texture = None;
        self.texture_image_id = None;
        self.current_mipmap_state = None;
        self.full_image_receiver = None;
        self.full_gif_receiver = None;
        self.set_loading_state(LoadingState::Idle);
        // A preceding single-file launch may have started an asynchronous scan of
        // its containing directory. Explicit file selections replace that scan;
        // dropping its receiver prevents the old directory result from replacing
        // the selected-only image list when it finishes later.
        self.indexing_receiver = None;

        // Reset preload state
        self.retain_open_image_tab_cache();
        self.preloading_indices.clear();
        self.cancel_all_preload_tasks();

        self.preload_generation = self.preload_generation.wrapping_add(1);
        self.preloading_indices.clear();
        self.should_stop_caching = false;
        self.set_file_type_detection(None); // Clear file extension detection

        // Filter supported files and retain the same filesystem metadata
        // snapshot that later size/date sorting and File Info can reuse.
        let image_paths: Vec<PathBuf> = paths
            .into_iter()
            .filter_map(|path| {
                if !crate::imaging::helpers::is_supported_image(&path) {
                    return None;
                }
                #[cfg(debug_assertions)]
                crate::io_metrics::metadata_query();
                let metadata = std::fs::metadata(&path).ok()?;
                if !metadata.is_file() {
                    return None;
                }
                let info = crate::imaging::source_info::IndexedFileInfo::from_path_and_metadata(
                    path.clone(),
                    &metadata,
                );
                crate::imaging::source_info::insert(info);
                Some(path)
            })
            .collect();

        if image_paths.is_empty() {
            println!("No supported images found in dropped files");
            return;
        }

        // Store the current directory from the first file
        if let Some(parent) = image_paths.first().and_then(|p| p.parent()) {
            self.current_directory = Some(parent.to_path_buf());
        }

        // Convert to ImageEntries
        let mut entries: Vec<ImageEntry> = image_paths.into_iter().map(ImageEntry::File).collect();
        // Apply the user's normal ordering to the selected set without indexing
        // any neighboring files from the containing directory.
        crate::imaging::sort::sort_images(&mut entries, self.sort_method);

        // Set image entries starting at index 0
        self.set_image_entries(entries, 0);
        self.zoom = 1.0;
        self.gif_animation = None;
        self.full_gif_source = None;
        self.is_gif = false;
        self.is_preview = false;
        self.texture = None;
        self.texture_image_id = None;
        self.current_mipmap_state = None;
        // Cache already cleared above; no need to clear again.

        println!("Loaded {} dropped image(s)", self.image_entries.len());
    }

    /// Open the first image from a process launch immediately, then keep collecting
    /// closely timed launches so file managers that spawn one process per selected
    /// file can still be represented as one exact multi-file selection.
    pub fn enqueue_external_open_paths(&mut self, paths: Vec<PathBuf>, ctx: &egui::Context) {
        // Restore and activate the primary window, including an empty launch.
        ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
        ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
        ctx.request_repaint();

        if paths.is_empty() {
            return;
        }

        self.stop_slideshow();

        let now = Instant::now();
        let incoming_paths = paths;
        let first_incoming_path = incoming_paths.first().cloned();
        let had_pending_batch = !self.pending_open_paths.is_empty();

        // Some shell integrations start one process per selected file and do not
        // launch all helper processes at exactly the same time. If a prior batch
        // from the same folder was just displayed, prepend it so the final result
        // remains the exact Explorer selection rather than a directory listing or
        // only the late-arriving tail of that selection.
        if incoming_paths.len() == 1 && self.pending_open_paths.is_empty() {
            if let Some((recent_paths, expires_at)) = self.recent_external_open_batch.take() {
                let same_directory = recent_paths.first().and_then(|path| path.parent())
                    == incoming_paths.first().and_then(|path| path.parent());
                if now <= expires_at && same_directory {
                    for path in recent_paths {
                        if !incoming_paths.contains(&path) {
                            self.pending_open_paths.push(path);
                        }
                    }
                }
            }
        } else if incoming_paths.len() > 1 {
            // A complete multi-selection arrived in one activation; it is already
            // authoritative and must not be mixed with a previous independent open.
            self.recent_external_open_batch = None;
        }

        // Do not make the user wait for the grouping window. Open the first path
        // from this activation immediately; later requests are still accumulated
        // below and can replace it with the complete multi-file selection.
        if !had_pending_batch && let Some(path) = first_incoming_path.as_ref() {
            let is_queue_file = path
                .extension()
                .is_some_and(|ext| ext.to_string_lossy().eq_ignore_ascii_case("jvq"));
            if !is_queue_file {
                self.open_path(path.clone());
                self.pending_open_first_opened = true;
            }
        }

        for path in incoming_paths {
            // Keep first-seen order while avoiding duplicate command-line paths.
            if !self.pending_open_paths.contains(&path) {
                self.pending_open_paths.push(path);
            }
        }
        self.pending_open_deadline = Some(now + OPEN_REQUEST_QUIET_PERIOD);
        ctx.request_repaint_after(OPEN_REQUEST_QUIET_PERIOD);
    }

    /// Finish grouping after no additional launch requests have arrived.
    pub fn process_pending_open_paths(&mut self, ctx: &egui::Context) {
        let Some(deadline) = self.pending_open_deadline else {
            return;
        };
        let now = Instant::now();
        if now < deadline {
            ctx.request_repaint_after(deadline.saturating_duration_since(now));
            return;
        }

        self.pending_open_deadline = None;
        let paths = std::mem::take(&mut self.pending_open_paths);
        let first_was_opened = std::mem::replace(&mut self.pending_open_first_opened, false);
        if paths.is_empty() {
            return;
        }

        let is_queue_file = paths.len() == 1
            && paths[0]
                .extension()
                .is_some_and(|ext| ext.to_string_lossy().eq_ignore_ascii_case("jvq"));
        let can_replace_current_view = !self
            .edit_session
            .as_ref()
            .is_some_and(|session| session.dirty);

        if is_queue_file {
            self.open_queue_file(&paths[0], ctx, false);
            self.recent_external_open_batch = None;
        } else if paths.len() == 1 {
            // The first image was already displayed when the request arrived.
            // Avoid reopening/redecoding it just because the quiet period expired.
            if !first_was_opened {
                self.open_path(paths[0].clone());
            }
            if can_replace_current_view && paths[0].is_file() && is_supported_image(&paths[0]) {
                self.recent_external_open_batch =
                    Some((paths.clone(), Instant::now() + OPEN_REQUEST_GROUP_WINDOW));
            } else {
                self.recent_external_open_batch = None;
            }
        } else {
            // Explicit multi-file opens must contain only the selected files;
            // never index the directory containing those files.
            self.load_dropped_files(paths.clone());

            let only_same_folder_images =
                paths
                    .first()
                    .and_then(|path| path.parent())
                    .is_some_and(|parent| {
                        paths.iter().all(|path| {
                            path.parent() == Some(parent)
                                && path.is_file()
                                && is_supported_image(path)
                        })
                    });
            if can_replace_current_view && only_same_folder_images {
                self.recent_external_open_batch =
                    Some((paths, Instant::now() + OPEN_REQUEST_GROUP_WINDOW));
            } else {
                self.recent_external_open_batch = None;
            }
        }

        // Repeat activation after the completed selection has been installed.
        ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
        ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
        ctx.request_repaint();
    }

    pub fn handle_forwarded_open_request(&mut self, paths: Vec<PathBuf>, ctx: &egui::Context) {
        self.enqueue_external_open_paths(paths, ctx);
    }

    pub fn copy_path_to_clipboard(&self) {
        let Some(path) = &self.current_image_path else {
            crate::app::ui::notify("There is no image path to copy.");
            return;
        };
        let result = Clipboard::new()
            .and_then(|mut clipboard| clipboard.set_text(path.display().to_string()));
        crate::app::ui::notify(match result {
            Ok(()) => "Copied file path to clipboard.".to_owned(),
            Err(error) => format!("Could not copy file path: {error}"),
        });
    }

    /// "Copy Image" from the Edit menu, Settings and Ctrl+C.
    pub fn copy_image_to_clipboard(&mut self) {
        self.copy_current_entry(false);
    }

    /// "Copy Image" from the right-click menu: copies the file itself. On
    /// Windows both commands offer the file and its pixels, so the receiving
    /// program can take whichever it understands.
    pub fn copy_file_to_clipboard(&mut self) {
        self.copy_current_entry(true);
    }

    fn copy_current_entry(&mut self, prefer_file: bool) {
        let Some(entry) = self.image_entries.get(self.current_index).cloned() else {
            crate::app::ui::notify("There is no image to copy.");
            return;
        };
        // Images inside archives have no file of their own.
        let file = match &entry {
            ImageEntry::File(path) => Some(path.clone()),
            _ => None,
        };
        // An animation is copied as the frame on screen.
        let frame = self
            .gif_animation
            .as_ref()
            .and_then(|gif| gif.get_current_frame_ref())
            .map(|frame| (frame.width(), frame.height(), frame.as_raw().clone()));
        let develop_raw = self.showing_raw_developed;

        // Decoding and serving the clipboard must not stall the interface.
        std::thread::spawn(move || {
            let pixels = move || match frame {
                Some(pixels) => Ok(pixels),
                None => decode_for_clipboard(entry, develop_raw),
            };

            #[cfg(windows)]
            {
                let _ = prefer_file;
                let image = pixels();
                if let Err(error) = &image {
                    eprintln!("Could not decode the image for the clipboard: {error}");
                }
                let result = set_windows_clipboard(file.as_deref(), image.ok());
                report_copy(result, "Image copied to clipboard.");
            }

            // Other platforms' clipboard library holds one kind of data at a time.
            #[cfg(not(windows))]
            match file.filter(|_| prefer_file) {
                Some(path) => set_clipboard_file(&path),
                None => match pixels() {
                    Ok((width, height, rgba)) => set_clipboard_image(width, height, rgba),
                    Err(error) => report_copy(Err(error), ""),
                },
            }
        });
    }
}

fn decode_for_clipboard(
    entry: ImageEntry,
    develop_raw: bool,
) -> Result<(u32, u32, Vec<u8>), String> {
    use crate::app::types::LoadedImage;
    // A threshold of zero always decodes real pixels, however large the image.
    match crate::app::loading::load_entry_content(entry, 0, develop_raw)? {
        LoadedImage::Static(image) => Ok((image.width, image.height, image.data)),
        LoadedImage::Animated(gif, _) => gif
            .get_current_frame_ref()
            .map(|frame| (frame.width(), frame.height(), frame.as_raw().clone()))
            .ok_or_else(|| "the animation has no frames".to_owned()),
        LoadedImage::VirtualPending(..) => Err("the image could not be decoded".to_owned()),
    }
}

fn report_copy(result: Result<(), String>, success: &str) {
    match result {
        Ok(()) => crate::app::ui::notify(success),
        Err(error) => crate::app::ui::notify(format!("Could not copy to clipboard: {error}")),
    }
}

#[cfg(not(windows))]
fn set_clipboard_file(path: &std::path::Path) {
    let result = arboard::Clipboard::new().and_then(|mut clipboard| {
        // On Linux this thread serves the data until something else is copied,
        // so the notification has to go out first.
        #[cfg(target_os = "linux")]
        {
            use arboard::SetExtLinux;
            crate::app::ui::notify("Image file copied to clipboard.");
            clipboard.set().wait().file_list(&[path])
        }
        #[cfg(not(target_os = "linux"))]
        {
            clipboard.set().file_list(&[path])?;
            crate::app::ui::notify("Image file copied to clipboard.");
            Ok(())
        }
    });
    if let Err(error) = result {
        report_copy(Err(error.to_string()), "");
    }
}

#[cfg(not(windows))]
fn set_clipboard_image(width: u32, height: u32, rgba: Vec<u8>) {
    let result = arboard::Clipboard::new().and_then(|mut clipboard| {
        let image = arboard::ImageData {
            width: width as usize,
            height: height as usize,
            bytes: rgba.into(),
        };
        #[cfg(target_os = "linux")]
        {
            use arboard::SetExtLinux;
            crate::app::ui::notify("Image copied to clipboard.");
            clipboard.set().wait().image(image)
        }
        #[cfg(not(target_os = "linux"))]
        {
            clipboard.set_image(image)?;
            crate::app::ui::notify("Image copied to clipboard.");
            Ok(())
        }
    });
    if let Err(error) = result {
        report_copy(Err(error.to_string()), "");
    }
}

/// Put the file (for Explorer and chat apps) and its pixels (for editors and
/// documents) on the clipboard together.
#[cfg(windows)]
fn set_windows_clipboard(
    file: Option<&std::path::Path>,
    image: Option<(u32, u32, Vec<u8>)>,
) -> Result<(), String> {
    use clipboard_win::{Clipboard, raw, register_format};
    use image::ImageEncoder;
    use std::os::windows::ffi::OsStrExt;
    const CF_DIB: u32 = 8;
    const CF_HDROP: u32 = 15;

    let mut formats: Vec<(u32, Vec<u8>)> = Vec::new();
    if let Some(path) = file {
        let path = std::path::absolute(path).map_err(|error| error.to_string())?;
        // DROPFILES header: list offset, drop point, non-client flag, wide flag.
        let mut data: Vec<u8> = [20u32, 0, 0, 0, 1]
            .iter()
            .flat_map(|value| value.to_le_bytes())
            .collect();
        // One null ends the path and a second ends the list.
        for unit in path.as_os_str().encode_wide().chain([0, 0]) {
            data.extend_from_slice(&unit.to_le_bytes());
        }
        formats.push((CF_HDROP, data));
    }
    if let Some((width, height, rgba)) = image
        && width > 0
        && height > 0
    {
        // PNG keeps transparency for the programs that read it.
        if let Some(format) = register_format("PNG") {
            let mut png = Vec::new();
            image::codecs::png::PngEncoder::new(&mut png)
                .write_image(&rgba, width, height, image::ExtendedColorType::Rgba8)
                .map_err(|error| error.to_string())?;
            formats.push((format.get(), png));
        }
        // Bitmap for everything else: a 40-byte header, then bottom-up BGRA
        // rows with transparency flattened onto white.
        let size = rgba.len() as u32;
        let mut dib = Vec::with_capacity(40 + rgba.len());
        for value in [40, width, height, 1 | (32 << 16), 0, size, 0, 0, 0, 0] {
            dib.extend_from_slice(&u32::to_le_bytes(value));
        }
        for row in rgba.chunks_exact(width as usize * 4).rev() {
            for pixel in row.chunks_exact(4) {
                let alpha = u32::from(pixel[3]);
                let blend = |c: u8| ((u32::from(c) * alpha + 255 * (255 - alpha)) / 255) as u8;
                dib.extend_from_slice(&[blend(pixel[2]), blend(pixel[1]), blend(pixel[0]), 255]);
            }
        }
        formats.push((CF_DIB, dib));
    }
    if formats.is_empty() {
        return Err("there was nothing to copy".to_owned());
    }

    let _clipboard = Clipboard::new_attempts(10).map_err(|error| error.to_string())?;
    raw::empty().map_err(|error| error.to_string())?;
    for (format, data) in &formats {
        raw::set_without_clear(*format, data).map_err(|error| error.to_string())?;
    }
    Ok(())
}
