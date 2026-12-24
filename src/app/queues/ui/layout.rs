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

/// Keeps the current row inside the middle third of a list. Returns where its
/// top should move to, or `None` while it is still inside that band. Walking
/// past the bottom restarts at the top of the band, and the reverse going back,
/// so the list moves in pages and neighbours stay visible on both sides.
pub(in crate::app::queues) fn band_scroll_target(
    row_top: f32,
    row_height: f32,
    view_top: f32,
    view_height: f32,
) -> Option<f32> {
    // Scrolling lands within an item gap of the requested position.
    const SLACK: f32 = 8.0;
    let band = (view_height / 3.0).max(row_height);
    let band_top = view_top + (view_height - band) * 0.5;
    let band_bottom = band_top + band;
    if row_top + row_height > band_bottom + SLACK {
        Some(band_top)
    } else if row_top < band_top - SLACK {
        Some(band_bottom - row_height)
    } else {
        None
    }
}

/// Request the scroll that `band_scroll_target` asks for, if any.
pub(in crate::app::queues) fn keep_row_in_band(ui: &egui::Ui, row: egui::Rect) {
    let view = ui.clip_rect();
    if let Some(top) = band_scroll_target(row.top(), row.height(), view.top(), view.height()) {
        let target = egui::Rect::from_min_size(
            egui::pos2(row.left(), row.top() - (top - view.top())),
            egui::vec2(row.width(), view.height()),
        );
        ui.scroll_to_rect(target, Some(egui::Align::Min));
    }
}

/// The rows that intersect the visible part of a list of equal-height rows.
fn visible_rows(top: f32, bottom: f32, stride: f32, rows: usize) -> std::ops::Range<usize> {
    let first = ((top / stride).floor().max(0.0) as usize).min(rows);
    let last = ((bottom / stride).ceil().max(0.0) as usize).min(rows);
    first..last.max(first)
}

/// A scrolling card grid that only builds the rows on screen, so a list of
/// thousands costs the same per frame as a list of ten. `follow` is an item to
/// bring into the middle band, whether or not it is currently visible.
pub(in crate::app::queues) fn virtual_card_grid(
    ui: &mut egui::Ui,
    id_salt: &str,
    (len, columns, card_height): (usize, usize, f32),
    follow: Option<usize>,
    mut add_row: impl FnMut(&mut egui::Ui, std::ops::Range<usize>),
) {
    let columns = columns.max(1);
    let rows = len.div_ceil(columns);
    let stride = card_height + GAP;
    let width = ui.available_width().max(1.0);
    egui::ScrollArea::both()
        .id_salt(id_salt)
        .auto_shrink([false, false])
        .show_viewport(ui, |ui, viewport| {
            ui.set_min_width(0.0);
            ui.set_max_width(width);
            ui.spacing_mut().item_spacing = egui::vec2(GAP, GAP);
            let origin = ui.max_rect().min;
            ui.set_min_height((rows as f32 * stride - GAP).max(0.0));
            if let Some(index) = follow {
                let row_top = origin.y + (index / columns) as f32 * stride;
                keep_row_in_band(
                    ui,
                    egui::Rect::from_min_size(
                        egui::pos2(origin.x, row_top),
                        egui::vec2(width, card_height),
                    ),
                );
            }
            let visible = visible_rows(viewport.min.y, viewport.max.y, stride, rows);
            let area = egui::Rect::from_min_max(
                egui::pos2(origin.x, origin.y + visible.start as f32 * stride),
                egui::pos2(origin.x + width, origin.y + visible.end as f32 * stride),
            );
            ui.scope_builder(egui::UiBuilder::new().max_rect(area), |ui| {
                // Keep each row's widget ids the same wherever it is scrolled.
                ui.skip_ahead_auto_ids(visible.start);
                for row in visible {
                    let start = row * columns;
                    ui.horizontal(|ui| add_row(ui, start..(start + columns).min(len)));
                }
            });
        });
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
    use super::{band_scroll_target, fit_cards, visible_rows};

    #[test]
    fn only_rows_on_screen_are_built() {
        assert_eq!(visible_rows(0.0, 500.0, 100.0, 10_000), 0..5);
        assert_eq!(visible_rows(250.0, 750.0, 100.0, 10_000), 2..8);
        assert_eq!(visible_rows(900.0, 1500.0, 100.0, 10), 9..10);
        // A shrunken list that is still scrolled far down builds nothing.
        assert_eq!(visible_rows(5000.0, 5500.0, 100.0, 3), 3..3);
    }

    #[test]
    fn list_only_moves_when_the_row_leaves_the_middle_third() {
        // View 0..900, so the band is 300..600 and holds three 100px rows.
        for top in [300.0, 400.0, 500.0] {
            assert_eq!(band_scroll_target(top, 100.0, 0.0, 900.0), None);
        }
        assert_eq!(band_scroll_target(600.0, 100.0, 0.0, 900.0), Some(300.0));
        assert_eq!(band_scroll_target(200.0, 100.0, 0.0, 900.0), Some(500.0));
        // A row taller than a third of the view is simply centered.
        assert_eq!(band_scroll_target(0.0, 500.0, 0.0, 900.0), Some(200.0));
    }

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
