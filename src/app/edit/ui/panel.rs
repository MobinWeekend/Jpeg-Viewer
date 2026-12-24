//! Main Edit sidebar, adjustment controls, crop settings, and save dialogs.
use super::controls::{
    EditAction, adjustment_slider, edit_button, edit_button_tooltip, edit_icon_button,
    edit_icon_only_button, edit_section, edit_small_button,
};
use super::crop_geometry::*;
use super::curve_editor::{cached_histogram, curve_editor};
use crate::app::edit::crop::{CropSpec, PerspectiveQuad};
use crate::app::edit::session::{EditOutputFormat, EditSession, ImageAdjustments};
use crate::app::types::ViewerApp;
use eframe::egui;

impl ViewerApp {
    pub fn render_editing_ui(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let mut editing_sidebar_open = self.show_edit_menu;
        let editing_sidebar_open_before_panel = editing_sidebar_open;
        let parent_clip = ui.clip_rect();
        let mut action = None;
        let dimensions = self
            .edit_session
            .as_ref()
            .map(|session| session.image.dimensions());
        let crop_dimensions = self
            .edit_session
            .as_ref()
            .map(EditSession::crop_source_dimensions);
        let warp_applied = self
            .edit_session
            .as_ref()
            .is_some_and(EditSession::warp_applied);
        let crop_mode_before = self.crop_tool_active;
        let can_undo = self
            .edit_session
            .as_ref()
            .is_some_and(EditSession::can_undo);
        let can_redo = self
            .edit_session
            .as_ref()
            .is_some_and(EditSession::can_redo);
        let dirty = self
            .edit_session
            .as_ref()
            .is_some_and(|session| session.dirty);
        let has_structural_edits = self
            .edit_session
            .as_ref()
            .is_some_and(EditSession::has_structural_edits);
        let source_path = self
            .edit_session
            .as_ref()
            .map(|session| session.source_path.clone());
        let mut adjustments = self
            .edit_session
            .as_ref()
            .map(|session| session.adjustments)
            .unwrap_or_default();
        let original_adjustments = adjustments;
        let mut adjustments_changed = false;
        let mut adjustment_dragging = false;
        let mut adjustment_drag_stopped = false;
        let mut reset_adjustments_clicked = false;
        let mut output_format = self.edit_output_format;
        let mut quality = self.save_quality;
        let mut crop_tool_active = self.crop_tool_active;
        let mut crop_x = self.crop_x;
        let mut crop_y = self.crop_y;
        let mut crop_width = self.crop_width;
        let mut crop_height = self.crop_height;
        let mut crop_selection = self.crop_selection;
        let mut crop_rotation_deg = self.crop_rotation_deg;
        let mut crop_aspect_ratio = self.crop_aspect_ratio;
        let mut crop_keep_original_ratio = self.crop_keep_original_ratio;
        let mut crop_aspect_locked = self.crop_aspect_locked;
        let mut crop_resize_from_center = self.crop_resize_from_center;
        let mut crop_allow_out_of_bounds = self.crop_allow_out_of_bounds;
        let mut crop_background_preset = self.crop_background_preset;
        let mut crop_custom_background = self.crop_custom_background;
        let mut crop_blurred_fill = self.crop_blurred_fill;
        let mut crop_background_blur_amount = self.crop_background_blur_amount;
        let mut crop_background_blur_opacity = self.crop_background_blur_opacity;
        let mut perspective_tool_active = self.perspective_tool_active;
        let mut perspective_corners = self.perspective_corners;

        let sidebar_settings = self.settings_manager.get().clone();
        let target_width = sidebar_settings.settings_sidebar_width.clamp(280.0, 560.0);
        let default_width = target_width;
        let sidebar_background = crate::ui_theme::sidebar_background_color(
            ctx,
            &sidebar_settings.main_view_background,
            sidebar_settings.main_view_background_opacity,
        );
        let sidebar_frame = egui::Frame::side_top_panel(&ctx.global_style())
            .fill(sidebar_background)
            .stroke(egui::Stroke::NONE);
        let panel_response = egui::Panel::right("edit_tools_sidebar")
            .resizable(true)
            .default_size(default_width)
            .size_range(280.0..=560.0)
            .frame(sidebar_frame)
            .show_collapsible(ui, &mut editing_sidebar_open, |ui| {
                crate::app::ui::theme_assets::paint_sidebar_texture(ui);
                if sidebar_settings.tricks_backdrop_enabled {
                    let sidebar_clip = ui.painter().clip_rect();
                    let backdrop_rect = crate::app::ui::tricks_backdrop_window_rect(ctx, sidebar_clip);
                    self.paint_tricks_backdrop(
                        ui.painter(),
                        sidebar_clip,
                        backdrop_rect,
                        crate::ui_theme::main_accent_color(ctx),
                        sidebar_settings.tricks_backdrop_tint,
                        sidebar_settings.tricks_backdrop_opacity,
                    );
                }
                ui.horizontal(|ui| {
                    ui.heading("Image editor");
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if edit_icon_only_button(
                            ui,
                            crate::app::ui::SvgIcon::CaptionClose,
                            "Exit edit mode; keep this working copy",
                        ).clicked() {
                            action = Some(EditAction::ExitMode);
                        }
                    });
                });

                if let (Some((width, height)), Some(path)) = (dimensions, source_path.as_ref()) {
                    // File, state and history stay in view while the tools scroll.
                    let full_filename = path
                        .file_name()
                        .unwrap_or_default()
                        .to_string_lossy()
                        .into_owned();
                    ui.add(egui::Label::new(
                        egui::RichText::new(&full_filename).strong(),
                    ).truncate()).on_hover_text(&full_filename);
                    ui.horizontal(|ui| {
                        ui.weak(format!("{width} × {height}"));
                        ui.separator();
                        if dirty {
                            ui.colored_label(ui.visuals().warn_fg_color, "● Unsaved changes");
                        } else {
                            ui.weak("No unsaved changes");
                        }
                    });
                    ui.horizontal_wrapped(|ui| {
                        if edit_icon_button(ui, crate::app::ui::SvgIcon::Undo, "Undo", can_undo).clicked() {
                            action = Some(EditAction::Undo);
                        }
                        if edit_icon_button(ui, crate::app::ui::SvgIcon::Redo, "Redo", can_redo).clicked() {
                            action = Some(EditAction::Redo);
                        }
                        if edit_icon_button(ui, crate::app::ui::SvgIcon::Reset, "Reset All", true).clicked() {
                            action = Some(EditAction::Reset);
                        }
                    });
                    ui.separator();

                    // The save actions are pinned below the scrolling tools.
                    let footer_id = egui::Id::unique("edit_footer_height");
                    let footer_height = ui
                        .ctx()
                        .data(|data| data.get_temp::<f32>(footer_id))
                        .unwrap_or(110.0);
                    egui::ScrollArea::vertical()
                        .auto_shrink([false, false])
                        .max_height((ui.available_height() - footer_height).max(80.0))
                        .show(ui, |ui| {
                        edit_section(ui, crate::app::ui::SvgIcon::RotateRight, "Transform", true, |ui| {
                    ui.horizontal_wrapped(|ui| {
                        if edit_icon_button(ui, crate::app::ui::SvgIcon::RotateLeft, "Rotate left", true).clicked() {
                            action = Some(EditAction::RotateLeft);
                        }
                        if edit_icon_button(ui, crate::app::ui::SvgIcon::RotateRight, "Rotate right", true).clicked() {
                            action = Some(EditAction::RotateRight);
                        }
                    });
                    ui.horizontal_wrapped(|ui| {
                        if edit_icon_button(ui, crate::app::ui::SvgIcon::FlipHorizontal, "Flip H", true).clicked() {
                            action = Some(EditAction::FlipHorizontal);
                        }
                        if edit_icon_button(ui, crate::app::ui::SvgIcon::FlipVertical, "Flip V", true).clicked() {
                            action = Some(EditAction::FlipVertical);
                        }
                    });

                        });
                        edit_section(ui, crate::app::ui::SvgIcon::Crop, "Crop and perspective", true, |ui| {
                    let (crop_source_width, crop_source_height) =
                        crop_dimensions.unwrap_or((width, height));

                    let crop_button = ui.add(
                        crate::app::ui::AppButton::new("Crop")
                            .icon(crate::app::ui::SvgIcon::Crop)
                            .tooltip(edit_button_tooltip("Crop"))
                            .selected(crop_tool_active && !perspective_tool_active)
                            .min_size(egui::vec2(ui.available_width(), 0.0)),
                    );
                    if crop_button.clicked() {
                        if crop_tool_active
                            && !perspective_tool_active
                            && crop_selection.is_some()
                        {
                            crop_tool_active = false;
                        } else {
                            crop_tool_active = true;
                            perspective_tool_active = false;
                            perspective_corners = None;
                            if crop_selection.is_none() {
                                // Starting a fresh rectangle always selects the complete
                                // crop source, so the first frame is ready to apply.
                                crop_x = 0.0;
                                crop_y = 0.0;
                                crop_width = crop_source_width as f32;
                                crop_height = crop_source_height as f32;
                                crop_rotation_deg = 0.0;
                                crop_selection = Some([
                                    0.0,
                                    0.0,
                                    crop_source_width as f32,
                                    crop_source_height as f32,
                                ]);
                            }
                        }
                    }
                    let perspective_button = ui.add_enabled(
                        !warp_applied,
                        crate::app::ui::AppButton::new("Perspective (4 corners)")
                            .icon(crate::app::ui::SvgIcon::Crop)
                            .tooltip(edit_button_tooltip("Perspective document crop"))
                            .selected(perspective_tool_active)
                            .min_size(egui::vec2(ui.available_width(), 0.0)),
                    );
                    if perspective_button.clicked() {
                        if perspective_tool_active {
                            perspective_tool_active = false;
                            crop_tool_active = false;
                        } else {
                            crop_tool_active = true;
                            perspective_tool_active = true;
                            if perspective_corners.is_none() {
                                perspective_corners = Some(if let Some([x, y, width, height]) = crop_selection {
                                    PerspectiveQuad {
                                        points: CropSpec::new(x, y, width, height, crop_rotation_deg)
                                            .corners(),
                                    }
                                } else {
                                    PerspectiveQuad::default_for_image(
                                        crop_source_width,
                                        crop_source_height,
                                    )
                                });
                            }
                        }
                    }

                    if warp_applied {
                        ui.horizontal_wrapped(|ui| {
                            if edit_button(ui, "Undo warp").clicked() {
                                action = Some(EditAction::UndoWarp);
                            }
                            if edit_button(ui, "New warp").clicked() {
                                action = Some(EditAction::NewWarp);
                            }
                        });
                    } else if perspective_tool_active {
                        if edit_button(ui, "Apply perspective").clicked() {
                            action = Some(EditAction::PerspectiveWarp);
                        }
                    }
                    if !perspective_tool_active && (crop_tool_active || crop_selection.is_some()) {
                        if let Some([x, y, crop_w, crop_h]) = crop_selection {
                            ui.label(format!(
                                "Selection: {:.0} × {:.0} at ({:.1}, {:.1})",
                                crop_w, crop_h, x, y
                            ));
                            ui.horizontal(|ui| {
                                if edit_button(ui, "Apply crop").clicked() {
                                    action = Some(EditAction::Crop);
                                }
                                if edit_small_button(ui, "Clear").clicked() {
                                    crop_selection = None;
                                    crop_x = 0.0;
                                    crop_y = 0.0;
                                    crop_width = crop_source_width as f32;
                                    crop_height = crop_source_height as f32;
                                    crop_rotation_deg = 0.0;
                                    perspective_corners = None;
                                }
                            });
                        } else {
                            ui.small("No area selected. Pick a ratio to create one.");
                        }
                    }

                    if crop_tool_active || perspective_tool_active || crop_selection.is_some() {
                    ui.separator();
                    let mut preset_changed = false;
                    let original_aspect_ratio = crop_source_width as f32
                        / crop_source_height.max(1) as f32;
                    if crop_keep_original_ratio {
                        // The crop source can change after rotation or resize.
                        // Keep this option tied to the current source, not a stale ratio.
                        crop_aspect_ratio = Some(original_aspect_ratio);
                    }
                    let current_preset_label = if crop_keep_original_ratio {
                        "Keep original ratio"
                    } else {
                        crop_aspect_ratio
                            .and_then(|ratio| {
                                crate::app::aspect_ratio::CROP_PRESETS
                                    .iter()
                                    .find(|preset| (preset.ratio - ratio).abs() < 0.0001)
                                    .map(|preset| preset.label)
                            })
                            .unwrap_or("Free")
                    };
                    let aspect_ratio_combo = egui::ComboBox::from_id_salt("edit_crop_aspect_ratio")
                        .selected_text(current_preset_label)
                        .width(ui.available_width())
                        .show_ui(ui, |ui| {
                            if ui
                                .selectable_label(
                                    crop_aspect_ratio.is_none() && !crop_keep_original_ratio,
                                    "Free",
                                )
                                .clicked()
                            {
                                crop_aspect_ratio = None;
                                crop_keep_original_ratio = false;
                                preset_changed = true;
                            }
                            if ui
                                .selectable_label(crop_keep_original_ratio, "Keep original ratio")
                                .clicked()
                            {
                                crop_aspect_ratio = Some(original_aspect_ratio);
                                crop_keep_original_ratio = true;
                                preset_changed = true;
                            }
                            for preset in crate::app::aspect_ratio::CROP_PRESETS {
                                let selected = !crop_keep_original_ratio
                                    && crop_aspect_ratio.is_some_and(|ratio| {
                                        (preset.ratio - ratio).abs() < 0.0001
                                    });
                                if ui.selectable_label(selected, preset.label).clicked() {
                                    crop_aspect_ratio = Some(preset.ratio);
                                    crop_keep_original_ratio = false;
                                    preset_changed = true;
                                }
                            }
                        });
                    aspect_ratio_combo.response
                        .on_hover_cursor(egui::CursorIcon::PointingHand)
                        .on_hover_text("Choose Free, the source image ratio, or a preset crop ratio.");
                    if preset_changed {
                        crop_aspect_locked = crop_aspect_ratio.is_some();
                        if !perspective_tool_active {
                            perspective_corners = None;
                        }
                        if crop_aspect_ratio.is_some() {
                            crop_tool_active = true;
                            if !perspective_tool_active {
                                apply_crop_aspect_preset(
                                    &mut crop_selection,
                                    &mut crop_x,
                                    &mut crop_y,
                                    &mut crop_width,
                                    &mut crop_height,
                                    crop_rotation_deg,
                                    crop_aspect_ratio,
                                    crop_source_width,
                                    crop_source_height,
                                );
                            }
                        }
                    }
                    if !perspective_tool_active {
                        crate::ui_theme::switch(
                            ui,
                            &mut crop_aspect_locked,
                            "Lock aspect ratio while resizing",
                        );
                        crate::ui_theme::switch(
                            ui,
                            &mut crop_resize_from_center,
                            "Resize from center",
                        );
                        if crop_resize_from_center {
                            ui.small("Resizing any handle scales the rectangle evenly around its center.");
                        }
                    } else if crop_aspect_ratio.is_some() {
                        ui.small("The selected preset sets the rectified document's output ratio.");
                    } else {
                        ui.small("Output dimensions are estimated from the selected document edges.");
                    }

                    let allow_bounds_changed = crate::ui_theme::switch(
                        ui,
                        &mut crop_allow_out_of_bounds,
                        "Allow crop outside image bounds",
                    );
                    if allow_bounds_changed && !crop_allow_out_of_bounds {
                        if let Some([x, y, crop_w, crop_h]) = crop_selection {
                            let constrained = clamp_crop_spec(
                                CropSpec::new(x, y, crop_w, crop_h, crop_rotation_deg),
                                crop_source_width,
                                crop_source_height,
                            );
                            crop_x = constrained.x;
                            crop_y = constrained.y;
                            crop_width = constrained.width;
                            crop_height = constrained.height;
                            crop_selection = Some([
                                constrained.x,
                                constrained.y,
                                constrained.width,
                                constrained.height,
                            ]);
                        }
                        if let Some(quad) = perspective_corners {
                            let points = quad.points.map(|[x, y]| [
                                x.clamp(0.0, crop_source_width as f32),
                                y.clamp(0.0, crop_source_height as f32),
                            ]);
                            let constrained = PerspectiveQuad { points };
                            if constrained.validate(crop_source_width, crop_source_height).is_ok() {
                                perspective_corners = Some(constrained);
                            } else {
                                perspective_corners = Some(PerspectiveQuad::default_for_image(
                                    crop_source_width,
                                    crop_source_height,
                                ));
                            }
                        }
                    }

                    if crop_allow_out_of_bounds {
                        ui.horizontal(|ui| {
                            ui.label("Outside background");
                            let selected = match crop_background_preset {
                                1 => "White",
                                2 => "Custom",
                                _ => "Black",
                            };
                            egui::ComboBox::from_id_salt("edit_crop_background_color")
                                .selected_text(selected)
                                .show_ui(ui, |ui| {
                                    ui.selectable_value(&mut crop_background_preset, 0, "Black");
                                    ui.selectable_value(&mut crop_background_preset, 1, "White");
                                    ui.selectable_value(&mut crop_background_preset, 2, "Custom");
                                });
                        });
                        if crop_background_preset == 2 {
                            ui.horizontal(|ui| {
                                ui.label("Custom color");
                                ui.color_edit_button_srgba(&mut crop_custom_background)
                                    .on_hover_text("Choose a custom solid color for pixels outside the source image.");
                            });
                        }
                        crate::ui_theme::switch(
                            ui,
                            &mut crop_blurred_fill,
                            "Fill outside with blurred image",
                        );
                        if crop_blurred_fill {
                            ui.add(
                                egui::Slider::new(&mut crop_background_blur_amount, 0.0..=50.0)
                                    .text("Blur amount"),
                            );
                            ui.add(
                                egui::Slider::new(&mut crop_background_blur_opacity, 0.0..=100.0)
                                    .text("Blur opacity (%)"),
                            );
                        }
                    }

                    if crop_tool_active {
                        if perspective_tool_active {
                            ui.small("Drag the four document corners into place. Apply Perspective to flatten the quadrilateral.");
                        } else {
                            ui.small("Drag inside the region to move it. Drag an edge/corner handle to resize; hold Ctrl to preserve the current ratio. Drag the rotation handle; hold Ctrl to snap to 15° steps.");
                        }
                    }

                    if !perspective_tool_active {
                        let coordinates_section = ui.collapsing("Enter crop coordinates", |ui| {
                            let (max_width, max_height) = (crop_source_width, crop_source_height);
                            let mut numeric_crop_changed = false;
                            ui.horizontal(|ui| {
                                let x_limit = if crop_allow_out_of_bounds { max_width as f32 * 2.0 } else { max_width as f32 };
                                let y_limit = if crop_allow_out_of_bounds { max_height as f32 * 2.0 } else { max_height as f32 };
                                let response = ui.add(egui::DragValue::new(&mut crop_x).range(-x_limit..=x_limit));
                                numeric_crop_changed |= response.changed();
                                response.on_hover_cursor(egui::CursorIcon::ResizeHorizontal);
                                ui.label("Y");
                                let response = ui.add(egui::DragValue::new(&mut crop_y).range(-y_limit..=y_limit));
                                numeric_crop_changed |= response.changed();
                                response.on_hover_cursor(egui::CursorIcon::ResizeHorizontal);
                            });
                            ui.horizontal(|ui| {
                                let crop_width_limit = max_width.max(1) as f32 * if crop_allow_out_of_bounds { 3.0 } else { 1.0 };
                                let crop_height_limit = max_height.max(1) as f32 * if crop_allow_out_of_bounds { 3.0 } else { 1.0 };
                                ui.label("W");
                                let response = ui.add(egui::DragValue::new(&mut crop_width).range(1.0..=crop_width_limit));
                                numeric_crop_changed |= response.changed();
                                response.on_hover_cursor(egui::CursorIcon::ResizeHorizontal);
                                ui.label("H");
                                let response = ui.add(egui::DragValue::new(&mut crop_height).range(1.0..=crop_height_limit));
                                numeric_crop_changed |= response.changed();
                                response.on_hover_cursor(egui::CursorIcon::ResizeHorizontal);
                            });
                            ui.horizontal(|ui| {
                                ui.label("Rotation");
                                let rotation_response = ui.add(
                                    egui::DragValue::new(&mut crop_rotation_deg)
                                        .speed(0.1)
                                        .range(-180.0..=180.0)
                                        .suffix("°"),
                                );
                                let rotation_changed = rotation_response.changed();
                                rotation_response.on_hover_cursor(egui::CursorIcon::ResizeHorizontal);
                                if rotation_changed {
                                    perspective_corners = None;
                                    numeric_crop_changed = true;
                                }
                            });
                            if numeric_crop_changed {
                                perspective_corners = None;
                                let width_limit = max_width.max(1) as f32 * if crop_allow_out_of_bounds { 3.0 } else { 1.0 };
                                let height_limit = max_height.max(1) as f32 * if crop_allow_out_of_bounds { 3.0 } else { 1.0 };
                                crop_width = crop_width.max(1.0).min(width_limit);
                                crop_height = crop_height.max(1.0).min(height_limit);
                                if crop_aspect_locked
                                    && let Some(ratio) = crop_aspect_ratio
                                {
                                    let region = fit_region_to_ratio(
                                        [crop_x, crop_y, crop_width, crop_height],
                                        ratio,
                                        max_width,
                                        max_height,
                                    );
                                    crop_x = region[0];
                                    crop_y = region[1];
                                    crop_width = region[2];
                                    crop_height = region[3];
                                }
                                let constrained = constrain_crop_spec(
                                    CropSpec::new(
                                        crop_x, crop_y, crop_width, crop_height, crop_rotation_deg,
                                    ),
                                    max_width,
                                    max_height,
                                    crop_allow_out_of_bounds,
                                );
                                crop_x = constrained.x;
                                crop_y = constrained.y;
                                crop_width = constrained.width.max(1.0);
                                crop_height = constrained.height.max(1.0);
                                crop_selection = Some([crop_x, crop_y, crop_width, crop_height]);
                            }
                        });
                        coordinates_section
                            .header_response
                            .on_hover_cursor(egui::CursorIcon::PointingHand);
                    } else {
                        ui.small("Perspective mode uses four independent corner handles; rectangle controls are disabled.");
                    }
                    }
                        });
                        edit_section(ui, crate::app::ui::SvgIcon::Brightness, "Colour", true, |ui| {
                    if crate::ui_theme::switch(ui, &mut adjustments.per_channel, "Independent RGB controls") {
                        adjustments_changed = true;
                    }
                    let mut slider = |ui: &mut egui::Ui, icon, label: &str, value: &mut i32, range, default| {
                        let (changed, dragged, released) =
                            adjustment_slider(ui, icon, label, value, range, default);
                        adjustments_changed |= changed;
                        adjustment_dragging |= dragged;
                        adjustment_drag_stopped |= released;
                    };
                    if adjustments.per_channel {
                        for (index, name) in ["Red", "Green", "Blue"].iter().enumerate() {
                            slider(ui, crate::app::ui::SvgIcon::Brightness, &format!("{name} brightness"), &mut adjustments.brightness_rgb[index], -100..=100, 0);
                            slider(ui, crate::app::ui::SvgIcon::Contrast, &format!("{name} contrast"), &mut adjustments.contrast_rgb[index], -100..=100, 0);
                        }
                    } else {
                        slider(ui, crate::app::ui::SvgIcon::Brightness, "Brightness", &mut adjustments.brightness, -100..=100, 0);
                        slider(ui, crate::app::ui::SvgIcon::Contrast, "Contrast", &mut adjustments.contrast, -100..=100, 0);
                    }
                    slider(ui, crate::app::ui::SvgIcon::Saturation, "Saturation", &mut adjustments.saturation, 0..=200, 100);
                    slider(ui, crate::app::ui::SvgIcon::Hue, "Hue", &mut adjustments.hue, -180..=180, 0);
                    ui.add_space(4.0);
                    if edit_icon_button(ui, crate::app::ui::SvgIcon::Reset, "Reset colour adjustments", true).clicked() {
                        adjustments = ImageAdjustments::default();
                        reset_adjustments_clicked = true;
                        adjustments_changed = adjustments != original_adjustments;
                    }
                        });
                        edit_section(ui, crate::app::ui::SvgIcon::Contrast, "Curves", false, |ui| {
                    let histogram = self
                        .edit_session
                        .as_ref()
                        .map(|session| cached_histogram(ui.ctx(), &session.image));
                    let (changed, dragged, released) =
                        curve_editor(ui, &mut adjustments.curves, histogram.as_deref());
                    adjustments_changed |= changed;
                    adjustment_dragging |= dragged;
                    adjustment_drag_stopped |= released;
                        });
                        edit_section(ui, crate::app::ui::SvgIcon::Resize, "Resize", false, |ui| {
                    if self.resize_width == 0 || self.resize_height == 0 {
                        self.resize_width = width;
                        self.resize_height = height;
                    }
                    let mut resize_width = self.resize_width.max(1);
                    let mut resize_height = self.resize_height.max(1);
                    let mut resize_linked = self.resize_linked;
                    crate::ui_theme::switch(ui, &mut resize_linked, "Keep aspect ratio");
                    let aspect = width as f64 / height.max(1) as f64;
                    let mut width_changed = false;
                    let mut height_changed = false;
                    ui.horizontal(|ui| {
                        ui.label("Width (px)");
                        let response = ui.add(egui::DragValue::new(&mut resize_width).range(1..=u32::MAX));
                        width_changed = response.changed();
                        response.on_hover_cursor(egui::CursorIcon::ResizeHorizontal);
                    });
                    ui.horizontal(|ui| {
                        ui.label("Height (px)");
                        let response = ui.add(egui::DragValue::new(&mut resize_height).range(1..=u32::MAX));
                        height_changed = response.changed();
                        response.on_hover_cursor(egui::CursorIcon::ResizeHorizontal);
                    });
                    if resize_linked {
                        if width_changed {
                            resize_height = ((resize_width as f64 / aspect).round() as u32).max(1);
                        } else if height_changed {
                            resize_width = ((resize_height as f64 * aspect).round() as u32).max(1);
                        }
                    }
                    self.resize_width = resize_width;
                    self.resize_height = resize_height;
                    self.resize_linked = resize_linked;
                    if edit_button(ui, "Apply resize")
                        .on_hover_text("Resize can be undone. It becomes the new source for cropping.")
                        .clicked() {
                        action = Some(EditAction::Resize);
                    }
                    if ui
                        .add(
                            crate::app::ui::AppButton::new("Restore to original size")
                                .tooltip(edit_button_tooltip("Restore to original size"))
                                .enabled(has_structural_edits),
                        )
                        .clicked()
                    {
                        action = Some(EditAction::RestoreOriginalSize);
                    }
                        });
                        edit_section(ui, crate::app::ui::SvgIcon::Image, "Export options", false, |ui| {
                    let output_format_combo = egui::ComboBox::from_id_salt("edit_output_format")
                        .selected_text(output_format.label())
                        .width(ui.available_width())
                        .show_ui(ui, |ui| {
                            for format in EditOutputFormat::ALL {
                                ui.selectable_value(&mut output_format, format, format.label());
                            }
                        });
                    output_format_combo.response
                        .on_hover_cursor(egui::CursorIcon::PointingHand)
                        .on_hover_text("Choose the file format used when saving the edited image.");
                    match output_format {
                        EditOutputFormat::Jpeg => {
                            ui.add(crate::ui_theme::BorderedSlider::new(egui::Slider::new(&mut quality, 1..=100).text("JPEG quality")));
                            ui.small("Higher quality reduces compression artifacts and usually increases file size.");
                        }
                        EditOutputFormat::Png => { ui.label("PNG options"); ui.small("Lossless output; alpha is preserved. Encoder uses its default compression strategy."); }
                        EditOutputFormat::WebP => { ui.label("WebP options"); ui.small("Lossless WebP output; alpha is preserved."); }
                        EditOutputFormat::Tiff => { ui.label("TIFF options"); ui.small("TIFF output uses the encoder's default compression settings."); }
                        EditOutputFormat::Bmp => { ui.label("BMP options"); ui.small("Uncompressed bitmap output; alpha support depends on the source and encoder."); }
                        EditOutputFormat::Tga => { ui.label("TGA options"); ui.small("TGA output uses the encoder's default settings."); }
                        EditOutputFormat::Qoi => { ui.label("QOI options"); ui.small("Lossless output; alpha is preserved."); }
                    }

                        });
                        });

                    let footer = ui.vertical(|ui| {
                        ui.separator();
                        if let Some(status) = &self.edit_status {
                            ui.small(status);
                        }
                        if ui
                            .add(
                                crate::app::ui::AppButton::new("Save As…")
                                    .tooltip(edit_button_tooltip("Save As…"))
                                    .selected(true)
                                    .min_size(egui::vec2(ui.available_width(), 32.0)),
                            )
                            .clicked()
                        {
                            action = Some(EditAction::SaveAs);
                        }
                        ui.horizontal_wrapped(|ui| {
                            if edit_button(ui, "Overwrite original…").clicked() {
                                action = Some(EditAction::SaveOverwrite);
                            }
                            if edit_button(ui, "Discard working copy…").clicked() {
                                action = Some(EditAction::Discard);
                            }
                        });
                        ui.small("Saving re-encodes the image and can remove EXIF data.");
                    });
                    let height = footer.response.rect.height() + 8.0;
                    if (height - footer_height).abs() > 0.5 {
                        ui.ctx().data_mut(|data| data.insert_temp(footer_id, height));
                        ui.ctx().request_repaint();
                    }
                } else {
                    ui.label("Choose a supported, fully loaded image file to begin editing.");
                    if let Some(status) = &self.edit_status {
                        ui.separator();
                        ui.label(status);
                    }
                }
            });

        if let Some(panel_response) = panel_response {
            let panel_rect = panel_response.response.rect;
            self.right_sidebar_actual_width = panel_rect.intersect(parent_clip).width().max(0.0);
            let width = panel_rect.width().clamp(280.0, 560.0);
            let previous_width = self.settings_manager.get().settings_sidebar_width;
            if editing_sidebar_open
                && !ctx.input(|input| input.pointer.any_down())
                && (width - previous_width).abs() > 2.0
            {
                let _ = self
                    .settings_manager
                    .update(|settings| settings.settings_sidebar_width = width);
            }
        } else {
            self.right_sidebar_actual_width = 0.0;
        }

        self.edit_output_format = output_format;
        self.save_quality = quality.clamp(1, 100);
        self.crop_tool_active = crop_tool_active;
        self.crop_x = crop_x;
        self.crop_y = crop_y;
        self.crop_width = crop_width.max(1.0);
        self.crop_height = crop_height.max(1.0);
        self.crop_selection = crop_selection;
        self.crop_rotation_deg = crop_rotation_deg;
        self.crop_aspect_ratio = crop_aspect_ratio;
        self.crop_keep_original_ratio = crop_keep_original_ratio;
        self.crop_aspect_locked = crop_aspect_locked;
        self.crop_resize_from_center = crop_resize_from_center;
        self.crop_allow_out_of_bounds = crop_allow_out_of_bounds;
        self.crop_background_preset = crop_background_preset;
        self.crop_custom_background = crop_custom_background;
        self.crop_blurred_fill = crop_blurred_fill;
        self.crop_background_blur_amount = crop_background_blur_amount;
        self.crop_background_blur_opacity = crop_background_blur_opacity;
        self.perspective_tool_active = perspective_tool_active;
        self.perspective_corners = perspective_corners;

        if action.is_none() && self.crop_tool_active && !ctx.egui_wants_keyboard_input() {
            let (enter_pressed, escape_pressed) = ctx.input(|input| {
                (
                    input.key_pressed(egui::Key::Enter),
                    input.key_pressed(egui::Key::Escape),
                )
            });
            if escape_pressed {
                if let Some(state) = self.crop_drag_state.take() {
                    if let Some(spec) = state.original {
                        self.set_crop_spec_on_ui(spec);
                    } else {
                        self.crop_selection = None;
                    }
                }
                if let Some(state) = self.perspective_drag_state.take() {
                    self.perspective_corners = Some(PerspectiveQuad {
                        points: state.original_points,
                    });
                }
                if let Some(spec) = self.edit_session.as_ref().and_then(EditSession::crop_spec) {
                    self.set_crop_spec_on_ui(spec);
                } else {
                    self.crop_selection = None;
                }
                self.crop_tool_active = false;
                self.perspective_tool_active = false;
                self.crop_drag_start_image = None;
            } else if enter_pressed {
                if self.perspective_tool_active && self.perspective_corners.is_some() {
                    action = Some(EditAction::PerspectiveWarp);
                } else if self.crop_selection.is_some() {
                    action = Some(EditAction::Crop);
                }
            }
        }

        if adjustments_changed {
            if let Some(session) = self.edit_session.as_mut() {
                if !self.adjustment_gesture_active {
                    session.record_current_state();
                }
                session.set_adjustments(adjustments);
            }
            self.adjustment_gesture_active = adjustment_dragging;
            if self.crop_tool_active {
                self.refresh_crop_source_adjustment_preview(ctx, adjustment_dragging);
            } else {
                self.refresh_adjustment_preview(ctx, adjustment_dragging);
            }
            if reset_adjustments_clicked || !adjustment_dragging {
                self.adjustment_gesture_active = false;
            }
        }
        if adjustment_drag_stopped {
            self.adjustment_gesture_active = false;
            if self.crop_tool_active {
                self.refresh_crop_source_adjustment_preview(ctx, false);
            } else {
                self.refresh_adjustment_preview(ctx, false);
            }
        }

        if let Some(action) = action {
            match action {
                EditAction::RotateLeft => {
                    if let Some(session) = self.edit_session.as_mut() {
                        session.rotate_left();
                    }
                    self.crop_selection = None;
                    self.crop_rotation_deg = 0.0;
                    self.perspective_tool_active = false;
                    self.perspective_corners = None;
                    self.perspective_drag_state = None;
                    self.crop_tool_active = false;
                    self.refresh_edit_texture(ctx);
                }
                EditAction::RotateRight => {
                    if let Some(session) = self.edit_session.as_mut() {
                        session.rotate_right();
                    }
                    self.crop_selection = None;
                    self.crop_rotation_deg = 0.0;
                    self.perspective_tool_active = false;
                    self.perspective_corners = None;
                    self.perspective_drag_state = None;
                    self.crop_tool_active = false;
                    self.refresh_edit_texture(ctx);
                }
                EditAction::FlipHorizontal => {
                    if let Some(session) = self.edit_session.as_mut() {
                        session.flip_horizontal();
                    }
                    self.crop_selection = None;
                    self.crop_rotation_deg = 0.0;
                    self.perspective_tool_active = false;
                    self.perspective_corners = None;
                    self.perspective_drag_state = None;
                    self.crop_tool_active = false;
                    self.refresh_edit_texture(ctx);
                }
                EditAction::FlipVertical => {
                    if let Some(session) = self.edit_session.as_mut() {
                        session.flip_vertical();
                    }
                    self.crop_selection = None;
                    self.crop_rotation_deg = 0.0;
                    self.perspective_tool_active = false;
                    self.perspective_corners = None;
                    self.perspective_drag_state = None;
                    self.crop_tool_active = false;
                    self.refresh_edit_texture(ctx);
                }
                EditAction::Undo => {
                    if let Some(session) = self.edit_session.as_mut() {
                        session.undo();
                    }
                    self.crop_selection = None;
                    self.crop_tool_active = false;
                    self.perspective_tool_active = false;
                    self.crop_drag_state = None;
                    self.perspective_drag_state = None;
                    self.refresh_edit_texture(ctx);
                }
                EditAction::Redo => {
                    if let Some(session) = self.edit_session.as_mut() {
                        session.redo();
                    }
                    self.crop_selection = None;
                    self.crop_tool_active = false;
                    self.perspective_tool_active = false;
                    self.crop_drag_state = None;
                    self.perspective_drag_state = None;
                    self.refresh_edit_texture(ctx);
                }
                EditAction::Crop => {
                    let [x, y, width, height] = self.crop_selection.unwrap_or([
                        self.crop_x,
                        self.crop_y,
                        self.crop_width,
                        self.crop_height,
                    ]);
                    let spec = CropSpec::new(x, y, width, height, self.crop_rotation_deg);
                    let background_color = match self.crop_background_preset {
                        1 => [255, 255, 255, 255],
                        2 => self.crop_custom_background.to_array(),
                        _ => [0, 0, 0, 255],
                    };
                    let options = crate::app::edit::crop::CropRenderOptions {
                        allow_out_of_bounds: self.crop_allow_out_of_bounds,
                        background_color,
                        blurred_fill: self.crop_blurred_fill,
                        blur_amount: self.crop_background_blur_amount,
                        blur_opacity: (self.crop_background_blur_opacity / 100.0).clamp(0.0, 1.0),
                    };
                    let result = self
                        .edit_session
                        .as_mut()
                        .map(|session| session.crop_rotated_with_options(spec, options));
                    match result {
                        Some(Ok(())) => {
                            self.edit_status = Some("Crop applied to the working copy. Reopening Crop returns to its stable crop source.".into());
                            self.crop_tool_active = false;
                            self.perspective_tool_active = false;
                            self.perspective_corners = None;
                            self.crop_drag_state = None;
                            self.refresh_edit_texture(ctx);
                        }
                        Some(Err(error)) => self.edit_status = Some(error),
                        None => {}
                    }
                }
                EditAction::PerspectiveWarp => {
                    let quad = self.perspective_corners;
                    let ratio = self.crop_aspect_ratio;
                    let background_color = match self.crop_background_preset {
                        1 => [255, 255, 255, 255],
                        2 => self.crop_custom_background.to_array(),
                        _ => [0, 0, 0, 255],
                    };
                    let options = crate::app::edit::crop::CropRenderOptions {
                        allow_out_of_bounds: self.crop_allow_out_of_bounds,
                        background_color,
                        blurred_fill: self.crop_blurred_fill,
                        blur_amount: self.crop_background_blur_amount,
                        blur_opacity: (self.crop_background_blur_opacity / 100.0).clamp(0.0, 1.0),
                    };
                    let result = self.edit_session.as_mut().map(|session| {
                        let quad = quad
                            .ok_or_else(|| "Set the four perspective corners first.".to_string())?;
                        session.apply_warp_with_options(quad, ratio, options)
                    });
                    match result {
                        Some(Ok(())) => {
                            self.edit_status = Some("Perspective correction applied. Undo Warp restores the pre-warp image.".into());
                            self.crop_tool_active = false;
                            self.perspective_tool_active = false;
                            self.perspective_drag_state = None;
                            self.crop_selection = None;
                            self.crop_rotation_deg = 0.0;
                            self.sync_crop_ui_from_session();
                            self.refresh_edit_texture(ctx);
                        }
                        Some(Err(error)) => self.edit_status = Some(error),
                        None => {}
                    }
                }
                EditAction::UndoWarp => {
                    let undone = self
                        .edit_session
                        .as_mut()
                        .is_some_and(EditSession::undo_warp);
                    if undone {
                        self.crop_tool_active = false;
                        self.perspective_tool_active = false;
                        self.perspective_drag_state = None;
                        self.sync_crop_ui_from_session();
                        self.edit_status = Some("Warp undone. The original pre-warp image is restored; corner positions are retained.".into());
                        self.refresh_edit_texture(ctx);
                    }
                }
                EditAction::NewWarp => {
                    let undone = self
                        .edit_session
                        .as_mut()
                        .is_some_and(EditSession::undo_warp);
                    if undone {
                        self.sync_crop_ui_from_session();
                        self.crop_tool_active = true;
                        self.perspective_tool_active = true;
                        self.perspective_drag_state = None;
                        self.edit_status = Some("New warp started from the pre-warp image with your previous corner positions.".into());
                    }
                }
                EditAction::Resize => {
                    let result = self
                        .edit_session
                        .as_mut()
                        .map(|session| session.resize(self.resize_width, self.resize_height));
                    match result {
                        Some(Ok(())) => {
                            self.crop_selection = None;
                            self.crop_rotation_deg = 0.0;
                            self.perspective_tool_active = false;
                            self.perspective_corners = None;
                            self.perspective_drag_state = None;
                            self.crop_drag_state = None;
                            self.crop_tool_active = false;
                            self.crop_x = 0.0;
                            self.crop_y = 0.0;
                            self.crop_width = self.resize_width as f32;
                            self.crop_height = self.resize_height as f32;
                            self.edit_status = Some(format!(
                                "Resized working copy to {} × {} pixels.",
                                self.resize_width, self.resize_height
                            ));
                            self.refresh_edit_texture(ctx);
                        }
                        Some(Err(error)) => self.edit_status = Some(error),
                        None => {}
                    }
                }
                EditAction::RestoreOriginalSize => {
                    if let Some(session) = self.edit_session.as_mut() {
                        session.restore_to_original_size();
                    }
                    if let Some(session) = self.edit_session.as_ref() {
                        self.crop_x = 0.0;
                        self.crop_y = 0.0;
                        self.crop_width = session.original.width() as f32;
                        self.crop_height = session.original.height() as f32;
                        self.resize_width = session.original.width();
                        self.resize_height = session.original.height();
                    }
                    self.crop_selection = None;
                    self.crop_tool_active = false;
                    self.crop_drag_start_image = None;
                    self.crop_drag_state = None;
                    self.perspective_tool_active = false;
                    self.perspective_corners = None;
                    self.perspective_drag_state = None;
                    self.crop_rotation_deg = 0.0;
                    self.refresh_edit_texture(ctx);
                }
                EditAction::Reset => self.reset_all_edits(ctx),
                EditAction::SaveOverwrite => {
                    if let Some(session) = self.edit_session.as_ref() {
                        self.confirm_overwrite_path = Some(session.source_path.clone());
                        self.overwrite_is_save_as = false;
                    }
                }
                EditAction::SaveAs => self.request_save_as(ctx),
                EditAction::ExitMode => {
                    self.show_edit_menu = false;
                    self.crop_tool_active = false;
                    self.crop_drag_start_image = None;
                    self.crop_drag_state = None;
                    self.perspective_tool_active = false;
                    self.perspective_drag_state = None;
                    self.adjustment_gesture_active = false;
                    self.refresh_adjustment_preview(ctx, false);
                }
                EditAction::Discard => {
                    if dirty {
                        self.confirm_discard_edits = true;
                    } else {
                        self.restore_original_preview(ctx);
                    }
                }
            }
        }

        if crop_mode_before != self.crop_tool_active {
            if self.crop_tool_active {
                self.refresh_crop_source_texture(ctx);
            } else if !self.perspective_tool_active {
                self.refresh_edit_texture(ctx);
            }
        }

        if editing_sidebar_open != editing_sidebar_open_before_panel {
            self.show_edit_menu = editing_sidebar_open;
            if !editing_sidebar_open {
                self.crop_tool_active = false;
                self.crop_drag_start_image = None;
                self.crop_drag_state = None;
                self.perspective_tool_active = false;
                self.perspective_drag_state = None;
                self.adjustment_gesture_active = false;
                self.refresh_adjustment_preview(ctx, false);
            }
        }

        self.render_edit_confirmation_dialogs(ctx);
    }
}
