//! Prepares thumbnails for the rows just outside the Masonry viewport, so that
//! scrolling usually lands on finished tiles.

use crate::app::types::ViewerApp;
use crate::imaging::entry::ImageEntry;
use eframe::egui;
use std::collections::HashSet;

/// Few enough that newly visible tiles never wait behind a long queue.
const MAX_IN_FLIGHT: usize = 3;
/// Well under the shared cache's 96 MiB and 256 textures. Preparing more than
/// fits would evict and re-request the same previews forever.
const MAX_WANTED_BYTES: usize = 60 * 1024 * 1024;
const MAX_NEIGHBOURS: usize = 96;

struct Neighbour {
    below: bool,
    distance: f32,
    entry_index: usize,
    size: u32,
    dimensions: Option<(u32, u32)>,
}

/// What one frame of the grid learned about its visible and nearby tiles.
#[derive(Default)]
pub(super) struct Neighbours {
    pub(super) visible_pending: bool,
    pub(super) visible_bytes: usize,
    tiles: Vec<Neighbour>,
}

impl Neighbours {
    pub(super) fn push(
        &mut self,
        below: bool,
        distance: f32,
        entry_index: usize,
        size: u32,
        dimensions: Option<(u32, u32)>,
    ) {
        self.tiles.push(Neighbour {
            below,
            distance,
            entry_index,
            size,
            dimensions,
        });
    }

    /// Everything below first, nearest first, then everything above; cut off
    /// where the cache budget runs out.
    fn ordered(mut self) -> Vec<Neighbour> {
        self.tiles.sort_by(|a, b| {
            b.below
                .cmp(&a.below)
                .then(a.distance.total_cmp(&b.distance))
        });
        let mut bytes = self.visible_bytes;
        self.tiles.truncate(MAX_NEIGHBOURS);
        let fitting = self
            .tiles
            .iter()
            .take_while(|tile| {
                bytes += thumbnail_bytes(tile.size);
                bytes <= MAX_WANTED_BYTES
            })
            .count();
        self.tiles.truncate(fitting);
        self.tiles
    }
}

/// Upper estimate of the texture a thumbnail of this size occupies.
pub(super) fn thumbnail_bytes(size: u32) -> usize {
    (size as usize)
        .saturating_mul(size as usize)
        .saturating_mul(4)
}

impl ViewerApp {
    /// `entries` is the grid's collection that the tile indices refer to.
    pub(super) fn prefetch_masonry_neighbours(
        &mut self,
        neighbours: Neighbours,
        entries: &[ImageEntry],
        wanted: &mut HashSet<String>,
        ctx: &egui::Context,
    ) {
        let visible_pending = neighbours.visible_pending;
        let mut in_flight = 0;
        let mut still_near = HashSet::new();
        let mut missing = Vec::new();
        for tile in neighbours.ordered() {
            let Some(entry) = entries.get(tile.entry_index) else {
                continue;
            };
            let source = crate::app::queues::source_thumbnail_key(entry);
            let key = crate::app::queues::shared_thumbnail_key(&source, tile.size);
            let pending = self.sidebar_thumbnail_pending.contains(&key);
            if self.masonry_prefetch_sources.contains(&source) {
                // Keep earlier look-ahead work alive while it is still nearby.
                wanted.insert(source.clone());
                still_near.insert(source.clone());
                in_flight += usize::from(pending);
            }
            let done = pending
                || self.sidebar_thumbnail_attempted.contains(&key)
                || self
                    .best_shared_thumbnail_resolution(&source)
                    .is_some_and(|resolution| resolution >= tile.size.saturating_mul(2) / 3);
            if !done {
                missing.push((tile, entry.clone(), source));
            }
        }
        if !visible_pending {
            for (tile, entry, source) in missing
                .into_iter()
                .take(MAX_IN_FLIGHT.saturating_sub(in_flight))
            {
                wanted.insert(source.clone());
                still_near.insert(source);
                self.prefetch_masonry_thumbnail(entry, tile.size, tile.dimensions, tile.below, ctx);
            }
        }
        self.masonry_prefetch_sources = still_near;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn below_is_prepared_before_above_nearest_first() {
        let mut neighbours = Neighbours::default();
        for (below, distance, index) in [(false, 1.0, 0), (true, 50.0, 1), (true, 5.0, 2)] {
            neighbours.push(below, distance, index, 128, None);
        }
        let order: Vec<_> = neighbours.ordered().iter().map(|t| t.entry_index).collect();
        assert_eq!(order, [2, 1, 0]);
    }

    #[test]
    fn neighbours_stop_at_the_cache_budget() {
        let mut neighbours = Neighbours::default();
        neighbours.visible_bytes = MAX_WANTED_BYTES - thumbnail_bytes(512) * 2;
        for index in 0..5 {
            neighbours.push(true, index as f32, index, 512, None);
        }
        assert_eq!(neighbours.ordered().len(), 2);
    }
}
