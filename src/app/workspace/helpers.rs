//! Shared path, archive, and file-operation helpers for workspace features.

use super::*;

pub(super) fn operation_has_conflicts(operation: &PendingFileOperation) -> bool {
    let mut seen_targets = HashSet::new();
    operation.entries.iter().any(|entry| {
        let target = operation.destination.join(entry_display_name(entry));
        let duplicate_in_batch = !seen_targets.insert(target.clone());
        let source_is_target =
            matches!(entry, ImageEntry::File(path) if operation.move_files && *path == target);
        (target.exists() && !source_is_target) || duplicate_in_batch
    })
}

pub(super) fn entry_source_available(entry: &ImageEntry) -> bool {
    match entry {
        ImageEntry::File(path) => path.is_file(),
        ImageEntry::Zip(item) => item.archive_path.is_file(),
        ImageEntry::S7z(item) => item.archive_path.is_file(),
        ImageEntry::Rar(item) => item.archive_path.is_file(),
    }
}

pub(super) fn is_welcome_recent_path(path: &Path) -> bool {
    if path.is_dir() {
        return true;
    }
    matches!(
        path.extension()
            .and_then(|ext| ext.to_str())
            .unwrap_or("")
            .to_ascii_lowercase()
            .as_str(),
        "jvq" | "txt" | "zip" | "7z" | "rar"
    )
}

pub(super) fn welcome_paths_equal(a: &Path, b: &Path) -> bool {
    if cfg!(windows) {
        a.to_string_lossy()
            .eq_ignore_ascii_case(&b.to_string_lossy())
    } else {
        a == b
    }
}

pub(super) fn sort_method_label(method: crate::imaging::sort::SortMethod) -> &'static str {
    match method {
        crate::imaging::sort::SortMethod::Natural => "Name (natural)",
        crate::imaging::sort::SortMethod::DateNewest => "Newest first",
        crate::imaging::sort::SortMethod::DateOldest => "Oldest first",
        crate::imaging::sort::SortMethod::SizeLargest => "Largest first",
        crate::imaging::sort::SortMethod::SizeSmallest => "Smallest first",
        crate::imaging::sort::SortMethod::Shuffle => "Random",
    }
}

pub(super) fn entry_display_name(entry: &ImageEntry) -> String {
    match entry {
        ImageEntry::File(path) => path
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or("Image")
            .to_owned(),
        ImageEntry::Zip(item) => Path::new(&item.name)
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or(item.name.as_str())
            .to_owned(),
        ImageEntry::S7z(item) => Path::new(&item.name)
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or(item.name.as_str())
            .to_owned(),
        ImageEntry::Rar(item) => Path::new(&item.name)
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or(item.name.as_str())
            .to_owned(),
    }
}

/// Whether a Masonry entry follows the current filesystem visibility rules.
/// The one explicitly focused entry remains available, matching the Viewer
/// explicit-open exception. Archive members all share their archive path, so
/// one rule applies to the complete archive rather than individual members.
fn masonry_entry_visible_with(
    entry: &ImageEntry,
    focus_entry_id: Option<&str>,
    path_is_visible: impl FnOnce(&Path) -> bool,
) -> bool {
    let id = entry.get_id();
    focus_entry_id == Some(id.as_str()) || path_is_visible(entry.visibility_path())
}

pub(super) fn masonry_entry_visible(entry: &ImageEntry, focus_entry_id: Option<&str>) -> bool {
    masonry_entry_visible_with(
        entry,
        focus_entry_id,
        crate::imaging::visibility::is_path_visible,
    )
}

/// IDs of Masonry entries matching the active text, extension and visibility
/// filters. This is the selection universe for Ctrl+A and Ctrl+I, not just the
/// cards currently intersecting the scroll viewport.
fn filtered_masonry_entry_ids_with(
    tab: &WorkspaceTab,
    favorite_paths: &[PathBuf],
    ctx: &egui::Context,
    path_is_visible: impl Fn(&Path) -> bool,
) -> HashSet<String> {
    let query = super::masonry_search::MasonryQuery::parse(&tab.search);
    let extension_filter = tab.extension_filter.to_lowercase();
    let focus_entry_id = tab.masonry_focus_entry_id.as_deref();
    tab.entries
        .iter()
        .filter(|entry| {
            let name = entry_display_name(entry).to_lowercase();
            let extension = Path::new(&name)
                .extension()
                .and_then(|value| value.to_str())
                .unwrap_or("");
            (extension_filter.is_empty() || extension == extension_filter)
                && masonry_entry_visible_with(entry, focus_entry_id, |path| path_is_visible(path))
                && query.matches(entry, tab.masonry_dimensions.get(&entry.get_id()).copied())
                && super::masonry_search::matches_tag_filters(
                    entry,
                    &tab.masonry_tag_filters,
                    favorite_paths,
                    ctx,
                )
        })
        .map(ImageEntry::get_id)
        .collect()
}

pub(super) fn filtered_masonry_entry_ids(
    tab: &WorkspaceTab,
    favorite_paths: &[PathBuf],
    ctx: &egui::Context,
) -> HashSet<String> {
    let apply_visibility = !tab.folder_masonry && crate::imaging::visibility::has_active_filters();
    filtered_masonry_entry_ids_with(tab, favorite_paths, ctx, |path| {
        !apply_visibility || crate::imaging::visibility::is_path_visible(path)
    })
}

pub(super) fn select_all_filtered_masonry_entries(
    tab: &mut WorkspaceTab,
    favorite_paths: &[PathBuf],
    ctx: &egui::Context,
) {
    let visible_ids = filtered_masonry_entry_ids(tab, favorite_paths, ctx);
    tab.selection_mode = true;
    tab.selected.extend(visible_ids);
}

pub(super) fn invert_filtered_masonry_selection(
    tab: &mut WorkspaceTab,
    favorite_paths: &[PathBuf],
    ctx: &egui::Context,
) {
    let visible_ids = filtered_masonry_entry_ids(tab, favorite_paths, ctx);
    tab.selection_mode = true;
    for entry_id in visible_ids {
        if !tab.selected.remove(&entry_id) {
            tab.selected.insert(entry_id);
        }
    }
}

pub(super) fn entry_parent(entry: &ImageEntry) -> Option<PathBuf> {
    match entry {
        ImageEntry::File(path) => path.parent().map(Path::to_path_buf),
        ImageEntry::Zip(item) => item.archive_path.parent().map(Path::to_path_buf),
        ImageEntry::S7z(item) => item.archive_path.parent().map(Path::to_path_buf),
        ImageEntry::Rar(item) => item.archive_path.parent().map(Path::to_path_buf),
    }
}

/// A borrowed, allocation-free identity for an entry's containing folder.
/// It mirrors `entry_breadcrumb` but is intended for fast equality checks while
/// deciding whether a large Masonry collection needs folder headers.
pub(super) fn entry_folder_parts<'a>(
    entry: &'a ImageEntry,
    root: Option<&Path>,
) -> (Option<&'a Path>, Option<&'a Path>) {
    fn relative_container<'a>(container: &'a Path, root: Option<&Path>) -> &'a Path {
        root.and_then(|root| container.strip_prefix(root).ok())
            .unwrap_or(container)
    }

    match entry {
        ImageEntry::File(path) => (
            path.parent()
                .map(|container| relative_container(container, root)),
            None,
        ),
        ImageEntry::Zip(item) => (Some(relative_container(&item.archive_path, root)), None),
        ImageEntry::S7z(item) => (Some(relative_container(&item.archive_path, root)), None),
        ImageEntry::Rar(item) => (Some(relative_container(&item.archive_path, root)), None),
    }
}

pub(super) fn entry_breadcrumb(entry: &ImageEntry, root: Option<&Path>) -> String {
    // Archives are one visibility and Masonry container; member-relative paths
    // must not contribute a second breadcrumb level.
    let (container, archive_name) = match entry {
        ImageEntry::File(path) => (path.parent(), None),
        ImageEntry::Zip(item) => (
            Some(item.archive_path.as_path()),
            item.archive_path.file_name(),
        ),
        ImageEntry::S7z(item) => (
            Some(item.archive_path.as_path()),
            item.archive_path.file_name(),
        ),
        ImageEntry::Rar(item) => (
            Some(item.archive_path.as_path()),
            item.archive_path.file_name(),
        ),
    };
    let mut parts = Vec::new();
    if let Some(container) = container {
        let display = root
            .and_then(|root| container.strip_prefix(root).ok())
            .unwrap_or(container);
        let value = display.to_string_lossy();
        if !value.is_empty() && value != "." {
            parts.push(value.into_owned());
        }
    }
    if parts.is_empty() {
        archive_name
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_else(|| "Current folder".to_owned())
    } else {
        parts.join(" / ")
    }
}

pub(super) fn unique_destination_path(path: &Path) -> PathBuf {
    let parent = path.parent().unwrap_or_else(|| Path::new("."));
    let stem = path
        .file_stem()
        .and_then(|value| value.to_str())
        .unwrap_or("image");
    let extension = path.extension().and_then(|value| value.to_str());
    for suffix in 2..10_000u32 {
        let name = match extension {
            Some(extension) => format!("{stem} ({suffix}).{extension}"),
            None => format!("{stem} ({suffix})"),
        };
        let candidate = parent.join(name);
        if !candidate.exists() {
            return candidate;
        }
    }
    parent.join(format!("{stem}-copy"))
}

pub(super) fn unique_sidecar_path(path: &Path, purpose: &str) -> PathBuf {
    static NEXT_TEMP_ID: AtomicU64 = AtomicU64::new(1);
    let parent = path.parent().unwrap_or_else(|| Path::new("."));
    let name = path
        .file_name()
        .and_then(|value| value.to_str())
        .unwrap_or("image");
    for _ in 0..10_000 {
        let id = NEXT_TEMP_ID.fetch_add(1, Ordering::Relaxed);
        let candidate = parent.join(format!(
            ".{name}.jpeg-viewer-{purpose}-{}-{id}",
            std::process::id()
        ));
        if !candidate.exists() {
            return candidate;
        }
    }
    parent.join(format!(".{name}.jpeg-viewer-{purpose}-fallback"))
}

pub(super) fn stage_entry_to_file(entry: &ImageEntry, staged: &Path) -> Result<(), String> {
    match entry {
        ImageEntry::File(source) => fs::copy(source, staged)
            .map(|_| ())
            .map_err(|error| error.to_string()),
        archive_entry => {
            let bytes = read_archive_entry(archive_entry)?;
            fs::write(staged, bytes.as_slice()).map_err(|error| error.to_string())
        }
    }
}

pub(super) fn commit_staged_file(
    staged: &Path,
    destination: &Path,
    allow_replace: bool,
) -> Result<(), String> {
    let backup = if destination.exists() {
        if !allow_replace {
            return Err(
                "the destination appeared during the operation; no file was overwritten".into(),
            );
        }
        if !destination.is_file() {
            return Err("the destination exists and is not a regular file".into());
        }
        let backup = unique_sidecar_path(destination, "backup");
        fs::rename(destination, &backup)
            .map_err(|error| format!("could not preserve the existing destination: {error}"))?;
        Some(backup)
    } else {
        None
    };

    if let Err(error) = fs::rename(staged, destination) {
        if let Some(backup) = backup.as_ref()
            && let Err(restore_error) = fs::rename(backup, destination)
        {
            return Err(format!(
                "could not install replacement ({error}) or restore the original ({restore_error}); backup remains at {}",
                backup.display()
            ));
        }
        return Err(format!("could not install staged file: {error}"));
    }

    if let Some(backup) = backup
        && let Err(error) = fs::remove_file(&backup)
    {
        // The new destination is committed. Preserve the backup and surface
        // its path instead of reporting the replacement as a total failure.
        return Err(format!(
            "destination was replaced, but backup cleanup failed: {} ({error})",
            backup.display()
        ));
    }
    Ok(())
}

pub(super) fn read_archive_entry(entry: &ImageEntry) -> Result<std::sync::Arc<Vec<u8>>, String> {
    use crate::imaging::source_bytes::{read_archive_member_bytes, read_source_bytes};

    match entry {
        ImageEntry::File(path) => read_source_bytes(path, None),
        ImageEntry::Zip(item) => read_archive_member_bytes(
            &item.archive_path,
            &format!("zip:{}:{}", item.entry_index, item.name),
            None,
            |_| {
                let file = fs::File::open(&item.archive_path).map_err(|error| error.to_string())?;
                let mut archive = zip::ZipArchive::new(file).map_err(|error| error.to_string())?;
                let mut source = archive
                    .by_index(item.entry_index)
                    .map_err(|error| error.to_string())?;
                let mut bytes = Vec::new();
                source
                    .read_to_end(&mut bytes)
                    .map_err(|error| error.to_string())?;
                Ok(bytes)
            },
        ),
        ImageEntry::S7z(item) => read_archive_member_bytes(
            &item.archive_path,
            &format!("7z:{}", item.name),
            None,
            |_| {
                let mut archive = sevenz_rust2::ArchiveReader::open(
                    &item.archive_path,
                    sevenz_rust2::Password::empty(),
                )
                .map_err(|error| error.to_string())?;
                archive
                    .read_file(&item.name)
                    .map_err(|error| error.to_string())
            },
        ),
        #[cfg(not(target_arch = "x86"))]
        ImageEntry::Rar(item) => read_archive_member_bytes(
            &item.archive_path,
            &format!("rar:{}", item.name),
            None,
            |_| {
                let mut archive = unrar::Archive::new(&item.archive_path)
                    .open_for_processing()
                    .map_err(|error| error.to_string())?;
                loop {
                    let header = archive
                        .read_header()
                        .map_err(|error| error.to_string())?
                        .ok_or_else(|| format!("{} not found in archive", item.name))?;
                    let name = header.entry().filename.to_string_lossy().to_string();
                    if name == item.name {
                        let (bytes, _) = header.read().map_err(|error| error.to_string())?;
                        break Ok(bytes);
                    }
                    archive = header.skip().map_err(|error| error.to_string())?;
                }
            },
        ),
        #[cfg(target_arch = "x86")]
        ImageEntry::Rar(_) => {
            Err("RAR archive support is unavailable in this 32-bit x86 build.".to_owned())
        }
    }
}

#[cfg(test)]
mod welcome_recent_tests {
    use super::is_welcome_recent_path;
    use std::path::Path;
    use std::time::{SystemTime, UNIX_EPOCH};

    #[test]
    fn recently_opened_only_accepts_folders_queues_and_archives() {
        assert!(!is_welcome_recent_path(Path::new("photo.jpg")));
        assert!(!is_welcome_recent_path(Path::new("document.png")));
        assert!(is_welcome_recent_path(Path::new("saved-queue.jvq")));
        assert!(is_welcome_recent_path(Path::new("path-list.txt")));
        assert!(is_welcome_recent_path(Path::new("images.zip")));
        assert!(is_welcome_recent_path(Path::new("images.7z")));
        assert!(is_welcome_recent_path(Path::new("images.rar")));

        let unique = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let folder = std::env::temp_dir().join(format!("jpeg-viewer-recent-folder-{unique}"));
        std::fs::create_dir_all(&folder).unwrap();
        assert!(is_welcome_recent_path(&folder));
        let _ = std::fs::remove_dir_all(folder);
    }
}

#[cfg(test)]
mod masonry_selection_tests {
    use super::{invert_filtered_masonry_selection, select_all_filtered_masonry_entries};
    use eframe::egui;
    use crate::app::workspace::{WorkspaceTab, WorkspaceTabKind};
    use crate::imaging::entry::ImageEntry;
    use std::path::{Path, PathBuf};

    fn sample_tab() -> WorkspaceTab {
        let mut tab = WorkspaceTab::new(77, "Masonry test".into(), WorkspaceTabKind::Masonry);
        tab.entries = vec![
            ImageEntry::File("/images/cat.jpg".into()),
            ImageEntry::File("/images/dog.png".into()),
            ImageEntry::File("/images/bird.jpg".into()),
        ];
        tab.search = "dog".into();
        tab
    }

    #[test]
    fn search_selection_universe_skips_hidden_files_but_keeps_explicit_focus() {
        let mut tab = sample_tab();
        tab.search.clear();
        let cat_id = ImageEntry::File("/images/cat.jpg".into()).get_id();
        let dog_id = ImageEntry::File("/images/dog.png".into()).get_id();
        let bird_id = ImageEntry::File("/images/bird.jpg".into()).get_id();
        tab.masonry_focus_entry_id = Some(dog_id.clone());

        let ctx = egui::Context::default();
        let ids = super::filtered_masonry_entry_ids_with(&tab, &[], &ctx, |path| {
            path.file_name().and_then(|name| name.to_str()) != Some("bird.jpg")
                && path.file_name().and_then(|name| name.to_str()) != Some("dog.png")
        });

        assert!(ids.contains(&cat_id));
        assert!(ids.contains(&dog_id));
        assert!(!ids.contains(&bird_id));
    }

    #[test]
    fn archive_members_share_one_masonry_container() {
        use crate::imaging::entry::ArchiveImage;

        let first = ImageEntry::Zip(ArchiveImage {
            archive_path: PathBuf::from("/photos/trip.zip"),
            entry_index: 0,
            name: "private/one.jpg".into(),
            size_bytes: 10,
        });
        let second = ImageEntry::Zip(ArchiveImage {
            archive_path: PathBuf::from("/photos/trip.zip"),
            entry_index: 1,
            name: "public/two.jpg".into(),
            size_bytes: 20,
        });

        assert_eq!(
            super::entry_folder_parts(&first, Some(Path::new("/photos"))),
            super::entry_folder_parts(&second, Some(Path::new("/photos"))),
        );
        assert_eq!(
            super::entry_breadcrumb(&first, Some(Path::new("/photos"))),
            "trip.zip"
        );
    }

    #[test]
    fn archive_visibility_uses_the_container_path() {
        use crate::imaging::entry::ArchiveImage;

        let entry = ImageEntry::Zip(ArchiveImage {
            archive_path: PathBuf::from("/photos/hidden.zip"),
            entry_index: 0,
            name: "visible/member.jpg".into(),
            size_bytes: 10,
        });

        assert!(!super::masonry_entry_visible_with(&entry, None, |path| {
            path != Path::new("/photos/hidden.zip")
        }));
        assert!(super::masonry_entry_visible_with(&entry, None, |path| {
            path == Path::new("/photos/hidden.zip")
        }));
    }

    #[test]
    fn select_all_only_adds_entries_matching_active_filters() {
        let mut tab = sample_tab();
        let previously_selected = ImageEntry::File("/outside/previous.png".into()).get_id();
        tab.selected.insert(previously_selected.clone());

        select_all_filtered_masonry_entries(&mut tab, &[], &egui::Context::default());

        assert!(tab.selection_mode);
        assert!(
            tab.selected
                .contains(&ImageEntry::File("/images/dog.png".into()).get_id())
        );
        assert!(tab.selected.contains(&previously_selected));
        assert_eq!(tab.selected.len(), 2);
    }

    #[test]
    fn invert_selection_toggles_only_entries_matching_active_filters() {
        let mut tab = sample_tab();
        let cat_id = ImageEntry::File("/images/cat.jpg".into()).get_id();
        let dog_id = ImageEntry::File("/images/dog.png".into()).get_id();
        let outside_id = ImageEntry::File("/outside/previous.png".into()).get_id();
        tab.search.clear();
        tab.selected.insert(dog_id.clone());
        tab.selected.insert(outside_id.clone());

        invert_filtered_masonry_selection(&mut tab, &[], &egui::Context::default());

        assert!(tab.selection_mode);
        assert!(!tab.selected.contains(&dog_id));
        assert!(tab.selected.contains(&cat_id));
        assert!(
            tab.selected
                .contains(&ImageEntry::File("/images/bird.jpg".into()).get_id())
        );
        assert!(tab.selected.contains(&outside_id));
        assert_eq!(tab.selected.len(), 3);
    }
}
