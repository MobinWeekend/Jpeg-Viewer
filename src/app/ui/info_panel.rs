//! Photos-style "Info" tab for the file sidebar.
use crate::app::exif_edit::{self, Kind};
use crate::app::image_metadata::{FileMetadata, MetadataCategory, MetadataEntry};
use crate::app::types::ViewerApp;
use crate::imaging::core::ImageFormat;
use crate::imaging::entry::ImageEntry;
use crate::ui_theme::scaled_text_size;
use chrono::{DateTime, Local, NaiveDateTime};
use eframe::egui;
use std::path::{Path, PathBuf};

const HEADING_SIZE: f32 = 13.5;
const BODY_SIZE: f32 = 13.0;
const SECTION_GAP: f32 = 16.0;
const HISTOGRAM_HEIGHT: f32 = 118.0;
const EXIF_DATE: &str = "%Y-%m-%d %H:%M:%S";

/// State of the "Edit tags" dialog, kept in egui's temporary memory.
#[derive(Clone)]
struct TagEdit {
    path: PathBuf,
    original: Vec<String>,
    drafts: Vec<String>,
    /// Field to focus when the dialog first appears.
    focus: Option<usize>,
    error: Option<String>,
}

fn tag_edit_id() -> egui::Id {
    egui::Id::unique("info_panel_tag_edit")
}

/// Set by a row's pencil, then picked up after the panel has been drawn.
fn tag_request_id() -> egui::Id {
    egui::Id::unique("info_panel_tag_request")
}

fn search_id() -> egui::Id {
    egui::Id::unique("info_panel_search")
}

fn expanded_id() -> egui::Id {
    egui::Id::unique("info_panel_expanded")
}

impl ViewerApp {
    pub(crate) fn render_info_sidebar(&mut self, ui: &mut egui::Ui) {
        let Some(metadata) = self.file_metadata.clone() else {
            ui.label("Image information is not available yet.");
            return;
        };

        egui::ScrollArea::vertical()
            .id_salt("info_panel_scroll")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                // Leave room for the scroll bar beside the pencils.
                let width = (ui.available_width() - 10.0).max(1.0);
                ui.set_max_width(width);
                self.info_file_name(ui, &metadata);
                self.info_visibility(ui);
                let editable = self.info_tag_path(&metadata).is_some();
                if editable {
                    if crate::app::ui::button(ui, "Edit tags…")
                        .on_hover_text("Change description, author, date, location and camera tags")
                        .clicked()
                    {
                        request_tag_edit(ui.ctx(), "Description");
                    }
                    ui.add_space(SECTION_GAP);
                }
                self.info_date(ui, &metadata);
                info_size(ui, &metadata);
                info_device(ui, &metadata);
                self.info_location(ui, &metadata);
                info_histogram(ui, &metadata);
                info_additional(ui, &metadata, editable);
            });

        if let Some(label) = ui
            .ctx()
            .data_mut(|data| data.remove_temp::<&'static str>(tag_request_id()))
        {
            self.open_tag_editor(ui.ctx(), &metadata, label);
        }
        self.info_tag_dialog(ui.ctx());
    }

    /// Filesystem path of the current entry (the archive for archive members).
    fn info_current_path(&self) -> Option<(PathBuf, bool)> {
        self.image_entries
            .get(self.current_index)
            .map(|entry| match entry {
                ImageEntry::File(path) => (path.clone(), true),
                ImageEntry::Zip(item) => (item.archive_path.clone(), false),
                ImageEntry::S7z(item) => (item.archive_path.clone(), false),
                ImageEntry::Rar(item) => (item.archive_path.clone(), false),
            })
    }

    fn info_file_name(&mut self, ui: &mut egui::Ui, metadata: &FileMetadata) {
        let Some(name) = &metadata.name else { return };
        let renameable = self
            .info_current_path()
            .filter(|(_, is_file)| *is_file)
            .map(|(path, _)| path);
        let clicked = editable_section(
            ui,
            "File name",
            std::slice::from_ref(name),
            renameable.as_ref().map(|_| "Rename file"),
        );
        if clicked && let Some(path) = renameable {
            self.begin_rename(&path);
        }
        if metadata.mismatch {
            let current = metadata.current_extension.as_deref().unwrap_or("(none)");
            ui.label(
                text(
                    ui,
                    &format!("⚠ Extension '{current}' does not match the detected format"),
                    11.0,
                )
                .color(ui.visuals().warn_fg_color),
            );
        }
    }

    /// Says why an explicitly opened file is left out of folder listings.
    fn info_visibility(&self, ui: &mut egui::Ui) {
        // Archive members inherit the archive file's visibility reasons, even
        // though the archive itself is not a renameable image file.
        let Some((path, _)) = self.info_current_path() else {
            return;
        };
        let reasons = crate::imaging::visibility::path_reasons(&path);
        if reasons.is_empty() {
            return;
        }
        heading(ui, "Excluded by visibility rules");
        for reason in reasons {
            body(ui, &reason.to_string());
        }
        ui.add_space(SECTION_GAP);
    }

    fn info_date(&mut self, ui: &mut egui::Ui, metadata: &FileMetadata) {
        let taken = exif_value(metadata, "Date Taken");
        let parsed = taken
            .as_deref()
            .and_then(|value| NaiveDateTime::parse_from_str(value, EXIF_DATE).ok());
        let lines = if let Some(date) = parsed {
            vec![
                date.format("%B %-d, %Y").to_string(),
                date.format("%-I:%M %p").to_string(),
            ]
        } else if let Some((_, modified)) = metadata.source_stamp {
            let date: DateTime<Local> = modified.into();
            vec![
                date.format("%B %-d, %Y").to_string(),
                format!("{} (file modified)", date.format("%-I:%M %p")),
            ]
        } else {
            return;
        };

        let editable = self.info_tag_path(metadata).is_some();
        if editable_section(
            ui,
            "Date and time",
            &lines,
            editable.then_some("Edit date taken"),
        ) {
            request_tag_edit(ui.ctx(), "Date taken");
        }
    }

    /// The current file, when its format supports tag editing.
    fn info_tag_path(&self, metadata: &FileMetadata) -> Option<PathBuf> {
        let (path, is_file) = self.info_current_path()?;
        let supported = match metadata.format? {
            ImageFormat::Jpeg | ImageFormat::Png => true,
            // Many camera RAW files are TIFF inside; never rewrite those.
            ImageFormat::Tiff => path
                .extension()
                .and_then(|extension| extension.to_str())
                .is_some_and(|extension| {
                    extension.eq_ignore_ascii_case("tif") || extension.eq_ignore_ascii_case("tiff")
                }),
            _ => false,
        };
        (is_file && supported).then_some(path)
    }

    fn open_tag_editor(&mut self, ctx: &egui::Context, metadata: &FileMetadata, label: &str) {
        let Some(path) = self.info_tag_path(metadata) else {
            return;
        };
        let values = std::fs::read(&path)
            .map_err(|error| error.to_string())
            .and_then(|bytes| exif_edit::read_fields(&bytes));
        match values {
            Ok(values) => {
                let state = TagEdit {
                    path,
                    original: values.clone(),
                    drafts: values,
                    focus: exif_edit::FIELDS
                        .iter()
                        .position(|field| field.label == label),
                    error: None,
                };
                ctx.data_mut(|data| data.insert_temp(tag_edit_id(), state));
            }
            Err(error) => crate::app::ui::notify(format!("Cannot edit tags: {error}")),
        }
    }

    fn info_tag_dialog(&mut self, ctx: &egui::Context) {
        let Some(mut state) = ctx.data(|data| data.get_temp::<TagEdit>(tag_edit_id())) else {
            return;
        };
        let mut save = false;
        let mut cancel = ctx.input(|input| input.key_pressed(egui::Key::Escape));
        let height = (ctx.content_rect().height() - 190.0).max(120.0);
        egui::Window::new("Edit tags")
            .id(egui::Id::unique("info_panel_tag_window"))
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
            .constrain_to(crate::app::ui::main_window_surface_rect(ctx))
            .show(ctx, |ui| {
                ui.set_width((ctx.content_rect().width() - 40.0).clamp(260.0, 460.0));
                ui.label(
                    state
                        .path
                        .file_name()
                        .unwrap_or_default()
                        .to_string_lossy()
                        .into_owned(),
                );
                ui.small("Clear a box to remove that tag. The picture itself is not re-encoded.");
                ui.separator();
                egui::ScrollArea::vertical()
                    .max_height(height)
                    .show(ui, |ui| {
                        for (index, field) in exif_edit::FIELDS.iter().enumerate() {
                            ui.horizontal(|ui| {
                                ui.allocate_ui_with_layout(
                                    egui::vec2(160.0, 20.0),
                                    egui::Layout::left_to_right(egui::Align::Center),
                                    |ui| {
                                        ui.set_width(160.0);
                                        if state.drafts[index] == state.original[index] {
                                            ui.label(field.label);
                                        } else {
                                            ui.strong(format!("{} •", field.label));
                                        }
                                    },
                                );
                                let hint = match field.kind {
                                    Kind::DateTime => "YYYY-MM-DD HH:MM:SS",
                                    Kind::Location => "latitude, longitude",
                                    Kind::Number => "e.g. 2.8 or 1/250",
                                    Kind::Integer => "whole number",
                                    Kind::Text | Kind::Comment => "not set",
                                };
                                let response = ui.add(
                                    egui::TextEdit::singleline(&mut state.drafts[index])
                                        .hint_text(hint)
                                        .desired_width(f32::INFINITY),
                                );
                                if state.focus == Some(index) {
                                    response.request_focus();
                                    response.scroll_to_me(Some(egui::Align::Center));
                                    state.focus = None;
                                }
                            });
                        }
                    });
                if let Some(error) = &state.error {
                    ui.colored_label(ui.visuals().error_fg_color, error);
                }
                ui.separator();
                ui.horizontal(|ui| {
                    ui.add_enabled_ui(state.drafts != state.original, |ui| {
                        save = crate::app::ui::button(ui, "Save tags").clicked();
                    });
                    cancel |= crate::app::ui::button(ui, "Cancel").clicked();
                });
            });

        if save {
            let changes: Vec<_> = exif_edit::FIELDS
                .iter()
                .zip(state.drafts.iter().zip(&state.original))
                .filter(|(_, (draft, original))| draft != original)
                .map(|(field, (draft, _))| (field, draft.as_str()))
                .collect();
            match exif_edit::save(&state.path, &changes) {
                Ok(()) => {
                    self.refresh_after_tag_edit(&state.path);
                    crate::app::ui::notify("Tags saved.");
                    cancel = true;
                }
                Err(error) => state.error = Some(format!("Could not save: {error}")),
            }
        }

        ctx.data_mut(|data| {
            if cancel {
                data.remove::<TagEdit>(tag_edit_id());
            } else {
                data.insert_temp(tag_edit_id(), state);
            }
        });
        ctx.request_repaint();
    }

    /// Reload metadata after the file on disk was rewritten.
    fn refresh_after_tag_edit(&mut self, path: &Path) {
        if let Ok(file) = std::fs::metadata(path) {
            crate::imaging::source_info::refresh_from_metadata(path, &file);
        }
        let entry = self
            .image_entries
            .get(self.current_index)
            .filter(|entry| matches!(entry, ImageEntry::File(current) if current == path))
            .cloned();
        if let Some(entry) = entry
            && let Ok(bytes) = std::fs::read(path)
        {
            let mut metadata = Self::build_file_metadata_from_bytes(&entry, Some(&bytes));
            // These come from the decoded pixels, which did not change.
            if let Some(old) = self.file_metadata.take() {
                metadata.histogram = old.histogram;
                metadata.animated = old.animated;
                metadata.frame_count = old.frame_count;
                metadata.mismatch = old.mismatch;
            }
            self.file_metadata = Some(metadata);
        }
        crate::app::workspace::tag_index::forget(path);
        // Cached entries still hold the old metadata.
        self.image_cache.clear();
        self.cancel_all_preload_tasks();
        self.preload_generation = self.preload_generation.wrapping_add(1);
        self.preloading_indices.clear();
    }

    fn info_location(&mut self, ui: &mut egui::Ui, metadata: &FileMetadata) {
        let link_color = crate::ui_theme::main_accent_color(ui.ctx());
        if let Some(coordinates) = exif_value(metadata, "GPS") {
            heading(ui, "Location");
            body(ui, &coordinates);
            if let Some(url) = map_url(&coordinates) {
                ui.hyperlink_to(
                    text(ui, "Open in OpenStreetMap", BODY_SIZE).color(link_color),
                    url,
                );
            }
            ui.add_space(SECTION_GAP);
        }
        let Some(source) = &metadata.source else {
            return;
        };
        let link = ui
            .add(
                egui::Label::new(text(ui, source, BODY_SIZE).color(link_color))
                    .wrap()
                    .sense(egui::Sense::click()),
            )
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .on_hover_text("Open folder");
        if link.clicked()
            && let Some((path, _)) = self.info_current_path()
            && let Some(folder) = path.parent()
            && let Err(error) = open::that(folder)
        {
            self.queue_status = Some(format!("Could not open folder: {error}"));
        }
        ui.add_space(SECTION_GAP);
    }
}

fn request_tag_edit(ctx: &egui::Context, label: &'static str) {
    ctx.data_mut(|data| data.insert_temp(tag_request_id(), label));
    ctx.request_repaint();
}

fn text(ui: &egui::Ui, value: &str, size: f32) -> egui::RichText {
    egui::RichText::new(value).size(scaled_text_size(ui.ctx(), size))
}

fn heading(ui: &mut egui::Ui, title: &str) {
    ui.label(text(ui, title, HEADING_SIZE).strong());
    ui.add_space(3.0);
}

fn body(ui: &mut egui::Ui, value: &str) {
    ui.add(egui::Label::new(text(ui, value, BODY_SIZE)).wrap());
}

/// Lay out `content` with an optional pencil button at the right edge, and
/// return whether it was clicked.
///
/// The button is placed first so the content gets exactly the space left over.
/// Its width depends on the theme and text scale; reserving a fixed column made
/// rows overflow and the resizable sidebar grow a little on every frame.
fn with_pencil(
    ui: &mut egui::Ui,
    edit_label: Option<&str>,
    content: impl FnOnce(&mut egui::Ui),
) -> bool {
    let mut clicked = false;
    ui.allocate_ui_with_layout(
        egui::vec2(ui.available_width(), 0.0),
        egui::Layout::right_to_left(egui::Align::Min),
        |ui| {
            if let Some(label) = edit_label {
                clicked = crate::app::ui::small_icon_button(
                    ui,
                    crate::app::ui::SvgIcon::ContextRename,
                    label,
                )
                .on_hover_text(label)
                .clicked();
            }
            let width = ui.available_width().max(1.0);
            ui.allocate_ui_with_layout(
                egui::vec2(width, 0.0),
                egui::Layout::top_down(egui::Align::Min),
                |ui| {
                    ui.set_width(width);
                    content(ui);
                },
            );
        },
    );
    clicked
}

/// Heading and lines, with an optional pencil button on the right.
fn editable_section(
    ui: &mut egui::Ui,
    title: &str,
    lines: &[String],
    edit_label: Option<&str>,
) -> bool {
    let clicked = with_pencil(ui, edit_label, |ui| {
        heading(ui, title);
        for line in lines {
            body(ui, line);
        }
    });
    ui.add_space(SECTION_GAP);
    clicked
}

/// Look up an EXIF value, removing the quotes the parser puts around text.
fn exif_value(metadata: &FileMetadata, name: &str) -> Option<String> {
    metadata
        .exif
        .iter()
        .find(|entry| entry.name == name)
        .map(|entry| unquote(&entry.value))
        .filter(|value| !value.is_empty())
}

fn unquote(value: &str) -> String {
    value
        .split(',')
        .map(|part| part.trim().trim_matches('"').trim())
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join(", ")
}

fn info_size(ui: &mut egui::Ui, metadata: &FileMetadata) {
    heading(ui, "Size info");
    if let Some((width, height)) = metadata.dimensions {
        body(ui, &format!("{width} x {height}"));
    }
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = 12.0;
        if let Some(size) = metadata.file_size {
            body(ui, &crate::app::ui::helpers::format_file_size(size));
        }
        if let Some((x, _)) = metadata.dpi {
            // Resolution may be stored per centimetre.
            let per_cm = exif_value(metadata, "ResolutionUnit").is_some_and(|unit| unit == "cm");
            let dpi = if per_cm { x * 2.54 } else { x };
            body(ui, &format!("{dpi:.0} dpi"));
        }
        if let Some(bits) = bits_per_pixel(metadata) {
            body(ui, &format!("{bits} bit"));
        }
    });
    ui.add_space(SECTION_GAP);
}

fn bits_per_pixel(metadata: &FileMetadata) -> Option<u32> {
    let channels = match metadata.decoded_color.as_deref()? {
        "Grayscale" => 1,
        "Grayscale + Alpha" => 2,
        "RGB" | "RGB float" => 3,
        "RGBA" | "RGBA float" => 4,
        _ => return None,
    };
    let depth = metadata.decoded_bit_depth.as_deref()?;
    let depth: u32 = depth.split('-').next()?.parse().ok()?;
    Some(channels * depth)
}

fn info_device(ui: &mut egui::Ui, metadata: &FileMetadata) {
    let camera: Vec<String> = [
        exif_value(metadata, "Model"),
        exif_value(metadata, "Focal Length").map(unbroken),
        exif_value(metadata, "Aperture").map(|value| value.replacen("f/", "ƒ/", 1)),
    ]
    .into_iter()
    .flatten()
    .collect();
    let exposure: Vec<String> = [
        exif_value(metadata, "Shutter Speed")
            .map(seconds)
            .map(unbroken),
        exif_value(metadata, "ISO").map(|value| unbroken(format!("ISO {value}"))),
        exif_value(metadata, "Exposure Bias").map(|value| unbroken(exposure_bias(&value))),
    ]
    .into_iter()
    .flatten()
    .collect();
    let flash = exif_value(metadata, "Flash").map(|value| describe_flash(&value));
    if camera.is_empty() && exposure.is_empty() && flash.is_none() {
        return;
    }

    heading(ui, "Device info");
    for row in [camera, exposure] {
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = 16.0;
            for item in &row {
                body(ui, item);
            }
        });
    }
    if let Some(flash) = flash {
        body(ui, &flash);
    }
    ui.add_space(SECTION_GAP);
}

/// Keeps a value and its unit on one line.
fn unbroken(value: String) -> String {
    value.replace(' ', "\u{a0}")
}

/// Cameras store fractions such as -1.2055841336861823 EV.
fn exposure_bias(value: &str) -> String {
    let value = value.trim_end_matches(" EV");
    match value.parse::<f64>() {
        Ok(number) => {
            let rounded = format!("{number:.2}");
            let trimmed = rounded.trim_end_matches('0').trim_end_matches('.');
            format!("EXP {}", if trimmed == "-0" { "0" } else { trimmed })
        }
        Err(_) => format!("EXP {value}"),
    }
}

/// A map link for "latitude, longitude". Nothing is sent until it is clicked.
fn map_url(coordinates: &str) -> Option<String> {
    let (latitude, longitude) = coordinates.split_once(',')?;
    let latitude: f64 = latitude.trim().parse().ok()?;
    let longitude: f64 = longitude.trim().parse().ok()?;
    Some(format!(
        "https://www.openstreetmap.org/?mlat={latitude}&mlon={longitude}#map=16/{latitude}/{longitude}"
    ))
}

fn seconds(value: String) -> String {
    match value.strip_suffix(" s") {
        Some(number) => format!("{number} sec"),
        None => value,
    }
}

fn describe_flash(value: &str) -> String {
    let lower = value.to_ascii_lowercase();
    if lower.contains("not fired") {
        if lower.contains("suppress") || lower.contains("compulsory") {
            "No flash, compulsory".to_owned()
        } else {
            "No flash".to_owned()
        }
    } else if lower.starts_with("fired") {
        "Flash fired".to_owned()
    } else {
        capitalize(value)
    }
}

fn capitalize(value: &str) -> String {
    let mut chars = value.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().chain(chars).collect(),
        None => String::new(),
    }
}

fn title_case(value: &str) -> String {
    value
        .split([' ', '-'])
        .map(capitalize)
        .collect::<Vec<_>>()
        .join(" ")
}

fn info_histogram(ui: &mut egui::Ui, metadata: &FileMetadata) {
    let Some(histogram) = &metadata.histogram else {
        return;
    };
    heading(ui, "Color histogram");
    let (rect, _) = ui.allocate_exact_size(
        egui::vec2(ui.available_width(), HISTOGRAM_HEIGHT),
        egui::Sense::hover(),
    );
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 6.0, ui.visuals().faint_bg_color);

    // Ignore the two end bins when scaling, so clipped blacks or whites do not
    // flatten the rest of the graph.
    let peak = histogram
        .iter()
        .flat_map(|channel| channel[1..255].iter())
        .copied()
        .max()
        .unwrap_or(0)
        .max(1) as f32;
    let colors = [
        egui::Color32::from_rgb(232, 72, 72),
        egui::Color32::from_rgb(72, 200, 92),
        egui::Color32::from_rgb(56, 146, 245),
    ];
    let graph = rect.shrink2(egui::vec2(1.0, 4.0));
    for (channel, color) in histogram.iter().zip(colors) {
        let points: Vec<egui::Pos2> = channel
            .iter()
            .enumerate()
            .map(|(index, count)| {
                let x = graph.left() + graph.width() * index as f32 / 255.0;
                let level = (*count as f32 / peak).min(1.0);
                egui::pos2(x, graph.bottom() - graph.height() * level)
            })
            .collect();
        let fill = egui::Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), 60);
        let mut mesh = egui::Mesh::default();
        for (index, point) in points.iter().enumerate() {
            mesh.colored_vertex(*point, fill);
            mesh.colored_vertex(egui::pos2(point.x, graph.bottom()), fill);
            if index > 0 {
                let base = (index as u32 - 1) * 2;
                mesh.add_triangle(base, base + 1, base + 2);
                mesh.add_triangle(base + 1, base + 3, base + 2);
            }
        }
        painter.add(egui::Shape::mesh(mesh));
        painter.add(egui::Shape::line(points, egui::Stroke::new(1.0, color)));
    }
    ui.add_space(SECTION_GAP);
}

/// Metadata is grouped into four explicit categories. Raw/binary values are
/// represented by short summaries created by the metadata reader, never dumped
/// directly into the information panel.
fn additional_groups(metadata: &FileMetadata) -> Vec<(MetadataCategory, Vec<MetadataEntry>)> {
    const SHOWN: &[&str] = &[
        "Model",
        "Focal Length",
        "ISO",
        "Exposure Bias",
        "Flash",
        "Date Taken",
        "XResolution",
        "YResolution",
        "GPS",
    ];

    let mut groups: Vec<(MetadataCategory, Vec<MetadataEntry>)> = MetadataCategory::ALL
        .into_iter()
        .map(|category| (category, Vec::new()))
        .collect();

    for entry in &metadata.exif {
        if entry.category == MetadataCategory::Standard && SHOWN.contains(&entry.name.as_str()) {
            continue;
        }
        if let Some((_, rows)) = groups
            .iter_mut()
            .find(|(category, _)| *category == entry.category)
        {
            rows.push(entry.clone());
        }
    }

    // These are application/file properties rather than embedded EXIF values,
    // but keep them alongside the ordinary metadata rather than reintroducing a
    // fifth category in the File Info panel.
    let standard = &mut groups
        .iter_mut()
        .find(|(category, _)| *category == MetadataCategory::Standard)
        .expect("standard metadata group is always present")
        .1;
    if let Some(format) = metadata.format {
        standard.push(MetadataEntry::simple(
            MetadataCategory::Standard,
            "Format",
            &format!("{format:?}"),
        ));
    }
    if let Some(ratio) = &metadata.aspect_ratio {
        standard.push(MetadataEntry::simple(
            MetadataCategory::Standard,
            "Aspect ratio",
            ratio,
        ));
    }
    if let Some(megapixels) = metadata.megapixels {
        standard.push(MetadataEntry::simple(
            MetadataCategory::Standard,
            "Megapixels",
            &format!("{megapixels:.2} MP"),
        ));
    }
    if let Some(color) = &metadata.decoded_color {
        standard.push(MetadataEntry::simple(
            MetadataCategory::Standard,
            "Color",
            color,
        ));
    }
    if let Some(frames) = metadata.frame_count {
        standard.push(MetadataEntry::simple(
            MetadataCategory::Standard,
            "Frames",
            &frames.to_string(),
        ));
    }
    if let Some(created) = &metadata.created {
        standard.push(MetadataEntry::simple(
            MetadataCategory::Standard,
            "Created",
            created,
        ));
    }
    if let Some(modified) = &metadata.modified {
        standard.push(MetadataEntry::simple(
            MetadataCategory::Standard,
            "Modified",
            modified,
        ));
    }
    if let Some(read_only) = metadata.read_only {
        standard.push(MetadataEntry::simple(
            MetadataCategory::Standard,
            "Read-only",
            if read_only { "Yes" } else { "No" },
        ));
    }

    groups.retain(|(_, rows)| !rows.is_empty());
    groups
}

fn standard_entry_label(name: &str) -> &str {
    match name {
        "ExifVersion" => "EXIF version",
        "ExposureProgram" => "Exposure program",
        "MeteringMode" => "Metering mode",
        "ExposureMode" => "Program mode",
        "WhiteBalance" => "White balance",
        "MaxApertureValue" => "Max aperture",
        "ResolutionUnit" => "Resolution unit",
        "ColorSpace" => "Color space",
        "BodySerialNumber" => "Camera serial number",
        "DateTime" => "Date changed",
        other => other,
    }
}

fn standard_entry_value(name: &str, value: &str) -> String {
    match name {
        "ExposureProgram" => capitalize(value),
        "MeteringMode" => title_case(value),
        "ExposureMode" => capitalize(value.trim_end_matches(" exposure")),
        "WhiteBalance" => capitalize(value.trim_end_matches(" white balance")),
        "Shutter Speed" => format!("{}.", seconds(value.to_owned())),
        _ => value.to_owned(),
    }
}

fn info_additional(ui: &mut egui::Ui, metadata: &FileMetadata, editable: bool) {
    let mut expanded = ui
        .ctx()
        .data(|data| data.get_temp::<bool>(expanded_id()))
        .unwrap_or(true);

    let (rect, response) =
        ui.allocate_exact_size(egui::vec2(ui.available_width(), 26.0), egui::Sense::click());
    response.widget_info(|| {
        egui::WidgetInfo::labeled(egui::Role::Button, true, "Additional information")
    });
    let color = ui.visuals().strong_text_color();
    ui.painter().text(
        rect.left_center(),
        egui::Align2::LEFT_CENTER,
        "Additional information",
        egui::FontId::proportional(scaled_text_size(ui.ctx(), HEADING_SIZE)),
        color,
    );
    let center = egui::pos2(rect.right() - 12.0, rect.center().y);
    let tip = if expanded { -2.5 } else { 2.5 };
    ui.painter().add(egui::Shape::line(
        vec![
            center + egui::vec2(-5.0, -tip),
            center + egui::vec2(0.0, tip),
            center + egui::vec2(5.0, -tip),
        ],
        egui::Stroke::new(1.4, color),
    ));
    if response
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .clicked()
    {
        expanded = !expanded;
        ui.ctx()
            .data_mut(|data| data.insert_temp(expanded_id(), expanded));
    }
    if !expanded {
        return;
    }

    let mut query = ui
        .ctx()
        .data(|data| data.get_temp::<String>(search_id()))
        .unwrap_or_default();
    ui.add_space(4.0);
    ui.add(
        egui::TextEdit::singleline(&mut query)
            .hint_text("🔍 Search")
            .margin(egui::Margin::symmetric(10, 8))
            .desired_width(f32::INFINITY),
    );
    ui.ctx()
        .data_mut(|data| data.insert_temp(search_id(), query.clone()));
    ui.add_space(10.0);

    let needle = query.trim().to_lowercase();
    let label_width = (ui.available_width() * 0.48).max(1.0);
    let mut matched = false;
    for (category, entries) in additional_groups(metadata) {
        let rows: Vec<_> = entries
            .into_iter()
            .filter_map(|entry| {
                let label = if category == MetadataCategory::Standard {
                    standard_entry_label(&entry.name).to_owned()
                } else {
                    entry.name.clone()
                };
                let value = if category == MetadataCategory::Standard {
                    standard_entry_value(&entry.name, &unquote(&entry.value))
                } else {
                    unquote(&entry.value)
                };
                let details = entry.details();
                let searchable = format!(
                    "{} {} {} {}",
                    category.title(),
                    label,
                    value,
                    details.as_deref().unwrap_or_default()
                )
                .to_lowercase();
                let field = exif_edit::FIELDS
                    .iter()
                    .find(|field| editable && field.reader_name == entry.name)
                    // XMP properties can share a name with an EXIF tag.
                    .filter(|_| entry.source.as_deref() != Some("XMP"));
                (needle.is_empty() || searchable.contains(&needle))
                    .then_some((label, value, details, field))
            })
            .collect();
        if rows.is_empty() {
            continue;
        }
        matched = true;
        egui::CollapsingHeader::new(format!("{} ({})", category.title(), rows.len()))
            .id_salt(("info_panel_metadata_category", category.id()))
            .default_open(category.default_open() || !needle.is_empty())
            .show(ui, |ui| {
                for (label, value, details, field) in rows {
                    ui.horizontal_top(|ui| {
                        ui.allocate_ui_with_layout(
                            egui::vec2(label_width, 0.0),
                            egui::Layout::top_down(egui::Align::Min),
                            |ui| {
                                ui.set_width(label_width);
                                body(ui, &label);
                            },
                        );
                        let edit_label =
                            field.map(|field| format!("Edit {}", field.label.to_lowercase()));
                        let clicked = with_pencil(ui, edit_label.as_deref(), |ui| {
                            let response =
                                ui.add(egui::Label::new(text(ui, &value, BODY_SIZE)).wrap());
                            if let Some(details) = &details {
                                response.on_hover_text(details);
                            }
                        });
                        if clicked && let Some(field) = field {
                            request_tag_edit(ui.ctx(), field.label);
                        }
                    });
                    ui.add_space(3.0);
                }
            });
        ui.add_space(5.0);
    }
    if !matched {
        body(ui, "No matching information.");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quoted_exif_text_is_cleaned() {
        assert_eq!(unquote("\"Canon EOS 5D Mark II\""), "Canon EOS 5D Mark II");
    }
}

#[cfg(test)]
mod location_tests {
    use super::{exposure_bias, map_url};

    #[test]
    fn exposure_bias_is_rounded() {
        assert_eq!(exposure_bias("-1.2055841336861823 EV"), "EXP -1.21");
        assert_eq!(exposure_bias("0 EV"), "EXP 0");
        assert_eq!(exposure_bias("-0.001"), "EXP 0");
    }

    #[test]
    fn coordinates_become_a_map_link() {
        // exif_value rejoins the parts with ", ", so the pair arrives intact.
        let url = map_url("57.366750, -17.093400").unwrap();
        assert!(url.contains("mlat=57.36675&mlon=-17.0934"));
        assert!(map_url("unknown").is_none());
    }
}
