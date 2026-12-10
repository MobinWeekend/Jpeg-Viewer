use super::*;

pub(super) fn reset_preview_output(job: &mut PreparedPrintJob) {
    for path in job.preview_paths.drain(..) {
        let _ = fs::remove_file(path);
    }
    reset_final_output(job);
    job.page_count = 0;
    job.actual_size = false;
}

pub(super) fn reset_final_output(job: &mut PreparedPrintJob) {
    #[cfg(target_os = "windows")]
    for path in job.page_paths.drain(..) {
        let _ = fs::remove_file(path);
    }
    let _ = fs::remove_file(&job.pdf_path);
    if let Ok(entries) = fs::read_dir(&job._temporary_directory.0) {
        for entry in entries.flatten() {
            let path = entry.path();
            if path
                .file_name()
                .and_then(|name| name.to_str())
                .is_some_and(|name| name.starts_with("output-page-"))
            {
                let _ = fs::remove_file(path);
            }
        }
    }
}

pub(super) fn ensure_pdf_extension(path: PathBuf) -> PathBuf {
    if path
        .extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| extension.eq_ignore_ascii_case("pdf"))
    {
        path
    } else {
        path.with_extension("pdf")
    }
}

pub(super) fn create_job_directory() -> Result<TemporaryPrintDirectory, String> {
    let base = std::env::temp_dir();
    for _ in 0..32 {
        let timestamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        let serial = PRINT_JOB_ID.fetch_add(1, Ordering::Relaxed);
        let directory = base.join(format!(
            "jpeg-viewer-print-{}-{timestamp}-{serial}",
            std::process::id()
        ));
        match fs::create_dir(&directory) {
            Ok(()) => return Ok(TemporaryPrintDirectory(directory)),
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(error) => {
                return Err(format!(
                    "could not create a temporary print folder: {error}"
                ));
            }
        }
    }
    Err("could not allocate a unique temporary print folder.".to_owned())
}

pub(super) fn entry_label(entry: &ImageEntry) -> String {
    match entry {
        ImageEntry::File(path) => path
            .file_name()
            .and_then(|name| name.to_str())
            .map(str::to_owned)
            .unwrap_or_else(|| path.display().to_string()),
        ImageEntry::Zip(item) => item.name.clone(),
        ImageEntry::S7z(item) => item.name.clone(),
        ImageEntry::Rar(item) => item.name.clone(),
    }
}

pub(super) fn decode_jpeg_preview_for_print(
    entry: &ImageEntry,
    max_edge: u32,
) -> Result<Option<(u32, u32, RgbImage)>, String> {
    let label = entry_label(entry);
    let is_jpeg_name = std::path::Path::new(&label)
        .extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| {
            matches!(
                extension.to_ascii_lowercase().as_str(),
                "jpg" | "jpeg" | "jpe" | "jfif"
            )
        });
    if !is_jpeg_name {
        return Ok(None);
    }

    let bytes = read_entry_bytes_cancellable(entry, None)?;
    if crate::decoder::format_detection::detect_format(bytes.as_slice()) != Some(ImageFormat::Jpeg)
    {
        return Ok(None);
    }
    let Some((decoded, original_dimensions)) =
        ImageRsDecoder::decode_jpeg_reduced(bytes.as_slice(), max_edge)
            .map_err(|error| error.to_string())?
    else {
        return Ok(None);
    };
    let rgba = RgbaImage::from_raw(decoded.width, decoded.height, decoded.data)
        .ok_or_else(|| format!("{label}: the reduced JPEG decoder returned an invalid buffer."))?;
    Ok(Some((
        original_dimensions.0,
        original_dimensions.1,
        flatten_alpha_on_white(&rgba),
    )))
}

pub(super) fn decode_for_print(
    entry: ImageEntry,
    index: usize,
    develop_raw: bool,
) -> Result<(RgbaImage, Option<(u32, u32)>), String> {
    // The preview path prefers embedded RAW previews; final printing explicitly
    // develops sensor data at full resolution. Metadata dimensions are retained
    // separately because a RAW embedded preview may be smaller than the sensor.
    let loaded = load_entry_content_with_metadata(entry, 0, develop_raw, index, 0)?;
    let source_dimensions = loaded.metadata.dimensions;
    let image = match loaded.image {
        LoadedImage::Static(image) => RgbaImage::from_raw(image.width, image.height, image.data)
            .ok_or_else(|| "decoded pixel data had an invalid size.".to_owned())?,
        LoadedImage::Animated(animation, _) => animation
            .get_current_frame_ref()
            .cloned()
            .ok_or_else(|| "the animated image has no printable frame.".to_owned())?,
        LoadedImage::VirtualPending(_, _, _) => {
            return Err(
                "the decoder returned a preview instead of a full-resolution image.".to_owned(),
            );
        }
    };
    Ok((image, source_dimensions))
}

/// Build only the bounded RGB buffer retained by the preview pipeline.
/// Downsample RGBA before flattening so high-resolution sources do not also
/// require a second full-size RGB allocation during print-editor startup.
pub(super) fn make_bounded_preview(image: &RgbaImage, max_edge: u32) -> RgbImage {
    let (width, height) = image.dimensions();
    let largest_edge = width.max(height);
    if largest_edge > max_edge {
        let scale = max_edge as f32 / largest_edge as f32;
        let target_width = (width as f32 * scale).round().max(1.0) as u32;
        let target_height = (height as f32 * scale).round().max(1.0) as u32;
        let preview = resize(image, target_width, target_height, FilterType::Triangle);
        flatten_alpha_on_white(&preview)
    } else {
        flatten_alpha_on_white(image)
    }
}

pub(super) fn flatten_alpha_on_white(image: &RgbaImage) -> RgbImage {
    let (width, height) = image.dimensions();
    RgbImage::from_fn(width, height, |x, y| {
        let pixel = image.get_pixel(x, y).0;
        let alpha = u32::from(pixel[3]);
        let inverse_alpha = 255 - alpha;
        image::Rgb([
            ((u32::from(pixel[0]) * alpha + 255 * inverse_alpha + 127) / 255) as u8,
            ((u32::from(pixel[1]) * alpha + 255 * inverse_alpha + 127) / 255) as u8,
            ((u32::from(pixel[2]) * alpha + 255 * inverse_alpha + 127) / 255) as u8,
        ])
    })
}

// A compact cross-platform PDF writer embeds the already-composed full-page
// raster. Margins, image placement, captions, and borderless layout are
// therefore identical in the PDF export and native printer paths.
pub(super) fn write_multipage_pdf(
    page_paths: &[PathBuf],
    output: &Path,
    paper_dimensions_mm: (f32, f32),
) -> Result<(), String> {
    let page_count = page_paths.len();
    if page_count == 0 {
        return Err("there are no rendered pages to include in the PDF.".to_owned());
    }
    let object_count = page_count
        .checked_mul(3)
        .and_then(|count| count.checked_add(2))
        .ok_or_else(|| "the print job contains too many pages.".to_owned())?;
    let mut pdf = fs::File::create(output)
        .map_err(|error| format!("could not create the print PDF: {error}"))?;
    pdf.write_all(b"%PDF-1.4\n%\xE2\xE3\xCF\xD3\n")
        .map_err(|error| format!("could not write the print PDF: {error}"))?;
    let mut offsets = vec![0_u64; object_count + 1];

    let mut kids = String::new();
    for index in 0..page_count {
        let page_id = 3 + index * 3;
        kids.push_str(&format!("{page_id} 0 R "));
    }
    write_pdf_object(
        &mut pdf,
        &mut offsets,
        1,
        "<< /Type /Catalog /Pages 2 0 R >>".to_owned(),
    )?;
    write_pdf_object(
        &mut pdf,
        &mut offsets,
        2,
        format!("<< /Type /Pages /Kids [{kids}] /Count {page_count} >>"),
    )?;

    for (index, page_path) in page_paths.iter().enumerate() {
        let (width, height) = image::image_dimensions(page_path).map_err(|error| {
            format!(
                "could not inspect print page {}: {error}",
                page_path.display()
            )
        })?;
        if width == 0 || height == 0 {
            return Err(format!(
                "temporary print page {} is empty.",
                page_path.display()
            ));
        }
        let jpeg_bytes = fs::read(page_path).map_err(|error| {
            format!("could not read print page {}: {error}", page_path.display())
        })?;

        let page_id = 3 + index * 3;
        let image_id = page_id + 1;
        let content_id = page_id + 2;
        let page_width = f64::from(paper_dimensions_mm.0) * 72.0 / 25.4;
        let page_height = f64::from(paper_dimensions_mm.1) * 72.0 / 25.4;

        write_pdf_object(
            &mut pdf,
            &mut offsets,
            page_id,
            format!(
                "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {:.3} {:.3}] /Resources << /XObject << /Im0 {image_id} 0 R >> >> /Contents {content_id} 0 R >>",
                page_width, page_height
            ),
        )?;

        begin_pdf_object(&mut pdf, &mut offsets, image_id)?;
        write!(
            pdf,
            "<< /Type /XObject /Subtype /Image /Width {width} /Height {height} /ColorSpace /DeviceRGB /BitsPerComponent 8 /Filter /DCTDecode /Length {} >>\nstream\n",
            jpeg_bytes.len()
        )
        .map_err(|error| format!("could not write a print image stream: {error}"))?;
        pdf.write_all(&jpeg_bytes)
            .and_then(|()| pdf.write_all(b"\nendstream\nendobj\n"))
            .map_err(|error| format!("could not write a print image stream: {error}"))?;

        let content = format!("q\n{page_width:.4} 0 0 {page_height:.4} 0 0 cm\n/Im0 Do\nQ\n");
        begin_pdf_object(&mut pdf, &mut offsets, content_id)?;
        write!(pdf, "<< /Length {} >>\nstream\n", content.len())
            .and_then(|()| pdf.write_all(content.as_bytes()))
            .and_then(|()| pdf.write_all(b"endstream\nendobj\n"))
            .map_err(|error| format!("could not write a print page: {error}"))?;
    }

    let xref_offset = pdf
        .stream_position()
        .map_err(|error| format!("could not finish the print PDF: {error}"))?;
    write!(pdf, "xref\n0 {}\n", object_count + 1)
        .and_then(|()| pdf.write_all(b"0000000000 65535 f \n"))
        .map_err(|error| format!("could not write the print PDF index: {error}"))?;
    for offset in offsets.iter().skip(1) {
        writeln!(pdf, "{offset:010} 00000 n ")
            .map_err(|error| format!("could not write the print PDF index: {error}"))?;
    }
    write!(
        pdf,
        "trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{xref_offset}\n%%EOF\n",
        object_count + 1
    )
    .and_then(|()| pdf.flush())
    .map_err(|error| format!("could not finish the print PDF: {error}"))
}

pub(super) fn write_pdf_object(
    pdf: &mut fs::File,
    offsets: &mut [u64],
    id: usize,
    body: String,
) -> Result<(), String> {
    begin_pdf_object(pdf, offsets, id)?;
    pdf.write_all(body.as_bytes())
        .and_then(|()| pdf.write_all(b"\nendobj\n"))
        .map_err(|error| format!("could not write a print PDF object: {error}"))
}

pub(super) fn begin_pdf_object(
    pdf: &mut fs::File,
    offsets: &mut [u64],
    id: usize,
) -> Result<(), String> {
    offsets[id] = pdf
        .stream_position()
        .map_err(|error| format!("could not write the print PDF index: {error}"))?;
    write!(pdf, "{id} 0 obj\n")
        .map_err(|error| format!("could not write a print PDF object: {error}"))
}
