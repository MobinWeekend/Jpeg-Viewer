use crate::app::types::ViewerApp;
use crate::decoder::default_registry;
use crate::decoder::format_detection::detect_format;
use crate::imaging::core::ImageFormat;
use crate::imaging::entry::ImageEntry;
use chrono::{DateTime, Local};
use encoding_rs::{ISO_2022_JP, SHIFT_JIS};
use exif::{Reader as ExifReader, Value as ExifValue};
use std::io::Cursor;
use std::path::PathBuf;
use std::time::SystemTime;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MetadataCategory {
    Standard,
    User,
    Manufacturer,
    Technical,
}

impl MetadataCategory {
    pub(crate) const ALL: [Self; 4] = [
        Self::Standard,
        Self::User,
        Self::Manufacturer,
        Self::Technical,
    ];

    pub(crate) fn title(self) -> &'static str {
        match self {
            Self::Standard => "Standard metadata",
            Self::User => "User metadata",
            Self::Manufacturer => "Manufacturer metadata",
            Self::Technical => "Technical / binary metadata",
        }
    }

    pub(crate) fn id(self) -> &'static str {
        match self {
            Self::Standard => "standard",
            Self::User => "user",
            Self::Manufacturer => "manufacturer",
            Self::Technical => "technical",
        }
    }

    pub(crate) fn default_open(self) -> bool {
        matches!(self, Self::Standard | Self::User)
    }
}

#[derive(Clone, Debug)]
pub struct MetadataEntry {
    pub category: MetadataCategory,
    pub name: String,
    pub value: String,
    pub tag_id: Option<u16>,
    pub namespace: Option<String>,
    pub ifd: Option<u16>,
    pub value_type: Option<String>,
    pub byte_length: Option<usize>,
    pub source: Option<String>,
}

impl MetadataEntry {
    pub(crate) fn simple(category: MetadataCategory, name: &str, value: &str) -> Self {
        Self {
            category,
            name: name.to_owned(),
            value: value.to_owned(),
            tag_id: None,
            namespace: None,
            ifd: None,
            value_type: None,
            byte_length: None,
            source: None,
        }
    }

    pub(crate) fn details(&self) -> Option<String> {
        let mut parts = Vec::new();
        if let Some(source) = &self.source {
            parts.push(source.clone());
        }
        if let Some(namespace) = &self.namespace {
            parts.push(namespace.clone());
        }
        if let Some(tag_id) = self.tag_id {
            parts.push(format!("Tag 0x{tag_id:04X}"));
        }
        if let Some(ifd) = self.ifd {
            parts.push(format!("IFD {ifd}"));
        }
        if let Some(value_type) = &self.value_type {
            parts.push(value_type.clone());
        }
        if let Some(byte_length) = self.byte_length {
            parts.push(format!("{byte_length} bytes"));
        }
        (!parts.is_empty()).then(|| parts.join(" · "))
    }
}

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
    pub exif: Vec<MetadataEntry>,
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

fn read_exif(bytes: &[u8]) -> (Vec<MetadataEntry>, Option<(f64, f64)>, Option<u32>) {
    let mut cursor = Cursor::new(bytes);
    let exif = match ExifReader::new().read_from_container(&mut cursor) {
        Ok(exif) => exif,
        Err(_) => return (standalone_xmp_entries(bytes), None, None),
    };
    let orientation = exif
        .get_field(exif::Tag::Orientation, exif::In::PRIMARY)
        .and_then(|field| field.value.get_uint(0));

    // These private tag IDs are only interpreted as Canon CR2 fields when the
    // container has the CR2-specific "CR" header signature. A Canon camera Make
    // alone is insufficient because ordinary TIFF/DNG files can use other tags.
    let is_canon_cr2 = bytes.get(8..10).is_some_and(|signature| signature == b"CR");

    let mut fields = Vec::new();
    for field in exif.fields() {
        // The embedded thumbnail has its own tags, which do not describe the image.
        if field.ifd_num == exif::In::THUMBNAIL {
            continue;
        }

        let tag_id = field.tag.number();
        let tag_name = field.tag.to_string();

        // The EXIF library escapes non-ASCII bytes. Editors (including ours)
        // store UTF-8 names and captions, so show those as written.
        if let ExifValue::Ascii(parts) = &field.value
            && parts.iter().any(|part| !part.is_ascii())
            && let Ok(text) = parts
                .iter()
                .map(|part| std::str::from_utf8(part))
                .collect::<Result<Vec<_>, _>>()
        {
            let value = format!("\"{}\"", text.join(", "));
            push_metadata_entry(
                &mut fields,
                MetadataEntry {
                    category: MetadataCategory::Standard,
                    name: tag_name,
                    value,
                    tag_id: Some(tag_id),
                    namespace: Some(format!("{:?}", field.tag.context())),
                    ifd: Some(field.ifd_num.index()),
                    value_type: Some(exif_value_type(&field.value)),
                    byte_length: Some(exif_value_byte_length(&field.value)),
                    source: Some("EXIF".to_owned()),
                },
            );
            continue;
        }
        let ifd = field.ifd_num.index();
        let value_type = exif_value_type(&field.value);
        let byte_length = exif_value_byte_length(&field.value);

        // XMP is an XML packet, not a string or integer TIFF value. Parse the
        // packet and expose its descriptive properties as user metadata.
        if tag_id == 700 && field.tag.context() == exif::Context::Tiff {
            let packet = exif_value_bytes(&field.value);
            if let Some(packet) = packet {
                let packet_text = String::from_utf8_lossy(packet);
                let parsed = extract_xmp_properties(&packet_text);
                if parsed.is_empty() {
                    push_metadata_entry(
                        &mut fields,
                        MetadataEntry {
                            category: MetadataCategory::Technical,
                            name: "XMP packet".to_owned(),
                            value: format!(
                                "No supported XMP properties found ({} bytes)",
                                packet.len()
                            ),
                            tag_id: Some(tag_id),
                            namespace: Some(format!("{:?}", field.tag.context())),
                            ifd: Some(ifd),
                            value_type: Some(value_type),
                            byte_length: Some(packet.len()),
                            source: Some("XMP".to_owned()),
                        },
                    );
                } else {
                    for (name, value) in parsed {
                        push_metadata_entry(
                            &mut fields,
                            MetadataEntry {
                                category: MetadataCategory::User,
                                name,
                                value,
                                tag_id: Some(tag_id),
                                namespace: Some(format!("{:?}", field.tag.context())),
                                ifd: Some(ifd),
                                value_type: Some(value_type.clone()),
                                byte_length: Some(packet.len()),
                                source: Some("XMP".to_owned()),
                            },
                        );
                    }
                }
            }
            continue;
        }

        // MakerNote is deliberately retained in the source file, but its raw
        // vendor-specific bytes are not useful (or safe) to print in the UI.
        if tag_id == 0x927C && field.tag.context() == exif::Context::Exif {
            push_metadata_entry(
                &mut fields,
                MetadataEntry {
                    category: MetadataCategory::Manufacturer,
                    name: "MakerNote".to_owned(),
                    value: format!("Binary manufacturer data ({} bytes)", byte_length),
                    tag_id: Some(tag_id),
                    namespace: Some(format!("{:?}", field.tag.context())),
                    ifd: Some(ifd),
                    value_type: Some(value_type),
                    byte_length: Some(byte_length),
                    source: Some("EXIF".to_owned()),
                },
            );
            continue;
        }

        if tag_id == 0x9286 && field.tag.context() == exif::Context::Exif {
            let decoded = exif_value_bytes(&field.value)
                .and_then(|bytes| decode_user_comment(bytes, exif.little_endian()));
            push_metadata_entry(
                &mut fields,
                MetadataEntry {
                    category: MetadataCategory::User,
                    name: "User comment".to_owned(),
                    value: decoded.unwrap_or_else(|| {
                        format!("Comment could not be decoded ({} bytes)", byte_length)
                    }),
                    tag_id: Some(tag_id),
                    namespace: Some(format!("{:?}", field.tag.context())),
                    ifd: Some(ifd),
                    value_type: Some(value_type),
                    byte_length: Some(byte_length),
                    source: Some("EXIF".to_owned()),
                },
            );
            continue;
        }

        // Windows XP metadata is stored as UTF-16LE in BYTE fields, unlike
        // the normal ASCII strings used by most EXIF text tags.
        if let Some(name) = windows_xp_tag_name(tag_id) {
            let value = exif_value_bytes(&field.value)
                .and_then(decode_windows_xp_text)
                .unwrap_or_else(|| safe_exif_value(field, &exif));
            if !value.trim().is_empty() {
                push_metadata_entry(
                    &mut fields,
                    MetadataEntry {
                        category: MetadataCategory::User,
                        name: name.to_owned(),
                        value,
                        tag_id: Some(tag_id),
                        namespace: Some(format!("{:?}", field.tag.context())),
                        ifd: Some(ifd),
                        value_type: Some(value_type),
                        byte_length: Some(byte_length),
                        source: Some("EXIF".to_owned()),
                    },
                );
            }
            continue;
        }

        let (category, display_name, value) = if is_canon_cr2
            && field.tag.context() == exif::Context::Tiff
            && is_canon_cr2_tag(tag_id)
        {
            let (category, name) = match tag_id {
                0xC5D8 | 0xC5D9 | 0xC5E0 => (
                    MetadataCategory::Manufacturer,
                    format!("Canon private tag 0x{tag_id:04X}"),
                ),
                0xC6C5 => (
                    MetadataCategory::Manufacturer,
                    "Canon private RAW tag 0xC6C5".to_owned(),
                ),
                0xC6DC => (
                    MetadataCategory::Manufacturer,
                    "Canon private tag 0xC6DC".to_owned(),
                ),
                0xC640 => (MetadataCategory::Technical, "RAW slice layout".to_owned()),
                _ => (
                    MetadataCategory::Technical,
                    format!("TIFF tag 0x{tag_id:04X}"),
                ),
            };
            (
                category,
                name,
                canon_cr2_tag_value(tag_id, &field.value, field, &exif),
            )
        } else if tag_name.starts_with("Tag(") {
            // Unknown/private TIFF tags are technical information by default.
            // Keep their numeric values when small, but never dump binary blobs.
            (
                MetadataCategory::Technical,
                format!("TIFF tag 0x{tag_id:04X}"),
                safe_exif_value(field, &exif),
            )
        } else {
            let category = if is_user_metadata_tag(tag_id, &tag_name) {
                MetadataCategory::User
            } else {
                MetadataCategory::Standard
            };
            let display_name = if tag_id == 0x4746 {
                "Rating".to_owned()
            } else {
                metadata_display_name(&tag_name)
            };
            let value = safe_exif_value(field, &exif);
            (category, display_name, value)
        };

        if value.trim().is_empty() {
            continue;
        }
        push_metadata_entry(
            &mut fields,
            MetadataEntry {
                category,
                name: display_name,
                value,
                tag_id: Some(tag_id),
                namespace: Some(format!("{:?}", field.tag.context())),
                ifd: Some(ifd),
                value_type: Some(value_type),
                byte_length: Some(byte_length),
                source: Some("EXIF".to_owned()),
            },
        );
    }

    // JPEG XMP normally lives in a separate APP1 segment rather than the EXIF
    // TIFF directory. Scan the already-loaded source bytes and merge properties
    // without duplicating values found in TIFF tag 700.
    for entry in standalone_xmp_entries(bytes) {
        push_metadata_entry(&mut fields, entry);
    }

    if let Some(gps) = gps_coordinates(&exif) {
        push_metadata_entry(
            &mut fields,
            MetadataEntry::simple(MetadataCategory::Standard, "GPS", &gps),
        );
    }

    let x = exif.fields().find(|f| f.tag.to_string() == "XResolution");
    let y = exif.fields().find(|f| f.tag.to_string() == "YResolution");
    let dpi = match (x, y) {
        (Some(x), Some(y)) => match (rational_value(&x.value), rational_value(&y.value)) {
            (Some(x), Some(y)) if x > 0.0 && y > 0.0 => Some((x, y)),
            _ => None,
        },
        _ => None,
    };

    (fields, dpi, orientation)
}

fn metadata_display_name(tag_name: &str) -> String {
    match tag_name {
        "PhotographicSensitivity" | "ISOSpeedRatings" => "ISO".to_owned(),
        "DateTimeOriginal" | "DateTimeDigitized" => "Date Taken".to_owned(),
        "LensModel" => "Lens".to_owned(),
        "FocalLengthIn35mmFilm" => "35mm Focal Length".to_owned(),
        "ImageDescription" => "Description".to_owned(),
        "ImageUniqueID" => "Image ID".to_owned(),
        "PixelXDimension" => "EXIF Width".to_owned(),
        "PixelYDimension" => "EXIF Height".to_owned(),
        "FNumber" => "Aperture".to_owned(),
        "ExposureTime" => "Shutter Speed".to_owned(),
        "FocalLength" => "Focal Length".to_owned(),
        "ExposureBiasValue" => "Exposure Bias".to_owned(),
        "Artist" => "Creator / Artist".to_owned(),
        "Copyright" => "Copyright".to_owned(),
        "Software" => "Software".to_owned(),
        other => other.to_owned(),
    }
}

fn is_user_metadata_tag(tag_id: u16, tag_name: &str) -> bool {
    matches!(tag_id, 0x010E | 0x013B | 0x8298 | 0x4746)
        || matches!(
            tag_name,
            "ImageDescription"
                | "Artist"
                | "Copyright"
                | "XPTitle"
                | "XPComment"
                | "XPAuthor"
                | "XPKeywords"
                | "XPSubject"
        )
}

fn windows_xp_tag_name(tag_id: u16) -> Option<&'static str> {
    match tag_id {
        0x9C9B => Some("Title"),
        0x9C9C => Some("Comment"),
        0x9C9D => Some("Creator / Artist"),
        0x9C9E => Some("Keywords"),
        0x9C9F => Some("Subject"),
        _ => None,
    }
}

fn is_canon_cr2_tag(tag_id: u16) -> bool {
    matches!(tag_id, 0xC5D8 | 0xC5D9 | 0xC5E0 | 0xC640 | 0xC6C5 | 0xC6DC)
}

fn canon_cr2_tag_value(
    tag_id: u16,
    value: &ExifValue,
    field: &exif::Field,
    exif: &exif::Exif,
) -> String {
    // Canon's C640 field is documented as the vertical RAW slice layout.
    // Other private fields are intentionally preserved as raw scalar/list
    // values because their interpretation can vary by camera and IFD.
    if tag_id == 0xC640 {
        let values: Vec<u32> = (0..3).filter_map(|index| value.get_uint(index)).collect();
        if let [slice_count, first_width, final_width] = values.as_slice()
            && *slice_count > 0
        {
            return format!("{slice_count} slices; first {first_width} px, last {final_width} px");
        }
    }
    safe_exif_value(field, exif)
}

fn push_metadata_entry(entries: &mut Vec<MetadataEntry>, entry: MetadataEntry) {
    // Avoid duplicate display labels from Exif IFD aliases while retaining fields
    // whose IFD or source differs in a meaningful way.
    if entries.iter().any(|existing| {
        existing.category == entry.category
            && existing.name == entry.name
            && existing.value == entry.value
    }) {
        return;
    }
    entries.push(entry);
}

fn safe_exif_value(field: &exif::Field, exif: &exif::Exif) -> String {
    if let ExifValue::Unknown(kind, _, _) = &field.value {
        return format!(
            "Unsupported TIFF type {kind} ({} bytes)",
            exif_value_byte_length(&field.value)
        );
    }

    if let Some(value) = decode_binary_exif_tag(field) {
        return value;
    }

    match &field.value {
        // A single BYTE is commonly a scalar flag (for example GPS altitude
        // reference); multi-byte BYTE arrays are treated as binary unless a
        // dedicated standard-tag decoder above recognizes their layout.
        ExifValue::Byte(values) if values.len() == 1 => values[0].to_string(),
        ExifValue::Byte(_) | ExifValue::Undefined(_, _) => {
            format!(
                "Binary data ({} bytes)",
                exif_value_byte_length(&field.value)
            )
        }
        _ => {
            let value = field.display_value().with_unit(exif).to_string();
            truncate_metadata_value(&value, 256)
        }
    }
}

/// Decode the small set of standard EXIF fields whose TIFF type is binary but
/// whose contents have a defined human-readable representation.
fn decode_binary_exif_tag(field: &exif::Field) -> Option<String> {
    let bytes = exif_value_bytes(&field.value)?;
    match (field.tag.context(), field.tag.number()) {
        // Interop, EXIF and Flashpix versions are four ASCII digits (for example "0232").
        (exif::Context::Interop, 0x0002)
        | (exif::Context::Exif, 0x9000)
        | (exif::Context::Exif, 0xA000) => {
            let bytes = bytes.strip_suffix(&[0]).unwrap_or(bytes);
            let value = std::str::from_utf8(bytes).ok()?.trim();
            if value.len() != 4 || !value.bytes().all(|byte| byte.is_ascii_digit()) {
                return None;
            }
            let major = value[..2].parse::<u16>().ok()?;
            let minor = value[2..].parse::<u16>().ok()?;
            Some(if minor % 10 == 0 {
                format!("{major}.{}", minor / 10)
            } else {
                format!("{major}.{minor:02}")
            })
        }
        // ComponentsConfiguration: Y, Cb, Cr, R, G, B component identifiers.
        (exif::Context::Exif, 0x9101) => {
            let names: Vec<&str> = bytes
                .iter()
                .filter_map(|component| match component {
                    0 => None,
                    1 => Some("Y"),
                    2 => Some("Cb"),
                    3 => Some("Cr"),
                    4 => Some("R"),
                    5 => Some("G"),
                    6 => Some("B"),
                    _ => None,
                })
                .collect();
            (!names.is_empty()).then(|| names.join(", "))
        }
        // FileSource: 3 identifies a digital still camera.
        (exif::Context::Exif, 0xA300) => bytes.first().map(|value| match value {
            3 => "Digital still camera".to_owned(),
            other => format!("Unknown file source ({other})"),
        }),
        // SceneType: 1 identifies a directly photographed image.
        (exif::Context::Exif, 0xA301) => bytes.first().map(|value| match value {
            1 => "Directly photographed image".to_owned(),
            other => format!("Unknown scene type ({other})"),
        }),
        (exif::Context::Gps, 0x0000) if bytes.len() == 4 => Some(format!(
            "{}.{}.{}.{}",
            bytes[0], bytes[1], bytes[2], bytes[3]
        )),
        _ => None,
    }
}

fn truncate_metadata_value(value: &str, max_chars: usize) -> String {
    if value.chars().count() <= max_chars {
        return value.trim().to_owned();
    }
    let mut truncated: String = value.chars().take(max_chars.saturating_sub(1)).collect();
    truncated.push('…');
    truncated
}

pub(crate) fn exif_value_bytes(value: &ExifValue) -> Option<&[u8]> {
    match value {
        ExifValue::Byte(bytes) | ExifValue::Undefined(bytes, _) => Some(bytes),
        ExifValue::Ascii(values) => values.first().map(Vec::as_slice),
        _ => None,
    }
}

fn exif_value_type(value: &ExifValue) -> String {
    match value {
        ExifValue::Byte(_) => "BYTE",
        ExifValue::Ascii(_) => "ASCII",
        ExifValue::Short(_) => "SHORT",
        ExifValue::Long(_) => "LONG",
        ExifValue::Rational(_) => "RATIONAL",
        ExifValue::SByte(_) => "SBYTE",
        ExifValue::Undefined(_, _) => "UNDEFINED",
        ExifValue::SShort(_) => "SSHORT",
        ExifValue::SLong(_) => "SLONG",
        ExifValue::SRational(_) => "SRATIONAL",
        ExifValue::Float(_) => "FLOAT",
        ExifValue::Double(_) => "DOUBLE",
        ExifValue::Unknown(kind, _, _) => return format!("TYPE {kind}"),
    }
    .to_owned()
}

fn exif_value_byte_length(value: &ExifValue) -> usize {
    match value {
        ExifValue::Byte(values) | ExifValue::Undefined(values, _) => values.len(),
        ExifValue::Ascii(values) => values
            .iter()
            .fold(0usize, |total, value| total.saturating_add(value.len())),
        ExifValue::Short(values) => values.len() * 2,
        ExifValue::SShort(values) => values.len() * 2,
        ExifValue::Long(values) => values.len() * 4,
        ExifValue::SLong(values) => values.len() * 4,
        ExifValue::Float(values) => values.len() * 4,
        ExifValue::Rational(values) => values.len() * 8,
        ExifValue::SRational(values) => values.len() * 8,
        ExifValue::SByte(values) => values.len(),
        ExifValue::Double(values) => values.len() * 8,
        ExifValue::Unknown(kind, count, _) => {
            let type_size = match *kind {
                1 | 2 | 6 | 7 => 1,
                3 | 8 => 2,
                4 | 9 | 11 | 13 => 4,
                5 | 10 | 12 | 16 | 17 | 18 => 8,
                _ => 1,
            };
            (*count as usize).saturating_mul(type_size)
        }
    }
}

pub(crate) fn decode_user_comment(bytes: &[u8], little_endian: bool) -> Option<String> {
    let (encoding, content) = if bytes.len() >= 8 {
        (&bytes[..8], &bytes[8..])
    } else {
        (&[][..], bytes)
    };
    let decoded = if encoding == b"ASCII\0\0\0" {
        String::from_utf8_lossy(content).into_owned()
    } else if encoding == b"JIS\0\0\0\0\0" {
        let (iso_2022, iso_errors) = ISO_2022_JP.decode_without_bom_handling(content);
        if !iso_errors {
            iso_2022.into_owned()
        } else {
            SHIFT_JIS
                .decode_without_bom_handling(content)
                .0
                .into_owned()
        }
    } else if encoding == b"UNICODE\0" {
        decode_utf16(content, little_endian)?
    } else if encoding.iter().all(|byte| *byte == 0) {
        decode_utf16(content, little_endian).or_else(|| String::from_utf8(content.to_vec()).ok())?
    } else {
        return None;
    };
    let decoded = decoded.trim_matches(['\0', '\u{feff}', ' ', '\r', '\n', '\t']);
    (!decoded.is_empty()).then(|| decoded.to_owned())
}

fn decode_utf16(bytes: &[u8], little_endian: bool) -> Option<String> {
    let (bytes, little_endian) = if bytes.starts_with(&[0xFE, 0xFF]) {
        (&bytes[2..], false)
    } else if bytes.starts_with(&[0xFF, 0xFE]) {
        (&bytes[2..], true)
    } else {
        (bytes, little_endian)
    };
    if bytes.len() % 2 != 0 {
        return None;
    }
    let units: Vec<u16> = bytes
        .chunks_exact(2)
        .map(|pair| {
            if little_endian {
                u16::from_le_bytes([pair[0], pair[1]])
            } else {
                u16::from_be_bytes([pair[0], pair[1]])
            }
        })
        .collect();
    String::from_utf16(&units).ok()
}

pub(crate) fn decode_windows_xp_text(bytes: &[u8]) -> Option<String> {
    let decoded = decode_utf16(bytes, true)?;
    let decoded = decoded.trim_matches(['\0', ' ', '\r', '\n', '\t']);
    (!decoded.is_empty()).then(|| decoded.to_owned())
}

fn standalone_xmp_entries(bytes: &[u8]) -> Vec<MetadataEntry> {
    let Some((packet, packet_len)) = xmp_packet_from_image_bytes(bytes) else {
        return Vec::new();
    };
    extract_xmp_properties(&packet)
        .into_iter()
        .map(|(name, value)| MetadataEntry {
            category: MetadataCategory::User,
            name,
            value,
            tag_id: Some(700),
            namespace: Some("XMP".to_owned()),
            ifd: None,
            value_type: Some("XMP/XML".to_owned()),
            byte_length: Some(packet_len),
            source: Some("XMP".to_owned()),
        })
        .collect()
}

fn xmp_packet_from_image_bytes(bytes: &[u8]) -> Option<(String, usize)> {
    const MAX_SCAN: usize = 512 * 1024;
    let scanned = &bytes[..bytes.len().min(MAX_SCAN)];
    let text = String::from_utf8_lossy(scanned);
    let start = ["<x:xmpmeta", "<xmpmeta", "<rdf:RDF"]
        .iter()
        .filter_map(|marker| text.find(marker))
        .min()?;
    let tail = &text[start..];
    let closing = ["</x:xmpmeta>", "</xmpmeta>", "</rdf:RDF>"]
        .iter()
        .filter_map(|marker| tail.find(marker).map(|end| end + marker.len()))
        .min()?;
    let packet = tail[..closing].to_owned();
    let packet_len = packet.len();
    Some((packet, packet_len))
}

/// Extract common descriptive properties from an XMP packet. This function is
/// shared by the File Info panel and the Masonry tag index so both surfaces use
/// the same XML-aware interpretation.
pub(crate) fn extract_xmp_properties(text: &str) -> Vec<(String, String)> {
    const DC: &str = "http://purl.org/dc/elements/1.1/";
    const XMP: &str = "http://ns.adobe.com/xap/1.0/";
    const PHOTOSHOP: &str = "http://ns.adobe.com/photoshop/1.0/";

    // JPEG files may contain arbitrary binary bytes before their APP1 XMP
    // packet. Start at the XMP/RDF root rather than the first incidental '<'.
    let Some(start) = ["<x:xmpmeta", "<xmpmeta", "<rdf:RDF"]
        .iter()
        .filter_map(|marker| text.find(marker))
        .min()
    else {
        return Vec::new();
    };
    let xml = text[start..].trim_matches('\0');
    let Ok(document) = roxmltree::Document::parse(xml) else {
        return Vec::new();
    };

    let properties = [
        (DC, "title", "Title"),
        (DC, "description", "Description"),
        (DC, "creator", "Creator / Artist"),
        (DC, "rights", "Copyright"),
        (DC, "subject", "Keywords"),
        (XMP, "Rating", "Rating"),
        (XMP, "Label", "Label"),
        (XMP, "CreateDate", "Create date"),
        (XMP, "ModifyDate", "Modify date"),
        (XMP, "MetadataDate", "Metadata date"),
        (XMP, "CreatorTool", "Software"),
        (PHOTOSHOP, "Headline", "Headline"),
        (PHOTOSHOP, "Credit", "Credit"),
        (PHOTOSHOP, "Source", "Source"),
        (PHOTOSHOP, "City", "City"),
        (PHOTOSHOP, "State", "State"),
        (PHOTOSHOP, "Country", "Country"),
        (PHOTOSHOP, "Instructions", "Instructions"),
    ];

    let mut output = Vec::new();
    for (namespace, property, label) in properties {
        let values = xmp_property_values(&document, namespace, property);
        let value = values.join("; ");
        if !value.trim().is_empty() {
            output.push((label.to_owned(), truncate_metadata_value(&value, 512)));
        }
    }
    output
}

fn xmp_property_values(
    document: &roxmltree::Document<'_>,
    namespace: &str,
    property: &str,
) -> Vec<String> {
    let mut values = Vec::new();
    for node in document.descendants().filter(|node| node.is_element()) {
        for attribute in node.attributes() {
            if attribute.namespace() == Some(namespace) && attribute.name() == property {
                push_unique_text(&mut values, attribute.value());
            }
        }
        if node.tag_name().namespace() == Some(namespace) && node.tag_name().name() == property {
            let list_items: Vec<String> = node
                .descendants()
                .filter(|child| {
                    child.is_element()
                        && child.tag_name().namespace()
                            == Some("http://www.w3.org/1999/02/22-rdf-syntax-ns#")
                        && child.tag_name().name() == "li"
                })
                .filter_map(|child| child.text())
                .map(str::trim)
                .filter(|value| !value.is_empty())
                .map(str::to_owned)
                .collect();
            if list_items.is_empty() {
                if let Some(text) = node.text() {
                    push_unique_text(&mut values, text);
                }
            } else {
                for value in list_items {
                    push_unique_text(&mut values, &value);
                }
            }
        }
    }
    values
}

fn push_unique_text(values: &mut Vec<String>, value: &str) {
    let value = value.trim_matches(['\0', ' ', '\r', '\n', '\t']);
    if !value.is_empty() && !values.iter().any(|existing| existing == value) {
        values.push(value.to_owned());
    }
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

#[cfg(test)]
mod metadata_tests {
    use super::*;

    #[test]
    fn user_comment_ascii_header_is_removed_and_decoded() {
        let mut bytes = b"ASCII\0\0\0".to_vec();
        bytes.extend_from_slice(b"Camera test\0");
        assert_eq!(
            decode_user_comment(&bytes, true).as_deref(),
            Some("Camera test")
        );
    }

    #[test]
    fn user_comment_unicode_uses_tiff_byte_order() {
        let text = "Hello Ω";
        let mut little = b"UNICODE\0".to_vec();
        for unit in text.encode_utf16() {
            little.extend_from_slice(&unit.to_le_bytes());
        }
        assert_eq!(decode_user_comment(&little, true).as_deref(), Some(text));

        let mut big = b"UNICODE\0".to_vec();
        for unit in text.encode_utf16() {
            big.extend_from_slice(&unit.to_be_bytes());
        }
        assert_eq!(decode_user_comment(&big, false).as_deref(), Some(text));
    }

    #[test]
    fn malformed_odd_length_utf16_is_not_partially_decoded() {
        let mut bytes = b"UNICODE\0".to_vec();
        bytes.extend_from_slice(&[b'A', 0, b'B']);
        assert_eq!(decode_user_comment(&bytes, true), None);
        assert_eq!(decode_windows_xp_text(&[b'A', 0, b'B']), None);
    }

    #[test]
    fn user_comment_jis_uses_a_japanese_decoder() {
        let (encoded, _, errors) = SHIFT_JIS.encode("東京");
        assert!(!errors);
        let mut bytes = b"JIS\0\0\0\0\0".to_vec();
        bytes.extend_from_slice(&encoded);
        assert_eq!(decode_user_comment(&bytes, true).as_deref(), Some("東京"));
    }

    #[test]
    fn xmp_extracts_attributes_and_rdf_lists() {
        let xmp = r#"<?xpacket begin=""?>
            <x:xmpmeta xmlns:x="adobe:ns:meta/"
                xmlns:xmp="http://ns.adobe.com/xap/1.0/"
                xmlns:dc="http://purl.org/dc/elements/1.1/"
                xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#"
                xmp:Rating="4">
              <rdf:RDF><rdf:Description>
                <dc:title><rdf:Alt><rdf:li xml:lang="x-default">A title</rdf:li></rdf:Alt></dc:title>
                <dc:subject><rdf:Bag><rdf:li>Beach</rdf:li><rdf:li>Travel</rdf:li></rdf:Bag></dc:subject>
              </rdf:Description></rdf:RDF>
            </x:xmpmeta>
            <?xpacket end="w"?>"#;
        let properties = extract_xmp_properties(xmp);
        assert!(properties.contains(&("Rating".to_owned(), "4".to_owned())));
        assert!(properties.contains(&("Title".to_owned(), "A title".to_owned())));
        assert!(properties.contains(&("Keywords".to_owned(), "Beach; Travel".to_owned())));
    }

    #[test]
    fn binary_values_are_summarized_not_hex_dumped() {
        let field = exif::Field {
            tag: exif::Tag::MakerNote,
            ifd_num: exif::In::PRIMARY,
            value: ExifValue::Undefined(vec![0xAB; 512], 0),
        };
        assert_eq!(
            safe_exif_value(&field, &empty_exif_for_test()),
            "Binary data (512 bytes)"
        );
    }

    #[test]
    fn canon_cr2_private_tags_are_not_mislabeled_as_cfa() {
        for tag_id in [0xC5D8, 0xC5D9, 0xC5E0, 0xC6C5, 0xC6DC] {
            assert!(is_canon_cr2_tag(tag_id));
        }
        assert!(is_canon_cr2_tag(0xC640));
    }

    #[test]
    fn canon_private_numeric_tag_is_not_given_a_speculative_meaning() {
        let field = exif::Field {
            tag: exif::Tag(exif::Context::Tiff, 0xC5E0),
            ifd_num: exif::In(3),
            value: ExifValue::Long(vec![3]),
        };
        let value = canon_cr2_tag_value(0xC5E0, &field.value, &field, &empty_exif_for_test());
        assert_eq!(value, "3");
    }

    #[test]
    fn canon_raw_slice_layout_is_explained() {
        let field = exif::Field {
            tag: exif::Tag(exif::Context::Tiff, 0xC640),
            ifd_num: exif::In(3),
            value: ExifValue::Short(vec![2, 1728, 1888]),
        };
        let value = canon_cr2_tag_value(0xC640, &field.value, &field, &empty_exif_for_test());
        assert_eq!(value, "2 slices; first 1728 px, last 1888 px");
    }

    #[test]
    fn standard_binary_exif_fields_are_decoded() {
        let field = exif::Field {
            tag: exif::Tag::ComponentsConfiguration,
            ifd_num: exif::In::PRIMARY,
            value: ExifValue::Undefined(vec![1, 2, 3, 0], 0),
        };
        assert_eq!(decode_binary_exif_tag(&field).as_deref(), Some("Y, Cb, Cr"));
    }

    #[test]
    fn exif_version_binary_value_is_formatted_for_display() {
        let field = exif::Field {
            tag: exif::Tag::ExifVersion,
            ifd_num: exif::In::PRIMARY,
            value: ExifValue::Undefined(b"0232".to_vec(), 0),
        };
        assert_eq!(decode_binary_exif_tag(&field).as_deref(), Some("2.32"));
    }

    fn empty_exif_for_test() -> exif::Exif {
        // TIFF header (8 bytes), zero-entry IFD count (2 bytes), and the
        // complete four-byte next-IFD offset.
        let mut cursor = Cursor::new(b"II*\0\x08\0\0\0\0\0\0\0\0\0".as_slice());
        ExifReader::new().read_from_container(&mut cursor).unwrap()
    }
}
