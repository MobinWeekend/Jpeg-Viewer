//! Right-click menu for the empty area of the main view, with quick access to
//! the display settings people change while looking at pictures.
use crate::app::settings_menu::general::{apply_appearance_mode, reload_current_image_for_filter};
use crate::app::types::ViewerApp;
use crate::app::ui::{AppButton, AppMenu, SvgIcon};
use crate::input::shortcuts::ViewerCommand;
use eframe::egui;
use eframe::egui::containers::menu::SubMenuButton;

const MENU_WIDTH: f32 = 270.0;

// "Follow system" comes first, followed by black, four shades and white,
// running strictly from dark to light in one row.
const BACKGROUND_SWATCHES: [(&str, &str); 7] = [
    ("theme", "Follow system"),
    ("custom:#000000", "Black"),
    ("dark", "Dark"),
    ("custom:#555555", "Dark grey"),
    ("custom:#AAAAAA", "Light grey"),
    ("light", "Light"),
    ("custom:#FFFFFF", "White"),
];

impl ViewerApp {
    /// A secondary click on the picture opens the image menu. A click around it
    /// (or Shift + click anywhere, for when it fills the view) opens View options.
    pub(crate) fn show_main_view_context_menu(
        &mut self,
        response: &egui::Response,
        image_rect: egui::Rect,
        ctx: &egui::Context,
    ) {
        let id = response.id.with("main_view_menu_kind");
        if response.secondary_clicked() {
            let view_options = ctx.input(|input| input.modifiers.shift)
                || response
                    .interact_pointer_pos()
                    .is_some_and(|position| !image_rect.contains(position));
            ctx.data_mut(|data| data.insert_temp(id, view_options));
        }
        if !ctx.data(|data| data.get_temp::<bool>(id)).unwrap_or(false) {
            self.show_main_entry_context_menu(response, ctx);
            return;
        }
        // Toggles keep the menu open so their effect can be compared live.
        AppMenu::persistent_context_menu(response, |menu| {
            menu.set_min_width(MENU_WIDTH);
            menu.set_max_width(MENU_WIDTH);
            let max_height = (ctx.content_rect().height() - 40.0).max(160.0);
            egui::ScrollArea::vertical()
                .max_height(max_height)
                .show(menu, |ui| self.view_menu_contents(ui, ctx));
        });
    }

    /// The view commands as one evenly spaced row of icon buttons. Each name
    /// is shown as a tooltip and exposed to assistive technology.
    fn view_toolbar(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let slideshow = if self.slideshow_enabled {
            (SvgIcon::SlideshowPause, "Stop slideshow")
        } else {
            (SvgIcon::Slideshow, "Start slideshow")
        };
        // One button switches between fit and actual size.
        let zoom = if self.b_fit_to_window {
            (
                SvgIcon::OneToOne,
                "Actual size (100%)",
                ViewerCommand::ResetZoom,
            )
        } else {
            (SvgIcon::Fit, "Fit to window", ViewerCommand::MakeFit)
        };
        let actions = [
            (zoom.0, zoom.1, Some(zoom.2)),
            (
                SvgIcon::Fullscreen,
                "Toggle fullscreen",
                Some(ViewerCommand::ToggleFullscreen),
            ),
            (
                slideshow.0,
                slideshow.1,
                Some(ViewerCommand::ToggleSlideshow),
            ),
            (
                SvgIcon::Inspect,
                if self.inspect_mode {
                    "Close channel inspector"
                } else {
                    "Inspect channels"
                },
                None,
            ),
        ];
        ui.horizontal(|ui| {
            // The Open button plus the actions share the row equally.
            let count = actions.len() + 1;
            let gaps = ui.spacing().item_spacing.x * (count - 1) as f32;
            let width = ((ui.available_width() - gaps) / count as f32).max(1.0);
            self.open_menu_button(ui, ctx, egui::vec2(width, 34.0));
            for (icon, name, command) in actions {
                let button = AppButton::icon_only(icon, name)
                    .tooltip(name)
                    .selected(command.is_none() && self.inspect_mode);
                if ui.add_sized([width, 34.0], button).clicked() {
                    match command {
                        Some(command) => self.handle_command(ctx, command),
                        None => self.toggle_inspect_mode(ctx),
                    }
                    ui.close();
                }
            }
        });
    }

    /// The Open icon, with a submenu of everything that can be opened.
    fn open_menu_button(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, size: egui::Vec2) {
        let side = crate::ui_theme::scaled_text_size(ctx, 17.0);
        let button = match crate::app::ui::svg_icons::svg_icon_texture(ctx, SvgIcon::OpenFile) {
            Some(texture) => egui::Button::image(
                egui::Image::from_texture((texture.id(), egui::Vec2::splat(side)))
                    .fit_to_exact_size(egui::Vec2::splat(side)),
            )
            .image_tint_follows_text_color(true),
            None => egui::Button::new("Open"),
        };
        let (response, _) = SubMenuButton::from_button(button.min_size(size)).ui(ui, |ui| {
            if AppMenu::icon_item(ui, SvgIcon::OpenFile, "Open file…").clicked() {
                self.handle_command(ctx, ViewerCommand::OpenFile);
                ui.close();
            }
            if AppMenu::icon_item(ui, SvgIcon::OpenFolder, "Open folder…").clicked() {
                self.handle_command(ctx, ViewerCommand::OpenFolder);
                ui.close();
            }
            if AppMenu::icon_item(ui, SvgIcon::FolderTree, "Open folder + subfolders…").clicked()
            {
                self.open_folder_recursively_dialog();
                ui.close();
            }
            if AppMenu::icon_item(ui, SvgIcon::ContextQueue, "Open queue file…").clicked() {
                ui.close();
                self.open_queue_file_dialog(ctx);
            }
        });
        response.accessible_name("Open").on_hover_text("Open");
    }

    /// Pick a saved queue and show its images in the viewer.
    fn open_queue_file_dialog(&mut self, ctx: &egui::Context) {
        if self.slideshow_enabled {
            self.handle_command(ctx, ViewerCommand::ToggleSlideshow);
        }
        self.dialog_open = true;
        let path = rfd::FileDialog::new()
            .add_filter("JPEG Viewer queue", &["jvq", "txt"])
            .pick_file();
        self.dialog_open = false;
        if let Some(path) = path {
            self.open_queue_file(&path, ctx, false);
        }
    }

    fn view_menu_contents(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let settings = self.settings_manager.get().clone();

        ui.spacing_mut().item_spacing.y = 6.0;

        section_label(ui, "View");
        self.view_toolbar(ui, ctx);

        AppMenu::separator(ui);
        section_label(ui, "Background");
        let current = settings.main_view_background.as_str();
        // A preset gray highlights its own swatch, not "Custom color…".
        let custom = current.starts_with("custom:#")
            && !BACKGROUND_SWATCHES
                .iter()
                .any(|(value, _)| current.eq_ignore_ascii_case(value));
        let picker_id = egui::Id::unique("view_menu_color_picker");
        let mut picker_open = ui.data(|data| data.get_temp::<bool>(picker_id).unwrap_or(false));
        let mut background = current.to_owned();
        let mut follow_system = false;
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 0.0;
            let cell_width = ui.available_width() / BACKGROUND_SWATCHES.len() as f32;
            for (value, name) in BACKGROUND_SWATCHES {
                let selected = current.eq_ignore_ascii_case(value);
                if swatch(ui, cell_width, value, name, selected) {
                    background = value.to_owned();
                    follow_system = value == "theme";
                }
            }
        });
        if AppMenu::item_selected(ui, custom || picker_open, "Custom color…").clicked() {
            picker_open = !picker_open;
        }
        if picker_open {
            let mut color =
                crate::ui_theme::main_view_background_color(current, ui.visuals().dark_mode);
            if egui::color_picker::color_picker_color32(
                ui,
                &mut color,
                egui::color_picker::Alpha::Opaque,
            ) {
                background = format!(
                    "custom:#{:02X}{:02X}{:02X}",
                    color.r(),
                    color.g(),
                    color.b()
                );
            }
        }
        ui.data_mut(|data| data.insert_temp(picker_id, picker_open));
        if follow_system || background != current {
            if let Some(mode) = mode_for_background(&background)
                && self.settings_manager.get().theme_preference != mode
            {
                apply_appearance_mode(self, ctx, mode);
            }
            let _ = self
                .settings_manager
                .update(|value| value.main_view_background = background);
            ctx.request_repaint();
        }

        if crate::ui_theme::os_background_blur_enabled(ctx) {
            // With a see-through window the chosen color is mixed with whatever
            // is behind it, so offer the opacity right next to the colors.
            let mut percent =
                (crate::ui_theme::main_view_background_opacity(&settings, ctx) * 100.0).round();
            ui.horizontal(|ui| {
                ui.label(egui::RichText::new("Opacity").weak());
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.label(egui::RichText::new(format!("{percent:.0}%")).strong());
                });
            });
            let slider_changed = ui
                .scope(|ui| {
                    ui.spacing_mut().slider_width = ui.available_width().max(80.0);
                    let slider = egui::Slider::new(&mut percent, 15.0..=100.0)
                        .step_by(5.0)
                        .show_value(false);
                    ui.add(crate::ui_theme::BorderedSlider::new(slider))
                        .changed()
                })
                .inner;
            if slider_changed {
                let _ = self.settings_manager.update(|value| {
                    value.main_view_background_opacity = percent / 100.0;
                    value.main_view_background_opacity_preference_configured = true;
                });
                let updated = self.settings_manager.get().clone();
                crate::ui_theme::set_os_background_blur_preference(ctx, &updated);
                ctx.request_repaint();
            }
        }

        AppMenu::separator(ui);
        section_label(ui, "Image display");
        let mut checker = settings.show_alpha_checkerboard;
        if switch_row(ui, &mut checker, "Transparency checkerboard") {
            let _ = self
                .settings_manager
                .update(|value| value.show_alpha_checkerboard = checker);
        }
        if checker {
            let mut size = settings.alpha_checkerboard_size;
            if ui
                .add(
                    egui::Slider::new(&mut size, 12.0..=64.0)
                        .step_by(2.0)
                        .text("Size"),
                )
                .changed()
            {
                let _ = self
                    .settings_manager
                    .update(|value| value.alpha_checkerboard_size = size);
            }
        }

        section_label(ui, "Scaling");
        let mut filter = settings.texture_filter.clone();
        ui.horizontal(|ui| {
            let spacing = ui.spacing().item_spacing.x;
            let button_width = ((ui.available_width() - spacing * 2.0) / 3.0).max(48.0);
            for (value, label, help) in [
                (
                    "nearest",
                    "Sharp",
                    "Nearest-neighbour filtering; keeps pixel edges crisp.",
                ),
                (
                    "linear",
                    "Smooth",
                    "Linear filtering; smooth interpolation.",
                ),
                (
                    "mipmap",
                    "Best",
                    "Mipmap filtering; best for repeated downscaling.",
                ),
            ] {
                let selected = filter == value;
                if ui
                    .add_sized(
                        [button_width, 28.0],
                        egui::Button::new(label).selected(selected),
                    )
                    .on_hover_text(help)
                    .clicked()
                {
                    filter = value.to_owned();
                }
            }
        });
        if filter != settings.texture_filter {
            let _ = self
                .settings_manager
                .update(|value| value.texture_filter = filter);
            reload_current_image_for_filter(self, ctx);
        }

        AppMenu::separator(ui);
        section_label(ui, "Interface");
        ui.spacing_mut().item_spacing.y = 10.0;
        let mut metadata = crate::ui_theme::navigation_metadata_enabled(&settings, ctx);
        if switch_row(ui, &mut metadata, "Image info button") {
            let _ = self.settings_manager.update(|value| {
                value.navigation_ui_show_metadata = metadata;
                value.navigation_ui_show_metadata_preference_configured = true;
            });
            if !metadata {
                self.file_metadata_open = false;
            }
        }
        let mut counter = crate::ui_theme::navigation_image_counter_enabled(&settings, ctx);
        if switch_row(ui, &mut counter, "Image counter") {
            let _ = self.settings_manager.update(|value| {
                value.navigation_ui_show_image_counter = counter;
                value.navigation_ui_show_image_counter_preference_configured = true;
            });
        }
        let mut compact = self.compactui;
        if switch_row(ui, &mut compact, "Compact mode") {
            self.handle_command(ctx, ViewerCommand::ToggleCompact);
        }

        AppMenu::separator(ui);
        if AppMenu::icon_item(ui, SvgIcon::Settings, "All settings…").clicked() {
            self.handle_command(ctx, ViewerCommand::Settings);
            ui.close();
        }
    }
}

/// The appearance mode that suits a chosen background: light for bright colors,
/// dark for dark ones. "Follow system" hands the choice back to the system.
fn mode_for_background(background: &str) -> Option<&'static str> {
    if background == "theme" {
        return Some("system");
    }
    let color = crate::ui_theme::main_view_background_color(background, true);
    // Perceived brightness, weighted for how strongly the eye sees each primary.
    let brightness =
        0.299 * f32::from(color.r()) + 0.587 * f32::from(color.g()) + 0.114 * f32::from(color.b());
    Some(if brightness >= 128.0 { "light" } else { "dark" })
}

/// A setting row with its label at the left edge and its switch at the right.
/// Clicking either one toggles it.
fn switch_row(ui: &mut egui::Ui, value: &mut bool, label: &str) -> bool {
    ui.horizontal(|ui| {
        let mut changed = ui
            .add(egui::Label::new(label).sense(egui::Sense::click()))
            .clicked();
        if changed {
            *value = !*value;
        }
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            changed |= crate::ui_theme::switch(ui, value, "");
        });
        changed
    })
    .inner
}

fn section_label(ui: &mut egui::Ui, text: &str) {
    ui.label(egui::RichText::new(text).weak().small());
}

/// A round background-color choice. The default swatch follows the active theme.
fn swatch(ui: &mut egui::Ui, width: f32, value: &str, name: &str, selected: bool) -> bool {
    let (rect, response) = ui.allocate_exact_size(egui::vec2(width, 30.0), egui::Sense::click());
    response
        .widget_info(|| egui::WidgetInfo::selected(egui::Role::RadioButton, true, selected, name));
    let dark = ui.visuals().dark_mode;
    let color = crate::ui_theme::main_view_background_color(value, dark);
    let painter = ui.painter();
    painter.circle_filled(rect.center(), 10.0, color);
    let stroke = if selected {
        egui::Stroke::new(2.5, crate::ui_theme::main_accent_color(ui.ctx()))
    } else if response.hovered() {
        egui::Stroke::new(1.5, ui.visuals().strong_text_color())
    } else {
        egui::Stroke::new(1.0, ui.visuals().weak_text_color())
    };
    painter.circle_stroke(rect.center(), 11.5, stroke);
    response.on_hover_text(name).clicked()
}

#[cfg(test)]
mod tests {
    use super::mode_for_background;

    #[test]
    fn background_swatches_start_with_default_and_progress_from_dark_to_light() {
        use super::BACKGROUND_SWATCHES;

        assert_eq!(BACKGROUND_SWATCHES[0], ("theme", "Follow system"));
        for dark_mode in [false, true] {
            let brightness = BACKGROUND_SWATCHES
                .iter()
                .skip(1)
                .map(|(value, _)| {
                    let color = crate::ui_theme::main_view_background_color(value, dark_mode);
                    0.299 * f32::from(color.r())
                        + 0.587 * f32::from(color.g())
                        + 0.114 * f32::from(color.b())
                })
                .collect::<Vec<_>>();
            assert!(
                brightness.windows(2).all(|pair| pair[0] <= pair[1]),
                "swatches should progress from dark to light in dark_mode={dark_mode}"
            );
        }
    }

    #[test]
    fn bright_backgrounds_pick_light_mode_and_dark_ones_dark_mode() {
        for bright in [
            "light",
            "custom:#FFFFFF",
            "custom:#808080",
            "custom:#FFFF00",
        ] {
            assert_eq!(mode_for_background(bright), Some("light"), "{bright}");
        }
        for dark in ["dark", "custom:#000000", "custom:#0000FF"] {
            assert_eq!(mode_for_background(dark), Some("dark"), "{dark}");
        }
        assert_eq!(mode_for_background("theme"), Some("system"));
    }
}
