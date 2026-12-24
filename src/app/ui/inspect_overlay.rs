//! The Inspect Channels window: channel selection, rendering style and the
//! exact values of the pixel under the pointer.
use crate::app::types::ViewerApp;
use eframe::egui;

const NAMES: [&str; 4] = ["Red", "Green", "Blue", "Alpha"];
const LETTERS: [&str; 4] = ["R", "G", "B", "A"];
const COLORS: [egui::Color32; 4] = [
    egui::Color32::from_rgb(232, 72, 72),
    egui::Color32::from_rgb(72, 190, 92),
    egui::Color32::from_rgb(56, 146, 245),
    egui::Color32::from_rgb(160, 160, 160),
];

const WINDOW_WIDTH: f32 = 320.0;
#[cfg(target_os = "macos")]
const DESELECT_KEY: &str = "Cmd";
#[cfg(not(target_os = "macos"))]
const DESELECT_KEY: &str = "Ctrl";

/// Click isolates a channel, Shift + click adds it and Ctrl/Cmd + click removes
/// it. The last channel always stays on.
fn choose(mut channels: [bool; 4], index: usize, add: bool, remove: bool) -> [bool; 4] {
    if remove {
        channels[index] = false;
        if channels == [false; 4] {
            channels[index] = true;
        }
    } else if add {
        channels[index] = true;
    } else {
        channels = std::array::from_fn(|i| i == index);
    }
    channels
}

pub(super) fn render_inspect_window(app: &mut ViewerApp, ctx: &egui::Context, top: f32) {
    let mut open = true;
    egui::Window::new("Inspect channels")
        .id(egui::Id::unique("inspect_channels_window"))
        .open(&mut open)
        .resizable(false)
        .pivot(egui::Align2::CENTER_TOP)
        .default_pos(egui::pos2(app.main_view_rect(ctx).center().x, top))
        .constrain_to(crate::app::ui::main_window_surface_rect(ctx))
        .show(ctx, |ui| window_contents(app, ctx, ui));
    if !open {
        app.toggle_inspect_mode(ctx);
    }
}

fn window_contents(app: &mut ViewerApp, ctx: &egui::Context, ui: &mut egui::Ui) {
    // A fixed width, with every row always present, keeps the window steady.
    ui.set_width(WINDOW_WIDTH);
    let before = (app.inspect_channels, app.inspect_colorized);

    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        let all = app.inspect_channels == [true; 4];
        if ui
            .selectable_label(all, "All")
            .on_hover_text("Show the normal image")
            .clicked()
        {
            app.inspect_channels = [true; 4];
        }
        for index in 0..4 {
            let on = app.inspect_channels[index];
            let color = if on {
                COLORS[index]
            } else {
                ui.visuals().weak_text_color()
            };
            let label = egui::RichText::new(format!("● {}", NAMES[index])).color(color);
            if ui.selectable_label(on, label).clicked() {
                let (add, remove) =
                    ui.input(|input| (input.modifiers.shift, input.modifiers.command));
                app.inspect_channels = choose(app.inspect_channels, index, add, remove);
            }
        }
    });

    // Only a single color channel can be tinted; alpha is always grayscale.
    let solo = app.inspect_channels.iter().filter(|on| **on).count() == 1;
    ui.add_enabled_ui(solo && !app.inspect_channels[3], |ui| {
        ui.horizontal(|ui| {
            ui.label("View as");
            ui.selectable_value(&mut app.inspect_colorized, false, "Grayscale");
            ui.selectable_value(&mut app.inspect_colorized, true, "Tinted");
        });
    });

    ui.separator();
    pixel_readout(app, ctx, ui);
    ui.separator();
    ui.small(format!(
        "Click: only that channel\nShift + click: add a channel\n{DESELECT_KEY} + click: remove a channel"
    ));

    if before != (app.inspect_channels, app.inspect_colorized) {
        app.refresh_inspect_texture(ctx);
    }
}

fn pixel_readout(app: &ViewerApp, ctx: &egui::Context, ui: &mut egui::Ui) {
    let pixel = ctx
        .input(|input| input.pointer.hover_pos())
        // Menus and toolbars above the picture hide the pixel beneath them.
        .filter(|position| {
            ctx.layer_id_at(*position)
                .is_none_or(|layer| layer.order == egui::Order::Background)
        })
        .zip(app.image_rect)
        .zip(app.inspect_source.as_ref())
        .and_then(|((position, rect), source)| {
            if !rect.contains(position) || !app.main_view_rect(ctx).contains(position) {
                return None;
            }
            let relative = (position - rect.min) / rect.size();
            let x = ((relative.x * source.width() as f32) as u32).min(source.width() - 1);
            let y = ((relative.y * source.height() as f32) as u32).min(source.height() - 1);
            Some((x, y, source.get_pixel(x, y).0))
        });
    ui.horizontal(|ui| {
        let (rect, _) = ui.allocate_exact_size(egui::Vec2::splat(16.0), egui::Sense::hover());
        let fill = pixel.map_or(egui::Color32::TRANSPARENT, |(_, _, [r, g, b, a])| {
            egui::Color32::from_rgba_unmultiplied(r, g, b, a)
        });
        ui.painter().rect(
            rect,
            3.0,
            fill,
            egui::Stroke::new(1.0, ui.visuals().weak_text_color()),
            egui::StrokeKind::Inside,
        );
        let (hex, position) = match pixel {
            Some((x, y, [r, g, b, _])) => {
                (format!("#{r:02X}{g:02X}{b:02X}"), format!("x {x}, y {y}"))
            }
            None => ("#------".to_owned(), "x -, y -".to_owned()),
        };
        ui.label(egui::RichText::new(hex).monospace());
        ui.weak(position);
    });
    for index in 0..4 {
        let value = pixel.map(|(_, _, values)| values[index]);
        ui.horizontal(|ui| {
            ui.label(egui::RichText::new(LETTERS[index]).monospace());
            let (rect, _) = ui.allocate_exact_size(egui::vec2(250.0, 8.0), egui::Sense::hover());
            ui.painter()
                .rect_filled(rect, 2.0, ui.visuals().extreme_bg_color);
            ui.painter().rect_stroke(
                rect,
                2.0,
                ui.visuals().widgets.noninteractive.bg_stroke,
                egui::StrokeKind::Inside,
            );
            let mut bar = rect;
            bar.set_width(rect.width() * f32::from(value.unwrap_or(0)) / 255.0);
            ui.painter().rect_filled(bar, 2.0, COLORS[index]);
            let text = value.map_or_else(|| "  -".to_owned(), |value| format!("{value:>3}"));
            ui.label(egui::RichText::new(text).monospace());
        });
    }
}

#[cfg(test)]
mod tests {
    use super::choose;

    #[test]
    fn click_isolates_shift_adds_and_ctrl_removes() {
        let solo = choose([true; 4], 1, false, false);
        assert_eq!(solo, [false, true, false, false]);
        let pair = choose(solo, 0, true, false);
        assert_eq!(pair, [true, true, false, false]);
        assert_eq!(choose(pair, 0, true, false), pair);
        assert_eq!(choose(pair, 0, false, true), solo);
        assert_eq!(choose(solo, 2, false, true), solo);
        // The last channel cannot be removed.
        assert_eq!(choose(solo, 1, false, true), solo);
    }
}
