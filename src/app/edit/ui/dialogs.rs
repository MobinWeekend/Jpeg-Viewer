//! Save, overwrite, unsaved-change, and discard confirmation windows.
use super::controls::edit_button;
use crate::app::types::ViewerApp;
use eframe::egui;

impl ViewerApp {
    pub(super) fn render_edit_confirmation_dialogs(&mut self, ctx: &egui::Context) {
        // Confirmation dialogs can remain visible even while the user has temporarily
        // exited edit mode.
        if self.confirm_overwrite_path.is_some() {
            let mut open = true;
            let target = self.confirm_overwrite_path.clone().unwrap();
            egui::Window::new("Confirm overwrite")
                .id(egui::Id::unique("edit_overwrite_confirmation"))
                .open(&mut open)
                .collapsible(false)
                .resizable(false)
                .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
                .constrain_to(crate::app::ui::main_window_surface_rect(ctx))
                .max_size(crate::app::ui::main_window_surface_rect(ctx).size())
                .show(ctx, |ui| {
                    ui.label(format!("Replace this existing file?\n{}", target.display()));
                    ui.label("The existing file is backed up temporarily during replacement. Embedded metadata may be lost.");
                    ui.horizontal(|ui| {
                        if edit_button(ui, "Overwrite").clicked() {
                            let is_save_as = self.overwrite_is_save_as;
                            self.save_edit_to(ctx, &target, true, is_save_as);
                        }
                        if edit_button(ui, "Cancel").clicked() {
                            self.confirm_overwrite_path = None;
                            self.overwrite_is_save_as = false;
                            self.confirm_pending_edit_change = self.pending_edit_change.is_some();
                        }
                    });
                });
            if !open {
                self.confirm_overwrite_path = None;
                self.overwrite_is_save_as = false;
                self.confirm_pending_edit_change = self.pending_edit_change.is_some();
            }
        }

        if self.confirm_pending_edit_change && self.pending_edit_change.is_some() {
            let mut open = true;
            let message = self.pending_edit_change_message.clone().unwrap_or_else(|| {
                "The current image has unsaved edits. Choose how to handle them before continuing.".into()
            });
            egui::Window::new("Unsaved edits")
                .id(egui::Id::unique("pending_edit_change_confirmation"))
                .open(&mut open)
                .collapsible(false)
                .resizable(false)
                .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
                .constrain_to(crate::app::ui::main_window_surface_rect(ctx))
                .max_size(crate::app::ui::main_window_surface_rect(ctx).size())
                .show(ctx, |ui| {
                    ui.label("The current image has unsaved edits.");
                    ui.label(message);
                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        if edit_button(ui, "Save As…").clicked() {
                            self.confirm_pending_edit_change = false;
                            self.request_save_as(ctx);
                        }
                        if edit_button(ui, "Overwrite original").clicked() {
                            if let Some(session) = self.edit_session.as_ref() {
                                self.confirm_overwrite_path = Some(session.source_path.clone());
                                self.overwrite_is_save_as = false;
                                self.confirm_pending_edit_change = false;
                            }
                        }
                        if edit_button(ui, "Discard").clicked() {
                            self.reset_all_edits(ctx);
                            self.continue_pending_edit_change(ctx);
                        }
                        if edit_button(ui, "Cancel").clicked() {
                            self.cancel_pending_edit_change();
                        }
                    });
                });
            if !open && self.confirm_pending_edit_change {
                self.cancel_pending_edit_change();
            }
        }

        if self.confirm_discard_edits {
            egui::Window::new("Discard unsaved edits?")
                .id(egui::Id::unique("discard_edit_confirmation"))
                .collapsible(false)
                .resizable(false)
                .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
                .constrain_to(crate::app::ui::main_window_surface_rect(ctx))
                .max_size(crate::app::ui::main_window_surface_rect(ctx).size())
                .show(ctx, |ui| {
                    ui.label("Discard the working copy? The source file has not been changed unless you saved over it.");
                    ui.horizontal(|ui| {
                        if edit_button(ui, "Discard").clicked() {
                            self.restore_original_preview(ctx);
                        }
                        if edit_button(ui, "Keep editing").clicked() {
                            self.confirm_discard_edits = false;
                            self.show_edit_menu = true;
                        }
                    });
                });
        }
    }
}
