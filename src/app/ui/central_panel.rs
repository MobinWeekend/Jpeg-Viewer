use crate::app::types::{LoadingState, ViewerApp};
use crate::ui_theme::scaled_text_size;
use eframe::egui;

impl ViewerApp {
    /// Exact central viewing rectangle in window-local coordinates. egui's
    /// CentralPanel allocation already excludes docked side panels, so callers
    /// must not subtract the configured or measured sidebar widths again.
    pub fn main_view_rect(&self, ctx: &egui::Context) -> egui::Rect {
        let viewport = ctx.input(|input| {
            input
                .viewport()
                .inner_rect
                .map(|rect| egui::Rect::from_min_size(egui::Pos2::ZERO, rect.size()))
        });
        let central = self.central_panel_rect;
        if central.width().is_finite()
            && central.height().is_finite()
            && central.width() > 0.0
            && central.height() > 0.0
        {
            viewport
                .map(|viewport| central.intersect(viewport))
                .unwrap_or(central)
        } else {
            viewport.unwrap_or_else(|| {
                egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1280.0, 800.0))
            })
        }
    }

    /// Keep the active crop widget inside the visible canvas. This covers both
    /// the rotated rectangular selection (including its rotation handle) and the
    /// four-corner perspective selection. Geometry is stored in full-resolution
    /// crop-source coordinates, while the displayed preview may be downsampled.
    fn keep_crop_selection_in_viewport(
        &mut self,
        viewport: egui::Rect,
        texture_size: egui::Vec2,
        ctx: &egui::Context,
    ) {
        if !self.show_edit_menu
            || !self.crop_tool_active
            || self.crop_drag_state.is_some()
            || self.perspective_drag_state.is_some()
        {
            return;
        }
        let Some((source_width, source_height)) = self
            .edit_session
            .as_ref()
            .map(|session| session.crop_source_dimensions())
        else {
            return;
        };
        if source_width == 0 || source_height == 0 || texture_size.x <= 0.0 || texture_size.y <= 0.0
        {
            return;
        }

        // The perspective quad is allowed to extend outside the source image
        // when out-of-bounds cropping is enabled. Its screen-space bounds must
        // participate in exactly the same fit calculation as the crop rectangle.
        let source_points = if self.perspective_tool_active {
            let Some(quad) = self.perspective_corners else {
                return;
            };
            quad.points
        } else {
            let Some([x, y, width, height]) = self.crop_selection else {
                return;
            };
            crate::app::edit::crop::CropSpec::new(x, y, width, height, self.crop_rotation_deg)
                .corners()
        };

        let image_rect = self.get_image_rect(texture_size, viewport.center());
        let screen_points = source_points.map(|point| {
            egui::pos2(
                image_rect.left() + point[0] / source_width as f32 * image_rect.width(),
                image_rect.top() + point[1] / source_height as f32 * image_rect.height(),
            )
        });
        let bounds = egui::Rect::from_min_max(
            egui::pos2(
                screen_points
                    .iter()
                    .map(|point| point.x)
                    .fold(f32::INFINITY, f32::min),
                screen_points
                    .iter()
                    .map(|point| point.y)
                    .fold(f32::INFINITY, f32::min),
            ),
            egui::pos2(
                screen_points
                    .iter()
                    .map(|point| point.x)
                    .fold(f32::NEG_INFINITY, f32::max),
                screen_points
                    .iter()
                    .map(|point| point.y)
                    .fold(f32::NEG_INFINITY, f32::max),
            ),
        );

        // Leave room for the resize handles and rotation gizmo. The larger
        // margin is also useful for the perspective corner handles.
        let margin = 38.0_f32.min(viewport.width().min(viewport.height()) * 0.4);
        let safe_rect = viewport.shrink(margin);
        if safe_rect.width() <= 1.0 || safe_rect.height() <= 1.0 || safe_rect.contains_rect(bounds)
        {
            return;
        }

        let fit_scale = (safe_rect.width() / bounds.width().max(1.0))
            .min(safe_rect.height() / bounds.height().max(1.0))
            .clamp(0.01, 1.0);
        // A small additional step gives the widget breathing room instead of
        // leaving its handles exactly tangent to the safe viewport boundary.
        let zoom_scale = fit_scale.min(0.92);
        self.zoom = (self.zoom * zoom_scale).max(0.01);
        self.zoom_animation = None;
        self.view_transform_animation = None;
        self.pending_fit_animation = false;
        self.b_fit_to_window = false;

        // Center the selection's four-corner average beneath the viewport center.
        // For a rotated rectangle this is its center; for a perspective quad it
        // is the arithmetic center of the four draggable document corners.
        let crop_center = egui::vec2(
            source_points.iter().map(|point| point[0]).sum::<f32>() * 0.25,
            source_points.iter().map(|point| point[1]).sum::<f32>() * 0.25,
        );
        let crop_center_in_texture = egui::vec2(
            crop_center.x * texture_size.x / source_width as f32,
            crop_center.y * texture_size.y / source_height as f32,
        );
        self.pan = texture_size * 0.5 - crop_center_in_texture;
        ctx.request_repaint();
    }

    /// Available horizontal space for main-view overlays and workspace strips.
    /// This is the only supported width source for controls that belong to the
    /// central view; callers must not subtract the configured sidebar widths.
    pub fn main_view_width(&self, ctx: &egui::Context) -> f32 {
        self.main_view_rect(ctx).width().max(0.0)
    }

    /// Horizontal offset of the central view's center from the native window
    /// center. Centered overlay toolbars use this instead of estimating offsets
    /// from sidebar settings or stale window dimensions.
    pub fn main_view_center_offset_x(&self, ctx: &egui::Context) -> f32 {
        let viewport_width = ctx.input(|input| {
            input
                .viewport()
                .inner_rect
                .map(|rect| rect.width())
                .unwrap_or(1280.0)
        });
        self.main_view_rect(ctx).center().x - viewport_width * 0.5
    }

    /// Empty space to the right of the central view, used by right-anchored
    /// overlays so they remain inside the central view when a right sidebar opens.
    pub fn main_view_right_gap(&self, ctx: &egui::Context) -> f32 {
        let viewport_width = ctx.input(|input| {
            input
                .viewport()
                .inner_rect
                .map(|rect| rect.width())
                .unwrap_or(1280.0)
        });
        (viewport_width - self.main_view_rect(ctx).right()).max(0.0)
    }

    pub fn render_central_panel(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        self.update_zoom_animation(ctx);
        self.update_view_transform_animation(ctx);
        if self.workspace.active_kind() == crate::app::workspace::WorkspaceTabKind::Viewer
            && self.indexing_receiver.is_none()
            && crate::app::blocked::take_relist()
        {
            self.reindex_viewer(ctx);
        }
        if let Some(path) = crate::app::blocked::current() {
            // Something else has been opened since the file was refused.
            if self.current_image_path.is_some() {
                crate::app::blocked::clear();
            } else {
                crate::app::workspace::visibility_menu::render_problem_banner(ui);
                self.render_blocked_page(ctx, ui, &path);
                return;
            }
        }
        if self.inspect_mode && self.inspect_source_path != self.current_image_path {
            self.inspect_source = None;
            self.inspect_texture = None;
            self.inspect_mipmap_state = None;
            self.prepare_inspect_source(ctx);
        }
        let style = ctx.global_style();
        let settings = self.settings_manager.get().clone();
        self.update_tricks_assets(ctx, &settings);
        let main_accent = crate::ui_theme::main_accent_color(ctx);

        // Only one right-side tool drawer should be visible at a time. The
        // Edit panel takes priority over the per-Image Pop-out deck; Settings
        // now lives in its own native viewport.
        if self.show_edit_menu {
            self.popouts.close_settings_sidebar();
        }

        // Pop-out controls retain their own right-side drawer surface, width
        // range, spacing, and scroll/footer structure. Register the panel
        // before CentralPanel so the image canvas receives the remaining width.
        if let Some((tab_id, texture, animation, source_pixels)) = self
            .active_image_popout_source()
            .filter(|(tab_id, _, _, _)| self.popouts.settings_sidebar_open(*tab_id))
        {
            let image_entry = self.active_image_popout_entry();
            let sidebar_background = crate::ui_theme::sidebar_background_color(
                ctx,
                &settings.main_view_background,
                settings.main_view_background_opacity,
            );
            let sidebar_frame = egui::Frame::side_top_panel(&ctx.global_style())
                .fill(sidebar_background)
                .stroke(egui::Stroke::NONE);
            let sidebar_response = egui::Panel::right("jpeg_viewer_popout_tricks_sidebar")
                .resizable(true)
                .default_size(settings.settings_sidebar_width.clamp(260.0, 640.0))
                .size_range(260.0..=640.0)
                .frame(sidebar_frame)
                .show(ui, |sidebar_ui| {
                    crate::app::ui::theme_assets::paint_sidebar_texture(sidebar_ui);
                    if settings.tricks_backdrop_enabled {
                        let sidebar_clip = sidebar_ui.painter().clip_rect();
                        let backdrop_rect =
                            crate::app::ui::tricks_backdrop_window_rect(ctx, sidebar_clip);
                        self.paint_tricks_backdrop(
                            sidebar_ui.painter(),
                            sidebar_clip,
                            backdrop_rect,
                            crate::ui_theme::main_accent_color(ctx),
                            settings.tricks_backdrop_tint,
                            settings.tricks_backdrop_opacity,
                        );
                    }
                    self.popouts.render_settings_sidebar(
                        sidebar_ui,
                        ctx,
                        tab_id,
                        texture,
                        animation,
                        source_pixels,
                        image_entry,
                    );
                });
            self.right_sidebar_actual_width = sidebar_response.response.rect.width().max(0.0);
            let width = sidebar_response.response.rect.width().clamp(260.0, 640.0);
            let previous_width = self.settings_manager.get().settings_sidebar_width;
            if !ctx.input(|input| input.pointer.any_down()) && (width - previous_width).abs() > 2.0
            {
                let _ = self
                    .settings_manager
                    .update(|settings| settings.settings_sidebar_width = width);
            }
        }
        let view_bg = crate::ui_theme::main_view_surface_color(
            ctx,
            &settings.main_view_background,
            settings.main_view_background_opacity,
        );
        // In the custom window shell, the parent frame already paints the
        // translucent main-view surface. Painting `view_bg` here as well would
        // alpha-composite the same color a second time and make the central
        // area look darker/more opaque than the surrounding frame.
        let central_fill = if crate::app::ui::main_window_custom_surface_active(ctx) {
            egui::Color32::TRANSPARENT
        } else {
            view_bg
        };
        let frame = egui::Frame::central_panel(&style)
            .inner_margin(0.0)
            .fill(central_fill)
            .stroke(egui::Stroke::NONE);
        egui::CentralPanel::default().frame(frame).show(ui, |ui| {
            // CentralPanel already excludes the actual left/right SidePanel widths.
            // Store its real screen rectangle so overlays and workspace surfaces do
            // not subtract sidebar widths a second time.
            self.central_panel_rect = ui.max_rect().intersect(ui.clip_rect());
            self.render_workspace_tabs(ui, ctx);
            if self.current_image_path.is_some()
                && matches!(
                    self.workspace.active_kind(),
                    crate::app::workspace::WorkspaceTabKind::Viewer
                        | crate::app::workspace::WorkspaceTabKind::Image
                )
            {
                crate::app::workspace::visibility_menu::render_problem_banner(ui);
            }
            if self.render_active_workspace(ui, ctx) {
                return;
            }
            // Paint the central viewport's clipped share of the single
            // window-aligned Tricks backdrop. The custom title bar paints its
            // own clipped share using this exact same backdrop rectangle/UV map.
            if settings.tricks_backdrop_enabled {
                let central_rect = ui.max_rect();
                let backdrop_rect = crate::app::ui::tricks_backdrop_window_rect(ctx, central_rect);
                self.paint_tricks_backdrop(
                    ui.painter(),
                    central_rect,
                    backdrop_rect,
                    main_accent,
                    settings.tricks_backdrop_tint,
                    settings.tricks_backdrop_opacity,
                );
            }

            // Check for error first
            let error = self.image_error.clone();
            if let Some(error) = error {
                self.render_error_ui(ui, &error);
                return;
            }

            // An empty Viewer/Image collection is Home, even if a stale texture
            // handle survived an unusual collection transition. Real indexing or
            // image loading states retain their progress UI below.
            if self.image_entries.is_empty()
                && !self.is_loading()
                && matches!(
                    self.workspace.active_kind(),
                    crate::app::workspace::WorkspaceTabKind::Viewer
                        | crate::app::workspace::WorkspaceTabKind::Image
                )
                && !self.workspace.session_prompt
            {
                self.current_image_path = None;
                self.file_metadata = None;
                if self.workspace.active_kind() == crate::app::workspace::WorkspaceTabKind::Viewer {
                    self.workspace.home_page_visible = true;
                }
                self.render_welcome_ui(ctx, ui);
                return;
            }

            // ---------- VIRTUAL TEXTURE LOADING STATE ----------
            // Check if virtual texture is loading in background
            if self.is_loading_virtual() {
                let (total_tiles, prepared_tiles, progress_percent, is_extreme) = {
                    if let Some(ref progress) = self.vt_progress {
                        let total = self.vt_total_tiles;
                        let prepared = progress.prepared_tiles;
                        let progress_val = if total > 0 {
                            prepared as f32 / total as f32
                        } else {
                            0.0
                        };

                        // Check if this is an extreme aspect ratio
                        // b_fit_to_window will be false and b_zoom_used true for extreme ratios
                        let extreme = !self.b_fit_to_window && self.b_zoom_used;
                        (total, prepared, progress_val, extreme)
                    } else {
                        (0, 0, 0.0, false)
                    }
                };

                let message = if total_tiles > 0 && prepared_tiles > 0 {
                    format!(
                        "Loading large image... ({}/{})",
                        prepared_tiles, total_tiles
                    )
                } else {
                    "Loading large image...".to_string()
                };

                self.render_loading_ui(ui, &message, Some(progress_percent), is_extreme);
                self.handle_background_window_drag(ui, ctx);
                return;
            }

            // Get the available image rectangle. Navigation toolbars are foreground
            // overlays, so their geometry must not reduce this content area.
            let remaining = ui.available_rect_before_wrap();
            // Workspace-tab widgets can leave the layout cursor horizontally
            // offset even though the image viewer should occupy the full
            // CentralPanel width. Rebuild the viewer rectangle from the true
            // panel bounds while retaining the layout's post-tab top edge.
            let available_rect = egui::Rect::from_min_max(
                egui::pos2(self.central_panel_rect.left(), remaining.top()),
                self.central_panel_rect.right_bottom(),
            )
            .intersect(ui.clip_rect())
            .intersect(self.central_panel_rect);
            let image_viewport_rect =
                fitted_image_viewport_rect(available_rect, ctx, &settings, self.zoom);
            let reserve = self.navigation_overlay_reserve(ctx);
            // Refit a fitted image when its room changes without a window resize:
            // the sidebar opening, or controls appearing once folder indexing
            // finds more images to navigate to.
            let room_id = egui::Id::unique("main_view_fit_room");
            let room = (available_rect.size(), reserve);
            let previous = ctx.data(|data| data.get_temp::<(egui::Vec2, [f32; 4])>(room_id));
            if previous.is_some_and(|previous| previous != room) && !self.b_zoom_used {
                self.b_fit_to_window = true;
            }
            ctx.data_mut(|data| data.insert_temp(room_id, room));
            let image_fit_rect = overlay_clear_rect(available_rect, image_viewport_rect, reserve);
            ctx.data_mut(|data| data.insert_temp(image_fit_rect_id(), image_fit_rect));
            // Theme padding and user adjustments must not extend the image
            // layer above the content viewport, especially over workspace tabs.
            let image_clip_rect = image_viewport_rect
                .intersect(available_rect)
                .intersect(ui.clip_rect());

            if self.texture.is_none() && self.virtual_texture.is_none() {
                // Handle loading states when no texture and no virtual texture
                if self.is_loading() {
                    if !crate::app::ui::uses_desktop_menu_bar(ctx)
                        || crate::app::ui::desktop_menu_bar_in_custom_titlebar(self, ctx)
                    {
                        let painter = ui.painter();
                        let message = match self.loading_state {
                            LoadingState::Indexing => "Indexing...",
                            LoadingState::LoadingFullGif => "Loading full GIF...",
                            LoadingState::VirtualTextureLoading => "Loading large image...",
                            _ => "Loading...",
                        };
                        Self::draw_loading_overlay(painter, available_rect, message);
                    }
                    self.handle_background_window_drag(ui, ctx);
                    return;
                }
                let error = self.image_error.clone();
                if let Some(error) = error {
                    self.render_error_ui(ui, &error);
                    return;
                }
                if self.image_entries.is_empty() {
                    // A clean empty Viewer surface is Home, not a blank canvas.
                    // Keep real loading errors in the error UI above, and avoid
                    // replacing the session-restore prompt while it is active.
                    if !self.workspace.session_prompt
                        && matches!(
                            self.workspace.active_kind(),
                            crate::app::workspace::WorkspaceTabKind::Viewer
                                | crate::app::workspace::WorkspaceTabKind::Image
                        )
                    {
                        self.workspace.home_page_visible = true;
                        self.render_welcome_ui(ctx, ui);
                    }
                    return;
                } else if self.is_gif && self.is_loading() {
                    self.render_loading_ui(ui, "Loading GIF frame...", None, false);
                    self.handle_background_window_drag(ui, ctx);
                    return;
                }

                // A missing renderable image without an error is an empty Home
                // state, not a permanent "No image loaded" blank surface.
                if !self.workspace.session_prompt
                    && matches!(
                        self.workspace.active_kind(),
                        crate::app::workspace::WorkspaceTabKind::Viewer
                            | crate::app::workspace::WorkspaceTabKind::Image
                    )
                {
                    if self.workspace.active_kind()
                        == crate::app::workspace::WorkspaceTabKind::Viewer
                    {
                        self.workspace.home_page_visible = true;
                    }
                    self.render_welcome_ui(ctx, ui);
                }
                return;
            }

            // ---------- VIRTUAL TEXTURE RENDERING ----------
            if self.virtual_texture.is_some() {
                // Keep one painter for all Tricks effects in this branch. It must be
                // created before the behind-image effects are drawn and reused for
                // the front-image effects below.
                let tricks_painter = ui.painter();

                // Tricks effects stay inside the central panel's clipped viewport. The
                // central panel is rendered before foreground menus/toolbars, so even
                // front-layer particles and watermarks never cover application UI.
                if !settings.tricks_snow_above_image {
                    self.paint_tricks_snow(
                        tricks_painter,
                        available_rect,
                        &settings,
                        ctx.input(|i| i.time),
                    );
                }

                // Snapshot the virtual texture state in a short immutable-borrow
                // scope. This lets the loading branch call back into `self` to
                // handle background window dragging without overlapping a borrow
                // of `self.virtual_texture`.
                let (is_ready, total_tiles, prepared_tiles, dimensions) = {
                    let vt = self.virtual_texture.as_ref().unwrap();
                    (
                        vt.is_ready(),
                        vt.total_tiles(),
                        vt.prepared_tiles_count(),
                        vt.dimensions(),
                    )
                };

                if !is_ready {
                    let progress_percent = if total_tiles > 0 {
                        prepared_tiles as f32 / total_tiles as f32
                    } else {
                        0.0
                    };

                    // Check if this is an extreme aspect ratio
                    let is_extreme = !self.b_fit_to_window && self.b_zoom_used;

                    let message = if total_tiles > 0 && prepared_tiles > 0 {
                        format!(
                            "Loading large image... ({}/{})",
                            prepared_tiles, total_tiles
                        )
                    } else {
                        "Loading large image...".to_string()
                    };

                    self.render_loading_ui(ui, &message, Some(progress_percent), is_extreme);
                    self.handle_background_window_drag(ui, ctx);
                    return;
                }

                // Virtual textures are painted tile-by-tile rather than through a
                // single TextureHandle. The current transition compositor needs an
                // outgoing TextureHandle, so large-image navigation uses an instant
                // fallback and releases any previous ordinary-image texture here.
                self.main_view_previous_texture = None;
                self.main_view_previous_rect = None;
                self.main_view_previous_texture_id = None;
                self.main_view_transition_started = None;
                self.slideshow_previous_texture = None;
                self.slideshow_previous_rect = None;
                self.slideshow_transition_started = None;
                self.navigation_transition_from_slideshow = false;

                // Get dimensions from virtual texture
                let (vt_width, vt_height) = dimensions;
                let texture_size = egui::vec2(vt_width as f32, vt_height as f32);
                if self.window_fit_pending && self.wrap_window_around_image(ctx, texture_size) {
                    // Let the viewport command take effect before computing the image
                    // fit against the new available rectangle.
                    self.b_fit_to_window = true;
                    ctx.request_repaint();
                    return;
                }
                // Update fit-to-window if needed for virtual texture
                if self.b_fit_to_window {
                    if self.pending_fit_animation {
                        let (target_zoom, target_pan, _) = self.fitted_view_transform_in(
                            texture_size,
                            image_viewport_rect,
                            image_fit_rect,
                        );
                        self.start_view_transform_animation(target_zoom, target_pan);
                        self.pending_fit_animation = false;
                    } else {
                        self.calculate_fit_zoom(texture_size, image_viewport_rect, image_fit_rect);
                    }
                    self.b_fit_to_window = false;
                    // Padding differs between 1:1 and scaled images, so fit once more
                    // when the new zoom picks a different rectangle.
                    if self.view_transform_animation.is_none()
                        && fitted_image_viewport_rect(available_rect, ctx, &settings, self.zoom)
                            != image_viewport_rect
                    {
                        self.b_fit_to_window = true;
                        ctx.request_repaint();
                    }
                }
                if self.view_transform_animation.is_none() {
                    self.clamp_pan_to_viewport(image_viewport_rect, texture_size);
                }

                // Render using virtual texture. Keep the exact screen-space image
                // bounds so an empty margin drag can move the native window.
                let available_rect = ui
                    .available_rect_before_wrap()
                    .intersect(ui.clip_rect())
                    .intersect(self.central_panel_rect);
                let virtual_image_rect =
                    self.get_image_rect(texture_size, image_viewport_rect.center());
                self.image_rect = Some(virtual_image_rect);

                // Create the painter and immediately use it in a limited scope.
                // Virtual tiles use the shared frame budget just like the main image.
                let texture_options = self.get_texture_options();
                let mipmap_upload_budget = std::sync::Arc::clone(&self.mipmap_upload_budget);

                // Very large SVGs load as tiles; the vector layer replaces them.
                let vector_layer = self.svg_vector_layer(
                    ctx,
                    egui::TextureId::default(),
                    virtual_image_rect,
                    image_clip_rect,
                );
                if let Some((vector_id, vector_rect)) = vector_layer {
                    ui.painter().with_clip_rect(image_clip_rect).image(
                        vector_id,
                        vector_rect,
                        egui::Rect::from_min_size(egui::Pos2::ZERO, egui::Vec2::ONE),
                        egui::Color32::WHITE,
                    );
                } else if let Some(vt) = &mut self.virtual_texture {
                    let painter = ui.painter().with_clip_rect(image_clip_rect);

                    vt.render(
                        ctx,
                        &painter,
                        self.zoom,
                        self.pan,
                        image_viewport_rect,
                        texture_options,
                        mipmap_upload_budget,
                    );
                }
                if settings.tricks_snow_above_image {
                    self.paint_tricks_snow(
                        tricks_painter,
                        available_rect,
                        &settings,
                        ctx.input(|i| i.time),
                    );
                }
                self.paint_tricks_watermark(
                    tricks_painter,
                    available_rect,
                    &settings,
                    ctx.input(|i| i.time),
                    style.visuals.text_color(),
                );
                if settings.tricks_snow_enabled
                    || (settings.tricks_watermark_enabled
                        && settings.tricks_watermark_mode == "bounce")
                {
                    ctx.request_repaint_after(std::time::Duration::from_millis(16));
                }

                // Allocate the same rect for interaction (drag/pan)
                let response = ui.allocate_rect(available_rect, egui::Sense::click_and_drag());

                self.handle_image_mouse_input(
                    ctx,
                    &response,
                    Some(virtual_image_rect),
                    Some(image_viewport_rect),
                );
                self.show_main_view_context_menu(&response, virtual_image_rect, ctx);

                // Show loading indicator overlay if still loading
                if self.is_loading()
                    && (!crate::app::ui::uses_desktop_menu_bar(ctx)
                        || crate::app::ui::desktop_menu_bar_in_custom_titlebar(self, ctx))
                {
                    let painter = ui.painter();
                    Self::draw_loading_overlay(painter, available_rect, "Loading...");
                }
                return;
            }

            // ---------- NORMAL TEXTURE RENDERING ----------
            // Use a block to limit the borrow of texture
            let (texture_size, texture_id, current_texture) = {
                if let Some(texture) = self
                    .inspect_texture
                    .as_ref()
                    .filter(|_| self.inspect_mode)
                    .or(self.texture.as_ref())
                {
                    (texture.resolution_vec2(), texture.id(), texture.clone())
                } else {
                    // No texture available
                    ui.centered_and_justified(|ui| {
                        ui.label(egui::RichText::new("No image loaded").size(24.0));
                    });
                    return;
                }
            };

            if self.window_fit_pending && self.wrap_window_around_image(ctx, texture_size) {
                // Recalculate fit zoom on the next frame, after the new viewport
                // dimensions have been delivered by the window manager.
                self.b_fit_to_window = true;
                ctx.request_repaint();
                return;
            }
            if self.b_fit_to_window {
                if self.pending_fit_animation {
                    let (target_zoom, target_pan, _) = self.fitted_view_transform_in(
                        texture_size,
                        image_viewport_rect,
                        image_fit_rect,
                    );
                    self.start_view_transform_animation(target_zoom, target_pan);
                    self.pending_fit_animation = false;
                } else {
                    self.calculate_fit_zoom(texture_size, image_viewport_rect, image_fit_rect);
                }
                self.b_fit_to_window = false;
                // Padding differs between 1:1 and scaled images, so fit once more
                // when the new zoom picks a different rectangle.
                if self.view_transform_animation.is_none()
                    && fitted_image_viewport_rect(available_rect, ctx, &settings, self.zoom)
                        != image_viewport_rect
                {
                    self.b_fit_to_window = true;
                    ctx.request_repaint();
                }
            }
            let crop_selection_owns_view = self.show_edit_menu
                && self.crop_tool_active
                && (self.crop_selection.is_some()
                    || (self.perspective_tool_active && self.perspective_corners.is_some()));
            if self.view_transform_animation.is_none() && !crop_selection_owns_view {
                self.clamp_pan_to_viewport(image_viewport_rect, texture_size);
            }
            self.keep_crop_selection_in_viewport(image_viewport_rect, texture_size, ctx);

            let base_image_rect = self.get_image_rect(texture_size, image_viewport_rect.center());
            let mut image_rect = base_image_rect;
            let mut transition_frame: Option<(
                egui::TextureHandle,
                egui::Rect,
                &'static str,
                f32,
                String,
                String,
                f32,
                u32,
                u32,
                u32,
                u64,
                bool,
            )> = None;

            if self.slideshow_enabled {
                // Slideshow motion applies to the incoming image only. Its
                // transition profile is selected separately below.
                let interval = self.slideshow_interval.as_secs_f32().max(0.5);
                let motion_progress = (self.slideshow_last_advance.elapsed().as_secs_f32()
                    / interval)
                    .clamp(0.0, 1.0);
                let effect = if self.slideshow_motion == "random" {
                    match self.current_index % 5 {
                        0 => crate::app::slideshow::MotionEffect::PanHorizontal,
                        1 => crate::app::slideshow::MotionEffect::PanVertical,
                        2 => crate::app::slideshow::MotionEffect::ZoomIn,
                        3 => crate::app::slideshow::MotionEffect::ZoomOut,
                        _ => crate::app::slideshow::MotionEffect::Smart,
                    }
                } else {
                    crate::app::slideshow::MotionEffect::from_setting(&self.slideshow_motion)
                };
                let frame = crate::app::slideshow::transform(
                    base_image_rect,
                    image_viewport_rect,
                    motion_progress,
                    effect,
                    self.slideshow_motion_strength,
                    false,
                );
                image_rect = frame.rect;
                if motion_progress < 1.0 {
                    ctx.request_repaint_after(std::time::Duration::from_millis(16));
                }
            }

            // The source is captured by the navigation action rather than inferred
            // from whether slideshow playback happens to be enabled right now.
            if self.navigation_transition_from_slideshow {
                if let (Some(previous), Some(started)) = (
                    self.slideshow_previous_texture.clone(),
                    self.slideshow_transition_started,
                ) && previous.id() != texture_id
                {
                    let transition = crate::app::transition::resolved_transition_with_exclusions(
                        &self.slideshow_transition,
                        self.current_index,
                        &settings.slideshow_transition_exclusions,
                    );
                    let duration = std::time::Duration::from_millis(
                        settings.slideshow_transition_duration_ms.clamp(50, 2000),
                    );
                    let elapsed = started.elapsed();
                    if elapsed < duration {
                        let t = (elapsed.as_secs_f32() / duration.as_secs_f32()).clamp(0.0, 1.0);
                        let old_size = previous.resolution_vec2();
                        let old_scale = (image_fit_rect.width() / old_size.x.max(1.0))
                            .min(image_fit_rect.height() / old_size.y.max(1.0));
                        let old_rect = self.slideshow_previous_rect.unwrap_or_else(|| {
                            egui::Rect::from_center_size(
                                image_fit_rect.center(),
                                old_size * old_scale,
                            )
                        });
                        transition_frame = Some((
                            previous,
                            old_rect,
                            transition,
                            t,
                            settings.slideshow_transition_direction.clone(),
                            settings.slideshow_transition_dither_direction.clone(),
                            settings.slideshow_transition_glitch_strength,
                            settings.slideshow_transition_block_size,
                            settings.slideshow_transition_dither_size,
                            settings.slideshow_transition_dialup_kbps,
                            self.current_index as u64,
                            self.navigation_transition_forward,
                        ));
                        ctx.request_repaint_after(std::time::Duration::from_millis(16));
                    } else {
                        self.slideshow_previous_texture = None;
                        self.slideshow_previous_rect = None;
                        self.slideshow_transition_started = None;
                        self.navigation_transition_from_slideshow = false;
                    }
                } else if self.slideshow_previous_texture.is_none() {
                    self.navigation_transition_from_slideshow = false;
                }
            } else if let (Some(previous), Some(started)) = (
                self.main_view_previous_texture.clone(),
                self.main_view_transition_started,
            ) && previous.id() != texture_id
            {
                let transition = crate::app::transition::resolved_transition_with_exclusions(
                    &self.main_view_transition,
                    self.current_index,
                    &settings.main_view_transition_exclusions,
                );
                let duration = std::time::Duration::from_millis(
                    settings.main_view_transition_duration_ms.clamp(50, 2000),
                );
                let elapsed = started.elapsed();
                if elapsed < duration {
                    let t = (elapsed.as_secs_f32() / duration.as_secs_f32()).clamp(0.0, 1.0);
                    let old_size = previous.resolution_vec2();
                    let old_scale = (image_fit_rect.width() / old_size.x.max(1.0))
                        .min(image_fit_rect.height() / old_size.y.max(1.0));
                    let old_rect = self.main_view_previous_rect.unwrap_or_else(|| {
                        egui::Rect::from_center_size(image_fit_rect.center(), old_size * old_scale)
                    });
                    transition_frame = Some((
                        previous,
                        old_rect,
                        transition,
                        t,
                        settings.main_view_transition_direction.clone(),
                        settings.main_view_transition_dither_direction.clone(),
                        settings.main_view_transition_glitch_strength,
                        settings.main_view_transition_block_size,
                        settings.main_view_transition_dither_size,
                        settings.main_view_transition_dialup_kbps,
                        self.current_index as u64,
                        self.navigation_transition_forward,
                    ));
                    ctx.request_repaint_after(std::time::Duration::from_millis(16));
                } else {
                    self.main_view_previous_texture = None;
                    self.main_view_previous_rect = None;
                    self.main_view_previous_texture_id = None;
                    self.main_view_transition_started = None;
                }
            }
            // Remember the incoming image's unshifted destination rectangle for
            // the next navigation event; the transition painter applies offsets
            // without changing the image's interaction geometry.
            self.image_rect = Some(image_rect);
            let response = ui.allocate_rect(available_rect, egui::Sense::click_and_drag());

            // A panned image may extend beyond its intended viewport. Clip the
            // image painter to the fitted viewport so it can never paint over
            // the workspace tabs or surrounding application controls.
            let painter = ui.painter().with_clip_rect(image_clip_rect);
            let tricks_time = ctx.input(|i| i.time);
            let dialup_transition_active = transition_frame
                .as_ref()
                .is_some_and(|(_, _, effect, _, _, _, _, _, _, _, _, _)| *effect == "dial-up");
            // Dial-up is now an explicit navigation transition choice. Keep the
            // checkerboard visible for all other effects and preserve its setting.
            if settings.show_alpha_checkerboard
                && !self.slideshow_enabled
                && !dialup_transition_active
            {
                paint_checkerboard(
                    &painter,
                    image_rect,
                    settings.alpha_checkerboard_size,
                    settings.alpha_checkerboard_brightness,
                    style.visuals.dark_mode,
                );
            }
            if !settings.tricks_snow_above_image {
                self.paint_tricks_snow(&painter, available_rect, &settings, tricks_time);
            }
            // Vector view only applies to the untouched document at rest: not
            // to edited pixels, Inspect output, transitions, or slideshow motion.
            let shows_source_bitmap = !self.inspect_mode
                && !self.slideshow_enabled
                && transition_frame.is_none()
                && self.texture_image_id.is_some()
                && self.texture_image_id == self.get_image_id(self.current_index);
            let vector_layer = if shows_source_bitmap {
                self.svg_vector_layer(ctx, texture_id, image_rect, image_clip_rect)
            } else {
                None
            };
            if let Some((
                previous,
                previous_rect,
                effect,
                progress,
                direction,
                dither_direction,
                glitch,
                block,
                dither,
                dialup,
                seed,
                forward,
            )) = transition_frame
            {
                crate::app::transition::paint_navigation_transition(
                    &painter,
                    &previous,
                    previous_rect,
                    &current_texture,
                    image_rect,
                    progress,
                    effect,
                    &direction,
                    forward,
                    &dither_direction,
                    glitch,
                    block,
                    dither,
                    dialup,
                    seed,
                    tricks_time,
                );
            } else {
                let (shown_id, shown_rect) = vector_layer.unwrap_or((texture_id, image_rect));
                painter.image(
                    shown_id,
                    shown_rect,
                    egui::Rect::from_min_size(egui::Pos2::ZERO, egui::Vec2::ONE),
                    egui::Color32::WHITE,
                );
            }

            // The base image is already drawable. Prepare and upload its mip
            // levels after the image command, sharing a strict per-frame budget
            // with any visible virtual tiles. Inspect textures are separate
            // derived resources and do not use this source-image mip state.
            let mipmap_state = if self.inspect_mode {
                self.inspect_mipmap_state.clone()
            } else {
                self.current_mipmap_state.clone()
            };
            if let Some(mipmap_state) = mipmap_state {
                super::super::texture_mipmap::append_mipmap_upload_callback(
                    &painter,
                    image_rect.intersect(painter.clip_rect()),
                    texture_id,
                    mipmap_state,
                    std::sync::Arc::clone(&self.mipmap_upload_budget),
                    ctx.clone(),
                );
            }

            // Front-layer particles and watermarks are painted after the photo but
            // before the foreground overlay UI. Clip them to the central image viewport.
            if settings.tricks_snow_above_image {
                self.paint_tricks_snow(&painter, available_rect, &settings, tricks_time);
            }
            self.paint_tricks_watermark(
                &painter,
                available_rect,
                &settings,
                tricks_time,
                style.visuals.text_color(),
            );
            if settings.tricks_snow_enabled
                || (settings.tricks_watermark_enabled && settings.tricks_watermark_mode == "bounce")
            {
                ctx.request_repaint_after(std::time::Duration::from_millis(16));
            }

            // Crop selection owns primary-button drags while editing. Other
            // mouse bindings remain available when the crop tool is inactive.
            if self.show_edit_menu && self.edit_session.is_some() {
                if self.crop_tool_active {
                    if self.perspective_tool_active {
                        self.handle_perspective_mouse_input(ctx, &response, image_rect);
                    } else {
                        self.handle_crop_mouse_input(ctx, &response, image_rect);
                    }
                } else {
                    self.handle_image_mouse_input(
                        ctx,
                        &response,
                        Some(image_rect),
                        Some(image_viewport_rect),
                    );
                }
                if self.crop_tool_active {
                    self.paint_crop_selection(ui.painter(), image_rect);
                }
            } else {
                self.handle_image_mouse_input(
                    ctx,
                    &response,
                    Some(image_rect),
                    Some(image_viewport_rect),
                );
            }
            self.show_main_view_context_menu(&response, image_rect, ctx);

            if self.is_loading()
                && (!crate::app::ui::uses_desktop_menu_bar(ctx)
                    || crate::app::ui::desktop_menu_bar_in_custom_titlebar(self, ctx))
            {
                let painter = ui.painter();
                let message = match self.loading_state {
                    LoadingState::LoadingFullGif => "Loading full GIF...",
                    LoadingState::VirtualTextureLoading => "Loading large image...",
                    _ => "Loading...",
                };
                Self::draw_loading_overlay(painter, available_rect, message);
            }
        });

        if let Some((entry, preset)) = self.popouts.take_pending_image_open() {
            self.open_entry_in_image_tab_with_after(entry, true, ctx, move |app, ctx| {
                if let Some(tab_id) = app
                    .workspace
                    .active_tab()
                    .filter(|tab| tab.kind == crate::app::workspace::WorkspaceTabKind::Image)
                    .map(|tab| tab.id)
                {
                    app.popouts.assign_preset(tab_id, preset, ctx);
                }
            });
        }
        if let Some(message) = self.popouts.take_status_message() {
            self.queue_status = Some(message);
        }
    }

    /// Allow the empty portion of the central view to move a window even while
    /// an image is indexing/loading and there is no image rectangle to pan.
    fn handle_background_window_drag(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let response = ui.interact(
            ui.max_rect(),
            ui.scope_id().with("main_view_background_drag"),
            egui::Sense::click_and_drag(),
        );
        self.handle_image_mouse_input(ctx, &response, None, None);
    }

    // New unified loading UI with optional progress and extreme ratio indicator
    fn render_loading_ui(
        &self,
        ui: &mut egui::Ui,
        message: &str,
        progress: Option<f32>,
        show_extreme_ratio: bool,
    ) {
        // A standalone desktop menu can host its loading indicator. When the
        // menu is embedded into the custom title bar, keep loading feedback in
        // the main image view instead of consuming the title's drag region.
        if crate::app::ui::uses_desktop_menu_bar(ui.ctx())
            && !crate::app::ui::desktop_menu_bar_in_custom_titlebar(self, ui.ctx())
        {
            return;
        }
        let available = ui.available_rect_before_wrap();
        let rect = Self::loading_content_rect(available);

        ui.allocate_rect(rect, egui::Sense::hover());

        let painter = ui.painter();

        painter.rect_filled(
            rect,
            crate::ui_theme::window_corner_radius(ui.ctx()),
            ui.style().visuals.panel_fill,
        );

        Self::draw_loading_content(
            painter,
            rect.center(),
            message,
            progress,
            show_extreme_ratio,
            ui.style(),
        );
    }

    fn draw_loading_content(
        painter: &egui::Painter,
        center: egui::Pos2,
        message: &str,
        progress: Option<f32>,
        show_extreme_ratio: bool,
        style: &egui::Style,
    ) {
        const SPINNER_SIZE: f32 = 22.0;
        //const TEXT_HEIGHT: f32 = 16.0;
        //const PROGRESS_HEIGHT: f32 = 16.0;

        let time = painter.ctx().input(|i| i.time);

        // -------------------------
        // Spinner
        // -------------------------

        let angle = (time * 3.0) as f32;
        let radius = SPINNER_SIZE * 0.28;
        let segments = 8;

        let spinner_center = egui::pos2(center.x - 76.0, center.y);

        for i in 0..segments {
            let angle_offset = (i as f32 / segments as f32) * std::f32::consts::TAU;

            let alpha = ((0.3 + 0.7 * ((time as f32 * 2.0 + angle_offset).sin() * 0.5 + 0.5))
                * 255.0) as u8;

            let x = spinner_center.x + radius * (angle + angle_offset).cos();

            let y = spinner_center.y + radius * (angle + angle_offset).sin();

            painter.circle_filled(
                egui::pos2(x, y),
                3.0,
                egui::Color32::from_rgba_premultiplied(100, 150, 255, alpha),
            );
        }

        // -------------------------
        // Message
        // -------------------------

        let font_id = egui::FontId::proportional(scaled_text_size(painter.ctx(), 12.0));
        let text_color = style.visuals.text_color();

        let galley = painter.layout(message.to_owned(), font_id, text_color, f32::INFINITY);

        let text_y = center.y - galley.rect.height() / 2.0;

        painter.galley(egui::pos2(center.x - 60.0, text_y), galley, text_color);

        // -------------------------
        // Progress bar
        // -------------------------

        if let Some(progress) = progress
            && progress > 0.0
        {
            let progress = progress.clamp(0.0, 1.0);

            let bar_rect = egui::Rect::from_center_size(
                egui::pos2(center.x + 24.0, center.y + 13.0),
                egui::vec2(112.0, 4.0),
            );

            let progress_radius = egui::CornerRadius::same(
                (bar_rect.height() * 0.5).round().clamp(0.0, u8::MAX as f32) as u8,
            );
            painter.rect_filled(
                bar_rect,
                progress_radius,
                style.visuals.widgets.noninteractive.bg_fill,
            );

            let fill_rect = egui::Rect::from_min_size(
                bar_rect.min,
                egui::vec2(bar_rect.width() * progress, bar_rect.height()),
            );

            painter.rect_filled(
                fill_rect,
                progress_radius,
                style.visuals.widgets.active.bg_fill,
            );

            // Percentage

            let percent = (progress * 100.0) as u32;

            let percent_galley = painter.layout(
                format!("{}%", percent),
                egui::FontId::proportional(scaled_text_size(painter.ctx(), 10.0)),
                text_color,
                f32::INFINITY,
            );

            painter.galley(
                egui::pos2(
                    center.x + 24.0 - percent_galley.rect.width() / 2.0,
                    bar_rect.max.y + 2.0,
                ),
                percent_galley,
                text_color,
            );

            // Extreme aspect ratio message

            if show_extreme_ratio {
                let galley = painter.layout(
                    "Extreme aspect ratio - showing at 1:1".to_string(),
                    egui::FontId::proportional(scaled_text_size(painter.ctx(), 12.0)),
                    text_color,
                    f32::INFINITY,
                );

                painter.galley(
                    egui::pos2(center.x - galley.rect.width() / 2.0, bar_rect.max.y + 12.0),
                    galley,
                    text_color,
                );
            }
        }
    }

    // loading...
    fn draw_loading_overlay(painter: &egui::Painter, rect: egui::Rect, message: &str) {
        let content_rect = Self::loading_content_rect(rect);
        let center = content_rect.center();

        let panel_fill = painter.ctx().global_style().visuals.panel_fill;
        let semi_transparent = panel_fill.linear_multiply(0.85);

        painter.rect_filled(
            content_rect,
            crate::ui_theme::window_corner_radius(painter.ctx()),
            semi_transparent,
        );

        Self::draw_loading_content(
            painter,
            center,
            message,
            None,
            false,
            &painter.ctx().global_style(),
        );
    }

    fn loading_content_rect(rect: egui::Rect) -> egui::Rect {
        const CONTENT_WIDTH: f32 = 190.0;
        const CONTENT_HEIGHT: f32 = 48.0;
        let margin = egui::vec2(12.0, 12.0);
        let pos = egui::pos2(
            rect.right() - margin.x - CONTENT_WIDTH / 2.0,
            rect.top() + margin.y + CONTENT_HEIGHT / 2.0,
        );
        egui::Rect::from_center_size(pos, egui::vec2(CONTENT_WIDTH, CONTENT_HEIGHT))
    }
}

fn paint_checkerboard(
    painter: &egui::Painter,
    rect: egui::Rect,
    cell: f32,
    brightness: f32,
    dark: bool,
) {
    // Zooming can make the image rect much larger than the visible viewport.
    // Clip before iterating so we only paint checker tiles the user can see.
    let rect = rect.intersect(painter.clip_rect());
    if !rect.is_positive() {
        return;
    }
    let cell = cell.clamp(8.0, 64.0);
    let brightness = brightness.clamp(0.25, 1.5);
    let tone = |base: f32| (base * brightness).clamp(0.0, 255.0) as u8;
    let a = if dark {
        egui::Color32::from_gray(tone(45.0))
    } else {
        egui::Color32::from_gray(tone(210.0))
    };
    let b = if dark {
        egui::Color32::from_gray(tone(65.0))
    } else {
        egui::Color32::from_gray(tone(240.0))
    };
    let x0 = (rect.left() / cell).floor() as i32;
    let y0 = (rect.top() / cell).floor() as i32;
    let x1 = (rect.right() / cell).ceil() as i32;
    let y1 = (rect.bottom() / cell).ceil() as i32;
    for y in y0..y1 {
        for x in x0..x1 {
            let tile = egui::Rect::from_min_max(
                egui::pos2(x as f32 * cell, y as f32 * cell).max(rect.min),
                egui::pos2((x + 1) as f32 * cell, (y + 1) as f32 * cell).min(rect.max),
            );
            if tile.is_positive() {
                painter.rect_filled(tile, 0.0, if (x + y) % 2 == 0 { a } else { b });
            }
        }
    }
}

/// Where the main view last placed fitted images, for input handling.
pub(crate) fn image_fit_rect_id() -> egui::Id {
    egui::Id::unique("main_view_image_fit_rect")
}

/// Shrink `viewport` so it stays `reserve` points (top, right, bottom, left)
/// away from the edges of `available`. Padding that already covers the reserve
/// is not doubled.
fn overlay_clear_rect(
    available: egui::Rect,
    viewport: egui::Rect,
    [top, right, bottom, left]: [f32; 4],
) -> egui::Rect {
    // Very small views keep at least half of each dimension for the image.
    let limit = available.size().max(egui::Vec2::ZERO) * 0.25;
    let mut rect = viewport;
    rect.min.x = rect.min.x.max(available.left() + left.min(limit.x));
    rect.max.x = rect.max.x.min(available.right() - right.min(limit.x));
    rect.min.y = rect.min.y.max(available.top() + top.min(limit.y));
    rect.max.y = rect.max.y.min(available.bottom() - bottom.min(limit.y));
    rect
}

/// Apply the user's image-edge padding independently of the floating navigation
/// controls. The toolbar is a foreground overlay, so the image viewport must not
/// grow or shrink when switching between fit and manual zoom.
fn fitted_image_viewport_rect(
    available: egui::Rect,
    ctx: &egui::Context,
    settings: &crate::settings::AppSettings,
    zoom: f32,
) -> egui::Rect {
    let (theme_id, theme_default, fit_mode) =
        crate::app::settings_menu::viewing::theme_viewport_geometry(ctx);
    let mut padding =
        crate::app::settings_menu::viewing::effective_padding(settings, &theme_id, theme_default);
    if settings.fit_window_to_image {
        // `none` removes padding only at the 1x fitted image size. Once the
        // user zooms manually, retain their selected padding as before.
        padding = crate::app::settings_menu::viewing::apply_fit_window_padding(
            padding,
            fit_mode,
            (zoom - 1.0).abs() < 0.001,
        );
    }

    let max_horizontal = (available.width() - 1.0).max(0.0) * 0.5;
    let max_vertical = (available.height() - 1.0).max(0.0) * 0.5;
    let horizontal_total = padding[1] + padding[3];
    let vertical_total = padding[0] + padding[2];
    if horizontal_total > max_horizontal * 2.0 && horizontal_total > 0.0 {
        let scale = (max_horizontal * 2.0) / horizontal_total;
        padding[1] *= scale;
        padding[3] *= scale;
    }
    if vertical_total > max_vertical * 2.0 && vertical_total > 0.0 {
        let scale = (max_vertical * 2.0) / vertical_total;
        padding[0] *= scale;
        padding[2] *= scale;
    }

    egui::Rect::from_min_max(
        egui::pos2(available.left() + padding[3], available.top() + padding[0]),
        egui::pos2(
            available.right() - padding[1],
            available.bottom() - padding[2],
        ),
    )
}

#[cfg(test)]
mod overlay_clear_rect_tests {
    use super::*;

    fn rect(top: f32, bottom: f32) -> egui::Rect {
        egui::Rect::from_min_max(egui::pos2(0.0, top), egui::pos2(800.0, bottom))
    }

    #[test]
    fn reserve_includes_existing_padding_instead_of_adding_to_it() {
        let fit = overlay_clear_rect(rect(30.0, 630.0), rect(38.0, 622.0), [0.0, 0.0, 60.0, 0.0]);
        assert_eq!(fit, rect(38.0, 570.0));
        let fit = overlay_clear_rect(rect(30.0, 630.0), rect(38.0, 622.0), [60.0, 0.0, 0.0, 0.0]);
        assert_eq!(fit, rect(90.0, 622.0));
    }

    #[test]
    fn side_buttons_get_room_on_both_sides() {
        let fit = overlay_clear_rect(rect(0.0, 600.0), rect(0.0, 600.0), [0.0, 32.0, 0.0, 32.0]);
        assert_eq!(fit.x_range(), egui::Rangef::new(32.0, 768.0));
        assert_eq!(fit.y_range(), egui::Rangef::new(0.0, 600.0));
    }

    #[test]
    fn short_views_keep_room_for_the_image() {
        let fit = overlay_clear_rect(rect(0.0, 100.0), rect(0.0, 100.0), [0.0, 0.0, 60.0, 0.0]);
        assert_eq!(fit, rect(0.0, 75.0));
    }
}
