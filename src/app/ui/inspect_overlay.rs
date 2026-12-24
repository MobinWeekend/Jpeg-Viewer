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
const PALETTE_LIMIT: usize = 48;
const SWATCH_SIZE: f32 = 22.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Sample {
    x: u32,
    y: u32,
    rgba: [u8; 4],
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum PickState {
    /// The readout follows the pointer.
    #[default]
    Live,
    /// The next click on the image picks a color.
    Armed,
    /// The readout holds the last picked color.
    Fixed,
}

/// Color picking state. The palette lasts until the application closes.
#[derive(Default)]
pub(crate) struct InspectPicker {
    pub(crate) state: PickState,
    picked: Option<Sample>,
    palette: Vec<[u8; 4]>,
}

impl InspectPicker {
    fn pick(&mut self, sample: Sample) {
        self.picked = Some(sample);
        self.state = PickState::Fixed;
        if !self.palette.contains(&sample.rgba) {
            if self.palette.len() == PALETTE_LIMIT {
                self.palette.remove(0);
            }
            self.palette.push(sample.rgba);
        }
    }

    fn end(&mut self) {
        self.state = PickState::Live;
        self.picked = None;
    }

    /// What the readout shows, given the pixel under the pointer.
    fn shown(&self, hovered: Option<Sample>) -> Option<Sample> {
        match self.state {
            PickState::Live => hovered,
            PickState::Armed => hovered.or(self.picked),
            PickState::Fixed => self.picked,
        }
    }
}

fn hex([r, g, b, a]: [u8; 4]) -> String {
    if a == 255 {
        format!("#{r:02X}{g:02X}{b:02X}")
    } else {
        format!("#{r:02X}{g:02X}{b:02X}{a:02X}")
    }
}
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
    let hovered = hovered_sample(app, ctx);
    if app.inspect_picker.state == PickState::Armed && hovered.is_some() {
        ctx.set_cursor_icon(egui::CursorIcon::Crosshair);
        let clicked = ctx.input(|input| input.pointer.primary_clicked());
        if clicked && let Some(sample) = hovered {
            app.inspect_picker.pick(sample);
        }
    }
    picker_controls(&mut app.inspect_picker, ui);
    pixel_readout(app.inspect_picker.shown(hovered), ui);
    ui.separator();
    ui.small(format!(
        "Click: only that channel\nShift + click: add a channel\n{DESELECT_KEY} + click: remove a channel\n\
         Palette: click copies the hex value, right-click removes the color"
    ));
    ui.separator();
    palette(&mut app.inspect_picker, ui);

    if before != (app.inspect_channels, app.inspect_colorized) {
        app.refresh_inspect_texture(ctx);
    }
}

fn hovered_sample(app: &ViewerApp, ctx: &egui::Context) -> Option<Sample> {
    let position = ctx.input(|input| input.pointer.hover_pos())?;
    // Menus, windows and toolbars above the picture hide the pixel beneath them.
    if egui::Popup::is_any_open(ctx)
        || ctx
            .layer_id_at(position)
            .is_some_and(|layer| layer.order != egui::Order::Background)
    {
        return None;
    }
    let (rect, source) = (app.image_rect?, app.inspect_source.as_ref()?);
    if !rect.contains(position) || !app.main_view_rect(ctx).contains(position) {
        return None;
    }
    let relative = (position - rect.min) / rect.size();
    let x = ((relative.x * source.width() as f32) as u32).min(source.width() - 1);
    let y = ((relative.y * source.height() as f32) as u32).min(source.height() - 1);
    Some(Sample {
        x,
        y,
        rgba: source.get_pixel(x, y).0,
    })
}

fn picker_controls(picker: &mut InspectPicker, ui: &mut egui::Ui) {
    ui.horizontal(|ui| {
        let armed = picker.state == PickState::Armed;
        if ui
            .add(egui::Button::new("Pick color").selected(armed))
            .on_hover_text("Then click a pixel on the image")
            .clicked()
        {
            picker.state = PickState::Armed;
        }
        let picking = picker.state != PickState::Live;
        if ui
            .add_enabled(picking, egui::Button::new("End picking"))
            .on_hover_text("Follow the pointer again")
            .clicked()
        {
            picker.end();
        }
    });
    ui.small(match picker.state {
        PickState::Live => "Following the pointer",
        PickState::Armed => "Click a pixel on the image",
        PickState::Fixed => "Holding the picked color",
    });
}

fn palette(picker: &mut InspectPicker, ui: &mut egui::Ui) {
    ui.label("Palette");
    let mut remove = None;
    ui.horizontal_wrapped(|ui| {
        // Reserve a row even while empty so the first pick does not resize.
        ui.set_min_height(SWATCH_SIZE);
        if picker.palette.is_empty() {
            ui.weak("Picked colors appear here.");
        }
        for (index, rgba) in picker.palette.iter().enumerate() {
            let [r, g, b, a] = *rgba;
            let value = hex(*rgba);
            let (rect, response) =
                ui.allocate_exact_size(egui::Vec2::splat(SWATCH_SIZE), egui::Sense::click());
            response.widget_info(|| {
                egui::WidgetInfo::labeled(egui::Role::Button, true, value.as_str())
            });
            let outline = if response.hovered() { 2.0 } else { 1.0 };
            ui.painter().rect(
                rect,
                4.0,
                egui::Color32::from_rgba_unmultiplied(r, g, b, a),
                egui::Stroke::new(outline, ui.visuals().text_color()),
                egui::StrokeKind::Inside,
            );
            let response = response.on_hover_text(value.as_str());
            if response.clicked() {
                ui.ctx().copy_text(value.clone());
                crate::app::ui::notify(format!("Copied {value}"));
            }
            if response.secondary_clicked() {
                remove = Some(index);
            }
        }
    });
    if let Some(index) = remove {
        picker.palette.remove(index);
    }
}

fn pixel_readout(sample: Option<Sample>, ui: &mut egui::Ui) {
    let pixel = sample.map(|sample| (sample.x, sample.y, sample.rgba));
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
    use super::{InspectPicker, PickState, Sample, choose, hex};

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

    #[test]
    fn picking_holds_the_color_and_fills_the_palette() {
        let sample = |rgba| Sample { x: 1, y: 2, rgba };
        let red = sample([255, 0, 0, 255]);
        let blue = sample([0, 0, 255, 128]);
        let mut picker = InspectPicker::default();
        assert_eq!(picker.shown(Some(red)), Some(red));
        picker.pick(red);
        assert_eq!(picker.state, PickState::Fixed);
        assert_eq!(picker.shown(Some(blue)), Some(red));
        picker.state = PickState::Armed;
        assert_eq!(picker.shown(Some(blue)), Some(blue));
        picker.pick(blue);
        picker.pick(red);
        assert_eq!(picker.palette, [red.rgba, blue.rgba]);
        picker.end();
        assert_eq!(picker.shown(None), None);
        assert_eq!(hex(blue.rgba), "#0000FF80");
    }
}
