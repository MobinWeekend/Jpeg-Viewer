// sort.rs
use rand::seq::SliceRandom;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use crate::imaging::entry::{ArchiveImage, RarArchiveImage, S7ArchiveImage};

/// Sort method enum
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SortMethod {
    /// Natural/alphanumeric sorting (default)
    #[default]
    Natural,
    /// Sort by file modification date (newest first)
    DateNewest,
    /// Sort by file modification date (oldest first)
    DateOldest,
    /// Sort by uncompressed file size (largest first)
    SizeLargest,
    /// Sort by uncompressed file size (smallest first)
    SizeSmallest,
    /// Random shuffle
    Shuffle,
}

/// Trait for getting a path reference from different image types
#[allow(dead_code)] //This acctually gets used!
pub trait AsPath {
    fn as_path(&self) -> &Path;
    fn get_file_name(&self) -> Option<&std::ffi::OsStr>;

    /// Size of the displayed image payload, not the containing archive.
    fn size_bytes(&self) -> u64 {
        file_size_bytes(self.as_path()).unwrap_or(0)
    }

    fn modified_time(&self) -> Option<SystemTime> {
        get_modified_time(self.as_path())
    }
}

impl AsPath for ArchiveImage {
    fn as_path(&self) -> &Path {
        &self.archive_path
    }

    fn get_file_name(&self) -> Option<&std::ffi::OsStr> {
        self.archive_path.file_name()
    }

    fn size_bytes(&self) -> u64 {
        self.size_bytes
    }
}

impl AsPath for RarArchiveImage {
    fn as_path(&self) -> &Path {
        &self.archive_path
    }

    fn get_file_name(&self) -> Option<&std::ffi::OsStr> {
        self.archive_path.file_name()
    }

    fn size_bytes(&self) -> u64 {
        self.size_bytes
    }
}

impl AsPath for S7ArchiveImage {
    fn as_path(&self) -> &Path {
        &self.archive_path
    }

    fn get_file_name(&self) -> Option<&std::ffi::OsStr> {
        self.archive_path.file_name()
    }

    fn size_bytes(&self) -> u64 {
        self.size_bytes
    }
}

impl AsPath for PathBuf {
    fn as_path(&self) -> &Path {
        self.as_path()
    }

    fn get_file_name(&self) -> Option<&std::ffi::OsStr> {
        self.file_name()
    }
}

impl AsPath for Path {
    fn as_path(&self) -> &Path {
        self
    }

    fn get_file_name(&self) -> Option<&std::ffi::OsStr> {
        self.file_name()
    }
}

impl AsPath for crate::imaging::source_info::IndexedFileInfo {
    fn as_path(&self) -> &Path {
        &self.path
    }

    fn get_file_name(&self) -> Option<&std::ffi::OsStr> {
        self.path.file_name()
    }

    fn size_bytes(&self) -> u64 {
        self.size_bytes
    }

    fn modified_time(&self) -> Option<SystemTime> {
        self.modified
    }
}

impl AsPath for crate::imaging::entry::ImageEntry {
    fn as_path(&self) -> &Path {
        use crate::imaging::entry::ImageEntry;
        match self {
            ImageEntry::File(path) => path.as_path(),
            ImageEntry::Zip(item) => item.archive_path.as_path(),
            ImageEntry::S7z(item) => item.archive_path.as_path(),
            ImageEntry::Rar(item) => item.archive_path.as_path(),
        }
    }

    fn get_file_name(&self) -> Option<&std::ffi::OsStr> {
        use crate::imaging::entry::ImageEntry;
        match self {
            ImageEntry::File(path) => path.file_name(),
            ImageEntry::Zip(item) => Path::new(&item.name).file_name(),
            ImageEntry::S7z(item) => Path::new(&item.name).file_name(),
            ImageEntry::Rar(item) => Path::new(&item.name).file_name(),
        }
    }

    fn size_bytes(&self) -> u64 {
        use crate::imaging::entry::ImageEntry;
        match self {
            ImageEntry::File(path) => file_size_bytes(path).unwrap_or(0),
            ImageEntry::Zip(item) => item.size_bytes,
            ImageEntry::S7z(item) => item.size_bytes,
            ImageEntry::Rar(item) => item.size_bytes,
        }
    }
}

/// Sort images of type T using the specified method
pub fn sort_images<T: AsPath>(images: &mut [T], method: SortMethod) {
    match method {
        SortMethod::Natural => sort_natural(images),
        SortMethod::DateNewest => sort_by_date_newest(images),
        SortMethod::DateOldest => sort_by_date_oldest(images),
        SortMethod::SizeLargest => sort_by_size(images, true),
        SortMethod::SizeSmallest => sort_by_size(images, false),
        SortMethod::Shuffle => sort_shuffle(images),
    }
}

/// Sort images naturally (alphanumerically)
pub fn sort_natural<T: AsPath>(images: &mut [T]) {
    fn compare_filenames(a: &Path, b: &Path) -> std::cmp::Ordering {
        let a_name = a.file_name().unwrap_or_default().to_string_lossy();
        let b_name = b.file_name().unwrap_or_default().to_string_lossy();
        natord::compare(&a_name.to_lowercase(), &b_name.to_lowercase())
    }

    images.sort_by(|a, b| {
        let a_path = a.as_path();
        let b_path = b.as_path();
        compare_filenames(a_path, b_path)
    });
}

/// Sort images by modification date (newest first)
pub fn sort_by_date_newest<T: AsPath>(images: &mut [T]) {
    sort_by_cached_modified_time(images, true);
}

/// Sort images by modification date (oldest first)
pub fn sort_by_date_oldest<T: AsPath>(images: &mut [T]) {
    sort_by_cached_modified_time(images, false);
}

/// Fetch each modification timestamp exactly once, then sort using the cached
/// values. `sort_by_cached_key` moves the original entries without cloning them.
fn sort_by_cached_modified_time<T: AsPath>(images: &mut [T], newest_first: bool) {
    if newest_first {
        images.sort_by_cached_key(|image| {
            std::cmp::Reverse(image.modified_time().unwrap_or(SystemTime::UNIX_EPOCH))
        });
    } else {
        images.sort_by_cached_key(|image| image.modified_time().unwrap_or(SystemTime::UNIX_EPOCH));
    }
}

/// Sort by image payload size. Archive entries already carry their uncompressed
/// size, so this never compares the size of the ZIP/7z/RAR container itself.
fn sort_by_size<T: AsPath>(images: &mut [T], largest_first: bool) {
    if largest_first {
        images.sort_by_cached_key(|image| std::cmp::Reverse(image.size_bytes()));
    } else {
        images.sort_by_cached_key(|image| image.size_bytes());
    }
}

fn file_size_bytes(path: &Path) -> Option<u64> {
    crate::imaging::source_info::cached_size(path).or_else(|| {
        #[cfg(debug_assertions)]
        crate::io_metrics::metadata_query();
        std::fs::metadata(path).ok().map(|metadata| metadata.len())
    })
}

/// Shuffle images randomly
pub fn sort_shuffle<T: AsPath>(images: &mut [T]) {
    let mut rng = rand::rng();
    images.shuffle(&mut rng);
}

/// Get file modification time, falling back to system start time if metadata fails
fn get_modified_time(path: &Path) -> Option<SystemTime> {
    crate::imaging::source_info::cached_modified(path).or_else(|| {
        #[cfg(debug_assertions)]
        crate::io_metrics::metadata_query();
        std::fs::metadata(path)
            .ok()
            .and_then(|metadata| metadata.modified().ok())
    })
}

#[cfg(test)]
mod tests {
    use super::{AsPath, SortMethod, sort_images};
    use std::path::{Path, PathBuf};

    struct SizedEntry {
        path: PathBuf,
        size_bytes: u64,
    }

    impl AsPath for SizedEntry {
        fn as_path(&self) -> &Path {
            &self.path
        }

        fn get_file_name(&self) -> Option<&std::ffi::OsStr> {
            self.path.file_name()
        }

        fn size_bytes(&self) -> u64 {
            self.size_bytes
        }
    }

    fn entries() -> Vec<SizedEntry> {
        vec![
            SizedEntry {
                path: PathBuf::from("medium.jpg"),
                size_bytes: 20,
            },
            SizedEntry {
                path: PathBuf::from("small.jpg"),
                size_bytes: 5,
            },
            SizedEntry {
                path: PathBuf::from("large.jpg"),
                size_bytes: 90,
            },
        ]
    }

    #[test]
    fn size_sort_orders_largest_and_smallest_first() {
        let mut largest_first = entries();
        sort_images(&mut largest_first, SortMethod::SizeLargest);
        assert_eq!(
            largest_first
                .iter()
                .map(|entry| entry.size_bytes)
                .collect::<Vec<_>>(),
            vec![90, 20, 5]
        );

        let mut smallest_first = entries();
        sort_images(&mut smallest_first, SortMethod::SizeSmallest);
        assert_eq!(
            smallest_first
                .iter()
                .map(|entry| entry.size_bytes)
                .collect::<Vec<_>>(),
            vec![5, 20, 90]
        );
    }
}
