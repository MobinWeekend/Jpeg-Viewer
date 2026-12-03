//! Shared geometry and label layout helpers for queue-related thumbnail grids.
use eframe::egui;

/// Maximum side length of each thumbnail cell.
pub(super) const CELL_MAX: f32 = 240.0;
/// Minimum side length of each thumbnail cell.
pub(in crate::app::queues) const CELL_MIN: f32 = 64.0;
/// Gap between grid cells (both axes).
pub(in crate::app::queues) const GAP: f32 = 10.0;

/// Choose the number of columns and the card size.
///
/// Cards stay between CELL_MIN and CELL_MAX whenever the available width
/// permits it. The layout uses the fewest columns that can fill the width
/// without exceeding CELL_MAX.
pub(in crate::app::queues) fn fit_cards(available: f32, preferred_size: f32) -> (usize, f32) {
    let available = available.max(1.0);
    let preferred_size = preferred_size.clamp(CELL_MIN, CELL_MAX);
    if preferred_size < 112.0 {
        return (1, available.min(2048.0));
    }
    let columns = (((available + GAP) / (preferred_size + GAP)).floor() as usize)
        .max(1)
        .min(24);
    let cell_min = CELL_MIN.min(available);
    let card_size = ((available - GAP * (columns as f32 - 1.0)) / columns as f32)
        .min(preferred_size)
        .clamp(cell_min, CELL_MAX);
    (columns, card_size)
}

/// Keep a filename on one line and preserve both its beginning and extension
/// when the card is too narrow. The actual active button font is measured, so
/// proportional glyph widths cannot make the label wrap unexpectedly.
pub(in crate::app::queues) fn middle_ellipsis_to_width(
    ui: &egui::Ui,
    text: &str,
    max_width: f32,
    font: egui::FontId,
) -> String {
    let width = max_width.max(0.0);
    if width <= 0.0 || text.is_empty() {
        return String::new();
    }
    let measure = |value: &str| -> f32 {
        ui.painter()
            .layout_no_wrap(value.to_owned(), font.clone(), egui::Color32::PLACEHOLDER)
            .size()
            .x
    };
    if measure(text) <= width {
        return text.to_owned();
    }
    if measure("...") > width {
        return String::new();
    }

    let chars: Vec<char> = text.chars().collect();
    for retained in (2..chars.len()).rev() {
        // Favor the filename stem while preserving enough of the suffix to keep
        // extensions and similarly named files distinguishable.
        let left = (retained * 3 + 2) / 5;
        let right = retained - left;
        let candidate = format!(
            "{}...{}",
            chars[..left].iter().collect::<String>(),
            chars[chars.len() - right..].iter().collect::<String>(),
        );
        if measure(&candidate) <= width {
            return candidate;
        }
    }
    "...".to_owned()
}
