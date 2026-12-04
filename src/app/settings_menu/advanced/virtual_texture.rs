use crate::app::types::ViewerApp;
use eframe::egui;

pub fn render(app: &mut ViewerApp, ui: &mut egui::Ui) {
    crate::app::settings_menu::subsection_heading(
        ui,
        crate::app::ui::SvgIcon::VirtualTexture,
        "Virtual texture settings",
    );

    ui.horizontal(|ui| {
        ui.add_space(8.0);
        ui.label("Tile Size:");
        ui.add_space(8.0);
        let mut tile = app.settings_manager.get().tile_size;
        egui::ComboBox::from_label("")
            .selected_text(format!("{}px", tile))
            .show_ui(ui, |ui| {
                ui.selectable_value(&mut tile, 128, "128px");
                ui.selectable_value(&mut tile, 256, "256px");
                ui.selectable_value(&mut tile, 512, "512px");
                ui.selectable_value(&mut tile, 1024, "1024px");
                ui.selectable_value(&mut tile, 2048, "2048px");
            });
        if tile != app.settings_manager.get().tile_size {
            let _ = app.settings_manager.update(|settings| {
                settings.tile_size = tile;
            });
            if !app.image_entries.is_empty() {
                app.virtual_texture = None;
                app.vt_progress = None;
                app.vt_total_tiles = 0;
                app.virtual_texture_thread = None;
                app.load_current_image_with_cache();
            }
        }
    });
    ui.add_space(4.0);

    let mut threshold = app.settings_manager.get().virtual_texture_threshold;
    if crate::ui_theme::labeled_slider(ui, "VT Threshold", |ui| {
        ui.add(crate::ui_theme::BorderedSlider::new(
            egui::Slider::new(&mut threshold, 4096..=16384).suffix(" px"),
        ))
    })
    .changed()
        && threshold != app.settings_manager.get().virtual_texture_threshold
    {
        let _ = app.settings_manager.update(|settings| {
            settings.virtual_texture_threshold = threshold;
        });
        if !app.image_entries.is_empty() {
            app.virtual_texture = None;
            app.vt_progress = None;
            app.vt_total_tiles = 0;
            app.virtual_texture_thread = None;
            app.load_current_image_with_cache();
        }
    }
    if app.active_graphics_renderer == "wgpu" {
        let configured = app.settings_manager.get().virtual_texture_threshold;
        let effective = app.effective_virtual_texture_threshold();
        if effective < configured {
            ui.horizontal_wrapped(|ui| {
                ui.add_space(8.0);
                ui.label(
                    egui::RichText::new(format!(
                        "WGPU device limit: {} px. This runtime automatically uses {} px as the effective threshold; your saved preference remains {} px.",
                        app.wgpu_graphics_diagnostics
                            .as_ref()
                            .map(|diagnostics| diagnostics.max_texture_dimension_2d())
                            .unwrap_or(effective),
                        effective,
                        configured,
                    ))
                    .small()
                    .weak(),
                );
            });
        }
    }
    ui.add_space(8.0);
}
