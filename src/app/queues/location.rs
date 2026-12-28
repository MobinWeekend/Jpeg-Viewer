//! Which files carry GPS coordinates, read off the UI thread and cached.
use crate::imaging::entry::ImageEntry;
use eframe::egui;
use std::collections::HashMap;
use std::sync::mpsc::{Sender, channel};
use std::sync::{LazyLock, Mutex};
use std::time::{Duration, Instant, SystemTime};

/// How long an answer is trusted before the file's timestamp is checked again.
const RECHECK: Duration = Duration::from_secs(5);

#[derive(Clone, Copy)]
struct Known {
    located: Option<Option<Coords>>,
    modified: Option<SystemTime>,
    checked: Instant,
}

static CACHE: LazyLock<Mutex<HashMap<String, Known>>> = LazyLock::new(Default::default);

static WORKER: LazyLock<Sender<(ImageEntry, egui::Context)>> = LazyLock::new(|| {
    let (sender, receiver) = channel::<(ImageEntry, egui::Context)>();
    std::thread::spawn(move || {
        for (entry, ctx) in receiver {
            let (key, path) = (entry.get_id(), entry.visibility_path());
            let modified = std::fs::metadata(path).and_then(|m| m.modified()).ok();
            let previous = CACHE.lock().ok().and_then(|c| c.get(&key).copied());
            let (located, changed) = match previous {
                Some(Known { located: Some(old), modified: at, .. }) if at == modified => {
                    (old, false)
                }
                _ => (read_gps(&entry), true),
            };
            if let Ok(mut cache) = CACHE.lock() {
                let known = Known { located: Some(located), modified, checked: Instant::now() };
                cache.insert(key, known);
            }
            if changed {
                ctx.request_repaint();
            }
        }
    });
    sender
});

static DATES: LazyLock<Mutex<HashMap<String, String>>> = LazyLock::new(Default::default);

/// Capture date, filled in while the location is read.
pub(super) fn date_taken(entry: &ImageEntry) -> Option<String> {
    DATES.lock().ok()?.get(&entry.get_id()).cloned()
}

fn read_gps(entry: &ImageEntry) -> Option<Coords> {
    let reader = exif::Reader::new();
    let data = match entry {
        // Plain files are streamed, so only the metadata is read.
        ImageEntry::File(path) => {
            let file = std::fs::File::open(path).ok()?;
            reader.read_from_container(&mut std::io::BufReader::new(file))
        }
        // Archive members have to be extracted first.
        _ => {
            let bytes = crate::app::loading::read_entry_bytes_cancellable(entry, None).ok()?;
            reader.read_from_container(&mut std::io::Cursor::new(bytes.as_slice()))
        }
    }
    .ok()?;
    if let Some(date) = data.get_field(exif::Tag::DateTimeOriginal, exif::In::PRIMARY)
        && let Ok(mut dates) = DATES.lock()
    {
        dates.insert(entry.get_id(), date.display_value().to_string());
    }
    let degrees = |tag, reference, negative: u8| {
        let exif::Value::Rational(v) = &data.get_field(tag, exif::In::PRIMARY)?.value else {
            return None;
        };
        let value = v.first()?.to_f64() + v.get(1)?.to_f64() / 60.0 + v.get(2)?.to_f64() / 3600.0;
        let south_or_west = matches!(
            &data.get_field(reference, exif::In::PRIMARY)?.value,
            exif::Value::Ascii(text) if text.first().and_then(|t| t.first()) == Some(&negative)
        );
        value.is_finite().then_some(if south_or_west { -value } else { value })
    };
    use exif::Tag;
    Some((
        degrees(Tag::GPSLatitude, Tag::GPSLatitudeRef, b'S')?,
        degrees(Tag::GPSLongitude, Tag::GPSLongitudeRef, b'W')?,
    ))
}

/// `None` while a photo is still being read.
pub(super) fn has_location(entry: &ImageEntry, ctx: &egui::Context) -> Option<bool> {
    coordinates(entry, ctx).map(|found| found.is_some())
}

/// Latitude and longitude in decimal degrees.
pub(crate) type Coords = (f64, f64);

pub(crate) fn coordinates(entry: &ImageEntry, ctx: &egui::Context) -> Option<Option<Coords>> {
    let Ok(mut cache) = CACHE.lock() else {
        return None;
    };
    let key = entry.get_id();
    let known = cache.get(&key).copied();
    // A pending first read has `located: None` and is not queued twice.
    let stale = known.is_none_or(|k| k.located.is_some() && k.checked.elapsed() > RECHECK);
    if stale {
        let pending = Known { located: None, modified: None, checked: Instant::now() };
        cache.entry(key).or_insert(pending).checked = Instant::now();
        let _ = WORKER.send((entry.clone(), ctx.clone()));
    }
    known.and_then(|k| k.located)
}
