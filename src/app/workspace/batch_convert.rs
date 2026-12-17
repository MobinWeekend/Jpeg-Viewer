//! Batch conversion for entries selected in the Masonry workspace.
//!
//! Decoding and encoding are performed by a configurable pool of workers,
//! with one image processed at a time by each worker. Output paths are reserved
//! before writing so concurrent jobs cannot choose the same destination.

use super::helpers::{entry_display_name, entry_parent, read_archive_entry};
use crate::app::edit::session::{EditOutputFormat, save_image_safely_with_quality};
use crate::imaging::core::{DecodeOptions, ImageFormat};
use crate::imaging::entry::ImageEntry;
use eframe::egui;
use image::RgbaImage;
use std::collections::HashSet;
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::sync::{Arc, Mutex};

const MAX_WORKER_THREADS: usize = 32;
const MAX_STORED_OUTPUT_PATHS: usize = 30;
const MAX_STORED_FAILURES: usize = 100;
const MAX_MESSAGES_PER_FRAME: usize = 128;
const CONVERSION_MESSAGE_CAPACITY: usize = 256;

fn default_worker_count() -> usize {
    std::thread::available_parallelism()
        .map(|count| count.get().min(4))
        .unwrap_or(2)
        .clamp(1, MAX_WORKER_THREADS)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum DestinationMode {
    SameDirectory,
    CustomFolder,
    SameDirectorySubfolder,
}

#[derive(Clone, Debug)]
enum BatchDestination {
    SameDirectory,
    CustomFolder(PathBuf),
    SameDirectorySubfolder(String),
}

#[derive(Clone, Debug)]
struct BatchConvertOptions {
    format: EditOutputFormat,
    jpeg_quality: u8,
    worker_threads: usize,
    max_width: Option<u32>,
    max_height: Option<u32>,
    destination: BatchDestination,
}

#[derive(Debug)]
enum BatchConvertMessage {
    WorkersStarted(usize),
    WorkerWarning(String),
    EntryFinished {
        name: String,
        result: Result<PathBuf, String>,
    },
    Finished,
}

/// Transient state for the Masonry Batch Convert window.
pub(crate) struct BatchConvertDialog {
    entries: Vec<ImageEntry>,
    included: HashSet<String>,
    format: EditOutputFormat,
    jpeg_quality: u8,
    worker_threads: usize,
    active_worker_threads: usize,
    limit_width: bool,
    max_width: u32,
    limit_height: bool,
    max_height: u32,
    destination_mode: DestinationMode,
    destination_folder: Option<PathBuf>,
    subfolder_name: String,
    receiver: Option<Receiver<BatchConvertMessage>>,
    running: bool,
    finished: bool,
    total: usize,
    progress: usize,
    successes: usize,
    failures_total: usize,
    outputs: Vec<PathBuf>,
    failures: Vec<(String, String)>,
    warnings: Vec<String>,
    validation_error: Option<String>,
}

impl BatchConvertDialog {
    fn new(entries: Vec<ImageEntry>) -> Self {
        let included = entries.iter().map(ImageEntry::get_id).collect();
        Self {
            entries,
            included,
            format: EditOutputFormat::Png,
            jpeg_quality: 92,
            worker_threads: default_worker_count(),
            active_worker_threads: 0,
            limit_width: false,
            max_width: 1920,
            limit_height: false,
            max_height: 1080,
            destination_mode: DestinationMode::SameDirectory,
            destination_folder: None,
            subfolder_name: "Converted".to_owned(),
            receiver: None,
            running: false,
            finished: false,
            total: 0,
            progress: 0,
            successes: 0,
            failures_total: 0,
            outputs: Vec::new(),
            failures: Vec::new(),
            warnings: Vec::new(),
            validation_error: None,
        }
    }

    fn options(&self) -> Result<BatchConvertOptions, String> {
        let destination = match self.destination_mode {
            DestinationMode::SameDirectory => BatchDestination::SameDirectory,
            DestinationMode::CustomFolder => BatchDestination::CustomFolder(
                self.destination_folder
                    .clone()
                    .ok_or_else(|| "Choose a target folder first.".to_owned())?,
            ),
            DestinationMode::SameDirectorySubfolder => {
                let name = self.subfolder_name.trim();
                let mut components = Path::new(name).components();
                let is_single_folder = !name.contains('/')
                    && !name.contains('\\')
                    && matches!(components.next(), Some(Component::Normal(_)))
                    && components.next().is_none();
                if !is_single_folder || name.is_empty() {
                    return Err("Enter a single subfolder name without path separators.".into());
                }
                BatchDestination::SameDirectorySubfolder(name.to_owned())
            }
        };
        Ok(BatchConvertOptions {
            format: self.format,
            jpeg_quality: self.jpeg_quality.clamp(1, 100),
            worker_threads: self.worker_threads.clamp(1, MAX_WORKER_THREADS),
            max_width: self.limit_width.then_some(self.max_width.max(1)),
            max_height: self.limit_height.then_some(self.max_height.max(1)),
            destination,
        })
    }
}

impl crate::app::types::ViewerApp {
    pub(super) fn open_batch_convert_dialog(&mut self, entries: Vec<ImageEntry>) {
        if entries.is_empty() {
            self.queue_status = Some("Select one or more images to convert.".into());
            return;
        }
        self.workspace.batch_convert_dialog = Some(BatchConvertDialog::new(entries));
    }

    /// Render and advance the asynchronous conversion window. Called with the
    /// other workspace dialogs so it remains usable after switching tabs.
    pub(crate) fn render_batch_convert_dialog(&mut self, ctx: &egui::Context) {
        let Some(dialog) = self.workspace.batch_convert_dialog.as_mut() else {
            return;
        };

        collect_batch_convert_messages(dialog);

        let escape_pressed = ctx.input(|input| input.key_pressed(egui::Key::Escape))
            && !ctx.egui_wants_keyboard_input();
        let mut open = true;
        let mut choose_folder = false;
        let mut start = false;
        let mut close = escape_pressed && !dialog.running;
        egui::Window::new("Batch Convert")
            .id(egui::Id::unique("masonry_batch_convert"))
            .collapsible(false)
            .resizable(true)
            .default_width(540.0)
            .default_height(630.0)
            .open(&mut open)
            .constrain_to(crate::app::ui::main_window_surface_rect(ctx))
            .max_size(crate::app::ui::main_window_surface_rect(ctx).size())
            .show(ctx, |ui| {
                ui.label(format!(
                    "{} selected image(s). Choose an output format and conversion options.",
                    dialog.included.len()
                ));
                ui.separator();
                ui.add_enabled_ui(!dialog.running, |ui| {
                    ui.strong("Images to convert");
                    egui::ScrollArea::vertical()
                        .id_salt("batch_convert_entries")
                        .max_height(170.0)
                        .show(ui, |ui| {
                            for entry in &dialog.entries {
                                let id = entry.get_id();
                                let mut include = dialog.included.contains(&id);
                                ui.horizontal(|row| {
                                    row.checkbox(&mut include, "");
                                    row.label(entry_display_name(entry));
                                });
                                if include {
                                    dialog.included.insert(id);
                                } else {
                                    dialog.included.remove(&id);
                                }
                            }
                        });

                    ui.separator();
                    ui.strong("Output format");
                    ui.horizontal(|ui| {
                        egui::ComboBox::from_id_salt("batch_convert_format")
                            .selected_text(dialog.format.label())
                            .show_ui(ui, |ui| {
                                for format in EditOutputFormat::ALL {
                                    ui.selectable_value(
                                        &mut dialog.format,
                                        format,
                                        format.label(),
                                    );
                                }
                            });
                        if dialog.format == EditOutputFormat::Jpeg {
                            ui.label("Quality");
                            ui.add(
                                egui::Slider::new(&mut dialog.jpeg_quality, 1..=100)
                                    .suffix("%")
                                    .show_value(true),
                            );
                        }
                    });
                    let format_note = match dialog.format {
                        EditOutputFormat::Jpeg => "JPEG uses lossy compression; quality controls the compression level.",
                        EditOutputFormat::Png => "Lossless PNG output; alpha is preserved.",
                        EditOutputFormat::WebP => "Lossless WebP output; alpha is preserved.",
                        EditOutputFormat::Tiff => "TIFF uses the encoder's default compression settings.",
                        EditOutputFormat::Bmp => "BMP is uncompressed; alpha support depends on the encoder.",
                        EditOutputFormat::Tga => "TGA uses the encoder's default settings.",
                        EditOutputFormat::Qoi => "Lossless QOI output; alpha is preserved.",
                    };
                    ui.label(egui::RichText::new(format_note).small().weak());

                    ui.separator();
                    ui.strong("Conversion performance");
                    ui.horizontal(|ui| {
                        ui.label("Worker threads");
                        ui.add(
                            egui::DragValue::new(&mut dialog.worker_threads)
                                .range(1..=MAX_WORKER_THREADS)
                                .suffix(" threads"),
                        )
                        .on_hover_text(
                            "Each worker converts one file at a time. More workers can improve throughput but use more memory.",
                        );
                    });
                    ui.label(
                        egui::RichText::new(
                            "Each thread decodes, resizes, and writes a separate image. The number of active workers is capped by the number of selected files.",
                        )
                        .small()
                        .weak(),
                    );

                    ui.separator();
                    ui.strong("Maximum dimensions");
                    ui.label(
                        "Enabled limits preserve the image aspect ratio and never enlarge smaller images.",
                    );
                    ui.horizontal(|ui| {
                        ui.checkbox(&mut dialog.limit_width, "Maximum width");
                        ui.add_enabled(
                            dialog.limit_width,
                            egui::DragValue::new(&mut dialog.max_width)
                                .range(1..=131_072)
                                .suffix(" px"),
                        );
                    });
                    ui.horizontal(|ui| {
                        ui.checkbox(&mut dialog.limit_height, "Maximum height");
                        ui.add_enabled(
                            dialog.limit_height,
                            egui::DragValue::new(&mut dialog.max_height)
                                .range(1..=131_072)
                                .suffix(" px"),
                        );
                    });

                    ui.separator();
                    ui.strong("Destination");
                    ui.radio_value(
                        &mut dialog.destination_mode,
                        DestinationMode::SameDirectory,
                        "Same directory as each source image",
                    );
                    ui.radio_value(
                        &mut dialog.destination_mode,
                        DestinationMode::CustomFolder,
                        "Target folder",
                    );
                    if dialog.destination_mode == DestinationMode::CustomFolder {
                        ui.horizontal(|ui| {
                            if crate::app::ui::button(ui, "Choose folder…").clicked() {
                                choose_folder = true;
                            }
                            ui.label(
                                dialog
                                    .destination_folder
                                    .as_ref()
                                    .map(|path| path.display().to_string())
                                    .unwrap_or_else(|| "No folder selected".to_owned()),
                            );
                        });
                    }
                    ui.radio_value(
                        &mut dialog.destination_mode,
                        DestinationMode::SameDirectorySubfolder,
                        "Same directory in a subfolder",
                    );
                    if dialog.destination_mode == DestinationMode::SameDirectorySubfolder {
                        ui.horizontal(|ui| {
                            ui.label("Subfolder");
                            ui.add(
                                egui::TextEdit::singleline(&mut dialog.subfolder_name)
                                    .desired_width(180.0),
                            );
                        });
                    }
                });

                ui.label(
                    egui::RichText::new(
                        "Existing files are never overwritten; name conflicts receive a numbered suffix. Archive entries are exported beside their containing archive. Animated images are converted using their first decoded frame.",
                    )
                    .small()
                    .weak(),
                );
                ui.separator();
                if let Some(error) = &dialog.validation_error {
                    ui.colored_label(ui.visuals().error_fg_color, error);
                }
                if dialog.running {
                    let fraction = if dialog.progress == 0 {
                        0.0
                    } else {
                        dialog.progress as f32 / dialog.total.max(1) as f32
                    };
                    ui.add(
                        egui::ProgressBar::new(fraction.clamp(0.0, 1.0))
                            .show_percentage()
                            .text(format!(
                                "{} / {}",
                                dialog.progress,
                                dialog.total
                            )),
                    );
                    if dialog.active_worker_threads > 0 {
                        let worker_label = if dialog.active_worker_threads == 1 {
                            "worker"
                        } else {
                            "workers"
                        };
                        ui.label(format!(
                            "Converting in the background with {} {worker_label}…",
                            dialog.active_worker_threads
                        ));
                    } else {
                        ui.label("Starting conversion workers…");
                    }
                    ctx.request_repaint_after(std::time::Duration::from_millis(100));
                } else if dialog.finished {
                    ui.label(format!(
                        "Finished: {} converted, {} failed.",
                        dialog.successes,
                        dialog.failures_total
                    ));
                    egui::ScrollArea::vertical()
                        .max_height(150.0)
                        .show(ui, |ui| {
                            for path in dialog.outputs.iter().take(30) {
                                ui.label(format!("Saved: {}", path.display()));
                            }
                            let additional_outputs =
                                dialog.successes.saturating_sub(dialog.outputs.len());
                            if additional_outputs > 0 {
                                ui.label(format!(
                                    "…and {additional_outputs} more converted file(s)."
                                ));
                            }
                            for warning in dialog.warnings.iter().take(10) {
                                ui.colored_label(
                                    ui.visuals().warn_fg_color,
                                    format!("Warning: {warning}"),
                                );
                            }
                            if dialog.warnings.len() > 10 {
                                ui.label(format!(
                                    "…and {} more warning(s).",
                                    dialog.warnings.len() - 10
                                ));
                            }
                            for (name, error) in dialog.failures.iter().take(30) {
                                ui.colored_label(
                                    ui.visuals().error_fg_color,
                                    format!("{name}: {error}"),
                                );
                            }
                            let shown_failures = dialog.failures.len().min(30);
                            let additional_failures =
                                dialog.failures_total.saturating_sub(shown_failures);
                            if additional_failures > 0 {
                                ui.label(format!(
                                    "…and {additional_failures} more failure(s)."
                                ));
                            }
                        });
                }

                ui.separator();
                ui.horizontal(|ui| {
                    if dialog.running {
                        ui.label("Please keep this window open until the batch finishes.");
                    } else if dialog.finished {
                        if crate::app::ui::button(ui, "Close").clicked() {
                            close = true;
                        }
                    } else {
                        let valid = !dialog.included.is_empty();
                        if ui
                            .add(crate::app::ui::AppButton::new("Convert").enabled(valid))
                            .clicked()
                        {
                            start = true;
                        }
                        if crate::app::ui::button(ui, "Cancel").clicked() {
                            close = true;
                        }
                    }
                });
            });

        if choose_folder {
            self.dialog_open = true;
            let selected_folder = rfd::FileDialog::new()
                .set_title("Choose batch conversion target folder")
                .pick_folder();
            self.dialog_open = false;
            if let Some(folder) = selected_folder
                && let Some(dialog) = self.workspace.batch_convert_dialog.as_mut()
            {
                dialog.destination_folder = Some(folder);
            }
        }

        if start {
            self.start_batch_convert();
        }
        if close
            || (!open
                && !self
                    .workspace
                    .batch_convert_dialog
                    .as_ref()
                    .is_some_and(|d| d.running))
        {
            self.workspace.batch_convert_dialog = None;
        }
    }

    fn start_batch_convert(&mut self) {
        let Some(dialog) = self.workspace.batch_convert_dialog.as_mut() else {
            return;
        };
        dialog.validation_error = None;
        let entries = dialog
            .entries
            .iter()
            .filter(|entry| dialog.included.contains(&entry.get_id()))
            .cloned()
            .collect::<Vec<_>>();
        if entries.is_empty() {
            dialog.validation_error = Some("Select at least one image to convert.".into());
            return;
        }
        let options = match dialog.options() {
            Ok(options) => options,
            Err(error) => {
                dialog.validation_error = Some(error);
                return;
            }
        };
        // Backpressure keeps very large batches from accumulating one result
        // message per file faster than the UI can consume them.
        let (sender, receiver) = mpsc::sync_channel(CONVERSION_MESSAGE_CAPACITY);
        dialog.receiver = Some(receiver);
        dialog.running = true;
        dialog.finished = false;
        dialog.total = entries.len();
        dialog.progress = 0;
        dialog.successes = 0;
        dialog.failures_total = 0;
        dialog.active_worker_threads = 0;
        dialog.outputs.clear();
        dialog.failures.clear();
        dialog.warnings.clear();

        let worker_count = options.worker_threads.min(entries.len()).max(1);
        let options = Arc::new(options);
        let entries = Arc::new(entries);
        let next_entry = Arc::new(AtomicUsize::new(0));
        let ready_workers = Arc::new(AtomicUsize::new(0));
        let workers_released = Arc::new(AtomicBool::new(false));
        let reserved_paths = Arc::new(Mutex::new(HashSet::<PathBuf>::new()));
        let worker = std::thread::Builder::new()
            .name("jpeg-viewer-batch-convert-coordinator".to_owned())
            .spawn(move || {
                let mut workers = Vec::with_capacity(worker_count);
                for worker_index in 0..worker_count {
                    let worker_entries = Arc::clone(&entries);
                    let worker_options = Arc::clone(&options);
                    let worker_next_entry = Arc::clone(&next_entry);
                    let worker_ready_workers = Arc::clone(&ready_workers);
                    let worker_start_gate = Arc::clone(&workers_released);
                    let worker_reserved_paths = Arc::clone(&reserved_paths);
                    let worker_sender = sender.clone();
                    let worker_name = format!("jpeg-viewer-convert-{}", worker_index + 1);
                    match std::thread::Builder::new().name(worker_name).spawn(move || {
                        // Decoder registries are kept worker-local so no assumptions
                        // about internal decoder thread-safety are required.
                        let registry = std::panic::catch_unwind(
                            std::panic::AssertUnwindSafe(|| crate::decoder::default_registry()),
                        );
                        // Wait until every successfully spawned worker has its
                        // registry ready, then release the whole pool together.
                        worker_ready_workers.fetch_add(1, Ordering::Release);
                        while !worker_start_gate.load(Ordering::Acquire) {
                            std::thread::yield_now();
                        }
                        loop {
                            let entry_index = worker_next_entry.fetch_add(1, Ordering::Relaxed);
                            let Some(entry) = worker_entries.get(entry_index) else {
                                break;
                            };
                            let (name, result) = std::panic::catch_unwind(
                                std::panic::AssertUnwindSafe(|| {
                                    let name = entry_display_name(entry);
                                    let result = match &registry {
                                        Ok(registry) => convert_one_entry(
                                            registry,
                                            entry,
                                            &worker_options,
                                            &worker_reserved_paths,
                                        ),
                                        Err(_) => Err(
                                            "Could not initialize the image decoder for this worker.".into(),
                                        ),
                                    };
                                    (name, result)
                                }),
                            )
                            .unwrap_or_else(|_| {
                                (
                                    format!("Image {}", entry_index + 1),
                                    Err("The conversion worker panicked while processing this image.".into()),
                                )
                            });
                            if worker_sender
                                .send(BatchConvertMessage::EntryFinished { name, result })
                                .is_err()
                            {
                                break;
                            }
                        }
                    }) {
                        Ok(handle) => workers.push(handle),
                        Err(error) => {
                            let _ = sender.send(BatchConvertMessage::WorkerWarning(format!(
                                "Could not start worker {}: {error}. Other workers will continue.",
                                worker_index + 1
                            )));
                        }
                    }
                }

                let started = workers.len();
                while ready_workers.load(Ordering::Acquire) < started {
                    std::thread::yield_now();
                }
                let _ = sender.send(BatchConvertMessage::WorkersStarted(started));
                workers_released.store(true, Ordering::Release);
                if started == 0 {
                    for entry in entries.iter() {
                        let _ = sender.send(BatchConvertMessage::EntryFinished {
                            name: entry_display_name(entry),
                            result: Err("No conversion worker could be started.".into()),
                        });
                    }
                }
                for handle in workers {
                    if handle.join().is_err() {
                        let _ = sender.send(BatchConvertMessage::WorkerWarning(
                            "A conversion worker stopped unexpectedly; other workers continued.".into(),
                        ));
                    }
                }
                let _ = sender.send(BatchConvertMessage::Finished);
            });
        if let Err(error) = worker {
            dialog.receiver = None;
            dialog.running = false;
            dialog.finished = true;
            dialog.failures_total = dialog.failures_total.saturating_add(1);
            dialog.failures.push((
                "Batch conversion".into(),
                format!("Could not start background worker: {error}"),
            ));
        }
    }
}

fn collect_batch_convert_messages(dialog: &mut BatchConvertDialog) {
    let Some(receiver) = dialog.receiver.take() else {
        return;
    };
    let mut processed_messages = 0_usize;
    loop {
        if processed_messages >= MAX_MESSAGES_PER_FRAME {
            dialog.receiver = Some(receiver);
            return;
        }
        match receiver.try_recv() {
            Ok(message) => {
                processed_messages = processed_messages.saturating_add(1);
                match message {
                    BatchConvertMessage::WorkersStarted(count) => {
                        dialog.active_worker_threads = count;
                    }
                    BatchConvertMessage::WorkerWarning(warning) => {
                        dialog.warnings.push(warning);
                    }
                    BatchConvertMessage::EntryFinished { name, result } => {
                        dialog.progress = dialog.progress.saturating_add(1);
                        match result {
                            Ok(path) => {
                                dialog.successes = dialog.successes.saturating_add(1);
                                if dialog.outputs.len() < MAX_STORED_OUTPUT_PATHS {
                                    dialog.outputs.push(path);
                                }
                            }
                            Err(error) => {
                                dialog.failures_total = dialog.failures_total.saturating_add(1);
                                if dialog.failures.len() < MAX_STORED_FAILURES {
                                    dialog.failures.push((name, error));
                                }
                            }
                        }
                    }
                    BatchConvertMessage::Finished => {
                        dialog.running = false;
                        dialog.finished = true;
                        return;
                    }
                }
            }
            Err(TryRecvError::Empty) => {
                dialog.receiver = Some(receiver);
                return;
            }
            Err(TryRecvError::Disconnected) => {
                dialog.running = false;
                dialog.finished = true;
                dialog.failures_total = dialog.failures_total.saturating_add(1);
                if dialog.failures.len() < MAX_STORED_FAILURES {
                    dialog.failures.push((
                        "Batch conversion".into(),
                        "The conversion worker stopped unexpectedly.".into(),
                    ));
                }
                return;
            }
        }
    }
}

fn convert_one_entry(
    registry: &crate::decoder::DecoderRegistry,
    entry: &ImageEntry,
    options: &BatchConvertOptions,
    reserved_paths: &Mutex<HashSet<PathBuf>>,
) -> Result<PathBuf, String> {
    let bytes =
        read_archive_entry(entry).map_err(|error| format!("Could not read source: {error}"))?;
    let detected_format = crate::decoder::format_detection::detect_format(bytes.as_slice())
        .or_else(|| {
            let name = entry_display_name(entry);
            Path::new(&name)
                .extension()
                .and_then(|extension| extension.to_str())
                .and_then(ImageFormat::from_extension)
        })
        .ok_or_else(|| "Could not identify the source image format.".to_owned())?;
    let decoded = registry
        .decode(bytes.as_slice(), detected_format, &DecodeOptions)
        .map_err(|error| format!("Could not decode source image: {error}"))?;
    let rgba = RgbaImage::from_raw(decoded.width, decoded.height, decoded.data)
        .ok_or_else(|| "The decoder returned an invalid RGBA pixel buffer.".to_owned())?;

    let (converted_image, limited) =
        resize_with_maximum_dimensions(rgba, options.max_width, options.max_height);
    let output_directory = destination_directory(entry, &options.destination)?;
    std::fs::create_dir_all(&output_directory)
        .map_err(|error| format!("Could not create output folder: {error}"))?;

    let (output_path, reservation_key) = reserve_unique_conversion_path(
        &output_directory,
        entry,
        options.format,
        limited.then_some((converted_image.width(), converted_image.height())),
        reserved_paths,
    )?;
    let save_result =
        save_image_safely_with_quality(&converted_image, &output_path, false, options.jpeg_quality);
    // Once the file is written, its existence protects the name. On failure,
    // release the reservation so a later job can retry the same candidate.
    if let Ok(mut reserved) = reserved_paths.lock() {
        reserved.remove(&reservation_key);
    }
    save_result.map_err(|error| format!("Could not save converted image: {error}"))?;
    Ok(output_path)
}

fn destination_directory(
    entry: &ImageEntry,
    destination: &BatchDestination,
) -> Result<PathBuf, String> {
    match destination {
        BatchDestination::SameDirectory => Ok(source_parent(entry)),
        BatchDestination::CustomFolder(path) => {
            if path.as_os_str().is_empty() {
                Err("The target folder path is empty.".into())
            } else {
                Ok(path.clone())
            }
        }
        BatchDestination::SameDirectorySubfolder(name) => Ok(source_parent(entry).join(name)),
    }
}

fn source_parent(entry: &ImageEntry) -> PathBuf {
    entry_parent(entry)
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or_else(|| PathBuf::from("."))
}

fn resize_with_maximum_dimensions(
    image: RgbaImage,
    max_width: Option<u32>,
    max_height: Option<u32>,
) -> (RgbaImage, bool) {
    let width = image.width();
    let height = image.height();
    if width == 0 || height == 0 {
        return (image, false);
    }
    let mut scale = 1.0_f64;
    if let Some(max_width) = max_width {
        scale = scale.min(max_width.max(1) as f64 / width as f64);
    }
    if let Some(max_height) = max_height {
        scale = scale.min(max_height.max(1) as f64 / height as f64);
    }
    if !scale.is_finite() || scale >= 1.0 {
        return (image, false);
    }
    let output_width = ((width as f64 * scale).floor() as u32).max(1);
    let output_height = ((height as f64 * scale).floor() as u32).max(1);
    let resized = image::imageops::resize(
        &image,
        output_width,
        output_height,
        image::imageops::FilterType::Lanczos3,
    );
    (resized, true)
}

fn reserve_unique_conversion_path(
    directory: &Path,
    entry: &ImageEntry,
    format: EditOutputFormat,
    limited_dimensions: Option<(u32, u32)>,
    reserved_paths: &Mutex<HashSet<PathBuf>>,
) -> Result<(PathBuf, PathBuf), String> {
    let source_name = entry_display_name(entry);
    let source_stem = Path::new(&source_name)
        .file_stem()
        .and_then(|stem| stem.to_str())
        .unwrap_or("image");
    let source_stem = safe_output_stem(source_stem);
    let extension = format.extension();
    let limit_suffix = limited_dimensions
        .map(|(width, height)| format!("_limited-{width}x{height}"))
        .unwrap_or_default();
    let conversion_suffix = format!("_to{extension}{limit_suffix}");

    for index in 1_u32..=100_000 {
        let disambiguator = if index == 1 {
            String::new()
        } else {
            format!(" ({index})")
        };
        let filename = format!("{source_stem}{disambiguator}{conversion_suffix}.{extension}");
        let candidate = directory.join(filename);
        if candidate.exists() {
            continue;
        }
        let key = conversion_reservation_key(&candidate);
        let mut reserved = reserved_paths.lock().map_err(|_| {
            "Could not reserve an output filename because the reservation lock was poisoned."
                .to_owned()
        })?;
        if reserved.contains(&key) || candidate.exists() {
            continue;
        }
        reserved.insert(key.clone());
        // Recheck after inserting to reduce the chance of colliding with an
        // external process that created the same path concurrently.
        if candidate.exists() {
            reserved.remove(&key);
            continue;
        }
        return Ok((candidate, key));
    }
    Err("Could not find an unused output filename after 100,000 attempts.".into())
}

fn conversion_reservation_key(path: &Path) -> PathBuf {
    #[cfg(any(windows, target_os = "macos"))]
    {
        // Windows and the default macOS filesystem configuration are usually
        // case-insensitive. Normalize keys so differently-cased names cannot
        // reserve the same destination twice on those platforms.
        PathBuf::from(path.to_string_lossy().to_lowercase())
    }
    #[cfg(not(any(windows, target_os = "macos")))]
    {
        path.to_path_buf()
    }
}

/// Archive members can contain names that are legal inside an archive but
/// invalid on the host filesystem (notably Windows reserved characters and
/// device names). Keep generated output names portable without changing the
/// source entry's displayed name.
fn safe_output_stem(stem: &str) -> String {
    let mut safe = stem
        .chars()
        .map(|character| {
            if character.is_control()
                || matches!(
                    character,
                    '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*'
                )
            {
                '_'
            } else {
                character
            }
        })
        .collect::<String>();
    safe = safe
        .trim()
        .trim_end_matches(|character| character == ' ' || character == '.')
        .to_owned();

    let device_name = safe
        .split('.')
        .next()
        .unwrap_or_default()
        .to_ascii_uppercase();
    let is_reserved_device = matches!(device_name.as_str(), "CON" | "PRN" | "AUX" | "NUL")
        || (device_name.len() == 4
            && (device_name.starts_with("COM") || device_name.starts_with("LPT"))
            && device_name.as_bytes()[3].is_ascii_digit()
            && device_name.as_bytes()[3] != b'0');

    if safe.is_empty() || is_reserved_device {
        "image".to_owned()
    } else {
        safe
    }
}

#[cfg(test)]
mod tests {
    use super::{reserve_unique_conversion_path, resize_with_maximum_dimensions};
    use crate::app::edit::session::EditOutputFormat;
    use crate::imaging::entry::ImageEntry;
    use image::{Rgba, RgbaImage};
    use std::collections::HashSet;
    use std::sync::{Arc, Barrier, Mutex};

    #[test]
    fn max_width_preserves_aspect_ratio_and_never_upscales() {
        let image = RgbaImage::from_pixel(4000, 2000, Rgba([10, 20, 30, 255]));
        let (resized, limited) = resize_with_maximum_dimensions(image, Some(1000), None);
        assert!(limited);
        assert_eq!((resized.width(), resized.height()), (1000, 500));
    }

    #[test]
    fn max_height_and_width_use_the_tighter_bound() {
        let image = RgbaImage::from_pixel(4000, 2000, Rgba([10, 20, 30, 255]));
        let (resized, limited) = resize_with_maximum_dimensions(image, Some(2000), Some(500));
        assert!(limited);
        assert_eq!((resized.width(), resized.height()), (1000, 500));
    }

    #[test]
    fn limits_do_not_enlarge_small_images() {
        let image = RgbaImage::from_pixel(320, 200, Rgba([10, 20, 30, 255]));
        let (resized, limited) = resize_with_maximum_dimensions(image, Some(1920), Some(1080));
        assert!(!limited);
        assert_eq!((resized.width(), resized.height()), (320, 200));
    }

    #[test]
    fn conversion_name_contains_format_and_actual_limited_resolution() {
        let unique = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let directory = std::env::temp_dir().join(format!(
            "jpeg-viewer-batch-convert-name-{}-{unique}",
            std::process::id()
        ));
        std::fs::create_dir_all(&directory).unwrap();

        let entry = ImageEntry::File("portrait.jpeg".into());
        let reserved = Mutex::new(HashSet::new());
        let (path, _reservation_key) = reserve_unique_conversion_path(
            &directory,
            &entry,
            EditOutputFormat::Png,
            Some((1000, 1500)),
            &reserved,
        )
        .unwrap();
        assert_eq!(
            path.file_name().unwrap().to_string_lossy().into_owned(),
            "portrait_topng_limited-1000x1500.png"
        );
        std::fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn generated_names_sanitize_archive_names_for_windows_filesystems() {
        assert_eq!(super::safe_output_stem("portrait:raw?"), "portrait_raw_");
        assert_eq!(super::safe_output_stem("CON"), "image");
        assert_eq!(super::safe_output_stem("trailing. "), "trailing");
    }

    #[test]
    fn existing_output_names_receive_a_numbered_suffix() {
        let unique = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let directory = std::env::temp_dir().join(format!(
            "jpeg-viewer-batch-convert-existing-{}-{unique}",
            std::process::id()
        ));
        std::fs::create_dir_all(&directory).unwrap();
        std::fs::write(directory.join("portrait_topng.png"), b"existing").unwrap();

        let entry = ImageEntry::File("portrait.jpeg".into());
        let reserved = Mutex::new(HashSet::new());
        let (path, _reservation_key) = reserve_unique_conversion_path(
            &directory,
            &entry,
            EditOutputFormat::Png,
            None,
            &reserved,
        )
        .unwrap();
        assert_eq!(
            path.file_name().unwrap().to_string_lossy(),
            "portrait (2)_topng.png"
        );
        std::fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn concurrent_jobs_reserve_distinct_output_paths() {
        let unique = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let directory = std::env::temp_dir().join(format!(
            "jpeg-viewer-batch-convert-concurrent-{}-{unique}",
            std::process::id()
        ));
        std::fs::create_dir_all(&directory).unwrap();

        let reservations = Arc::new(Mutex::new(HashSet::new()));
        let barrier = Arc::new(Barrier::new(12));
        let mut workers = Vec::new();
        for _ in 0..12 {
            let reservations = Arc::clone(&reservations);
            let barrier = Arc::clone(&barrier);
            let directory = directory.clone();
            workers.push(std::thread::spawn(move || {
                let entry = ImageEntry::File("portrait.jpeg".into());
                barrier.wait();
                reserve_unique_conversion_path(
                    &directory,
                    &entry,
                    EditOutputFormat::Png,
                    None,
                    &reservations,
                )
                .unwrap()
                .0
            }));
        }
        let mut paths = workers
            .into_iter()
            .map(|worker| worker.join().unwrap())
            .collect::<Vec<_>>();
        paths.sort();
        paths.dedup();
        assert_eq!(paths.len(), 12, "each concurrent job needs a unique path");
        std::fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn default_worker_count_is_bounded_and_nonzero() {
        let count = super::default_worker_count();
        assert!((1..=super::MAX_WORKER_THREADS).contains(&count));
    }
}
