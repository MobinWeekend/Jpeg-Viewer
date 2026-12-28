//! Cross-platform sharing for regular files and virtual archive entries.
//!
//! Archive members are staged in a private temporary directory because native
//! share targets need a filesystem path that remains available after the picker
//! has been opened. Old staged copies are pruned on a later share operation.

use crate::app::types::ViewerApp;
use crate::imaging::entry::ImageEntry;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

const STAGED_SHARE_DIR: &str = "jpeg-viewer-share";
const STAGED_SHARE_MAX_AGE: Duration = Duration::from_secs(7 * 24 * 60 * 60);

static NEXT_STAGED_SHARE_ID: AtomicU64 = AtomicU64::new(1);

impl ViewerApp {
    pub(crate) fn share_entry(&mut self, entry: &ImageEntry) {
        self.share_entries(std::slice::from_ref(entry));
    }

    pub(crate) fn share_entries(&mut self, entries: &[ImageEntry]) {
        self.queue_status = Some(match share_entries(entries) {
            Ok((1, 0)) => "Opened the system share menu.".into(),
            Ok((shared, failed)) => {
                // Linux has no multi-file share sheet: the portal saves copies.
                let next = if cfg!(target_os = "linux") && shared > 1 {
                    format!("Choose a folder to save copies of {shared} images.")
                } else {
                    format!("Opened the system share menu with {shared} image(s).")
                };
                if failed > 0 {
                    format!("{next} {failed} could not be prepared.")
                } else {
                    next
                }
            }
            Err(error) => format!("Could not share: {error}"),
        });
    }

    pub(crate) fn share_current_image(&mut self) {
        let selected = self.masonry_selection();
        if !selected.is_empty() {
            self.share_entries(&selected);
            return;
        }
        if self.is_home_surface_active() {
            self.queue_status = Some("Open an image before sharing it.".into());
            return;
        }

        let Some(entry) = self.image_entries.get(self.current_index).cloned() else {
            self.queue_status = Some("There is no image to share.".into());
            return;
        };

        self.share_entry(&entry);
    }
}

/// Returns how many entries were shared and how many could not be prepared.
fn share_entries(entries: &[ImageEntry]) -> Result<(usize, usize), String> {
    let mut paths = Vec::with_capacity(entries.len());
    let mut first_error = None;
    for entry in entries {
        match shareable_path(entry) {
            Ok(path) => paths.push(path),
            Err(error) => {
                first_error.get_or_insert(error);
            }
        }
    }
    let title = match (paths.len(), entries) {
        (0, _) => return Err(first_error.unwrap_or_else(|| "nothing to share".into())),
        (_, [only]) => format!("Share {}", entry_name(only)),
        (count, _) => format!("Share {count} images"),
    };
    paths
        .iter()
        .fold(
            robius_share::ShareSheet::new().set_title(title),
            |sheet, path| sheet.add_file(path),
        )
        .share()
        .map_err(|error| error.to_string())?;
    Ok((paths.len(), entries.len() - paths.len()))
}

fn shareable_path(entry: &ImageEntry) -> Result<PathBuf, String> {
    match entry {
        ImageEntry::File(path) if path.is_file() => Ok(path.clone()),
        ImageEntry::File(path) => Err(format!("{} is not an available file", path.display())),
        ImageEntry::Zip(_) | ImageEntry::S7z(_) | ImageEntry::Rar(_) => stage_archive_entry(entry),
    }
}

fn stage_archive_entry(entry: &ImageEntry) -> Result<PathBuf, String> {
    let bytes = crate::app::workspace::read_archive_entry_for_share(entry)?;
    let directory = std::env::temp_dir().join(STAGED_SHARE_DIR);
    fs::create_dir_all(&directory).map_err(|error| error.to_string())?;
    prune_old_staged_files(&directory);

    let name = safe_file_name(&entry_name(entry));
    let source_name = Path::new(&name);
    let stem = source_name
        .file_stem()
        .and_then(|value| value.to_str())
        .filter(|value| !value.is_empty())
        .unwrap_or("shared-image");
    let extension = source_name.extension().and_then(|value| value.to_str());
    let unique_id = NEXT_STAGED_SHARE_ID.fetch_add(1, Ordering::Relaxed);
    let timestamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let unique_suffix = format!("{}-{timestamp}-{unique_id}", std::process::id());
    let staged_name = match extension {
        Some(extension) => format!("{stem}-{unique_suffix}.{extension}"),
        None => format!("{stem}-{unique_suffix}"),
    };
    let staged_path = directory.join(staged_name);
    fs::write(&staged_path, bytes.as_slice()).map_err(|error| error.to_string())?;
    Ok(staged_path)
}

fn entry_name(entry: &ImageEntry) -> String {
    match entry {
        ImageEntry::File(path) => path
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or("Image")
            .to_owned(),
        ImageEntry::Zip(item) => item.name.clone(),
        ImageEntry::S7z(item) => item.name.clone(),
        ImageEntry::Rar(item) => item.name.clone(),
    }
}

fn safe_file_name(name: &str) -> String {
    let base_name = name.rsplit(['/', '\\']).next().unwrap_or(name);
    let safe_name = base_name
        .chars()
        .map(|character| {
            if character.is_control()
                || matches!(
                    character,
                    '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*'
                )
            {
                '_'
            } else {
                character
            }
        })
        .collect::<String>();
    if safe_name.trim().is_empty() {
        "shared-image".to_owned()
    } else {
        safe_name
    }
}

fn prune_old_staged_files(directory: &Path) {
    let Ok(entries) = fs::read_dir(directory) else {
        return;
    };
    let now = SystemTime::now();
    for entry in entries.flatten() {
        let path = entry.path();
        let Ok(metadata) = entry.metadata() else {
            continue;
        };
        if !metadata.is_file() {
            continue;
        }
        let is_old = metadata
            .modified()
            .ok()
            .and_then(|modified| now.duration_since(modified).ok())
            .is_some_and(|age| age > STAGED_SHARE_MAX_AGE);
        if is_old {
            let _ = fs::remove_file(path);
        }
    }
}
