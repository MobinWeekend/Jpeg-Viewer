use crate::app::types::ViewerApp;
use eframe::egui;

pub fn render(app: &mut ViewerApp, ui: &mut egui::Ui) {
    crate::app::settings_menu::subsection_heading(
        ui,
        crate::app::ui::SvgIcon::Performance,
        "Graphics renderer",
    );
    ui.add_space(4.0);

    let current_preference = app.settings_manager.get().graphics_renderer.clone();
    let mut preference = current_preference.clone();
    ui.horizontal(|ui| {
        ui.add_space(8.0);
        ui.label("Preferred renderer:");
        egui::ComboBox::from_id_salt("graphics_renderer_preference")
            .selected_text(match preference.as_str() {
                "glow" => "Glow (OpenGL)",
                _ => "WGPU (Experimental)",
            })
            .show_ui(ui, |ui| {
                ui.selectable_value(
                    &mut preference,
                    "wgpu".to_owned(),
                    "WGPU (Experimental)",
                );
                ui.selectable_value(&mut preference, "glow".to_owned(), "Glow (OpenGL)");
            });
    });

    let wgpu_runtime_failed = app
        .wgpu_graphics_diagnostics
        .as_ref()
        .is_some_and(|diagnostics| diagnostics.should_recommend_glow_restart());
    if app.active_graphics_renderer == "wgpu" && wgpu_runtime_failed {
        ui.add_space(4.0);
        ui.horizontal_wrapped(|ui| {
            ui.add_space(8.0);
            ui.label(
                egui::RichText::new(
                    "A WGPU device-loss event or uncaptured error was recorded. JPEG Viewer normally restarts with Glow automatically. If it did not, select Glow below and save Settings.",
                )
                .color(ui.visuals().error_fg_color)
                .small(),
            );
        });
        ui.horizontal(|ui| {
            ui.add_space(8.0);
            if crate::app::ui::button(ui, "Select Glow").clicked() {
                preference = "glow".to_owned();
            }
        });
    }

    if preference != current_preference {
        let _ = app.settings_manager.update(|settings| {
            settings.graphics_renderer = preference.clone();
        });
    }

    let active = app.active_graphics_renderer.as_str();
    ui.horizontal(|ui| {
        ui.add_space(8.0);
        ui.label("Active renderer:");
        ui.label(match active {
            "glow" => "Glow (OpenGL)",
            _ => "WGPU",
        });
    });

    if let Some(reason) = app.graphics_renderer_fallback_reason.as_deref() {
        ui.add_space(2.0);
        ui.horizontal_wrapped(|ui| {
            ui.add_space(8.0);
            ui.label(
                egui::RichText::new(format!(
                    "WGPU could not be used, so Glow is active as a fallback. {reason}"
                ))
                .color(ui.visuals().warn_fg_color)
                .small(),
            );
        });
        ui.horizontal_wrapped(|ui| {
            ui.add_space(8.0);
            let message = if preference == "wgpu" {
                "WGPU remains your preferred renderer and will be retried next launch. Select Glow above to keep using it."
            } else {
                "Glow is selected and active. The WGPU fallback will not be retried next launch."
            };
            ui.label(egui::RichText::new(message).weak().small());
        });
    } else if preference != active {
        ui.horizontal(|ui| {
            ui.add_space(8.0);
            ui.label(
                egui::RichText::new("Restart JPEG Viewer to apply the selected renderer.")
                    .weak()
                    .small(),
            );
        });
    }

    if active == "wgpu" {
        ui.horizontal_wrapped(|ui| {
            ui.add_space(8.0);
            ui.label(
                egui::RichText::new(
                    "WGPU progressively uploads mip levels for the main image and visible virtual-texture tiles. The native texture becomes active after its first mip is ready, and the sampler exposes later levels as each upload completes. Tile residency accounts for both GPU allocations.",
                )
                .weak()
                .small(),
            );
        });
    } else {
        ui.horizontal(|ui| {
            ui.add_space(8.0);
            ui.label(
                egui::RichText::new(
                    "Glow progressively uploads mip levels for the main image and visible virtual-texture tiles.",
                )
                    .weak()
                    .small(),
            );
        });
    }
    ui.add_space(8.0);
}
