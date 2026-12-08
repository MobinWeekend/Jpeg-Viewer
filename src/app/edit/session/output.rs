//! Output formats and validated, atomic image saving.
use image::{DynamicImage, ImageEncoder, ImageFormat, RgbaImage};
use std::fs::{self, File};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum EditOutputFormat {
    #[default]
    Png,
    Jpeg,
    WebP,
    Tiff,
    Bmp,
    Tga,
    Qoi,
}

impl EditOutputFormat {
    pub const ALL: [Self; 7] = [
        Self::Png,
        Self::Jpeg,
        Self::WebP,
        Self::Tiff,
        Self::Bmp,
        Self::Tga,
        Self::Qoi,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Png => "PNG",
            Self::Jpeg => "JPEG",
            Self::WebP => "WebP",
            Self::Tiff => "TIFF",
            Self::Bmp => "BMP",
            Self::Tga => "TGA",
            Self::Qoi => "QOI",
        }
    }

    pub fn extension(self) -> &'static str {
        match self {
            Self::Png => "png",
            Self::Jpeg => "jpg",
            Self::WebP => "webp",
            Self::Tiff => "tiff",
            Self::Bmp => "bmp",
            Self::Tga => "tga",
            Self::Qoi => "qoi",
        }
    }

    /*
    pub fn image_format(self) -> ImageFormat {
        match self {
            Self::Png => ImageFormat::Png,
            Self::Jpeg => ImageFormat::Jpeg,
            Self::WebP => ImageFormat::WebP,
            Self::Tiff => ImageFormat::Tiff,
            Self::Bmp => ImageFormat::Bmp,
            Self::Tga => ImageFormat::Tga,
            Self::Qoi => ImageFormat::Qoi,
        }
    }
     */
}

/// Encode and validate output before touching the destination. Quality affects
/// JPEG output; other formats use their standard encoder settings.

#[allow(dead_code)] //This acctually gets used!
pub fn save_image_safely(
    image: &RgbaImage,
    destination: &Path,
    overwrite: bool,
) -> Result<(), String> {
    save_image_safely_with_quality(image, destination, overwrite, 90)
}

pub fn save_image_safely_with_quality(
    image: &RgbaImage,
    destination: &Path,
    overwrite: bool,
    quality: u8,
) -> Result<(), String> {
    let format = ImageFormat::from_path(destination)
        .map_err(|_| "The destination needs a supported image extension.".to_string())?;
    if !is_supported_output_format(format) {
        return Err(format!(
            "Saving as {:?} is not supported by this editor.",
            format
        ));
    }
    let parent = destination
        .parent()
        .filter(|path| !path.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    if !parent.is_dir() {
        return Err("The destination folder does not exist.".into());
    }
    if destination.exists() && !overwrite {
        return Err("The destination already exists; confirm overwrite first.".into());
    }

    // Encode directly to a temporary file instead of building a second, potentially
    // multi-gigabyte compressed Vec. Validate only the encoded dimensions; decoding
    // the entire output just to validate it would duplicate the image in memory.
    let temp_path = unique_sibling_path(destination, "tmp");
    let backup_path = unique_sibling_path(destination, "backup");
    let mut temp_file = File::options()
        .write(true)
        .read(true)
        .create_new(true)
        .open(&temp_path)
        .map_err(|e| format!("Could not create temporary output: {e}"))?;

    let write_result = (|| -> Result<(), String> {
        encode_image_to_writer(image, format, quality, &mut temp_file)?;
        temp_file
            .sync_all()
            .map_err(|e| format!("Could not flush temporary output: {e}"))?;
        drop(temp_file);

        let dimensions = image::ImageReader::open(&temp_path)
            .map_err(|e| format!("Could not reopen temporary output: {e}"))?
            .with_guessed_format()
            .map_err(|e| format!("Could not identify temporary output: {e}"))?
            .into_dimensions()
            .map_err(|e| format!("Temporary output failed validation: {e}"))?;
        if dimensions != (image.width(), image.height()) {
            return Err("Encoded output dimensions do not match the edited image.".into());
        }

        if destination.exists() {
            if !overwrite {
                return Err("The destination already exists; confirm overwrite first.".into());
            }
            fs::rename(destination, &backup_path).map_err(|e| {
                format!("Could not safely move the existing destination aside: {e}")
            })?;
            if let Err(replace_error) = fs::rename(&temp_path, destination) {
                return match fs::rename(&backup_path, destination) {
                    Ok(()) => Err(format!(
                        "Could not replace destination ({replace_error}); the original was restored."
                    )),
                    Err(restore_error) => Err(format!(
                        "Could not replace destination ({replace_error}) and could not restore the backup ({restore_error}). The original remains at: {}",
                        backup_path.display()
                    )),
                };
            }
            if let Err(e) = fs::remove_file(&backup_path) {
                eprintln!(
                    "Saved image, but could not remove backup {}: {e}",
                    backup_path.display()
                );
            }
        } else {
            fs::rename(&temp_path, destination)
                .map_err(|e| format!("Could not move validated output into place: {e}"))?;
        }
        Ok(())
    })();

    if temp_path.exists()
        && let Err(e) = fs::remove_file(&temp_path)
    {
        eprintln!(
            "Could not remove temporary file {}: {e}",
            temp_path.display()
        );
    }
    write_result
}

fn encode_image_to_writer<W: Write + std::io::Seek>(
    image: &RgbaImage,
    format: ImageFormat,
    quality: u8,
    writer: &mut W,
) -> Result<(), String> {
    if format == ImageFormat::Jpeg {
        // JPEG has no alpha channel. Composite transparency against white rather
        // than allowing arbitrary transparent RGB values to become dark fringes.
        let mut rgb = image::RgbImage::new(image.width(), image.height());
        for (x, y, pixel) in image.enumerate_pixels() {
            let alpha = pixel[3] as u16;
            let inv_alpha = 255 - alpha;
            rgb.put_pixel(
                x,
                y,
                image::Rgb([
                    ((pixel[0] as u16 * alpha + 255 * inv_alpha) / 255) as u8,
                    ((pixel[1] as u16 * alpha + 255 * inv_alpha) / 255) as u8,
                    ((pixel[2] as u16 * alpha + 255 * inv_alpha) / 255) as u8,
                ]),
            );
        }
        image::codecs::jpeg::JpegEncoder::new_with_quality(writer, quality.clamp(1, 100))
            .write_image(
                rgb.as_raw(),
                rgb.width(),
                rgb.height(),
                image::ExtendedColorType::Rgb8,
            )
            .map_err(|e| format!("Could not encode JPEG: {e}"))?;
    } else {
        DynamicImage::ImageRgba8(image.clone())
            .write_to(writer, format)
            .map_err(|e| format!("Could not encode image: {e}"))?;
    }
    Ok(())
}

fn is_supported_output_format(format: ImageFormat) -> bool {
    matches!(
        format,
        ImageFormat::Bmp
            | ImageFormat::Gif
            | ImageFormat::Jpeg
            | ImageFormat::Png
            | ImageFormat::Pnm
            | ImageFormat::Qoi
            | ImageFormat::Tga
            | ImageFormat::Tiff
            | ImageFormat::WebP
    )
}

fn unique_sibling_path(destination: &Path, suffix: &str) -> PathBuf {
    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_nanos())
        .unwrap_or_default();
    let filename = destination
        .file_name()
        .unwrap_or_default()
        .to_string_lossy();
    destination.with_file_name(format!(
        ".{filename}.jpeg-viewer-{}-{stamp}.{suffix}",
        std::process::id()
    ))
}

