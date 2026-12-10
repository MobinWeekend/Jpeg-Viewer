use super::*;

pub(super) struct PrintSourceImage {
    pub(super) entry: ImageEntry,
    pub(super) label: String,
    /// Original display-oriented dimensions, used for physical-size placement.
    pub(super) width: u32,
    pub(super) height: u32,
    /// Bounded-resolution RGB source retained in RAM for fast layout previews.
    pub(super) preview: Arc<RgbImage>,
    /// True when this source represents the unsaved working copy of the active image.
    pub(super) is_edited: bool,
}

#[derive(Clone, Copy, Debug)]
pub(super) struct PrintLayoutCell {
    /// Position relative to the printable area's top-left corner, in mm.
    pub(super) x_mm: f32,
    pub(super) y_mm: f32,
    pub(super) width_mm: f32,
    pub(super) height_mm: f32,
    /// True when the planner selected a quarter-turn for this image.
    pub(super) rotate: bool,
}

#[derive(Clone, Debug)]
pub(super) struct PrintPagePlan {
    /// Range in the page planner's logical order. For reordered Best Fit pages
    /// this is not necessarily a contiguous range in the original source list.
    pub(super) start: usize,
    pub(super) end: usize,
    /// Optional original source indices in the order they should be rendered.
    /// `None` means the page uses the natural contiguous source order.
    pub(super) source_indices: Option<Vec<usize>>,
    /// `None` means use the selected fixed grid. `Some` contains one variable
    /// rectangle per source image for Best Fit, Masonry and Nesting pages.
    pub(super) cells: Option<Vec<PrintLayoutCell>>,
}

#[derive(Clone, Debug)]
pub(super) struct BestFitRow {
    pub(super) start_offset: usize,
    pub(super) count: usize,
    pub(super) rotations: Vec<bool>,
}

#[derive(Clone, Debug, Default)]
pub(super) struct BestFitState {
    pub(super) rows: Vec<BestFitRow>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(super) struct PrintResizeCacheKey {
    pub(super) source_index: usize,
    pub(super) width: u32,
    pub(super) height: u32,
    pub(super) rotated: bool,
    pub(super) brightness: i16,
    pub(super) contrast: i16,
    pub(super) grayscale: bool,
    pub(super) halftone_enabled: bool,
    pub(super) halftone_dot_pitch_milli_px: u32,
    pub(super) halftone_origin_x: i32,
    pub(super) halftone_origin_y: i32,
    pub(super) halftone_contrast: u16,
    pub(super) halftone_pattern: PrintHalftonePattern,
}

#[derive(Default)]
pub(super) struct PrintResizeCache {
    pub(super) entries: HashMap<PrintResizeCacheKey, (Arc<RgbImage>, u64)>,
    pub(super) bytes: usize,
    pub(super) clock: u64,
}

impl PrintResizeCache {
    pub(super) fn get(&mut self, key: PrintResizeCacheKey) -> Option<Arc<RgbImage>> {
        self.clock = self.clock.wrapping_add(1);
        let stamp = self.clock;
        self.entries.get_mut(&key).map(|(image, used)| {
            *used = stamp;
            Arc::clone(image)
        })
    }

    pub(super) fn insert(&mut self, key: PrintResizeCacheKey, image: RgbImage) -> Arc<RgbImage> {
        let image = Arc::new(image);
        let image_bytes = image.as_raw().len();
        if image_bytes > RESIZED_IMAGE_CACHE_BUDGET {
            return image;
        }

        self.clock = self.clock.wrapping_add(1);
        // Replacing an existing entry must first release its accounting; this
        // can happen when parallel page renders race to populate the same key.
        if let Some((old_image, _)) = self.entries.remove(&key) {
            self.bytes = self.bytes.saturating_sub(old_image.as_raw().len());
        }
        while self.bytes.saturating_add(image_bytes) > RESIZED_IMAGE_CACHE_BUDGET {
            let Some(oldest_key) = self
                .entries
                .iter()
                .min_by_key(|(_, (_, used))| *used)
                .map(|(key, _)| *key)
            else {
                break;
            };
            if let Some((old_image, _)) = self.entries.remove(&oldest_key) {
                self.bytes = self.bytes.saturating_sub(old_image.as_raw().len());
            }
        }
        self.bytes = self.bytes.saturating_add(image_bytes);
        self.entries.insert(key, (Arc::clone(&image), self.clock));
        image
    }
}

pub(crate) struct PreparedPrintJob {
    pub(crate) pdf_path: PathBuf,
    pub(crate) page_count: usize,
    #[cfg(target_os = "windows")]
    pub(crate) page_paths: Vec<PathBuf>,
    /// Temporary raster preview pages (PNG when halftone is enabled, JPEG
    /// otherwise). Their DPI tracks the displayed page's physical pixel size.
    pub(crate) preview_paths: Vec<PathBuf>,
    pub(super) preview_dpi: f32,
    /// Preview-resolution images and original source entries, retained in RAM.
    pub(super) source_images: Vec<PrintSourceImage>,
    /// Only the active image can have unsaved edits; retain its full-resolution copy
    /// so final printing does not silently revert those edits.
    pub(super) edited_image: Option<(PathBuf, Arc<RgbaImage>)>,
    pub(super) resized_cache: Arc<Mutex<PrintResizeCache>>,
    pub(crate) actual_size: bool,
    pub(crate) output_dpi: u32,
    pub(crate) paper_dimensions_mm: (f32, f32),
    pub(crate) skipped: Vec<String>,
    pub(super) _temporary_directory: TemporaryPrintDirectory,
}

pub(crate) type PrintBuildResult =
    Result<PreparedPrintJob, (PreparedPrintJob, String)>;

