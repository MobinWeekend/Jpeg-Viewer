use crate::imaging::entry::ImageEntry;

/// Cheap preload classification based on the filename only. The actual
/// decoder checks GIF magic bytes from the shared source buffer, so opening
/// every candidate just to inspect six bytes would create a duplicate read.
pub fn is_gif_entry(entry: &ImageEntry) -> bool {
    let name = match entry {
        ImageEntry::File(path) => path.file_name().and_then(|name| name.to_str()),
        ImageEntry::Zip(item) => Some(item.name.as_str()),
        ImageEntry::S7z(item) => Some(item.name.as_str()),
        ImageEntry::Rar(item) => Some(item.name.as_str()),
    };
    name.and_then(|name| std::path::Path::new(name).extension())
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| extension.eq_ignore_ascii_case("gif"))
}
