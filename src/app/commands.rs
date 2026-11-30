use super::types::ViewerApp;
use crate::input::shortcuts::ViewerCommand;
use eframe::egui;
use std::time::Instant;

impl ViewerApp {
    pub fn handle_command(&mut self, ctx: &egui::Context, command: ViewerCommand) {
        let is_navigation_command = matches!(
            command,
            ViewerCommand::NextImage
                | ViewerCommand::PreviousImage
                | ViewerCommand::JumpToFirst
                | ViewerCommand::JumpToLast
                | ViewerCommand::OpenFile
                | ViewerCommand::OpenFolder
                | ViewerCommand::OpenFolderTree
        );
        if is_navigation_command
            && self
                .edit_session
                .as_ref()
                .is_some_and(|session| session.dirty)
        {
            self.edit_status = Some(
                "Save or discard the unsaved working copy before navigating or opening another file."
                    .into(),
            );
            self.show_edit_menu = true;
            return;
        }
        if is_navigation_command && self.edit_session.is_some() {
            // A clean session can be dropped without user confirmation when
            // the viewer moves to another image.
            self.edit_session = None;
            self.show_edit_menu = false;
            self.crop_tool_active = false;
            self.crop_drag_start_image = None;
            self.crop_selection = None;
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
                self.zoom = 1.0;
                self.b_zoom_used = true;
            }
            ViewerCommand::MakeFit => {
                self.zoom_animation = None;
                self.b_fit_to_window = true;
                self.b_zoom_used = false;
            }
            ViewerCommand::WrapWindowToImage => {
                if !self.is_home_surface_active() && !self.image_entries.is_empty() {
                    self.request_wrap_window_around_image(ctx);
                }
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
