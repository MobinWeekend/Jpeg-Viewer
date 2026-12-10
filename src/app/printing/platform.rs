use super::*;

#[cfg(target_os = "windows")]
mod platform_print {
    use super::PreparedPrintJob;
    use image::RgbImage;
    use std::ffi::c_void;
    use std::mem::size_of;
    use std::os::windows::ffi::OsStrExt;
    use std::ptr;

    type Handle = *mut c_void;

    #[repr(C)]
    struct PrintDlgW {
        structure_size: u32,
        owner: Handle,
        dev_mode: Handle,
        dev_names: Handle,
        dc: Handle,
        flags: u32,
        from_page: u16,
        to_page: u16,
        min_page: u16,
        max_page: u16,
        copies: u16,
        instance: Handle,
        custom_data: isize,
        print_hook: Option<unsafe extern "system" fn() -> isize>,
        setup_hook: Option<unsafe extern "system" fn() -> isize>,
        print_template_name: *const u16,
        setup_template_name: *const u16,
        print_template: Handle,
        setup_template: Handle,
    }

    #[repr(C)]
    struct DocInfoW {
        size: i32,
        document_name: *const u16,
        output: *const u16,
        data_type: *const u16,
        flags: u32,
    }

    #[repr(C)]
    #[derive(Clone, Copy)]
    struct BitmapInfoHeader {
        size: u32,
        width: i32,
        height: i32,
        planes: u16,
        bit_count: u16,
        compression: u32,
        size_image: u32,
        x_pels_per_meter: i32,
        y_pels_per_meter: i32,
        colors_used: u32,
        colors_important: u32,
    }

    #[repr(C)]
    #[derive(Clone, Copy)]
    struct RgbQuad {
        blue: u8,
        green: u8,
        red: u8,
        reserved: u8,
    }

    #[repr(C)]
    struct BitmapInfo {
        header: BitmapInfoHeader,
        colors: [RgbQuad; 1],
    }

    #[link(name = "comdlg32")]
    unsafe extern "system" {
        fn PrintDlgW(dialog: *mut PrintDlgW) -> i32;
        fn CommDlgExtendedError() -> u32;
    }

    #[link(name = "gdi32")]
    unsafe extern "system" {
        fn DeleteDC(dc: Handle) -> i32;
        fn GetDeviceCaps(dc: Handle, index: i32) -> i32;
        fn StartDocW(dc: Handle, info: *const DocInfoW) -> i32;
        fn StartPage(dc: Handle) -> i32;
        fn EndPage(dc: Handle) -> i32;
        fn EndDoc(dc: Handle) -> i32;
        fn AbortDoc(dc: Handle) -> i32;
        fn SetStretchBltMode(dc: Handle, mode: i32) -> i32;
        fn StretchDIBits(
            dc: Handle,
            x_dest: i32,
            y_dest: i32,
            width_dest: i32,
            height_dest: i32,
            x_source: i32,
            y_source: i32,
            width_source: i32,
            height_source: i32,
            bits: *const c_void,
            bitmap_info: *const BitmapInfo,
            usage: u32,
            raster_operation: u32,
        ) -> i32;
    }

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GlobalFree(memory: Handle) -> Handle;
        fn GetLastError() -> u32;
    }

    #[link(name = "user32")]
    unsafe extern "system" {
        fn GetActiveWindow() -> Handle;
    }

    const PD_PAGENUMS: u32 = 0x0000_0002;
    const PD_RETURNDC: u32 = 0x0000_0100;
    const PD_USEDEVMODECOPIESANDCOLLATE: u32 = 0x0004_0000;
    const PD_DISABLEPRINTTOFILE: u32 = 0x0008_0000;
    const HORZRES: i32 = 8;
    const VERTRES: i32 = 10;
    const LOGPIXELSX: i32 = 88;
    const LOGPIXELSY: i32 = 90;
    const PHYSICALWIDTH: i32 = 110;
    const PHYSICALHEIGHT: i32 = 111;
    const PHYSICALOFFSETX: i32 = 112;
    const PHYSICALOFFSETY: i32 = 113;
    const HALFTONE: i32 = 4;
    const DIB_RGB_COLORS: u32 = 0;
    const SRCCOPY: u32 = 0x00CC_0020;
    const BI_RGB: u32 = 0;

    pub(crate) fn print(job: &PreparedPrintJob) -> Result<bool, String> {
        if job.page_paths.len() > u16::MAX as usize {
            return Err("Windows printing supports up to 65,535 pages per print job.".to_owned());
        }
        let page_count = job.page_paths.len() as u16;
        let mut dialog = PrintDlgW {
            structure_size: size_of::<PrintDlgW>() as u32,
            owner: unsafe { GetActiveWindow() },
            dev_mode: ptr::null_mut(),
            dev_names: ptr::null_mut(),
            dc: ptr::null_mut(),
            flags: PD_RETURNDC
                | PD_USEDEVMODECOPIESANDCOLLATE
                | PD_DISABLEPRINTTOFILE
                | if page_count > 1 { PD_PAGENUMS } else { 0 },
            from_page: 1,
            to_page: page_count.max(1),
            min_page: 1,
            max_page: page_count.max(1),
            copies: 1,
            instance: ptr::null_mut(),
            custom_data: 0,
            print_hook: None,
            setup_hook: None,
            print_template_name: ptr::null(),
            setup_template_name: ptr::null(),
            print_template: ptr::null_mut(),
            setup_template: ptr::null_mut(),
        };

        let accepted = unsafe { PrintDlgW(&mut dialog) } != 0;
        if !accepted {
            let error = unsafe { CommDlgExtendedError() };
            unsafe {
                if !dialog.dev_mode.is_null() {
                    let _ = GlobalFree(dialog.dev_mode);
                }
                if !dialog.dev_names.is_null() {
                    let _ = GlobalFree(dialog.dev_names);
                }
            }
            return if error == 0 {
                Ok(false)
            } else {
                Err(format!(
                    "the Windows print dialog failed (error 0x{error:08X})."
                ))
            };
        }

        let dc = dialog.dc;
        let from_page = usize::from(dialog.from_page.max(1)).saturating_sub(1);
        let to_page = usize::from(dialog.to_page.max(dialog.from_page).max(1));
        let first = from_page.min(job.page_paths.len());
        let last = to_page.min(job.page_paths.len());
        if first >= last {
            unsafe {
                if !dc.is_null() {
                    let _ = DeleteDC(dc);
                }
                if !dialog.dev_mode.is_null() {
                    let _ = GlobalFree(dialog.dev_mode);
                }
                if !dialog.dev_names.is_null() {
                    let _ = GlobalFree(dialog.dev_names);
                }
            }
            return Err("the selected page range contains no printable pages.".to_owned());
        }
        let doc_name = wide_null("JPEG Viewer image print job");
        let document_info = DocInfoW {
            size: size_of::<DocInfoW>() as i32,
            document_name: doc_name.as_ptr(),
            output: ptr::null(),
            data_type: ptr::null(),
            flags: 0,
        };

        let print_result = (|| -> Result<(), String> {
            if dc.is_null() {
                return Err("Windows did not return a printer device context.".to_owned());
            }
            let started = unsafe { StartDocW(dc, &document_info) };
            if started <= 0 {
                return Err(last_error("could not start the Windows print job"));
            }

            for page_path in &job.page_paths[first..last] {
                let image = image::open(page_path)
                    .map_err(|error| format!("could not read a prepared print page: {error}"))?
                    .into_rgb8();
                print_page(dc, &image, job.actual_size, job.output_dpi)?;
            }

            if unsafe { EndDoc(dc) } <= 0 {
                return Err(last_error("Windows could not finish the print job"));
            }
            Ok(())
        })();

        if print_result.is_err() && !dc.is_null() {
            unsafe {
                let _ = AbortDoc(dc);
            }
        }
        unsafe {
            if !dc.is_null() {
                let _ = DeleteDC(dc);
            }
            if !dialog.dev_mode.is_null() {
                let _ = GlobalFree(dialog.dev_mode);
            }
            if !dialog.dev_names.is_null() {
                let _ = GlobalFree(dialog.dev_names);
            }
        }
        print_result.map(|()| true)
    }

    fn print_page(
        dc: Handle,
        image: &RgbImage,
        actual_size: bool,
        output_dpi: u32,
    ) -> Result<(), String> {
        let width = i32::try_from(image.width())
            .map_err(|_| "image width exceeds the Windows printer limit.".to_owned())?;
        let height = i32::try_from(image.height())
            .map_err(|_| "image height exceeds the Windows printer limit.".to_owned())?;
        let printable_width = unsafe { GetDeviceCaps(dc, HORZRES) };
        let printable_height = unsafe { GetDeviceCaps(dc, VERTRES) };
        let physical_width = unsafe { GetDeviceCaps(dc, PHYSICALWIDTH) };
        let physical_height = unsafe { GetDeviceCaps(dc, PHYSICALHEIGHT) };
        if printable_width <= 0
            || printable_height <= 0
            || physical_width <= 0
            || physical_height <= 0
        {
            return Err("the selected printer returned invalid page dimensions.".to_owned());
        }

        // The layout raster represents the full paper sheet, not merely the
        // printer's printable rectangle. Offset it by the driver's physical
        // margins so custom page margins remain physical and borderless media
        // can use the entire sheet when the selected driver exposes it.
        let offset_x = unsafe { GetDeviceCaps(dc, PHYSICALOFFSETX) };
        let offset_y = unsafe { GetDeviceCaps(dc, PHYSICALOFFSETY) };
        let dpi_x = unsafe { GetDeviceCaps(dc, LOGPIXELSX) }.max(1);
        let dpi_y = unsafe { GetDeviceCaps(dc, LOGPIXELSY) }.max(1);
        let source_dpi = f64::from(output_dpi.clamp(72, 1200));
        let natural_width = f64::from(width) * f64::from(dpi_x) / source_dpi;
        let natural_height = f64::from(height) * f64::from(dpi_y) / source_dpi;
        let scale = if actual_size {
            1.0
        } else {
            (f64::from(physical_width) / natural_width)
                .min(f64::from(physical_height) / natural_height)
                .min(1.0)
        };
        let dest_width = (natural_width * scale).round().max(1.0) as i32;
        let dest_height = (natural_height * scale).round().max(1.0) as i32;
        // GDI's printer DC origin is the upper-left of the printable area.
        // Negative coordinates are clipped by the driver to the physical page.
        let dest_x = (physical_width - dest_width) / 2 - offset_x;
        let dest_y = (physical_height - dest_height) / 2 - offset_y;

        let stride = (width as usize)
            .checked_mul(3)
            .and_then(|row| row.checked_add(3))
            .map(|row| row / 4 * 4)
            .ok_or_else(|| "image row size exceeds the Windows printer limit.".to_owned())?;
        let buffer_length = stride
            .checked_mul(height as usize)
            .ok_or_else(|| "image buffer size exceeds the Windows printer limit.".to_owned())?;
        let mut bgr = Vec::new();
        bgr.try_reserve_exact(buffer_length)
            .map_err(|error| format!("could not allocate the Windows printer buffer: {error}"))?;
        bgr.resize(buffer_length, 0);
        for (y, row) in image.rows().enumerate() {
            let row_start = y * stride;
            for (x, pixel) in row.enumerate() {
                let offset = row_start + x * 3;
                bgr[offset] = pixel[2];
                bgr[offset + 1] = pixel[1];
                bgr[offset + 2] = pixel[0];
            }
        }
        let bitmap_info = BitmapInfo {
            header: BitmapInfoHeader {
                size: size_of::<BitmapInfoHeader>() as u32,
                width,
                height: -height, // top-down DIB keeps image orientation intact
                planes: 1,
                bit_count: 24,
                compression: BI_RGB,
                // BI_RGB permits zero here; the stride is derived from width and bit depth.
                size_image: 0,
                x_pels_per_meter: 0,
                y_pels_per_meter: 0,
                colors_used: 0,
                colors_important: 0,
            },
            colors: [RgbQuad {
                blue: 0,
                green: 0,
                red: 0,
                reserved: 0,
            }],
        };

        if unsafe { StartPage(dc) } <= 0 {
            return Err(last_error("could not begin a Windows printer page"));
        }
        unsafe {
            let _ = SetStretchBltMode(dc, HALFTONE);
        }
        let copied = unsafe {
            StretchDIBits(
                dc,
                dest_x,
                dest_y,
                dest_width,
                dest_height,
                0,
                0,
                width,
                height,
                bgr.as_ptr().cast(),
                &bitmap_info,
                DIB_RGB_COLORS,
                SRCCOPY,
            )
        };
        if copied == 0 || copied == -1 {
            return Err(last_error("the printer rejected an image page"));
        }
        if unsafe { EndPage(dc) } <= 0 {
            return Err(last_error("could not finish a Windows printer page"));
        }
        Ok(())
    }

    fn wide_null(value: &str) -> Vec<u16> {
        std::ffi::OsStr::new(value)
            .encode_wide()
            .chain(std::iter::once(0))
            .collect()
    }

    fn last_error(context: &str) -> String {
        let error = unsafe { GetLastError() };
        format!("{context} (Windows error {error}).")
    }
}

#[cfg(target_os = "linux")]
mod platform_print {
    use super::PreparedPrintJob;
    use ashpd::desktop::print::{PrintOptions, PrintProxy};
    use std::fs::File;
    use std::os::fd::AsFd;

    pub(crate) fn print(job: &PreparedPrintJob) -> Result<bool, String> {
        async_io::block_on(async {
            let proxy = PrintProxy::new()
                .await
                .map_err(|error| format!("the XDG desktop print portal is unavailable: {error}"))?;
            let file = File::open(&job.pdf_path)
                .map_err(|error| format!("could not open the prepared print document: {error}"))?;
            // Supply the PDF in the first portal request. A separate
            // PreparePrint call opens settings before the portal has received
            // the document, so preview-capable portal backends cannot preview it.
            // The Print spec opens the dialog itself when no token is supplied.
            proxy
                .print(
                    None,
                    "JPEG Viewer",
                    &file.as_fd(),
                    PrintOptions::default().set_modal(true),
                )
                .await
                .map_err(|error| {
                    format!("the desktop print portal rejected the print job: {error}")
                })?
                .response()
                .map_err(|error| format!("the print operation did not complete: {error}"))?;
            Ok(true)
        })
    }
}

#[cfg(target_os = "macos")]
mod platform_print {
    use super::PreparedPrintJob;
    use objc2::{ClassType, MainThreadMarker};
    use objc2_app_kit::{NSPrintInfo, NSPrintPanelOptions};
    use objc2_foundation::{NSString, NSURL};
    use objc2_pdf_kit::{PDFDocument, PDFPrintScalingMode};

    pub(crate) fn print(job: &PreparedPrintJob) -> Result<bool, String> {
        let mtm = MainThreadMarker::new()
            .ok_or_else(|| "printing must be started from the macOS main thread.".to_owned())?;
        let url = NSURL::from_file_path(&job.pdf_path)
            .ok_or_else(|| "the prepared print document path is invalid.".to_owned())?;
        let document = unsafe { PDFDocument::initWithURL(PDFDocument::alloc(), &url) }
            .ok_or_else(|| "PDFKit could not open the prepared print document.".to_owned())?;
        if !unsafe { document.allowsPrinting() } {
            return Err("PDFKit reports that the prepared document cannot be printed.".to_owned());
        }

        let print_info = NSPrintInfo::sharedPrintInfo();
        let operation = unsafe {
            document.printOperationForPrintInfo_scalingMode_autoRotate(
                Some(&print_info),
                if job.actual_size {
                    PDFPrintScalingMode::PageScaleNone
                } else {
                    PDFPrintScalingMode::PageScaleDownToFit
                },
                true,
                mtm,
            )
        }
        .ok_or_else(|| "macOS could not create a print operation.".to_owned())?;
        operation.setJobTitle(Some(&NSString::from_str("JPEG Viewer")));
        let print_panel = operation.printPanel();
        print_panel.setOptions(
            print_panel
                .options()
                .union(NSPrintPanelOptions::ShowsPreview),
        );
        operation.setShowsPrintPanel(true);
        operation.setShowsProgressPanel(true);
        Ok(operation.runOperation())
    }
}

#[cfg(not(any(target_os = "windows", target_os = "linux", target_os = "macos")))]
mod platform_print {
    use super::PreparedPrintJob;

    pub(crate) fn print(_job: &PreparedPrintJob) -> Result<bool, String> {
        Err("native printing is not implemented for this platform.".to_owned())
    }
}

pub(super) use self::platform_print::print;
