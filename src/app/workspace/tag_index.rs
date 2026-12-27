//! Background index of the descriptive tags embedded in image files (EXIF and
//! XMP), used by the Masonry search.
use crate::app::image_metadata::{
    decode_user_comment, decode_windows_xp_text, exif_value_bytes, extract_xmp_properties,
};
use eframe::egui;
use std::collections::{HashMap, HashSet, VecDeque};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};

/// (lowercase name, lowercase value) pairs of one file.
pub(crate) type Tags = Arc<Vec<(String, String)>>;

/// XMP packets sit near the start of the file.
const XMP_SCAN_BYTES: u64 = 512 * 1024;
const PUBLISH_EVERY: usize = 32;

#[derive(Default)]
struct Index {
    tags: HashMap<PathBuf, Tags>,
    queue: VecDeque<PathBuf>,
    queued: HashSet<PathBuf>,
    working: bool,
}

/// Advances whenever more results are ready, so cached filters can refresh.
static GENERATION: AtomicU64 = AtomicU64::new(0);
/// Advances only after the current request queue drains. The visibility UI
/// uses this to relist source-filtered collections after asynchronous tags land.
static COMPLETED_GENERATION: AtomicU64 = AtomicU64::new(0);

fn index() -> &'static Mutex<Index> {
    static INDEX: OnceLock<Mutex<Index>> = OnceLock::new();
    INDEX.get_or_init(Mutex::default)
}

/// Context used to repaint the UI when a visibility lookup lazily requests
/// metadata tags. Masonry may still submit bulk requests directly, while all
/// other views get the same index through the central visibility engine.
fn repaint_context() -> &'static Mutex<Option<egui::Context>> {
    static CONTEXT: OnceLock<Mutex<Option<egui::Context>>> = OnceLock::new();
    CONTEXT.get_or_init(|| Mutex::new(None))
}

pub(crate) fn set_repaint_context(ctx: &egui::Context) {
    if let Ok(mut context) = repaint_context().lock() {
        *context = Some(ctx.clone());
    }
}

fn is_indexable_image(path: &Path) -> bool {
    crate::imaging::helpers::is_supported_image(path)
        && !crate::imaging::helpers::is_supported_archive(path)
}

pub(crate) fn generation() -> u64 {
    GENERATION.load(Ordering::Relaxed)
}

pub(crate) fn completed_generation() -> u64 {
    COMPLETED_GENERATION.load(Ordering::Relaxed)
}

pub(crate) fn is_working() -> bool {
    index().lock().is_ok_and(|index| index.working)
}

pub(crate) fn lookup(path: &Path) -> Option<Tags> {
    let found = index().lock().ok()?.tags.get(path).cloned();
    if found.is_none() && is_indexable_image(path) {
        let ctx = repaint_context()
            .lock()
            .ok()
            .and_then(|context| context.as_ref().cloned());
        if let Some(ctx) = ctx {
            let owned_path = path.to_path_buf();
            request(std::iter::once(&owned_path), &ctx);
        }
    }
    found
}

/// Drop what is known about a file that has been rewritten.
pub(crate) fn forget(path: &Path) {
    if let Ok(mut index) = index().lock() {
        index.tags.remove(path);
    }
    GENERATION.fetch_add(1, Ordering::Relaxed);
}

/// Read the tags of any files not indexed yet, on a background thread.
pub(crate) fn request<'a>(paths: impl Iterator<Item = &'a PathBuf>, ctx: &egui::Context) {
    let Ok(mut guard) = index().lock() else {
        return;
    };
    for path in paths {
        if !guard.tags.contains_key(path) && guard.queued.insert(path.clone()) {
            guard.queue.push_back(path.clone());
        }
    }
    if guard.working || guard.queue.is_empty() {
        return;
    }
    guard.working = true;
    drop(guard);

    let ctx = ctx.clone();
    std::thread::spawn(move || {
        let mut unpublished = 0;
        loop {
            let next = match index().lock() {
                Ok(mut guard) => {
                    let next = guard.queue.pop_front();
                    guard.working = next.is_some();
                    next
                }
                Err(_) => return,
            };
            let Some(path) = next else {
                COMPLETED_GENERATION.fetch_add(1, Ordering::Relaxed);
                ctx.request_repaint();
                break;
            };
            let tags = Arc::new(read_tags(&path));
            if let Ok(mut guard) = index().lock() {
                guard.queued.remove(&path);
                guard.tags.insert(path, tags);
            }
            unpublished += 1;
            if unpublished == PUBLISH_EVERY {
                unpublished = 0;
                GENERATION.fetch_add(1, Ordering::Relaxed);
                ctx.request_repaint();
            }
        }
        GENERATION.fetch_add(1, Ordering::Relaxed);
        ctx.request_repaint();
    });
}

fn read_tags(path: &Path) -> Vec<(String, String)> {
    let mut tags = Vec::new();
    if let Ok(file) = std::fs::File::open(path)
        && let Ok(exif) =
            exif::Reader::new().read_from_container(&mut std::io::BufReader::new(file))
    {
        for field in exif.fields() {
            if field.ifd_num == exif::In::THUMBNAIL {
                continue;
            }
            let tag_id = field.tag.number();
            // XMP packets and MakerNotes are not ordinary text fields. XMP is
            // handled by the XML scanner below, while MakerNotes are omitted.
            // Unknown/private tags are technical metadata, not useful text
            // search terms (and can otherwise add misleading numeric tokens).
            if matches!(
                tag_id,
                700 | 0x927C | 0xC5D8 | 0xC5D9 | 0xC5E0 | 0xC640 | 0xC6C5 | 0xC6DC
            ) || field.tag.to_string().starts_with("Tag(")
            {
                continue;
            }
            // Windows stores title, comment, author, keywords and subject as
            // UTF-16LE BYTE fields; 0x4746 is its star-rating field.
            let name = match tag_id {
                0x4746 => "rating".to_owned(),
                0x9c9b => "title".to_owned(),
                0x9c9c => "usercomment".to_owned(),
                0x9c9d => "artist".to_owned(),
                0x9c9e => "keyword".to_owned(),
                0x9c9f => "subject".to_owned(),
                0x9286 => "usercomment".to_owned(),
                _ => field.tag.to_string().to_lowercase(),
            };
            let value = if (0x9c9b..=0x9c9f).contains(&tag_id) {
                exif_value_bytes(&field.value).and_then(decode_windows_xp_text)
            } else if tag_id == 0x9286 && field.tag.context() == exif::Context::Exif {
                exif_value_bytes(&field.value)
                    .and_then(|bytes| decode_user_comment(bytes, exif.little_endian()))
            } else if matches!(
                &field.value,
                exif::Value::Byte(_) | exif::Value::Undefined(_, _) | exif::Value::Unknown(_, _, _)
            ) {
                None
            } else {
                Some(field.display_value().with_unit(&exif).to_string())
            };
            let Some(value) = value else { continue };
            let value = value.trim_matches(['"', '\0', ' ']).to_lowercase();
            if !value.is_empty() && value.len() <= 300 {
                tags.push((name, value));
            }
        }
    }

    let mut head = Vec::new();
    if let Ok(file) = std::fs::File::open(path)
        && file.take(XMP_SCAN_BYTES).read_to_end(&mut head).is_ok()
    {
        read_xmp(&String::from_utf8_lossy(&head), &mut tags);
    }
    tags
}

fn read_xmp(text: &str, tags: &mut Vec<(String, String)>) {
    for (name, value) in extract_xmp_properties(text) {
        let name = match name.as_str() {
            "Title" => "title",
            "Description" => "imagedescription",
            "Creator / Artist" => "artist",
            "Copyright" => "copyright",
            "Keywords" => "keyword",
            "Rating" => "rating",
            "Label" => "label",
            "Create date" => "createdate",
            "Modify date" => "modifydate",
            "Software" => "software",
            "Headline" => "headline",
            other => other,
        };
        let value = value.trim().to_lowercase();
        if !value.is_empty() && value.len() <= 300 {
            let tag = (name.to_owned(), value);
            if !tags.contains(&tag) {
                tags.push(tag);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::read_xmp;

    #[test]
    fn only_physical_images_are_indexable() {
        use super::is_indexable_image;
        use std::path::Path;

        assert!(is_indexable_image(Path::new("photo.jpg")));
        assert!(is_indexable_image(Path::new("photo.tiff")));
        assert!(!is_indexable_image(Path::new("photos.zip")));
        assert!(!is_indexable_image(Path::new("photos.7z")));
        assert!(!is_indexable_image(Path::new("photos.rar")));
        assert!(!is_indexable_image(Path::new("folder")));
    }

    #[test]
    fn xmp_rating_and_keywords_are_read() {
        let mut tags = Vec::new();
        read_xmp(
            "<x:xmpmeta xmlns:x=\"adobe:ns:meta/\" xmlns:xmp=\"http://ns.adobe.com/xap/1.0/\" xmlns:dc=\"http://purl.org/dc/elements/1.1/\" xmlns:rdf=\"http://www.w3.org/1999/02/22-rdf-syntax-ns#\" xmp:Rating=\"4\"><dc:subject><rdf:Bag><rdf:li>Beach</rdf:li></rdf:Bag></dc:subject></x:xmpmeta>",
            &mut tags,
        );
        assert!(tags.contains(&("rating".into(), "4".into())));
        assert!(tags.contains(&("keyword".into(), "beach".into())));
    }
}
