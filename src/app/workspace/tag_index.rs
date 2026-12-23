//! Background index of the descriptive tags embedded in image files (EXIF and
//! XMP), used by the Masonry search.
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

fn index() -> &'static Mutex<Index> {
    static INDEX: OnceLock<Mutex<Index>> = OnceLock::new();
    INDEX.get_or_init(Mutex::default)
}

pub(crate) fn generation() -> u64 {
    GENERATION.load(Ordering::Relaxed)
}

pub(crate) fn is_working() -> bool {
    index().lock().is_ok_and(|index| index.working)
}

pub(crate) fn lookup(path: &Path) -> Option<Tags> {
    index().lock().ok()?.tags.get(path).cloned()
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
            let Some(path) = next else { break };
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
            // Windows stores its title, comment, author, keywords and subject
            // as UTF-16 in these tags; 0x4746 is its star rating.
            let name = match field.tag.number() {
                0x4746 => "rating".to_owned(),
                0x9c9b => "title".to_owned(),
                0x9c9c => "usercomment".to_owned(),
                0x9c9d => "artist".to_owned(),
                0x9c9e => "keyword".to_owned(),
                0x9c9f => "subject".to_owned(),
                _ => field.tag.to_string().to_lowercase(),
            };
            let value = match &field.value {
                exif::Value::Byte(bytes) if (0x9c9b..=0x9c9f).contains(&field.tag.number()) => {
                    let units: Vec<u16> = bytes
                        .chunks_exact(2)
                        .map(|pair| u16::from_le_bytes([pair[0], pair[1]]))
                        .collect();
                    String::from_utf16_lossy(&units)
                }
                _ => field.display_value().with_unit(&exif).to_string(),
            };
            let value = value.trim_matches(['"', '\0', ' ']).to_lowercase();
            // Skip maker notes and other binary blobs.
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
    let Some(start) = text.find("<x:xmpmeta") else {
        return;
    };
    let packet = &text[start..];
    let packet = &packet[..packet.find("</x:xmpmeta>").unwrap_or(packet.len())];

    // Either an attribute (xmp:Rating="5") or an element (<xmp:Rating>5<).
    if let Some(at) = packet.find("xmp:Rating") {
        let rating: String = packet[at + "xmp:Rating".len()..]
            .chars()
            .skip_while(|c| matches!(c, '=' | '"' | '\'' | '>' | ' '))
            .take_while(char::is_ascii_digit)
            .collect();
        if !rating.is_empty() {
            tags.push(("rating".to_owned(), rating));
        }
    }

    for (element, name) in [
        ("dc:subject", "keyword"),
        ("dc:title", "title"),
        ("dc:description", "imagedescription"),
    ] {
        let Some(at) = packet.find(&format!("<{element}")) else {
            continue;
        };
        let body = &packet[at..];
        let body = &body[..body.find(&format!("</{element}>")).unwrap_or(0)];
        for item in body.split("<rdf:li").skip(1) {
            if let Some((_, rest)) = item.split_once('>')
                && let Some((value, _)) = rest.split_once("</rdf:li>")
                && !value.trim().is_empty()
            {
                tags.push((name.to_owned(), value.trim().to_lowercase()));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::read_xmp;

    #[test]
    fn xmp_rating_and_keywords_are_read() {
        let mut tags = Vec::new();
        read_xmp(
            "<x:xmpmeta xmp:Rating=\"4\"><dc:subject><rdf:Bag><rdf:li>Beach</rdf:li></rdf:Bag></dc:subject></x:xmpmeta>",
            &mut tags,
        );
        assert!(tags.contains(&("rating".into(), "4".into())));
        assert!(tags.contains(&("keyword".into(), "beach".into())));
    }
}
