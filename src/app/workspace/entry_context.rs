//! Single-entry actions shared by the main image view's right-click menu.

use super::helpers::*;
use super::*;
use crate::app::types::ViewerApp;
use crate::app::ui::{SvgIcon, paint_svg_icon};
use eframe::egui;

const MENU_MAX_WIDTH: f32 = 150.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum EntryMenuLayout {
    Vertical,
    Horizontal,
}

/// Shared entry renderer. The layout changes geometry only; icon painting,
/// hover state, click handling, and tooltip behavior stay consistent.
fn entry_context_menu_item(
    ui: &mut egui::Ui,
    icon: SvgIcon,
    label: &str,
    layout: EntryMenuLayout,
) -> bool {
    let text_color = ui.visuals().text_color();
    let font_id = egui::TextStyle::Button.resolve(ui.style());
    let galley = ui
        .painter()
        .layout_no_wrap(label.to_owned(), font_id, text_color);

    let (size, corner_radius) = match layout {
        EntryMenuLayout::Vertical => {
            ui.set_max_width(MENU_MAX_WIDTH);
            let height = ui.spacing().interact_size.y.max(25.0);
            let width = ui.available_width().min(MENU_MAX_WIDTH);
            (egui::vec2(width, height), 4)
        }
        EntryMenuLayout::Horizontal => {
            // Horizontal actions are deliberately square and icon-only.
            (egui::vec2(34.0, 34.0), 6)
        }
    };

    let (rect, response) = ui.allocate_exact_size(size, egui::Sense::click());

    if response.hovered() || response.is_pointer_button_down_on() {
        let visuals = if response.is_pointer_button_down_on() {
            &ui.visuals().widgets.active
        } else {
            &ui.visuals().widgets.hovered
        };
        ui.painter().rect_filled(
            rect,
            egui::CornerRadius::same(corner_radius),
            visuals.bg_fill,
        );
    }

    let icon_center_x = match layout {
        EntryMenuLayout::Vertical => rect.left() + 16.0,
        _ => rect.center().x,
    };
    let icon_rect = egui::Rect::from_center_size(
        egui::pos2(icon_center_x, rect.center().y),
        egui::vec2(16.0, 16.0),
    );
    paint_svg_icon(ui, icon_rect, icon, text_color);

    if layout == EntryMenuLayout::Vertical {
        ui.painter().galley(
            egui::pos2(
                icon_rect.right() + 9.0,
                rect.center().y - galley.size().y * 0.5,
            ),
            galley,
            text_color,
        );
    }

    if layout == EntryMenuLayout::Horizontal {
        response.on_hover_text(label).clicked()
    } else {
        response.clicked()
    }
}

/// Per-entry context for the main image view's right-click menu.
///
/// Each action is its own method so the orchestrator below can be reordered
/// freely: the "is this action applicable?" guard lives inside the method.
/// The active layout automatically determines whether labels are displayed.
struct EntryContextMenu<'a> {
    app: &'a mut ViewerApp,
    ctx: &'a egui::Context,
    entry: ImageEntry,
    path: Option<std::path::PathBuf>,
    favorite_style: &'a String,
    layout: EntryMenuLayout,
}

impl<'a> EntryContextMenu<'a> {
    fn item(&self, menu: &mut egui::Ui, icon: SvgIcon, label: &str) -> bool {
        entry_context_menu_item(menu, icon, label, self.layout)
    }
    fn open_in_new_tab(&mut self, menu: &mut egui::Ui) {
        if self.item(menu, SvgIcon::ContextNewTab, "Open in New Tab") {
            self.app.open_entry_in_image_tab(self.entry.clone(), true);
            menu.close();
        }
    }

    fn edit_image(&mut self, menu: &mut egui::Ui) {
        if self.path.is_none() {
            return;
        }
        if self.item(menu, SvgIcon::ContextEdit, "Edit Image…") {
            self.app.start_editing(self.ctx);
            menu.close();
        }
    }

    fn share(&mut self, menu: &mut egui::Ui) {
        if self.item(menu, SvgIcon::ContextShare, "Share…") {
            self.app.share_entry(&self.entry);
            menu.close();
        }
    }

    fn compare(&mut self, menu: &mut egui::Ui) {
        if self.item(menu, SvgIcon::ContextCompare, "Compare…") {
            self.app.open_compare_workspace(vec![self.entry.clone()]);
            menu.close();
        }
    }

    fn copy_or_extract(&mut self, menu: &mut egui::Ui) {
        if self.item(menu, SvgIcon::ContextCopy, "Copy / Extract…") {
            self.app
                .copy_or_move_selected(vec![self.entry.clone()], false);
            menu.close();
        }
    }

    fn move_item(&mut self, menu: &mut egui::Ui) {
        if self.path.is_none() {
            return;
        }
        if self.item(menu, SvgIcon::ContextMove, "Move…") {
            self.app
                .copy_or_move_selected(vec![self.entry.clone()], true);
            menu.close();
        }
    }

    fn delete(&mut self, menu: &mut egui::Ui) {
        if self.path.is_none() {
            return;
        }
        if self.item(menu, SvgIcon::ContextDelete, "Delete…") {
            let tab_id = self
                .app
                .workspace
                .tabs
                .get(self.app.workspace.active_index)
                .map(|tab| tab.id)
                .unwrap_or(1);
            self.app.workspace.delete_confirmation = Some((tab_id, vec![self.entry.clone()], 0));
            menu.close();
        }
    }

    fn open_with(&mut self, menu: &mut egui::Ui) {
        let Some(path) = self.path.as_ref() else {
            return;
        };
        if self.item(menu, SvgIcon::ContextOpenWith, "Open With…") {
            if let Err(error) = crate::app::external_open::open_with(path) {
                self.app.queue_status =
                    Some(format!("Could not open external application: {error}"));
            }
            menu.close();
        }
    }

    fn locate_in_file_manager(&mut self, menu: &mut egui::Ui) {
        let Some(path) = self.path.as_ref() else {
            return;
        };
        if self.item(menu, SvgIcon::ContextLocate, "Locate File") {
            if let Err(error) = crate::app::external_open::reveal_in_file_manager(path) {
                self.app.queue_status = Some(format!("Could not locate file: {error}"));
            }
            menu.close();
        }
    }

    fn rename(&mut self, menu: &mut egui::Ui) {
        let Some(path) = self.path.as_ref() else {
            return;
        };
        if self.item(menu, SvgIcon::ContextRename, "Rename… (F2)") {
            self.app.begin_rename(path);
            menu.close();
        }
    }

    fn toggle_queue(&mut self, menu: &mut egui::Ui) {
        let Some(path) = self.path.as_ref() else {
            return;
        };
        let in_queue = self
            .app
            .queue_paths
            .iter()
            .any(|item| crate::app::queues::paths_equal(item, path));
        if in_queue {
            if self.item(menu, SvgIcon::ContextQueue, "Remove from Queue") {
                self.app
                    .queue_paths
                    .retain(|item| !crate::app::queues::paths_equal(item, path));
                self.app.queue_status = Some("Removed image from Queue.".into());
                menu.close();
            }
        } else if self.item(menu, SvgIcon::ContextQueue, "Add to Queue") {
            let added = self.app.add_queue_path(path.clone());
            self.app.queue_status = Some(if added {
                "Added image to Queue.".into()
            } else {
                "Image is already in Queue.".into()
            });
            menu.close();
        }
    }

    fn toggle_favorites(&mut self, menu: &mut egui::Ui) {
        let Some(path) = self.path.as_ref() else {
            return;
        };
        let in_favorites = self
            .app
            .favorite_paths
            .iter()
            .any(|item| crate::app::queues::paths_equal(item, path));
        if in_favorites {
            if self.item(
                menu,
                crate::app::ui::favorite_svg_icon(self.favorite_style, true),
                "Remove from Favorites",
            ) {
                self.app.remove_favorite_path(path);
                menu.close();
            }
        } else if self.item(
            menu,
            crate::app::ui::favorite_svg_icon(self.favorite_style, false),
            "Add to Favorites",
        ) {
            self.app.add_favorite_path(path.clone());
            menu.close();
        }
    }

    fn move_to_position(&mut self, menu: &mut egui::Ui) {
        if self.path.is_none() {
            return;
        }
        if self.item(menu, SvgIcon::ContextReorder, "Reorder…") {
            let current = self.app.current_index;
            self.app.sidebar_number_edit = Some((0, current, (current + 1).to_string()));
            menu.close();
        }
    }

    fn copy_file_path(&mut self, menu: &mut egui::Ui) {
        let Some(path) = self.path.as_ref() else {
            return;
        };
        if self.item(menu, SvgIcon::ContextCopyPath, "Copy File Path") {
            self.app.queue_status = Some(
                match arboard::Clipboard::new()
                    .and_then(|mut clipboard| clipboard.set_text(path.display().to_string()))
                {
                    Ok(()) => "Copied file path to clipboard.".into(),
                    Err(error) => format!("Could not copy file path: {error}"),
                },
            );
            menu.close();
        }
    }

    fn open_containing_archive(&mut self, menu: &mut egui::Ui) {
        let archive_path = match &self.entry {
            ImageEntry::Zip(item) => &item.archive_path,
            ImageEntry::S7z(item) => &item.archive_path,
            ImageEntry::Rar(item) => &item.archive_path,
            ImageEntry::File(_) => return,
        };
        if self.item(menu, SvgIcon::ContextArchive, "Open Containing Archive") {
            if let Err(error) = open::that(archive_path) {
                self.app.queue_status = Some(format!("Could not open archive: {error}"));
            }
            menu.close();
        }
    }

    fn copy_entry_name(&mut self, menu: &mut egui::Ui) {
        let name = match &self.entry {
            ImageEntry::Zip(item) => item.name.clone(),
            ImageEntry::S7z(item) => item.name.clone(),
            ImageEntry::Rar(item) => item.name.clone(),
            ImageEntry::File(_) => return,
        };
        if self.item(menu, SvgIcon::ContextCopyName, "Copy Entry Name") {
            self.app.queue_status = Some(
                match arboard::Clipboard::new().and_then(|mut clipboard| clipboard.set_text(name)) {
                    Ok(()) => "Copied archive entry name.".into(),
                    Err(error) => format!("Could not copy entry name: {error}"),
                },
            );
            menu.close();
        }
    }
}

impl ViewerApp {
    /// Attach the same single-entry operations available from Browse and Masonry
    /// to a plain right-click on the currently displayed image.
    pub(crate) fn show_main_entry_context_menu(
        &mut self,
        response: &egui::Response,
        ctx: &egui::Context,
    ) {
        let Some(entry) = self.image_entries.get(self.current_index).cloned() else {
            return;
        };
        let path = match &entry {
            ImageEntry::File(path) => Some(path.clone()),
            _ => None,
        };
        let entry_name = entry_display_name(&entry);
        let favorite_style = self.settings_manager.get().favorite_icon_style.clone();

        response.clone().context_menu(|menu| {
            menu.set_min_width(0.0);
            menu.set_max_width(MENU_MAX_WIDTH);

            let mut c = EntryContextMenu {
                app: self,
                ctx,
                entry,
                path,
                favorite_style: &favorite_style,
                layout: EntryMenuLayout::Vertical,
            };

            // Top action strip: the same action methods and shared renderer are
            // used here; only the renderer layout changes.
            c.layout = EntryMenuLayout::Horizontal;
            menu.horizontal(|ui| {
                c.copy_or_extract(ui);
                c.rename(ui);
                c.share(ui);
                c.toggle_favorites(ui);
            });

            menu.separator();

            // Restore the standard full-width menu layout for the remaining items.
            c.layout = EntryMenuLayout::Vertical;

            c.compare(menu);
            c.open_in_new_tab(menu);
            c.edit_image(menu);

            if c.path.is_some() {
                menu.separator();
            }

            c.open_with(menu);
            c.locate_in_file_manager(menu);
            c.move_item(menu);
            c.delete(menu);

            if c.path.is_some() {
                menu.separator();
            }

            c.toggle_queue(menu);
            c.move_to_position(menu);
            c.copy_file_path(menu);

            c.open_containing_archive(menu);
            c.copy_entry_name(menu);

            menu.separator();

            let compact_name = if entry_name.chars().count() > 34 {
                format!("{}…", entry_name.chars().take(33).collect::<String>())
            } else {
                entry_name.clone()
            };
            menu.label(egui::RichText::new(compact_name).weak().small())
                .on_hover_text(&entry_name);
        });
    }
}
