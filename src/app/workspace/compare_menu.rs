//! Right-click menu for one split of the comparison view.
use crate::app::ui::{AppMenu, SvgIcon, switch_row};
use eframe::egui;

const MENU_WIDTH: f32 = 230.0;

#[derive(Clone, Copy)]
pub(super) enum ComparePaneContextAction {
    SetAnchor(usize),
    MoveLeft,
    MoveRight,
    MoveFirst,
    MoveLast,
    AlignPanZoom,
    AlignRotation,
    ResetView,
    ToggleSync,
    ToggleAnchors,
    ClearAnchors,
    ReplaceImage,
    OpenNewSplit,
    CloseSplit,
}

/// What the menu needs to know about the split it was opened on.
pub(super) struct PaneMenuState {
    pub index: usize,
    pub pane_count: usize,
    pub image_count: usize,
    /// Splits are stacked vertically instead of side by side.
    pub rows: bool,
    pub anchors_set: [bool; 2],
    pub can_align: bool,
    pub synced: bool,
    pub show_anchors: bool,
}

/// Draws the menu and returns the command that was chosen, if any.
pub(super) fn pane_menu(
    ui: &mut egui::Ui,
    state: &PaneMenuState,
) -> Option<ComparePaneContextAction> {
    use ComparePaneContextAction as Action;
    const ALIGN_HINT: &str = "Set both anchors on at least two splits first.";

    let mut chosen = None;
    ui.set_min_width(MENU_WIDTH);
    ui.set_max_width(MENU_WIDTH);
    heading(
        ui,
        &format!("Split {} of {}", state.index + 1, state.pane_count),
    );

    // Anchors are placed where the menu was opened.
    ui.label("Place anchor here");
    ui.horizontal(|ui| {
        let width = (ui.available_width() - ui.spacing().item_spacing.x) / 2.0;
        for (point, set) in state.anchors_set.into_iter().enumerate() {
            let mark = if set { "●" } else { "○" };
            let label = format!("{mark}  Anchor {}", point + 1);
            let help = if set {
                "Already set. Click to move it here."
            } else {
                "Not set yet."
            };
            if segment(ui, width, true, &label)
                .on_hover_text(help)
                .clicked()
            {
                chosen = Some(Action::SetAnchor(point));
            }
        }
    });
    for (icon, label, action) in [
        (SvgIcon::Fit, "Align pan + zoom", Action::AlignPanZoom),
        (
            SvgIcon::RotateRight,
            "Align rotation",
            Action::AlignRotation,
        ),
    ] {
        if AppMenu::icon_item_enabled(ui, state.can_align, icon, label)
            .on_disabled_hover_text(ALIGN_HINT)
            .clicked()
        {
            chosen = Some(action);
        }
    }
    let has_anchors = state.anchors_set.contains(&true);
    if AppMenu::icon_item_enabled(ui, has_anchors, SvgIcon::ContextDelete, "Clear anchors")
        .clicked()
    {
        chosen = Some(Action::ClearAnchors);
    }

    AppMenu::separator(ui);
    let mut show_anchors = state.show_anchors;
    if switch_row(ui, &mut show_anchors, "Show anchors") {
        chosen = Some(Action::ToggleAnchors);
    }
    let mut synced = state.synced;
    if switch_row(ui, &mut synced, "Sync this split") {
        chosen = Some(Action::ToggleSync);
    }
    if AppMenu::icon_item(ui, SvgIcon::Undo, "Reset view").clicked() {
        chosen = Some(Action::ResetView);
    }

    AppMenu::separator(ui);
    heading(ui, "Move split");
    ui.horizontal(|ui| {
        let width = (ui.available_width() - 3.0 * ui.spacing().item_spacing.x) / 4.0;
        let (back, forward) = if state.rows {
            ("Up", "Down")
        } else {
            ("Left", "Right")
        };
        let not_first = state.index > 0;
        let not_last = state.index + 1 < state.image_count;
        for (label, enabled, action) in [
            ("First", not_first, Action::MoveFirst),
            (back, not_first, Action::MoveLeft),
            (forward, not_last, Action::MoveRight),
            ("Last", not_last, Action::MoveLast),
        ] {
            if segment(ui, width, enabled, label).clicked() {
                chosen = Some(action);
            }
        }
    });

    AppMenu::separator(ui);
    for (icon, label, action) in [
        (SvgIcon::OpenFile, "Replace image…", Action::ReplaceImage),
        (SvgIcon::ContextCompare, "Add split", Action::OpenNewSplit),
        (SvgIcon::CaptionClose, "Close split", Action::CloseSplit),
    ] {
        if AppMenu::icon_item(ui, icon, label).clicked() {
            chosen = Some(action);
        }
    }

    if chosen.is_some() {
        ui.close();
    }
    chosen
}

fn heading(ui: &mut egui::Ui, text: &str) {
    ui.label(egui::RichText::new(text).weak().small());
}

/// One of several equally wide, outlined buttons sharing a row.
fn segment(ui: &mut egui::Ui, width: f32, enabled: bool, label: &str) -> egui::Response {
    let outline = ui.visuals().weak_text_color().gamma_multiply(0.4);
    let button = egui::Button::new(label)
        .frame_when_inactive(true)
        .stroke(egui::Stroke::new(1.0, outline))
        .min_size(egui::vec2(width, 28.0));
    ui.add_enabled(enabled, button)
}
