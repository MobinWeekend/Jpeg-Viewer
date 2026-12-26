//! "Manage hidden items": what is hidden, why, and how to get it back.

use crate::imaging::visibility::{self, HeaderEdit, HiddenItem, Reason, Rule};
use eframe::egui;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};

type Outcome = Option<Result<(), String>>;
type Scan = (PathBuf, Vec<HiddenItem>, bool);

#[derive(Clone)]
enum RuleDraft {
    Text(String),
    Keyword {
        text: String,
        exact: bool,
        applies_to: String,
    },
    MetadataTag {
        field: String,
        value: String,
        exact: bool,
    },
}

/// The folder search runs on a worker thread; only the newest one counts.
struct Search {
    latest: u64,
    running: Option<PathBuf>,
    root: Option<PathBuf>,
    cancel: Option<Arc<AtomicBool>>,
    done: Option<Scan>,
    completed_tag_generation: u64,
}

static SEARCH: Mutex<Search> = Mutex::new(Search {
    latest: 0,
    running: None,
    root: None,
    cancel: None,
    done: None,
    completed_tag_generation: 0,
});

fn search() -> MutexGuard<'static, Search> {
    SEARCH.lock().unwrap_or_else(|p| p.into_inner())
}

fn start_search(ctx: &egui::Context, root: PathBuf) {
    let (request, cancelled) = {
        let mut search = search();
        if let Some(previous) = &search.cancel {
            previous.store(true, Ordering::Release);
        }
        search.latest += 1;
        let cancelled = Arc::new(AtomicBool::new(false));
        search.cancel = Some(cancelled.clone());
        search.running = Some(root.clone());
        search.root = Some(root.clone());
        search.completed_tag_generation = crate::app::workspace::tag_index::completed_generation();
        search.done = None;
        (search.latest, cancelled)
    };
    // Settings has its own window, which must be the one woken up. Request
    // a frame immediately so the spinner appears while the worker is running.
    let viewport = ctx.viewport_id();
    ctx.request_repaint_of(viewport);
    let ctx = ctx.clone();
    std::thread::spawn(move || {
        let (items, truncated) =
            visibility::find_hidden_until(&root, || cancelled.load(Ordering::Acquire));
        let mut search = search();
        if search.latest == request {
            search.running = None;
            search.cancel = None;
            search.done = Some((root, items, truncated));
            drop(search);
            ctx.request_repaint_of(viewport);
        }
    });
}

/// Removes the saved file, folder, keyword or metadata-tag rule behind a match.
fn remove_rule(header_id: &str, rule: &Rule) -> Result<(), String> {
    let list = match rule {
        Rule::MetadataTag {
            field,
            value,
            exact,
        } => {
            let index = visibility::saved_tag_rule_index(header_id, field, value, *exact)
                .ok_or("rule not found")?;
            return visibility::edit_header(header_id, HeaderEdit::RemoveTagRule { index });
        }
        Rule::File(_) => "files",
        Rule::Folder(_) => "folders",
        Rule::Keyword {
            text,
            exact,
            applies_to,
        } => {
            let index = visibility::saved_keyword_rule_index(header_id, text, *exact, applies_to)
                .ok_or("rule not found")?;
            return visibility::edit_header(
                header_id,
                HeaderEdit::RemoveRule {
                    list: "keywords",
                    index,
                },
            );
        }
    };
    let index = visibility::saved_rules(header_id)
        .into_iter()
        .find(|(kind, _, saved)| {
            *kind == list
                && match rule {
                    Rule::File(path) | Rule::Folder(path) => Path::new(saved) == path.as_path(),
                    _ => false,
                }
        })
        .map(|(_, index, _)| index)
        .ok_or("rule not found")?;
    visibility::edit_header(header_id, HeaderEdit::RemoveRule { list, index })
}

fn saved_rule_index(header_id: &str, rule: &Rule) -> Result<(&'static str, usize), String> {
    let list = match rule {
        Rule::Keyword { .. } => return Err("keyword rules use a separate index".into()),
        Rule::File(_) => "files",
        Rule::Folder(_) => "folders",
        Rule::MetadataTag { .. } => return Err("metadata rules use a separate index".into()),
    };
    visibility::saved_rules(header_id)
        .into_iter()
        .find(|(saved_list, _, saved)| {
            *saved_list == list
                && match rule {
                    Rule::File(path) | Rule::Folder(path) => Path::new(saved) == path.as_path(),
                    _ => false,
                }
        })
        .map(|(_, index, _)| (list, index))
        .ok_or_else(|| "rule not found".into())
}

fn update_rule(header_id: &str, rule: &Rule, draft: &RuleDraft) -> Result<(), String> {
    match (rule, draft) {
        (Rule::File(_) | Rule::Folder(_), RuleDraft::Text(value)) => {
            let (list, index) = saved_rule_index(header_id, rule)?;
            visibility::edit_header(
                header_id,
                HeaderEdit::UpdateRule {
                    list,
                    index,
                    value: value.clone(),
                },
            )
        }
        (
            Rule::Keyword {
                text,
                exact,
                applies_to,
            },
            RuleDraft::Keyword {
                text: new_text,
                exact: new_exact,
                applies_to: new_applies_to,
            },
        ) => {
            let index = visibility::saved_keyword_rule_index(header_id, text, *exact, applies_to)
                .ok_or("rule not found")?;
            visibility::edit_header(
                header_id,
                HeaderEdit::UpdateKeywordRule {
                    index,
                    text: new_text.clone(),
                    exact: *new_exact,
                    applies_to: new_applies_to.clone(),
                },
            )
        }
        (
            Rule::MetadataTag {
                field,
                value,
                exact,
            },
            RuleDraft::MetadataTag {
                field: new_field,
                value: new_value,
                exact: new_exact,
            },
        ) => {
            let index = visibility::saved_tag_rule_index(header_id, field, value, *exact)
                .ok_or("rule not found")?;
            visibility::edit_header(
                header_id,
                HeaderEdit::UpdateTagRule {
                    index,
                    field: new_field.clone(),
                    value: new_value.clone(),
                    exact: *new_exact,
                },
            )
        }
        _ => Err("rule editor does not match this rule".into()),
    }
}

fn edit_rule_control(ui: &mut egui::Ui, path: &Path, header_id: &str, rule: &Rule) -> Outcome {
    let editor_id = ui
        .scope_id()
        .with(("jpeg_viewer_hidden_rule_editor", path, header_id, rule));
    let mut draft = ui.data(|data| data.get_temp::<RuleDraft>(editor_id));
    if draft.is_none() && ui.small_button("Edit rule…").clicked() {
        draft = Some(match rule {
            Rule::Keyword {
                text,
                exact,
                applies_to,
            } => RuleDraft::Keyword {
                text: text.clone(),
                exact: *exact,
                applies_to: applies_to.clone(),
            },
            Rule::File(value) | Rule::Folder(value) => RuleDraft::Text(value.display().to_string()),
            Rule::MetadataTag {
                field,
                value,
                exact,
            } => RuleDraft::MetadataTag {
                field: field.clone(),
                value: value.clone(),
                exact: *exact,
            },
        });
    }
    let Some(mut draft_value) = draft else {
        return None;
    };

    let mut save = false;
    let mut cancel = false;
    ui.vertical(|ui| {
        match &mut draft_value {
            RuleDraft::Text(value) => {
                ui.add(egui::TextEdit::singleline(value).desired_width(260.0));
            }
            RuleDraft::Keyword {
                text,
                exact,
                applies_to,
            } => {
                ui.add(
                    egui::TextEdit::singleline(text)
                        .desired_width(220.0)
                        .hint_text("Keyword pattern"),
                );
                crate::ui_theme::switch(ui, exact, "Exact match");
                egui::ComboBox::from_id_salt(editor_id.with("keyword_applies_to"))
                    .selected_text(match applies_to.as_str() {
                        "files" => "Files",
                        "folders" => "Folders",
                        _ => "Files and folders",
                    })
                    .show_ui(ui, |ui| {
                        ui.selectable_value(applies_to, String::new(), "Files and folders");
                        ui.selectable_value(applies_to, "files".to_owned(), "Files");
                        ui.selectable_value(applies_to, "folders".to_owned(), "Folders");
                    });
            }
            RuleDraft::MetadataTag {
                field,
                value,
                exact,
            } => {
                ui.horizontal(|ui| {
                    ui.add(
                        egui::TextEdit::singleline(field)
                            .desired_width(110.0)
                            .hint_text("Field"),
                    );
                    ui.add(
                        egui::TextEdit::singleline(value)
                            .desired_width(180.0)
                            .hint_text("Value"),
                    );
                });
                crate::ui_theme::switch(ui, exact, "Exact match");
            }
        }
        ui.horizontal(|ui| {
            save = ui.small_button("Save rule").clicked();
            cancel = ui.small_button("Cancel").clicked();
        });
    });

    if save {
        let result = update_rule(header_id, rule, &draft_value);
        if result.is_ok() {
            ui.data_mut(|data| data.remove::<RuleDraft>(editor_id));
        } else {
            ui.data_mut(|data| data.insert_temp(editor_id, draft_value));
        }
        return Some(result);
    }
    if cancel {
        ui.data_mut(|data| data.remove::<RuleDraft>(editor_id));
    } else {
        ui.data_mut(|data| data.insert_temp(editor_id, draft_value));
    }
    None
}

fn open_folder(ui: &mut egui::Ui, path: &Path) {
    if ui.button("Show in file manager").clicked()
        && let Err(error) = crate::app::external_open::reveal_in_file_manager(path)
    {
        eprintln!("Could not open the folder: {error}");
    }
}

fn hidden_item(ui: &mut egui::Ui, path: &Path, reasons: &[Reason]) -> Outcome {
    let mut outcome = None;
    ui.label(egui::RichText::new(path.file_name().unwrap_or_default().to_string_lossy()).strong());
    ui.weak(path.display().to_string());
    let headers = visibility::saved_headers();
    for reason in reasons {
        ui.horizontal_wrapped(|ui| {
            let Reason::List {
                header_id, rule, ..
            } = reason
            else {
                ui.label(reason.to_string());
                return;
            };
            if let Some((_, _, color, _)) = headers.iter().find(|h| h.0 == *header_id) {
                let color = egui::Color32::from_hex(color).unwrap_or(egui::Color32::GRAY);
                ui.colored_label(color, "●");
            }
            ui.label(reason.to_string());
            let armed =
                egui::Id::unique(("jpeg_viewer_remove_match", path, header_id.as_str(), rule));
            if super::visibility::confirm_button(ui, armed, "Remove rule") {
                outcome = Some(remove_rule(header_id, rule));
            }
            if ui.button("Disable header").clicked() {
                outcome = Some(visibility::set_header(header_id, false));
            }
        });
        if let Reason::List {
            header_id, rule, ..
        } = reason
            && let Some(result) = edit_rule_control(ui, path, header_id, rule)
        {
            outcome = Some(result);
        }
    }
    ui.horizontal(|ui| {
        // "Always show" overrides only the exclusion list.
        let listed = reasons.iter().all(|r| matches!(r, Reason::List { .. }));
        if ui
            .add_enabled(listed, egui::Button::new("Always show"))
            .clicked()
        {
            outcome = Some(visibility::set_always_show(path, true));
        }
        open_folder(ui, path);
    });
    ui.separator();
    outcome
}

pub(super) fn render(ui: &mut egui::Ui) -> Outcome {
    let mut outcome = None;
    let id = egui::Id::unique("jpeg_viewer_hidden_scan");
    let mut scan = ui.data(|d| d.get_temp::<Scan>(id));
    let completed_tags = crate::app::workspace::tag_index::completed_generation();
    let (running, done, refresh_root) = {
        let mut search = search();
        let refresh_root = if search.completed_tag_generation != completed_tags {
            search.completed_tag_generation = completed_tags;
            search.root.clone()
        } else {
            None
        };
        (search.running.clone(), search.done.take(), refresh_root)
    };
    if done.is_some() {
        scan = done;
    }
    // Hidden-item results can be incomplete while Stage 39's lazy metadata
    // worker is still indexing images. Once a batch drains, rerun the last
    // chosen folder through the same visibility engine; existing results stay
    // in the UI cache while the replacement scan runs.
    if let Some(root) = refresh_root {
        start_search(ui.ctx(), root);
    }

    if visibility::can_undo() && ui.button("Undo last hide").clicked() {
        outcome = Some(visibility::undo_hide());
    }
    if ui.button("Search a folder for hidden items…").clicked()
        && let Some(root) = rfd::FileDialog::new().pick_folder()
    {
        start_search(ui.ctx(), root);
        scan = None;
        ui.data_mut(|d| d.remove::<Scan>(id));
    }
    if let Some(root) = &running {
        ui.horizontal(|ui| {
            ui.spinner();
            ui.label(format!("Searching {}…", root.display()));
        });
    }
    if let Some((root, items, truncated)) = &scan {
        ui.label(format!(
            "{} hidden item(s) in {}",
            items.len(),
            root.display()
        ));
        if *truncated {
            ui.weak("The search stopped early. Choose a smaller folder to see the rest.");
        }
        egui::ScrollArea::vertical()
            .id_salt("hidden_results")
            .max_height(320.0)
            .show(ui, |ui| {
                for (path, reasons) in items {
                    ui.push_id(path, |ui| {
                        if let Some(result) = hidden_item(ui, path, reasons) {
                            outcome = Some(result);
                        }
                    });
                }
            });
    }

    ui.label(egui::RichText::new("Always shown").strong());
    for path in visibility::always_show() {
        ui.horizontal_wrapped(|ui| {
            if ui.button("Remove").clicked() {
                outcome = Some(visibility::set_always_show(&path, false));
            }
            ui.label(path.display().to_string());
        });
    }

    ui.label(egui::RichText::new("Rules pointing to missing items").strong());
    for (header_id, name, _, _) in visibility::saved_headers() {
        for (list, index, text) in visibility::saved_rules(&header_id) {
            if list == "keywords" || Path::new(&text).exists() {
                continue;
            }
            ui.horizontal_wrapped(|ui| {
                let armed =
                    egui::Id::unique(("jpeg_viewer_remove_missing", &header_id, list, &text));
                if super::visibility::confirm_button(ui, armed, "Remove") {
                    let edit = HeaderEdit::RemoveRule { list, index };
                    outcome = Some(visibility::edit_header(&header_id, edit));
                }
                ui.label(format!("{name}: {text}"));
            });
            let rule = match list {
                "files" => Rule::File(PathBuf::from(&text)),
                "folders" => Rule::Folder(PathBuf::from(&text)),
                _ => continue,
            };
            if let Some(result) = edit_rule_control(ui, Path::new(&text), &header_id, &rule) {
                outcome = Some(result);
            }
        }
    }

    // Rescan after a successful change so the results are current. The old
    // results stay on screen until the new ones arrive.
    if matches!(outcome, Some(Ok(())))
        && let Some(root) = running.or_else(|| scan.as_ref().map(|scan| scan.0.clone()))
    {
        start_search(ui.ctx(), root);
    }
    if let Some(scan) = scan {
        ui.data_mut(|d| d.insert_temp(id, scan));
    }
    outcome
}
