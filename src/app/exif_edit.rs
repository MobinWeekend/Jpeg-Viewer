//! Lossless EXIF tag editing for JPEG, PNG and TIFF.
//!
//! Pixels are never re-encoded. Inside the TIFF-structured EXIF block, values
//! are overwritten in place or appended, so no existing offset (including the
//! ones camera MakerNotes rely on) has to move. Replaced values are zeroed, so
//! removed text or coordinates do not linger in the file.

const EXIF_IFD: u16 = 0x8769;
const GPS_IFD: u16 = 0x8825;
const ASCII: u16 = 2;
const SHORT: u16 = 3;
const LONG: u16 = 4;
const RATIONAL: u16 = 5;
const UNDEFINED: u16 = 7;
const BYTE: u16 = 1;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Kind {
    Text,
    Comment,
    DateTime,
    /// A positive number or fraction such as `2.8` or `1/250`.
    Number,
    Integer,
    /// Decimal `latitude, longitude`.
    Location,
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Field {
    pub label: &'static str,
    /// The name the metadata reader lists this tag under.
    pub reader_name: &'static str,
    pub kind: Kind,
    tag: u16,
    in_exif_ifd: bool,
}

const fn field(
    label: &'static str,
    reader_name: &'static str,
    kind: Kind,
    tag: u16,
    in_exif_ifd: bool,
) -> Field {
    Field {
        label,
        reader_name,
        kind,
        tag,
        in_exif_ifd,
    }
}

pub(crate) const FIELDS: &[Field] = &[
    field("Description", "ImageDescription", Kind::Text, 0x010E, false),
    field("Artist", "Artist", Kind::Text, 0x013B, false),
    field("Copyright", "Copyright", Kind::Text, 0x8298, false),
    field("User comment", "User comment", Kind::Comment, 0x9286, true),
    field("Date taken", "Date Taken", Kind::DateTime, 0x9003, true),
    field(
        "Date digitized",
        "DateTimeDigitized",
        Kind::DateTime,
        0x9004,
        true,
    ),
    field("Date changed", "DateTime", Kind::DateTime, 0x0132, false),
    field("Location", "GPS", Kind::Location, GPS_IFD, false),
    field("Camera make", "Make", Kind::Text, 0x010F, false),
    field("Camera model", "Model", Kind::Text, 0x0110, false),
    field("Lens make", "LensMake", Kind::Text, 0xA433, true),
    field("Lens model", "LensModel", Kind::Text, 0xA434, true),
    field(
        "Exposure time (s)",
        "Shutter Speed",
        Kind::Number,
        0x829A,
        true,
    ),
    field(
        "Aperture (f-number)",
        "Aperture",
        Kind::Number,
        0x829D,
        true,
    ),
    field("ISO", "ISO", Kind::Integer, 0x8827, true),
    field(
        "Focal length (mm)",
        "Focal Length",
        Kind::Number,
        0x920A,
        true,
    ),
    field("Camera owner", "CameraOwnerName", Kind::Text, 0xA430, true),
    field(
        "Camera serial number",
        "BodySerialNumber",
        Kind::Text,
        0xA431,
        true,
    ),
    field("Software", "Software", Kind::Text, 0x0131, false),
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Container {
    Jpeg,
    Png,
    Tiff,
}

impl Container {
    pub(crate) fn detect(bytes: &[u8]) -> Option<Self> {
        if bytes.starts_with(&[0xFF, 0xD8]) {
            Some(Self::Jpeg)
        } else if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
            Some(Self::Png)
        } else if bytes.starts_with(b"II*\0") || bytes.starts_with(b"MM\0*") {
            Some(Self::Tiff)
        } else {
            None
        }
    }
}

fn damaged() -> String {
    "The EXIF data in this file is damaged, so it was left unchanged.".to_owned()
}

struct Entry {
    tag: u16,
    kind: u16,
    count: u32,
    value: [u8; 4],
    position: usize,
}

struct Tiff {
    data: Vec<u8>,
    big: bool,
}

impl Tiff {
    fn new(data: Vec<u8>) -> Result<Self, String> {
        let big = match data.get(..4) {
            Some(b"II*\0") => false,
            Some(b"MM\0*") => true,
            _ => return Err(damaged()),
        };
        if data.len() < 8 {
            return Err(damaged());
        }
        Ok(Self { data, big })
    }

    fn empty() -> Self {
        Self {
            // Header, then an IFD0 with no entries and no successor.
            data: b"II*\0\x08\0\0\0\0\0\0\0\0\0".to_vec(),
            big: false,
        }
    }

    fn u16_bytes(&self, value: u16) -> [u8; 2] {
        if self.big {
            value.to_be_bytes()
        } else {
            value.to_le_bytes()
        }
    }

    fn u32_bytes(&self, value: u32) -> [u8; 4] {
        if self.big {
            value.to_be_bytes()
        } else {
            value.to_le_bytes()
        }
    }

    fn u16_from(&self, bytes: [u8; 2]) -> u16 {
        if self.big {
            u16::from_be_bytes(bytes)
        } else {
            u16::from_le_bytes(bytes)
        }
    }

    fn u32_from(&self, bytes: [u8; 4]) -> u32 {
        if self.big {
            u32::from_be_bytes(bytes)
        } else {
            u32::from_le_bytes(bytes)
        }
    }

    fn slice(&self, at: usize, len: usize) -> Result<&[u8], String> {
        at.checked_add(len)
            .and_then(|end| self.data.get(at..end))
            .ok_or_else(damaged)
    }

    fn u16_at(&self, at: usize) -> Result<u16, String> {
        let bytes = self.slice(at, 2)?;
        Ok(self.u16_from([bytes[0], bytes[1]]))
    }

    fn u32_at(&self, at: usize) -> Result<u32, String> {
        let bytes = self.slice(at, 4)?;
        Ok(self.u32_from([bytes[0], bytes[1], bytes[2], bytes[3]]))
    }

    fn entries(&self, ifd: usize) -> Result<Vec<Entry>, String> {
        let count = usize::from(self.u16_at(ifd)?);
        // Require the whole table and the next-IFD link to be present.
        self.slice(ifd, 2 + count * 12 + 4)?;
        (0..count)
            .map(|index| {
                let position = ifd + 2 + index * 12;
                let value = self.slice(position + 8, 4)?;
                Ok(Entry {
                    tag: self.u16_at(position)?,
                    kind: self.u16_at(position + 2)?,
                    count: self.u32_at(position + 4)?,
                    value: [value[0], value[1], value[2], value[3]],
                    position,
                })
            })
            .collect()
    }

    fn find(&self, ifd: usize, tag: u16) -> Result<Option<Entry>, String> {
        Ok(self
            .entries(ifd)?
            .into_iter()
            .find(|entry| entry.tag == tag))
    }

    /// Where an entry's value bytes live: inside the entry or elsewhere.
    fn value_range(&self, entry: &Entry) -> Result<(usize, usize), String> {
        let unit = match entry.kind {
            SHORT | 8 => 2,
            LONG | 9 | 11 => 4,
            RATIONAL | 10 | 12 => 8,
            _ => 1,
        };
        let len = (entry.count as usize)
            .checked_mul(unit)
            .ok_or_else(damaged)?;
        let at = if len <= 4 {
            entry.position + 8
        } else {
            self.u32_from(entry.value) as usize
        };
        self.slice(at, len)?;
        Ok((at, len))
    }

    fn append(&mut self, bytes: &[u8]) -> Result<u32, String> {
        if !self.data.len().is_multiple_of(2) {
            self.data.push(0);
        }
        let at = u32::try_from(self.data.len())
            .map_err(|_| "This file is too large to edit.".to_owned())?;
        self.data.extend_from_slice(bytes);
        Ok(at)
    }

    /// Set one entry of the IFD referenced by the u32 at `pointer`.
    fn set(
        &mut self,
        pointer: usize,
        tag: u16,
        kind: u16,
        count: u32,
        bytes: &[u8],
    ) -> Result<(), String> {
        let ifd = self.u32_at(pointer)? as usize;
        let existing = self.find(ifd, tag)?;
        let mut value = [0; 4];
        let mut reuse = None;
        if let Some(entry) = &existing {
            let (at, len) = self.value_range(entry)?;
            if len > 4 {
                self.data[at..at + len].fill(0);
                if bytes.len() > 4 && bytes.len() <= len {
                    reuse = Some(at);
                }
            }
        }
        if bytes.len() <= 4 {
            value[..bytes.len()].copy_from_slice(bytes);
        } else {
            let at = match reuse {
                Some(at) => {
                    self.data[at..at + bytes.len()].copy_from_slice(bytes);
                    at as u32
                }
                None => self.append(bytes)?,
            };
            value = self.u32_bytes(at);
        }
        let mut record = [0_u8; 12];
        record[..2].copy_from_slice(&self.u16_bytes(tag));
        record[2..4].copy_from_slice(&self.u16_bytes(kind));
        record[4..8].copy_from_slice(&self.u32_bytes(count));
        record[8..].copy_from_slice(&value);

        if let Some(entry) = existing {
            self.data[entry.position..entry.position + 12].copy_from_slice(&record);
            return Ok(());
        }

        // A new tag needs a longer table: write a sorted copy and repoint to it.
        let entries = self.entries(ifd)?;
        let next = self.u32_at(ifd + 2 + entries.len() * 12)?;
        let mut records: Vec<(u16, Vec<u8>)> = entries
            .iter()
            .map(|entry| {
                (
                    entry.tag,
                    self.data[entry.position..entry.position + 12].to_vec(),
                )
            })
            .collect();
        records.push((tag, record.to_vec()));
        records.sort_by_key(|(tag, _)| *tag);
        let count = u16::try_from(records.len()).map_err(|_| damaged())?;
        let mut table = self.u16_bytes(count).to_vec();
        for (_, record) in records {
            table.extend_from_slice(&record);
        }
        table.extend_from_slice(&self.u32_bytes(next));
        let moved = self.append(&table)?;
        let moved = self.u32_bytes(moved);
        self.data[pointer..pointer + 4].copy_from_slice(&moved);
        Ok(())
    }

    fn remove(&mut self, ifd: usize, tag: u16) -> Result<(), String> {
        let Some(entry) = self.find(ifd, tag)? else {
            return Ok(());
        };
        let (at, len) = self.value_range(&entry)?;
        self.data[at..at + len].fill(0);
        let count = usize::from(self.u16_at(ifd)?);
        let end = ifd + 2 + count * 12 + 4;
        self.data
            .copy_within(entry.position + 12..end, entry.position);
        self.data[end - 12..end].fill(0);
        let count = self.u16_bytes(count as u16 - 1);
        self.data[ifd..ifd + 2].copy_from_slice(&count);
        Ok(())
    }

    /// Position of the pointer to the Exif or GPS sub-IFD, creating it if asked.
    fn sub_ifd(&mut self, tag: u16, create: bool) -> Result<Option<usize>, String> {
        let ifd0 = self.u32_at(4)? as usize;
        if let Some(entry) = self.find(ifd0, tag)? {
            return Ok(Some(entry.position + 8));
        }
        if !create {
            return Ok(None);
        }
        let empty = self.append(&[0; 6])?;
        let empty = self.u32_bytes(empty);
        self.set(4, tag, LONG, 1, &empty)?;
        let ifd0 = self.u32_at(4)? as usize;
        Ok(self.find(ifd0, tag)?.map(|entry| entry.position + 8))
    }

    fn write(&mut self, field: &Field, text: &str) -> Result<(), String> {
        let text = text.trim();
        if field.kind == Kind::Location {
            return self.write_location(text);
        }
        let ifd_pointer = if field.in_exif_ifd {
            self.sub_ifd(EXIF_IFD, !text.is_empty())?
        } else {
            Some(4)
        };
        let Some(pointer) = ifd_pointer else {
            return Ok(());
        };
        if text.is_empty() {
            let ifd = self.u32_at(pointer)? as usize;
            return self.remove(ifd, field.tag);
        }
        let invalid = |hint: &str| format!("{}: {hint}", field.label);
        let (kind, count, bytes) = match field.kind {
            Kind::Text => {
                let mut bytes = text.replace('\0', "").into_bytes();
                bytes.push(0);
                (ASCII, bytes.len(), bytes)
            }
            Kind::Comment => {
                let bytes = if text.is_ascii() {
                    [b"ASCII\0\0\0".as_slice(), text.as_bytes()].concat()
                } else {
                    let mut bytes = b"UNICODE\0".to_vec();
                    for unit in text.encode_utf16() {
                        bytes.extend_from_slice(&self.u16_bytes(unit));
                    }
                    bytes
                };
                (UNDEFINED, bytes.len(), bytes)
            }
            Kind::DateTime => {
                let date = chrono::NaiveDateTime::parse_from_str(text, "%Y-%m-%d %H:%M:%S")
                    .map_err(|_| invalid("use YYYY-MM-DD HH:MM:SS"))?;
                let mut bytes = date.format("%Y:%m:%d %H:%M:%S").to_string().into_bytes();
                bytes.push(0);
                (ASCII, bytes.len(), bytes)
            }
            Kind::Number => {
                let (numerator, denominator) = parse_rational(text)
                    .ok_or_else(|| invalid("enter a positive number such as 2.8 or 1/250"))?;
                let bytes = [self.u32_bytes(numerator), self.u32_bytes(denominator)].concat();
                (RATIONAL, 1, bytes)
            }
            Kind::Integer => {
                let value: u16 = text
                    .parse()
                    .map_err(|_| invalid("enter a whole number up to 65535"))?;
                (SHORT, 1, self.u16_bytes(value).to_vec())
            }
            Kind::Location => return Ok(()),
        };
        let count = u32::try_from(count).map_err(|_| invalid("the text is too long"))?;
        self.set(pointer, field.tag, kind, count, &bytes)
    }

    fn write_location(&mut self, text: &str) -> Result<(), String> {
        if text.is_empty() {
            // Wipe every GPS value, then drop the link to the GPS table.
            if let Some(pointer) = self.sub_ifd(GPS_IFD, false)? {
                let ifd = self.u32_at(pointer)? as usize;
                let tags: Vec<u16> = self.entries(ifd)?.iter().map(|entry| entry.tag).collect();
                for tag in tags {
                    self.remove(ifd, tag)?;
                }
                let ifd0 = self.u32_at(4)? as usize;
                self.remove(ifd0, GPS_IFD)?;
            }
            return Ok(());
        }
        let (latitude, longitude) = parse_location(text).ok_or_else(|| {
            "Location: use decimal latitude, longitude such as 48.8584, 2.2945".to_owned()
        })?;
        let pointer = self.sub_ifd(GPS_IFD, true)?.ok_or_else(damaged)?;
        self.set(pointer, 0x0000, BYTE, 4, &[2, 3, 0, 0])?;
        for (value, reference_tag, positive, negative) in
            [(latitude, 1, b'N', b'S'), (longitude, 3, b'E', b'W')]
        {
            let reference = if value < 0.0 { negative } else { positive };
            self.set(pointer, reference_tag, ASCII, 2, &[reference, 0])?;
            // Degrees, minutes, and seconds to four decimal places.
            let total = (value.abs() * 36_000_000.0).round() as u64;
            let parts = [
                (total / 36_000_000, 1),
                (total / 600_000 % 60, 1),
                (total % 600_000, 10_000),
            ];
            let mut bytes = Vec::with_capacity(24);
            for (numerator, denominator) in parts {
                bytes.extend_from_slice(&self.u32_bytes(numerator as u32));
                bytes.extend_from_slice(&self.u32_bytes(denominator));
            }
            self.set(pointer, reference_tag + 1, RATIONAL, 3, &bytes)?;
        }
        Ok(())
    }

    fn read(&mut self, field: &Field) -> Result<Option<String>, String> {
        if field.kind == Kind::Location {
            return self.read_location();
        }
        let pointer = if field.in_exif_ifd {
            self.sub_ifd(EXIF_IFD, false)?
        } else {
            Some(4)
        };
        let Some(pointer) = pointer else {
            return Ok(None);
        };
        let ifd = self.u32_at(pointer)? as usize;
        let Some(entry) = self.find(ifd, field.tag)? else {
            return Ok(None);
        };
        let (at, len) = self.value_range(&entry)?;
        let bytes = self.data[at..at + len].to_vec();
        let text = |bytes: &[u8]| {
            String::from_utf8_lossy(bytes)
                .trim_end_matches('\0')
                .trim_end()
                .to_owned()
        };
        Ok(match field.kind {
            Kind::Text => Some(text(&bytes)),
            Kind::DateTime => Some(text(&bytes).replacen(':', "-", 2)),
            Kind::Comment => match bytes.get(..8) {
                Some(b"UNICODE\0") => {
                    let units: Vec<u16> = bytes[8..]
                        .as_chunks::<2>()
                        .0
                        .iter()
                        .map(|pair| self.u16_from([pair[0], pair[1]]))
                        .collect();
                    Some(
                        String::from_utf16_lossy(&units)
                            .trim_end_matches('\0')
                            .to_owned(),
                    )
                }
                Some(_) => Some(text(&bytes[8..])),
                None => None,
            },
            Kind::Integer if len >= 2 => Some(self.u16_from([bytes[0], bytes[1]]).to_string()),
            Kind::Number if len >= 8 => {
                let numerator = self.u32_at(at)?;
                let denominator = self.u32_at(at + 4)?;
                format_rational(numerator, denominator)
            }
            _ => None,
        })
    }

    fn read_location(&mut self) -> Result<Option<String>, String> {
        let Some(pointer) = self.sub_ifd(GPS_IFD, false)? else {
            return Ok(None);
        };
        let ifd = self.u32_at(pointer)? as usize;
        let mut axes = [0.0_f64; 2];
        for (axis, reference_tag) in axes.iter_mut().zip([1_u16, 3]) {
            let (Some(reference), Some(value)) = (
                self.find(ifd, reference_tag)?,
                self.find(ifd, reference_tag + 1)?,
            ) else {
                return Ok(None);
            };
            let (at, len) = self.value_range(&value)?;
            if len < 24 {
                return Ok(None);
            }
            for (part, scale) in [1.0, 60.0, 3600.0].into_iter().enumerate() {
                let numerator = f64::from(self.u32_at(at + part * 8)?);
                let denominator = f64::from(self.u32_at(at + part * 8 + 4)?);
                if denominator != 0.0 {
                    *axis += numerator / denominator / scale;
                }
            }
            if matches!(reference.value[0], b'S' | b'W') {
                *axis = -*axis;
            }
        }
        Ok(Some(format!("{:.6}, {:.6}", axes[0], axes[1])))
    }
}

fn parse_rational(text: &str) -> Option<(u32, u32)> {
    if let Some((numerator, denominator)) = text.split_once('/') {
        let numerator = numerator.trim().parse().ok()?;
        let denominator: u32 = denominator.trim().parse().ok()?;
        return (numerator > 0 && denominator > 0).then_some((numerator, denominator));
    }
    let value: f64 = text.parse().ok()?;
    let scaled = (value * 10_000.0).round();
    (scaled >= 1.0 && scaled <= f64::from(u32::MAX)).then_some((scaled as u32, 10_000))
}

fn format_rational(numerator: u32, denominator: u32) -> Option<String> {
    if denominator == 0 {
        return None;
    }
    if numerator < denominator && numerator != 0 && denominator.is_multiple_of(numerator) {
        return Some(format!("1/{}", denominator / numerator));
    }
    let value = f64::from(numerator) / f64::from(denominator);
    let text = format!("{value:.4}");
    Some(text.trim_end_matches('0').trim_end_matches('.').to_owned())
}

fn parse_location(text: &str) -> Option<(f64, f64)> {
    let (latitude, longitude) = text.split_once(',')?;
    let latitude: f64 = latitude.trim().parse().ok()?;
    let longitude: f64 = longitude.trim().parse().ok()?;
    (latitude.abs() <= 90.0 && longitude.abs() <= 180.0).then_some((latitude, longitude))
}

// ---------- Containers ----------

/// `(start, end)` of the JPEG APP1 EXIF segment, or where to insert one.
fn jpeg_segment(bytes: &[u8]) -> (Option<(usize, usize)>, usize) {
    let mut position = 2;
    let mut insert = 2;
    while position + 4 <= bytes.len() && bytes[position] == 0xFF {
        let marker = bytes[position + 1];
        let length = usize::from(u16::from_be_bytes([
            bytes[position + 2],
            bytes[position + 3],
        ]));
        let end = position + 2 + length;
        if marker == 0xDA || length < 2 || end > bytes.len() {
            break;
        }
        if marker == 0xE1 && bytes[position + 4..end].starts_with(b"Exif\0\0") {
            return (Some((position, end)), insert);
        }
        // EXIF belongs after the JFIF header, if there is one.
        if marker == 0xE0 {
            insert = end;
        }
        position = end;
    }
    (None, insert)
}

/// Chunks as `(type, start, end)`.
fn png_chunks(bytes: &[u8]) -> Vec<([u8; 4], usize, usize)> {
    let mut chunks = Vec::new();
    let mut position = 8;
    while position + 12 <= bytes.len() {
        let Ok(length) = <[u8; 4]>::try_from(&bytes[position..position + 4]) else {
            break;
        };
        let end = position + 12 + u32::from_be_bytes(length) as usize;
        if end > bytes.len() {
            break;
        }
        let mut kind = [0; 4];
        kind.copy_from_slice(&bytes[position + 4..position + 8]);
        chunks.push((kind, position, end));
        position = end;
    }
    chunks
}

fn crc32(bytes: &[u8]) -> u32 {
    !bytes.iter().fold(!0_u32, |mut crc, byte| {
        crc ^= u32::from(*byte);
        for _ in 0..8 {
            crc = (crc >> 1) ^ (0xEDB8_8320 & 0_u32.wrapping_sub(crc & 1));
        }
        crc
    })
}

fn extract(bytes: &[u8], container: Container) -> Result<Tiff, String> {
    let block = match container {
        Container::Tiff => Some(bytes),
        Container::Jpeg => jpeg_segment(bytes)
            .0
            .map(|(start, end)| &bytes[start + 10..end]),
        Container::Png => png_chunks(bytes)
            .into_iter()
            .find(|(kind, _, _)| kind == b"eXIf")
            .map(|(_, start, end)| &bytes[start + 8..end - 4]),
    };
    match block {
        Some(block) => Tiff::new(block.to_vec()),
        None => Ok(Tiff::empty()),
    }
}

fn embed(bytes: &[u8], container: Container, tiff: Vec<u8>) -> Result<Vec<u8>, String> {
    Ok(match container {
        Container::Tiff => tiff,
        Container::Jpeg => {
            let length = u16::try_from(tiff.len() + 8)
                .map_err(|_| "The EXIF block would exceed the 64 KB a JPEG can hold.".to_owned())?;
            let (existing, insert) = jpeg_segment(bytes);
            let (start, end) = existing.unwrap_or((insert, insert));
            let mut output = bytes[..start].to_vec();
            output.extend_from_slice(&[0xFF, 0xE1]);
            output.extend_from_slice(&length.to_be_bytes());
            output.extend_from_slice(b"Exif\0\0");
            output.extend_from_slice(&tiff);
            output.extend_from_slice(&bytes[end..]);
            output
        }
        Container::Png => {
            let chunks = png_chunks(bytes);
            let (start, end) = chunks
                .iter()
                .find(|(kind, _, _)| kind == b"eXIf")
                .map(|(_, start, end)| (*start, *end))
                .or_else(|| {
                    chunks
                        .iter()
                        .find(|(kind, _, _)| kind == b"IDAT")
                        .map(|(_, start, _)| (*start, *start))
                })
                .ok_or_else(|| "This PNG file is incomplete.".to_owned())?;
            let mut chunk = b"eXIf".to_vec();
            chunk.extend_from_slice(&tiff);
            let mut output = bytes[..start].to_vec();
            output.extend_from_slice(&(tiff.len() as u32).to_be_bytes());
            output.extend_from_slice(&chunk);
            output.extend_from_slice(&crc32(&chunk).to_be_bytes());
            output.extend_from_slice(&bytes[end..]);
            output
        }
    })
}

/// Current values of every editable field, in `FIELDS` order.
pub(crate) fn read_fields(bytes: &[u8]) -> Result<Vec<String>, String> {
    let container = Container::detect(bytes)
        .ok_or_else(|| "Tags can be edited in JPEG, PNG and TIFF files.".to_owned())?;
    let mut tiff = extract(bytes, container)?;
    FIELDS
        .iter()
        .map(|field| Ok(tiff.read(field)?.unwrap_or_default()))
        .collect()
}

/// Return `bytes` with the changed fields applied. An empty value removes a tag.
pub(crate) fn apply(bytes: &[u8], changes: &[(&Field, &str)]) -> Result<Vec<u8>, String> {
    let container = Container::detect(bytes)
        .ok_or_else(|| "Tags can be edited in JPEG, PNG and TIFF files.".to_owned())?;
    let mut tiff = extract(bytes, container)?;
    for (field, value) in changes {
        tiff.write(field, value)?;
    }
    embed(bytes, container, tiff.data)
}

/// Apply changes to a file through a temporary file, keeping its permissions.
pub(crate) fn save(path: &std::path::Path, changes: &[(&Field, &str)]) -> Result<(), String> {
    let io = |error: std::io::Error| error.to_string();
    // Write through symlinks instead of replacing the link with a file.
    let path = std::fs::canonicalize(path).map_err(io)?;
    let updated = apply(&std::fs::read(&path).map_err(io)?, changes)?;
    let permissions = std::fs::metadata(&path).map_err(io)?.permissions();
    if permissions.readonly() {
        return Err("This file is read-only.".to_owned());
    }
    let mut temporary = path.clone().into_os_string();
    temporary.push(".tags-tmp");
    let temporary = std::path::PathBuf::from(temporary);
    let result = std::fs::write(&temporary, &updated)
        .and_then(|()| std::fs::set_permissions(&temporary, permissions))
        .and_then(|()| std::fs::rename(&temporary, &path));
    if result.is_err() {
        let _ = std::fs::remove_file(&temporary);
    }
    result.map_err(io)
}

#[cfg(test)]
mod tests;
