use super::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum PrintLayoutPreset {
    OnePerPage,
    TwoPerPage,
    FourPerPage,
    ContactSheet,
    Custom,
    BestFit,
    MasonryGrid,
    Nesting,
}

impl PrintLayoutPreset {
    pub(super) fn label(self) -> &'static str {
        match self {
            Self::OnePerPage => "One photo per page",
            Self::TwoPerPage => "Two photos per page",
            Self::FourPerPage => "Four photos per page",
            Self::ContactSheet => "Contact sheet (20 per page)",
            Self::Custom => "Custom grid",
            Self::BestFit => "Best fit (automatic grouping)",
            Self::MasonryGrid => "Masonry grid",
            Self::Nesting => "Nesting (physical-size packing)",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum PrintMasonryAxis {
    Columns,
    Rows,
}

impl PrintMasonryAxis {
    pub(super) fn label(self) -> &'static str {
        match self {
            Self::Columns => "Fixed columns",
            Self::Rows => "Fixed rows",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum PrintOrientation {
    Automatic,
    Portrait,
    Landscape,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum PrintPaperKind {
    A3,
    A4,
    A5,
    B5,
    Letter,
    Legal,
    Tabloid,
    Photo4x6,
    Photo5x7,
    Custom,
}

impl PrintPaperKind {
    pub(super) fn name(self) -> &'static str {
        match self {
            Self::A3 => "A3",
            Self::A4 => "A4",
            Self::A5 => "A5",
            Self::B5 => "B5",
            Self::Letter => "US Letter",
            Self::Legal => "US Legal",
            Self::Tabloid => "Tabloid",
            Self::Photo4x6 => "Photo 4 × 6",
            Self::Photo5x7 => "Photo 5 × 7",
            Self::Custom => "Custom dimensions",
        }
    }

    pub(super) fn label(self, unit: PrintDimensionUnit) -> String {
        if self == Self::Custom {
            return self.name().to_owned();
        }
        let (width_mm, height_mm) = self.dimensions_mm();
        match unit {
            PrintDimensionUnit::Millimeters => {
                format!("{} ({:.1} × {:.1} mm)", self.name(), width_mm, height_mm)
            }
            PrintDimensionUnit::Inches => format!(
                "{} ({:.2} × {:.2} in)",
                self.name(),
                width_mm / 25.4,
                height_mm / 25.4
            ),
        }
    }

    pub(super) fn dimensions_mm(self) -> (f32, f32) {
        match self {
            Self::A3 => (297.0, 420.0),
            Self::A4 => (210.0, 297.0),
            Self::A5 => (148.0, 210.0),
            Self::B5 => (176.0, 250.0),
            Self::Letter => (215.9, 279.4),
            Self::Legal => (215.9, 355.6),
            Self::Tabloid => (279.4, 431.8),
            Self::Photo4x6 => (101.6, 152.4),
            Self::Photo5x7 => (127.0, 177.8),
            Self::Custom => (210.0, 297.0),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum CustomPaperUnit {
    Millimeters,
    Inches,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct PrintPaperSize {
    pub(crate) kind: PrintPaperKind,
    /// User-entered dimensions in `unit`; standard paper sizes ignore these.
    pub(crate) custom_width: f32,
    pub(crate) custom_height: f32,
    pub(crate) unit: CustomPaperUnit,
}

impl Default for PrintPaperSize {
    fn default() -> Self {
        Self {
            kind: PrintPaperKind::A4,
            custom_width: 210.0,
            custom_height: 297.0,
            unit: CustomPaperUnit::Millimeters,
        }
    }
}

impl PrintPaperSize {
    pub(super) fn dimensions_mm(self) -> (f32, f32) {
        if self.kind != PrintPaperKind::Custom {
            return self.kind.dimensions_mm();
        }
        let factor = if self.unit == CustomPaperUnit::Inches {
            25.4
        } else {
            1.0
        };
        (
            (self.custom_width * factor).clamp(25.0, 1000.0),
            (self.custom_height * factor).clamp(25.0, 1000.0),
        )
    }

    pub(super) fn label(self, unit: PrintDimensionUnit) -> String {
        if self.kind != PrintPaperKind::Custom {
            return self.kind.label(unit);
        }
        let (width_mm, height_mm) = self.dimensions_mm();
        match unit {
            PrintDimensionUnit::Millimeters => {
                format!("Custom ({width_mm:.1} × {height_mm:.1} mm)")
            }
            PrintDimensionUnit::Inches => format!(
                "Custom ({:.2} × {:.2} in)",
                width_mm / 25.4,
                height_mm / 25.4
            ),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum PrintAdjustmentScope {
    WholeDocument,
    PerPhoto,
}

impl PrintAdjustmentScope {
    pub(super) fn label(self) -> &'static str {
        match self {
            Self::WholeDocument => "Whole document",
            Self::PerPhoto => "Per photo",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum PrintHalftonePattern {
    Round,
    Square,
    Diamond,
    Line,
}

impl PrintHalftonePattern {
    pub(super) fn label(self) -> &'static str {
        match self {
            Self::Round => "Round dots",
            Self::Square => "Square dots",
            Self::Diamond => "Diamond dots",
            Self::Line => "Line screen",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum PrintDimensionUnit {
    Millimeters,
    Inches,
}

impl PrintDimensionUnit {
    pub(super) fn label(self) -> &'static str {
        match self {
            Self::Millimeters => "mm",
            Self::Inches => "in",
        }
    }

    pub(super) fn from_mm(self, value: f32) -> f32 {
        match self {
            Self::Millimeters => value,
            Self::Inches => value / 25.4,
        }
    }

    pub(super) fn to_mm(self, value: f32) -> f32 {
        match self {
            Self::Millimeters => value,
            Self::Inches => value * 25.4,
        }
    }

    pub(super) fn paper_unit(self) -> CustomPaperUnit {
        match self {
            Self::Millimeters => CustomPaperUnit::Millimeters,
            Self::Inches => CustomPaperUnit::Inches,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct PrintImagePlacement {
    pub(crate) scale_percent: f32,
    pub(crate) position_x: f32,
    pub(crate) position_y: f32,
    /// Per-photo tone settings used when adjustment scope is PerPhoto.
    pub(crate) brightness: i16,
    pub(crate) contrast: i16,
    /// Override automatic cell fitting with an explicitly-sized physical print.
    pub(crate) physical_size_enabled: bool,
    /// Physical image bounding dimensions, stored canonically in millimeters.
    pub(crate) physical_width_mm: f32,
    pub(crate) physical_height_mm: f32,
    pub(crate) physical_size_initialized: bool,
    pub(crate) physical_size_unit: PrintDimensionUnit,
    pub(crate) lock_physical_aspect_ratio: bool,
    /// Per-photo size controls are staged separately so editing dimensions does
    /// not invalidate the preview until the user presses Set.
    pub(crate) draft_physical_size_enabled: bool,
    pub(crate) draft_physical_width_mm: f32,
    pub(crate) draft_physical_height_mm: f32,
    pub(crate) draft_physical_size_initialized: bool,
    pub(crate) draft_lock_physical_aspect_ratio: bool,
}

impl Default for PrintImagePlacement {
    fn default() -> Self {
        Self {
            scale_percent: 100.0,
            position_x: 50.0,
            position_y: 50.0,
            brightness: 0,
            contrast: 0,
            physical_size_enabled: false,
            physical_width_mm: 100.0,
            physical_height_mm: 70.0,
            physical_size_initialized: false,
            physical_size_unit: PrintDimensionUnit::Millimeters,
            lock_physical_aspect_ratio: true,
            draft_physical_size_enabled: false,
            draft_physical_width_mm: 100.0,
            draft_physical_height_mm: 70.0,
            draft_physical_size_initialized: false,
            draft_lock_physical_aspect_ratio: true,
        }
    }
}

impl PrintImagePlacement {
    pub(super) fn ensure_physical_size_draft(&mut self) {
        if self.draft_physical_size_initialized {
            return;
        }
        self.draft_physical_size_enabled = self.physical_size_enabled;
        self.draft_physical_width_mm = self.physical_width_mm;
        self.draft_physical_height_mm = self.physical_height_mm;
        self.draft_lock_physical_aspect_ratio = self.lock_physical_aspect_ratio;
        self.draft_physical_size_initialized = true;
    }

    pub(super) fn physical_size_draft_changed(&self) -> bool {
        self.draft_physical_size_enabled != self.physical_size_enabled
            || (self.draft_physical_width_mm - self.physical_width_mm).abs() > f32::EPSILON
            || (self.draft_physical_height_mm - self.physical_height_mm).abs() > f32::EPSILON
            || self.draft_lock_physical_aspect_ratio != self.lock_physical_aspect_ratio
    }

    pub(super) fn apply_physical_size_draft(&mut self) {
        self.physical_size_enabled = self.draft_physical_size_enabled;
        self.physical_width_mm = self.draft_physical_width_mm;
        self.physical_height_mm = self.draft_physical_height_mm;
        self.lock_physical_aspect_ratio = self.draft_lock_physical_aspect_ratio;
        if self.physical_size_enabled {
            self.physical_size_initialized = true;
        }
        self.draft_physical_size_initialized = false;
        self.ensure_physical_size_draft();
    }

    pub(super) fn normalize_draft_for_preview_comparison(&mut self) {
        self.draft_physical_size_enabled = self.physical_size_enabled;
        self.draft_physical_width_mm = self.physical_width_mm;
        self.draft_physical_height_mm = self.physical_height_mm;
        self.draft_lock_physical_aspect_ratio = self.lock_physical_aspect_ratio;
        self.draft_physical_size_initialized = true;
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct PrintLayoutSettings {
    pub(crate) preset: PrintLayoutPreset,
    pub(crate) orientation: PrintOrientation,
    /// Display unit for user-editable physical dimensions. Measurements remain
    /// stored in millimeters so switching units does not change the layout.
    pub(crate) dimension_unit: PrintDimensionUnit,
    pub(crate) paper_size: PrintPaperSize,
    pub(crate) output_dpi: u32,
    pub(crate) jpeg_quality: u8,
    pub(crate) grayscale: bool,
    pub(crate) halftone_enabled: bool,
    /// Halftone screen-cell pitch in output-device pixels (printer dots).
    /// A three-dot cell is the minimum supported screen spacing.
    pub(crate) halftone_dot_pitch_dots: u32,
    /// Legacy saved setting, read only to migrate previous millimetre values.
    /// It is deliberately never written to new presets.
    #[serde(default, rename = "halftone_dot_size_mm", skip_serializing)]
    pub(crate) halftone_dot_size_mm_legacy: Option<f32>,
    pub(crate) halftone_contrast: u16,
    pub(crate) halftone_pattern: PrintHalftonePattern,
    pub(crate) adjustment_scope: PrintAdjustmentScope,
    /// Global brightness and contrast, in percentage points (-100..=100).
    pub(crate) brightness: i16,
    pub(crate) contrast: i16,
    pub(crate) columns: u32,
    pub(crate) rows: u32,
    pub(crate) margin_top_mm: f32,
    pub(crate) margin_right_mm: f32,
    pub(crate) margin_bottom_mm: f32,
    pub(crate) margin_left_mm: f32,
    pub(crate) gap_mm: f32,
    pub(crate) borderless: bool,
    pub(crate) actual_size: bool,
    /// Pending UI state for Actual Size. It is committed to `actual_size` only
    /// when the user presses Set, avoiding preview rebuilds while toggling.
    #[serde(skip)]
    pub(crate) actual_size_draft: bool,
    /// Rotate an image by 90 degrees when that gives it a larger fitted area
    /// inside its assigned cell.
    pub(crate) auto_rotate_images: bool,
    /// Permit images in any page layout to be enlarged beyond their native
    /// pixel dimensions when fitting them into their assigned cells.
    #[serde(alias = "best_fit_allow_scaling")]
    pub(crate) allow_scaling_to_fit: bool,
    /// Fine adjustment around the calculated fit scale. Negative values leave
    /// breathing room; positive values enlarge/crop slightly.
    #[serde(alias = "best_fit_scale_adjustment_percent")]
    pub(crate) fit_scale_adjustment_percent: f32,
    /// Cover each cell completely by scaling until one image dimension reaches
    /// the cell edge, clipping the overflow on the other dimension.
    pub(crate) fill_cells_crop: bool,
    /// Reorder images by aspect ratio before Best Fit packing to improve page
    /// utilization. The original source order is preserved when disabled.
    pub(crate) best_fit_reorder_images: bool,
    /// Masonry packing axis and the requested number of fixed rows or columns.
    pub(crate) masonry_axis: PrintMasonryAxis,
    pub(crate) masonry_count: u32,
    /// Nesting constrains the longest edge of each image, in millimeters.
    /// The page's printable dimensions further cap the effective maximum.
    pub(crate) nesting_min_size_mm: f32,
    pub(crate) nesting_max_size_mm: f32,
    /// Maximum number of pages for Nesting; zero leaves pagination unconstrained.
    pub(crate) nesting_page_limit: u32,
    /// Per-source placement. These settings affect printed output only and do
    /// not modify or persist changes to the original image.
    #[serde(skip)]
    pub(crate) image_placements: Vec<PrintImagePlacement>,
    pub(crate) show_filenames: bool,
    pub(crate) show_modified_date: bool,
    pub(crate) show_file_location: bool,
    pub(crate) caption: String,
    pub(crate) caption_size_pt: f32,
    pub(crate) caption_font_family: String,
    #[serde(skip)]
    pub(crate) selected_image: usize,
}

impl Default for PrintLayoutSettings {
    fn default() -> Self {
        Self {
            preset: PrintLayoutPreset::OnePerPage,
            orientation: PrintOrientation::Portrait,
            dimension_unit: PrintDimensionUnit::Millimeters,
            paper_size: PrintPaperSize::default(),
            output_dpi: DEFAULT_OUTPUT_DPI,
            jpeg_quality: DEFAULT_OUTPUT_JPEG_QUALITY,
            grayscale: false,
            halftone_enabled: false,
            halftone_dot_pitch_dots: 3,
            halftone_dot_size_mm_legacy: None,
            halftone_contrast: 100,
            halftone_pattern: PrintHalftonePattern::Round,
            adjustment_scope: PrintAdjustmentScope::WholeDocument,
            brightness: 0,
            contrast: 0,
            columns: 3,
            rows: 4,
            margin_top_mm: 10.0,
            margin_right_mm: 10.0,
            margin_bottom_mm: 10.0,
            margin_left_mm: 10.0,
            gap_mm: 4.0,
            borderless: false,
            actual_size: false,
            actual_size_draft: false,
            auto_rotate_images: false,
            allow_scaling_to_fit: false,
            fit_scale_adjustment_percent: 0.0,
            fill_cells_crop: false,
            best_fit_reorder_images: false,
            masonry_axis: PrintMasonryAxis::Columns,
            masonry_count: 3,
            nesting_min_size_mm: 30.0,
            nesting_max_size_mm: 100.0,
            nesting_page_limit: 0,
            image_placements: Vec::new(),
            show_filenames: false,
            show_modified_date: false,
            show_file_location: false,
            caption: String::new(),
            caption_size_pt: 9.0,
            caption_font_family: "sans-serif".to_owned(),
            selected_image: 0,
        }
    }
}

impl PrintLayoutSettings {
    pub(super) fn grid(&self, landscape: bool) -> (usize, usize) {
        match self.preset {
            PrintLayoutPreset::OnePerPage => (1, 1),
            PrintLayoutPreset::TwoPerPage => {
                if landscape {
                    (2, 1)
                } else {
                    (1, 2)
                }
            }
            PrintLayoutPreset::FourPerPage => (2, 2),
            PrintLayoutPreset::ContactSheet => {
                if landscape {
                    (5, 4)
                } else {
                    (4, 5)
                }
            }
            PrintLayoutPreset::Custom => (
                self.columns.clamp(1, 8) as usize,
                self.rows.clamp(1, 8) as usize,
            ),
            PrintLayoutPreset::MasonryGrid => match self.masonry_axis {
                PrintMasonryAxis::Columns => (self.masonry_count.clamp(1, 8) as usize, 1),
                PrintMasonryAxis::Rows => (1, self.masonry_count.clamp(1, 8) as usize),
            },
            // Variable-cell layouts use dedicated planners instead of a fixed grid.
            PrintLayoutPreset::BestFit => (1, 1),
            PrintLayoutPreset::Nesting => (1, 1),
        }
    }

    pub(super) fn photos_per_page(&self) -> usize {
        match self.preset {
            // Rough estimate for the UI until variable-cell preview planning
            // returns the exact number of pages.
            PrintLayoutPreset::MasonryGrid => {
                (self.masonry_count.clamp(1, 8) as usize).saturating_mul(3)
            }
            PrintLayoutPreset::BestFit => BEST_FIT_MAX_COLUMNS * 2,
            PrintLayoutPreset::Nesting => 1,
            _ => {
                let (columns, rows) = self.grid(false);
                columns.saturating_mul(rows).max(1)
            }
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) struct PrintSettingsPreset {
    pub(crate) name: String,
    pub(crate) settings: PrintLayoutSettings,
}

#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
pub(super) struct PrintPreferencesFile {
    pub(super) last_paper_size: PrintPaperSize,
    pub(super) presets: Vec<PrintSettingsPreset>,
}

pub(super) fn print_preferences_path(settings_path: &Path) -> PathBuf {
    settings_path
        .parent()
        .unwrap_or_else(|| Path::new("."))
        .join("print-preferences.json")
}

pub(super) fn load_print_preferences(settings_path: &Path) -> PrintPreferencesFile {
    let path = print_preferences_path(settings_path);
    fs::read(&path)
        .ok()
        .and_then(|bytes| serde_json::from_slice::<PrintPreferencesFile>(&bytes).ok())
        .unwrap_or_default()
}

pub(super) fn save_print_preferences(
    settings_path: &Path,
    preferences: &PrintPreferencesFile,
) -> Result<(), String> {
    let path = print_preferences_path(settings_path);
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)
            .map_err(|error| format!("could not create the print preset folder: {error}"))?;
    }
    let bytes = serde_json::to_vec_pretty(preferences)
        .map_err(|error| format!("could not serialize print preferences: {error}"))?;
    let temporary = path.with_extension("json.tmp");
    fs::write(&temporary, bytes)
        .map_err(|error| format!("could not write print preferences: {error}"))?;
    if path.exists() {
        fs::remove_file(&path)
            .map_err(|error| format!("could not replace print preferences: {error}"))?;
    }
    fs::rename(&temporary, &path)
        .map_err(|error| format!("could not finish saving print preferences: {error}"))
}

pub(super) fn save_last_used_paper_size(
    settings_path: &Path,
    paper_size: PrintPaperSize,
) -> Result<(), String> {
    let mut preferences = load_print_preferences(settings_path);
    preferences.last_paper_size = paper_size;
    save_print_preferences(settings_path, &preferences)
}

pub(super) fn save_print_presets(
    settings_path: &Path,
    presets: Vec<PrintSettingsPreset>,
) -> Result<(), String> {
    let mut preferences = load_print_preferences(settings_path);
    preferences.presets = presets;
    save_print_preferences(settings_path, &preferences)
}

pub(super) fn preset_settings_equal(
    left: &PrintLayoutSettings,
    right: &PrintLayoutSettings,
) -> bool {
    let mut left = left.clone();
    let mut right = right.clone();
    left.selected_image = 0;
    right.selected_image = 0;
    left.actual_size_draft = left.actual_size;
    right.actual_size_draft = right.actual_size;
    left.image_placements.clear();
    right.image_placements.clear();
    left == right
}

pub(super) fn current_print_preset_name(
    settings: &PrintLayoutSettings,
    presets: &[PrintSettingsPreset],
) -> String {
    presets
        .iter()
        .find(|preset| preset_settings_equal(settings, &preset.settings))
        .map(|preset| preset.name.clone())
        .unwrap_or_else(|| "User Preset".to_owned())
}

pub(super) fn default_print_preset_name(
    settings: &PrintLayoutSettings,
    presets: &[PrintSettingsPreset],
) -> String {
    let orientation = match settings.orientation {
        PrintOrientation::Automatic => "Portrait",
        PrintOrientation::Portrait => "Portrait",
        PrintOrientation::Landscape => "Landscape",
    };
    let base = format!(
        "{} {orientation}",
        settings.paper_size.label(settings.dimension_unit)
    );
    let mut number = 1_u32;
    loop {
        let candidate = format!("{base} {number}");
        if !presets
            .iter()
            .any(|preset| preset.name.eq_ignore_ascii_case(&candidate))
        {
            return candidate;
        }
        number = number.saturating_add(1);
    }
}

pub(super) fn normalize_orientation_for_image_count(
    settings: &mut PrintLayoutSettings,
    _image_count: usize,
) {
    // Keep deserializing the legacy Automatic value, but never select an
    // orientation from image metadata. The page orientation is always explicit.
    if settings.orientation == PrintOrientation::Automatic {
        settings.orientation = PrintOrientation::Portrait;
    }
}

pub(super) fn sanitize_print_layout_settings(settings: &mut PrintLayoutSettings) {
    settings.output_dpi = settings.output_dpi.clamp(72, 1200);
    settings.jpeg_quality = settings.jpeg_quality.clamp(1, 100);
    if let Some(legacy_mm) = settings.halftone_dot_size_mm_legacy.take() {
        if legacy_mm.is_finite() {
            settings.halftone_dot_pitch_dots =
                (legacy_mm.clamp(0.1, 3.0) * settings.output_dpi as f32 / 25.4)
                    .round()
                    .max(3.0) as u32;
        }
    }
    settings.halftone_dot_pitch_dots = settings.halftone_dot_pitch_dots.clamp(3, 128);
    settings.halftone_contrast = settings.halftone_contrast.clamp(0, 200);
    settings.brightness = settings.brightness.clamp(-100, 100);
    settings.contrast = settings.contrast.clamp(-100, 100);
    settings.columns = settings.columns.clamp(1, 8);
    settings.rows = settings.rows.clamp(1, 8);
    settings.margin_top_mm = settings.margin_top_mm.clamp(0.0, 50.0);
    settings.margin_right_mm = settings.margin_right_mm.clamp(0.0, 50.0);
    settings.margin_bottom_mm = settings.margin_bottom_mm.clamp(0.0, 50.0);
    settings.margin_left_mm = settings.margin_left_mm.clamp(0.0, 50.0);
    settings.gap_mm = settings.gap_mm.clamp(0.0, 20.0);
    settings.caption_size_pt = settings.caption_size_pt.clamp(5.0, 48.0);
    settings.fit_scale_adjustment_percent =
        settings.fit_scale_adjustment_percent.clamp(-25.0, 25.0);
    settings.masonry_count = settings.masonry_count.clamp(1, 8);
    settings.nesting_min_size_mm = settings.nesting_min_size_mm.clamp(1.0, 1000.0);
    settings.nesting_max_size_mm = settings.nesting_max_size_mm.clamp(1.0, 1000.0);
    settings.nesting_page_limit = settings.nesting_page_limit.min(10_000);
    settings.nesting_min_size_mm = settings
        .nesting_min_size_mm
        .min(settings.nesting_max_size_mm);

    if settings.paper_size.kind == PrintPaperKind::Custom {
        let (minimum, maximum) = if settings.paper_size.unit == CustomPaperUnit::Inches {
            (1.0, 39.37)
        } else {
            (25.0, 1000.0)
        };
        settings.paper_size.custom_width = settings.paper_size.custom_width.clamp(minimum, maximum);
        settings.paper_size.custom_height =
            settings.paper_size.custom_height.clamp(minimum, maximum);
    }

    for placement in &mut settings.image_placements {
        placement.ensure_physical_size_draft();
        placement.scale_percent = placement.scale_percent.clamp(25.0, 200.0);
        placement.position_x = placement.position_x.clamp(0.0, 100.0);
        placement.position_y = placement.position_y.clamp(0.0, 100.0);
        placement.brightness = placement.brightness.clamp(-100, 100);
        placement.contrast = placement.contrast.clamp(-100, 100);
        placement.physical_width_mm = placement.physical_width_mm.clamp(1.0, 1000.0);
        placement.physical_height_mm = placement.physical_height_mm.clamp(1.0, 1000.0);
        placement.draft_physical_width_mm = placement.draft_physical_width_mm.clamp(1.0, 1000.0);
        placement.draft_physical_height_mm = placement.draft_physical_height_mm.clamp(1.0, 1000.0);
    }
}

pub(super) fn selected_page_dimensions_mm(
    settings: &PrintLayoutSettings,
    landscape: bool,
) -> (f32, f32) {
    let (width, height) = settings.paper_size.dimensions_mm();
    if landscape {
        (height, width)
    } else {
        (width, height)
    }
}

pub(super) fn set_print_dimension_unit(
    settings: &mut PrintLayoutSettings,
    unit: PrintDimensionUnit,
) {
    if settings.dimension_unit == unit {
        return;
    }
    settings.dimension_unit = unit;
    synchronize_print_dimension_units(settings);
}

pub(super) fn synchronize_print_dimension_units(settings: &mut PrintLayoutSettings) {
    let unit = settings.dimension_unit;
    let (custom_width_mm, custom_height_mm) = if settings.paper_size.kind == PrintPaperKind::Custom
    {
        settings.paper_size.dimensions_mm()
    } else {
        // Preserve the saved custom size even while a standard paper preset is
        // selected, so changing units does not corrupt it for later use.
        let old_factor = if settings.paper_size.unit == CustomPaperUnit::Inches {
            25.4
        } else {
            1.0
        };
        (
            settings.paper_size.custom_width * old_factor,
            settings.paper_size.custom_height * old_factor,
        )
    };
    settings.paper_size.custom_width = unit.from_mm(custom_width_mm);
    settings.paper_size.custom_height = unit.from_mm(custom_height_mm);
    // Also persist the selected display unit for standard paper sizes. Their
    // physical dimensions ignore this field, but it restores the unit selector
    // the next time the print dialog is opened.
    settings.paper_size.unit = unit.paper_unit();
    for placement in &mut settings.image_placements {
        placement.physical_size_unit = unit;
    }
}

pub(super) fn print_gap_size_ui(ui: &mut egui::Ui, settings: &mut PrintLayoutSettings) {
    let unit = settings.dimension_unit;
    let mut value = unit.from_mm(settings.gap_mm);
    let response = ui.add(
        egui::Slider::new(&mut value, 0.0..=unit.from_mm(20.0))
            .text("Gap between photos")
            .suffix(format!(" {}", unit.label())),
    );
    if response.changed() {
        settings.gap_mm = unit.to_mm(value).clamp(0.0, 20.0);
    }
}

pub(super) fn print_nesting_size_ui(ui: &mut egui::Ui, settings: &mut PrintLayoutSettings) {
    if settings.actual_size {
        ui.label(
            egui::RichText::new("Actual Size uses source-pixel dimensions at the selected output DPI. Nesting minimum and maximum sizes do not override those dimensions; the printable page area remains the only size constraint.")
                .small()
                .weak(),
        );
        return;
    }

    let unit = settings.dimension_unit;
    let range = unit.from_mm(1.0)..=unit.from_mm(1000.0);
    ui.horizontal(|ui| {
        ui.label("Minimum size");
        let mut minimum = unit.from_mm(settings.nesting_min_size_mm);
        let response = ui.add(
            egui::DragValue::new(&mut minimum)
                .range(range.clone())
                .speed(if unit == PrintDimensionUnit::Inches {
                    0.01
                } else {
                    0.2
                })
                .suffix(format!(" {}", unit.label())),
        );
        if response.changed() {
            settings.nesting_min_size_mm = unit.to_mm(minimum).clamp(1.0, 1000.0);
        }

        ui.label("Maximum size");
        let mut maximum = unit.from_mm(settings.nesting_max_size_mm);
        let response = ui.add(
            egui::DragValue::new(&mut maximum)
                .range(range)
                .speed(if unit == PrintDimensionUnit::Inches {
                    0.01
                } else {
                    0.2
                })
                .suffix(format!(" {}", unit.label())),
        );
        if response.changed() {
            settings.nesting_max_size_mm = unit.to_mm(maximum).clamp(1.0, 1000.0);
        }
    });
    settings.nesting_min_size_mm = settings
        .nesting_min_size_mm
        .min(settings.nesting_max_size_mm);
    ui.label(
        egui::RichText::new("Limits apply to each photo's longest edge. The printable page area also caps the maximum. Explicit per-photo sizes are kept as targets; automatically sized photos may shrink toward the minimum to use leftover space.")
            .small()
            .weak(),
    );
}

pub(super) fn page_pixel_dimensions_at_dpi(
    settings: &PrintLayoutSettings,
    landscape: bool,
    dpi: f32,
) -> (u32, u32) {
    let (width_mm, height_mm) = selected_page_dimensions_mm(settings, landscape);
    (
        (width_mm / 25.4 * dpi).round().max(1.0) as u32,
        (height_mm / 25.4 * dpi).round().max(1.0) as u32,
    )
}
