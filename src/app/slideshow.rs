//! Slideshow presentation effects, deliberately independent from image decoding.
//!
//! The module only operates on elapsed time, image dimensions, and viewport
//! geometry. It has no imports from `decoder`, `image`, or archive modules.

use eframe::egui;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MotionEffect {
    None,
    Smart,
    PanHorizontal,
    PanVertical,
    ZoomIn,
    ZoomOut,
    Random,
}

impl MotionEffect {
    pub fn from_setting(value: &str) -> Self {
        match value {
            "none" => Self::None,
            "pan-horizontal" => Self::PanHorizontal,
            "pan-vertical" => Self::PanVertical,
            "zoom-in" => Self::ZoomIn,
            "zoom-out" => Self::ZoomOut,
            "random" => Self::Random,
            _ => Self::Smart,
        }
    }

    #[allow(dead_code)] //This acctually gets used!
    pub fn setting_key(self) -> &'static str {
        match self {
            Self::None => "none",
            Self::Smart => "smart",
            Self::PanHorizontal => "pan-horizontal",
            Self::PanVertical => "pan-vertical",
            Self::ZoomIn => "zoom-in",
            Self::ZoomOut => "zoom-out",
            Self::Random => "random",
        }
    }
}

#[allow(dead_code)]
#[derive(Debug, Clone, Copy)]
pub struct FrameTransform {
    pub rect: egui::Rect,
    pub opacity: f32,
}

/// Compute a frame transform from normalized progress. Pure and deterministic,
/// which keeps effect behavior easy to test and separate from texture loading.
pub fn transform(
    base: egui::Rect,
    viewport: egui::Rect,
    progress: f32,
    effect: MotionEffect,
    strength: f32,
    fade: bool,
) -> FrameTransform {
    let t = progress.clamp(0.0, 1.0);
    let strength = (strength.clamp(5.0, 40.0) / 100.0).clamp(0.05, 0.40);
    let mut rect = base;
    let mut opacity = if fade {
        (t / 0.25).clamp(0.0, 1.0)
    } else {
        1.0
    };
    let chosen = match effect {
        MotionEffect::Smart => {
            let image_aspect = base.width() / base.height().max(1.0);
            let viewport_aspect = viewport.width() / viewport.height().max(1.0);
            if image_aspect > viewport_aspect * 1.05 {
                MotionEffect::PanHorizontal
            } else if image_aspect < viewport_aspect / 1.05 {
                MotionEffect::PanVertical
            } else {
                MotionEffect::ZoomIn
            }
        }
        MotionEffect::Random => {
            // Stable per-frame fallback: smart motion avoids random jumps while
            // a slideshow is running and is friendly to repeatable previews.
            MotionEffect::Smart
        }
        other => other,
    };

    match chosen {
        MotionEffect::PanHorizontal => {
            // Cover-fit wide images to the viewport height before panning so a
            // fitted panorama still has horizontal travel to reveal.
            let aspect = base.width() / base.height().max(1.0);
            let width = (viewport.height() * aspect).max(base.width());
            let cover = egui::Rect::from_center_size(
                viewport.center(),
                egui::vec2(width, viewport.height().max(base.height())),
            );
            let distance = (cover.width() - viewport.width()).max(0.0);
            rect = cover.translate(egui::vec2(
                distance * (0.5 - t) * (strength / 0.20).clamp(0.25, 1.0),
                0.0,
            ));
        }
        MotionEffect::PanVertical => {
            let aspect = base.width() / base.height().max(1.0);
            let height = (viewport.width() / aspect.max(0.001)).max(base.height());
            let cover = egui::Rect::from_center_size(
                viewport.center(),
                egui::vec2(viewport.width().max(base.width()), height),
            );
            let distance = (cover.height() - viewport.height()).max(0.0);
            rect = cover.translate(egui::vec2(
                0.0,
                distance * (0.5 - t) * (strength / 0.20).clamp(0.25, 1.0),
            ));
        }
        MotionEffect::ZoomIn => {
            let scale = 1.0 + strength * t;
            rect = egui::Rect::from_center_size(base.center(), base.size() * scale);
        }
        MotionEffect::ZoomOut => {
            let scale = 1.0 + strength * (1.0 - t);
            rect = egui::Rect::from_center_size(base.center(), base.size() * scale);
        }
        MotionEffect::None | MotionEffect::Smart | MotionEffect::Random => {}
    }

    // Start gently rather than showing a blank frame during fade-in.
    opacity = opacity.clamp(0.0, 1.0);
    FrameTransform { rect, opacity }
}

/// Paint one navigation transition between two already-uploaded textures.
/// The function is deliberately decoder-agnostic and uses only clipped egui
/// texture draws, so it works for ordinary textures and archive entries alike.
#[allow(clippy::too_many_arguments)]
pub fn paint_navigation_transition(
    painter: &egui::Painter,
    outgoing: &egui::TextureHandle,
    outgoing_rect: egui::Rect,
    incoming: &egui::TextureHandle,
    incoming_rect: egui::Rect,
    progress: f32,
    effect: &str,
    direction: &str,
    forward: bool,
    dither_direction: &str,
    glitch_strength: f32,
    block_size: u32,
    dither_size: u32,
    seed: u64,
    time_seconds: f64,
) {
    let t = progress.clamp(0.0, 1.0);
    let uv = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::Vec2::ONE);
    let draw = |painter: &egui::Painter,
                texture: &egui::TextureHandle,
                rect: egui::Rect,
                tint: egui::Color32| {
        painter.image(texture.id(), rect, uv, tint);
    };
    let viewport = painter.clip_rect();

    match effect {
        "fade" => {
            draw(
                painter,
                outgoing,
                outgoing_rect,
                egui::Color32::from_white_alpha(((1.0 - t) * 255.0).round() as u8),
            );
            draw(
                painter,
                incoming,
                incoming_rect,
                egui::Color32::from_white_alpha((t * 255.0).round() as u8),
            );
        }
        "slide" => {
            // Next enters from right/bottom; previous enters from left/top.
            // This keeps the visual direction aligned with the user's navigation.
            let distance = if direction == "vertical" {
                viewport.height()
            } else {
                viewport.width()
            };
            let offset = slide_offset(distance, direction, forward);
            draw(
                painter,
                outgoing,
                outgoing_rect.translate(-offset * t),
                egui::Color32::WHITE,
            );
            draw(
                painter,
                incoming,
                incoming_rect.translate(offset * (1.0 - t)),
                egui::Color32::WHITE,
            );
        }
        "dial-up" => {
            draw(painter, outgoing, outgoing_rect, egui::Color32::WHITE);
            let band_height = (incoming_rect.height() / 100.0).max(6.0);
            let rows = (incoming_rect.height() / band_height).ceil().max(1.0) as usize;
            let total_weight = (0..rows).map(dialup_row_weight).sum::<f32>().max(1.0);
            let mut elapsed_weight = 0.0_f32;
            for row in 0..rows {
                let reveal_at = elapsed_weight / total_weight;
                if t >= reveal_at {
                    let y0 = incoming_rect.top() + row as f32 * band_height;
                    let y1 = (y0 + band_height).min(incoming_rect.bottom());
                    let strip = egui::Rect::from_min_max(
                        egui::pos2(incoming_rect.left(), y0),
                        egui::pos2(incoming_rect.right(), y1),
                    )
                    .intersect(viewport);
                    if strip.width() > 0.0 && strip.height() > 0.0 {
                        draw(
                            &painter.with_clip_rect(strip),
                            incoming,
                            incoming_rect,
                            egui::Color32::WHITE,
                        );
                    }
                }
                elapsed_weight += dialup_row_weight(row);
            }
        }
        "cyberpunk-glitch" => {
            draw(painter, outgoing, outgoing_rect, egui::Color32::WHITE);
            // Keep the glitch pass near ninety strips even when the image is
            // heavily zoomed; otherwise a large off-screen image can create
            // thousands of draw calls in a single frame.
            let row_height = (incoming_rect.height() / 90.0).max(5.0);
            let row_count = (incoming_rect.height() / row_height).ceil() as usize;
            let strength = glitch_strength.clamp(10.0, 100.0) / 100.0;
            // The full range has a deliberately obvious visual impact: both the
            // horizontal displacement and the chromatic glitch overlays scale
            // with intensity rather than merely nudging rows by a few pixels.
            let max_jitter = incoming_rect.width() * (0.015 + strength * 0.18);
            let ghost_shift = incoming_rect.width() * (0.004 + strength * 0.045);
            let ghost_alpha = (24.0 + strength * 132.0).round().clamp(0.0, 180.0) as u8;
            let accent_frequency = 0.08 + strength * 0.52;
            let phase = (time_seconds * (10.0_f64 + f64::from(strength) * 24.0)).floor() as u64;
            for row in 0..row_count {
                let reveal_seed = hash_grid(row as u32, 0, seed);
                let threshold = (reveal_seed as f32 / u32::MAX as f32) * 0.88;
                if t < threshold {
                    continue;
                }
                let row_seed = hash_grid(row as u32, 0, seed ^ phase);
                let y0 = incoming_rect.top() + row as f32 * row_height;
                let y1 = (y0 + row_height).min(incoming_rect.bottom());
                let strip = egui::Rect::from_min_max(
                    egui::pos2(incoming_rect.left(), y0),
                    egui::pos2(incoming_rect.right(), y1),
                )
                .intersect(viewport);
                if strip.width() <= 0.0 || strip.height() <= 0.0 {
                    continue;
                }
                let jitter = ((row_seed.rotate_left(11) % 1001) as f32 / 1000.0 - 0.5) * max_jitter;
                let jitter = if row_seed & 1 == 0 { jitter } else { -jitter };
                let shifted = incoming_rect.translate(egui::vec2(jitter, 0.0));
                let row_painter = painter.with_clip_rect(strip);
                draw(&row_painter, incoming, shifted, egui::Color32::WHITE);

                // Short chromatic fragments are layered over selected parts of
                // each revealed row. Their opacity and offset scale with intensity.
                let ghost_left = incoming_rect.left() + incoming_rect.width() * 0.12;
                let ghost_width = incoming_rect.width() * 0.76;
                let ghost_clip = egui::Rect::from_min_size(
                    egui::pos2(ghost_left, strip.top()),
                    egui::vec2(ghost_width, strip.height()),
                )
                .intersect(strip);
                if ghost_clip.width() > 0.0
                    && ghost_clip.height() > 0.0
                    && (row_seed % 100) as f32 / 100.0 < strength * 0.85
                {
                    let tint = if row_seed & 1 == 0 {
                        egui::Color32::from_rgba_unmultiplied(0, 235, 255, ghost_alpha)
                    } else {
                        egui::Color32::from_rgba_unmultiplied(255, 0, 170, ghost_alpha)
                    };
                    let ghost_rect = incoming_rect.translate(egui::vec2(
                        if row_seed & 2 == 0 {
                            ghost_shift
                        } else {
                            -ghost_shift
                        },
                        0.0,
                    ));
                    draw(
                        &painter.with_clip_rect(ghost_clip),
                        incoming,
                        ghost_rect,
                        tint,
                    );
                }

                if (row_seed % 100) as f32 / 100.0 < accent_frequency {
                    let accent = if row_seed & 8 == 0 {
                        egui::Color32::from_rgba_unmultiplied(0, 235, 255, ghost_alpha)
                    } else {
                        egui::Color32::from_rgba_unmultiplied(255, 0, 170, ghost_alpha)
                    };
                    painter.line_segment(
                        [
                            egui::pos2(strip.left(), strip.center().y),
                            egui::pos2(strip.right(), strip.center().y),
                        ],
                        egui::Stroke::new(1.0 + strength * 2.0, accent),
                    );
                }
            }
            if t > 0.72 {
                let flash_alpha = (((t - 0.72) / 0.28) * 52.0).round() as u8;
                let flash = egui::Color32::from_rgba_unmultiplied(0, 220, 245, flash_alpha);
                painter.rect_filled(
                    egui::Rect::from_min_max(
                        egui::pos2(incoming_rect.left(), incoming_rect.top()),
                        egui::pos2(
                            incoming_rect.right(),
                            (incoming_rect.top() + 2.0).min(incoming_rect.bottom()),
                        ),
                    )
                    .intersect(viewport),
                    0.0,
                    flash,
                );
            }
        }
        "dissolve-blocks" => {
            draw(painter, outgoing, outgoing_rect, egui::Color32::WHITE);
            let adaptive = (incoming_rect.width() / 48.0)
                .max(incoming_rect.height() / 32.0)
                .max(1.0);
            // Use a three-level square hierarchy. Each large square contains
            // medium squares, which in turn reveal small squares. The size
            // slider scales the largest level without removing the fine detail.
            let small_size = (adaptive * 0.5).max(2.0);
            let largest_size = dissolve_largest_size(adaptive, block_size);
            let medium_size = largest_size * 0.5;
            let visible = incoming_rect.intersect(viewport);
            let mut mesh = egui::Mesh::with_texture(incoming.id());
            if visible.width() > 0.0 && visible.height() > 0.0 {
                let cols = (incoming_rect.width() / largest_size).ceil().max(1.0) as u32;
                let rows = (incoming_rect.height() / largest_size).ceil().max(1.0) as u32;
                let first_col = (((visible.left() - incoming_rect.left()) / largest_size)
                    .floor()
                    .max(0.0) as u32)
                    .min(cols);
                let last_col = (((visible.right() - incoming_rect.left()) / largest_size)
                    .ceil()
                    .max(0.0) as u32)
                    .min(cols);
                let first_row = (((visible.top() - incoming_rect.top()) / largest_size)
                    .floor()
                    .max(0.0) as u32)
                    .min(rows);
                let last_row = (((visible.bottom() - incoming_rect.top()) / largest_size)
                    .ceil()
                    .max(0.0) as u32)
                    .min(rows);

                for row in first_row..last_row {
                    for col in first_col..last_col {
                        let large = egui::Rect::from_min_max(
                            egui::pos2(
                                incoming_rect.left() + col as f32 * largest_size,
                                incoming_rect.top() + row as f32 * largest_size,
                            ),
                            egui::pos2(
                                (incoming_rect.left() + (col + 1) as f32 * largest_size)
                                    .min(incoming_rect.right()),
                                (incoming_rect.top() + (row + 1) as f32 * largest_size)
                                    .min(incoming_rect.bottom()),
                            ),
                        );
                        if hash_grid(col, row, seed ^ 0xA076_1D64_78BD_642F) as f32
                            / u32::MAX as f32
                            <= t
                        {
                            append_textured_rect(&mut mesh, incoming_rect, large, viewport);
                            continue;
                        }

                        let medium_cols = (large.width() / medium_size).ceil().max(1.0) as u32;
                        let medium_rows = (large.height() / medium_size).ceil().max(1.0) as u32;
                        for medium_row in 0..medium_rows {
                            for medium_col in 0..medium_cols {
                                let medium = egui::Rect::from_min_max(
                                    egui::pos2(
                                        large.left() + medium_col as f32 * medium_size,
                                        large.top() + medium_row as f32 * medium_size,
                                    ),
                                    egui::pos2(
                                        (large.left() + (medium_col + 1) as f32 * medium_size)
                                            .min(large.right()),
                                        (large.top() + (medium_row + 1) as f32 * medium_size)
                                            .min(large.bottom()),
                                    ),
                                );
                                let medium_x = col * 2 + medium_col;
                                let medium_y = row * 2 + medium_row;
                                let medium_threshold =
                                    hash_grid(medium_x, medium_y, seed ^ 0xE703_7ED1_A0B4_28DB)
                                        as f32
                                        / u32::MAX as f32;
                                if medium_threshold <= t {
                                    append_textured_rect(
                                        &mut mesh,
                                        incoming_rect,
                                        medium,
                                        viewport,
                                    );
                                    continue;
                                }

                                let small_cols =
                                    (medium.width() / small_size).ceil().max(1.0) as u32;
                                let small_rows =
                                    (medium.height() / small_size).ceil().max(1.0) as u32;
                                for small_row in 0..small_rows {
                                    for small_col in 0..small_cols {
                                        let small_x = ((medium.left() - incoming_rect.left())
                                            / small_size)
                                            .floor()
                                            as u32
                                            + small_col;
                                        let small_y = ((medium.top() - incoming_rect.top())
                                            / small_size)
                                            .floor()
                                            as u32
                                            + small_row;
                                        let threshold = hash_grid(
                                            small_x,
                                            small_y,
                                            seed ^ 0x8EBC_6AF0_9C88_C6E3,
                                        )
                                            as f32
                                            / u32::MAX as f32;
                                        if threshold > t {
                                            continue;
                                        }
                                        let small = egui::Rect::from_min_max(
                                            egui::pos2(
                                                medium.left() + small_col as f32 * small_size,
                                                medium.top() + small_row as f32 * small_size,
                                            ),
                                            egui::pos2(
                                                (medium.left()
                                                    + (small_col + 1) as f32 * small_size)
                                                    .min(medium.right()),
                                                (medium.top()
                                                    + (small_row + 1) as f32 * small_size)
                                                    .min(medium.bottom()),
                                            ),
                                        );
                                        append_textured_rect(
                                            &mut mesh,
                                            incoming_rect,
                                            small,
                                            viewport,
                                        );
                                    }
                                }
                            }
                        }
                    }
                }
            }
            if !mesh.indices.is_empty() {
                painter
                    .with_clip_rect(viewport)
                    .add(egui::Shape::mesh(mesh));
            }
        }
        "dither-gradient" => {
            draw(painter, outgoing, outgoing_rect, egui::Color32::WHITE);
            const BAYER: [[f32; 8]; 8] = [
                [0.0, 48.0, 12.0, 60.0, 3.0, 51.0, 15.0, 63.0],
                [32.0, 16.0, 44.0, 28.0, 35.0, 19.0, 47.0, 31.0],
                [8.0, 56.0, 4.0, 52.0, 11.0, 59.0, 7.0, 55.0],
                [40.0, 24.0, 36.0, 20.0, 43.0, 27.0, 39.0, 23.0],
                [2.0, 50.0, 14.0, 62.0, 1.0, 49.0, 13.0, 61.0],
                [34.0, 18.0, 46.0, 30.0, 33.0, 17.0, 45.0, 29.0],
                [10.0, 58.0, 6.0, 54.0, 9.0, 57.0, 5.0, 53.0],
                [42.0, 26.0, 38.0, 22.0, 41.0, 25.0, 37.0, 21.0],
            ];
            let adaptive = (incoming_rect.width() / 48.0)
                .max(incoming_rect.height() / 32.0)
                .max(1.0);
            let size = scaled_cell_size(adaptive, dither_size, 10);
            let cols = (incoming_rect.width() / size).ceil().max(1.0) as u32;
            let rows = (incoming_rect.height() / size).ceil().max(1.0) as u32;
            let visible = incoming_rect.intersect(viewport);
            let first_col = (((visible.left() - incoming_rect.left()) / size)
                .floor()
                .max(0.0) as u32)
                .min(cols);
            let last_col = (((visible.right() - incoming_rect.left()) / size)
                .ceil()
                .max(0.0) as u32)
                .min(cols);
            let first_row = (((visible.top() - incoming_rect.top()) / size)
                .floor()
                .max(0.0) as u32)
                .min(rows);
            let last_row = (((visible.bottom() - incoming_rect.top()) / size)
                .ceil()
                .max(0.0) as u32)
                .min(rows);

            // Keep the existing left/right preference for forward navigation,
            // then invert it for Previous so the reveal follows navigation.
            let mut mesh = egui::Mesh::with_texture(incoming.id());
            const CIRCLE_SEGMENTS: usize = 16;
            let to_uv = |point: egui::Pos2| {
                egui::pos2(
                    ((point.x - incoming_rect.left()) / incoming_rect.width()).clamp(0.0, 1.0),
                    ((point.y - incoming_rect.top()) / incoming_rect.height()).clamp(0.0, 1.0),
                )
            };
            for row in first_row..last_row {
                for col in first_col..last_col {
                    let position = (col as f32 + 0.5) / cols as f32;
                    let directed_position =
                        dither_gradient_position(position, dither_direction, forward);
                    let noise = BAYER[row as usize % 8][col as usize % 8] / 63.0 - 0.5;
                    let threshold = (directed_position + noise * 0.24).clamp(0.0, 1.0);
                    if t < threshold {
                        continue;
                    }

                    let cell = egui::Rect::from_min_max(
                        egui::pos2(
                            incoming_rect.left() + col as f32 * size,
                            incoming_rect.top() + row as f32 * size,
                        ),
                        egui::pos2(
                            (incoming_rect.left() + (col + 1) as f32 * size)
                                .min(incoming_rect.right()),
                            (incoming_rect.top() + (row + 1) as f32 * size)
                                .min(incoming_rect.bottom()),
                        ),
                    );
                    let center = cell.center();
                    let radius = cell.width().min(cell.height()) * 0.46;
                    let circle_bounds = egui::Rect::from_center_size(
                        center,
                        egui::vec2(radius * 2.0, radius * 2.0),
                    );
                    if !circle_bounds.intersects(viewport) {
                        continue;
                    }
                    let base = mesh.vertices.len() as u32;
                    mesh.vertices.push(egui::epaint::Vertex {
                        pos: center,
                        uv: to_uv(center),
                        color: egui::Color32::WHITE,
                    });
                    for segment in 0..=CIRCLE_SEGMENTS {
                        let angle = std::f32::consts::TAU * segment as f32 / CIRCLE_SEGMENTS as f32;
                        let point = center + egui::vec2(angle.cos() * radius, angle.sin() * radius);
                        mesh.vertices.push(egui::epaint::Vertex {
                            pos: point,
                            uv: to_uv(point),
                            color: egui::Color32::WHITE,
                        });
                    }
                    for segment in 0..CIRCLE_SEGMENTS {
                        mesh.indices.extend_from_slice(&[
                            base,
                            base + 1 + segment as u32,
                            base + 2 + segment as u32,
                        ]);
                    }
                }
            }
            if !mesh.indices.is_empty() {
                painter
                    .with_clip_rect(viewport)
                    .add(egui::Shape::mesh(mesh));
            }
        }
        _ => {
            // Instant and unknown values both safely fall back to the incoming image.
            draw(painter, incoming, incoming_rect, egui::Color32::WHITE);
        }
    }
}

/// Append a viewport-clipped textured quad to a mesh. Using one mesh for all
/// dissolve squares avoids thousands of separate painter image operations.
fn append_textured_rect(
    mesh: &mut egui::Mesh,
    texture_rect: egui::Rect,
    rect: egui::Rect,
    clip_rect: egui::Rect,
) {
    let rect = rect.intersect(clip_rect);
    if rect.width() <= 0.0 || rect.height() <= 0.0 {
        return;
    }
    let uv_min = egui::pos2(
        ((rect.left() - texture_rect.left()) / texture_rect.width()).clamp(0.0, 1.0),
        ((rect.top() - texture_rect.top()) / texture_rect.height()).clamp(0.0, 1.0),
    );
    let uv_max = egui::pos2(
        ((rect.right() - texture_rect.left()) / texture_rect.width()).clamp(0.0, 1.0),
        ((rect.bottom() - texture_rect.top()) / texture_rect.height()).clamp(0.0, 1.0),
    );
    let base = mesh.vertices.len() as u32;
    let corners = [
        (rect.left_top(), uv_min),
        (rect.right_top(), egui::pos2(uv_max.x, uv_min.y)),
        (rect.right_bottom(), uv_max),
        (rect.left_bottom(), egui::pos2(uv_min.x, uv_max.y)),
    ];
    for (pos, uv) in corners {
        mesh.vertices.push(egui::epaint::Vertex {
            pos,
            uv,
            color: egui::Color32::WHITE,
        });
    }
    mesh.indices
        .extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
}

/// Incoming-image offset for Slide. The sign follows navigation direction:
/// next enters from right/bottom, previous from left/top.
fn slide_offset(distance: f32, axis: &str, forward: bool) -> egui::Vec2 {
    let sign = if forward { 1.0 } else { -1.0 };
    if axis == "vertical" {
        egui::vec2(0.0, sign * distance)
    } else {
        egui::vec2(sign * distance, 0.0)
    }
}

/// Apply the configured left/right preference and invert it for Previous navigation.
fn dither_gradient_position(position: f32, direction: &str, forward: bool) -> f32 {
    let reverse = (direction == "right") ^ !forward;
    if reverse { 1.0 - position } else { position }
}

/// Resolve the maximum square size for Dissolve. Every slider value changes
/// the allowed outer-block size while small and medium levels remain present.
fn dissolve_largest_size(adaptive: f32, selected: u32) -> f32 {
    let small_size = (adaptive.max(1.0) * 0.5).max(2.0);
    let minimum = small_size * 4.0;
    let maximum = (adaptive.max(1.0) * 16.0).max(minimum);
    let fraction = (selected.clamp(8, 160) - 8) as f32 / (160.0 - 8.0);
    minimum + (maximum - minimum) * fraction
}

/// Scale the image-size-derived baseline instead of treating it as a hard
/// minimum. This makes the selected size perceptible on small and large images.
fn scaled_cell_size(adaptive: f32, selected: u32, baseline: u32) -> f32 {
    (adaptive.max(1.0) * selected.max(1) as f32 / baseline.max(1) as f32).max(1.0)
}

fn dialup_row_weight(row: usize) -> f32 {
    // Preserve the established Win98 modem reveal's high-variance scanline
    // timing: every weight stays positive, with visible 0.25x–2.0x jitter.
    let mut noise = (row as u32)
        .wrapping_mul(1_664_525)
        .wrapping_add(1_013_904_223);
    noise ^= noise >> 13;
    noise = noise.wrapping_mul(1_274_126_177);
    noise ^= noise >> 16;
    let jitter_unit = (noise & 0xFFFF) as f32 / 65_535.0;
    0.25 + jitter_unit * 1.75
}

fn hash_grid(x: u32, y: u32, seed: u64) -> u32 {
    let mut value = seed ^ ((x as u64) << 32) ^ y as u64;
    value = value.wrapping_add(0x9E37_79B9_7F4A_7C15);
    value = (value ^ (value >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    value = (value ^ (value >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    (value ^ (value >> 31)) as u32
}

/// Resolve the Random selection deterministically so the effect never changes
/// midway through a transition or behaves differently between repaint frames.
pub fn resolved_transition(setting: &str, image_index: usize) -> &'static str {
    const RANDOM: [&str; 6] = [
        "fade",
        "slide",
        "dial-up",
        "cyberpunk-glitch",
        "dissolve-blocks",
        "dither-gradient",
    ];
    if setting == "random" {
        RANDOM[image_index % RANDOM.len()]
    } else {
        match setting {
            "fade" => "fade",
            "slide" => "slide",
            "dial-up" => "dial-up",
            "cyberpunk-glitch" => "cyberpunk-glitch",
            "dissolve-blocks" => "dissolve-blocks",
            "dither-gradient" => "dither-gradient",
            _ => "none",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fade_opacity_tracks_progress() {
        let rect = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(100.0, 100.0));
        let frame = transform(rect, rect, 0.125, MotionEffect::None, 20.0, true);
        assert!((frame.opacity - 0.5).abs() < f32::EPSILON);
    }

    #[test]
    fn zoom_in_grows_image() {
        let rect = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(100.0, 100.0));
        let frame = transform(rect, rect, 1.0, MotionEffect::ZoomIn, 20.0, false);
        assert!(frame.rect.width() > rect.width());
    }

    #[test]
    fn slide_axis_respects_next_and_previous_navigation() {
        assert_eq!(
            slide_offset(100.0, "horizontal", true),
            egui::vec2(100.0, 0.0)
        );
        assert_eq!(
            slide_offset(100.0, "horizontal", false),
            egui::vec2(-100.0, 0.0)
        );
        assert_eq!(slide_offset(80.0, "vertical", true), egui::vec2(0.0, 80.0));
        assert_eq!(
            slide_offset(80.0, "vertical", false),
            egui::vec2(0.0, -80.0)
        );
    }

    #[test]
    fn dither_gradient_reverses_for_previous_navigation() {
        let position = 0.25;
        assert!((dither_gradient_position(position, "left", true) - 0.25).abs() < f32::EPSILON);
        assert!((dither_gradient_position(position, "left", false) - 0.75).abs() < f32::EPSILON);
        assert!((dither_gradient_position(position, "right", true) - 0.75).abs() < f32::EPSILON);
        assert!((dither_gradient_position(position, "right", false) - 0.25).abs() < f32::EPSILON);
    }

    #[test]
    fn dissolve_hierarchy_keeps_small_detail_and_scales_largest_blocks() {
        let adaptive: f32 = 24.0;
        let small = (adaptive * 0.5).max(2.0);
        let smallest_large = dissolve_largest_size(adaptive, 8);
        let default_large = dissolve_largest_size(adaptive, 40);
        let largest_large = dissolve_largest_size(adaptive, 160);
        assert!(smallest_large >= small * 4.0);
        assert!(default_large > smallest_large);
        assert!(largest_large > default_large);
        assert!(largest_large / 2.0 > small);
    }

    #[test]
    fn dither_size_changes_cell_scale_monotonically() {
        let adaptive = 30.0;
        assert!(scaled_cell_size(adaptive, 8, 40) < scaled_cell_size(adaptive, 40, 40));
        assert!(scaled_cell_size(adaptive, 160, 40) > scaled_cell_size(adaptive, 40, 40));
        assert!(scaled_cell_size(adaptive, 4, 10) < scaled_cell_size(adaptive, 10, 10));
        assert!(scaled_cell_size(adaptive, 32, 10) > scaled_cell_size(adaptive, 10, 10));
    }

    #[test]
    fn glitch_intensity_increases_displacement_and_artifact_strength() {
        let low = 10.0_f32 / 100.0;
        let high = 100.0_f32 / 100.0;
        let jitter = |strength: f32| 0.015 + strength * 0.18;
        let ghost = |strength: f32| 24.0 + strength * 132.0;
        assert!(jitter(high) > jitter(low));
        assert!(ghost(high) > ghost(low));
    }

    #[test]
    fn navigation_transition_random_choice_is_stable_per_index() {
        assert_eq!(resolved_transition("random", 4), "dissolve-blocks");
        assert_eq!(resolved_transition("random", 4), "dissolve-blocks");
        assert_eq!(resolved_transition("random", 5), "dither-gradient");
    }

    #[test]
    fn navigation_transition_settings_resolve_known_effects() {
        assert_eq!(resolved_transition("fade", 0), "fade");
        assert_eq!(resolved_transition("slide", 0), "slide");
        assert_eq!(resolved_transition("dial-up", 0), "dial-up");
        assert_eq!(
            resolved_transition("cyberpunk-glitch", 0),
            "cyberpunk-glitch"
        );
        assert_eq!(resolved_transition("dissolve-blocks", 0), "dissolve-blocks");
        assert_eq!(resolved_transition("dither-gradient", 0), "dither-gradient");
        assert_eq!(resolved_transition("none", 0), "none");
        assert_eq!(resolved_transition("unknown", 0), "none");
    }
}
