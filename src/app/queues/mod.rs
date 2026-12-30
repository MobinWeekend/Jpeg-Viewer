//! Queue management split by responsibility.
mod location;
mod map;
pub use map::{close_map_on_escape, render_map_overlay};
pub(crate) use location::{coordinates, generation as location_generation};
pub(crate) use map::{paint_location_pin, render_map_tab, reset_map_view, map_command, map_input};
mod actions;
pub mod sidebar;
pub(crate) mod storage;
pub(crate) use storage::paths_equal;
mod thumbnails;
mod ui;
pub use sidebar::{render_left_sidebar, render_rename_dialog};

use crate::imaging::entry::ImageEntry;
use std::path::PathBuf;

fn entry_path(entry: &ImageEntry) -> Option<&PathBuf> {
    match entry {
        ImageEntry::File(path) => Some(path),
        ImageEntry::Zip(item) => Some(&item.archive_path),
        ImageEntry::S7z(item) => Some(&item.archive_path),
        ImageEntry::Rar(item) => Some(&item.archive_path),
    }
}

pub(crate) use actions::{
    collect_folder_images, collect_folder_images_cancellable, find_first_folder_image,
};

pub(crate) use thumbnails::{
    SIDEBAR_CURRENT_PRIORITY, SIDEBAR_HOVER_PRIORITY, SIDEBAR_PLACEHOLDER_SIZE,
    SIDEBAR_VISIBLE_PRIORITY, remove_attempts_for_cached_source, shared_thumbnail_key,
    source_thumbnail_key, thumbnail_fit_rect, thumbnail_request_size,
    update_masonry_thumbnail_visibility,
};

pub(crate) use storage::read_queue;

#[cfg(test)]
mod entry_path_tests {
    use super::entry_path;
    use crate::imaging::entry::{ArchiveImage, ImageEntry, RarArchiveImage, S7ArchiveImage};
    use std::path::PathBuf;

    #[test]
    fn archive_entries_resolve_to_the_container_path_for_queue_and_favorites() {
        let archive = PathBuf::from("/photos/trip.zip");
        let entries = [
            ImageEntry::Zip(ArchiveImage {
                archive_path: archive.clone(),
                entry_index: 0,
                name: "one.jpg".into(),
                size_bytes: 10,
            }),
            ImageEntry::S7z(S7ArchiveImage {
                archive_path: archive.clone(),
                name: "two.jpg".into(),
                size_bytes: 20,
            }),
            ImageEntry::Rar(RarArchiveImage {
                archive_path: archive.clone(),
                name: "three.jpg".into(),
                size_bytes: 30,
            }),
        ];

        for entry in &entries {
            assert_eq!(entry_path(entry), Some(&archive));
        }
    }
}
