//! Full-resolution image printing with OS-native printer dialogs.
//!
//! The shared layout pipeline prepares a print-ready multipage document before
//! handing it to the native Windows, XDG portal, or macOS print interface.

use super::loading::{load_entry_content_with_metadata, read_entry_bytes_cancellable};
use super::types::{LoadedImage, ViewerApp};
use crate::imaging::entry::ImageEntry;
use crate::decoder::ImageRsDecoder;
use crate::imaging::core::ImageFormat;
use image::codecs::jpeg::JpegEncoder;
use image::imageops::{FilterType, overlay, resize};
use image::{ExtendedColorType, ImageEncoder, RgbImage, RgbaImage};
use rayon::prelude::*;
use std::collections::HashMap;
use std::fs;
use std::io::{Seek, Write};
use std::path::{Path, PathBuf};
use serde::{Deserialize, Serialize};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

const DEFAULT_OUTPUT_DPI: u32 = 300;
/// Fallback DPI until the native print viewport has measured its displayed page.
/// Normal preview rendering uses the full displayed physical pixel dimensions.
const PREVIEW_DPI: f32 = 24.0;
const PREVIEW_SOURCE_MAX_EDGE: u32 = 640;
const PREVIEW_SOURCE_CACHE_BUDGET: usize = 384 * 1024 * 1024;
const RESIZED_IMAGE_CACHE_BUDGET: usize = 128 * 1024 * 1024;
const DEFAULT_OUTPUT_JPEG_QUALITY: u8 = 92;
const BEST_FIT_MAX_COLUMNS: usize = 8;
const BEST_FIT_MAX_ROWS: usize = 8;
const BEST_FIT_MIN_CELL_HEIGHT_MM: f32 = 24.0;
const BEST_FIT_HEIGHT_STEP_MM: f32 = 0.5;

static PRINT_JOB_ID: AtomicU64 = AtomicU64::new(0);
static PRINT_FONT_DATABASE: OnceLock<Arc<resvg::usvg::fontdb::Database>> = OnceLock::new();
static PRINT_RENDER_POOL: OnceLock<rayon::ThreadPool> = OnceLock::new();

fn print_render_pool() -> &'static rayon::ThreadPool {
    PRINT_RENDER_POOL.get_or_init(|| {
        rayon::ThreadPoolBuilder::new()
            .num_threads(2)
            .thread_name(|index| format!("jpeg-viewer-print-{index}"))
            .build()
            .expect("the bounded print-rendering pool should be constructible")
    })
}

struct TemporaryPrintDirectory(PathBuf);

impl Drop for TemporaryPrintDirectory {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

mod layout;
mod model;
mod halftone;
mod output;
mod platform;
mod render;
mod settings;
mod ui;
#[cfg(test)]
mod tests;

// Keep implementation details private to this module tree. The child modules
// share these imports through `use super::*`; only the types consumed by the
// broader app module are re-exported.
use self::layout::*;
use self::halftone::*;
use self::model::{
    BestFitRow, BestFitState, PrintLayoutCell, PrintPagePlan, PrintResizeCache,
    PrintResizeCacheKey, PrintSourceImage,
};
use self::output::*;
use self::render::*;
use self::settings::{
    current_print_preset_name, default_print_preset_name, load_print_preferences,
    normalize_orientation_for_image_count, page_pixel_dimensions_at_dpi,
    print_gap_size_ui, print_nesting_size_ui,
    sanitize_print_layout_settings, save_last_used_paper_size, save_print_presets,
    selected_page_dimensions_mm, set_print_dimension_unit, synchronize_print_dimension_units,
    CustomPaperUnit, PrintAdjustmentScope, PrintDimensionUnit, PrintHalftonePattern,
    PrintImagePlacement, PrintLayoutPreset, PrintMasonryAxis, PrintOrientation,
    PrintPaperKind, PrintPaperSize,
};

pub(crate) use self::model::{PreparedPrintJob, PrintBuildResult};
pub(crate) use self::settings::{PrintLayoutSettings, PrintSettingsPreset};
