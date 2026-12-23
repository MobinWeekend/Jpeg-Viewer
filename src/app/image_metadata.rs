use crate::app::types::ViewerApp;
use crate::decoder::default_registry;
use crate::decoder::format_detection::detect_format;
use crate::imaging::core::ImageFormat;
use crate::imaging::entry::ImageEntry;
use chrono::{DateTime, Local};
use exif::{Reader as ExifReader, Value as ExifValue};
use std::io::Cursor;
use std::path::PathBuf;
use std::time::SystemTime;

#[derive(Clone, Debug, Default)]
pub struct FileMetadata {
    pub name: Option<String>,
    pub extension: Option<String>,
    pub source: Option<String>,
    pub file_size: Option<u64>,
    pub modified: Option<String>,
    pub created: Option<String>,
    pub read_only: Option<bool>,
    pub format: Option<ImageFormat>,
    pub dimensions: Option<(u32, u32)>,
    pub aspect_ratio: Option<String>,
    pub megapixels: Option<f64>,
    pub pixel_count: Option<u64>,
    pub decoded_color: Option<String>,
    pub decoded_bit_depth: Option<String>,
    pub estimated_uncompressed_size: Option<u64>,
    pub animated: Option<bool>,
    pub frame_count: Option<usize>,
    pub dpi: Option<(f64, f64)>,
    pub exif: Vec<(String, String)>,
    pub mismatch: bool,
    /// Red, green and blue value counts of the decoded image.
    pub histogram: Option<std::sync::Arc<[[u32; 256]; 3]>>,
    pub current_extension: Option<String>,
    /// Precise source-file identity used to invalidate cached image metadata
    /// and textures after an external replacement or modification.
    pub(crate) source_stamp: Option<(u64, SystemTime)>,
}

impl ViewerApp {
    /// Construct detailed metadata from bytes already read by the image loader.
    /// This is deliberately independent of ViewerApp so the current-image load
    /// worker can share one source read between decoding and metadata extraction.
    pub(crate) fn build_file_metadata_from_bytes(
        entry: &ImageEntry,
        bytes: Option<&[u8]>,
    ) -> FileMetadata {
        // The source-byte loader refreshes this record using the same
        // filesystem metadata snapshot that validates its cache key.
        let indexed_info = match entry {
            ImageEntry::File(path) => crate::imaging::source_info::get(path),
            _ => None,
        };
        let format = indexed_info
            .as_ref()
            .and_then(|info| info.format)
            .or_else(|| bytes.and_then(detect_format));
        // Parse EXIF once from the already-loaded byte buffer. Besides filling
        // the File Info panel, orientation is needed to store display-space
        // dimensions consistently for Masonry and the sidebar.
        let (exif_fields, dpi, exif_orientation) = bytes.map(read_exif).unwrap_or_default();
        let dimensions = indexed_info
            .as_ref()
            // Cached dimensions are already in display orientation because
            // both the header probe and previous full-load path normalize EXIF.
            .and_then(|info| info.dimensions)
            .or_else(|| {
                bytes.and_then(|bytes| {
                    format
                        .and_then(|format| default_registry().dimensions(bytes, format).ok())
                        .map(|(width, height)| {
                            if matches!(exif_orientation, Some(5..=8)) {
                                (height, width)
                            } else {
                                (width, height)
                            }
                        })
                })
            });
        if let ImageEntry::File(path) = entry {
            // A full load already has the source bytes. Save its probe result so
            // later thumbnail/Masonry work does not reopen the file for header
            // dimensions or repeat format detection.
            crate::imaging::source_info::update_probe(path, format, dimensions);
        }
        let name = match entry {
            ImageEntry::File(path) => indexed_info
                .as_ref()
                .map(|info| info.file_name.clone())
                .unwrap_or_else(|| {
                    path.file_name()
                        .map(|name| name.to_string_lossy().into_owned())
                        .unwrap_or_else(|| path.to_string_lossy().into_owned())
                }),
            ImageEntry::Zip(zip) => zip.name.clone(),
            ImageEntry::S7z(s7z) => s7z.name.clone(),
            ImageEntry::Rar(rar) => rar.name.clone(),
        };
        let mut metadata = FileMetadata {
            name: Some(name),
            format,
            dimensions,
            ..Default::default()
        };

        let source_path = match entry {
            ImageEntry::File(path) => Some(path.clone()),
            ImageEntry::Zip(zip) => Some(zip.archive_path.clone()),
            ImageEntry::S7z(s7z) => Some(s7z.archive_path.clone()),
            ImageEntry::Rar(rar) => Some(rar.archive_path.clone()),
        };
        metadata.source = match entry {
            ImageEntry::File(_) => source_path
                .as_ref()
                .map(|path| path.to_string_lossy().into_owned()),
            ImageEntry::Zip(zip) => Some(format!(
                "{}#{}",
                zip.archive_path.to_string_lossy(),
                zip.name
            )),
            ImageEntry::S7z(s7z) => Some(format!(
                "{}#{}",
                s7z.archive_path.to_string_lossy(),
                s7z.name
            )),
            ImageEntry::Rar(rar) => Some(format!(
                "{}#{}",
                rar.archive_path.to_string_lossy(),
                rar.name
            )),
        };

        if let ImageEntry::File(path) = entry {
            metadata.extension = indexed_info
                .as_ref()
                .and_then(|info| info.extension.clone())
                .or_else(|| {
                    path.extension()
                        .and_then(|extension| extension.to_str())
                        .map(|extension| extension.to_ascii_lowercase())
                });
            metadata.current_extension = metadata.extension.clone();
            if let Some(info) = &indexed_info {
                metadata.file_size = Some(info.size_bytes);
                metadata.modified = info.modified.map(Self::format_metadata_system_time);
                metadata.created = info.created.map(Self::format_metadata_system_time);
                metadata.read_only = Some(info.read_only);
                metadata.source_stamp = info.modified.map(|modified| (info.size_bytes, modified));
            }
        } else {
            metadata.extension = metadata.name.as_deref().and_then(|name| {
                PathBuf::from(name)
                    .extension()
                    .and_then(|extension| extension.to_str())
                    .map(|extension| extension.to_ascii_lowercase())
            });
            metadata.file_size = bytes.map(|bytes| bytes.len() as u64);
        }

        // For regular files, reuse the single metadata query captured during
        // indexing. Archive members still query their containing archive here.
        if let Some(path) = source_path.as_deref()
            && !matches!(entry, ImageEntry::File(_))
        {
            #[cfg(debug_assertions)]
            crate::io_metrics::metadata_query();
            if let Ok(fs) = std::fs::metadata(path) {
                if let Some(modified) = fs.modified().ok() {
                    metadata.source_stamp = Some((fs.len(), modified));
                }
            }
        }

        if let ImageEntry::File(path) = entry
            && metadata.dimensions.is_some()
        {
            crate::imaging::source_info::update_dimensions(path, metadata.dimensions);
        }

        if let Some((width, height)) = dimensions
            && width > 0
            && height > 0
        {
            let pixels = width as u64 * height as u64;
            metadata.pixel_count = Some(pixels);
            metadata.megapixels = Some(pixels as f64 / 1_000_000.0);
            metadata.estimated_uncompressed_size = Some(pixels.saturating_mul(4));
            if let Some(label) = crate::app::aspect_ratio::AspectRatio::get_label(width, height) {
                metadata.aspect_ratio = Some(label.to_string());
            }
        }

        if let Some(bytes) = bytes {
            if let Some(format) = format
                && let Ok(Some(color)) = default_registry().color_info(bytes, format)
            {
                metadata.decoded_color = Some(color.description);
                metadata.decoded_bit_depth =
                    Some(format!("{}-bit per channel", color.bits_per_channel));
            }
            // GIF frame metadata is populated from the decoded animation result
            // in the shared loader. Parsing the full animation here would decode
            // every frame a second time just to fill the File Info panel.
        }
        metadata.exif = exif_fields;
        metadata.dpi = dpi;
        metadata
    }

    fn format_metadata_system_time(time: SystemTime) -> String {
        let datetime: DateTime<Local> = time.into();
        datetime.format("%b %d, %Y at %I:%M %p").to_string()
    }
}

fn read_exif(bytes: &[u8]) -> (Vec<(String, String)>, Option<(f64, f64)>, Option<u32>) {
    let mut cursor = Cursor::new(bytes);
    let exif = match ExifReader::new().read_from_container(&mut cursor) {
        Ok(exif) => exif,
        Err(_) => return (Vec::new(), None, None),
    };
    let orientation = exif
        .get_field(exif::Tag::Orientation, exif::In::PRIMARY)
        .and_then(|field| field.value.get_uint(0));

    let mut fields: Vec<(String, String)> = Vec::new();
    for field in exif.fields() {
        // The embedded thumbnail has its own tags, which do not describe the image.
        if field.ifd_num == exif::In::THUMBNAIL {
            continue;
        }
        // `Display` gives the tag's name; `Debug` only gives its number.
        let tag_name = field.tag.to_string();
        let value = field.display_value().with_unit(&exif).to_string();
        if !value.is_empty() {
            let display_name = match tag_name.as_str() {
                "PhotographicSensitivity" | "ISOSpeedRatings" => "ISO",
                "DateTimeOriginal" | "DateTimeDigitized" => "Date Taken",
                "LensModel" => "Lens",
                "FocalLengthIn35mmFilm" => "35mm Focal Length",
                "ImageDescription" => "Description",
                "ImageUniqueID" => "Image ID",
                "PixelXDimension" => "EXIF Width",
                "PixelYDimension" => "EXIF Height",
                "FNumber" => "Aperture",
                "ExposureTime" => "Shutter Speed",
                "FocalLength" => "Focal Length",
                "ExposureBiasValue" => "Exposure Bias",
                "Artist" => "Creator / Artist",
                "Copyright" => "Copyright",
                "Software" => "Software",
                other => other,
            };
            if !fields.iter().any(|entry| entry.0 == display_name) {
                fields.push((display_name.to_string(), value));
            }
        }
    }

    if let Some(gps) = gps_coordinates(&exif) {
        fields.push(("GPS".to_string(), gps));
    }

    let x = exif
        .fields()
        .find(|f| f.tag.to_string() == "XResolution");
    let y = exif
        .fields()
        .find(|f| f.tag.to_string() == "YResolution");
    let dpi = match (x, y) {
        (Some(x), Some(y)) => match (rational_value(&x.value), rational_value(&y.value)) {
            (Some(x), Some(y)) if x > 0.0 && y > 0.0 => Some((x, y)),
            _ => None,
        },
        _ => None,
    };

    (fields, dpi, orientation)
}

fn gps_coordinates(exif: &exif::Exif) -> Option<String> {
    let latitude = exif
        .fields()
        .find(|f| f.tag.to_string() == "GPSLatitude")
        .and_then(|f| gps_triplet(&f.value));
    let longitude = exif
        .fields()
        .find(|f| f.tag.to_string() == "GPSLongitude")
        .and_then(|f| gps_triplet(&f.value));

    let lat_ref = exif
        .fields()
        .find(|f| f.tag.to_string() == "GPSLatitudeRef")
        .map(|f| f.display_value().to_string());
    let lon_ref = exif
        .fields()
        .find(|f| f.tag.to_string() == "GPSLongitudeRef")
        .map(|f| f.display_value().to_string());

    match (latitude, longitude) {
        (Some(lat), Some(lon)) => {
            let lat_sign = if lat_ref.as_deref().unwrap_or("").contains('S') {
                -1.0
            } else {
                1.0
            };
            let lon_sign = if lon_ref.as_deref().unwrap_or("").contains('W') {
                -1.0
            } else {
                1.0
            };
            Some(format!("{:.6}, {:.6}", lat * lat_sign, lon * lon_sign))
        }
        _ => None,
    }
}

fn gps_triplet(value: &ExifValue) -> Option<f64> {
    match value {
        ExifValue::Rational(values) if values.len() >= 3 => {
            let d = if values[0].denom == 0 {
                return None;
            } else {
                values[0].num as f64 / values[0].denom as f64
            };
            let m = if values[1].denom == 0 {
                return None;
            } else {
                values[1].num as f64 / values[1].denom as f64
            };
            let s = if values[2].denom == 0 {
                return None;
            } else {
                values[2].num as f64 / values[2].denom as f64
            };
            Some(d + m / 60.0 + s / 3600.0)
        }
        _ => None,
    }
}

fn rational_value(value: &ExifValue) -> Option<f64> {
    match value {
        ExifValue::Rational(values) => values.first().map(|r| {
            if r.denom == 0 {
                0.0
            } else {
                r.num as f64 / r.denom as f64
            }
        }),
        ExifValue::SRational(values) => values.first().map(|r| {
            if r.denom == 0 {
                0.0
            } else {
                r.num as f64 / r.denom as f64
            }
        }),
        _ => None,
    }
}

/// Count channel values of RGBA8 pixels, sampling large images so the cost
/// stays small. Fully transparent pixels are ignored.
pub(crate) fn rgb_histogram(rgba: &[u8]) -> [[u32; 256]; 3] {
    const MAX_SAMPLES: usize = 500_000;
    let step = (rgba.len() / 4 / MAX_SAMPLES).max(1);
    let mut histogram = [[0u32; 256]; 3];
    for pixel in rgba.chunks_exact(4).step_by(step) {
        if pixel[3] != 0 {
            for channel in 0..3 {
                histogram[channel][pixel[channel] as usize] += 1;
            }
        }
    }
    histogram
}
