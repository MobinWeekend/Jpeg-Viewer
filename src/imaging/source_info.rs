//! Bounded, process-wide cache for filesystem information discovered while
//! indexing or probing an image. This cache never stores original image bytes.
use lru::LruCache;
use std::num::NonZeroUsize;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use std::time::SystemTime;

const SOURCE_INFO_CAPACITY: usize = 16_384;

#[derive(Clone, Debug)]
pub struct IndexedFileInfo {
    pub path: PathBuf,
    pub file_name: String,
    pub extension: Option<String>,
    pub size_bytes: u64,
    pub modified: Option<SystemTime>,
    pub created: Option<SystemTime>,
    pub read_only: bool,
    pub dimensions: Option<(u32, u32)>,
    pub format: Option<crate::imaging::core::ImageFormat>,
}

impl IndexedFileInfo {
    pub fn from_path_and_metadata(path: PathBuf, metadata: &std::fs::Metadata) -> Self {
        let file_name = path
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_else(|| path.to_string_lossy().into_owned());
        let extension = path
            .extension()
            .and_then(|extension| extension.to_str())
            .map(|extension| extension.to_ascii_lowercase());

        Self {
            path,
            file_name,
            extension,
            size_bytes: metadata.len(),
            modified: metadata.modified().ok(),
            created: metadata.created().ok(),
            read_only: metadata.permissions().readonly(),
            dimensions: None,
            format: None,
        }
    }
}

fn cache() -> &'static Mutex<LruCache<PathBuf, IndexedFileInfo>> {
    static CACHE: OnceLock<Mutex<LruCache<PathBuf, IndexedFileInfo>>> = OnceLock::new();
    CACHE.get_or_init(|| {
        Mutex::new(LruCache::new(
            NonZeroUsize::new(SOURCE_INFO_CAPACITY).expect("non-zero source info capacity"),
        ))
    })
}

pub fn insert(info: IndexedFileInfo) {
    if let Ok(mut cache) = cache().lock() {
        cache.put(info.path.clone(), info);
    }
}

/// Populate filesystem fields for a selected file only when it is not already
/// present from directory indexing. This avoids repeating the same metadata
/// query when an indexed collection is handed to another workspace/view.
pub fn index_path_if_missing(path: &Path) -> Option<IndexedFileInfo> {
    if let Some(info) = get(path) {
        return Some(info);
    }
    #[cfg(debug_assertions)]
    crate::io_metrics::metadata_query();
    let metadata = std::fs::metadata(path).ok()?;
    if !metadata.is_file() {
        return None;
    }
    let info = IndexedFileInfo::from_path_and_metadata(path.to_path_buf(), &metadata);
    insert(info.clone());
    Some(info)
}

/// Refresh filesystem fields without discarding already measured dimensions
/// and format when the size/modified identity is unchanged.
pub fn refresh_from_metadata(path: &Path, metadata: &std::fs::Metadata) {
    if let Ok(mut cache) = cache().lock() {
        if let Some(existing) = cache.get_mut(path)
            && existing.size_bytes == metadata.len()
            && existing.modified == metadata.modified().ok()
        {
            existing.created = metadata.created().ok();
            existing.read_only = metadata.permissions().readonly();
            return;
        }
        let refreshed = IndexedFileInfo::from_path_and_metadata(path.to_path_buf(), metadata);
        cache.put(path.to_path_buf(), refreshed);
    }
}

pub fn get(path: &Path) -> Option<IndexedFileInfo> {
    cache().lock().ok()?.get(path).cloned()
}

/// Return cached filesystem information only when its file identity still
/// matches the current source. This is a metadata query, never a content read.
pub fn get_fresh(path: &Path) -> Option<IndexedFileInfo> {
    #[cfg(debug_assertions)]
    crate::io_metrics::metadata_query();
    let actual = std::fs::metadata(path).ok()?;
    let actual_modified = actual.modified().ok();
    let mut cache = cache().lock().ok()?;
    let cached = cache.get(path).cloned();
    if let Some(cached) = cached
        && cached.size_bytes == actual.len()
        && cached.modified == actual_modified
    {
        return Some(cached);
    }

    let refreshed = IndexedFileInfo::from_path_and_metadata(path.to_path_buf(), &actual);
    cache.put(path.to_path_buf(), refreshed.clone());
    Some(refreshed)
}

pub fn update_dimensions(path: &Path, dimensions: Option<(u32, u32)>) {
    if let Ok(mut cache) = cache().lock()
        && let Some(info) = cache.get_mut(path)
    {
        info.dimensions = dimensions.filter(|(width, height)| *width > 0 && *height > 0);
    }
}

pub fn update_probe(
    path: &Path,
    format: Option<crate::imaging::core::ImageFormat>,
    dimensions: Option<(u32, u32)>,
) {
    if let Ok(mut cache) = cache().lock()
        && let Some(info) = cache.get_mut(path)
    {
        if format.is_some() {
            info.format = format;
        }
        if let Some((width, height)) =
            dimensions.filter(|(width, height)| *width > 0 && *height > 0)
        {
            info.dimensions = Some((width, height));
        }
    }
}

pub fn cached_size(path: &Path) -> Option<u64> {
    get(path).map(|info| info.size_bytes)
}

pub fn cached_modified(path: &Path) -> Option<SystemTime> {
    get(path).and_then(|info| info.modified)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unchanged_file_metadata_preserves_probe_results() {
        use std::time::{SystemTime, UNIX_EPOCH};

        let unique = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        let path = std::env::temp_dir().join(format!(
            "jpeg-viewer-source-info-test-{}-{unique}.jpg",
            std::process::id()
        ));
        std::fs::write(&path, b"source identity test").unwrap();
        let metadata = std::fs::metadata(&path).unwrap();
        let info = IndexedFileInfo::from_path_and_metadata(path.clone(), &metadata);
        insert(info);
        update_probe(
            &path,
            Some(crate::imaging::core::ImageFormat::Jpeg),
            Some((1920, 1080)),
        );
        refresh_from_metadata(&path, &metadata);
        let cached = get(&path).unwrap();
        assert_eq!(cached.dimensions, Some((1920, 1080)));
        assert_eq!(cached.format, Some(crate::imaging::core::ImageFormat::Jpeg));
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn indexing_record_keeps_filesystem_fields_without_opening_source() {
        let path = PathBuf::from("photo.JPEG");
        let metadata = std::fs::metadata(std::env::current_exe().unwrap()).unwrap();
        let info = IndexedFileInfo::from_path_and_metadata(path, &metadata);
        assert_eq!(info.file_name, "photo.JPEG");
        assert_eq!(info.extension.as_deref(), Some("jpeg"));
        assert_eq!(info.size_bytes, metadata.len());
        assert!(info.dimensions.is_none());
        assert!(info.format.is_none());
    }
}
