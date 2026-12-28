use super::types::ViewerApp;
use crate::input::shortcuts::ViewerCommand;
use eframe::egui;
use std::time::Instant;

impl ViewerApp {
    pub fn handle_command(&mut self, ctx: &egui::Context, command: ViewerCommand) {
        let opens_picker = matches!(
            command,
            ViewerCommand::OpenFile | ViewerCommand::OpenFolder | ViewerCommand::OpenFolderTree
        );
        if opens_picker
            && (self.confirm_pending_edit_change || self.confirm_overwrite_path.is_some())
        {
            return;
        }
        if opens_picker
            && self
                .edit_session
                .as_ref()
                .is_some_and(|session| session.dirty)
        {
            self.pending_edit_change = Some(Box::new(move |app, ctx| {
                app.handle_command(ctx, command);
            }));
            self.pending_edit_change_message =
                Some("Opening a file or folder will replace the current image collection.".into());
            self.confirm_pending_edit_change = true;
            self.confirm_discard_edits = false;
            self.slideshow_enabled = false;
            self.update_window_title(ctx);
            return;
        }

        match command {
            ViewerCommand::NextImage => {
                // Stop slideshow when manually navigating
                if self.slideshow_enabled {
                    self.slideshow_enabled = false;
                    self.update_window_title(ctx);
                }
                self.navigate_images(ctx, 1);
            }
            ViewerCommand::PreviousImage => {
                // Stop slideshow when manually navigating
                if self.slideshow_enabled {
                    self.slideshow_enabled = false;
                    self.update_window_title(ctx);
                }
                self.navigate_images(ctx, -1);
            }
            ViewerCommand::ZoomIn => {
                let from = self.zoom;
                self.view_transform_animation = None;
                self.pending_fit_animation = false;
                let base = self
                    .zoom_animation
                    .map(|(_, target, _, _)| target)
                    .unwrap_or(from);
                let step = self
                    .settings_manager
                    .get()
                    .zoom_step_keyboard
                    .clamp(1.05, 2.0);
                let target = (base * step).clamp(0.01, 10.0);
                self.zoom_animation = Some((from, target, Instant::now(), true));
                self.b_fit_to_window = false;
                self.b_zoom_used = true;
                ctx.request_repaint();
            }
            ViewerCommand::ZoomOut => {
                let from = self.zoom;
                self.view_transform_animation = None;
                self.pending_fit_animation = false;
                let base = self
                    .zoom_animation
                    .map(|(_, target, _, _)| target)
                    .unwrap_or(from);
                let step = self
                    .settings_manager
                    .get()
                    .zoom_step_keyboard
                    .clamp(1.05, 2.0);
                let target = (base / step).clamp(0.01, 10.0);
                self.zoom_animation = Some((from, target, Instant::now(), false));
                self.b_fit_to_window = false;
                self.b_zoom_used = true;
                ctx.request_repaint();
            }
            ViewerCommand::ResetZoom => {
                self.zoom_animation = None;
                self.pending_fit_animation = false;
                self.start_view_transform_animation(1.0, egui::Vec2::ZERO);
                self.b_fit_to_window = false;
                self.b_zoom_used = true;
                ctx.request_repaint();
            }
            ViewerCommand::MakeFit => {
                self.zoom_animation = None;
                self.view_transform_animation = None;
                self.pending_fit_animation =
                    !self.image_entries.is_empty() || self.virtual_texture.is_some();
                self.b_fit_to_window = true;
                self.b_zoom_used = false;
                ctx.request_repaint();
            }
            ViewerCommand::WrapWindowToImage => {
                if !self.is_home_surface_active() && !self.image_entries.is_empty() {
                    self.request_wrap_window_around_image(ctx);
                }
            }
            ViewerCommand::Print => {
                self.print_current_image(ctx);
            }
            ViewerCommand::OpenFile => {
                self.update_window_title(ctx);
                self.open_file_dialog();
            }
            ViewerCommand::OpenFolder => {
                self.update_window_title(ctx);
                self.open_folder_dialog();
            }
            ViewerCommand::OpenFolderTree => {
                self.update_window_title(ctx);
                self.open_folder_recursively_dialog();
            }
            ViewerCommand::ToggleFullscreen => {
                self.toggle_fullscreen(ctx);
                self.b_fit_to_window = false;
            }
            ViewerCommand::JumpToFirst => {
                if !self.image_entries.is_empty() {
                    // Stop slideshow when jumping
                    if self.slideshow_enabled {
                        self.slideshow_enabled = false;
                    }

                    self.navigate_to_index(ctx, 0);
                }
            }
            ViewerCommand::JumpToLast => {
                if !self.image_entries.is_empty() {
                    // Stop slideshow when jumping
                    if self.slideshow_enabled {
                        self.slideshow_enabled = false;
                    }

                    self.navigate_to_index(ctx, self.image_entries.len() - 1);
                }
            }
            ViewerCommand::ToggleGifPlay => {
                if let Some(gif) = &mut self.gif_animation {
                    gif.toggle_play();
                }
            }
            ViewerCommand::GifSpeedHalf => {
                if let Some(gif) = &mut self.gif_animation {
                    gif.set_speed(0.5);
                }
            }
            ViewerCommand::GifSpeedUp => {
                if let Some(gif) = &mut self.gif_animation {
                    gif.set_speed(2.0);
                }
            }
            ViewerCommand::GifSpeedReset => {
                if let Some(gif) = &mut self.gif_animation {
                    gif.set_speed(1.0);
                }
            }
            ViewerCommand::Settings => {
                crate::app::ui::toggle_settings_menu(self, ctx);
            }
            ViewerCommand::HelpWindow => {
                self.toggle_help_menu(ctx);
            }
            ViewerCommand::ToggleSlideshow => {
                self.toggle_slideshow();
                if self.slideshow_enabled {
                    // Reset timer when starting slideshow
                    self.slideshow_last_advance = Instant::now();
                }
                self.update_window_title(ctx);
            }
            ViewerCommand::SlideshowSpeedUp => {
                self.slideshow_speed_up();
            }
            ViewerCommand::SlideshowSpeedDown => {
                self.slideshow_speed_down();
            }
            ViewerCommand::CopyPath => {
                self.copy_path_to_clipboard();
            }
            ViewerCommand::CopyImage => {
                self.copy_image_to_clipboard();
            }
            ViewerCommand::ShowFileSidebar => {
                let sidebar_visible = self.settings_manager.get().show_file_sidebar;
                let _ = self
                    .settings_manager
                    .update(|settings| settings.show_file_sidebar = !sidebar_visible);
                self.hamburger_menu_open = false;
            }
            ViewerCommand::ToggleCompact => {
                self.toggle_compactui();
            }
        }
    }

    /// Start a smooth transition for explicit Fit and 1:1 commands. The
    /// interpolation uses smoothstep easing for both zoom and pan, unlike the
    /// directional keyboard zoom curve below.
    pub(crate) fn start_view_transform_animation(
        &mut self,
        target_zoom: f32,
        target_pan: egui::Vec2,
    ) {
        let target_zoom = target_zoom.max(0.000001);
        // Very long images keep the reading position across Fit, 1:1 and fill.
        let target_pan = self.keep_reading_position(target_zoom, target_pan);
        if (self.zoom - target_zoom).abs() <= 0.0001
            && (self.pan - target_pan).length_sq() <= 0.0001
        {
            self.zoom = target_zoom;
            self.pan = target_pan;
            self.view_transform_animation = None;
            return;
        }

        self.zoom_animation = None;
        self.view_transform_animation = Some(super::types::ViewTransformAnimation {
            from_zoom: self.zoom,
            to_zoom: target_zoom,
            from_pan_offset: self.pan * self.zoom,
            to_pan_offset: target_pan * target_zoom,
            started: Instant::now(),
            duration: std::time::Duration::from_millis(240),
        });
    }

    /// Advance the explicit Fit/1:1 zoom-and-pan transition.
    pub(crate) fn update_view_transform_animation(&mut self, ctx: &egui::Context) {
        let Some(animation) = self.view_transform_animation else {
            return;
        };
        let t = (animation.started.elapsed().as_secs_f32()
            / animation.duration.as_secs_f32().max(0.001))
        .clamp(0.0, 1.0);
        // Smoothstep has zero velocity at both ends, avoiding abrupt starts or stops.
        let eased = t * t * (3.0 - 2.0 * t);
        self.zoom = animation.from_zoom + (animation.to_zoom - animation.from_zoom) * eased;
        let pan_offset = animation.from_pan_offset
            + (animation.to_pan_offset - animation.from_pan_offset) * eased;
        self.pan = pan_offset / self.zoom.max(0.000001);

        if t >= 1.0 {
            self.zoom = animation.to_zoom;
            self.pan = animation.to_pan_offset / animation.to_zoom.max(0.000001);
            self.view_transform_animation = None;
        } else {
            ctx.request_repaint_after(std::time::Duration::from_millis(16));
        }
    }

    /// Advance keyboard/menu zoom with a short directional easing curve.
    /// Zoom-in accelerates (ease-in); zoom-out decelerates (ease-out).
    pub(crate) fn update_zoom_animation(&mut self, ctx: &egui::Context) {
        let Some((from, to, started, zooming_in)) = self.zoom_animation else {
            return;
        };
        let duration = std::time::Duration::from_millis(180);
        let t = (started.elapsed().as_secs_f32() / duration.as_secs_f32()).clamp(0.0, 1.0);
        let eased = if zooming_in {
            t * t * t
        } else {
            1.0 - (1.0 - t).powi(3)
        };
        self.zoom = from + (to - from) * eased;
        if t >= 1.0 {
            self.zoom = to;
            self.zoom_animation = None;
        } else {
            ctx.request_repaint_after(std::time::Duration::from_millis(16));
        }
    }
}
