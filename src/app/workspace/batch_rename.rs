//! Batch renaming for several selected filesystem images, plus the file-rename
//! bookkeeping shared with the single-file rename dialog.

use crate::app::types::ViewerApp;
use crate::imaging::entry::ImageEntry;
use eframe::egui;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Case {
    #[default]
    Keep,
    Lower,
    Upper,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Rules {
    pattern: String,
    find: String,
    replace: String,
    start: u32,
    digits: usize,
    case: Case,
}

impl Rules {
    /// The new file name for the `index`th file. The extension is preserved.
    fn file_name(&self, path: &Path, index: usize) -> String {
        let mut stem = path
            .file_stem()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned();
        if !self.find.is_empty() {
            stem = stem.replace(&self.find, &self.replace);
        }
        let number = format!(
            "{:0width$}",
            self.start as usize + index,
            width = self.digits
        );
        // Split on {name} first so a file name containing "{n}" stays literal.
        let mut result = self
            .pattern
            .split("{name}")
            .map(|part| part.replace("{n}", &number))
            .collect::<Vec<_>>()
            .join(&stem);
        result = match self.case {
            Case::Keep => result,
            Case::Lower => result.to_lowercase(),
            Case::Upper => result.to_uppercase(),
        };
        if let Some(extension) = path.extension() {
            result.push('.');
            result.push_str(&extension.to_string_lossy());
        }
        result
    }
}

fn name_error(path: &Path, name: &str) -> Option<&'static str> {
    let stem_is_empty = match path.extension() {
        Some(extension) => name.len() <= extension.to_string_lossy().len() + 1,
        None => name.is_empty(),
    };
    if stem_is_empty || name == "." || name == ".." {
        Some("Name is empty")
    } else if name.contains(['/', '\\', '\0'])
        || (cfg!(windows) && name.contains(['<', '>', ':', '"', '|', '?', '*']))
    {
        Some("Name has a character that is not allowed")
    } else {
        None
    }
}

/// Paths that differ only by case are the same file on Windows and macOS.
fn path_key(path: &Path) -> String {
    let text = path.to_string_lossy();
    if cfg!(any(windows, target_os = "macos")) {
        text.to_lowercase()
    } else {
        text.into_owned()
    }
}

/// One entry per file: `Err` explains why that file cannot be renamed.
fn check_plan(plan: &[(PathBuf, PathBuf)]) -> Vec<Result<(), &'static str>> {
    let sources: HashSet<String> = plan
        .iter()
        .filter(|(old, new)| old != new)
        .map(|(old, _)| path_key(old))
        .collect();
    let mut targets = HashMap::<String, usize>::new();
    for (_, new) in plan {
        *targets.entry(path_key(new)).or_default() += 1;
    }
    plan.iter()
        .map(|(old, new)| {
            if old == new {
                Ok(())
            } else if new.parent() != old.parent() {
                Err("Name is empty or has a path separator")
            } else if let Some(error) =
                name_error(old, &new.file_name().unwrap_or_default().to_string_lossy())
            {
                Err(error)
            } else if targets[&path_key(new)] > 1 {
                Err("Two files would get this name")
            } else if new.symlink_metadata().is_ok() && !sources.contains(&path_key(new)) {
                Err("A file with this name already exists")
            } else {
                Ok(())
            }
        })
        .collect()
}

/// Rename every pair, or none of them. Going through temporary names allows
/// swaps, shifted numbering and case-only changes without overwriting a file.
pub(crate) fn rename_all(plan: &[(PathBuf, PathBuf)]) -> Result<Vec<(PathBuf, PathBuf)>, String> {
    let changes: Vec<(PathBuf, PathBuf)> = plan
        .iter()
        .filter(|(old, new)| old != new)
        .cloned()
        .collect();
    for ((old, _), check) in changes.iter().zip(check_plan(&changes)) {
        check.map_err(|error| format!("{}: {error}", old.display()))?;
    }
    let temporary: Vec<PathBuf> = changes
        .iter()
        .enumerate()
        .map(|(index, (old, _))| {
            old.with_file_name(format!(".jv-rename-{}-{index}.tmp", std::process::id()))
        })
        .collect();

    let mut staged = 0;
    let mut placed = 0;
    let mut failure = None;
    for ((old, _), temp) in changes.iter().zip(&temporary) {
        if let Err(error) = std::fs::rename(old, temp) {
            failure = Some(format!("{}: {error}", old.display()));
            break;
        }
        staged += 1;
    }
    if failure.is_none() {
        for ((_, new), temp) in changes.iter().zip(&temporary) {
            let result = if new.symlink_metadata().is_ok() {
                Err("a file with this name already exists".to_owned())
            } else {
                std::fs::rename(temp, new).map_err(|error| error.to_string())
            };
            if let Err(error) = result {
                failure = Some(format!("{}: {error}", new.display()));
                break;
            }
            placed += 1;
        }
    }
    let Some(mut failure) = failure else {
        return Ok(changes);
    };
    // Undo in two passes for the same reason the rename used two.
    for ((_, new), temp) in changes.iter().zip(&temporary).take(placed) {
        if std::fs::rename(new, temp).is_err() {
            failure.push_str(&format!("; {} could not be restored", new.display()));
        }
    }
    for ((old, _), temp) in changes.iter().zip(&temporary).take(staged) {
        if std::fs::rename(temp, old).is_err() {
            failure.push_str(&format!(
                "; {} was left as {}",
                old.display(),
                temp.display()
            ));
        }
    }
    Err(failure)
}

/// Transient state for the Batch Rename window.
pub(crate) struct BatchRenameDialog {
    files: Vec<PathBuf>,
    /// Selected entries that live inside archives and so cannot be renamed.
    skipped: usize,
    rules: Rules,
    /// Rebuilt only when the rules change, to avoid touching disk every frame.
    preview: Option<(
        Rules,
        Vec<(PathBuf, PathBuf)>,
        Vec<Result<(), &'static str>>,
    )>,
    error: Option<String>,
}

impl ViewerApp {
    /// Rename the Masonry selection: the simple dialog for one file, the batch
    /// window for several.
    pub(crate) fn begin_rename_entries(&mut self, entries: &[ImageEntry]) {
        let files: Vec<PathBuf> = entries
            .iter()
            .filter_map(|entry| match entry {
                ImageEntry::File(path) => Some(path.clone()),
                _ => None,
            })
            .collect();
        let skipped = entries.len() - files.len();
        match files.len() {
            0 => self.queue_status = Some("Images inside archives cannot be renamed.".into()),
            1 if skipped == 0 => self.begin_rename(&files[0]),
            count => {
                self.workspace.batch_rename_dialog = Some(BatchRenameDialog {
                    skipped,
                    rules: Rules {
                        pattern: "{name}".into(),
                        find: String::new(),
                        replace: String::new(),
                        start: 1,
                        digits: count.to_string().len(),
                        case: Case::Keep,
                    },
                    files,
                    preview: None,
                    error: None,
                });
            }
        }
    }

    /// The selected entries of the active Masonry tab, in grid order.
    pub(crate) fn masonry_selection(&self) -> Vec<ImageEntry> {
        self.workspace
            .active_tab()
            .filter(|tab| tab.kind == super::WorkspaceTabKind::Masonry)
            .filter(|tab| !tab.selected.is_empty())
            .map(|tab| {
                tab.entries
                    .iter()
                    .filter(|entry| tab.selected.contains(&entry.get_id()))
                    .cloned()
                    .collect()
            })
            .unwrap_or_default()
    }

    /// Point every open collection at the new names after files were renamed.
    pub(crate) fn apply_renames(&mut self, renames: &[(PathBuf, PathBuf)]) {
        if renames.is_empty() {
            return;
        }
        let paths: HashMap<&Path, &Path> = renames
            .iter()
            .map(|(old, new)| (old.as_path(), new.as_path()))
            .collect();
        let ids: HashMap<String, String> = renames
            .iter()
            .map(|(old, new)| {
                (
                    ImageEntry::File(old.clone()).get_id(),
                    ImageEntry::File(new.clone()).get_id(),
                )
            })
            .collect();
        let rename_path = |path: &mut PathBuf| {
            if let Some(new) = paths.get(path.as_path()) {
                *path = new.to_path_buf();
            }
        };
        let rename_entry = |entry: &mut ImageEntry| {
            if let ImageEntry::File(path) = entry {
                rename_path(path);
            }
        };

        for tab in &mut self.workspace.tabs {
            tab.entries.iter_mut().for_each(rename_entry);
            tab.selected = std::mem::take(&mut tab.selected)
                .into_iter()
                .map(|id| ids.get(&id).cloned().unwrap_or(id))
                .collect();
            rekey(&mut tab.masonry_dimensions, &ids);
            rekey(&mut tab.masonry_aspect_ratios, &ids);
            for id in [
                &mut tab.masonry_focus_entry_id,
                &mut tab.masonry_focus_highlight_id,
                &mut tab.context_highlight,
            ]
            .into_iter()
            .flatten()
            {
                if let Some(new) = ids.get(id) {
                    id.clone_from(new);
                }
            }
            tab.invalidate_masonry_layout();
        }
        self.workspace
            .compare_images
            .retain(|id, _| !ids.contains_key(id));
        self.workspace
            .compare_failed
            .retain(|id| !ids.contains_key(id));

        self.image_entries.iter_mut().for_each(rename_entry);
        self.queue_paths.iter_mut().for_each(rename_path);
        self.favorite_paths.iter_mut().for_each(rename_path);
        self.save_favorites_for_ui();

        if let Some(current) = self.current_image_path.as_mut() {
            rename_path(current);
        }
        if let Some(metadata) = &mut self.file_metadata
            && let Some((_, new)) = renames
                .iter()
                .find(|(old, _)| metadata.source.as_deref() == Some(&*old.to_string_lossy()))
        {
            metadata.source = Some(new.to_string_lossy().into_owned());
            metadata.name = new
                .file_name()
                .map(|name| name.to_string_lossy().into_owned());
        }
        // Caches are keyed by path or index, and a reused name must not show
        // another file's pixels.
        self.sidebar_thumbnails.clear();
        self.sidebar_thumbnail_attempted.clear();
        self.sidebar_thumbnail_failed.clear();
        for (old, new) in renames {
            for path in [old, new] {
                let key = crate::app::queues::source_thumbnail_key(&ImageEntry::File(path.clone()));
                self.masonry_dimension_results.remove(&key);
                self.masonry_aspect_ratio_results.remove(&key);
                self.masonry_dimension_attempted.remove(&key);
            }
        }
        self.image_cache.clear();
        self.cancel_all_preload_tasks();
        self.preloading_indices.clear();
        self.preload_generation = self.preload_generation.wrapping_add(1);
    }

    pub(crate) fn render_batch_rename_dialog(&mut self, ctx: &egui::Context) {
        let Some(dialog) = self.workspace.batch_rename_dialog.as_mut() else {
            return;
        };
        if dialog
            .preview
            .as_ref()
            .is_none_or(|(rules, ..)| *rules != dialog.rules)
        {
            let plan: Vec<_> = dialog
                .files
                .iter()
                .enumerate()
                .map(|(index, path)| {
                    let name = dialog.rules.file_name(path, index);
                    (path.clone(), path.with_file_name(name))
                })
                .collect();
            let checks = check_plan(&plan);
            dialog.preview = Some((dialog.rules.clone(), plan, checks));
            dialog.error = None;
        }
        let Some((_, plan, checks)) = dialog.preview.as_ref() else {
            return;
        };
        let changes = plan.iter().filter(|(old, new)| old != new).count();
        let problems = checks.iter().filter(|check| check.is_err()).count();

        let surface = crate::app::ui::main_window_surface_rect(ctx);
        let mut open = true;
        let mut apply = false;
        let mut cancel = ctx.input(|input| input.key_pressed(egui::Key::Escape))
            && !ctx.egui_wants_keyboard_input();
        let rules = &mut dialog.rules;
        egui::Window::new("Batch Rename")
            .id(egui::Id::unique("masonry_batch_rename"))
            .collapsible(false)
            .resizable(false)
            .pivot(egui::Align2::CENTER_CENTER)
            .default_pos(surface.center())
            .open(&mut open)
            .constrain_to(surface)
            .show(ctx, |ui| {
                ui.set_width((surface.width() - 40.0).clamp(240.0, 520.0));
                egui::Grid::new("batch_rename_rules")
                    .num_columns(2)
                    .spacing([12.0, 8.0])
                    .show(ui, |grid| {
                        grid.label("New name");
                        grid.add(
                            egui::TextEdit::singleline(&mut rules.pattern)
                                .desired_width(f32::INFINITY),
                        );
                        grid.end_row();
                        grid.label("");
                        grid.horizontal_wrapped(|row| {
                            for (label, token) in
                                [("Add original name", "{name}"), ("Add number", "{n}")]
                            {
                                if crate::app::ui::small_button(row, label).clicked() {
                                    rules.pattern.push_str(token);
                                }
                            }
                        });
                        grid.end_row();
                        grid.label("Number from");
                        grid.horizontal(|row| {
                            row.add(egui::DragValue::new(&mut rules.start).range(0..=999_999));
                            row.label("with");
                            row.add(
                                egui::DragValue::new(&mut rules.digits)
                                    .range(1..=8)
                                    .suffix(" digit(s)"),
                            );
                        });
                        grid.end_row();
                        grid.label("Find");
                        grid.add(
                            egui::TextEdit::singleline(&mut rules.find)
                                .hint_text("Text in the original name")
                                .desired_width(f32::INFINITY),
                        );
                        grid.end_row();
                        grid.label("Replace with");
                        grid.add(
                            egui::TextEdit::singleline(&mut rules.replace)
                                .desired_width(f32::INFINITY),
                        );
                        grid.end_row();
                        grid.label("Letter case");
                        grid.horizontal(|row| {
                            row.selectable_value(&mut rules.case, Case::Keep, "Keep");
                            row.selectable_value(&mut rules.case, Case::Lower, "lowercase");
                            row.selectable_value(&mut rules.case, Case::Upper, "UPPERCASE");
                        });
                        grid.end_row();
                    });
                ui.separator();
                let row_height = ui.text_style_height(&egui::TextStyle::Body);
                egui::ScrollArea::vertical()
                    .id_salt("batch_rename_preview")
                    .max_height((surface.height() - 390.0).clamp(60.0, 220.0))
                    .auto_shrink([false, true])
                    .show_rows(ui, row_height, plan.len(), |ui, range| {
                        for index in range {
                            let (old, new) = &plan[index];
                            let old_name = old.file_name().unwrap_or_default().to_string_lossy();
                            let new_name = new.file_name().unwrap_or_default().to_string_lossy();
                            ui.columns(2, |columns| {
                                columns[0].add(
                                    egui::Label::new(egui::RichText::new(old_name).weak())
                                        .truncate(),
                                );
                                let text = match checks[index] {
                                    Ok(()) => egui::RichText::new(new_name),
                                    Err(_) => egui::RichText::new(format!("⚠ {new_name}"))
                                        .color(columns[1].visuals().error_fg_color),
                                };
                                let response = columns[1].add(egui::Label::new(text).truncate());
                                if let Err(error) = checks[index] {
                                    response.on_hover_text(error);
                                }
                            });
                        }
                    });
                ui.separator();
                if let Some(Err(error)) = checks.iter().find(|check| check.is_err()) {
                    ui.colored_label(
                        ui.visuals().error_fg_color,
                        format!("{problems} name(s) need fixing. {error}."),
                    );
                }
                if let Some(error) = &dialog.error {
                    ui.colored_label(
                        ui.visuals().error_fg_color,
                        format!("Nothing renamed. {error}"),
                    );
                }
                if dialog.skipped > 0 {
                    ui.weak(format!(
                        "{} image(s) inside archives will be skipped.",
                        dialog.skipped
                    ));
                }
                ui.weak("Extensions stay the same. Numbers follow the grid order.");
                ui.horizontal(|row| {
                    let label = format!("Rename {changes} file(s)");
                    if row
                        .add(
                            crate::app::ui::AppButton::new(label)
                                .enabled(changes > 0 && problems == 0),
                        )
                        .clicked()
                    {
                        apply = true;
                    }
                    if crate::app::ui::button(row, "Cancel").clicked() {
                        cancel = true;
                    }
                });
            });

        if apply {
            match rename_all(plan) {
                Ok(renames) => {
                    self.workspace.batch_rename_dialog = None;
                    self.apply_renames(&renames);
                    self.queue_status = Some(format!("Renamed {} file(s).", renames.len()));
                }
                Err(error) => dialog.error = Some(error),
            }
        } else if cancel || !open {
            self.workspace.batch_rename_dialog = None;
        }
    }
}

fn rekey<V>(map: &mut HashMap<String, V>, ids: &HashMap<String, String>) {
    // Remove every old key before inserting, so swapped names keep their values.
    let moved: Vec<(&String, V)> = ids
        .iter()
        .filter_map(|(old, new)| map.remove(old).map(|value| (new, value)))
        .collect();
    for (new, value) in moved {
        map.insert(new.clone(), value);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rules(pattern: &str) -> Rules {
        Rules {
            pattern: pattern.into(),
            find: String::new(),
            replace: String::new(),
            start: 9,
            digits: 3,
            case: Case::Keep,
        }
    }

    fn scratch(name: &str) -> PathBuf {
        let directory =
            std::env::temp_dir().join(format!("jv-batch-rename-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&directory);
        std::fs::create_dir_all(&directory).unwrap();
        directory
    }

    #[test]
    fn pattern_numbers_replaces_and_keeps_the_extension() {
        let mut rules = rules("trip_{n}_{name}");
        rules.find = "IMG".into();
        rules.replace = "photo".into();
        assert_eq!(
            rules.file_name(Path::new("/a/IMG.one.JPG"), 1),
            "trip_010_photo.one.JPG"
        );
        // A token inside the original name is not expanded.
        assert_eq!(
            rules.file_name(Path::new("x{n}.png"), 0),
            "trip_009_x{n}.png"
        );
    }

    #[test]
    fn rename_all_can_swap_two_files() {
        let directory = scratch("swap");
        let (a, b) = (directory.join("a.png"), directory.join("b.png"));
        std::fs::write(&a, "A").unwrap();
        std::fs::write(&b, "B").unwrap();
        rename_all(&[(a.clone(), b.clone()), (b.clone(), a.clone())]).unwrap();
        assert_eq!(std::fs::read_to_string(&a).unwrap(), "B");
        assert_eq!(std::fs::read_to_string(&b).unwrap(), "A");
        std::fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn rename_all_never_overwrites_or_half_applies() {
        let directory = scratch("conflict");
        let path = |name: &str| directory.join(name);
        for name in ["a", "b", "taken"] {
            std::fs::write(path(name), name).unwrap();
        }
        assert!(rename_all(&[(path("a"), path("c")), (path("b"), path("taken"))]).is_err());
        assert!(rename_all(&[(path("a"), path("c")), (path("b"), path("c"))]).is_err());
        // A file that vanished makes the whole batch roll back.
        assert!(rename_all(&[(path("a"), path("c")), (path("gone"), path("d"))]).is_err());
        for name in ["a", "b", "taken"] {
            assert_eq!(std::fs::read_to_string(path(name)).unwrap(), name);
        }
        assert!(!path("c").exists());
        std::fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn rekey_keeps_values_when_names_swap() {
        let mut map = HashMap::from([("a".to_owned(), 1), ("b".to_owned(), 2)]);
        let ids = HashMap::from([("a".into(), "b".into()), ("b".into(), "a".into())]);
        rekey(&mut map, &ids);
        assert_eq!(
            map,
            HashMap::from([("a".to_owned(), 2), ("b".to_owned(), 1)])
        );
    }
}
