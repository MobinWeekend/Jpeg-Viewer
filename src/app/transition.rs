//! Rendering and deterministic selection for image navigation transitions.

use eframe::egui;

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
    dialup_kbps: u32,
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
            // Connection speed controls strip density; the common duration slider
            // controls how long the entire effect runs.
            let strip_count = (dialup_kbps.clamp(1, 56) * 2).max(2) as f32;
            let band_height = (incoming_rect.height() / strip_count).max(1.0);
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
            let largest_size = dissolve_largest_size(block_size);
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
                        let parent = egui::Rect::from_min_max(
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
                        let subdivision = dissolve_subdivision_size(
                            block_size,
                            hash_grid(col, row, seed ^ 0xA076_1D64_78BD_642F),
                        );
                        let sub_cols = (parent.width() / subdivision).ceil().max(1.0) as u32;
                        let sub_rows = (parent.height() / subdivision).ceil().max(1.0) as u32;
                        for sub_row in 0..sub_rows {
                            for sub_col in 0..sub_cols {
                                let cell = egui::Rect::from_min_max(
                                    egui::pos2(
                                        parent.left() + sub_col as f32 * subdivision,
                                        parent.top() + sub_row as f32 * subdivision,
                                    ),
                                    egui::pos2(
                                        (parent.left() + (sub_col + 1) as f32 * subdivision)
                                            .min(parent.right()),
                                        (parent.top() + (sub_row + 1) as f32 * subdivision)
                                            .min(parent.bottom()),
                                    ),
                                );
                                let cell_x = (cell.left() - incoming_rect.left()).floor() as u32;
                                let cell_y = (cell.top() - incoming_rect.top()).floor() as u32;
                                let threshold =
                                    hash_grid(cell_x, cell_y, seed ^ 0xE703_7ED1_A0B4_28DB) as f32
                                        / u32::MAX as f32;
                                if threshold <= t {
                                    append_textured_rect(&mut mesh, incoming_rect, cell, viewport);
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
                    let local_progress = if threshold >= 1.0 {
                        if t >= 1.0 { 1.0 } else { 0.0 }
                    } else {
                        ((t - threshold) / (1.0 - threshold)).clamp(0.0, 1.0)
                    };
                    let eased = local_progress * local_progress * (3.0 - 2.0 * local_progress);
                    // Begin as a one-pixel dot. Finish slightly beyond the cell's
                    // half-diagonal so neighbouring circles overlap and no gaps remain.
                    let radius = dither_circle_radius(eased, cell.size());
                    let center = cell.center();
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
                    .with_clip_rect(viewport.intersect(incoming_rect))
                    .add(egui::Shape::mesh(mesh));
            }
        }
        "book-page-flip" => {
            paint_book_page_flip(
                painter,
                outgoing,
                outgoing_rect,
                incoming,
                incoming_rect,
                t,
                forward,
            );
        }
        "glass-shatter" => {
            paint_glass_shatter(
                painter,
                outgoing,
                outgoing_rect,
                incoming,
                incoming_rect,
                t,
                seed,
            );
        }
        _ => {
            // Instant and unknown values both safely fall back to the incoming image.
            draw(painter, incoming, incoming_rect, egui::Color32::WHITE);
        }
    }
}

/// A hinged page turn: the outgoing image compresses around the binding edge,
/// mirrored for Previous navigation, with a shallow curl and moving fold shadow.
fn paint_book_page_flip(
    painter: &egui::Painter,
    outgoing: &egui::TextureHandle,
    outgoing_rect: egui::Rect,
    incoming: &egui::TextureHandle,
    incoming_rect: egui::Rect,
    progress: f32,
    forward: bool,
) {
    let uv = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::Vec2::ONE);
    let viewport = painter.clip_rect();
    painter.image(incoming.id(), incoming_rect, uv, egui::Color32::WHITE);

    let t = progress.clamp(0.0, 1.0);
    let angle = t * std::f32::consts::FRAC_PI_2;
    let projection = angle.cos().clamp(0.0, 1.0);
    if projection <= 0.001 || outgoing_rect.width() <= 0.0 || outgoing_rect.height() <= 0.0 {
        return;
    }

    const SEGMENTS: usize = 72;
    let curl = angle.sin() * outgoing_rect.width() * 0.018;
    let mut mesh = egui::Mesh::with_texture(outgoing.id());
    for segment in 0..SEGMENTS {
        let u0 = segment as f32 / SEGMENTS as f32;
        let u1 = (segment + 1) as f32 / SEGMENTS as f32;
        // Next turns the page around the left binding; Previous mirrors the
        // turn around the right binding while preserving the image orientation.
        let projected_x = |u: f32| {
            if forward {
                outgoing_rect.left() + outgoing_rect.width() * u * projection
            } else {
                outgoing_rect.right() - outgoing_rect.width() * (1.0 - u) * projection
            }
        };
        let projected_x0 = projected_x(u0);
        let projected_x1 = projected_x(u1);
        let bow0 = (std::f32::consts::PI * u0).sin() * curl;
        let bow1 = (std::f32::consts::PI * u1).sin() * curl;
        let shade0 = (1.0 - 0.20 * t * (std::f32::consts::PI * u0).sin()).clamp(0.0, 1.0);
        let shade1 = (1.0 - 0.20 * t * (std::f32::consts::PI * u1).sin()).clamp(0.0, 1.0);
        let positions = [
            egui::pos2(projected_x0, outgoing_rect.top() - bow0),
            egui::pos2(projected_x1, outgoing_rect.top() - bow1),
            egui::pos2(projected_x1, outgoing_rect.bottom() + bow1),
            egui::pos2(projected_x0, outgoing_rect.bottom() + bow0),
        ];
        let uvs = [
            egui::pos2(u0, 0.0),
            egui::pos2(u1, 0.0),
            egui::pos2(u1, 1.0),
            egui::pos2(u0, 1.0),
        ];
        let shades = [shade0, shade1, shade1, shade0];
        let base = mesh.vertices.len() as u32;
        for index in 0..4 {
            mesh.vertices.push(egui::epaint::Vertex {
                pos: positions[index],
                uv: uvs[index],
                color: egui::Color32::from_gray((shades[index] * 255.0).round() as u8),
            });
        }
        mesh.indices
            .extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
    }
    if !mesh.indices.is_empty() {
        painter
            .with_clip_rect(viewport.intersect(outgoing_rect.expand(curl)))
            .add(egui::Shape::mesh(mesh));
    }

    // Soft shadow immediately to the revealed side of the moving fold.
    let fold_x = if forward {
        outgoing_rect.left() + outgoing_rect.width() * projection
    } else {
        outgoing_rect.right() - outgoing_rect.width() * projection
    };
    let shadow_width = (outgoing_rect.width() * 0.018).clamp(3.0, 24.0);
    let shadow_alpha = (angle.sin() * 76.0).round().clamp(0.0, 76.0) as u8;
    if shadow_alpha > 0 {
        for band in 0..4 {
            let strength = (1.0 - band as f32 / 4.0) * shadow_alpha as f32;
            let band_offset = band as f32 * shadow_width / 4.0;
            let (x0, x1) = if forward {
                let x0 = fold_x + band_offset;
                (x0, x0 + shadow_width / 4.0)
            } else {
                let x1 = fold_x - band_offset;
                (x1 - shadow_width / 4.0, x1)
            };
            let shadow = egui::Rect::from_min_max(
                egui::pos2(x0, outgoing_rect.top()),
                egui::pos2(x1, outgoing_rect.bottom()),
            )
            .intersect(viewport);
            if shadow.width() > 0.0 && shadow.height() > 0.0 {
                painter.rect_filled(
                    shadow,
                    0.0,
                    egui::Color32::from_black_alpha(strength.round() as u8),
                );
            }
        }
    }
}

/// Break the outgoing image into deterministic triangular glass shards. The
/// triangles share their original vertices at t=0, then fly outward, rotate,
/// and fade while the incoming image remains underneath them.
fn paint_glass_shatter(
    painter: &egui::Painter,
    outgoing: &egui::TextureHandle,
    outgoing_rect: egui::Rect,
    incoming: &egui::TextureHandle,
    incoming_rect: egui::Rect,
    progress: f32,
    seed: u64,
) {
    let uv = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::Vec2::ONE);
    let viewport = painter.clip_rect();
    painter.image(incoming.id(), incoming_rect, uv, egui::Color32::WHITE);

    let t = progress.clamp(0.0, 1.0);
    if t >= 1.0 || outgoing_rect.width() <= 0.0 || outgoing_rect.height() <= 0.0 {
        return;
    }

    let columns = (outgoing_rect.width() / 48.0).ceil().clamp(8.0, 64.0) as u32;
    let rows = (outgoing_rect.height() / 48.0).ceil().clamp(6.0, 48.0) as u32;
    let cell_width = outgoing_rect.width() / columns as f32;
    let cell_height = outgoing_rect.height() / rows as f32;
    let mut points = Vec::with_capacity(((columns + 1) * (rows + 1)) as usize);
    for row in 0..=rows {
        for col in 0..=columns {
            let base = egui::pos2(
                outgoing_rect.left() + col as f32 * cell_width,
                outgoing_rect.top() + row as f32 * cell_height,
            );
            let boundary = col == 0 || row == 0 || col == columns || row == rows;
            if boundary {
                points.push(base);
            } else {
                let jitter_x = (hash_grid(col, row, seed ^ 0xA076_1D64_78BD_642F) as f32
                    / u32::MAX as f32
                    - 0.5)
                    * cell_width
                    * 0.42;
                let jitter_y = (hash_grid(col, row, seed ^ 0xE703_7ED1_A0B4_28DB) as f32
                    / u32::MAX as f32
                    - 0.5)
                    * cell_height
                    * 0.42;
                points.push(base + egui::vec2(jitter_x, jitter_y));
            }
        }
    }

    let mut mesh = egui::Mesh::with_texture(outgoing.id());
    for row in 0..rows {
        for col in 0..columns {
            let top_left = (row * (columns + 1) + col) as usize;
            let top_right = top_left + 1;
            let bottom_left = top_left + columns as usize + 1;
            let bottom_right = bottom_left + 1;
            let cell_seed = hash_grid(col, row, seed ^ 0x8EBC_6AF0_9C88_C6E3);
            if cell_seed & 1 == 0 {
                append_glass_shard(
                    &mut mesh,
                    outgoing_rect,
                    [points[top_left], points[top_right], points[bottom_right]],
                    viewport,
                    outgoing_rect.center(),
                    t,
                    cell_seed,
                );
                append_glass_shard(
                    &mut mesh,
                    outgoing_rect,
                    [points[top_left], points[bottom_right], points[bottom_left]],
                    viewport,
                    outgoing_rect.center(),
                    t,
                    cell_seed ^ 0x9E37_79B9,
                );
            } else {
                append_glass_shard(
                    &mut mesh,
                    outgoing_rect,
                    [points[top_left], points[top_right], points[bottom_left]],
                    viewport,
                    outgoing_rect.center(),
                    t,
                    cell_seed,
                );
                append_glass_shard(
                    &mut mesh,
                    outgoing_rect,
                    [points[top_right], points[bottom_right], points[bottom_left]],
                    viewport,
                    outgoing_rect.center(),
                    t,
                    cell_seed ^ 0x9E37_79B9,
                );
            }
        }
    }
    if !mesh.indices.is_empty() {
        painter
            .with_clip_rect(viewport)
            .add(egui::Shape::mesh(mesh));
    }
}

fn append_glass_shard(
    mesh: &mut egui::Mesh,
    texture_rect: egui::Rect,
    triangle: [egui::Pos2; 3],
    viewport: egui::Rect,
    image_center: egui::Pos2,
    progress: f32,
    seed: u32,
) {
    let random_a = seed as f32 / u32::MAX as f32;
    let random_b =
        hash_grid(seed, seed.rotate_left(13), 0xD1B5_4A32_D192_ED03) as f32 / u32::MAX as f32;
    let delay = random_a * 0.12;
    let local = ((progress - delay) / (1.0 - delay)).clamp(0.0, 1.0);
    let alpha = ((1.0 - local) * 255.0).round() as u8;
    if alpha == 0 {
        return;
    }

    let centroid = egui::pos2(
        (triangle[0].x + triangle[1].x + triangle[2].x) / 3.0,
        (triangle[0].y + triangle[1].y + triangle[2].y) / 3.0,
    );
    let radial = centroid - image_center;
    let radial_length = radial.length();
    let random_angle = random_b * std::f32::consts::TAU;
    let random_direction = egui::vec2(random_angle.cos(), random_angle.sin());
    let radial_direction = if radial_length > 0.001 {
        radial / radial_length
    } else {
        random_direction
    };
    let mixed_direction = radial_direction * 0.78 + random_direction * 0.22;
    let direction_length = mixed_direction.length().max(0.001);
    let direction = mixed_direction / direction_length;
    let extent = texture_rect.width().max(texture_rect.height());
    let travel = extent * (0.035 + random_a * 0.19) * local.powf(1.15);
    let gravity = texture_rect.height() * 0.10 * local * local;
    let offset = direction * travel + egui::vec2(0.0, gravity);
    let rotation = (random_b * 2.0 - 1.0) * 0.95 * local;
    let (sin, cos) = rotation.sin_cos();

    let mut transformed = [egui::Pos2::ZERO; 3];
    for (index, point) in triangle.iter().enumerate() {
        let relative = *point - centroid;
        let rotated = egui::vec2(
            relative.x * cos - relative.y * sin,
            relative.x * sin + relative.y * cos,
        );
        transformed[index] = centroid + rotated + offset;
    }
    let bounds = egui::Rect::from_two_pos(
        egui::pos2(
            transformed
                .iter()
                .map(|point| point.x)
                .fold(f32::INFINITY, f32::min),
            transformed
                .iter()
                .map(|point| point.y)
                .fold(f32::INFINITY, f32::min),
        ),
        egui::pos2(
            transformed
                .iter()
                .map(|point| point.x)
                .fold(f32::NEG_INFINITY, f32::max),
            transformed
                .iter()
                .map(|point| point.y)
                .fold(f32::NEG_INFINITY, f32::max),
        ),
    );
    if !bounds.intersects(viewport) {
        return;
    }

    let base = mesh.vertices.len() as u32;
    for index in 0..3 {
        let point = triangle[index];
        let uv = egui::pos2(
            ((point.x - texture_rect.left()) / texture_rect.width()).clamp(0.0, 1.0),
            ((point.y - texture_rect.top()) / texture_rect.height()).clamp(0.0, 1.0),
        );
        mesh.vertices.push(egui::epaint::Vertex {
            pos: transformed[index],
            uv,
            color: egui::Color32::from_white_alpha(alpha),
        });
    }
    mesh.indices.extend_from_slice(&[base, base + 1, base + 2]);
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

/// The dissolve slider selects the largest logical-pixel block (4–16px).
fn dissolve_largest_size(selected: u32) -> f32 {
    selected.clamp(4, 16) as f32
}

/// Select a deterministic subdivision size. A sparse set of parent blocks is
/// split down to 1px; most stay at the selected maximum to bound mesh work.
fn dissolve_subdivision_size(largest: u32, selector: u32) -> f32 {
    let maximum = largest.clamp(4, 16) as f32;
    let sample = selector as f64 / u32::MAX as f64;
    let selected = if sample < 0.001 {
        1.0
    } else if sample < 0.006 {
        2.0
    } else if sample < 0.026 {
        4.0
    } else if sample < 0.11 {
        8.0
    } else {
        maximum
    };
    selected.min(maximum)
}

/// Circle radius starts at 0.5px (a 1px dot) and ends beyond each cell's
/// half-diagonal so adjacent circles overlap rather than leaving corner gaps.
fn dither_circle_radius(progress: f32, cell_size: egui::Vec2) -> f32 {
    let end_radius = 0.5 * cell_size.length() + 0.75;
    0.5 + (end_radius - 0.5) * progress.clamp(0.0, 1.0)
}

/// Scale the image-size-derived baseline for dither holding cells.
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

#[cfg(test)]
/// Resolve the Random selection deterministically so the effect never changes
/// midway through a transition or behaves differently between repaint frames.
pub fn resolved_transition(setting: &str, image_index: usize) -> &'static str {
    resolved_transition_with_exclusions(setting, image_index, "")
}

/// Resolve Random after filtering the configured comma-separated exclusion IDs.
/// The settings UI prevents excluding every effect; `none` is still a safe
/// fallback for manually edited or malformed settings files.
pub fn resolved_transition_with_exclusions(
    setting: &str,
    image_index: usize,
    exclusions: &str,
) -> &'static str {
    if setting == "random" {
        let available: Vec<&'static str> = crate::settings::RANDOM_TRANSITION_EFFECTS
            .iter()
            .copied()
            .filter(|effect| {
                !exclusions
                    .split(',')
                    .map(str::trim)
                    .any(|excluded| excluded == *effect)
            })
            .collect();
        return available
            .get(image_index % available.len().max(1))
            .copied()
            .unwrap_or("none");
    }

    match setting {
        "fade" => "fade",
        "slide" => "slide",
        "dial-up" => "dial-up",
        "cyberpunk-glitch" => "cyberpunk-glitch",
        "dissolve-blocks" => "dissolve-blocks",
        "dither-gradient" => "dither-gradient",
        "book-page-flip" => "book-page-flip",
        "glass-shatter" => "glass-shatter",
        _ => "none",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
    fn dissolve_blocks_support_one_to_sixteen_pixel_sizes() {
        assert_eq!(dissolve_largest_size(4), 4.0);
        assert_eq!(dissolve_largest_size(16), 16.0);
        assert_eq!(dissolve_largest_size(40), 16.0);
        assert_eq!(dissolve_subdivision_size(16, 0), 1.0);
        assert_eq!(dissolve_subdivision_size(16, u32::MAX), 16.0);
        assert_eq!(dissolve_subdivision_size(4, u32::MAX), 4.0);
    }

    #[test]
    fn dither_size_changes_cell_scale_monotonically() {
        let adaptive = 30.0;
        assert!(scaled_cell_size(adaptive, 4, 10) < scaled_cell_size(adaptive, 10, 10));
        assert!(scaled_cell_size(adaptive, 32, 10) > scaled_cell_size(adaptive, 10, 10));
    }

    #[test]
    fn dither_circles_start_at_one_pixel_and_grow_past_cell_corners() {
        let cell_size = egui::vec2(12.0, 12.0);
        assert_eq!(dither_circle_radius(0.0, cell_size), 0.5);
        assert!(dither_circle_radius(1.0, cell_size) > 0.5 * cell_size.length());
    }

    #[test]
    fn new_navigation_transition_effects_resolve_and_join_random_pool() {
        assert_eq!(resolved_transition("book-page-flip", 0), "book-page-flip");
        assert_eq!(resolved_transition("glass-shatter", 0), "glass-shatter");
        assert_eq!(resolved_transition("random", 6), "book-page-flip");
        assert_eq!(resolved_transition("random", 7), "glass-shatter");
    }

    #[test]
    fn navigation_transition_random_choice_is_stable_per_index() {
        assert_eq!(resolved_transition("random", 4), "dissolve-blocks");
        assert_eq!(resolved_transition("random", 4), "dissolve-blocks");
        assert_eq!(resolved_transition("random", 5), "dither-gradient");
    }

    #[test]
    fn random_navigation_transitions_respect_exclusions_deterministically() {
        assert_eq!(
            resolved_transition_with_exclusions("random", 0, "fade,slide"),
            "dial-up"
        );
        assert_eq!(
            resolved_transition_with_exclusions("random", 5, "fade,slide"),
            "glass-shatter"
        );
        assert_eq!(
            resolved_transition_with_exclusions("random", 6, "fade,slide"),
            "dial-up"
        );
        assert_eq!(
            resolved_transition_with_exclusions(
                "random",
                0,
                "fade,slide,dial-up,cyberpunk-glitch,dissolve-blocks,dither-gradient,book-page-flip,glass-shatter",
            ),
            "none"
        );
    }

    #[test]
    fn navigation_transition_settings_resolve_known_effects() {
        for effect in [
            "fade",
            "slide",
            "dial-up",
            "cyberpunk-glitch",
            "dissolve-blocks",
            "dither-gradient",
            "book-page-flip",
            "glass-shatter",
        ] {
            assert_eq!(resolved_transition(effect, 0), effect);
        }
        assert_eq!(resolved_transition("none", 0), "none");
        assert_eq!(resolved_transition("unknown", 0), "none");
    }
}
