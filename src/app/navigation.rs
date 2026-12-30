use super::types::{LoadingState, ViewerApp};
use eframe::egui;

impl ViewerApp {
    /// Close a clean edit session before replacing the current image/collection.
    fn clear_edit_session_for_image_change(&mut self) {
        self.zoom_animation = None;
        self.view_transform_animation = None;
        self.pending_fit_animation = false;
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
    }

    /// Check whether an image-changing operation can proceed. If the working copy
    /// is dirty, retain the requested operation and show a decision dialog instead
    /// of dropping the operation or merely displaying an informational notice.
    pub fn prepare_for_image_change_with_action<F>(
        &mut self,
        _dirty_message: &str,
        action: F,
    ) -> bool
    where
        F: FnOnce(&mut ViewerApp, &egui::Context) + 'static,
    {
        // Do not replace an operation already waiting on the user's decision.
        // This also prevents repeated keyboard/menu input from silently swapping
        // which navigation or file operation will run after Discard/Save.
        if self.confirm_pending_edit_change || self.confirm_overwrite_path.is_some() {
            return false;
        }
        if self
            .edit_session
            .as_ref()
            .is_some_and(|session| session.dirty)
        {
            self.pending_edit_change = Some(Box::new(action));
            self.pending_edit_change_message = Some(_dirty_message.to_owned());
            self.confirm_pending_edit_change = true;
            self.confirm_discard_edits = false;
            self.slideshow_enabled = false;
            return false;
        }
        self.pending_edit_change = None;
        self.pending_edit_change_message = None;
        self.confirm_pending_edit_change = false;
        self.clear_edit_session_for_image_change();
        true
    }

    /// Continue the operation that was waiting for a save or discard decision.
    pub(crate) fn continue_pending_edit_change(&mut self, ctx: &egui::Context) {
        self.confirm_pending_edit_change = false;
        self.pending_edit_change_message = None;
        self.confirm_discard_edits = false;
        self.confirm_overwrite_path = None;
        self.overwrite_is_save_as = false;
        self.clear_edit_session_for_image_change();
        if let Some(action) = self.pending_edit_change.take() {
            action(self, ctx);
        }
        ctx.request_repaint();
    }

    pub(crate) fn cancel_pending_edit_change(&mut self) {
        self.pending_edit_change = None;
        self.pending_edit_change_message = None;
        self.confirm_pending_edit_change = false;
    }

    /// Activate the primary Viewer collection and open the selected item as one
    /// deferred operation, so the collection cannot switch before an edit decision.
    pub(crate) fn open_primary_viewer_at_index(&mut self, ctx: &egui::Context, index: usize) {
        if !self.prepare_for_image_change_with_action(
            "Opening another image will replace the current editing view.",
            move |app, ctx| app.open_primary_viewer_at_index(ctx, index),
        ) {
            return;
        }
        self.activate_primary_viewer_tab();
        self.navigate_to_index(ctx, index);
    }

    /// Navigate relative to the current image.
    ///
    /// `direction`:
    /// - `1`  = next image
    /// - `-1` = previous image
    /// - larger values = jump multiple images
    pub fn navigate_images(&mut self, ctx: &egui::Context, direction: i32) {
        if self.image_entries.is_empty() {
            return;
        }

        let len = self.image_entries.len();

        let settings = self.settings_manager.get();
        let repeats = if self.queue_mode {
            self.queue_repeat
        } else {
            settings.browse_repeat
        };
        let target = self.current_index as i32 + direction;
        if settings.list_end_sound && !(0..len as i32).contains(&target) {
            crate::platform::notice_sound::play();
        }

        let new_index = if !repeats {
            let candidate = self.current_index as i32 + direction;
            if candidate < 0 || candidate >= len as i32 {
                return;
            }
            candidate as usize
        } else {
            (self.current_index as i32 + direction).rem_euclid(len as i32) as usize
        };

        self.navigate_to_index_with_source(ctx, new_index, false, direction > 0);
    }

    /// Refresh navigation-facing state after a caller replaces `image_entries`
    /// rather than changing the index inside the current collection (for example,
    /// opening the queue or favorites from the sidebar).
    pub fn sync_current_entry_after_collection_change(&mut self, ctx: &egui::Context) {
        self.update_window_title(ctx);
        self.update_current_image_path();
        self.detect_current_file_type();
        self.navigation_transition_from_slideshow = false;
        self.main_view_previous_texture = None;
        self.main_view_previous_rect = None;
        self.main_view_previous_texture_id = None;
        self.main_view_transition_started = None;
        self.slideshow_previous_texture = None;
        self.slideshow_previous_rect = None;
        self.slideshow_transition_started = None;
        self.sidebar_last_current_index = None;
        self.file_metadata = None;
        self.load_frame_limiter_settings();
        ctx.request_repaint_after(std::time::Duration::from_millis(16));
    }

    /// Navigate directly to a specific image index.
    ///
    /// This contains all of the common image-navigation/reset/loading logic
    /// used by next/previous/first/last navigation.
    pub fn navigate_to_index(&mut self, ctx: &egui::Context, new_index: usize) {
        let forward = new_index >= self.current_index;
        self.navigate_to_index_with_source(ctx, new_index, false, forward);
    }

    fn navigate_to_index_with_source(
        &mut self,
        ctx: &egui::Context,
        new_index: usize,
        from_slideshow: bool,
        forward: bool,
    ) {
        if self.image_entries.is_empty() {
            return;
        }

        // Validate before touching the edit/view state. In a one-image collection,
        // next/previous navigation can legitimately resolve to the current index.
        if new_index >= self.image_entries.len() || new_index == self.current_index {
            return;
        }

        if !self.prepare_for_image_change_with_action(
            "Save or discard the unsaved working copy before changing images.",
            move |app, ctx| {
                app.navigate_to_index_with_source(ctx, new_index, from_slideshow, forward);
            },
        ) {
            return;
        }

        // Manual navigation uses its own transition profile. Slideshow advances
        // capture their outgoing frame in `advance_slideshow` and keep that profile
        // independent from the main-view choice.
        self.navigation_transition_from_slideshow = from_slideshow;
        // Slideshow advances are always forward; manual next/previous retains
        // the signed navigation request, including wrap-around at collection ends.
        self.navigation_transition_forward = from_slideshow || forward;
        if !from_slideshow {
            self.slideshow_previous_texture = None;
            self.slideshow_previous_rect = None;
            self.slideshow_transition_started = None;
            let transition = self.settings_manager.get().main_view_transition.as_str();
            let previous = self.texture.clone();
            if transition != "none" && previous.is_some() {
                self.main_view_previous_texture_id = previous.as_ref().map(egui::TextureHandle::id);
                self.main_view_previous_texture = previous;
                self.main_view_previous_rect = self.image_rect;
                self.main_view_transition_started = None;
            } else {
                self.main_view_previous_texture = None;
                self.main_view_previous_rect = None;
                self.main_view_previous_texture_id = None;
                self.main_view_transition_started = None;
            }
        } else {
            self.main_view_previous_texture = None;
            self.main_view_previous_rect = None;
            self.main_view_previous_texture_id = None;
            self.main_view_transition_started = None;
        }
        // Change image
        self.current_index = new_index;

        // Reset image view and stop any in-flight keyboard zoom animation so
        // it cannot continue changing the next image's initial fit.
        self.zoom_animation = None;
        self.view_transform_animation = None;
        self.pending_fit_animation = false;
        self.b_fit_to_window = true;
        self.window_fit_pending = self.settings_manager.get().fit_window_to_image;
        self.image_rect = None;
        self.b_zoom_used = false;

        // Reset GIF state
        self.gif_animation = None;
        self.full_gif_source = None;
        self.is_gif = false;
        self.is_preview = false;
        self.showing_raw_developed = false;

        // Cancel old loading operations
        self.receiver = None;
        self.full_image_receiver = None;
        self.full_gif_receiver = None;

        // Reset errors
        self.image_error = None;

        // Reset virtual texture state
        self.virtual_texture = None;
        self.virtual_texture_thread = None;
        self.vt_progress = None;
        self.vt_total_tiles = 0;

        //title bar update
        self.update_window_title(ctx);
        //update the current image path that is shown
        self.update_current_image_path();
        //Detect if wrong file format
        self.detect_current_file_type();

        // Reset loading state
        self.set_loading_state(LoadingState::Idle);

        // Load the new image while keeping the old texture visible.
        // This prevents flashing when navigating quickly.
        self.load_current_image_with_cache_keep_texture();
        // Cache hits announce their new texture from `load_from_cache`; uncached
        // loads announce it when the background loader installs the texture. Do
        // not inspect the placeholder texture here, because it is intentionally
        // still the outgoing image while the new image is decoding.

        // Invalidate all previous async results (including detection)
        //self.preload_generation = self.preload_generation.wrapping_add(1);
        // Clear file type detection before changing image
        //self.set_file_type_detection(None);

        // `load_current_image_with_cache_keep_texture` either restores the
        // cached metadata or clears it before starting the asynchronous load.
        // Do not clear it here: doing so discarded metadata on every cache hit.

        // Update UI
        ctx.request_repaint_after(std::time::Duration::from_millis(16));

        // just in case!
        self.load_frame_limiter_settings();
    }

    pub fn advance_slideshow(&mut self, ctx: &egui::Context) {
        if self.image_entries.is_empty() {
            return;
        }

        let len = self.image_entries.len();
        /*
        let new_index = if self.slideshow_random {
            use rand::Rng;

            let mut rng = rand::thread_rng();

            if len <= 1 {
                self.current_index
            } else {
                loop {
                    let index = rng.gen_range(0..len);

                    if index != self.current_index {
                        break index;
                    }
                }
            }
        } else {
            (self.current_index + 1) % len
        };
         */
        if self.queue_mode && !self.queue_repeat && self.current_index + 1 >= len {
            self.slideshow_enabled = false;
            self.update_window_title(ctx);
            return;
        }
        let new_index = (self.current_index + 1) % len;

        // Keep the outgoing texture so the transition can blend/slide between
        // two distinct images instead of animating only the incoming image.
        let old_index = self.current_index;
        let old_texture = self.texture.clone();
        let should_transition =
            self.slideshow_enabled && self.slideshow_transition != "none" && old_texture.is_some();
        self.slideshow_previous_texture = if should_transition {
            old_texture.clone()
        } else {
            None
        };
        // Capture the exact rectangle used to render the outgoing image. The
        // next image resets zoom/pan for its own view, but this snapshot keeps
        // the outgoing image visually stable throughout the transition.
        self.slideshow_previous_rect = if should_transition {
            self.image_rect
        } else {
            None
        };
        self.slideshow_transition_started = None;

        self.navigate_to_index_with_source(ctx, new_index, true, true);

        // Cache hits replace the texture synchronously. For uncached images the
        // start time is set when the loader installs the incoming texture.
        if self.current_index != old_index {
            let old_id = old_texture.as_ref().map(egui::TextureHandle::id);
            let new_id = self.texture.as_ref().map(egui::TextureHandle::id);
            if self.slideshow_previous_texture.is_some() && old_id != new_id {
                self.slideshow_transition_started = Some(std::time::Instant::now());
            }
        } else {
            // Navigation may be deferred until the user saves or discards edits.
            // Do not leave an outgoing texture queued for a transition that never ran.
            self.slideshow_previous_texture = None;
            self.slideshow_previous_rect = None;
            self.slideshow_transition_started = None;
            self.navigation_transition_from_slideshow = false;
        }
    }
}
