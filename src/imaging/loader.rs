use crate::imaging::helpers::is_supported_image;
use crate::imaging::sort::{SortMethod, sort_images};
use crate::imaging::source_info::IndexedFileInfo;
use std::fs;
use std::path::{Path, PathBuf};

// ========== Directory Loading ==========

/// Enumerate image files and retain the filesystem information already
/// returned by the directory metadata query. This does not open or read image
/// contents; dimensions remain lazy until a visible consumer requests them.
pub fn load_directory_file_infos(path: &Path) -> Vec<IndexedFileInfo> {
    fs::read_dir(path)
        .ok()
        .into_iter()
        .flat_map(|entries| {
            entries.filter_map(|entry| {
                let entry = entry.ok()?;
                let path = entry.path();
                // Reject unsupported extensions before asking the filesystem
                // for metadata. `metadata` follows symlinks, preserving the
                // previous Path::is_file behavior with one target stat.
                if !is_supported_image(&path) {
                    return None;
                }
                #[cfg(debug_assertions)]
                crate::io_metrics::metadata_query();
                let metadata = fs::metadata(&path).ok()?;
                if !metadata.is_file() {
                    return None;
                }
                let info = IndexedFileInfo::from_path_and_metadata(path, &metadata);
                crate::imaging::source_info::insert(info.clone());
                Some(info)
            })
        })
        .collect()
}

/// Load supported images from a directory with optional sorting. The public
/// path-based return type is retained for existing workspace/session callers;
/// the richer `IndexedFileInfo` records are kept in the bounded shared cache.
pub fn load_directory_images(path: &Path, sort_method: SortMethod) -> Vec<PathBuf> {
    let mut files = load_directory_file_infos(path);
    sort_images(&mut files, sort_method);
    files.into_iter().map(|info| info.path).collect()
}

#[cfg(test)]
mod tests {
    use super::load_directory_file_infos;
    use std::fs;
    use std::time::{SystemTime, UNIX_EPOCH};

    #[test]
    fn directory_index_collects_filesystem_fields_without_parsing_image_contents() {
        let unique = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        let directory = std::env::temp_dir().join(format!(
            "jpeg-viewer-index-test-{}-{unique}",
            std::process::id()
        ));
        fs::create_dir_all(&directory).unwrap();
        let image_path = directory.join("sample.JPEG");
        fs::write(&image_path, b"this is intentionally not a JPEG").unwrap();

        let files = load_directory_file_infos(&directory);
        assert_eq!(files.len(), 1);
        let info = &files[0];
        assert_eq!(info.file_name, "sample.JPEG");
        assert_eq!(info.extension.as_deref(), Some("jpeg"));
        assert_eq!(
            info.size_bytes,
            b"this is intentionally not a JPEG".len() as u64
        );
        assert!(info.modified.is_some());
        assert!(info.dimensions.is_none());
        assert!(info.format.is_none());

        let _ = fs::remove_dir_all(directory);
    }
}
