//! Interactive tone curve widget for the Edit sidebar.
use crate::app::edit::session::Curve;
use eframe::egui;
use std::sync::Arc;

const CHANNELS: [&str; 4] = ["RGB", "Red", "Green", "Blue"];
const GRAB_RADIUS: f32 = 10.0;
type Histogram = [[u32; 256]; 3];
type Preset = (&'static str, &'static [[u8; 2]]);

const PRESETS: [Preset; 4] = [
    ("Brighten", &[[0, 0], [128, 160], [255, 255]]),
    ("Darken", &[[0, 0], [128, 96], [255, 255]]),
    ("More contrast", &[[0, 0], [64, 48], [192, 208], [255, 255]]),
    ("Less contrast", &[[0, 0], [64, 80], [192, 176], [255, 255]]),
];

fn channel_color(ui: &egui::Ui, channel: usize) -> egui::Color32 {
    match channel {
        1 => egui::Color32::from_rgb(232, 72, 72),
        2 => egui::Color32::from_rgb(72, 190, 92),
        3 => egui::Color32::from_rgb(56, 146, 245),
        _ => ui.visuals().strong_text_color(),
    }
}

/// Histogram of the unadjusted working image, recomputed only when it changes.
pub(super) fn cached_histogram(
    ctx: &egui::Context,
    image: &Arc<image::RgbaImage>,
) -> Arc<Histogram> {
    let id = egui::Id::unique("edit_curve_histogram");
    let key = (Arc::as_ptr(image) as usize, image.dimensions());
    if let Some((cached_key, histogram)) =
        ctx.data(|data| data.get_temp::<((usize, (u32, u32)), Arc<Histogram>)>(id))
        && cached_key == key
    {
        return histogram;
    }
    // A sparse sample is plenty for a background graph and stays instant.
    let step = (image.as_raw().len() / 4 / 250_000).max(1);
    let mut histogram = [[0; 256]; 3];
    for pixel in image.pixels().step_by(step) {
        for channel in 0..3 {
            histogram[channel][usize::from(pixel[channel])] += 1;
        }
    }
    let histogram = Arc::new(histogram);
    ctx.data_mut(|data| data.insert_temp(id, (key, histogram.clone())));
    histogram
}

/// Returns (changed, dragged, released), matching the adjustment sliders.
pub(super) fn curve_editor(
    ui: &mut egui::Ui,
    curves: &mut [Curve; 4],
    histogram: Option<&Histogram>,
) -> (bool, bool, bool) {
    let channel_id = ui.scope_id().with("curve_channel");
    let drag_id = ui.scope_id().with("curve_drag_point");
    let mut channel = ui
        .data(|data| data.get_temp::<usize>(channel_id))
        .unwrap_or(0);
    channel = channel.min(3);
    let before = *curves;

    ui.horizontal(|ui| {
        for (index, name) in CHANNELS.iter().enumerate() {
            // A bullet marks channels whose curve has been edited.
            let label = if curves[index].is_identity() {
                (*name).to_owned()
            } else {
                format!("{name} •")
            };
            let text = egui::RichText::new(label).color(channel_color(ui, index));
            if ui.selectable_label(channel == index, text).clicked() {
                channel = index;
            }
        }
    });
    ui.data_mut(|data| data.insert_temp(channel_id, channel));
    let mut curve = curves[channel];

    let side = ui.available_width().clamp(120.0, 320.0);
    let (rect, response) =
        ui.allocate_exact_size(egui::Vec2::splat(side), egui::Sense::click_and_drag());
    let plot = rect.shrink(6.0);
    let to_screen = |point: [u8; 2]| {
        egui::pos2(
            plot.left() + plot.width() * f32::from(point[0]) / 255.0,
            plot.bottom() - plot.height() * f32::from(point[1]) / 255.0,
        )
    };
    let to_value = |position: egui::Pos2| {
        let x = ((position.x - plot.left()) / plot.width() * 255.0).clamp(0.0, 255.0);
        let y = ((plot.bottom() - position.y) / plot.height() * 255.0).clamp(0.0, 255.0);
        [x.round() as u8, y.round() as u8]
    };
    let nearest = |curve: &Curve, position: egui::Pos2| {
        curve
            .points()
            .iter()
            .enumerate()
            .map(|(index, point)| (index, to_screen(*point).distance(position)))
            .filter(|(_, distance)| *distance <= GRAB_RADIUS)
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(index, _)| index)
    };

    let pointer = response.interact_pointer_pos();
    let primary = egui::PointerButton::Primary;
    if response.drag_started_by(primary) {
        let origin = ui.input(|input| input.pointer.press_origin()).or(pointer);
        if let Some(origin) = origin {
            let grabbed = nearest(&curve, origin).or_else(|| {
                let [x, y] = to_value(origin);
                curve.insert(x, y)
            });
            if let Some(index) = grabbed {
                ui.data_mut(|data| data.insert_temp(drag_id, index));
            }
        }
    }
    let mut active = ui.data(|data| data.get_temp::<usize>(drag_id));
    if response.dragged_by(primary)
        && let (Some(index), Some(position)) = (active, pointer)
    {
        let [x, y] = to_value(position);
        curve.move_point(index, x, y);
    }
    if let Some(position) = pointer {
        if response.double_clicked() || response.secondary_clicked() {
            if let Some(index) = nearest(&curve, position) {
                curve.remove(index);
            }
        } else if response.clicked() && nearest(&curve, position).is_none() {
            let [x, y] = to_value(position);
            curve.insert(x, y);
        }
    }
    let released = response.drag_stopped();
    if released {
        ui.data_mut(|data| data.remove::<usize>(drag_id));
    }

    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 4.0, ui.visuals().extreme_bg_color);
    let color = channel_color(ui, channel);
    if let Some(histogram) = histogram {
        let bins: [u32; 256] = std::array::from_fn(|i| match channel {
            0 => (histogram[0][i] + histogram[1][i] + histogram[2][i]) / 3,
            _ => histogram[channel - 1][i],
        });
        let peak = bins[1..255].iter().copied().max().unwrap_or(0).max(1) as f32;
        let fill = color.gamma_multiply(0.18);
        let width = plot.width() / 256.0;
        for (i, count) in bins.iter().enumerate() {
            let height = (*count as f32 / peak).min(1.0) * plot.height();
            let left = plot.left() + i as f32 * width;
            painter.rect_filled(
                egui::Rect::from_min_max(
                    egui::pos2(left, plot.bottom() - height),
                    egui::pos2(left + width, plot.bottom()),
                ),
                0.0,
                fill,
            );
        }
    }
    let grid = egui::Stroke::new(1.0, ui.visuals().weak_text_color().gamma_multiply(0.35));
    for step in 0..=4 {
        let t = step as f32 / 4.0;
        painter.vline(plot.left() + plot.width() * t, plot.y_range(), grid);
        painter.hline(plot.x_range(), plot.top() + plot.height() * t, grid);
    }
    painter.line_segment([plot.left_bottom(), plot.right_top()], grid);

    let line = curve
        .lut()
        .iter()
        .enumerate()
        .map(|(x, y)| {
            egui::pos2(
                plot.left() + plot.width() * x as f32 / 255.0,
                plot.bottom() - plot.height() * y / 255.0,
            )
        })
        .collect();
    painter.add(egui::Shape::line(line, egui::Stroke::new(2.0, color)));

    active = active.or_else(|| {
        response
            .hover_pos()
            .and_then(|position| nearest(&curve, position))
    });
    for (index, point) in curve.points().iter().enumerate() {
        let radius = if active == Some(index) { 6.0 } else { 4.0 };
        painter.circle(
            to_screen(*point),
            radius,
            ui.visuals().extreme_bg_color,
            egui::Stroke::new(2.0, color),
        );
    }
    if response.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::Crosshair);
    }

    let readout = active
        .and_then(|index| curve.points().get(index).copied())
        .or_else(|| response.hover_pos().map(to_value));
    match readout {
        Some([input, output]) => ui.small(format!("Input {input}   Output {output}")),
        None => ui.small("Click to add a point. Double-click or right-click removes it."),
    };

    ui.horizontal_wrapped(|ui| {
        for (name, points) in PRESETS {
            if crate::app::ui::small_button(ui, name).clicked() {
                curve = Curve::from_points(points);
            }
        }
    });
    ui.horizontal_wrapped(|ui| {
        if crate::app::ui::small_button(ui, "Reset this curve").clicked() {
            curve = Curve::default();
        }
        if crate::app::ui::small_button(ui, "Reset all curves").clicked() {
            *curves = [Curve::default(); 4];
            curve = Curve::default();
        }
    });

    curves[channel] = curve;
    (*curves != before, response.dragged(), released)
}
