use crate::app::constants::BTN_GSIZE;
use crate::app::types::ViewerApp;
use crate::app::ui::toolbar_frame;
use crate::app::ui::{SvgIcon, paint_svg_icon};
use crate::input::shortcuts::ViewerCommand;
use crate::ui_theme::scaled_text_size;
use eframe::egui;

const MENU_OFFSET: f32 = 8.0;

impl ViewerApp {
    /// Frequently used actions use the exact same row renderer as the rest of
    /// the hamburger menu. This keeps hit targets, hover surfaces, borders,
    /// icon alignment and typography consistent.
    fn top_content(&mut self, ctx: &egui::Context, ui: &mut egui::Ui) {
        let can_share = !self.is_home_surface_active()
            && self.image_entries.get(self.current_index).is_some();
        if Self::hamburger_menu_item(
            ui,
            SvgIcon::ContextShare,
            "Share current image",
            can_share,
            if can_share { "Share current image" } else { "No image to share" },
        ) {
            self.share_current_image();
            self.hamburger_menu_open = false;
        }

        let (zoom_icon, zoom_label, zoom_tooltip, zoom_command) = if self.b_zoom_used {
            (SvgIcon::Fit, "Fit to window", "Fit image to window", ViewerCommand::MakeFit)
        } else {
            (SvgIcon::OneToOne, "Make 1:1", "Show image at 100%", ViewerCommand::ResetZoom)
        };
        if Self::hamburger_menu_item(ui, zoom_icon, zoom_label, true, zoom_tooltip) {
            self.handle_command(ctx, zoom_command);
        }

        if Self::hamburger_menu_item(
            ui,
            SvgIcon::Fullscreen,
            "Toggle fullscreen",
            true,
            "Toggle fullscreen",
        ) {
            self.toggle_fullscreen(ctx);
            self.hamburger_menu_open = false;
        }

        let (pin_icon, pin_label, pin_tooltip) = if self.window_always_on_top {
            (SvgIcon::Unpin, "Unpin window", "Remove window from top")
        } else {
            (SvgIcon::Pin, "Pin window to top", "Keep window above other windows")
        };
        if Self::hamburger_menu_item(ui, pin_icon, pin_label, true, pin_tooltip) {
            self.window_always_on_top = !self.window_always_on_top;
            let level = if self.window_always_on_top {
                egui::WindowLevel::AlwaysOnTop
            } else {
                egui::WindowLevel::Normal
            };
            ctx.send_viewport_cmd(egui::ViewportCommand::WindowLevel(level));
        }

        self.hamburger_home_button(ui);
    }

    ///settings and help
    fn bot_content(&mut self, ctx: &egui::Context, ui: &mut egui::Ui) {
        // Keep these two frequently used destinations side-by-side.
        // They use half-width hit targets rather than the full-row helper,
        // so their hover regions cannot overlap or spill out of the menu.
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            let item_width = ((ui.available_width() - 4.0) * 0.5).max(1.0);
            if Self::hamburger_menu_item_sized(
                ui,
                SvgIcon::Settings,
                "Settings",
                true,
                "Application settings",
                item_width,
                28.0,
            ) {
                crate::app::ui::toggle_settings_menu(self, ctx);
                self.hamburger_menu_open = false;
            }
            if Self::hamburger_menu_item_sized(
                ui,
                SvgIcon::Help,
                "Help & About",
                true,
                "Keyboard shortcuts, features, and about",
                item_width,
                28.0,
            ) {
                self.toggle_help_menu(ctx);
                self.hamburger_menu_open = false;
            }
        });
    }

    ///Contetn of hamburger menu
    fn content(&mut self, ctx: &egui::Context, ui: &mut egui::Ui) {
        ui.set_min_width(220.0);
        ui.set_max_width(240.0);
        ui.spacing_mut().item_spacing.y = 2.0;

        self.top_content(ctx, ui);
        ui.separator();

        self.hamburger_open_file_button(ctx, ui);
        self.hamburger_open_folder_button(ctx, ui);
        self.hamburger_open_folder_recursive_button(ctx, ui);
        self.hamburger_compare_button(ui);
        self.hamburger_open_with_button(ctx, ui);
        self.hamburger_locate_in_file_manager_button(ctx, ui);
        ui.separator();

        self.hamburger_masonry_buttons(ui);
        ui.separator();

        //self.hamburger_sidebar_toggle_button(ctx, ui);
        self.hamburger_inspect_button(ctx, ui);
        self.hamburger_wrap_window_button(ctx, ui);
        self.hamburger_edit_image_button(ctx, ui);
        self.hamburger_delete_image_button(ctx, ui);
        self.hamburger_raw_develop_button(ui);

        // ---- Loading indicator (only when loading) with it's own separator ----
        self.hamburger_loading_indicator(ctx, ui);
        ui.separator();

        self.bot_content(ctx, ui);
        ui.separator();

        self.hamburger_exit_button(ctx, ui);
    }

    /// Render the application menu button. The sidebar drawer is a separate
    /// window-edge affordance and is intentionally not repeated in this toolbar.
    pub fn render_hamburger_ui(&mut self, ui: &mut egui::Ui) {
        let uses_bevel = crate::ui_theme::button_uses_bevel(ui.ctx());
        let comfortable_density = crate::ui_theme::active_theme_paint_tokens(ui.ctx())
            .is_some_and(|tokens| tokens.density == crate::ui_theme::external::ThemeDensity::Comfortable);
        let button_width = BTN_GSIZE * if comfortable_density { 1.5 } else { 1.4 };
        let btnsize = egui::vec2(button_width, BTN_GSIZE);
        // A blank button provides the normal egui hit target and visual states;
        // its appearance comes from an editable, theme-tinted SVG asset.
        let button = ui
            .add(
                egui::Button::new(egui::RichText::new(""))
                    .min_size(btnsize),
            )
            .on_hover_text("Menu");
        if uses_bevel && !button.hovered() {
            crate::ui_theme::paint_theme_bevel(
                ui,
                button.rect,
                button.is_pointer_button_down_on(),
            );
        }

        let icon_rect = egui::Rect::from_center_size(button.rect.center(), btnsize);
        let tint = if button.hovered() {
            ui.visuals().widgets.hovered.fg_stroke.color
        } else {
            ui.visuals().text_color()
        };
        paint_svg_icon(ui, icon_rect, SvgIcon::Hamburger, tint);

        self.hamburger_button_rect = Some(button.rect);
        if button.clicked() {
            self.hamburger_menu_open = !self.hamburger_menu_open;
        }
    }

    pub fn render_hamburger_menu_ui(&mut self, ctx: &egui::Context, ui: &mut egui::Ui) {
        if !self.hamburger_menu_open {
            return;
        }

        toolbar_frame(ctx).show(ui, |ui| {
            // Hamburger/popup actions sit over arbitrary photographs, so their
            // surfaces are intentionally almost opaque when glass is enabled.
            // With glass disabled, preserve the selected theme's original opaque palette.
            if crate::ui_theme::os_background_blur_enabled(ctx) {
                let style = ui.style_mut();
                let visuals = &mut style.visuals;
                visuals.window_fill = crate::ui_theme::with_alpha(visuals.window_fill, 250);
                visuals.extreme_bg_color =
                    crate::ui_theme::with_alpha(visuals.extreme_bg_color, 250);
                visuals.text_edit_bg_color = Some(crate::ui_theme::with_alpha(
                    visuals.text_edit_bg_color(),
                    250,
                ));
                visuals.widgets.inactive.bg_fill =
                    crate::ui_theme::with_alpha(visuals.widgets.inactive.bg_fill, 246);
                visuals.widgets.hovered.bg_fill =
                    crate::ui_theme::with_alpha(visuals.widgets.hovered.bg_fill, 248);
                visuals.widgets.active.bg_fill =
                    crate::ui_theme::with_alpha(visuals.widgets.active.bg_fill, 250);
                visuals.widgets.open.bg_fill =
                    crate::ui_theme::with_alpha(visuals.widgets.open.bg_fill, 248);
            }

            ui.vertical(|ui| self.content(ctx, ui)); // all content goes here
        });

        // Close the menu when clicking outside of it.
        let menu_rect = ui.min_rect();

        ctx.input(|input| {
            if let Some(pointer_pos) = input.pointer.interact_pos()
                && input.pointer.any_pressed()
            {
                let hamburger_rect = self.hamburger_button_rect.unwrap_or_else(|| {
                    egui::Rect::from_min_size(
                        egui::pos2(MENU_OFFSET, MENU_OFFSET),
                        egui::vec2(BTN_GSIZE, BTN_GSIZE),
                    )
                });

                if !menu_rect.contains(pointer_pos) && !hamburger_rect.contains(pointer_pos) {
                    self.hamburger_menu_open = false;
                }
            }
        });
    }

    fn hamburger_menu_item(
        ui: &mut egui::Ui,
        icon: SvgIcon,
        label: &str,
        enabled: bool,
        tooltip: &str,
    ) -> bool {
        let width = ui.available_width().max(1.0).min(264.0);
        Self::hamburger_menu_item_sized(ui, icon, label, enabled, tooltip, width, 29.0)
    }

    fn hamburger_menu_item_sized(
        ui: &mut egui::Ui,
        icon: SvgIcon,
        label: &str,
        enabled: bool,
        tooltip: &str,
        width: f32,
        height: f32,
    ) -> bool {
        let (rect, response) = ui.allocate_exact_size(
            egui::vec2(width.max(1.0), height.max(24.0)),
            if enabled {
                egui::Sense::click()
            } else {
                egui::Sense::hover()
            },
        );

        // Draw the hover/pressed surface ourselves. The hitbox and row geometry
        // are identical in every state, and the hover border is painted inside
        // the allocated rectangle rather than changing widget dimensions.
        let visuals = if response.is_pointer_button_down_on() {
            &ui.visuals().widgets.active
        } else if response.hovered() {
            &ui.visuals().widgets.hovered
        } else if enabled {
            &ui.visuals().widgets.inactive
        } else {
            &ui.visuals().widgets.noninteractive
        };
        if response.hovered() || response.is_pointer_button_down_on() {
            let fill = if visuals.bg_fill == egui::Color32::TRANSPARENT {
                crate::ui_theme::with_alpha(ui.visuals().selection.bg_fill, 72)
            } else {
                visuals.bg_fill
            };
            let corner_radius = crate::ui_theme::widget_corner_radius(ui.ctx());
            ui.painter().rect_filled(rect, corner_radius, fill);
            let stroke = if visuals.bg_stroke.width > 0.0 {
                visuals.bg_stroke
            } else {
                ui.visuals().selection.stroke
            };
            ui.painter().rect_stroke(
                rect,
                corner_radius,
                egui::Stroke::new(0.8, stroke.color),
                egui::StrokeKind::Inside,
            );
        }

        let icon_size = if height < 29.0 { 15.0 } else { 17.0 };
        let icon_rect = egui::Rect::from_center_size(
            egui::pos2(rect.left() + 17.0, rect.center().y),
            egui::vec2(icon_size, icon_size),
        );
        let tint = if enabled {
            ui.visuals().text_color()
        } else {
            ui.visuals().weak_text_color()
        };
        paint_svg_icon(ui, icon_rect, icon, tint);
        ui.painter().text(
            egui::pos2(icon_rect.right() + 9.0, rect.center().y),
            egui::Align2::LEFT_CENTER,
            label,
            egui::FontId::proportional(scaled_text_size(
                ui.ctx(),
                if height < 29.0 { 12.0 } else { 13.5 },
            )),
            tint,
        );
        response.on_hover_text(tooltip).clicked()
    }

    fn hamburger_open_file_button(&mut self, ctx: &egui::Context, ui: &mut egui::Ui) {
        if Self::hamburger_menu_item(
            ui,
            SvgIcon::OpenFile,
            "Open File…",
            true,
            "Load an image or archive",
        ) {
            self.handle_command(ctx, ViewerCommand::OpenFile);
            self.hamburger_menu_open = false;
        }
    }

    fn hamburger_open_folder_button(&mut self, ctx: &egui::Context, ui: &mut egui::Ui) {
        if Self::hamburger_menu_item(
            ui,
            SvgIcon::OpenFolder,
            "Open Folder…",
            true,
            "Open a folder of images",
        ) {
            self.handle_command(ctx, ViewerCommand::OpenFolder);
            self.hamburger_menu_open = false;
        }
    }

    fn hamburger_open_folder_recursive_button(&mut self, _ctx: &egui::Context, ui: &mut egui::Ui) {
        if Self::hamburger_menu_item(
            ui,
            SvgIcon::FolderTree,
            "Open Folder + Subfolders…",
            true,
            "Include supported images from nested folders",
        ) {
            self.open_folder_recursively_dialog();
            self.hamburger_menu_open = false;
        }
    }

    fn hamburger_home_button(&mut self, ui: &mut egui::Ui) {
        if Self::hamburger_menu_item(
            ui,
            SvgIcon::Home,
            "",
            true,
            "Show Home in the primary Viewer",
        ) {
            self.open_home_page();
            self.hamburger_menu_open = false;
        }
    }

    fn hamburger_masonry_buttons(&mut self, ui: &mut egui::Ui) {
        let entries_enabled = !self.image_entries.is_empty();
        if Self::hamburger_menu_item(
            ui,
            SvgIcon::Masonry,
            "Current entries",
            entries_enabled,
            "Open Masonry for current entries",
        ) {
            self.open_local_masonry();
            self.hamburger_menu_open = false;
        }
        let folder_enabled = self.current_directory.is_some();
        if Self::hamburger_menu_item(
            ui,
            SvgIcon::MasonryFolder,
            "Current folder",
            folder_enabled,
            "Open Folder Masonry",
        ) {
            self.open_folder_masonry();
            self.hamburger_menu_open = false;
        }
    }

    fn hamburger_raw_develop_button(&mut self, ui: &mut egui::Ui) {
        let current_is_raw = self
            .image_entries
            .get(self.current_index)
            .is_some_and(|entry| {
                let name = match entry {
                    crate::imaging::entry::ImageEntry::File(path) => path.as_path(),
                    crate::imaging::entry::ImageEntry::Zip(item) => {
                        std::path::Path::new(&item.name)
                    }
                    crate::imaging::entry::ImageEntry::S7z(item) => {
                        std::path::Path::new(&item.name)
                    }
                    crate::imaging::entry::ImageEntry::Rar(item) => {
                        std::path::Path::new(&item.name)
                    }
                };
                name.extension()
                    .and_then(|extension| extension.to_str())
                    .and_then(crate::imaging::core::ImageFormat::from_extension)
                    == Some(crate::imaging::core::ImageFormat::CameraRaw)
            });
        if !current_is_raw {
            return;
        }
        let label = if self.showing_raw_developed {
            "RAW developed (full resolution)"
        } else {
            "View RAW (full quality)"
        };
        if Self::hamburger_menu_item(
            ui,
            SvgIcon::Raw,
            label,
            !self.showing_raw_developed && !self.is_loading(),
            "Develop the original RAW sensor data",
        ) {
            self.load_current_image_as_raw();
            self.hamburger_menu_open = false;
        }
    }

    fn hamburger_compare_button(&mut self, ui: &mut egui::Ui) {
        if Self::hamburger_menu_item(
            ui,
            SvgIcon::ContextCompare,
            "Compare Images…",
            true,
            "Compare images side by side or in rows",
        ) {
            let entries = if self.is_home_surface_active() {
                Vec::new()
            } else {
                self.image_entries
                    .get(self.current_index)
                    .cloned()
                    .into_iter()
                    .collect()
            };
            self.open_compare_workspace(entries);
            self.hamburger_menu_open = false;
        }
    }

    fn hamburger_open_with_button(&mut self, _ctx: &egui::Context, ui: &mut egui::Ui) {
        let path = self.current_image_path.clone();
        let enabled =
            !self.is_home_surface_active() && path.as_ref().is_some_and(|path| path.is_file());
        if Self::hamburger_menu_item(
            ui,
            SvgIcon::ContextOpenWith,
            "Open With…",
            enabled,
            "Choose an application using the operating system",
        ) {
            if let Some(path) = path
                && let Err(error) = super::super::external_open::open_with(&path)
            {
                self.queue_status = Some(format!("Could not open external application: {error}"));
            }
            self.hamburger_menu_open = false;
        }
    }

    fn hamburger_locate_in_file_manager_button(&mut self, _ctx: &egui::Context, ui: &mut egui::Ui) {
        let path = self.current_image_path.clone();
        let enabled =
            !self.is_home_surface_active() && path.as_ref().is_some_and(|path| path.is_file());
        if Self::hamburger_menu_item(
            ui,
            SvgIcon::ContextLocate,
            "Locate in File Manager",
            enabled,
            "Reveal the current image in the file manager",
        ) {
            if let Some(path) = path
                && let Err(error) = super::super::external_open::reveal_in_file_manager(&path)
            {
                self.queue_status = Some(format!("Could not locate file: {error}"));
            }
            self.hamburger_menu_open = false;
        }
    }

    fn hamburger_wrap_window_button(&mut self, ctx: &egui::Context, ui: &mut egui::Ui) {
        let enabled = !self.is_home_surface_active() && !self.image_entries.is_empty();
        if Self::hamburger_menu_item(
            ui,
            SvgIcon::Wrap,
            "Wrap Window Around Image",
            enabled,
            "Resize the window around the current image · Ctrl+Alt+W",
        ) {
            self.handle_command(ctx, ViewerCommand::WrapWindowToImage);
            self.hamburger_menu_open = false;
        }
    }

    fn hamburger_edit_image_button(&mut self, ctx: &egui::Context, ui: &mut egui::Ui) {
        let can_edit = !self.is_home_surface_active() && !self.image_entries.is_empty();
        let label = if self.show_edit_menu {
            "Exit Edit Mode"
        } else if self.edit_session.is_some() {
            "Resume Edit Mode"
        } else {
            "Edit Image"
        };
        if Self::hamburger_menu_item(
            ui,
            SvgIcon::ContextEdit,
            label,
            can_edit,
            "Edit the current image",
        ) {
            self.start_editing(ctx);
            self.hamburger_menu_open = false;
        }
    }

    fn hamburger_delete_image_button(&mut self, _ctx: &egui::Context, ui: &mut egui::Ui) {
        let can_delete = !self.is_home_surface_active()
            && matches!(
                self.image_entries.get(self.current_index),
                Some(crate::imaging::entry::ImageEntry::File(_))
            );
        if Self::hamburger_menu_item(
            ui,
            SvgIcon::ContextDelete,
            "Delete Image…",
            can_delete,
            "Move the current image to the system Trash/Recycle Bin",
        ) {
            self.show_delete_confirmation = true;
            self.hamburger_menu_open = false;
        }
    }

    fn hamburger_inspect_button(&mut self, ctx: &egui::Context, ui: &mut egui::Ui) {
        let enabled = !self.is_home_surface_active() && !self.image_entries.is_empty();
        if Self::hamburger_menu_item(
            ui,
            SvgIcon::Inspect,
            "Inspect Channels",
            enabled,
            "Show or hide individual color and alpha channels",
        ) {
            self.toggle_inspect_mode(ctx);
            self.hamburger_menu_open = false;
        }
    }

    fn hamburger_loading_indicator(&mut self, _ctx: &egui::Context, ui: &mut egui::Ui) {
        if !self.is_loading() {
            return;
        }
        ui.separator();
        ui.horizontal(|ui| {
            ui.add(egui::Spinner::new());
            ui.label(egui::RichText::new("Loading…").size(scaled_text_size(ui.ctx(), 12.0)));
        });
    }

    fn hamburger_exit_button(&mut self, ctx: &egui::Context, ui: &mut egui::Ui) {
        if Self::hamburger_menu_item(ui, SvgIcon::Exit, "Exit", true, "Close JPEG Viewer") {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
    }
}
