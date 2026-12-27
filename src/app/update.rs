use super::types::{LoadingState, ViewerApp};
use super::virtual_texture::VirtualTexture;
use crate::app::settings_menu::updater::updater;
use crate::decoder::decode_bytes;
use eframe::egui;
use std::time::Instant;

impl eframe::App for ViewerApp {
    fn logic(&mut self, ctx: &egui::Context, _: &mut eframe::Frame) {
        // Metadata visibility checks can originate in Home, Viewer, Queue,
        // Favorites, Compare, or Masonry. Register the current root context so
        // the shared tag index can lazily populate missing file metadata from
        // any of those paths and repaint when the result becomes available.
        crate::app::workspace::tag_index::set_repaint_context(ctx);

        #[cfg(debug_assertions)]
        let first_logic_pass_timer = crate::app::ui::debug_window::first_logic_pass_timer();
        // Winit can restore WS_CAPTION/WS_BORDER while processing native
        // maximize/restore and sizing transitions. Maintain the app-managed
        // Windows style from the logic pass so the unwanted non-client frame
        // cannot reappear during interactive resizing or a hidden root viewport.
        crate::ui_theme::platform_backdrop::maintain_native_window_decorations();

        // System appearance can change without opening Settings. This switch
        // uses the already-resolved Light/Dark variants and does not read files.
        self.sync_external_theme_mode(ctx);
        // Theme reload performs file IO only after a native notification. The
        // visibility watcher polls open-view directory signatures on its worker.
        self.poll_theme_auto_reload(ctx);
        self.poll_visibility_auto_reload(ctx);

        // Check for a stable GitHub release at most once every seven days. The
        // request runs on a dedicated thread and never blocks the UI frame.
        if let Some(status) = self.updater.poll() {
            match status {
                updater::UpdateStatus::UpdateAvailable { release } => {
                    let cached_release_json = release.to_settings_json();
                    let _ = self.settings_manager.update(|settings| {
                        settings.update_available_release_json = cached_release_json;
                    });
                }
                updater::UpdateStatus::UpToDate { .. } => {
                    let _ = self.settings_manager.update(|settings| {
                        settings.update_available_release_json.clear();
                    });
                }
                updater::UpdateStatus::Idle
                | updater::UpdateStatus::Checking
                | updater::UpdateStatus::Failed { .. } => {}
            }
        }
        if let Some(status) = self.updater.poll_install()
            && matches!(status, updater::UpdateInstallStatus::Restarting)
        {
            // Portable AppImage/macOS/Linux/Windows builds use a helper process
            // that waits for this process to close before replacing the binary.
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }

        // In eframe 0.38, logic can run without a UI pass while the root
        // viewport is hidden. Only viewport state is fresh in that path; do not
        // inspect raw events, keys, pointer deltas, or other last-frame input.
        // Deferred child viewports are rendered from ui(), so request a bounded
        // hidden UI pass while at least one pop-out is active.
        let (root_minimized, root_focused) = ctx.input(|input| {
            (
                input.viewport().minimized.unwrap_or(false),
                input.viewport().focused.unwrap_or(false),
            )
        });
        if root_minimized
            && !root_focused
            && (self.popouts.has_active_popouts()
                || self.show_settings_menu
                || self.show_help_menu
                || self.print_window_open
                || {
                    #[cfg(debug_assertions)]
                    {
                        self.show_debug_window
                    }
                    #[cfg(not(debug_assertions))]
                    {
                        false
                    }
                })
        {
            ctx.send_viewport_cmd(egui::ViewportCommand::RequestPaintWhileHidden);
            ctx.request_repaint_after(std::time::Duration::from_millis(250));
        }

        if let Some(attempted_at) = self.updater.maybe_start_automatic_check(
            self.settings_manager.get().update_check_last_attempt_unix,
            ctx,
        ) {
            let _ = self.settings_manager.update(|settings| {
                settings.update_check_last_attempt_unix = attempted_at;
            });
        }

        // Settings edits are previewed live but remain an uncommitted editing
        // session until the user explicitly presses Save in the Settings window.
        if !self.show_settings_menu {
            if let Some(Err(error)) = self.settings_manager.save_if_due() {
                eprintln!("Could not persist updated settings: {error}");
            }
            if let Some(delay) = self.settings_manager.time_until_save() {
                ctx.request_repaint_after(delay.max(std::time::Duration::from_millis(1)));
            }
        }
        #[cfg(target_os = "linux")]
        crate::platform::linux_thumbnails::set_publish_enabled(
            self.settings_manager.get().publish_generated_thumbnails,
        );

        // Cache completed current-image mipmap state independently of rendering.
        self.cache_ready_current_mipmap();

        // Keep context-only layout helpers synchronized with the persisted setting.
        crate::app::ui::set_desktop_menu_bar_preference(
            ctx,
            &self.settings_manager.get().desktop_menu_bar_preference,
        );
        let appearance_settings = self.settings_manager.get().clone();
        self.update_window_title(ctx);
        crate::ui_theme::platform_backdrop::set_native_titlebar_color(
            crate::ui_theme::native_title_bar_color(
                ctx,
                &crate::ui_theme::title_bar_color_mode(&appearance_settings, ctx),
                &appearance_settings.main_view_background,
            ),
        );
        let mut backdrop_preference_changed = false;
        if !crate::ui_theme::os_background_blur_settings_match(ctx, &appearance_settings) {
            crate::ui_theme::set_os_background_blur_preference(ctx, &appearance_settings);
            backdrop_preference_changed = true;
        }
        if crate::ui_theme::disable_os_background_blur_in_fullscreen_preference(ctx)
            != appearance_settings.disable_os_background_blur_in_fullscreen
        {
            crate::ui_theme::set_disable_os_background_blur_in_fullscreen(
                ctx,
                appearance_settings.disable_os_background_blur_in_fullscreen,
            );
            backdrop_preference_changed = true;
        }
        if crate::ui_theme::disable_os_background_blur_when_tiled_preference(ctx)
            != appearance_settings.disable_os_background_blur_when_tiled
        {
            crate::ui_theme::set_disable_os_background_blur_when_tiled(
                ctx,
                appearance_settings.disable_os_background_blur_when_tiled,
            );
            backdrop_preference_changed = true;
        }
        let backdrop_effective_changed = crate::ui_theme::sync_os_background_blur(ctx);
        if backdrop_preference_changed || backdrop_effective_changed {
            crate::ui_theme::apply_polished_style_with_options(
                ctx,
                &appearance_settings.ui_accent_color,
                appearance_settings.ui_scale,
                appearance_settings.ui_text_scale,
            );
        }
        // Start any previous-session restore only after Home has rendered its first
        // frame. Explicit launch arguments are checked before background restoration
        // begins, and any later user workspace changes take precedence over its result.
        self.check_workspace_session_restore(ctx);

        // A forwarded launch can include many selected files. Process its request
        // on the UI thread so it uses the same selected-files path as drag-and-drop.
        let forwarded_requests = self
            .instance_server
            .as_ref()
            .map(crate::platform::instance::InstanceServer::drain_requests)
            .unwrap_or_default();
        for paths in forwarded_requests {
            self.handle_forwarded_open_request(paths, ctx);
        }
        self.process_pending_open_paths(ctx);

        // Restore maximized state after the native window has been created. This
        // extra command is important for native decorations where the window manager
        // can report an initial unmaximized frame before applying ViewportBuilder.
        if self.startup_restore_maximize_pending {
            let maximized = ctx.input(|input| input.viewport().maximized.unwrap_or(false));
            if maximized {
                self.startup_restore_maximize_pending = false;
            } else {
                ctx.send_viewport_cmd(egui::ViewportCommand::Maximized(true));
            }
        } else if !ctx.input(|input| input.viewport().fullscreen.unwrap_or(false)) {
            let maximized = ctx.input(|input| input.viewport().maximized.unwrap_or(false));
            if maximized != self.settings_manager.get().window_maximized {
                let _ = self.settings_manager.update(|settings| {
                    settings.window_maximized = maximized;
                });
            }
        }

        // Indexing process so ui would load fast
        self.process_indexing();
        self.process_printing(ctx);
        // Initialize logo texture
        if self.logo_texture.is_none() {
            match image::load_from_memory(include_bytes!("../../assets/icons/icon.ico")) {
                Ok(img) => {
                    let image = img.into_rgba8();
                    let size = [image.width() as usize, image.height() as usize];
                    let color_image =
                        egui::ColorImage::from_rgba_unmultiplied(size, image.as_raw());
                    self.logo_texture =
                        Some(ctx.load_texture("logo", color_image, Default::default()));
                }
                Err(e) => {
                    eprintln!("Failed to load logo icon: {}. Using fallback.", e);
                }
            }
        }

        // Load frame limiter settings on first run
        if self.max_fps == 0.0 && self.idle_fps_limit == 0.0 {
            self.load_frame_limiter_settings();
        }

        // Load slideshow settings on first run
        if !self.slideshow_settings_loaded {
            self.load_slideshow_settings();
            self.slideshow_settings_loaded = true;
        }

        // ========== STARTUP WINDOW PLACEMENT ==========
        // Check the first reported native geometry once the platform has created the window.
        // Prefer the saved display selection; if it was disconnected, resolve to the primary
        // display and then the first remaining monitor before correcting the saved position.
        if !self.startup_window_placement_handled {
            let (reported_monitor_size, outer_rect, inner_size, maximized, fullscreen) =
                ctx.input(|input| {
                    let viewport = input.viewport();
                    (
                        viewport.monitor_size,
                        viewport.outer_rect,
                        viewport.inner_rect.map(|rect| rect.size()),
                        viewport.maximized.unwrap_or(false),
                        viewport.fullscreen.unwrap_or(false),
                    )
                });
            if let (Some(outer_rect), Some(inner_size)) = (outer_rect, inner_size) {
                let settings = self.settings_manager.get();
                let monitors = crate::platform::monitors::available_monitors();
                let selected_monitor = crate::platform::monitors::resolve_default_monitor_at(
                    &monitors,
                    &settings.window_default_monitor,
                    Some(outer_rect),
                );
                let monitor_padding = if settings.fit_window_limit == "monitor" {
                    settings.fit_window_monitor_offset.clamp(0.0, 4096.0)
                } else {
                    0.0
                };
                let selected_bounds =
                    selected_monitor.map(|monitor| monitor.inset_bounds(monitor_padding));
                let reported_usable_size = reported_monitor_size.map(|size| {
                    egui::vec2(
                        (size.x - monitor_padding * 2.0).max(100.0),
                        (size.y - monitor_padding * 2.0).max(100.0),
                    )
                });
                let monitor_size = selected_bounds
                    .map(|bounds| bounds.size())
                    .or(reported_usable_size);

                if let Some(monitor_size) = monitor_size {
                    // Do not invent a (0, 0) monitor origin when the platform cannot
                    // enumerate displays. In that case, keep the saved position and
                    // use egui's reported size only for the safety resize below.
                    if let Some(bounds) = selected_bounds {
                        let min_position = bounds.min;
                        let max_position = egui::pos2(
                            (bounds.max.x - outer_rect.width()).max(min_position.x),
                            (bounds.max.y - outer_rect.height()).max(min_position.y),
                        );

                        if settings.start_centered && !maximized {
                            // Center on the selected display, not necessarily the display
                            // that happened to host the initial native window.
                            let pos = bounds.min
                                + ((monitor_size - outer_rect.size()) * 0.5).max(egui::Vec2::ZERO);
                            ctx.send_viewport_cmd(egui::ViewportCommand::OuterPosition(pos));
                        } else if !maximized {
                            // A saved location on another monitor must not override the
                            // selected default display. If the chosen display disappeared,
                            // resolve_default_monitor_at has already selected the primary or
                            // first remaining display.
                            let center_on_selected = bounds.contains(outer_rect.center());
                            let out_of_bounds = outer_rect.min.x < bounds.min.x - 2.0
                                || outer_rect.min.y < bounds.min.y - 2.0
                                || outer_rect.max.x > bounds.max.x + 2.0
                                || outer_rect.max.y > bounds.max.y + 2.0;
                            if !center_on_selected || out_of_bounds {
                                let pos = if !center_on_selected {
                                    egui::pos2(
                                        bounds.min.x.clamp(min_position.x, max_position.x),
                                        bounds.min.y.clamp(min_position.y, max_position.y),
                                    )
                                } else {
                                    egui::pos2(
                                        outer_rect.min.x.clamp(min_position.x, max_position.x),
                                        outer_rect.min.y.clamp(min_position.y, max_position.y),
                                    )
                                };
                                if (pos - outer_rect.min).length_sq() > 4.0 {
                                    ctx.send_viewport_cmd(egui::ViewportCommand::OuterPosition(
                                        pos,
                                    ));
                                }
                            }
                        }
                    }

                    // Only shrink when the actual client size exceeds the selected
                    // monitor. Never resize a window that already fits: this avoids
                    // accumulating native frame/DPI rounding across launches.
                    if !maximized
                        && !fullscreen
                        && (inner_size.x > monitor_size.x + 1.0
                            || inner_size.y > monitor_size.y + 1.0)
                    {
                        let target_size = egui::vec2(
                            inner_size.x.min(monitor_size.x).max(100.0),
                            inner_size.y.min(monitor_size.y).max(100.0),
                        );
                        if (target_size - inner_size).length_sq() > 1.0 {
                            ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(target_size));
                        }
                    }
                    self.startup_window_placement_handled = true;
                }
            }
        }

        // ========== STARTUP FULLSCREEN ==========
        if !self.startup_fullscreen_handled {
            self.startup_fullscreen_handled = true;
            let settings = self.settings_manager.get();
            if settings.start_fullscreen {
                ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(true));
            }
        }

        // ========== UPDATE ANIMATION STATE ==========
        let is_animating = self
            .gif_animation
            .as_ref()
            .is_some_and(|gif| gif.is_playing && gif.is_animated())
            || self.zoom_animation.is_some()
            || self.view_transform_animation.is_some()
            || self.main_view_transition_started.is_some()
            || self.slideshow_transition_started.is_some();
        self.set_animating(is_animating);

        // ========== SLIDESHOW LOGIC ==========
        // A transition can be configured longer than the slideshow interval.
        // Finish the current outgoing/incoming pair before replacing it with a
        // second navigation, otherwise long effects (especially Dial-up) get cut off.
        let slideshow_transition_pending =
            self.navigation_transition_from_slideshow && self.slideshow_previous_texture.is_some();
        if self.slideshow_enabled
            && !self.image_entries.is_empty()
            && !self.is_loading()
            && !slideshow_transition_pending
        {
            let elapsed = self.slideshow_last_advance.elapsed();
            if elapsed >= self.slideshow_interval {
                if self.slideshow_loop || self.current_index < self.image_entries.len() - 1 {
                    self.advance_slideshow(ctx);
                    self.slideshow_last_advance = Instant::now();
                    self.slideshow_has_advanced = true;
                    ctx.request_repaint();
                } else {
                    self.slideshow_enabled = false;
                    self.update_window_title(ctx);
                }
            }
        }

        // Prevent system sleep only while slideshow playback is active and the option is enabled.
        let prevent_sleep =
            self.slideshow_enabled && self.settings_manager.get().prevent_sleep_during_slideshow;
        self.power_inhibitor.set_active(prevent_sleep);

        // ========== PRELOAD TASKS ==========
        self.process_preload_tasks(ctx);

        // ========== IMAGE LOADING ==========
        // The decode worker sends its result through a channel but cannot request
        // an egui repaint itself. Keep polling while a load is pending so an
        // externally opened image appears as soon as decoding completes, even
        // when the window was otherwise idle.
        if self.receiver.is_some() {
            ctx.request_repaint_after(std::time::Duration::from_millis(32));
        }
        if let Some(rx) = &self.receiver
            && let Ok(result) = rx.try_recv()
        {
            self.receiver = None;

            // Clear old file type detection before loading new image
            self.file_type_detection = None;

            match result {
                Ok(loaded_entry) => {
                    // The shared loader has already identified GIFs from the
                    // source bytes. Seed the look-ahead cache so preload
                    // scheduling does not reopen the same entry for its header.
                    if let Some(image_id) = self.get_image_id(self.current_index)
                        && let Ok(mut cache) = self.gif_detection_cache.lock()
                    {
                        cache.insert(
                            image_id,
                            matches!(
                                &loaded_entry.image,
                                super::types::LoadedImage::Animated(_, _)
                            ),
                        );
                    }
                    // Metadata, format detection, and pixels were all derived
                    // from the same source read by the background loader.
                    self.file_metadata = Some(loaded_entry.metadata);
                    self.set_file_type_detection(loaded_entry.file_type_detection);
                    self.full_gif_source = loaded_entry.full_gif_source;
                    let mut should_spawn_full_gif = false;
                    match loaded_entry.image {
                        super::types::LoadedImage::Static(img) => {
                            // Reuse a preloaded base texture when available. Otherwise
                            // create it once, without egui's synchronous generate_mipmap.
                            // The decoded RGBA allocation is shared with the background
                            // mip and backdrop workers instead of being cloned.
                            let prepared =
                                self.prepare_current_static_image(ctx, self.current_index, img);
                            self.texture = Some(prepared.texture);
                            self.texture_image_id = self.get_image_id(self.current_index);
                            self.cache_tricks_backdrop_from_decoded(
                                self.current_image_path.clone(),
                                prepared.width,
                                prepared.height,
                                prepared.rgba,
                            );
                            self.mark_navigation_transition_texture_ready(false);
                            if self.slideshow_previous_texture.is_some()
                                && self.slideshow_transition_started.is_none()
                                && self
                                    .slideshow_previous_texture
                                    .as_ref()
                                    .map(egui::TextureHandle::id)
                                    != self.texture.as_ref().map(egui::TextureHandle::id)
                            {
                                self.slideshow_transition_started = Some(Instant::now());
                            }
                            self.gif_animation = None;
                            self.is_gif = false;
                            self.is_preview = false;
                            self.image_error = None;
                            self.virtual_texture = None;
                            self.vt_progress = None;
                            self.vt_total_tiles = 0;
                            self.b_fit_to_window = true;
                            ctx.request_repaint();
                            self.set_loading_state(LoadingState::Idle);
                        }
                        super::types::LoadedImage::Animated(gif, is_preview) => {
                            self.current_mipmap_state = None;
                            self.gif_animation = Some(gif);
                            let backdrop_frame = self.gif_animation.as_ref().and_then(|gif| {
                                gif.get_current_frame_ref().map(|frame| {
                                    (frame.width(), frame.height(), frame.as_raw().clone())
                                })
                            });
                            if let (Some(path), Some((width, height, pixels))) =
                                (self.current_image_path.clone(), backdrop_frame)
                            {
                                self.cache_tricks_backdrop_from_decoded(
                                    Some(path),
                                    width,
                                    height,
                                    std::sync::Arc::new(pixels),
                                );
                            }
                            self.is_gif = true;
                            self.is_preview = is_preview;
                            self.image_error = None;
                            self.virtual_texture = None;
                            self.b_fit_to_window = true;
                            self.set_loading_state(LoadingState::Idle);
                            // Detect file type after GIF load
                            self.detect_current_file_type();

                            // Spawn full GIF loading if this is a preview
                            if is_preview {
                                println!(
                                    "GIF preview loaded, will spawn full GIF load after loading flag clears"
                                );
                                should_spawn_full_gif = true;
                            } else {
                                println!(
                                    "Full GIF loaded directly ({} frames)",
                                    self.gif_animation
                                        .as_ref()
                                        .map(|g| g.frame_count())
                                        .unwrap_or(0)
                                );
                            }
                        }
                        super::types::LoadedImage::VirtualPending(bytes, width, height) => {
                            self.current_mipmap_state = None;
                            // Virtual textures use the tile renderer rather than
                            // the TextureHandle transition compositor. Fall back
                            // to an immediate switch and release retained frames.
                            self.main_view_previous_texture = None;
                            self.main_view_previous_rect = None;
                            self.main_view_previous_texture_id = None;
                            self.main_view_transition_started = None;
                            self.slideshow_previous_texture = None;
                            self.slideshow_previous_rect = None;
                            self.slideshow_transition_started = None;
                            self.navigation_transition_from_slideshow = false;
                            // Large image – start virtual texture loading
                            println!(
                                "VirtualPending: {}x{} ({} MP)",
                                width,
                                height,
                                (width as u64 * height as u64) / 1_000_000
                            );

                            self.set_loading_state(LoadingState::VirtualTextureLoading);

                            // Clear old state
                            self.texture = None;
                            self.texture_image_id = None;
                            self.current_mipmap_state = None;
                            self.gif_animation = None;
                            self.is_gif = false;
                            self.is_preview = false;
                            self.image_error = None;

                            let tile_size = self.settings_manager.get().tile_size;

                            // Spawn thread to decode and prepare virtual texture
                            let handle = std::thread::spawn(move || {
                                let img = decode_bytes(&bytes).expect("Failed to decode image");
                                let mut vt = VirtualTexture::new(img, tile_size); // VirtualTexture must accept DecodedImage
                                vt.prepare();
                                vt
                            });
                            self.virtual_texture_thread = Some(handle);

                            // We don't have progress yet; will be set when thread finishes
                            self.vt_progress = None;
                            self.vt_total_tiles = 0;

                            self.detect_current_file_type();
                            ctx.request_repaint();
                        }
                    }
                    self.update_window_title(ctx);
                    if self.workspace.should_preload() {
                        self.preload_adjacent_images();
                    }
                    self.mark_interaction();

                    // Now spawn the full GIF loading if needed
                    if should_spawn_full_gif {
                        println!("Spawning full GIF load now...");
                        self.spawn_full_gif_loading();
                        self.set_loading_state(LoadingState::LoadingFullGif);
                    }
                }
                Err(error) => {
                    // The normal loader supplies detection from its shared
                    // byte buffer. Keep the legacy disk check only for the
                    // uncommon decode-failure path so rename suggestions
                    // remain available when a decoder rejects the file.
                    self.detect_from_disk();
                    self.current_mipmap_state = None;
                    self.texture = None;
                    self.texture_image_id = None;
                    self.image_error = Some(error);
                    self.gif_animation = None;
                    self.is_gif = false;
                    self.is_preview = false;
                    self.virtual_texture = None;
                    self.main_view_previous_texture = None;
                    self.main_view_previous_rect = None;
                    self.main_view_previous_texture_id = None;
                    self.main_view_transition_started = None;
                    self.slideshow_previous_texture = None;
                    self.slideshow_previous_rect = None;
                    self.slideshow_transition_started = None;
                    self.navigation_transition_from_slideshow = false;
                    self.set_loading_state(LoadingState::Idle);

                    eprintln!(
                        "Error loading image: {}",
                        self.image_error.as_ref().unwrap()
                    );
                    ctx.request_repaint();
                }
            }
        }

        // ========== CHECK VIRTUAL TEXTURE BACKGROUND LOADING ==========
        if self.is_loading_virtual() {
            // Update progress from the stored progress if available
            if let Some(vt) = &self.virtual_texture {
                let progress = vt.progress();
                self.vt_progress = Some(progress);
                self.vt_total_tiles = vt.total_tiles();
                ctx.request_repaint_after(std::time::Duration::from_millis(160));
                self.mark_interaction();
            }

            if let Some(handle) = self.virtual_texture_thread.take() {
                if handle.is_finished() {
                    // Join the thread and get the prepared virtual texture
                    match handle.join() {
                        Ok(vt) => {
                            self.virtual_texture = Some(vt);
                            self.vt_progress = None;
                            self.b_fit_to_window = true;

                            // Detect file type when virtual texture becomes ready
                            self.detect_current_file_type();

                            ctx.request_repaint_after(std::time::Duration::from_millis(80));
                            println!("Virtual texture ready!");
                            self.set_loading_state(LoadingState::Idle);
                        }
                        Err(e) => {
                            eprintln!("Failed to prepare virtual texture: {:?}", e);
                            self.vt_progress = None;
                            self.image_error = Some("Failed to prepare large image".to_string());
                            self.detect_current_file_type();
                            self.set_loading_state(LoadingState::Idle);
                        }
                    }
                } else {
                    // Put the handle back - still running
                    self.virtual_texture_thread = Some(handle);
                    // Request repaint to update progress bar
                    ctx.request_repaint_after(std::time::Duration::from_millis(160));
                }
            }
        }

        // ========== FULL IMAGE LOADING (non-GIF) ==========
        if let Some(rx) = &self.full_image_receiver
            && let Ok(full_image) = rx.try_recv()
        {
            if !self.is_loading() && self.texture.is_some() {
                // full_image is DecodedImage; refresh the small backdrop source from
                // the full-resolution decoded buffer without reopening the file.
                let width = full_image.width;
                let height = full_image.height;
                let rgba = std::sync::Arc::new(full_image.data);
                let size = [width as usize, height as usize];
                let color = egui::ColorImage::from_rgba_unmultiplied(size, rgba.as_slice());
                self.texture =
                    Some(ctx.load_texture("image_full", color, self.get_texture_base_options()));
                self.texture_image_id = self.get_image_id(self.current_index);
                self.current_mipmap_state =
                    if self.settings_manager.get().texture_filter == "mipmap" {
                        Some(super::texture_mipmap::start_mipmap_upload(
                            width,
                            height,
                            std::sync::Arc::clone(&rgba),
                        ))
                    } else {
                        None
                    };
                self.cache_tricks_backdrop_from_decoded(
                    self.current_image_path.clone(),
                    width,
                    height,
                    rgba,
                );
                self.is_preview = false;
                self.b_fit_to_window = true;
                self.full_image_receiver = None;
                self.cache_current_image();

                // Detect file type after full image upgrade
                self.detect_current_file_type();

                self.update_window_title(ctx);
                self.mark_interaction();
                // flag here
                ctx.request_repaint();
                self.set_loading_state(LoadingState::Idle);
            } else {
                self.full_image_receiver = None;
            }
        }

        // ========== FULL GIF UPGRADE ==========
        if let Some(rx) = &self.full_gif_receiver {
            match rx.try_recv() {
                Ok(result) => {
                    self.full_gif_receiver = None;
                    match result {
                        Ok(loaded_image) => {
                            self.detect_current_file_type();
                            if self.is_gif && self.is_preview {
                                if let super::types::LoadedImage::Animated(full_gif, _) =
                                    loaded_image
                                {
                                    let frame_count = full_gif.frame_count();
                                    if let Some(metadata) = self.file_metadata.as_mut() {
                                        metadata.frame_count = Some(frame_count);
                                        metadata.animated = Some(full_gif.is_animated());
                                    }
                                    self.full_gif_source = None;
                                    println!(
                                        "Full GIF loaded with {} frames, upgrading...",
                                        frame_count
                                    );

                                    if let Some(mut gif) = self.gif_animation.take() {
                                        gif.upgrade_to_full(full_gif);
                                        gif.is_playing = true;
                                        gif.last_update = Instant::now();
                                        self.gif_animation = Some(gif);
                                    }

                                    self.is_preview = false;
                                    self.update_window_title(ctx);
                                    self.update_gif_texture(ctx);
                                    self.detect_current_file_type();
                                    self.mark_interaction();
                                    self.set_loading_state(LoadingState::Idle);

                                    if let Some(gif) = &self.gif_animation {
                                        println!(
                                            "GIF upgraded! {} frames, playing: {}",
                                            gif.frame_count(),
                                            gif.is_playing
                                        );
                                    }

                                    ctx.request_repaint_after(std::time::Duration::from_millis(16));
                                }
                            } else {
                                println!("Full GIF loaded but preview not showing");
                            }
                        }
                        Err(error) => {
                            self.full_gif_source = None;
                            self.detect_current_file_type();
                            eprintln!("Failed to load full GIF: {}", error);
                            self.is_preview = false;
                        }
                    }
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => {
                    ctx.request_repaint_after(std::time::Duration::from_millis(32));
                }
                Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                    self.full_gif_receiver = None;
                    self.full_gif_source = None;
                    eprintln!("Full GIF loading task was cancelled");
                }
            }
        }

        // Cancel loading if we navigated away from a GIF preview
        if (!self.is_gif || !self.is_preview) && self.full_gif_receiver.is_some() {
            self.full_gif_receiver = None;
            self.set_loading_state(LoadingState::Idle);
            println!("Cancelled full GIF loading - no longer viewing a GIF preview");
        }

        // ========== GIF ANIMATION ==========
        if self.is_gif {
            self.update_gif_texture(ctx);
        }

        // ========== PRELOAD ==========
        if self.workspace.should_preload()
            && !self.image_entries.is_empty()
            && !self.is_loading()
            && self.image_error.is_none()
        {
            self.preload_adjacent_images();
        }

        // Prepare mipmaps for one cached neighbour at a time after navigation
        // settles. Current-image mip work is prioritized by this scheduler.
        self.prepare_next_cached_mipmap(ctx);

        #[cfg(debug_assertions)]
        if let Some(timer) = first_logic_pass_timer {
            timer.finish(
                "First eframe logic() pass completed; includes startup restoration checks and initial app-state processing",
            );
        }
    }

    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        crate::app::ui::sync_native_window_decorations(&ctx, self.settings_manager.get());
        // Read before anything draws rounded chrome.
        crate::ui_theme::platform_backdrop::update_window_tiled();

        // A hidden root UI pass exists only to keep deferred child viewport
        // registrations alive. Avoid interpreting any retained input as fresh
        // interaction and avoid laying out the hidden main viewer.
        let (root_minimized, root_focused) = ctx.input(|input| {
            (
                input.viewport().minimized.unwrap_or(false),
                input.viewport().focused.unwrap_or(false),
            )
        });
        if root_minimized && !root_focused {
            self.render_help_window(&ctx);
            #[cfg(debug_assertions)]
            self.render_debug_window(&ctx);
            crate::app::ui::render_settings_viewport(self, &ctx);
            self.render_print_window(&ctx);
            self.popouts.render_viewports(&ctx);
            return;
        }

        #[cfg(debug_assertions)]
        let first_visible_ui_pass_timer =
            crate::app::ui::debug_window::first_visible_ui_pass_timer();

        // Sample only visible main-viewer UI passes. The Debug viewport repaints
        // independently and must not inflate or distort the viewer's frame graph.
        #[cfg(debug_assertions)]
        crate::app::ui::debug_window::record_frame_sample(self.current_fps);

        // Reset the shared upload allowance once per visible UI frame. Current
        // image and virtual-tile callbacks spend from this same budget.
        self.mipmap_upload_budget.store(
            super::texture_mipmap::MAX_MIP_UPLOAD_BYTES_PER_FRAME,
            std::sync::atomic::Ordering::Relaxed,
        );

        // ========== UPDATE CURRENT FPS (throttled to 0.5s) ==========
        let now = std::time::Instant::now();
        // Use last_repaint_time to compute delta
        let delta = now - self.last_repaint_time;
        if delta.as_secs_f32() > 0.001 {
            let instant_fps = 1.0 / delta.as_secs_f32();
            let smoothed = self.current_fps * 0.9 + instant_fps * 0.1;
            if now - self.last_fps_update >= std::time::Duration::from_millis(500) {
                self.current_fps = smoothed;
                self.last_fps_update = now;
            }
        }

        // ========== HARDCODED INPUT HANDLING ==========
        self.handle_input(&ctx);
        if crate::imaging::visibility::problem().is_none() {
            self.handle_window_resize(&ctx);
        }

        // ========== UI RENDERING ==========
        // With native decorations disabled, render the complete main interface
        // inside one root frame. On Wayland, any supported shadow is compositor-
        // managed and does not enlarge the client surface used for snapping.
        let settings = self.settings_manager.get().clone();
        let fullscreen = ctx.input(|input| input.viewport().fullscreen.unwrap_or(false));
        let maximized = ctx.input(|input| input.viewport().maximized.unwrap_or(false));
        let custom_window_surface = crate::app::ui::window_frame_active_for_settings(&settings)
            && !fullscreen
            && !maximized;
        crate::app::ui::show_main_window_frame(
            ui,
            &ctx,
            &settings,
            custom_window_surface,
            |surface_ui| render_main_window_panels(self, surface_ui, &ctx),
        );

        // Utility windows use native OS viewports and are independent of the
        // main viewer's panels and workspace layout.
        self.render_help_window(&ctx);
        #[cfg(debug_assertions)]
        self.render_debug_window(&ctx);
        crate::app::ui::render_settings_viewport(self, &ctx);
        // File-operation confirmations are shared by Viewer, Compare, and Masonry
        // entry context menus, so render them outside the Masonry-only surface.
        self.render_delete_confirmation(&ctx);
        self.render_file_conflict_dialog(&ctx);
        self.render_batch_convert_dialog(&ctx);
        self.render_workspace_session_prompt(&ctx);
        crate::app::ui::render_overlay_ui(self, &ctx);
        self.render_print_window(&ctx);

        // Cached-neighbour mip uploads run after visible image/tile callbacks so
        // current-image rendering always gets first claim on the shared budget.
        // A tooltip-order layer ensures these callbacks are still submitted when
        // the central panel is showing a loading/error/virtual-texture branch.
        let background_mipmap_rect = self.main_view_rect(&ctx);
        if background_mipmap_rect.is_positive() {
            let background_mipmap_painter = ctx.layer_painter(egui::LayerId::new(
                egui::Order::Tooltip,
                egui::Id::unique("jpeg_viewer_background_mipmap_uploads"),
            ));
            for (texture_id, state) in self.cached_mipmap_uploads_for_frame() {
                super::texture_mipmap::append_mipmap_upload_callback(
                    &background_mipmap_painter,
                    background_mipmap_rect,
                    texture_id,
                    state,
                    std::sync::Arc::clone(&self.mipmap_upload_budget),
                    ctx.clone(),
                );
            }
        }

        // Keep the active Image tab's pop-out animation in the same playback
        // speed domain as its source. Each pop-out retains a private decoder state
        // so it continues looping while another workspace tab is active.
        if let Some(tab_id) = self
            .workspace
            .tabs
            .get(self.workspace.active_index)
            .filter(|tab| tab.kind == super::workspace::WorkspaceTabKind::Image)
            .map(|tab| tab.id)
        {
            self.popouts
                .sync_active_animation(tab_id, self.gif_animation.as_ref());
        }

        // Workspace activation and tab creation happen during UI rendering;
        // update the native title after those interactions in the same frame.
        self.update_window_title(&ctx);

        // Empty Viewer tabs deliberately remain empty; the launch/recent UI is
        // rendered only by an explicit Welcome workspace tab.

        // ========== FRAME LIMITER ==========
        self.schedule_repaint(&ctx);
        if self.preload_working || self.is_loading() {
            ctx.request_repaint();
        }

        // ========== CLEANUP ==========
        if !self.close_persistence_saved && ctx.input(|i| i.viewport().close_requested()) {
            self.close_persistence_saved = true;
            self.stop_caching();
            // Session restoration is deliberately paused while visibility.json
            // is damaged. Do not overwrite the previous session with an empty
            // or partially restored workspace when the user exits recovery.
            if crate::imaging::visibility::problem().is_none() {
                self.save_workspace_session();
            }
            self.save_window_state(&ctx);
        }

        // ========== DELETE CONFIRMATION ==========
        if self.show_delete_confirmation {
            egui::Window::new("Confirm Delete")
                .collapsible(false)
                .resizable(false)
                .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
                .constrain_to(crate::app::ui::main_window_surface_rect(&ctx))
                .max_size(crate::app::ui::main_window_surface_rect(&ctx).size())
                .show(&ctx, |ui| {
                    ui.label("Move this file to the Trash/Recycle Bin?");
                    ui.add_space(10.0);
                    ui.horizontal(|ui| {
                        if crate::app::ui::button(ui, "Yes").clicked() {
                            self.show_delete_confirmation = false;
                            self.delete_current_image(&ctx);
                        }
                        if crate::app::ui::button(ui, "No").clicked() {
                            self.show_delete_confirmation = false;
                        }
                    });
                });
        }

        self.popouts.render_viewports(&ctx);
        // Last, so that actions from this frame are reported straight away.
        crate::app::ui::show_toasts(self, &ctx);
        // A damaged visibility file blocks normal interaction until the user
        // chooses a recovery path. Draw this above every other UI surface.
        crate::app::ui::render_visibility_recovery(self, &ctx);

        // WGPU mip uploads are processed after the visible image and tile
        // callbacks have registered their TextureIds, but before eframe locks
        // its renderer to upload egui's paint jobs.
        super::texture_mipmap::process_wgpu_frame_uploads(frame.wgpu_render_state());

        #[cfg(debug_assertions)]
        if let Some(timer) = first_visible_ui_pass_timer {
            timer.finish(
                "First visible root UI pass completed; egui content and paint callbacks were composed, but OS presentation is not observable here",
            );
        }
    }

    fn clear_color(&self, visuals: &egui::Visuals) -> [f32; 4] {
        // Pop-out viewports are transparent overlays. The main UI paints its
        // own panel surfaces over the clear buffer.
        if !crate::app::ui::uses_native_titlebar(self.settings_manager.get())
            || self.popouts.has_active_popouts()
            || crate::ui_theme::platform_backdrop::is_active()
        {
            egui::Color32::TRANSPARENT.to_normalized_gamma_f32()
        } else {
            // If the OS cannot provide a backdrop, keep the native window opaque.
            // Translucent egui surfaces still compose over this solid fallback.
            let [r, g, b, _] = visuals.panel_fill.to_srgba_unmultiplied();
            egui::Color32::from_rgb(r, g, b).to_normalized_gamma_f32()
        }
    }
}

/// Render the root panels in their required z/layout order. This helper is
/// shared by the native-decoration path and the custom window-surface frame.
fn render_main_window_panels(app: &mut ViewerApp, ui: &mut egui::Ui, ctx: &egui::Context) {
    app.hamburger_button_rect = None;
    app.right_sidebar_actual_width = 0.0;
    // The title bar and desktop menu are layout panels, not foreground overlays.
    crate::app::ui::reserve_custom_titlebar_space(app, ui, ctx);
    crate::app::ui::render_desktop_menu_bar(app, ui, ctx);
    // Docked panels are registered before the central canvas so it receives the
    // remaining space rather than rendering underneath either sidebar.
    crate::app::queues::render_left_sidebar(app, ui, ctx);
    app.render_editing_ui(ui, ctx);
    app.process_visibility(ctx);
    app.render_central_panel(ui, ctx);
}

impl Drop for ViewerApp {
    fn drop(&mut self) {
        // Ask startup restoration workers to stop before releasing the app state
        // they would otherwise be preparing. The workers own their data snapshots
        // and never access ViewerApp directly, so no join is required here.
        if let Some(cancellation) = self.workspace.session_restore_cancellation.take() {
            cancellation.store(true, std::sync::atomic::Ordering::Release);
        }
        self.workspace.session_restore_receiver = None;
        // A Settings session is transactional: process teardown must not turn
        // live-preview edits into a disk save when Save was never pressed.
        if let Some(snapshot) = self.settings_session_snapshot.take() {
            self.settings_manager
                .restore_in_memory(snapshot, self.settings_session_was_dirty);
        }
        // Wayland backdrop proxies borrow eframe's display/surface, so release
        // them before the native window and its display connection are torn down.
        crate::ui_theme::platform_backdrop::shutdown();
        if let Some(handle) = self.virtual_texture_thread.take() {
            let _ = handle.join();
        }
        if let Err(e) = self.settings_manager.save_if_dirty() {
            eprintln!("Failed to save settings: {}", e);
        }
        #[cfg(debug_assertions)]
        crate::io_metrics::report();
    }
}

impl ViewerApp {
    pub fn update_gif_texture(&mut self, ctx: &egui::Context) {
        self.current_mipmap_state = None;
        let options = self.get_texture_base_options();
        // Resolve the identity before borrowing `gif_animation` mutably.
        let current_image_id = self.get_image_id(self.current_index);
        let mut texture_updated = false;

        // Keep the mutable borrow of the GIF animation scoped to frame extraction and
        // playback scheduling. Dial-up state needs `&mut self`, so update it only after
        // the GIF borrow has ended.
        if let Some(gif) = &mut self.gif_animation
            && let Some(frame) = gif.get_current_frame()
        {
            let size = [frame.width() as usize, frame.height() as usize];
            let color_image = egui::ColorImage::from_rgba_unmultiplied(size, frame.as_raw());

            self.texture = Some(ctx.load_texture("gif_frame", color_image, options));
            self.texture_image_id = current_image_id;
            texture_updated = true;

            if gif.is_playing && gif.is_animated() {
                let current_delay = if gif.current_frame < gif.delays.len() {
                    gif.delays[gif.current_frame]
                } else {
                    std::time::Duration::from_millis(100)
                };
                let adjusted_delay = if gif.speed_multiplier > 0.0 {
                    std::time::Duration::from_micros(
                        (current_delay.as_micros() as f32 / gif.speed_multiplier) as u64,
                    )
                } else {
                    current_delay
                };
                ctx.request_repaint_after(adjusted_delay);
            }
        }

        if texture_updated {
            self.mark_navigation_transition_texture_ready(false);
            // Animated entries do not pass through the static-image loader's
            // transition-start path. Start slideshow transitions on the first
            // newly installed GIF frame, then leave the timestamp untouched as
            // subsequent animation frames replace the incoming texture.
            if self.navigation_transition_from_slideshow
                && self.slideshow_previous_texture.is_some()
                && self.slideshow_transition_started.is_none()
                && self
                    .slideshow_previous_texture
                    .as_ref()
                    .map(egui::TextureHandle::id)
                    != self.texture.as_ref().map(egui::TextureHandle::id)
            {
                self.slideshow_transition_started = Some(Instant::now());
            }
        }
    }
}
