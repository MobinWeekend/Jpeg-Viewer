use super::types::ViewerApp;
use crate::input::keyboard::handle_keyboard;
use crate::input::mouse::handle_mouse;
use eframe::egui;
use std::path::PathBuf;

impl ViewerApp {
    // Handle all hardcoded input events (keyboard, mouse, drag & drop)

    /// Start global window move/resize gestures after a real drag begins.
    /// This runs before any widgets are built, so the shortcuts work over every
    /// part of the application rather than only over the central image response.
    fn handle_global_window_mouse_shortcuts(&mut self, ctx: &egui::Context) {
        let settings = self.settings_manager.get();
        let move_enabled = settings.window_move_mouse_shortcut_enabled;
        let resize_enabled = settings.window_resize_mouse_shortcut_enabled;
        let (
            primary_down,
            alt,
            shift,
            press_origin,
            pointer_pos,
            fullscreen,
            maximized,
            window_rect,
        ) = ctx.input(|input| {
            let viewport = input.viewport();
            (
                input.pointer.button_down(egui::PointerButton::Primary),
                input.modifiers.alt,
                input.modifiers.shift,
                input.pointer.press_origin(),
                input.pointer.interact_pos(),
                viewport.fullscreen.unwrap_or(false),
                viewport.maximized.unwrap_or(false),
                viewport.inner_rect.unwrap_or_else(|| input.viewport_rect()),
            )
        });

        if !primary_down {
            self.window_mouse_operation_active = false;
            return;
        }
        if self.window_mouse_operation_active {
            return;
        }

        let (Some(origin), Some(pointer_pos)) = (press_origin, pointer_pos) else {
            return;
        };
        // Do not turn a modified click into a window operation. Let ordinary
        // widget clicks complete unless the pointer has actually started dragging.
        if origin.distance(pointer_pos) < 5.0 {
            return;
        }

        if shift && resize_enabled && !fullscreen && !maximized {
            // The four half-window regions each select their nearest corner.
            let left = origin.x < window_rect.center().x;
            let top = origin.y < window_rect.center().y;
            let (direction, cursor) = match (left, top) {
                (true, true) => (
                    egui::viewport::ResizeDirection::NorthWest,
                    egui::CursorIcon::ResizeNorthWest,
                ),
                (false, true) => (
                    egui::viewport::ResizeDirection::NorthEast,
                    egui::CursorIcon::ResizeNorthEast,
                ),
                (true, false) => (
                    egui::viewport::ResizeDirection::SouthWest,
                    egui::CursorIcon::ResizeSouthWest,
                ),
                (false, false) => (
                    egui::viewport::ResizeDirection::SouthEast,
                    egui::CursorIcon::ResizeSouthEast,
                ),
            };
            self.window_mouse_operation_active = true;
            self.main_view_pan_drag_active = false;
            self.main_view_window_drag_active = false;
            self.workspace.cancel_tab_drag();
            self.sidebar_drag_index = None;
            ctx.send_viewport_cmd(egui::ViewportCommand::BeginResize(direction));
            #[cfg(target_os = "linux")]
            crate::platform::linux_pointer_recovery::after_native_window_operation(ctx);
            ctx.set_cursor_icon(cursor);
        } else if alt && move_enabled {
            self.window_mouse_operation_active = true;
            self.main_view_pan_drag_active = false;
            self.main_view_window_drag_active = false;
            self.workspace.cancel_tab_drag();
            self.sidebar_drag_index = None;
            ctx.send_viewport_cmd(egui::ViewportCommand::StartDrag);
            #[cfg(target_os = "linux")]
            crate::platform::linux_pointer_recovery::after_native_window_operation(ctx);
            ctx.set_cursor_icon(egui::CursorIcon::Grabbing);
        }
    }

    /// Not fitted: fit. Fitted (scaled up or down): show at 100%, centred on the
    /// double-clicked spot where the image is larger than the view.
    fn double_click_zoom(
        &mut self,
        ctx: &egui::Context,
        texture_size: egui::Vec2,
        viewport: egui::Rect,
        pointer: Option<egui::Pos2>,
    ) {
        let fit_area = ctx
            .data(|data| data.get_temp(crate::app::ui::central_panel::image_fit_rect_id()))
            .unwrap_or(viewport);
        let (fit_zoom, fit_pan, _) =
            self.fitted_view_transform_in(texture_size, viewport, fit_area);
        let fitted = (self.zoom - fit_zoom).abs() <= fit_zoom * 0.005
            && ((self.pan - fit_pan) * self.zoom).length() <= 2.0;
        // An image that fits exactly at 100% has nothing to switch to.
        if !fitted || (fit_zoom - 1.0).abs() <= 0.005 {
            self.handle_command(ctx, crate::input::shortcuts::ViewerCommand::MakeFit);
            return;
        }

        // Pan is measured from the image centre in image pixels.
        let clicked = pointer.map_or(egui::Vec2::ZERO, |position| {
            (position - viewport.center()) / self.zoom - self.pan
        });
        // Do not scroll past an edge; an axis that fits stays centred.
        let limit = ((texture_size - viewport.size()) * 0.5).max(egui::Vec2::ZERO);
        let target = egui::vec2(
            (-clicked.x).clamp(-limit.x, limit.x),
            (-clicked.y).clamp(-limit.y, limit.y),
        );
        self.zoom_animation = None;
        self.pending_fit_animation = false;
        self.start_view_transform_animation(1.0, target);
        self.b_fit_to_window = false;
        self.b_zoom_used = true;
        ctx.request_repaint();
    }

    // Handle mouse input on the image response.
    /// Fullscreen mouse binding for panels that have no image mouse handling.
    pub(crate) fn handle_panel_middle_click(&mut self, ui: &egui::Ui, ctx: &egui::Context) {
        use crate::input::shortcuts::ViewerCommand::ToggleFullscreen;
        let clicked = ui.rect_contains_pointer(ui.max_rect())
            && self
                .input_bindings
                .mouse
                .get(&ToggleFullscreen)
                .is_some_and(|bindings| ctx.input(|i| bindings.iter().any(|b| b.matches(i))));
        if clicked {
            self.handle_command(ctx, ToggleFullscreen);
        }
    }

    pub fn handle_image_mouse_input(
        &mut self,
        ctx: &egui::Context,
        response: &egui::Response,
        image_rect: Option<egui::Rect>,
        pan_viewport: Option<egui::Rect>,
    ) {
        if self.window_mouse_operation_active {
            self.main_view_pan_drag_active = false;
            self.main_view_window_drag_active = false;
            return;
        }

        let (fullscreen, maximized, alt, left_down, right_down, delta, hover_pos) =
            ctx.input(|input| {
                (
                    input.viewport().fullscreen.unwrap_or(false),
                    input.viewport().maximized.unwrap_or(false),
                    input.modifiers.alt,
                    input.pointer.button_down(egui::PointerButton::Primary),
                    input.pointer.button_down(egui::PointerButton::Secondary),
                    input.pointer.delta(),
                    input.pointer.hover_pos(),
                )
            });
        // While the channel inspector waits for a color, that click must not
        // pan, move the window or run a mouse binding. The wheel still zooms.
        if self.inspect_mode
            && self.inspect_picker.state == crate::app::ui::inspect_overlay::PickState::Armed
            && (left_down || ctx.input(|input| input.pointer.primary_released()))
        {
            return;
        }
        let windowed = !fullscreen && !maximized;
        let move_shortcut_enabled = self
            .settings_manager
            .get()
            .window_move_mouse_shortcut_enabled;

        // Select the gesture mode once at drag start. Do not recalculate it while
        // panning, because the image rectangle itself moves as pan is applied.
        if response.drag_stopped_by(egui::PointerButton::Primary) || !left_down {
            self.main_view_pan_drag_active = false;
            self.main_view_window_drag_active = false;
        }

        // Runs even while the pointer is on the scrollbar, which would
        // otherwise make the image "not hovered" and hide the bar.
        let wheel_scrolls = match image_rect {
            Some(rect) if !self.inspect_mode && self.edit_session.is_none() => {
                let texture = rect.size() / self.zoom.max(0.001);
                let view = pan_viewport.unwrap_or(response.rect);
                self.handle_long_view(ctx, texture, view, response.hovered())
            }
            _ => false,
        };

        if !response.hovered() && !left_down && !right_down {
            return;
        }
        let pan_viewport = pan_viewport.unwrap_or(response.rect);

        // Trackpad pinch gestures: preserve existing zoom behavior.
        let zoom_delta = ctx.input(|i| i.zoom_delta());
        if zoom_delta.is_finite() && (zoom_delta - 1.0).abs() > 0.001 {
            if !self.image_entries.is_empty() {
                let texture_size = image_rect.map(|rect| rect.size() / self.zoom.max(0.001));
                let center = pan_viewport.center();
                let offset = center - pan_viewport.center();
                let image_point = offset / self.zoom - self.pan;
                self.zoom_animation = None;
                self.view_transform_animation = None;
                self.pending_fit_animation = false;
                self.zoom = (self.zoom * zoom_delta).clamp(0.005, 50.0);
                self.pan = offset / self.zoom - image_point;
                if let Some(texture_size) = texture_size {
                    self.clamp_pan_to_viewport(pan_viewport, texture_size);
                }
                self.b_zoom_used = true;
                self.mark_interaction();
                ctx.request_repaint();
            }
            return;
        }

        // Plain left drag on the visible image pans it. A drag in the margins
        // around the image moves the window instead, but only when windowed.
        if response.drag_started_by(egui::PointerButton::Primary) {
            let drag_origin = ctx
                .input(|input| input.pointer.press_origin())
                .or_else(|| response.interact_pointer_pos());
            let started_on_image = drag_origin
                .is_some_and(|position| image_rect.is_some_and(|rect| rect.contains(position)));

            if started_on_image
                && (!alt || !move_shortcut_enabled)
                && !self.image_entries.is_empty()
            {
                self.zoom_animation = None;
                self.view_transform_animation = None;
                self.pending_fit_animation = false;
                self.main_view_pan_drag_active = true;
                self.main_view_window_drag_active = false;
            } else if windowed && !alt {
                self.main_view_pan_drag_active = false;
                self.main_view_window_drag_active = true;
                ctx.send_viewport_cmd(egui::ViewportCommand::StartDrag);
                #[cfg(target_os = "linux")]
                crate::platform::linux_pointer_recovery::after_native_window_operation(ctx);
                ctx.set_cursor_icon(egui::CursorIcon::Grabbing);
                return;
            }
        }

        // Once the OS has taken over the window drag, never also pan the image.
        if self.main_view_window_drag_active {
            if left_down {
                ctx.set_cursor_icon(egui::CursorIcon::Grabbing);
            }
            return;
        }

        // Alt is reserved for the window-move shortcut. Alt + wheel remains valid.
        if alt && move_shortcut_enabled {
            let modified_wheel = ctx.input(|i| {
                i.events
                    .iter()
                    .any(|event| matches!(event, egui::Event::MouseWheel { .. }))
            });
            if !modified_wheel {
                return;
            }
        }

        // A plain secondary click opens the image's entry context menu. Keep
        // configurable mouse bindings for all other gestures, but do not let a
        // right-click shortcut consume that click before the popup can open.
        if !right_down && !response.secondary_clicked() {
            // The main image is itself an egui interaction widget. The global
            // is_pointer_over_egui() flag therefore also becomes true over the
            // image, accidentally suppressing wheel navigation and double-click
            // fit. Only treat a different top-most layer as UI covering the image.
            let pointer_over_other_layer = ctx
                .input(|input| input.pointer.hover_pos())
                .and_then(|pointer_pos| ctx.layer_id_at(pointer_pos))
                .is_some_and(|layer_id| layer_id != response.layer_id);

            for command in handle_mouse(
                ctx,
                &self.input_bindings,
                response.hovered(),
                pointer_over_other_layer,
                self.b_ctrl_invert,
                wheel_scrolls,
            ) {
                // Double-click steps between fit and 100%. The Fit menu item and
                // button still always fit.
                if command == crate::input::shortcuts::ViewerCommand::MakeFit
                    && ctx.input(|input| {
                        input
                            .pointer
                            .button_double_clicked(egui::PointerButton::Primary)
                    })
                    && let Some(rect) = image_rect
                    && !self.image_entries.is_empty()
                {
                    let texture_size = rect.size() / self.zoom.max(0.001);
                    self.double_click_zoom(ctx, texture_size, pan_viewport, hover_pos);
                    continue;
                }
                self.handle_command(ctx, command);
            }
        }

        if response.drag_started_by(egui::PointerButton::Secondary) {
            self.zoom_animation = None;
            self.view_transform_animation = None;
            self.pending_fit_animation = false;
            self.zoom_drag_start_pos = response.interact_pointer_pos();
            self.zoom_drag_start_zoom = self.zoom;
            self.zoom_drag_start_pan = self.pan;
            self.zoom_drag_start_center = pan_viewport.center();
        }

        if right_down && response.dragged_by(egui::PointerButton::Secondary) {
            if self.image_entries.is_empty() {
                return;
            }
            let Some(start_pos) = self.zoom_drag_start_pos else {
                return;
            };
            let Some(current_pos) = response.interact_pointer_pos() else {
                return;
            };

            let start_zoom = self.zoom_drag_start_zoom;
            let texture_size = image_rect.map(|rect| rect.size() / self.zoom.max(0.001));
            let vertical_delta = current_pos.y - start_pos.y;
            let step = self
                .settings_manager
                .get()
                .zoom_step_mouse_right_button
                .clamp(1.05, 2.0);
            let sensitivity = step.ln() / 40.0;
            let new_zoom = (start_zoom * (-vertical_delta * sensitivity).exp()).clamp(0.005, 50.0);
            let start_center = self.zoom_drag_start_center;
            let mouse_offset = start_pos - start_center;
            let image_point = mouse_offset / start_zoom - self.zoom_drag_start_pan;
            self.zoom_animation = None;
            self.view_transform_animation = None;
            self.pending_fit_animation = false;
            self.zoom = new_zoom;
            self.pan = mouse_offset / new_zoom - image_point;
            if let Some(texture_size) = texture_size {
                self.clamp_pan_to_viewport(pan_viewport, texture_size);
            }
            self.b_zoom_used = true;
            ctx.set_cursor_icon(egui::CursorIcon::ResizeVertical);
            return;
        }

        // LEFT DRAG -> PAN, only when the press began on the image itself.
        if self.main_view_pan_drag_active
            && left_down
            && response.dragged_by(egui::PointerButton::Primary)
        {
            let zoom = self.zoom.max(0.001);
            self.pan += delta / zoom;

            // Clamp in screen space using the viewport and current image size.
            // The helper caps the required visible strip to 20% of the smaller
            // dimension, so zoomed-in images can still pan freely across the view.
            if let Some(image_rect) = image_rect {
                self.clamp_pan_to_viewport(pan_viewport, image_rect.size() / zoom);
            }
            ctx.set_cursor_icon(egui::CursorIcon::Grabbing);
            return;
        }

        // Show the grab cursor over the actual image area, not the surrounding margins.
        if self.overlay_visible
            && response.hovered()
            && !left_down
            && !right_down
            && hover_pos
                .is_some_and(|position| image_rect.is_some_and(|rect| rect.contains(position)))
            && !self.image_entries.is_empty()
        {
            ctx.set_cursor_icon(egui::CursorIcon::Grab);
        }
    }

    pub fn handle_input(&mut self, ctx: &egui::Context) {
        // The visibility recovery prompt is a modal safety boundary. Do not let
        // global shortcuts, file drops, or workspace commands run behind it.
        if crate::imaging::visibility::problem().is_some() {
            return;
        }
        self.handle_global_window_mouse_shortcuts(ctx);

        #[cfg(debug_assertions)]
        if ctx.input(|input| input.key_pressed(egui::Key::F12)) {
            self.toggle_debug_window(ctx);
        }

        // Mark interaction if any input occurs
        let has_input = ctx.input(|i| {
            i.pointer.any_down()
                || i.pointer.delta().length() > 0.0
                || !i.keys_down.is_empty()
                || i.is_scrolling()
        });

        if has_input {
            self.mark_interaction();

            if !self.overlay_visible {
                self.overlay_visible = true;
                ctx.request_repaint(); // make sure the the overlay is shown
            }
        }

        crate::app::ui::update_overlay_visibility(self, ctx);

        // Keep the quick-controls window alive every frame and process its shortcut
        // before workspace/editor handlers that may return early. The shortcut is
        // still ignored while a TextEdit owns keyboard input.
        self.visibility_window(ctx);

        // Do not steal keystrokes while a TextEdit (search, rename, numeric input,
        // etc.) owns keyboard focus. egui widgets still receive their normal keys.
        if ctx.egui_wants_keyboard_input() {
            self.delete_key_was_pressed = false;
        } else {
            // Masonry owns selection shortcuts while it is active. Consume these
            // before the viewer's Ctrl+A (jump to first) and Delete-current-image
            // bindings can see them.
            if self.handle_workspace_shortcuts(ctx) {
                self.delete_key_was_pressed = false;
                self.handle_drag_drop(ctx);
                return;
            }

            // Image-editor history shortcuts are handled before the viewer's
            // normal bindings. Text widgets retain their own Ctrl+Z because this
            // entire block is skipped while egui reports keyboard focus.
            if self.show_edit_menu && self.edit_session.is_some() {
                let history_shortcut = ctx.input(|input| {
                    (input.modifiers.ctrl
                        && !input.modifiers.alt
                        && input.key_pressed(egui::Key::Z))
                    .then_some(input.modifiers.shift)
                });
                if let Some(redo) = history_shortcut {
                    self.handle_edit_history_shortcut(ctx, redo);
                    self.delete_key_was_pressed = false;
                    self.handle_drag_drop(ctx);
                    return;
                }
            }

            // Escape first stops playback and consumes the key; it must not also
            // toggle fullscreen or close the application on the same keypress.
            if self.handle_escape_key(ctx) {
                return;
            }

            // F2 renames the current filesystem image; the dialog preserves its extension.
            if ctx.input(|i| i.key_pressed(egui::Key::F2))
                && self.rename_dialog.is_none()
                && self.sidebar_number_edit.is_none()
            {
                self.begin_rename_current();
                if self.rename_dialog.is_some() {
                    let _ = self
                        .settings_manager
                        .update(|settings| settings.show_file_sidebar = true);
                }
            }

            let map_active =
                self.workspace.active_kind() == crate::app::workspace::WorkspaceTabKind::Map;
            if map_active {
                crate::app::queues::map_input(self, ctx);
            }

            // Standard keyboard shortcuts
            let compare_active = self
                .workspace
                .tabs
                .get(self.workspace.active_index)
                .is_some_and(|tab| tab.kind == crate::app::workspace::WorkspaceTabKind::Compare);
            for command in handle_keyboard(ctx, &self.input_bindings) {
                if compare_active
                    && matches!(
                        command,
                        crate::input::shortcuts::ViewerCommand::ZoomIn
                            | crate::input::shortcuts::ViewerCommand::ZoomOut
                            | crate::input::shortcuts::ViewerCommand::ResetZoom
                            | crate::input::shortcuts::ViewerCommand::MakeFit
                    )
                {
                    continue;
                }
                if map_active && crate::app::queues::map_command(self, ctx, &command) {
                    continue;
                }
                self.handle_command(ctx, command);
            }

            // Delete key handling
            if !map_active {
                self.handle_delete_key(ctx);
            }
        }

        // Drag & drop
        self.handle_drag_drop(ctx);
    }

    /// Handle Escape key: toggle fullscreen or close window
    fn handle_escape_key(&mut self, ctx: &egui::Context) -> bool {
        if !ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            return false;
        }

        if self.slideshow_enabled {
            self.slideshow_enabled = false;
            self.slideshow_last_advance = std::time::Instant::now();
            self.update_window_title(ctx);
            ctx.request_repaint();
            return true;
        }

        let fullscreen = ctx.input(|i| i.viewport().fullscreen.unwrap_or(false));

        // Check if we started in fullscreen mode
        let start_fullscreen = self.settings_manager.get().start_fullscreen;

        if fullscreen {
            // If we started in fullscreen mode, close the app on Escape
            if start_fullscreen {
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            } else {
                ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(false));
            }
        } else {
            self.save_window_state(ctx);
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
        true
    }

    /// Handle Delete key - triggers on key release
    fn handle_delete_key(&mut self, ctx: &egui::Context) {
        let delete_pressed = ctx.input(|i| i.key_pressed(egui::Key::Delete));
        let delete_released = ctx.input(|i| i.key_released(egui::Key::Delete));

        if delete_pressed {
            self.delete_key_was_pressed = true;
        } else if delete_released && self.delete_key_was_pressed {
            self.delete_current_image(ctx);
            self.delete_key_was_pressed = false;
        }
    }

    /// Handle drag and drop of files
    fn handle_drag_drop(&mut self, ctx: &egui::Context) {
        // If a file/folder dialog is open, ignore any drop events
        if self.dialog_open {
            return;
        }
        let dropped_files = ctx.input(|i| i.raw.dropped_files.clone());

        if dropped_files.is_empty() {
            return;
        }

        // The native Wayland data-device DnD protocol reports file enter/motion/drop
        // events separately from wl_pointer. The compatible winit backend currently
        // forwards the file events but does not publish drag coordinates as pointer
        // motion, so egui's latest pointer position may be stale from an earlier
        // interaction. Treat Wayland file drops as main-workspace drops instead of
        // accidentally routing them into Queue/Favorites based on that stale point.
        #[cfg(target_os = "linux")]
        let wayland_file_drop = std::env::var_os("WAYLAND_DISPLAY").is_some();
        #[cfg(not(target_os = "linux"))]
        let wayland_file_drop = false;
        let drop_position = if wayland_file_drop {
            None
        } else {
            ctx.input(|i| i.pointer.hover_pos().or_else(|| i.pointer.latest_pos()))
        };
        let dropped_on_sidebar_collection = self
            .queue_drop_rect
            .is_some_and(|rect| drop_position.is_some_and(|position| rect.contains(position)));
        let dropped_on_queue = self.sidebar_queue_tab && dropped_on_sidebar_collection;
        let dropped_on_favorites = self.sidebar_favorites_tab && dropped_on_sidebar_collection;

        // Stop slideshow when dropping files
        if self.slideshow_enabled {
            self.slideshow_enabled = false;
            self.update_window_title(ctx);
        }

        let dropped_paths: Vec<PathBuf> = dropped_files
            .iter()
            .map(|file| file.path().to_path_buf())
            .collect();
        // Compare owns its entire central workspace. Do not let a drop that lands
        // near a split border, toolbar edge, or during the first layout frame fall
        // through to the generic Viewer loader and replace the background image.
        // Explicit Queue/Favorites sidebar drops remain higher priority and keep
        // their normal collection semantics. Other drops belong to Compare.
        if self.workspace.active_kind() == crate::app::workspace::WorkspaceTabKind::Compare
            && !dropped_on_queue
            && !dropped_on_favorites
        {
            let entries = dropped_paths
                .iter()
                .filter(|path| path.is_file() && crate::imaging::helpers::is_supported_image(path))
                .cloned()
                .map(crate::imaging::entry::ImageEntry::File)
                .collect::<Vec<_>>();
            let compare_tab_id = self
                .workspace
                .tabs
                .get(self.workspace.active_index)
                .map(|tab| tab.id);
            let added = compare_tab_id
                .map(|id| self.add_entries_to_compare(id, entries))
                .unwrap_or_default();
            self.queue_status = Some(if added == 0 {
                "No supported new images were dropped into Compare.".into()
            } else {
                format!("Added {added} image(s) to Compare.")
            });
            return;
        }
        let recursive_folder_drop = self.settings_manager.get().drag_drop_folders_recursive
            && !dropped_on_queue
            && !dropped_on_favorites;
        let expanded_folder_drop =
            recursive_folder_drop && dropped_paths.iter().any(|path| path.is_dir());
        let recursive_source_roots =
            if expanded_folder_drop && dropped_paths.iter().all(|path| path.is_dir()) {
                dropped_paths.clone()
            } else {
                Vec::new()
            };
        let paths: Vec<PathBuf> = if recursive_folder_drop {
            dropped_paths
                .into_iter()
                .flat_map(|path| {
                    if path.is_dir() {
                        crate::app::queues::collect_folder_images(&path)
                    } else {
                        vec![path]
                    }
                })
                .collect()
        } else {
            dropped_paths
        };
        if expanded_folder_drop && paths.is_empty() {
            self.queue_status =
                Some("No supported images found in the dropped folder or its subfolders.".into());
            return;
        }

        // A single .jvq is a queue document, not an image or folder.
        if paths.len() == 1
            && paths[0]
                .extension()
                .is_some_and(|ext| ext.to_string_lossy().eq_ignore_ascii_case("jvq"))
        {
            self.sidebar_queue_tab = dropped_on_queue || self.sidebar_queue_tab;
            self.open_queue_file(&paths[0], ctx, dropped_on_queue);
        } else if dropped_on_queue {
            self.add_dropped_paths_to_queue(paths);
        } else if dropped_on_favorites {
            let mut added = 0usize;
            let mut ignored = 0usize;
            for path in paths {
                if path.is_dir() {
                    let before = self.favorite_paths.len();
                    self.add_favorite_path(path);
                    added += usize::from(self.favorite_paths.len() > before);
                } else if path.is_file() && crate::imaging::helpers::is_supported_image(&path) {
                    let before = self.favorite_paths.len();
                    self.add_favorite_path(path);
                    added += usize::from(self.favorite_paths.len() > before);
                } else {
                    ignored += 1;
                }
            }
            self.queue_status = Some(format!(
                "Added {added} favorite(s); ignored {ignored} unsupported item(s)."
            ));
        } else if expanded_folder_drop {
            // A recursively expanded folder is an explicit selection, even if it
            // contains only one image; do not index neighboring files outside it.
            self.load_dropped_files(paths);
            if !recursive_source_roots.is_empty()
                && let Some(tab) = self.workspace.active_tab_mut()
            {
                tab.set_masonry_source_directories(recursive_source_roots, true);
            }
        } else if paths.len() == 1 {
            // Single file: open it (preserve the normal drop behavior outside the queue).
            if let Some(path) = paths.first() {
                self.open_path(path.clone());
            }
        } else if paths.len() > 1 {
            // Multiple files: load them as a set.
            self.load_dropped_files(paths);
        }
    }

    /// Check for window resize and update fit-to-window accordingly
    pub fn handle_window_resize(&mut self, ctx: &egui::Context) {
        let current_size = ctx.input(|i| i.viewport().inner_rect).map(|r| r.size());

        if let (Some(prev), Some(curr)) = (self.last_window_size, current_size)
            && prev != curr
            && !self.b_zoom_used
        {
            // Retarget an explicit Fit animation to the resized viewport instead
            // of allowing its previous target to overwrite the new fit result.
            if self.view_transform_animation.is_some() {
                self.view_transform_animation = None;
                self.pending_fit_animation = true;
            }
            self.b_fit_to_window = true;
        }

        self.last_window_size = current_size;
    }
}
