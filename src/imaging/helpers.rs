use crate::imaging::core::ImageFormat;
use std::path::Path;

pub fn get_extension(path: &Path) -> Option<String> {
    path.extension()
        .and_then(|e| e.to_str())
        .map(str::to_ascii_lowercase)
}

pub fn is_supported_image(path: &Path) -> bool {
    path.extension()
        .and_then(|ext| ext.to_str())
        .and_then(ImageFormat::from_extension)
        .is_some()
}

/// Whether a path is one of the archive containers supported by the viewer.
/// Archive paths are treated as a single folder-like visibility item; their
/// member names are not independently filtered by the visibility engine.
pub fn is_supported_archive(path: &Path) -> bool {
    matches!(
        path.extension()
            .and_then(|ext| ext.to_str())
            .map(str::to_ascii_lowercase)
            .as_deref(),
        Some("zip" | "7z" | "rar")
    )
}

#[cfg(test)]
mod tests {
    use super::is_supported_archive;
    use std::path::Path;

    #[test]
    fn supported_archive_extensions_are_case_insensitive() {
        for path in ["photos.zip", "photos.ZIP", "photos.7z", "photos.RAR"] {
            assert!(is_supported_archive(Path::new(path)), "{path}");
        }
        for path in ["photos.jpg", "photos.zip.txt", "photos"] {
            assert!(!is_supported_archive(Path::new(path)), "{path}");
        }
    }
}
