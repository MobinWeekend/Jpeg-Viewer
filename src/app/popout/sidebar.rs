use super::*;
use crate::app::ui::{AppButton, SvgIcon};

/// Collapsible group with one of the project's SVG icons in its header.
fn panel_section(
    ui: &mut egui::Ui,
    id: (&str, u64),
    icon: SvgIcon,
    title: &str,
    open: bool,
    body: impl FnOnce(&mut egui::Ui),
) {
    let id = ui.make_persistent_id(id);
    egui::collapsing_header::CollapsingState::load_with_default_open(ui.ctx(), id, open)
        .show_header(ui, |header| {
            let (rect, _) =
                header.allocate_exact_size(egui::Vec2::splat(16.0), egui::Sense::hover());
            let tint = header.visuals().text_color();
            crate::app::ui::paint_svg_icon(header, rect, icon, tint);
            header.label(egui::RichText::new(title).strong());
        })
        .body(|ui| {
            ui.spacing_mut().item_spacing.y = 6.0;
            // Leave room for the slider's value box.
            ui.spacing_mut().slider_width = (ui.available_width() - 90.0).max(80.0);
            body(ui);
            ui.add_space(8.0);
        });
}

/// Equal-width, single-choice buttons.
fn segmented(ui: &mut egui::Ui, selected: &mut u8, options: &[&str]) {
    ui.columns(options.len(), |columns| {
        for (index, (column, label)) in columns.iter_mut().zip(options).enumerate() {
            let width = column.available_width();
            let button = AppButton::new(*label)
                .selected(*selected == index as u8)
                .min_size(egui::vec2(width, 28.0));
            if column.add(button).clicked() {
                *selected = index as u8;
            }
        }
    });
}

impl PopoutManager {
    /// Render a settings-style right sidebar for the active Image tab. The
    /// structure intentionally mirrors Settings: a docked panel, compact header,
    /// grouped collapsible sections, a single vertical scroll area, and footer.
    /// JVP preset actions remain available even while the native pop-out is closed.
    pub(crate) fn render_settings_sidebar(
        &mut self,
        ui: &mut egui::Ui,
        ctx: &egui::Context,
        tab_id: u64,
        texture: Option<egui::TextureHandle>,
        animation: Option<GifAnimation>,
        source_pixels: Option<(usize, usize, Arc<Vec<u8>>)>,
        image_entry: Option<ImageEntry>,
    ) {
        let mut open_requested = false;
        let mut close_requested = false;
        let mut request_save = false;
        let mut request_load = false;
        let mut close_sidebar = false;
        let monitors = crate::platform::monitors::available_monitors();
        let window_state = self.windows.get(&tab_id).cloned();
        let is_open = window_state.is_some();
        let mut window_guard = window_state.as_ref().and_then(|state| state.lock().ok());
        let before = window_guard.as_deref().map(preset_from_window);
        let mut preset_snapshot = self.presets.get(&tab_id).cloned().unwrap_or_default();
        let status_message = self.status_message.clone();

        ui.horizontal(|ui| {
            ui.heading("Pop-out");
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if crate::app::ui::small_icon_button(
                    ui,
                    SvgIcon::CaptionClose,
                    "Close Pop-out settings",
                )
                .on_hover_text("Close Pop-out settings")
                .clicked()
                {
                    close_sidebar = true;
                }
            });
        });
        ui.add_space(4.0);
        egui::Frame::group(ui.style()).show(ui, |card| {
            let (status, color) = if is_open {
                ("● Pop-out is open", egui::Color32::from_rgb(52, 166, 112))
            } else {
                ("○ Pop-out is closed", card.visuals().weak_text_color())
            };
            card.label(egui::RichText::new(status).strong().color(color));
            card.add_space(4.0);
            let width = card.available_width();
            let (label, icon) = if is_open {
                ("Close pop-out", SvgIcon::CaptionClose)
            } else {
                ("Open pop-out", SvgIcon::Image)
            };
            let primary = AppButton::new(label)
                .icon(icon)
                .enabled(is_open || texture.is_some())
                .min_size(egui::vec2(width, 32.0));
            if card.add(primary).clicked() {
                close_requested = is_open;
                open_requested = !is_open;
            }
            card.columns(2, |columns| {
                let width = columns[0].available_width();
                let size = egui::vec2(width, 26.0);
                request_save = columns[0]
                    .add(
                        AppButton::new("Save preset")
                            .icon(SvgIcon::SettingsFile)
                            .min_size(size),
                    )
                    .clicked();
                request_load = columns[1]
                    .add(
                        AppButton::new("Load preset")
                            .icon(SvgIcon::OpenFile)
                            .min_size(size),
                    )
                    .clicked();
            });
        });
        ui.add_space(4.0);

        const FOOTER_HEIGHT: f32 = 38.0;
        let scroll_height = (ui.available_height() - FOOTER_HEIGHT).max(0.0);
        egui::ScrollArea::vertical()
            .id_salt(("popout_settings_scroll", tab_id))
            .auto_shrink([false; 2])
            .max_height(scroll_height)
            .show(ui, |scroll_ui| {
                scroll_ui.add_space(4.0);
                if let Some(window) = window_guard.as_deref_mut() {
                    panel_section(scroll_ui, ("popout_settings_window", tab_id), SvgIcon::WindowFrame, "Window", true, |section| {
                        section.label("Layer");
                        let mut layer = if window.stay_on_top {
                            1
                        } else if window.stay_on_bottom {
                            2
                        } else {
                            0
                        };
                        segmented(section, &mut layer, &["Normal", "On top", "On bottom"]);
                        window.stay_on_top = layer == 1;
                        window.stay_on_bottom = layer == 2;

                        let min_scale = window.minimum_size().x / window.base_size.x.max(1.0);
                        let max_scale = (window.maximum_size().x / window.base_size.x.max(1.0))
                            .max(min_scale + 0.01);
                        section.label("Size");
                        let size_response = section.add(
                            crate::ui_theme::BorderedSlider::new(
                                egui::Slider::new(
                                    &mut window.pending_size_scale,
                                    min_scale..=max_scale,
                                )
                                .suffix("×")
                                .logarithmic(true),
                            ),
                        );
                        if size_response.changed()
                            && (window.pending_size_scale - window.size_scale).abs() > 0.001
                        {
                            window.size_scale = window.pending_size_scale;
                            let requested_size = window.size_for_scale(window.size_scale);
                            if window.maximized {
                                ctx.send_viewport_cmd_to(
                                    window.viewport_id,
                                    egui::ViewportCommand::Maximized(false),
                                );
                                window.maximized = false;
                            }
                            window.size = requested_size;
                            window.expected_native_size = Some((requested_size, Instant::now(), 0));
                            ctx.send_viewport_cmd_to(
                                window.viewport_id,
                                egui::ViewportCommand::InnerSize(requested_size),
                            );
                            ctx.request_repaint();
                        }
                        section.label("Opacity");
                        section.add(
                            crate::ui_theme::BorderedSlider::new(
                                egui::Slider::new(&mut window.opacity_percent, 0.0..=100.0)
                                    .suffix("%"),
                            ),
                        );
                        crate::ui_theme::switch(
                            section,
                            &mut window.click_through,
                            "Click-through (PASS)",
                        );
                        if window.click_through {
                            section.label(
                                egui::RichText::new(
                                    "The pop-out ignores the mouse. \
                                     Turn this off here to drag or resize it.",
                                )
                                .small()
                                .weak(),
                            );
                        }
                        let mut title_bar = !window.remove_os_decorations;
                        if crate::ui_theme::switch(section, &mut title_bar, "System title bar and borders") {
                            window.remove_os_decorations = !title_bar;
                            ctx.send_viewport_cmd_to(
                                window.viewport_id,
                                egui::ViewportCommand::Decorations(title_bar),
                            );
                        }
                        let mut effects = !window.remove_os_window_effects;
                        if crate::ui_theme::switch(section, &mut effects, "System rounded corners and shadow") {
                            window.remove_os_window_effects = !effects;
                            window.native_window_effects_applied = None;
                            ctx.request_repaint();
                        }
                        crate::ui_theme::switch(section, &mut window.show_bounds, "Outline window bounds");
                        section.add_space(4.0);
                    });

                    panel_section(scroll_ui, ("popout_settings_display", tab_id), SvgIcon::Viewing, "Display", true, |section| {
                        section.add_space(4.0);
                        section.label("Monitor").on_hover_text(
                            "Active monitor follows the screen containing most of the pop-out. \
                             Movement uses that screen's bounds.",
                        );
                        let selected_monitor_label = match window.monitor_id.as_deref() {
                            None => "Active monitor".to_owned(),
                            Some(id) => monitors
                                .iter()
                                .find(|monitor| monitor.id == id)
                                .map(|monitor| monitor.display_label())
                                .unwrap_or_else(|| format!("Unavailable · {id}")),
                        };
                        let mut selected_monitor = window.monitor_id.clone();
                        egui::ComboBox::from_id_salt(("popout_monitor", tab_id))
                            .selected_text(selected_monitor_label)
                            .width(section.available_width())
                            .show_ui(section, |combo| {
                                combo.selectable_value(
                                    &mut selected_monitor,
                                    None,
                                    "Active monitor",
                                );
                                for monitor in &monitors {
                                    combo.selectable_value(
                                        &mut selected_monitor,
                                        Some(monitor.id.clone()),
                                        monitor.display_label(),
                                    );
                                }
                            });
                        if selected_monitor != window.monitor_id {
                            window.monitor_id = selected_monitor;
                            // Selecting a named display moves the pop-out there.
                            // Active monitor deliberately leaves its position alone
                            // and follows the display it currently overlaps most.
                            if let Some(monitor) = window
                                .monitor_id
                                .as_deref()
                                .and_then(|id| monitors.iter().find(|monitor| monitor.id == id))
                            {
                                window.request_outer_position(
                                    ctx,
                                    {
                                        let scale = window.pixels_per_point;
                                        monitor.bounds_in_window_points(scale).center()
                                            - window.size * 0.5
                                    },
                                );
                            }
                            window.last_dvd_tick = Instant::now();
                        }
                        let effective_monitor = if let Some(id) = window.monitor_id.as_deref() {
                            monitors
                                .iter()
                                .find(|monitor| monitor.id == id)
                                .or_else(|| monitors.iter().find(|monitor| monitor.is_primary))
                                .or_else(|| monitors.first())
                        } else {
                            let rect = egui::Rect::from_min_size(window.position, window.size);
                            crate::platform::monitors::resolve_default_monitor_at(
                                &monitors,
                                crate::platform::monitors::CURRENT_WINDOW_MONITOR,
                                Some(rect),
                            )
                        };
                        if let Some(monitor) = effective_monitor {
                            section.label(
                                egui::RichText::new(format!("Moves within {}", monitor.display_label()))
                                    .small()
                                    .weak(),
                            );
                        }

                        let mut angle_degrees = normalize_angle_degrees(
                            window.rotation_radians.to_degrees(),
                        );
                        section.label("Rotation");
                        if section
                            .add(crate::ui_theme::BorderedSlider::new(
                                egui::Slider::new(&mut angle_degrees, -180.0..=180.0)
                                    .suffix("°"),
                            ))
                            .changed()
                        {
                            window.rotation_radians = angle_degrees.to_radians();
                            window.dvd_rotation_target = window.rotation_radians;
                        }
                        if angle_degrees.abs() > 0.05
                            && section
                                .add(AppButton::new("Reset rotation").icon(SvgIcon::Reset).compact())
                                .clicked()
                        {
                            window.rotation_radians = 0.0;
                            window.dvd_rotation_target = 0.0;
                        }
                        section.add_space(4.0);
                    });

                    panel_section(scroll_ui, ("popout_settings_movement", tab_id), SvgIcon::Motion, "Movement", true, |section| {
                        section.add_space(4.0);
                        let movement_supported = PopoutWindow::automatic_window_movement_supported();
                        let mut selected_mode = if window.dvd_mode {
                            1_u8
                        } else if window.ball_mode {
                            2_u8
                        } else {
                            0_u8
                        };
                        let was_dvd = window.dvd_mode;
                        let was_ball = window.ball_mode;
                        section.add_enabled_ui(movement_supported, |row| {
                            segmented(row, &mut selected_mode, &["Off", "DVD bounce", "Ball physics"]);
                        });
                        if movement_supported
                            && selected_mode
                                != (if was_dvd { 1 } else if was_ball { 2 } else { 0 })
                        {
                            window.dvd_mode = selected_mode == 1;
                            window.dvd_dragging = false;
                            window.ball_mode = selected_mode == 2;
                            if window.ball_mode && !was_ball {
                                window.ball_throw_dragging = false;
                                window.ball_throw_velocity = egui::Vec2::ZERO;
                                window.ball_velocity = egui::vec2(360.0, -220.0);
                                window.ball_angular_velocity = window.rolling_angular_velocity();
                                window.ball_time_accumulator = 0.0;
                                window.ball_dragging = false;
                            } else if was_ball && !window.ball_mode {
                                window.ball_throw_dragging = false;
                                window.ball_throw_velocity = egui::Vec2::ZERO;
                                window.ball_dragging = false;
                                window.ball_velocity = egui::Vec2::ZERO;
                                window.ball_angular_velocity = 0.0;
                                window.ball_time_accumulator = 0.0;
                            }
                            if window.dvd_mode && !was_dvd {
                                window.last_dvd_tick = Instant::now();
                            }
                            window.next_random_bounce = Instant::now()
                                + Duration::from_secs_f32(window.random_bounce_interval);
                        }
                        if !movement_supported {
                            section.label(
                                egui::RichText::new(
                                    "Automatic movement requires a platform with window-position control. Manual dragging remains available.",
                                )
                                .small()
                                .weak(),
                            );
                        }

                        if window.dvd_mode {
                            section.label("DVD speed");
                            section.add(
                                crate::ui_theme::BorderedSlider::new(
                                    egui::Slider::new(&mut window.dvd_speed, 0.1..=4.0)
                                        .suffix("×"),
                                ),
                            );
                            section.label("Rotation easing");
                            section.add(
                                crate::ui_theme::BorderedSlider::new(
                                    egui::Slider::new(
                                        &mut window.dvd_rotation_ease,
                                        0.1..=4.0,
                                    )
                                    .suffix(" s"),
                                ),
                            );
                            crate::ui_theme::switch(
                                section,
                                &mut window.dvd_circle_collision,
                                "Circular collision path",
                            );
                            section.label(egui::RichText::new("Monitor edge padding").strong());
                            for (index, label) in ["Left", "Top", "Right", "Bottom"]
                                .into_iter()
                                .enumerate()
                            {
                                section.label(label);
                                section.add(
                                    crate::ui_theme::BorderedSlider::new(
                                        egui::Slider::new(
                                            &mut window.dvd_edge_offsets[index],
                                            0.0..=1000.0,
                                        )
                                        .suffix(" pt"),
                                    ),
                                );
                            }
                        } else if window.ball_mode {
                            section.label("Gravity");
                            section.add(
                                crate::ui_theme::BorderedSlider::new(
                                    egui::Slider::new(&mut window.ball_gravity, 0.0..=2400.0)
                                        .suffix(" px/s²"),
                                ),
                            );
                            section.label("Bounciness");
                            section.add(
                                crate::ui_theme::BorderedSlider::new(
                                    egui::Slider::new(&mut window.ball_bounciness, 0.0..=1.0)
                                        ,
                                ),
                            );
                            section.label("Surface friction");
                            section.add(
                                crate::ui_theme::BorderedSlider::new(
                                    egui::Slider::new(&mut window.ball_friction, 0.0..=5.0)
                                        ,
                                ),
                            );
                            let was_rotating = window.ball_rotate;
                            if crate::ui_theme::switch(
                                section,
                                &mut window.ball_rotate,
                                "Rotate from movement and impacts",
                            ) && window.ball_rotate && !was_rotating
                            {
                                window.ball_angular_velocity = window.rolling_angular_velocity();
                            }
                            section.label(
                                egui::RichText::new(
                                    "Right-drag the image to throw it. Left-drag moves the pop-out window.",
                                )
                                .small()
                                .weak(),
                            );
                            section.label(
                                egui::RichText::new(
                                    "Surface friction transfers linear motion into spin at collisions.",
                                )
                                .small()
                                .weak(),
                            );
                        }
                        section.add_space(4.0);
                    });

                    if window.dvd_mode || window.ball_mode {
                    panel_section(scroll_ui, ("popout_settings_bounce", tab_id), SvgIcon::Transition, "Bounce behavior", false, |section| {
                        section.add_space(4.0);
                        crate::ui_theme::switch(
                            section,
                            &mut window.random_reflect_on_bounce,
                            "Randomize direction after a bounce",
                        );
                        crate::ui_theme::switch(
                            section,
                            &mut window.random_rotate_on_bounce,
                            "Randomize rotation after a bounce",
                        );
                        if crate::ui_theme::switch(
                            section,
                            &mut window.random_bounce_enabled,
                            "Add a timed random impulse",
                        ) {
                            window.next_random_bounce = Instant::now()
                                + Duration::from_secs_f32(
                                    window.random_bounce_interval.clamp(0.5, 30.0),
                                );
                        }
                        if window.random_bounce_enabled {
                            section.label("Interval");
                            section.add(crate::ui_theme::BorderedSlider::new(
                                egui::Slider::new(&mut window.random_bounce_interval, 0.5..=30.0)
                                    .suffix(" s"),
                            ));
                        }
                        section.add_space(4.0);
                    });
                    }

                    panel_section(scroll_ui, ("popout_settings_pointer", tab_id), SvgIcon::Input, "Pointer effects", false, |section| {
                        section.add_space(4.0);
                        crate::ui_theme::switch(
                            section,
                            &mut window.pass_near_enabled,
                            "Change opacity when pointer is near",
                        );
                        if window.pass_near_enabled {
                            section.label("Detection distance");
                            section.add(
                                crate::ui_theme::BorderedSlider::new(
                                    egui::Slider::new(
                                        &mut window.pass_near_distance,
                                        10.0..=500.0,
                                    )
                                    .suffix(" pt"),
                                ),
                            );
                            section.label("Nearby opacity");
                            section.add(
                                crate::ui_theme::BorderedSlider::new(
                                    egui::Slider::new(
                                        &mut window.pass_near_opacity,
                                        0.0..=100.0,
                                    )
                                    .suffix("%"),
                                ),
                            );
                        }
                        crate::ui_theme::switch(
                            section,
                            &mut window.pass_hover_enabled,
                            "Change opacity on hover",
                        );
                        if window.pass_hover_enabled {
                            section.label("Hover opacity");
                            section.add(
                                crate::ui_theme::BorderedSlider::new(
                                    egui::Slider::new(
                                        &mut window.pass_hover_opacity,
                                        0.0..=100.0,
                                    )
                                    .suffix("%"),
                                ),
                            );
                        }
                        if !window.click_through
                            && (window.pass_near_enabled || window.pass_hover_enabled)
                        {
                            section.label(
                                egui::RichText::new("These effects need click-through.").small().weak(),
                            );
                            if crate::app::ui::button(section, "Turn on click-through").clicked() {
                                window.click_through = true;
                            }
                        }
                        #[cfg(target_os = "linux")]
                        if !crate::platform::pointer::global_position_available()
                            && (window.pass_near_enabled || window.pass_hover_enabled)
                        {
                            section.label(
                                egui::RichText::new("Wayland cannot provide desktop-wide pointer coordinates for these effects.")
                                    .small()
                                    .weak(),
                            );
                        }
                        section.add_space(4.0);
                    });
                } else if is_open {
                    scroll_ui.label("The pop-out state is temporarily unavailable.");
                } else {
                    scroll_ui.label(
                        egui::RichText::new(
                            "Open the pop-out to configure its window, display, movement and pointer effects. You can load a saved preset before opening it.",
                        )
                        .small()
                        .weak(),
                    );
                }

                if let Some(message) = status_message.as_deref() {
                    scroll_ui.separator();
                    scroll_ui.label(
                        egui::RichText::new(message)
                            .color(crate::ui_theme::main_accent_color(ctx))
                            .small(),
                    );
                }
                scroll_ui.add_space(8.0);
            });

        ui.separator();
        ui.vertical_centered(|ui| {
            ui.label(
                egui::RichText::new(format!("JPEG Viewer v{}", env!("CARGO_PKG_VERSION")))
                    .small()
                    .weak(),
            );
        });

        if let Some(window) = window_guard.as_deref() {
            preset_snapshot = preset_from_window(window);
            // A pop-out only redraws when asked to.
            if before.as_ref() != Some(&preset_snapshot) {
                ctx.request_repaint_of(window.viewport_id);
            }
        }
        drop(window_guard);

        if is_open {
            self.presets.insert(tab_id, preset_snapshot.clone());
        }
        if close_sidebar {
            self.settings_sidebar_tab = None;
        }
        if close_requested {
            self.close_tab(tab_id);
        } else if open_requested && let Some(texture) = texture {
            self.open_tab(tab_id, texture, animation, source_pixels, ctx);
        }

        if request_save {
            self.save_dialog = Some(SaveDialogState {
                tab_id,
                preset: preset_snapshot,
                image_entry: image_entry.clone(),
                choice: if image_entry.is_some() {
                    SaveImageChoice::Link
                } else {
                    SaveImageChoice::PresetOnly
                },
            });
        }
        if request_load
            && let Some(path) = rfd::FileDialog::new()
                .add_filter("JPEG Viewer Pop-out preset", &["jvp"])
                .pick_file()
        {
            match jvp::load_jvp(&path) {
                Ok(document) => self.load_dialog = Some(LoadDialogState { tab_id, document }),
                Err(error) => self.status_message = Some(format!("Could not load .jvp: {error}")),
            }
        }
        self.render_jvp_dialogs(ctx);
    }
}
