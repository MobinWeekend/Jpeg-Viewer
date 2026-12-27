//! A compact color picker laid out in one row: a vertical hue bar, a
//! saturation/value square, and a preview of the chosen color.
use eframe::egui;

const HEIGHT: f32 = 150.0;
const BAR_WIDTH: f32 = 24.0;
const GAP: f32 = 10.0;
const RADIUS: f32 = 8.0;

/// Shows the picker across the available width. Returns `true` when the user
/// changed `rgb`.
pub(crate) fn color_picker(ui: &mut egui::Ui, id: egui::Id, rgb: &mut [u8; 3]) -> bool {
    // Hue and saturation cannot be recovered from black or gray, so remember
    // them for as long as the color stays the one this picker produced.
    let mut hsv = ui
        .data(|data| data.get_temp::<([f32; 3], [u8; 3])>(id))
        .filter(|(_, stored)| stored == rgb)
        .map_or_else(|| rgb_to_hsv(*rgb), |(hsv, _)| hsv);
    let mut changed = false;

    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = GAP;
        let square_width = (ui.available_width() - 2.0 * (BAR_WIDTH + GAP)).max(60.0);
        let outline = egui::Stroke::new(1.0, ui.visuals().weak_text_color().gamma_multiply(0.5));

        // Hue bar, red at the top.
        let (hue_rect, hue) = area(ui, egui::vec2(BAR_WIDTH, HEIGHT), "Hue");
        if let Some(position) = hue.interact_pointer_pos() {
            hsv[0] = fraction(position.y, hue_rect.top(), hue_rect.height());
            changed = true;
        }
        gradient(ui.painter(), hue_rect, 1, |_, y| {
            to_color32(hsv_to_rgb([y, 1.0, 1.0]))
        });

        // Value grows to the right, saturation grows downwards.
        let (square_rect, square) = area(
            ui,
            egui::vec2(square_width, HEIGHT),
            "Saturation and brightness",
        );
        if let Some(position) = square.interact_pointer_pos() {
            hsv[2] = fraction(position.x, square_rect.left(), square_rect.width());
            hsv[1] = fraction(position.y, square_rect.top(), square_rect.height());
            changed = true;
        }
        gradient(ui.painter(), square_rect, 24, |x, y| {
            to_color32(hsv_to_rgb([hsv[0], y, x]))
        });

        if changed {
            *rgb = hsv_to_rgb(hsv);
        }

        let (preview_rect, _) =
            ui.allocate_exact_size(egui::vec2(BAR_WIDTH, HEIGHT), egui::Sense::hover());
        let painter = ui.painter();
        painter.rect_filled(preview_rect, RADIUS, to_color32(*rgb));

        for rect in [hue_rect, square_rect, preview_rect] {
            painter.rect_stroke(rect, RADIUS, outline, egui::StrokeKind::Inside);
        }

        // Hue marker: a triangle on the left edge, pointing at the chosen hue.
        let y = hue_rect.top() + hsv[0] * hue_rect.height();
        let x = hue_rect.left();
        painter.add(egui::Shape::convex_polygon(
            vec![
                egui::pos2(x - 2.0, y - 6.0),
                egui::pos2(x + 9.0, y),
                egui::pos2(x - 2.0, y + 6.0),
            ],
            to_color32(hsv_to_rgb([hsv[0], 1.0, 1.0])),
            egui::Stroke::new(1.5, egui::Color32::WHITE),
        ));

        // Selection ring, dark on bright colors so it stays visible.
        let center = egui::pos2(
            square_rect.left() + hsv[2] * square_rect.width(),
            square_rect.top() + hsv[1] * square_rect.height(),
        );
        let [r, g, b] = rgb.map(f32::from);
        let ring = if 0.299 * r + 0.587 * g + 0.114 * b > 150.0 {
            egui::Color32::BLACK
        } else {
            egui::Color32::WHITE
        };
        painter.circle_stroke(center, 7.0, egui::Stroke::new(1.5, ring));
    });

    ui.data_mut(|data| data.insert_temp(id, (hsv, *rgb)));
    changed
}

fn area(ui: &mut egui::Ui, size: egui::Vec2, name: &str) -> (egui::Rect, egui::Response) {
    let (rect, response) = ui.allocate_exact_size(size, egui::Sense::click_and_drag());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Slider, true, name));
    (rect, response.on_hover_cursor(egui::CursorIcon::Crosshair))
}

fn fraction(position: f32, start: f32, length: f32) -> f32 {
    ((position - start) / length).clamp(0.0, 1.0)
}

/// Fills a rounded rectangle with a color that depends on the position, given
/// as fractions of the width and height.
fn gradient(
    painter: &egui::Painter,
    rect: egui::Rect,
    columns: u32,
    color_at: impl Fn(f32, f32) -> egui::Color32,
) {
    const ROWS: u32 = 48;
    const CORNER_STEPS: u32 = 8;
    let height = rect.height();
    // Evenly spaced rows, plus extra ones that follow the rounded corners.
    let mut rows: Vec<f32> = (0..=ROWS)
        .map(|row| height * row as f32 / ROWS as f32)
        .collect();
    for step in 0..=CORNER_STEPS {
        let angle = std::f32::consts::FRAC_PI_2 * step as f32 / CORNER_STEPS as f32;
        let offset = RADIUS * (1.0 - angle.cos());
        rows.extend([offset, height - offset]);
    }
    rows.sort_by(f32::total_cmp);

    let mut mesh = egui::Mesh::default();
    for &offset in &rows {
        let from_end = offset.min(height - offset).clamp(0.0, RADIUS);
        let inset = RADIUS
            - (RADIUS * RADIUS - (RADIUS - from_end).powi(2))
                .max(0.0)
                .sqrt();
        for column in 0..=columns {
            let x =
                rect.left() + inset + (rect.width() - 2.0 * inset) * column as f32 / columns as f32;
            let position = egui::pos2(x, rect.top() + offset);
            let color = color_at((x - rect.left()) / rect.width(), offset / height);
            mesh.colored_vertex(position, color);
        }
    }
    let stride = columns + 1;
    for row in 0..rows.len() as u32 - 1 {
        for column in 0..columns {
            let top = row * stride + column;
            let bottom = top + stride;
            mesh.add_triangle(top, top + 1, bottom);
            mesh.add_triangle(bottom, top + 1, bottom + 1);
        }
    }
    painter.add(mesh);
}

fn to_color32([r, g, b]: [u8; 3]) -> egui::Color32 {
    egui::Color32::from_rgb(r, g, b)
}

/// Converts hue, saturation and value (all 0 to 1) to sRGB.
fn hsv_to_rgb([h, s, v]: [f32; 3]) -> [u8; 3] {
    [5.0_f32, 3.0, 1.0].map(|offset| {
        let k = (offset + h * 6.0) % 6.0;
        let channel = v - v * s * k.min(4.0 - k).clamp(0.0, 1.0);
        (channel * 255.0).round() as u8
    })
}

fn rgb_to_hsv(rgb: [u8; 3]) -> [f32; 3] {
    let [r, g, b] = rgb.map(|channel| f32::from(channel) / 255.0);
    let max = r.max(g).max(b);
    let delta = max - r.min(g).min(b);
    let sector = if delta == 0.0 {
        0.0
    } else if max == r {
        ((g - b) / delta).rem_euclid(6.0)
    } else if max == g {
        (b - r) / delta + 2.0
    } else {
        (r - g) / delta + 4.0
    };
    let saturation = if max == 0.0 { 0.0 } else { delta / max };
    [sector / 6.0, saturation, max]
}

#[cfg(test)]
mod tests {
    use super::{hsv_to_rgb, rgb_to_hsv};

    #[test]
    fn colors_survive_the_round_trip_through_hsv() {
        for rgb in [
            [0, 0, 0],
            [255, 255, 255],
            [255, 0, 0],
            [0, 255, 0],
            [0, 0, 255],
            [187, 176, 176],
            [18, 52, 86],
            [200, 10, 150],
        ] {
            assert_eq!(hsv_to_rgb(rgb_to_hsv(rgb)), rgb);
        }
    }
}
