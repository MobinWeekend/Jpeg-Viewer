//! Shared geometry and label layout helpers for queue-related thumbnail grids.
use eframe::egui;

/// Maximum preferred side length exposed by the sidebar entry-size controls.
pub(super) const CELL_MAX: f32 = 240.0;
/// Minimum side length of each thumbnail cell.
pub(in crate::app::queues) const CELL_MIN: f32 = 64.0;
/// Gap between grid cells (both axes).
pub(in crate::app::queues) const GAP: f32 = 4.0;
/// Entry-size preference below which sidebar cards use compact row layout.
pub(in crate::app::queues) const COMPACT_ENTRY_SIZE_THRESHOLD: f32 = 100.0;

/// Height allocated to one sidebar card, matching the custom card renderer.
pub(in crate::app::queues) fn entry_card_height(card_width: f32, entry_size: f32) -> f32 {
    if entry_size < COMPACT_ENTRY_SIZE_THRESHOLD {
        // Rows grow with the size slider: 26 points at the smallest setting.
        let height = 26.0 + (entry_size - CELL_MIN).max(0.0) * 1.1;
        height.min(card_width.max(26.0))
    } else {
        card_width.max(1.0)
    }
}

/// Choose a responsive column count and the width each card should occupy.
///
/// The selected entry size is treated as the target cell size. Column count is
/// rounded to the closest fit, then the cards share the full available width;
/// this avoids unused strips at the right edge while still responding to both
/// sidebar resizing and changes to the user's entry-size preference. Compact
/// entries deliberately remain a single full-width row.
pub(in crate::app::queues) fn fit_cards(available: f32, preferred_size: f32) -> (usize, f32) {
    let available = available.max(1.0);
    let preferred_size = preferred_size.clamp(CELL_MIN, CELL_MAX);
    if preferred_size < COMPACT_ENTRY_SIZE_THRESHOLD {
        return (1, available.min(2048.0));
    }

    let columns = (((available + GAP) / (preferred_size + GAP)).round() as usize).clamp(1, 24);
    let card_size = ((available - GAP * (columns as f32 - 1.0)) / columns as f32).max(1.0);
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

#[cfg(test)]
mod tests {
    use super::fit_cards;

    #[test]
    fn compact_and_regular_card_heights_match_the_renderer_geometry() {
        assert_eq!(super::entry_card_height(280.0, 64.0), 26.0);
        assert!(super::entry_card_height(280.0, 96.0) > super::entry_card_height(280.0, 72.0));
        assert_eq!(super::entry_card_height(180.0, 112.0), 180.0);
        assert_eq!(super::entry_card_height(180.0, 176.0), 180.0);
    }

    #[test]
    fn compact_entries_remain_single_full_width_rows() {
        assert_eq!(fit_cards(360.0, 96.0), (1, 360.0));
    }

    #[test]
    fn regular_entries_choose_columns_near_the_preferred_size() {
        let (columns, card_size) = fit_cards(600.0, 176.0);
        assert_eq!(columns, 3);
        assert!((card_size - (592.0 / 3.0)).abs() < 0.001);
    }

    #[test]
    fn changing_preferred_size_changes_the_column_count() {
        let small = fit_cards(720.0, 128.0).0;
        let large = fit_cards(720.0, 224.0).0;
        assert!(small > large);
    }

    #[test]
    fn regular_cards_fill_the_available_width() {
        let available = 540.0;
        let (columns, card_size) = fit_cards(available, 176.0);
        let used_width = columns as f32 * card_size + (columns as f32 - 1.0) * super::GAP;
        assert!((used_width - available).abs() < 0.001);
    }
}
