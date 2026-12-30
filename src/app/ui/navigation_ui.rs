//use crate::app::aspect_ratio::AspectRatio;
use crate::app::constants::BTN_GSIZE;
use crate::app::types::ViewerApp;
use crate::app::ui::{SvgIcon, paint_svg_icon};
use crate::input::shortcuts::ViewerCommand;
use crate::ui_theme::scaled_text_size;
use eframe::egui;

/// Render reusable navigation buttons and apply the bevel only when the active
/// theme declares a beveled button border and supplies a bevel palette.
trait ThemedToolbarButtonExt {
    fn add_themed_button<'a>(&mut self, button: egui::Button<'a>) -> egui::Response;
    /* //for some reason this shows missplaced to bottom, so I removed it
     fn add_sized_themed_button<'a>(
        &mut self,
        size: egui::Vec2,
        button: egui::Button<'a>,
    ) -> egui::Response; */
}

impl ThemedToolbarButtonExt for egui::Ui {
    fn add_themed_button<'a>(&mut self, button: egui::Button<'a>) -> egui::Response {
        let accent_only = !crate::ui_theme::chrome_actions_use_theme_button_style(self.ctx());
        let response = if accent_only {
            self.scope(|ui| {
                let base = ui.visuals().text_color();
                let accent = crate::ui_theme::main_accent_color(ui.ctx());
                let mix = crate::ui_theme::active_theme_paint_tokens(ui.ctx())
                    .map(|tokens| tokens.accent_hover_mix)
                    .unwrap_or(0.38);
                crate::ui_theme::apply_accent_foreground_hover(ui, base, accent, mix);
                ui.add(button.frame(false))
            })
            .inner
        } else {
            self.add(button)
        };
        if !accent_only && crate::ui_theme::button_uses_bevel(self.ctx()) && !response.hovered() {
            crate::ui_theme::paint_theme_bevel(
                self,
                response.rect,
                response.is_pointer_button_down_on(),
            );
        }
        response
    }

    /*
    fn add_sized_themed_button<'a>(
        &mut self,
        size: egui::Vec2,
        button: egui::Button<'a>,
    ) -> egui::Response {
        let response = self.add_sized(size, button);
        if crate::ui_theme::button_uses_bevel(self.ctx()) {
            crate::ui_theme::paint_theme_bevel(
                self,
                response.rect,
                response.is_pointer_button_down_on(),
            );
        }
        response
    }
    */
}

fn paint_navigation_icon(ui: &egui::Ui, response: &egui::Response, icon: SvgIcon) {
    let icon_rect =
        egui::Rect::from_center_size(response.rect.center(), egui::vec2(BTN_GSIZE, BTN_GSIZE));
    let color = crate::ui_theme::chrome_action_foreground(
        ui.ctx(),
        ui.visuals().text_color(),
        response.hovered(),
        response.is_pointer_button_down_on(),
    );
    paint_svg_icon(ui, icon_rect, icon, color);
}

fn paint_zoom_sign_icon(ui: &egui::Ui, response: &egui::Response, zoom_in: bool) {
    let icon = if zoom_in {
        SvgIcon::ZoomIn
    } else {
        SvgIcon::ZoomOut
    };
    let icon_rect =
        egui::Rect::from_center_size(response.rect.center(), egui::vec2(BTN_GSIZE, BTN_GSIZE));
    let color = crate::ui_theme::chrome_action_foreground(
        ui.ctx(),
        ui.visuals().text_color(),
        response.hovered(),
        response.is_pointer_button_down_on(),
    );
    paint_svg_icon(ui, icon_rect, icon, color);
}

/// Delay before hovering opens a balloon, so that just passing over does not.
const BALLOON_OPEN_DELAY: f64 = 0.15;
/// Time the pointer may be outside before the balloon closes.
const BALLOON_CLOSE_DELAY: f64 = 0.3;
const BALLOON_TAIL: f32 = 8.0;

#[derive(Clone, Copy, Default)]
struct BalloonState {
    hover_since: Option<f64>,
    outside_since: Option<f64>,
    was_open: bool,
    /// Closed with Esc or a click while still hovered: stay closed until the
    /// pointer leaves the button.
    dismissed: bool,
}

/// A pop-up with a pointer towards `button`, opened by hovering or clicking it
/// and closed when the pointer leaves both.
///
/// It is registered as an egui pop-up, so auto-hiding toolbars stay visible
/// while it is open.
/// One button per choice, three to a row, sharing the full width.
fn choice_buttons<T: Clone + PartialEq>(ui: &mut egui::Ui, value: &mut T, choices: &[(T, &str)]) {
    const COLUMNS: usize = 3;
    let gaps = ui.spacing().item_spacing.x * (COLUMNS - 1) as f32;
    let width = ((ui.available_width() - gaps) / COLUMNS as f32).floor();
    for row in choices.chunks(COLUMNS) {
        ui.horizontal(|ui| {
            for (choice, label) in row {
                let button = crate::app::ui::AppButton::new(*label)
                    .selected(value == choice)
                    .min_size(egui::vec2(width, 0.0));
                if ui.add(button).clicked() {
                    *value = choice.clone();
                }
            }
        });
    }
}

fn hover_balloon(button: &egui::Response, content: impl FnOnce(&mut egui::Ui)) {
    let ctx = button.ctx.clone();
    let popup = egui::Popup::menu(button);
    let id = popup.get_id();
    let state_id = id.with("balloon_state");
    let mut state: BalloonState = ctx.data(|data| data.get_temp(state_id)).unwrap_or_default();
    let now = ctx.input(|input| input.time);
    let is_open = egui::Popup::is_id_open(&ctx, id);
    let hovered = button.hovered();

    if !hovered {
        state.dismissed = false;
        state.hover_since = None;
    } else if state.was_open && !is_open {
        state.dismissed = true;
    }

    let mut open = button.clicked();
    // Hovering never takes over from another open menu.
    if hovered && !is_open && !state.dismissed && !egui::Popup::is_any_open(&ctx) {
        let waited = now - *state.hover_since.get_or_insert(now);
        if waited >= BALLOON_OPEN_DELAY {
            open = true;
        } else {
            ctx.request_repaint_after(std::time::Duration::from_secs_f64(
                BALLOON_OPEN_DELAY - waited,
            ));
        }
    }
    if open {
        state.dismissed = false;
        state.outside_since = None;
    }

    let shown = popup
        .open_memory(open.then_some(egui::SetOpenCommand::Bool(true)))
        .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
        .gap(BALLOON_TAIL)
        .show(|ui| {
            content(ui);
        });

    if let Some(shown) = shown {
        let balloon = shown.response.rect;
        paint_balloon_tail(&ctx, shown.response.layer_id, balloon, button.rect);

        // The strip between button and balloon counts as inside, so that the
        // pointer can travel across the gap.
        let bridge = egui::Rect::from_two_pos(
            egui::pos2(button.rect.left(), button.rect.center().y),
            egui::pos2(button.rect.right(), balloon.center().y),
        );
        let (pointer, held) =
            ctx.input(|input| (input.pointer.hover_pos(), input.pointer.any_down()));
        let inside = pointer.is_some_and(|pos| {
            balloon.expand(4.0).contains(pos)
                || button.rect.expand(4.0).contains(pos)
                || bridge.contains(pos)
        });
        // A held button means a slider is being dragged; keep the balloon.
        if inside || held {
            state.outside_since = None;
        } else {
            let outside = now - *state.outside_since.get_or_insert(now);
            if outside >= BALLOON_CLOSE_DELAY {
                egui::Popup::close_id(&ctx, id);
                state.outside_since = None;
                ctx.request_repaint();
            } else {
                ctx.request_repaint_after(std::time::Duration::from_secs_f64(
                    BALLOON_CLOSE_DELAY - outside,
                ));
            }
        }
    }

    state.was_open = egui::Popup::is_id_open(&ctx, id);
    // Esc closes the balloon while it is being drawn.
    if hovered && (is_open || open) && !state.was_open {
        state.dismissed = true;
    }
    ctx.data_mut(|data| data.insert_temp(state_id, state));
}

/// The small triangle joining a balloon to its button, above or below it.
fn paint_balloon_tail(
    ctx: &egui::Context,
    layer: egui::LayerId,
    balloon: egui::Rect,
    button: egui::Rect,
) {
    let (edge, direction) = if balloon.top() >= button.bottom() {
        (balloon.top(), -1.0)
    } else if balloon.bottom() <= button.top() {
        (balloon.bottom(), 1.0)
    } else {
        return;
    };
    let style = ctx.global_style();
    let inset = BALLOON_TAIL * 2.0;
    let x = button.center().x.clamp(
        balloon.left() + inset,
        (balloon.right() - inset).max(balloon.left() + inset),
    );
    // The base overlaps the border by a point to hide the line under the tail.
    let left = egui::pos2(x - BALLOON_TAIL, edge - direction);
    let right = egui::pos2(x + BALLOON_TAIL, edge - direction);
    let tip = egui::pos2(x, edge + direction * (BALLOON_TAIL - 1.0));
    let painter = ctx.layer_painter(layer);
    painter.add(egui::Shape::convex_polygon(
        vec![left, right, tip],
        style.visuals.window_fill,
        egui::Stroke::NONE,
    ));
    painter.line_segment([left, tip], style.visuals.window_stroke);
    painter.line_segment([tip, right], style.visuals.window_stroke);
}

impl ViewerApp {
    // Render all navigation-related controls.
    // Individual sections can also be called separately when needed.

    pub fn sidebar_drawer_ui(&mut self, ctx: &egui::Context, ui: &mut egui::Ui) {
        let sidebar_open = self.settings_manager.get().show_file_sidebar;

        let tooltip = if sidebar_open {
            "Hide sidebar (F3)"
        } else {
            "Show sidebar (F3)"
        };

        let response = ui
            .add_themed_button(
                egui::Button::new("").min_size(egui::vec2(self.btn_size().x * 0.8, BTN_GSIZE)),
            )
            .on_hover_text(tooltip);
        // Paint the custom icon *over* the already-rendered button.
        let icon_rect =
            egui::Rect::from_center_size(response.rect.center(), egui::vec2(BTN_GSIZE, BTN_GSIZE));
        let icon = if sidebar_open {
            SvgIcon::SidebarHide
        } else {
            SvgIcon::SidebarShow
        };
        let tint = crate::ui_theme::chrome_action_foreground(
            ui.ctx(),
            ui.visuals().text_color(),
            response.hovered(),
            response.is_pointer_button_down_on(),
        );
        paint_svg_icon(ui, icon_rect, icon, tint);

        if response.clicked() {
            let _ = self.settings_manager.update(|s| {
                s.show_file_sidebar = !sidebar_open;
            });
            ctx.request_repaint();
        }
    }

    // NAVIGATION BUTTONS
    /// Previous and next image buttons. The solid triangles are painted with
    /// vector geometry so their appearance does not depend on symbol fonts.
    pub fn navigation_previous_ui(&mut self, ctx: &egui::Context, ui: &mut egui::Ui) {
        let response = ui
            .add_themed_button(egui::Button::new("").min_size(egui::vec2(BTN_GSIZE, BTN_GSIZE)))
            .on_hover_text("Previous");
        paint_navigation_icon(ui, &response, SvgIcon::NavigationPrevious);
        if response.clicked() {
            self.handle_command(ctx, ViewerCommand::PreviousImage);
        }
    }

    pub fn navigation_next_ui(&mut self, ctx: &egui::Context, ui: &mut egui::Ui) {
        let response = ui
            .add_themed_button(egui::Button::new("").min_size(egui::vec2(BTN_GSIZE, BTN_GSIZE)))
            .on_hover_text("Next");
        paint_navigation_icon(ui, &response, SvgIcon::NavigationNext);
        if response.clicked() {
            self.handle_command(ctx, ViewerCommand::NextImage);
        }
    }

    // SLIDESHOW

    /// Slideshow start/stop button. Hovering or clicking it also opens a
    /// balloon with the playback settings.
    pub fn slideshow_ui(&mut self, ctx: &egui::Context, ui: &mut egui::Ui) {
        // No tooltip: the balloon takes its place and carries the title.
        let button =
            ui.add_themed_button(egui::Button::new("").min_size(egui::vec2(BTN_GSIZE, BTN_GSIZE)));

        if self.slideshow_enabled {
            paint_navigation_icon(ui, &button, SvgIcon::SlideshowPause);
        } else {
            paint_navigation_icon(ui, &button, SvgIcon::Slideshow);
        }

        if button.clicked() {
            self.handle_command(ctx, ViewerCommand::ToggleSlideshow);
        }

        hover_balloon(&button, |balloon| self.slideshow_options_ui(ctx, balloon));
    }

    /// Render the Previous / Slideshow / Next group with one shared visibility setting.
    /// `gap` is used by the integrated title bar; floating toolbars pass zero.
    pub fn navigation_slideshow_controls_ui(
        &mut self,
        ctx: &egui::Context,
        ui: &mut egui::Ui,
        gap: f32,
    ) {
        let show_navigation =
            crate::ui_theme::slideshow_navigation_buttons_enabled(self.settings_manager.get(), ctx);
        if show_navigation {
            self.navigation_previous_ui(ctx, ui);
            if gap > 0.0 {
                ui.add_space(gap);
            }
        }
        self.slideshow_ui(ctx, ui);
        if show_navigation {
            if gap > 0.0 {
                ui.add_space(gap);
            }
            self.navigation_next_ui(ctx, ui);
        }
    }

    /// Playback settings. Choices are listed in place rather than in drop-downs,
    /// which would replace the balloon that holds them.
    fn slideshow_options_ui(&mut self, ctx: &egui::Context, ui: &mut egui::Ui) {
        use crate::imaging::sort::SortMethod;

        // Menu styling hides button frames; use the program's normal controls.
        ui.set_style(ctx.global_style());
        ui.set_width(260.0);
        ui.spacing_mut().slider_width = ui.available_width();
        ui.label(egui::RichText::new("Slideshow").strong());
        ui.label(egui::RichText::new("Click the button or press L to start / stop").weak());

        ui.add_space(4.0);
        let mut seconds = self.slideshow_interval.as_millis().max(500) as f32 / 1000.0;
        ui.label(format!("Time per photo: {seconds:.1} s"));
        let time = egui::Slider::new(&mut seconds, 0.5..=60.0)
            .logarithmic(true)
            .show_value(false);
        if ui
            .add(crate::ui_theme::BorderedSlider::new(time))
            .on_hover_text("Also adjustable with , and .")
            .changed()
        {
            let interval_ms = ((seconds * 1000.0).round() as u64).clamp(500, 60_000);
            self.slideshow_interval = std::time::Duration::from_millis(interval_ms);
            self.slideshow_last_advance = std::time::Instant::now();
            let _ = self.settings_manager.update(|settings| {
                settings.slideshow_interval_ms = interval_ms;
            });
        }

        crate::app::settings_menu::slideshow::render_end_rule(self, ui);

        ui.separator();
        ui.label("Order");
        let mut selected_sort = self.sort_method;
        choice_buttons(
            ui,
            &mut selected_sort,
            &[
                (SortMethod::Natural, "Name"),
                (SortMethod::DateNewest, "Newest"),
                (SortMethod::DateOldest, "Oldest"),
                (SortMethod::SizeLargest, "Largest"),
                (SortMethod::SizeSmallest, "Smallest"),
                (SortMethod::Shuffle, "Shuffle"),
            ],
        );
        if selected_sort != self.sort_method {
            self.sort_method = selected_sort;
            // The selected sort controls the actual collection order, including when
            // viewing a queue or a local list. Keep the current image selected.
            let selected_id = self
                .image_entries
                .get(self.current_index)
                .map(|entry| entry.get_id());
            if !self.image_entries.is_empty() {
                crate::imaging::sort::sort_images(&mut self.image_entries, self.sort_method);
                if let Some(id) = selected_id
                    && let Some(index) = self
                        .image_entries
                        .iter()
                        .position(|entry| entry.get_id() == id)
                {
                    self.current_index = index;
                }
            }
            // Shuffle now means shuffle the collection once, not a separate random
            // jump on every slideshow tick.
            self.slideshow_random = false;
            let _ = self
                .settings_manager
                .update(|settings| settings.slideshow_random = false);
            self.retain_open_image_tab_cache();
            self.preloading_indices.clear();
            self.cancel_all_preload_tasks();
            self.preload_generation = self.preload_generation.wrapping_add(1);
            self.preloading_indices.clear();
            self.sidebar_last_current_index = None;
            if !self.image_entries.is_empty() {
                self.load_current_image_with_cache();
            }
            ctx.request_repaint();
        }

        ui.separator();
        ui.label("Motion");
        let mut motion = self.slideshow_motion.clone();
        choice_buttons(
            ui,
            &mut motion,
            &[
                ("none", "Off"),
                ("smart", "Smart"),
                ("pan-horizontal", "Pan wide"),
                ("pan-vertical", "Pan tall"),
                ("zoom-in", "Zoom in"),
                ("zoom-out", "Zoom out"),
                ("random", "Random"),
            ]
            .map(|(value, label)| (value.to_owned(), label)),
        );
        if motion != self.slideshow_motion {
            self.slideshow_motion = motion.clone();
            let _ = self
                .settings_manager
                .update(|settings| settings.slideshow_motion = motion);
        }

        if self.slideshow_motion != "none" {
            ui.add_space(4.0);
            let mut strength = self.slideshow_motion_strength;
            ui.label(format!("Motion strength: {strength:.0}%"));
            let slider = egui::Slider::new(&mut strength, 5.0..=40.0).show_value(false);
            if ui
                .add(crate::ui_theme::BorderedSlider::new(slider))
                .changed()
            {
                self.slideshow_motion_strength = strength;
                let _ = self
                    .settings_manager
                    .update(|settings| settings.slideshow_motion_strength = strength);
            }
        }
    }

    // ZOOM
    /// Zoom percentage, zoom buttons and fit/reset button.
    pub fn zoom_text(&mut self, ctx: &egui::Context, ui: &mut egui::Ui) {
        let text = format!("{}%", (self.zoom * 100.0).round().max(1.0) as i32);
        let tooltip = if self.b_zoom_used {
            "Click to Fit"
        } else {
            "Click for 1:1"
        };

        // Keep the layout slot fixed-width even for very large percentages. The
        // percentage is painted independently so its text may visually overflow the
        // slot instead of forcing neighboring toolbar controls to shift.
        let (zoom_rect, response) =
            ui.allocate_exact_size(egui::vec2(BTN_GSIZE * 2.0, BTN_GSIZE), egui::Sense::click());
        let response = response.on_hover_text(tooltip);
        let font_id = egui::FontId::proportional(scaled_text_size(ui.ctx(), BTN_GSIZE * 0.64));
        let text_color = ui.visuals().override_text_color.unwrap_or_else(|| {
            if response.hovered() {
                ui.visuals().widgets.hovered.fg_stroke.color
            } else {
                ui.visuals().text_color()
            }
        });

        ui.painter().text(
            zoom_rect.center(),
            egui::Align2::CENTER_CENTER,
            text,
            font_id,
            text_color,
        );

        if response.clicked() {
            if self.b_zoom_used {
                self.handle_command(ctx, ViewerCommand::MakeFit);
            } else {
                self.handle_command(ctx, ViewerCommand::ResetZoom);
            }
        }
    }

    // Zoom in
    pub fn zoom_in_ui(&mut self, ctx: &egui::Context, ui: &mut egui::Ui) {
        let response = ui
            .add_themed_button(egui::Button::new("").min_size(self.btn_size_small()))
            .on_hover_text("Zoom in");
        paint_zoom_sign_icon(ui, &response, true);
        if response.clicked() {
            self.handle_command(ctx, ViewerCommand::ZoomIn);
        }
    }

    /// Fullscreen toggle that follows the zoom controls, for themes that ask
    /// for it while the desktop menu bar is turned on.
    pub fn fullscreen_button_ui(&mut self, ctx: &egui::Context, ui: &mut egui::Ui) {
        let wanted = crate::ui_theme::active_theme_feature_preferences(ctx)
            .navigation_ui_show_fullscreen_button
            == Some(true);
        if !wanted || !crate::app::ui::desktop_menu_bar_enabled(ctx) {
            return;
        }
        let fullscreen = ctx.input(|input| input.viewport().fullscreen.unwrap_or(false));
        let response = ui
            .add_themed_button(egui::Button::new("").min_size(self.btn_size_small()))
            .on_hover_text(if fullscreen {
                "Exit fullscreen"
            } else {
                "Fullscreen"
            });
        paint_navigation_icon(ui, &response, SvgIcon::Fullscreen);
        if response.clicked() {
            self.handle_command(ctx, ViewerCommand::ToggleFullscreen);
        }
    }

    // Zoom out
    pub fn zoom_out_ui(&mut self, ctx: &egui::Context, ui: &mut egui::Ui) {
        let response = ui
            .add_themed_button(egui::Button::new("").min_size(self.btn_size_small()))
            .on_hover_text("Zoom out");
        paint_zoom_sign_icon(ui, &response, false);
        if response.clicked() {
            self.handle_command(ctx, ViewerCommand::ZoomOut);
        }
    }

    // GIF CONTROLS
    /// Display GIF playback controls if the current image is an animated GIF.
    pub fn gif_controls_ui(&mut self, ui: &mut egui::Ui) {
        if !self.is_gif {
            return;
        }
        // Read size BEFORE the mutable borrow
        let btn = self.btn_size();

        let Some(gif) = &mut self.gif_animation else {
            return;
        };

        if !gif.is_animated() {
            return;
        }

        // Play / Pause
        let play_text = if gif.is_playing {
            "⏸"
        } else if gif.speed_multiplier < 0.0 {
            "◀"
        } else {
            "▶"
        };

        if ui
            .add_themed_button(
                egui::Button::new(
                    egui::RichText::new(play_text)
                        .size(scaled_text_size(ui.ctx(), BTN_GSIZE - 2.0)),
                )
                .min_size(btn),
            )
            .clicked()
        {
            gif.toggle_play();
        }

        // Speed button
        let speed_text = if gif.speed_multiplier == 1.0 {
            "1×".to_string()
        } else if gif.speed_multiplier < 1.0 {
            format!("{:.1}×", gif.speed_multiplier)
        } else {
            format!("{}×", gif.speed_multiplier as i32)
        };

        if ui
            .add_themed_button(
                egui::Button::new(
                    egui::RichText::new(&speed_text).size(scaled_text_size(ui.ctx(), 12.0)),
                )
                .min_size(egui::vec2(2.0 * (BTN_GSIZE - 4.0), BTN_GSIZE)),
            )
            .clicked()
        {
            let current = gif.speed_multiplier;

            let next = if current == 1.0 {
                2.0
            } else if current == 2.0 {
                3.0
            } else if current == 3.0 {
                0.5
            } else {
                1.0
            };

            gif.set_speed(next);
        }

        // Speed slider
        ui.add(crate::ui_theme::BorderedSlider::new(
            egui::Slider::new(&mut gif.speed_multiplier, 0.1..=10.0)
                .logarithmic(true)
                .show_value(false)
                .custom_formatter(|value, _| {
                    if (value - 1.0).abs() < 0.01 {
                        "1×".to_owned()
                    } else if value < 1.0 {
                        format!("{:.1}×", value)
                    } else {
                        format!("{:.0}×", value)
                    }
                }),
        ));

        // Frame counter
        ui.label(
            egui::RichText::new(format!(
                "{}/{}",
                gif.get_current_frame_index() + 1,
                gif.frame_count()
            ))
            .size(scaled_text_size(ui.ctx(), 12.0)),
        );

        if self.is_preview {
            ui.label(egui::RichText::new("Loading...").size(scaled_text_size(ui.ctx(), 12.0)));
        }
    }

    /// Standard toolbar button size.
    fn btn_size(&self) -> egui::Vec2 {
        if self.compactui {
            egui::vec2(BTN_GSIZE * 1.4, BTN_GSIZE) // compact
        } else {
            egui::vec2(BTN_GSIZE * 1.5, BTN_GSIZE) // normal
        }
    }

    /// Medium button size (slower/faster, zoom text)
    fn btn_size_small(&self) -> egui::Vec2 {
        if self.compactui {
            egui::vec2(BTN_GSIZE * 1.0, BTN_GSIZE)
        } else {
            egui::vec2(BTN_GSIZE * 1.1, BTN_GSIZE)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Draw one frame at `time` and report whether the balloon is open.
    fn frame(ctx: &egui::Context, time: f64, events: Vec<egui::Event>) -> bool {
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(800.0, 600.0),
            )),
            time: Some(time),
            events,
            ..Default::default()
        };
        let mut output = ctx.run_ui(input, |ui| {
            let button = ui.put(
                egui::Rect::from_min_size(egui::pos2(300.0, 100.0), egui::vec2(30.0, 30.0)),
                egui::Button::new("s"),
            );
            hover_balloon(&button, |balloon| {
                balloon.set_width(200.0);
                balloon.label("settings");
            });
        });
        output.textures_delta.clear();
        egui::Popup::is_any_open(ctx)
    }

    fn move_to(x: f32, y: f32) -> Vec<egui::Event> {
        vec![egui::Event::PointerMoved(egui::pos2(x, y))]
    }

    fn click(x: f32, y: f32, pressed: bool) -> Vec<egui::Event> {
        vec![egui::Event::PointerButton {
            pos: egui::pos2(x, y),
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: Default::default(),
        }]
    }

    #[test]
    fn balloon_opens_on_hover_and_closes_after_leaving() {
        let ctx = egui::Context::default();
        frame(&ctx, 0.0, vec![]);
        assert!(!frame(&ctx, 0.1, move_to(315.0, 115.0)));
        frame(&ctx, 0.2, vec![]);
        assert!(frame(&ctx, 0.4, vec![]));
        // Across the gap and into the balloon.
        assert!(frame(&ctx, 0.5, move_to(315.0, 134.0)));
        assert!(frame(&ctx, 1.5, move_to(320.0, 150.0)));
        assert!(frame(&ctx, 2.5, vec![]));
        frame(&ctx, 3.0, move_to(700.0, 500.0));
        frame(&ctx, 3.5, vec![]);
        assert!(!frame(&ctx, 3.6, vec![]));
    }

    #[test]
    fn balloon_opens_on_click_and_escape_keeps_it_closed() {
        let ctx = egui::Context::default();
        frame(&ctx, 0.0, vec![]);
        frame(&ctx, 0.01, move_to(315.0, 115.0));
        frame(&ctx, 0.02, click(315.0, 115.0, true));
        assert!(frame(&ctx, 0.03, click(315.0, 115.0, false)));
        assert!(frame(&ctx, 0.5, vec![]));
        frame(
            &ctx,
            0.6,
            vec![egui::Event::Key {
                key: egui::Key::Escape,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: Default::default(),
            }],
        );
        assert!(!frame(&ctx, 1.0, vec![]));
        assert!(!frame(&ctx, 2.0, vec![]));
    }
}
