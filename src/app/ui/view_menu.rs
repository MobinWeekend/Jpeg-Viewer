//! Right-click menu for the empty area of the main view, with quick access to
//! the display settings people change while looking at pictures.
use crate::app::settings_menu::general::{apply_appearance_mode, reload_current_image_for_filter};
use crate::app::types::ViewerApp;
use crate::app::ui::{AppMenu, SvgIcon};
use crate::input::shortcuts::ViewerCommand;
use eframe::egui;

const MENU_WIDTH: f32 = 270.0;

// Keep the theme-derived default first, followed by a strictly dark-to-light
// series of fixed shades. The legacy "dark" and "light" settings remain valid.
const BACKGROUND_SWATCHES: [(&str, &str); 6] = [
    ("theme", "Default"),
    ("custom:#000000", "Black"),
    ("dark", "Dark"),
    ("custom:#808080", "Grey"),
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

    fn view_menu_contents(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let settings = self.settings_manager.get().clone();

        ui.spacing_mut().item_spacing.y = 6.0;

        ui.strong("Background");
        let current = settings.main_view_background.as_str();
        let custom = current.starts_with("custom:#");
        let picker_id = egui::Id::unique("view_menu_color_picker");
        let mut picker_open = ui.data(|data| data.get_temp::<bool>(picker_id).unwrap_or(false));
        let mut background = current.to_owned();
        ui.horizontal(|ui| {
            for (value, name) in BACKGROUND_SWATCHES {
                if swatch(ui, value, name, current.eq_ignore_ascii_case(value)) {
                    background = value.to_owned();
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
        if background != current {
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
                ui.with_layout(
                    egui::Layout::right_to_left(egui::Align::Center),
                    |ui| {
                        ui.label(egui::RichText::new(format!("{percent:.0}%")).strong());
                    },
                );
            });
            let slider_changed = ui
                .scope(|ui| {
                    ui.spacing_mut().slider_width = ui.available_width().max(80.0);
                    let slider = egui::Slider::new(&mut percent, 15.0..=100.0)
                        .step_by(5.0)
                        .show_value(false);
                    ui.add(crate::ui_theme::BorderedSlider::new(slider)).changed()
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
        ui.label(egui::RichText::new("Image display").weak().small());
        let mut checker = settings.show_alpha_checkerboard;
        if crate::ui_theme::switch(ui, &mut checker, "Transparency checkerboard") {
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

        ui.label(egui::RichText::new("Scaling").weak().small());
        let mut filter = settings.texture_filter.clone();
        ui.horizontal(|ui| {
            let spacing = ui.spacing().item_spacing.x;
            let button_width = ((ui.available_width() - spacing * 2.0) / 3.0).max(48.0);
            for (value, label, help) in [
                ("nearest", "Sharp", "Nearest-neighbour filtering; keeps pixel edges crisp."),
                ("linear", "Smooth", "Linear filtering; smooth interpolation."),
                ("mipmap", "Best", "Mipmap filtering; best for repeated downscaling."),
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
        ui.label(egui::RichText::new("View").weak().small());
        for (label, command) in [
            ("Fit to window", ViewerCommand::MakeFit),
            ("Actual size (100%)", ViewerCommand::ResetZoom),
            ("Toggle fullscreen", ViewerCommand::ToggleFullscreen),
            ("Start or stop slideshow", ViewerCommand::ToggleSlideshow),
        ] {
            if AppMenu::item(ui, label).clicked() {
                self.handle_command(ctx, command);
                ui.close();
            }
        }
        let inspect = if self.inspect_mode {
            "Close channel inspector"
        } else {
            "Inspect channels"
        };
        if AppMenu::item(ui, inspect).clicked() {
            self.toggle_inspect_mode(ctx);
            ui.close();
        }

        AppMenu::separator(ui);
        ui.label(egui::RichText::new("Navigation").weak().small());
        let mut metadata = crate::ui_theme::navigation_metadata_enabled(&settings, ctx);
        if crate::ui_theme::switch(ui, &mut metadata, "Image info button") {
            let _ = self.settings_manager.update(|value| {
                value.navigation_ui_show_metadata = metadata;
                value.navigation_ui_show_metadata_preference_configured = true;
            });
            if !metadata {
                self.file_metadata_open = false;
            }
        }
        let mut counter = crate::ui_theme::navigation_image_counter_enabled(&settings, ctx);
        if crate::ui_theme::switch(ui, &mut counter, "Image counter") {
            let _ = self.settings_manager.update(|value| {
                value.navigation_ui_show_image_counter = counter;
                value.navigation_ui_show_image_counter_preference_configured = true;
            });
        }
        let mut compact = self.compactui;
        if crate::ui_theme::switch(ui, &mut compact, "Compact mode") {
            self.handle_command(ctx, ViewerCommand::ToggleCompact);
        }

        AppMenu::separator(ui);
        if AppMenu::icon_item(ui, SvgIcon::OpenFile, "Open File…").clicked() {
            self.handle_command(ctx, ViewerCommand::OpenFile);
            ui.close();
        }
        if AppMenu::icon_item(ui, SvgIcon::Settings, "All settings…").clicked() {
            self.handle_command(ctx, ViewerCommand::Settings);
            ui.close();
        }
    }
}

/// The appearance mode that suits a chosen background: light for bright colors,
/// dark for dark ones. "Follow theme" leaves the mode as it is.
fn mode_for_background(background: &str) -> Option<&'static str> {
    if background == "theme" {
        return None;
    }
    let color = crate::ui_theme::main_view_background_color(background, true);
    // Perceived brightness, weighted for how strongly the eye sees each primary.
    let brightness =
        0.299 * f32::from(color.r()) + 0.587 * f32::from(color.g()) + 0.114 * f32::from(color.b());
    Some(if brightness >= 128.0 { "light" } else { "dark" })
}

/// A round background-color choice. The default swatch follows the active theme.
fn swatch(ui: &mut egui::Ui, value: &str, name: &str, selected: bool) -> bool {
    let (rect, response) = ui.allocate_exact_size(egui::Vec2::splat(30.0), egui::Sense::click());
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

        assert_eq!(BACKGROUND_SWATCHES[0], ("theme", "Default"));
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
        assert_eq!(mode_for_background("theme"), None);
    }
}
