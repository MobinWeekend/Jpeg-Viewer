//! Judging tools for the comparison view: image facts, stepping through a
//! folder, favorite and trash, 1:1, view options and a linked pixel readout.
use crate::app::ui::{AppButton, AppMenu, SvgIcon};
use crate::imaging::entry::ImageEntry;
use eframe::egui;

/// Size in pixels, file size, shutter, aperture and ISO.
pub(super) type PaneInfo = [Option<String>; 5];

#[derive(Clone, Copy)]
pub(super) enum PaneTool {
    Step(isize),
    Favorite,
    Trash,
    Remove,
}

pub(super) fn flag_id(name: &'static str) -> egui::Id {
    egui::Id::unique("compare_tools").with(name)
}

/// Returns the facts for an image, reading them in the background the first
/// time. Images inside archives have none.
pub(super) fn pane_info(ctx: &egui::Context, entry: &ImageEntry) -> PaneInfo {
    let id = flag_id("info").with(entry.get_id());
    if let Some(info) = ctx.data(|data| data.get_temp::<PaneInfo>(id)) {
        return info;
    }
    ctx.data_mut(|data| data.insert_temp(id, PaneInfo::default()));
    if let ImageEntry::File(path) = entry {
        let (ctx, entry, path) = (ctx.clone(), entry.clone(), path.clone());
        std::thread::spawn(move || {
            let bytes = std::fs::read(&path).ok();
            let metadata = crate::app::types::ViewerApp::build_file_metadata_from_bytes(
                &entry,
                bytes.as_deref(),
            );
            let exif = |tag: u16| {
                metadata
                    .exif
                    .iter()
                    .find(|field| field.tag_id == Some(tag))
                    .map(|field| field.value.clone())
            };
            let info: PaneInfo = [
                metadata
                    .dimensions
                    .map(|(width, height)| format!("{width} × {height}")),
                bytes.map(|bytes| format!("{:.1} MB", bytes.len() as f64 / 1_000_000.0)),
                exif(0x829A),
                exif(0x829D),
                exif(0x8827).map(|iso| format!("ISO {iso}")),
            ];
            ctx.data_mut(|data| data.insert_temp(id, info));
            ctx.request_repaint();
        });
    }
    PaneInfo::default()
}

/// The facts on one line. Values that differ between splits are highlighted.
pub(super) fn info_line(ui: &mut egui::Ui, own: &PaneInfo, all: &[PaneInfo]) {
    ui.spacing_mut().item_spacing.x = 8.0;
    for (field, value) in own.iter().enumerate() {
        let Some(value) = value else { continue };
        let differs = all
            .iter()
            .any(|other| other[field].as_ref().is_some_and(|other| other != value));
        let text = egui::RichText::new(value).small();
        let text = if differs {
            text.color(ui.visuals().warn_fg_color)
        } else {
            text.weak()
        };
        ui.add(egui::Label::new(text).truncate());
    }
}

pub(super) fn icon_button(ui: &mut egui::Ui, icon: SvgIcon, name: &str) -> bool {
    ui.add(AppButton::icon_only(icon, name).tooltip(name))
        .clicked()
}

/// The image `step` places away in the same folder, skipping ones already shown.
fn neighbor(entry: &ImageEntry, shown: &[ImageEntry], step: isize) -> Option<ImageEntry> {
    let ImageEntry::File(path) = entry else {
        return None;
    };
    let parent = path.parent()?;
    let filter =
        crate::imaging::visibility::DirFilter::new(crate::imaging::visibility::config(), parent);
    let mut files: Vec<_> = std::fs::read_dir(parent)
        .ok()?
        .filter_map(|item| item.ok().map(|item| item.path()))
        .filter(|file| file.is_file() && crate::imaging::helpers::is_supported_image(file))
        // The current image stays in the list so that stepping has a start.
        .filter(|file| file == path || filter.is_visible(file, false))
        .collect();
    files.sort_by_key(|file| file.to_string_lossy().to_lowercase());
    let start = files.iter().position(|file| file == path)? as isize;
    let count = files.len() as isize;
    (1..count)
        .map(|distance| {
            let index = (start + step * distance).rem_euclid(count) as usize;
            ImageEntry::File(files[index].clone())
        })
        .find(|candidate| {
            shown
                .iter()
                .all(|other| other.get_id() != candidate.get_id())
        })
}

impl crate::app::types::ViewerApp {
    /// Carries out a split header command. Removal is handled by the caller.
    pub(super) fn apply_pane_tool(&mut self, tab_index: usize, pane: usize, tool: PaneTool) {
        let tab = &self.workspace.tabs[tab_index];
        let tab_id = tab.id;
        let Some(entry) = tab.entries.get(pane).cloned() else {
            return;
        };
        match tool {
            PaneTool::Step(step) => {
                if let Some(next) = neighbor(&entry, &tab.entries, step) {
                    self.replace_compare_pane(tab_id, pane, next);
                }
            }
            PaneTool::Favorite => {
                if let ImageEntry::File(path) = entry {
                    self.toggle_favorite_path(path);
                }
            }
            // The usual confirmation dialog, then the system trash.
            PaneTool::Trash => {
                self.workspace.delete_confirmation = Some((tab_id, vec![entry], 0));
            }
            PaneTool::Remove => {}
        }
    }
}

/// Scaling and background choices, shared with the main view. Returns `true`
/// when the scaling filter changed.
pub(super) fn view_menu(ui: &mut egui::Ui, manager: &mut crate::settings::SettingsManager) -> bool {
    let mut filter_changed = false;
    AppMenu::menu_button(ui, "View ⏷", |menu| {
        let settings = manager.get().clone();
        menu.label(egui::RichText::new("Scaling").weak().small());
        for (value, label) in [
            ("nearest", "Sharp"),
            ("linear", "Smooth"),
            ("mipmap", "Best"),
        ] {
            if AppMenu::item_selected(menu, settings.texture_filter == value, label).clicked() {
                let _ = manager.update(|settings| settings.texture_filter = value.to_owned());
                filter_changed = true;
                menu.close();
            }
        }
        AppMenu::separator(menu);
        menu.label(egui::RichText::new("Background").weak().small());
        for (value, label) in [
            ("theme", "Follow system"),
            ("custom:#000000", "Black"),
            ("custom:#555555", "Dark grey"),
            ("custom:#AAAAAA", "Light grey"),
            ("custom:#FFFFFF", "White"),
        ] {
            let selected = settings.main_view_background == value;
            if AppMenu::item_selected(menu, selected, label).clicked() {
                let _ = manager.update(|settings| settings.main_view_background = value.to_owned());
                menu.close();
            }
        }
    });
    filter_changed
}
