//! Masonry search: names (with typo tolerance) and image tags.
//!
//! Every space-separated term must match; a leading `-` excludes matches.
use super::helpers::entry_display_name;
use crate::imaging::entry::ImageEntry;
use std::path::{Path, PathBuf};
use eframe::egui;

/// Shown by the search help button.
pub(super) const SEARCH_HELP: &str = "Search by name or folder; small typos are fine.\n\
Type: png, type:jpg\n\
Size: size>2mb, size<500kb\n\
Dimensions: 1920x1080, width>=1920, height<1080, mp>8\n\
Shape: landscape, portrait, square, 16:9, ratio:3:2\n\
Resolution: hd, fullhd, 4k\n\
Embedded tags: camera:canon, lens:50mm, rating:5, rating>=4,
keyword:beach, iso>800, aperture<2.8, shutter<1/100, year:2019,
author:name, or any EXIF name. Plain words also search them.
Combine terms with spaces. Put - before a term to exclude it.\n\
Tags: choose multiple in the Tags menu (Favorites, Map data available, System, and exclusion headers). All selected tags must match.\n\
Ctrl+F focuses the search box.";

#[derive(Clone, Copy)]
enum Comparison {
    Less,
    AtMost,
    Greater,
    AtLeast,
    Equal,
}

impl Comparison {
    fn test(self, actual: f64, wanted: f64) -> bool {
        match self {
            Self::Less => actual < wanted,
            Self::AtMost => actual <= wanted,
            Self::Greater => actual > wanted,
            Self::AtLeast => actual >= wanted,
            // "About equal", so that size=2mb is usable.
            Self::Equal => (actual - wanted).abs() <= wanted * 0.05,
        }
    }
}

enum Term {
    Size(Comparison, f64),
    Width(Comparison, f64),
    Height(Comparison, f64),
    Megapixels(Comparison, f64),
    Ratio(f64),
    Type(String),
    Name(String),
    Word(String),
    Field(String, Comparison, String),
}

pub(super) struct MasonryQuery {
    terms: Vec<(bool, Term)>,
}

/// What is known about one entry. Dimensions and size may not be known.
struct Subject {
    name: String,
    extension: String,
    folder: String,
    dimensions: Option<(u32, u32)>,
    size: Option<u64>,
    tags: Option<super::tag_index::Tags>,
}

impl MasonryQuery {
    pub(super) fn parse(text: &str) -> Self {
        let terms = text
            .to_lowercase()
            .split_whitespace()
            .filter_map(|raw| {
                let (negate, raw) = match raw.strip_prefix('-') {
                    Some(rest) if !rest.is_empty() => (true, rest),
                    _ => (false, raw),
                };
                parse_term(raw).map(|term| (negate, term))
            })
            .collect();
        Self { terms }
    }

    pub(super) fn is_empty(&self) -> bool {
        self.terms.is_empty()
    }

    /// Whether matching has to read embedded metadata.
    pub(super) fn needs_tags(&self) -> bool {
        self.terms
            .iter()
            .any(|(_, term)| matches!(term, Term::Word(_) | Term::Field(..)))
    }

    pub(super) fn matches(&self, entry: &ImageEntry, dimensions: Option<(u32, u32)>) -> bool {
        if self.terms.is_empty() {
            return true;
        }
        let name = entry_display_name(entry).to_lowercase();
        let extension = Path::new(&name)
            .extension()
            .and_then(|value| value.to_str())
            .map(canonical_type)
            .unwrap_or_default();
        let (folder, size) = match entry {
            ImageEntry::File(path) => (
                path.parent(),
                // Only touch the file system when the query asks about size.
                self.terms
                    .iter()
                    .any(|(_, term)| matches!(term, Term::Size(..)))
                    .then(|| crate::imaging::source_info::index_path_if_missing(path))
                    .flatten()
                    .map(|info| info.size_bytes),
            ),
            ImageEntry::Zip(item) => (Some(item.archive_path.as_path()), Some(item.size_bytes)),
            ImageEntry::S7z(item) => (Some(item.archive_path.as_path()), Some(item.size_bytes)),
            ImageEntry::Rar(item) => (Some(item.archive_path.as_path()), Some(item.size_bytes)),
        };
        let tags = match entry {
            ImageEntry::File(path) if self.needs_tags() => super::tag_index::lookup(path),
            _ => None,
        };
        let folder = folder
            .and_then(Path::file_name)
            .map(|value| value.to_string_lossy().to_lowercase())
            .unwrap_or_default();
        let subject = Subject {
            name,
            extension,
            folder,
            dimensions,
            size,
            tags,
        };
        self.terms
            .iter()
            .all(|(negate, term)| term_matches(term, &subject, *negate) != *negate)
    }
}


/// Apply the extra built-in and exclusion-header tags selected in Masonry.
/// Multiple selections use AND semantics: every selected tag must match.
pub(super) fn matches_tag_filters(
    entry: &ImageEntry,
    selected: &[String],
    favorites: &[PathBuf],
    ctx: &egui::Context,
) -> bool {
    selected.iter().all(|filter| match filter.as_str() {
        "favorite" => favorites.iter().any(|path| path == entry.visibility_path()),
        "map-data" => match crate::app::queues::coordinates(entry, ctx) {
            // Keep pending entries visible until their background metadata read completes.
            None => true,
            Some(found) => found.is_some(),
        },
        "system" => crate::imaging::visibility::item_tags(entry.visibility_path())
            .iter()
            .any(|tag| tag.header_id.is_none() && !tag.from_list),
        header_filter => {
            let Some(header_id) = header_filter.strip_prefix("header:") else {
                return false;
            };
            crate::imaging::visibility::item_tags(entry.visibility_path())
                .iter()
                .any(|tag| tag.header_id.as_deref() == Some(header_id))
        }
    })
}

fn canonical_type(extension: &str) -> String {
    match extension {
        "jpeg" | "jpe" => "jpg",
        "tiff" => "tif",
        other => other,
    }
    .to_owned()
}

/// `None` for a filter still being typed, so the grid does not empty meanwhile.
fn parse_term(raw: &str) -> Option<Term> {
    if let Some(ratio) = parse_ratio(raw) {
        return Some(Term::Ratio(ratio));
    }
    let Some(split) = raw.find([':', '<', '>', '=']) else {
        return Some(Term::Word(raw.to_owned()));
    };
    let key = &raw[..split];
    let rest = &raw[split..];
    let rest = rest.strip_prefix(':').unwrap_or(rest);
    let (comparison, value) = if let Some(value) = rest.strip_prefix(">=") {
        (Comparison::AtLeast, value)
    } else if let Some(value) = rest.strip_prefix("<=") {
        (Comparison::AtMost, value)
    } else if let Some(value) = rest.strip_prefix('>') {
        (Comparison::Greater, value)
    } else if let Some(value) = rest.strip_prefix('<') {
        (Comparison::Less, value)
    } else {
        (Comparison::Equal, rest.strip_prefix('=').unwrap_or(rest))
    };
    let number = value.parse::<f64>().ok();
    match key {
        "" | "size" => parse_size(value).map(|bytes| Term::Size(comparison, bytes)),
        "width" | "w" => number.map(|n| Term::Width(comparison, n)),
        "height" | "h" => number.map(|n| Term::Height(comparison, n)),
        "mp" => number.map(|n| Term::Megapixels(comparison, n)),
        "ratio" => parse_ratio(value).map(Term::Ratio),
        "type" | "ext" | "format" => {
            (!value.is_empty()).then(|| Term::Type(canonical_type(value.trim_start_matches('.'))))
        }
        "name" => (!value.is_empty()).then(|| Term::Name(value.to_owned())),
        _ => (!value.is_empty()).then(|| Term::Field(key.to_owned(), comparison, value.to_owned())),
    }
}

fn parse_size(value: &str) -> Option<f64> {
    let split = value.find(|c: char| c.is_ascii_alphabetic())?;
    let number: f64 = value[..split].parse().ok()?;
    let scale = match &value[split..] {
        "b" => 1.0,
        "k" | "kb" => 1024.0,
        "m" | "mb" => 1024.0 * 1024.0,
        "g" | "gb" => 1024.0 * 1024.0 * 1024.0,
        _ => return None,
    };
    Some(number * scale)
}

fn parse_ratio(value: &str) -> Option<f64> {
    let (width, height) = value.split_once(':')?;
    let width: f64 = width.parse().ok()?;
    let height: f64 = height.parse().ok()?;
    (width > 0.0 && height > 0.0).then(|| width / height)
}

fn term_matches(term: &Term, subject: &Subject, exact_only: bool) -> bool {
    let dimensions = subject
        .dimensions
        .filter(|(width, height)| *width > 0 && *height > 0);
    match term {
        Term::Size(comparison, wanted) => subject
            .size
            .is_some_and(|size| comparison.test(size as f64, *wanted)),
        Term::Width(comparison, wanted) => {
            dimensions.is_some_and(|(w, _)| comparison.test(f64::from(w), *wanted))
        }
        Term::Height(comparison, wanted) => {
            dimensions.is_some_and(|(_, h)| comparison.test(f64::from(h), *wanted))
        }
        Term::Megapixels(comparison, wanted) => dimensions.is_some_and(|(w, h)| {
            comparison.test(f64::from(w) * f64::from(h) / 1_000_000.0, *wanted)
        }),
        Term::Ratio(wanted) => dimensions
            .is_some_and(|(w, h)| (f64::from(w) / f64::from(h) - wanted).abs() <= wanted * 0.01),
        Term::Type(wanted) => subject.extension == *wanted,
        Term::Name(wanted) => subject.name.contains(wanted.as_str()),
        Term::Field(key, comparison, wanted) => subject.tags.as_ref().is_some_and(|tags| {
            tags.iter()
                .filter(|(name, _)| field_names(key).contains(&name.as_str()) || name == key)
                .any(|(_, value)| field_matches(key, *comparison, value, wanted))
        }),
        Term::Word(word) => {
            subject.name.contains(word.as_str())
                || subject.folder.contains(word.as_str())
                || subject.extension == canonical_type(word)
                || dimensions.is_some_and(|size| dimension_tag(word, size))
                || (word.chars().count() >= 3 && has_tag_text(subject, word))
                // Excluding with a fuzzy match would hide far too much.
                || (!exact_only && fuzzy_match(&subject.name, word))
        }
    }
}

/// Friendly names for the underlying tags.
fn field_names(key: &str) -> &'static [&'static str] {
    match key {
        "camera" => &["model", "make"],
        "lens" => &["lensmodel", "lensmake"],
        "tag" | "keywords" => &["keyword"],
        "iso" => &["photographicsensitivity"],
        "aperture" => &["fnumber"],
        "shutter" => &["exposuretime"],
        "focal" => &["focallength"],
        "date" | "year" | "taken" => &["datetimeoriginal", "datetime"],
        "author" => &["artist"],
        "description" => &["imagedescription"],
        "comment" => &["usercomment"],
        _ => &[],
    }
}

fn field_matches(key: &str, comparison: Comparison, value: &str, wanted: &str) -> bool {
    let numbers = leading_number(value).zip(leading_number(wanted));
    match comparison {
        // "rating:5" or "iso:100" mean that number, not any text containing it.
        Comparison::Equal if matches!(key, "rating" | "iso") => {
            numbers.is_some_and(|(actual, wanted)| actual == wanted)
        }
        Comparison::Equal => value.contains(wanted),
        _ => numbers.is_some_and(|(actual, wanted)| comparison.test(actual, wanted)),
    }
}

/// The first number in texts such as "f/2.8", "1/160 s" or "50 mm".
fn leading_number(text: &str) -> Option<f64> {
    let start = text.find(|c: char| c.is_ascii_digit())?;
    let number: String = text[start..]
        .chars()
        .take_while(|c| c.is_ascii_digit() || matches!(c, '.' | '/'))
        .collect();
    match number.split_once('/') {
        Some((top, bottom)) => Some(top.parse::<f64>().ok()? / bottom.parse::<f64>().ok()?),
        None => number.parse().ok(),
    }
}

/// Plain words only look at descriptive tags, not at every technical value.
fn has_tag_text(subject: &Subject, word: &str) -> bool {
    const DESCRIPTIVE: &[&str] = &[
        "keyword",
        "title",
        "subject",
        "artist",
        "copyright",
        "imagedescription",
        "usercomment",
        "make",
        "model",
        "lensmake",
        "lensmodel",
        "software",
        "datetimeoriginal",
    ];
    subject.tags.as_ref().is_some_and(|tags| {
        tags.iter()
            .any(|(name, value)| DESCRIPTIVE.contains(&name.as_str()) && value.contains(word))
    })
}

fn dimension_tag(word: &str, (width, height): (u32, u32)) -> bool {
    let (long, short) = (width.max(height), width.min(height));
    match word {
        "landscape" => width > height,
        "portrait" => height > width,
        "square" => width == height,
        "hd" => long >= 1280 && short >= 720,
        "fullhd" | "fhd" => long >= 1920 && short >= 1080,
        "4k" | "uhd" => long >= 3840 && short >= 2160,
        _ => word
            .split_once('x')
            .is_some_and(|(w, h)| w.parse::<u32>() == Ok(width) && h.parse::<u32>() == Ok(height)),
    }
}

/// Skipped letters ("wlppr") or, for longer words, a typo or two.
fn fuzzy_match(name: &str, word: &str) -> bool {
    let name: Vec<char> = name.chars().collect();
    let word: Vec<char> = word.chars().collect();
    if word.len() < 3 || !word.iter().any(|c| c.is_alphabetic()) {
        return false;
    }

    // Letters in order, within a window twice the word's length so that long
    // random file names do not match everything.
    let skipped = (0..name.len())
        .filter(|&start| name[start] == word[0])
        .any(|start| {
            let mut remaining = word.iter().peekable();
            for c in name.iter().skip(start).take(word.len() * 2) {
                if remaining.peek() == Some(&c) {
                    remaining.next();
                }
            }
            remaining.peek().is_none()
        });
    if skipped || word.len() < 5 {
        return skipped;
    }

    // Edit distance to the closest part of the name.
    let allowed = if word.len() >= 8 { 2 } else { 1 };
    let mut column: Vec<usize> = (0..=word.len()).collect();
    for c in &name {
        let mut diagonal = column[0];
        for i in 1..=word.len() {
            let cost = usize::from(word[i - 1] != *c);
            let value = (diagonal + cost).min(column[i] + 1).min(column[i - 1] + 1);
            diagonal = column[i];
            column[i] = value;
        }
        if column[word.len()] <= allowed {
            return true;
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::MasonryQuery;
    use crate::imaging::entry::ImageEntry;
    use eframe::egui;

    fn matches(query: &str) -> bool {
        let entry = ImageEntry::File("/pictures/wallpapers/wallhaven-602636.jpg".into());
        MasonryQuery::parse(query).matches(&entry, Some((1600, 1200)))
    }

    #[test]
    fn names_tags_and_typos_match() {
        for query in [
            "wallhaven",
            "wlhvn",
            "walhaven",
            "jpeg",
            "wallpapers",
            "4:3",
            "landscape",
            "1600x1200",
            "width>=1600",
            "mp<2",
            "-png",
            "width>",
        ] {
            assert!(matches(query), "{query}");
        }
    }

    #[test]
    fn masonry_tag_filters_match_favorites_and_combine_with_and() {
        let entry = ImageEntry::File("/pictures/wallpapers/wallhaven-602636.jpg".into());
        let favorites = vec!["/pictures/wallpapers/wallhaven-602636.jpg".into()];
        let ctx = egui::Context::default();
        assert!(super::matches_tag_filters(
            &entry,
            &["favorite".to_owned()],
            &favorites,
            &ctx,
        ));
        assert!(!super::matches_tag_filters(
            &entry,
            &["favorite".to_owned(), "header:missing".to_owned()],
            &favorites,
            &ctx,
        ));
        assert!(!super::matches_tag_filters(
            &entry,
            &["favorite".to_owned()],
            &[],
            &ctx,
        ));
    }

    #[test]
    fn unrelated_terms_do_not_match() {
        for query in ["portrait", "type:png", "height>2000", "-jpg", "sunset"] {
            assert!(!matches(query), "{query}");
        }
    }
}
