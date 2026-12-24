use crate::app::constants::{
    BTN_EDIT_ACTION_HEIGHT_MULTIPLIER, BTN_EDIT_ACTION_MIN_WIDTH_MULTIPLIER,
    BTN_EDIT_ICON_ONLY_SIZE, BTN_GSIZE,
};
use eframe::egui;

#[derive(Clone, Copy)]
pub(super) enum EditAction {
    RotateLeft,
    RotateRight,
    FlipHorizontal,
    FlipVertical,
    Undo,
    Redo,
    Crop,
    PerspectiveWarp,
    UndoWarp,
    NewWarp,
    Resize,
    RestoreOriginalSize,
    Reset,
    SaveOverwrite,
    SaveAs,
    ExitMode,
    Discard,
}

pub(super) fn edit_button_tooltip(label: &str) -> &'static str {
    match label {
        "Undo" => "Undo the last edit (Ctrl+Z).",
        "Redo" => "Redo the last undone edit (Ctrl+Shift+Z).",
        "Reset All" => "Reset the image and all editing adjustments.",
        "Restore to original size" => {
            "Restore the original pixel dimensions while keeping colour adjustments."
        }
        "Rotate left" => "Rotate the image 90° counter-clockwise.",
        "Rotate right" => "Rotate the image 90° clockwise.",
        "Flip H" => "Flip the image horizontally.",
        "Flip V" => "Flip the image vertically.",
        "Apply resize" => "Apply the selected output dimensions.",
        "Crop" => {
            "Create or adjust a rectangular crop. Ctrl-drag a resize handle to keep its ratio."
        }
        "Perspective document crop" => {
            "Correct perspective by positioning the four document corners."
        }
        "Apply crop" => "Apply the current rectangular crop to the working copy.",
        "Clear" => "Clear the rectangle selection. Starting Crop again selects the full image.",
        "Undo warp" => "Undo the perspective correction and restore the pre-warp image.",
        "New warp" => "Start another perspective correction from the pre-warp image.",
        "Apply perspective" => "Flatten the selected four-corner document region.",
        "Reset colour adjustments" => {
            "Reset brightness, contrast, saturation, hue, channel adjustments and curves."
        }
        "Save As…" => "Save the edited image to a new file without changing the source.",
        "Overwrite original…" | "Overwrite original" => {
            "Replace the source image with the edited result."
        }
        "Discard working copy…" => "Discard all unsaved edits and restore the source image.",
        "Overwrite" => "Confirm replacing the existing file.",
        "Cancel" => "Cancel this operation and keep the working copy.",
        "Discard" => "Discard the unsaved working copy and continue.",
        "Keep editing" => "Close this dialog and return to the current edits.",
        _ => "Perform this editing action.",
    }
}

pub(super) fn edit_button(ui: &mut egui::Ui, label: &str) -> egui::Response {
    crate::app::ui::button(ui, label).on_hover_text(edit_button_tooltip(label))
}

pub(super) fn edit_small_button(ui: &mut egui::Ui, label: &str) -> egui::Response {
    crate::app::ui::small_button(ui, label).on_hover_text(edit_button_tooltip(label))
}

/// Compact icon-and-label action used throughout the Edit sidebar.
/// Interaction and visual states are provided by the shared application button.
pub(super) fn edit_icon_button(
    ui: &mut egui::Ui,
    icon: crate::app::ui::SvgIcon,
    label: &str,
    enabled: bool,
) -> egui::Response {
    let text_size = crate::ui_theme::scaled_text_size(ui.ctx(), 12.0);
    let min_width = (BTN_GSIZE
        * crate::ui_theme::scaled_text_size(ui.ctx(), 1.0)
        * BTN_EDIT_ACTION_MIN_WIDTH_MULTIPLIER)
        .min(ui.available_width().max(1.0));

    ui.add(
        crate::app::ui::AppButton::new(egui::RichText::new(label).size(text_size))
            .icon(icon)
            .tooltip(edit_button_tooltip(label))
            .enabled(enabled)
            .min_size(egui::vec2(min_width, 0.0))
            .height_multiplier(BTN_EDIT_ACTION_HEIGHT_MULTIPLIER),
    )
}

pub(super) fn edit_icon_only_button(
    ui: &mut egui::Ui,
    icon: crate::app::ui::SvgIcon,
    tooltip: &str,
) -> egui::Response {
    ui.add(
        crate::app::ui::AppButton::icon_only(icon, tooltip)
            .compact()
            .min_size(egui::vec2(BTN_EDIT_ICON_ONLY_SIZE, BTN_EDIT_ICON_ONLY_SIZE))
            .tooltip(tooltip),
    )
}

/// A collapsible card grouping one kind of edit. Open state is remembered.
pub(super) fn edit_section(
    ui: &mut egui::Ui,
    icon: crate::app::ui::SvgIcon,
    title: &str,
    default_open: bool,
    add_contents: impl FnOnce(&mut egui::Ui),
) {
    let id = egui::Id::unique(("edit_section", title));
    let mut open = ui
        .ctx()
        .data(|data| data.get_temp::<bool>(id))
        .unwrap_or(default_open);
    egui::Frame::group(ui.style()).show(ui, |ui| {
        ui.set_width(ui.available_width());
        let (rect, response) = ui.allocate_exact_size(
            egui::vec2(ui.available_width(), 24.0),
            egui::Sense::click(),
        );
        response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, title));
        let color = ui.visuals().strong_text_color();
        let icon_rect = egui::Rect::from_center_size(
            egui::pos2(rect.left() + 9.0, rect.center().y),
            egui::Vec2::splat(17.0),
        );
        crate::app::ui::paint_svg_icon(ui, icon_rect, icon, color);
        ui.painter().text(
            egui::pos2(rect.left() + 26.0, rect.center().y),
            egui::Align2::LEFT_CENTER,
            title,
            egui::FontId::proportional(crate::ui_theme::scaled_text_size(ui.ctx(), 13.5)),
            color,
        );
        let center = egui::pos2(rect.right() - 9.0, rect.center().y);
        let tip = if open { -2.5 } else { 2.5 };
        ui.painter().add(egui::Shape::line(
            vec![
                center + egui::vec2(-5.0, -tip),
                center + egui::vec2(0.0, tip),
                center + egui::vec2(5.0, -tip),
            ],
            egui::Stroke::new(1.4, color),
        ));
        if response
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .clicked()
        {
            open = !open;
            ui.ctx().data_mut(|data| data.insert_temp(id, open));
        }
        if open {
            ui.add_space(4.0);
            add_contents(ui);
        }
    });
}

/// A labelled slider with its own reset. Returns (changed, dragged, released).
pub(super) fn adjustment_slider(
    ui: &mut egui::Ui,
    icon: crate::app::ui::SvgIcon,
    label: &str,
    value: &mut i32,
    range: std::ops::RangeInclusive<i32>,
    default: i32,
) -> (bool, bool, bool) {
    let mut reset = false;
    ui.horizontal(|ui| {
        let (rect, _) = ui.allocate_exact_size(egui::Vec2::splat(16.0), egui::Sense::hover());
        crate::app::ui::paint_svg_icon(ui, rect, icon, ui.visuals().text_color());
        ui.label(label);
        if *value != default {
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                reset = crate::app::ui::small_button(ui, "Reset").clicked();
            });
        }
    });
    if reset {
        *value = default;
    }
    ui.spacing_mut().slider_width = (ui.available_width() - 64.0).max(80.0);
    let response = ui.add(crate::ui_theme::BorderedSlider::new(
        egui::Slider::new(value, range).show_value(true),
    ));
    (
        reset || response.changed(),
        response.dragged(),
        response.drag_stopped(),
    )
}
