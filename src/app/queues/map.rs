//! Mini map and full map for geotagged photos. Tiles come from OpenStreetMap
//! through the system `curl`, only once the map is open, and are kept on disk.
use super::location::{Coords, coordinates, date_taken};
use crate::app::types::ViewerApp;
use crate::imaging::entry::ImageEntry;
use eframe::egui::{self, Color32, Pos2, Rect, vec2};
use std::collections::HashMap;
use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{LazyLock, Mutex};
use std::time::{Duration, Instant};

const CACHE_LIMIT: u64 = 40 * 1024 * 1024;
const FRESH: Duration = Duration::from_secs(30 * 24 * 3600);
const NOMINATIM: &str = "https://nominatim.openstreetmap.org";

type Cache<K> = LazyLock<Mutex<HashMap<K, Option<egui::TextureHandle>>>>;
static TILES: Cache<(u8, i64, i64, bool)> = LazyLock::new(Default::default);
static THUMBS: Cache<String> = LazyLock::new(Default::default);
static TILE_JOBS: AtomicUsize = AtomicUsize::new(0);
static THUMB_JOBS: AtomicUsize = AtomicUsize::new(0);

/// Full map theme choices; the saved value is the index.
const THEMES: [&str; 3] = ["Follow program", "Light", "Dark"];

#[derive(Clone, Copy, PartialEq)]
enum Mode { Closed, Mini, Full }

/// `center` is in Web Mercator units, 0..1 on both axes.
#[derive(Clone)]
struct View { mode: Mode, zoom: u8, center: (f64, f64), at: Coords, query: String, search: String, shown: f32, goal: Option<(f64, f64)>, menu: bool }

fn project((lat, lon): Coords) -> (f64, f64) {
    let lat = lat.clamp(-85.05, 85.05).to_radians();
    let y = (1.0 - (lat.tan() + 1.0 / lat.cos()).ln() / std::f64::consts::PI) / 2.0;
    ((lon + 180.0) / 360.0, y)
}

/// The saved theme choice, shared by the mini map and every full map.
fn theme(ctx: &egui::Context, dir: &Path) -> u8 {
    let id = egui::Id::unique("map_theme");
    if let Some(theme) = ctx.data_mut(|d| d.get_temp::<u8>(id)) {
        return theme;
    }
    // Kept beside the settings file, outside the prunable cache.
    let saved = std::fs::read_to_string(dir.with_file_name("map-theme.txt"))
        .ok()
        .and_then(|text| text.trim().parse().ok())
        .filter(|&theme: &u8| usize::from(theme) < THEMES.len())
        .unwrap_or(0);
    ctx.data_mut(|d| d.insert_temp(id, saved));
    saved
}

fn set_theme(ctx: &egui::Context, dir: &Path, choice: u8) {
    ctx.data_mut(|d| d.insert_temp(egui::Id::unique("map_theme"), choice));
    // A failed save only means the choice lasts for this session.
    let _ = std::fs::write(dir.with_file_name("map-theme.txt"), choice.to_string());
}

fn dark_map(theme: u8, program_is_dark: bool) -> bool {
    match theme {
        1 => false,
        2 => true,
        _ => program_is_dark,
    }
}

/// Starts `load` on a thread unless it is cached or enough jobs are running.
fn texture<K: std::hash::Hash + Eq + Clone + Send + 'static>(
    cache: &'static Cache<K>,
    jobs: &'static AtomicUsize,
    key: K,
    ctx: &egui::Context,
    load: impl FnOnce() -> Option<image::DynamicImage> + Send + 'static,
) -> Option<egui::TextureHandle> {
    let mut map = cache.lock().ok()?;
    if let Some(found) = map.get(&key) {
        return found.clone();
    }
    if jobs.load(Ordering::Relaxed) >= 2 {
        return None;
    }
    jobs.fetch_add(1, Ordering::Relaxed);
    map.insert(key.clone(), None);
    let ctx = ctx.clone();
    std::thread::spawn(move || {
        let loaded = load().map(|image| {
            let rgba = image.to_rgba8();
            let size = [rgba.width() as usize, rgba.height() as usize];
            let pixels = egui::ColorImage::from_rgba_unmultiplied(size, rgba.as_raw());
            ctx.load_texture("map", pixels, egui::TextureOptions::LINEAR)
        });
        let failed = loaded.is_none();
        if let Ok(mut map) = cache.lock() {
            map.insert(key.clone(), loaded);
        }
        jobs.fetch_sub(1, Ordering::Relaxed);
        ctx.request_repaint();
        if failed {
            std::thread::sleep(Duration::from_secs(30));
            if let Ok(mut map) = cache.lock() {
                map.remove(&key);
            }
            ctx.request_repaint();
        }
    });
    None
}

/// Disk copy first; an old copy is still used when the download fails.
fn fetch(dir: &Path, url: &str) -> Option<Vec<u8>> {
    use std::hash::{Hash, Hasher};
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    url.hash(&mut hasher);
    let file = dir.join(format!("map-{:016x}.bin", hasher.finish()));
    let fresh = std::fs::metadata(&file)
        .and_then(|m| m.modified())
        .is_ok_and(|t| t.elapsed().is_ok_and(|age| age < FRESH));
    if fresh && let Ok(bytes) = std::fs::read(&file) {
        return Some(bytes);
    }
    let mut command = std::process::Command::new("curl");
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    let output = command
        .args(["-sfL", "--max-time", "15", "-A"])
        .arg(concat!("JpegViewer/", env!("CARGO_PKG_VERSION")))
        .arg(url)
        .output();
    match output {
        Ok(out) if out.status.success() && !out.stdout.is_empty() => {
            if std::fs::create_dir_all(dir).is_ok() && std::fs::write(&file, &out.stdout).is_ok() {
                prune(dir);
            }
            Some(out.stdout)
        }
        _ => std::fs::read(&file).ok(),
    }
}

/// Deletes the oldest map files once they exceed the limit.
fn prune(dir: &Path) {
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    let mut files: Vec<_> = entries
        .filter_map(Result::ok)
        .filter(|e| e.file_name().to_string_lossy().starts_with("map-"))
        .filter_map(|e| e.metadata().ok().map(|m| (m.modified().ok(), m.len(), e.path())))
        .collect();
    let mut total: u64 = files.iter().map(|f| f.1).sum();
    files.sort();
    for (_, size, path) in files {
        if total <= CACHE_LIMIT {
            break;
        }
        if std::fs::remove_file(path).is_ok() {
            total -= size;
        }
    }
}

/// A Nominatim request, at most one per second as its usage policy requires.
fn lookup(dir: &Path, url: String, ctx: &egui::Context) -> Option<serde_json::Value> {
    type Answers = HashMap<String, (Instant, Option<serde_json::Value>)>;
    static ANSWERS: LazyLock<Mutex<Answers>> = LazyLock::new(Default::default);
    static TURN: Mutex<()> = Mutex::new(());
    let mut answers = ANSWERS.lock().ok()?;
    if let Some((asked, value)) = answers.get(&url)
        && (value.is_some() || asked.elapsed() < Duration::from_secs(30))
    {
        return value.clone();
    }
    answers.insert(url.clone(), (Instant::now(), None));
    let (dir, ctx) = (dir.to_path_buf(), ctx.clone());
    std::thread::spawn(move || {
        let Ok(_turn) = TURN.lock() else { return };
        let value = fetch(&dir, &url).and_then(|b| serde_json::from_slice(&b).ok());
        if let Ok(mut answers) = ANSWERS.lock() {
            answers.insert(url, (Instant::now(), value));
        }
        ctx.request_repaint();
        std::thread::sleep(Duration::from_millis(1100));
    });
    None
}

fn place_name(dir: &Path, (lat, lon): Coords, ctx: &egui::Context) -> String {
    let url = format!("{NOMINATIM}/reverse?format=jsonv2&zoom=14&lat={lat:.4}&lon={lon:.4}");
    let Some(found) = lookup(dir, url, ctx) else { return String::new() };
    let address = &found["address"];
    let first = |keys: &[&str]| keys.iter().find_map(|key| address[*key].as_str());
    let local = first(&["neighbourhood", "quarter", "suburb", "village"]);
    let city = first(&["city", "town", "municipality", "county"]);
    [local, city].into_iter().flatten().collect::<Vec<_>>().join(", ")
}

/// Recolours a light OpenStreetMap tile to match the dark full map.
fn darken(image: image::DynamicImage) -> image::DynamicImage {
    let mut rgba = image.to_rgba8();
    for pixel in rgba.pixels_mut() {
        let [r, g, b, _] = pixel.0.map(f32::from);
        let k = (((r + g + b) / 3.0 - 200.0) / 55.0).clamp(0.0, 1.0).powi(2);
        let park = g > r + 12.0 && g > b + 12.0;
        let color = if park {
            [40.0, 68.0, 60.0]
        } else {
            [28.0 + 82.0 * k, 38.0 + 84.0 * k, 55.0 + 85.0 * k]
        };
        pixel.0 = [color[0] as u8, color[1] as u8, color[2] as u8, 255];
    }
    image::DynamicImage::ImageRgba8(rgba)
}

#[derive(Clone, Copy)]
enum Icon { Pin, Map, Plus, Minus, External, Close }

pub(super) fn paint_map_icon(ui: &egui::Ui, center: Pos2, color: Color32) {
    crate::app::ui::paint_svg_icon(
        ui,
        Rect::from_center_size(center, vec2(16.0, 16.0)),
        crate::app::ui::SvgIcon::Map,
        color,
    );
}

fn paint_icon(painter: &egui::Painter, c: Pos2, icon: Icon, color: Color32) {
    let line = |a: (f32, f32), b: (f32, f32)| {
        painter.line_segment([c + vec2(a.0, a.1), c + vec2(b.0, b.1)], egui::Stroke::new(1.6, color));
    };
    let path = |points: &[(f32, f32)]| points.windows(2).for_each(|p| line(p[0], p[1]));
    match icon {
        Icon::Pin => {
            let tail = vec![c + vec2(-5.5, 0.0), c + vec2(5.5, 0.0), c + vec2(0.0, 9.0)];
            painter.add(egui::Shape::convex_polygon(tail, color, egui::Stroke::NONE));
            painter.circle_filled(c - vec2(0.0, 3.0), 6.5, color);
            painter.circle_filled(c - vec2(0.0, 3.0), 2.3, Color32::WHITE);
        }
        Icon::Map => {
            path(&[(-7.0, -4.0), (-2.5, -6.0), (2.5, -4.0), (7.0, -6.0), (7.0, 4.0), (2.5, 6.0), (-2.5, 4.0), (-7.0, 6.0), (-7.0, -4.0)]);
            line((-2.5, -6.0), (-2.5, 4.0));
            line((2.5, -4.0), (2.5, 6.0));
        }
        Icon::Plus => { line((-5.0, 0.0), (5.0, 0.0)); line((0.0, -5.0), (0.0, 5.0)); }
        Icon::Minus => line((-5.0, 0.0), (5.0, 0.0)),
        Icon::External => {
            path(&[(-1.0, -4.0), (-6.0, -4.0), (-6.0, 6.0), (4.0, 6.0), (4.0, 1.0)]);
            line((-1.0, 1.0), (6.0, -6.0));
            path(&[(1.0, -6.0), (6.0, -6.0), (6.0, -1.0)]);
        }
        Icon::Close => { line((-4.0, -4.0), (4.0, 4.0)); line((-4.0, 4.0), (4.0, -4.0)); }
    }
}

/// The dark rounded button of the mock-ups; `text` may be empty.
fn button(ui: &mut egui::Ui, rect: Rect, icon: Icon, text: &str) -> bool {
    let id = ui.scope_id().with((icon as u8, text));
    let response = ui.interact(rect, id, egui::Sense::click());
    let visuals = ui.visuals().clone();
    let fill = if response.hovered() {
        visuals.widgets.hovered.bg_fill
    } else {
        visuals.panel_fill.gamma_multiply(0.92)
    };
    ui.painter().rect_filled(rect, 6.0, fill);
    let ink = visuals.text_color();
    let x = if text.is_empty() { rect.center().x } else { rect.left() + 15.0 };
    paint_icon(ui.painter(), Pos2::new(x, rect.center().y), icon, ink);
    let at = Pos2::new(rect.left() + 28.0, rect.center().y);
    let font = egui::FontId::proportional(13.0);
    ui.painter().text(at, egui::Align2::LEFT_CENTER, text, font, ink);
    response.clicked()
}

fn file_name(entry: &ImageEntry) -> String {
    let name = match entry {
        ImageEntry::File(path) => path.to_string_lossy().into_owned(),
        ImageEntry::Zip(item) => item.name.clone(),
        ImageEntry::S7z(item) => item.name.clone(),
        ImageEntry::Rar(item) => item.name.clone(),
    };
    name.rsplit(['/', '\\']).next().unwrap_or_default().to_owned()
}

fn thumbnail(entry: &ImageEntry) -> Option<image::DynamicImage> {
    use image::ImageDecoder;
    let bytes = crate::app::loading::read_entry_bytes_cancellable(entry, None).ok()?;
    let name = file_name(entry).to_ascii_lowercase();
    if name.ends_with(".heic") || name.ends_with(".heif") {
        // The `image` crate cannot read HEIC, so use the viewer's HEIC library.
        let out = heic::DecoderConfig::new()
            .decode(bytes.as_slice(), heic::PixelLayout::Rgba8)
            .ok()?;
        let full = image::RgbaImage::from_raw(out.width, out.height, out.data)?;
        return Some(image::DynamicImage::ImageRgba8(full).thumbnail(96, 96));
    }
    let reader = image::ImageReader::new(std::io::Cursor::new(bytes.as_slice()))
        .with_guessed_format()
        .ok()?;
    let mut decoder = reader.into_decoder().ok()?;
    let orientation = decoder.orientation().ok()?;
    let mut image = image::DynamicImage::from_decoder(decoder).ok()?;
    image.apply_orientation(orientation);
    Some(image.thumbnail(96, 96))
}

/// Draws the map and applies drag and wheel zoom. Returns each pin's position.
fn draw_map(
    ui: &mut egui::Ui,
    rect: Rect,
    view: &mut View,
    pins: &[Coords],
    dir: &Path,
    dark: bool,
    zoom_on_double_click: bool,
) -> Vec<Pos2> {
    let response = ui.allocate_rect(rect, egui::Sense::click_and_drag());
    if zoom_on_double_click && response.double_clicked() {
        zoom_by(view, 1);
    }
    if response.hovered() {
        let wheel = ui.input(|input| input.smooth_scroll_delta.y);
        let id = response.id.with("wheel");
        let total = ui.data_mut(|d| d.get_temp::<f32>(id).unwrap_or(0.0)) + wheel;
        if total.abs() >= 40.0 {
            view.zoom = view.zoom.saturating_add_signed(total.signum() as i8).clamp(1, 19);
        }
        ui.data_mut(|d| d.insert_temp(id, if total.abs() >= 40.0 { 0.0 } else { total }));
    }
    let ease = 1.0 - (-ui.input(|i| i.stable_dt).min(0.05) * 14.0).exp();
    view.shown += (f32::from(view.zoom) - view.shown) * ease;
    let drag = response.drag_delta();
    if drag != egui::Vec2::ZERO {
        view.goal = None;
    }
    if let Some(goal) = view.goal {
        view.center.0 += (goal.0 - view.center.0) * f64::from(ease);
        view.center.1 += (goal.1 - view.center.1) * f64::from(ease);
        if (goal.0 - view.center.0).abs() + (goal.1 - view.center.1).abs() < 1e-7 {
            view.goal = None;
        }
    }
    if (f32::from(view.zoom) - view.shown).abs() > 0.002 || view.goal.is_some() {
        ui.ctx().request_repaint();
    } else {
        view.shown = f32::from(view.zoom);
    }
    let level = view.shown.round().clamp(1.0, 19.0) as u8;
    let world = 256.0 * f64::from(view.shown).exp2();
    let count = 1i64 << level;
    // On-screen size of one tile while between zoom levels.
    let tile_side = world / count as f64;
    view.center.0 = (view.center.0 - f64::from(drag.x) / world).clamp(0.0, 1.0);
    view.center.1 = (view.center.1 - f64::from(drag.y) / world).clamp(0.0, 1.0);
    let painter = ui.painter().with_clip_rect(rect);
    painter.rect_filled(rect, 0.0, Color32::from_gray(45));
    let left = view.center.0 * world - f64::from(rect.width()) / 2.0;
    let top = view.center.1 * world - f64::from(rect.height()) / 2.0;
    let uv = Rect::from_min_max(Pos2::ZERO, egui::pos2(1.0, 1.0));
    for x in (left / tile_side).floor() as i64..=((left + f64::from(rect.width())) / tile_side) as i64 {
        for y in (top / tile_side).floor() as i64..=((top + f64::from(rect.height())) / tile_side) as i64 {
            if x < 0 || y < 0 || x >= count || y >= count {
                continue;
            }
            let z = level;
            let dir = dir.to_path_buf();
            let load = move || {
                let url = format!("https://tile.openstreetmap.org/{z}/{x}/{y}.png");
                let tile = image::load_from_memory(&fetch(&dir, &url)?).ok()?;
                Some(if dark { darken(tile) } else { tile })
            };
            if let Some(tile) = texture(&TILES, &TILE_JOBS, (z, x, y, dark), ui.ctx(), load) {
                let offset = vec2(
                    (x as f64 * tile_side - left) as f32,
                    (y as f64 * tile_side - top) as f32,
                );
                let place = Rect::from_min_size(
                    rect.min + offset,
                    egui::Vec2::splat(tile_side as f32 + 0.5),
                );
                painter.image(tile.id(), place, uv, Color32::WHITE);
            }
        }
    }
    painter.text(
        rect.right_bottom() - vec2(4.0, 2.0),
        egui::Align2::RIGHT_BOTTOM,
        "© OpenStreetMap contributors",
        egui::FontId::proportional(10.0),
        if dark { Color32::WHITE } else { Color32::BLACK },
    );
    pins.iter()
        .map(|&pin| {
            let (x, y) = project(pin);
            rect.min + vec2((x * world - left) as f32, (y * world - top) as f32)
        })
        .collect()
}

/// Closes the full map on Escape. Runs before the app's own key handling and
/// consumes the key, so Escape does not also leave fullscreen or the window.
pub fn close_map_on_escape(ctx: &egui::Context) {
    let frame = ctx.cumulative_frame_nr();
    let shown = ctx.data_mut(|d| d.get_temp::<u64>(egui::Id::unique("full_map_frame")));
    if shown.is_none_or(|seen| frame.saturating_sub(seen) > 1) {
        return;
    }
    let shown_id = ctx.data_mut(|d| d.get_temp::<egui::Id>(egui::Id::unique("full_map_id")));
    let Some(id) = shown_id else {
        return;
    };
    let Some(mut view) = ctx.data_mut(|d| d.get_temp::<View>(id)) else {
        return;
    };
    if view.mode == Mode::Full
        && ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape))
    {
        view.mode = Mode::Mini;
        view.goal = Some(project(view.at));
        ctx.data_mut(|d| d.insert_temp(id, view));
        ctx.request_repaint();
    }
}

pub fn render_map_overlay(app: &mut ViewerApp, ctx: &egui::Context, canvas: Rect) {
    use crate::app::workspace::WorkspaceTabKind as Kind;
    if app.workspace.active_kind() == Kind::Masonry {
        render_masonry_map(app, ctx, canvas);
        return;
    }
    if !matches!(app.workspace.active_kind(), Kind::Viewer | Kind::Image) {
        return;
    }
    let Some(entry) = app.image_entries.get(app.current_index) else {
        return;
    };
    let Some(Some(here)) = coordinates(entry, ctx) else {
        return;
    };
    let Some(dir) = app.settings_manager.path().parent().map(|p| p.join("cache")) else {
        return;
    };
    let id = egui::Id::unique("photo_map");
    let start = || View {
        mode: Mode::Closed, zoom: 14, center: project(here), at: here,
        query: String::new(), search: String::new(), shown: 14.0, goal: None, menu: false,
    };
    let mut view = ctx.data_mut(|d| d.get_temp::<View>(id)).unwrap_or_else(start);
    if view.at != here {
        // Another photo: follow it.
        (view.at, view.center) = (here, project(here));
    }
    if view.mode == Mode::Closed && !app.overlay_visible {
        return;
    }
    let area = |id: egui::Id| {
        egui::Area::new(id).order(egui::Order::Foreground).movable(false).fade_in(false)
    };
    // The map button is auto-sized inside an Area. Re-run the Area sizing pass
    // when a theme changes its font metrics so its previous width is not reused.
    let theme_identity = crate::ui_theme::active_theme_paint_tokens(ctx)
        .map(|tokens| format!("{}:{:?}", tokens.theme_id, tokens.mode))
        .unwrap_or_else(|| "default".to_owned());
    let sizing_signature = format!(
        "{theme_identity}:{:.3}:{:?}:{:?}",
        ctx.pixels_per_point(),
        ctx.global_style().text_styles.get(&egui::TextStyle::Button),
        ctx.global_style().spacing.button_padding,
    );
    let sizing_signature_id = id.with("map_button_theme_signature");
    let map_button_sizing_changed = ctx.data(|data| {
        data.get_temp::<String>(sizing_signature_id)
            .is_some_and(|previous| previous != sizing_signature)
    });
    ctx.data_mut(|data| data.insert_temp(sizing_signature_id, sizing_signature));
    let mut picked = None;
    let full = ctx.animate_bool_with_time(id.with("full"), view.mode == Mode::Full, 0.3);
    if full > 0.0 {
        let open = 1.0 - (1.0 - full).powi(3);
        let shown = ctx.cumulative_frame_nr();
        ctx.data_mut(|d| d.insert_temp(egui::Id::unique("full_map_frame"), shown));
        ctx.data_mut(|d| d.insert_temp(egui::Id::unique("full_map_id"), id));
        // Morph between the mini map's picture and the whole canvas.
        let from = ctx
            .data_mut(|d| d.get_temp::<Rect>(egui::Id::unique("mini_rect")))
            .unwrap_or(canvas);
        let surface = Rect::from_min_max(
            from.min + (canvas.min - from.min) * open,
            from.max + (canvas.max - from.max) * open,
        );
        ctx.animate_bool_with_time(id.with("mini"), app.overlay_visible, 0.18);
        area(id.with("surface"))
            .order(egui::Order::Tooltip)
            .constrain(false)
            .fixed_pos(surface.min)
            .show(ctx, |ui| {
                let current = Some(app.current_index);
                let size = surface.size();
                picked = full_map(&app.image_entries, current, ui, size, &mut view, here, &dir, open);
            });
        if view.mode != Mode::Full {
            picked = None;
        }
    } else {
        // The button sits on top of the image counter.
        let frame = ctx.cumulative_frame_nr();
        let counter = ctx
            .data_mut(|d| d.get_temp::<(u64, Rect)>(egui::Id::unique("counter_rect")))
            .filter(|(seen, rect)| {
                frame.saturating_sub(*seen) <= 1 && rect.center().y > canvas.center().y
            })
            .map(|(_, rect)| rect);
        let corner = counter.map_or(canvas.right_bottom() - vec2(8.0, 8.0), |c| {
            c.right_top() - vec2(0.0, 8.0)
        });
        let mut lift = 0.0;
        if app.overlay_visible {
            let shown = area(id.with("button"))
                .sizing_pass(map_button_sizing_changed)
                .pivot(egui::Align2::RIGHT_BOTTOM)
                .fixed_pos(corner)
                .show(ctx, |ui| {
                    crate::app::ui::toolbar_frame(ctx).show(ui, |ui| {
                        let response = ui.add(
                            crate::app::ui::AppButton::new("Map")
                                .icon(crate::app::ui::SvgIcon::Map)
                                .frame(false),
                        );
                        if response.clicked() {
                            view.mode =
                                if view.mode == Mode::Closed { Mode::Mini } else { Mode::Closed };
                        }
                    });
                });
            lift = shown.response.rect.height() + 8.0;
        }
        // The mini map hides and returns with the navigation overlay.
        let mini = view.mode == Mode::Mini && app.overlay_visible;
        let alpha = ctx.animate_bool_with_time(id.with("mini"), app.overlay_visible, 0.18);
        if mini {
            area(id)
                .pivot(egui::Align2::RIGHT_BOTTOM)
                .fixed_pos(corner - vec2(0.0, lift))
                .show(ctx, |ui| {
                    ui.multiply_opacity(alpha);
                    mini_map(ui, canvas, &mut view, here, &dir);
                });
        }
    }
    if let Some(index) = picked {
        view.mode = Mode::Mini;
        if app.workspace.active_kind() == Kind::Viewer {
            app.open_primary_viewer_at_index(ctx, index);
        } else {
            app.navigate_images(ctx, index as i32 - app.current_index as i32);
        }
    }
    ctx.data_mut(|d| d.insert_temp(id, view));
}

/// The red location pin, centred slightly above `tip`.
pub(crate) fn paint_location_pin(painter: &egui::Painter, center: Pos2) {
    paint_icon(painter, center, Icon::Pin, Color32::from_rgb(232, 62, 62));
}

fn masonry_map_id() -> egui::Id {
    egui::Id::unique("masonry_map")
}

/// Which Masonry tab has its map open.
fn masonry_map_tab() -> egui::Id {
    egui::Id::unique("masonry_map_tab")
}

pub(crate) fn masonry_map_open(app: &ViewerApp, ctx: &egui::Context) -> bool {
    let tab = app.workspace.active_tab().map(|tab| tab.id);
    ctx.data_mut(|d| d.get_temp::<u64>(masonry_map_tab())).is_some_and(|open| Some(open) == tab)
        && ctx
            .data_mut(|d| d.get_temp::<View>(masonry_map_id()))
            .is_some_and(|view| view.mode == Mode::Full)
}

/// Opens the full map over Masonry, centred on `here`.
pub(crate) fn open_masonry_map(ctx: &egui::Context, tab_id: u64, here: Coords) {
    let view = View {
        mode: Mode::Full, zoom: 12, center: project(here), at: here,
        query: String::new(), search: String::new(), shown: 12.0, goal: None, menu: false,
    };
    ctx.data_mut(|d| {
        d.insert_temp(masonry_map_id(), view);
        d.insert_temp(masonry_map_tab(), tab_id);
    });
    ctx.request_repaint();
}

fn render_masonry_map(app: &mut ViewerApp, ctx: &egui::Context, canvas: Rect) {
    if !masonry_map_open(app, ctx) {
        return;
    }
    let id = masonry_map_id();
    let Some(mut view) = ctx.data_mut(|d| d.get_temp::<View>(id)) else {
        return;
    };
    let Some(dir) = app.settings_manager.path().parent().map(|p| p.join("cache")) else {
        return;
    };
    let tab_index = app.workspace.active_index;
    // Photos hidden by the visibility settings stay off the map too.
    let entries = app.masonry_mappable_entries(tab_index);
    let here = view.at;
    let shown = ctx.cumulative_frame_nr();
    ctx.data_mut(|d| {
        d.insert_temp(egui::Id::unique("full_map_frame"), shown);
        d.insert_temp(egui::Id::unique("full_map_id"), id);
    });
    let mut picked = None;
    egui::Area::new(id.with("surface"))
        .order(egui::Order::Tooltip)
        .movable(false)
        .fade_in(false)
        .constrain(false)
        .fixed_pos(canvas.min)
        .show(ctx, |ui| {
            picked = full_map(&entries, None, ui, canvas.size(), &mut view, here, &dir, 1.0);
        });
    if let Some(entry) = picked.and_then(|index| entries.get(index)) {
        view.mode = Mode::Closed;
        app.open_masonry_entry_in_viewer(tab_index, entry, ctx);
    }
    ctx.data_mut(|d| d.insert_temp(id, view));
}

fn zoom_by(view: &mut View, step: i8) {
    view.zoom = view.zoom.saturating_add_signed(step).clamp(1, 19);
}

fn mini_map(ui: &mut egui::Ui, canvas: Rect, view: &mut View, here: Coords, dir: &Path) {
    let width = (canvas.width() - 48.0).clamp(200.0, 380.0);
    let frame = crate::app::ui::toolbar_frame(ui.ctx()).inner_margin(10);
    frame.show(ui, |ui| {
        ui.set_width(width);
        let (header, _) = ui.allocate_exact_size(vec2(width, 22.0), egui::Sense::hover());
        let red = Color32::from_rgb(232, 62, 62);
        paint_icon(ui.painter(), header.left_center() + vec2(8.0, 0.0), Icon::Pin, red);
        let name = place_name(dir, here, ui.ctx());
        let (ns, ew) = (if here.0 < 0.0 { 'S' } else { 'N' }, if here.1 < 0.0 { 'W' } else { 'E' });
        let coords = format!("{:.4}° {ns}, {:.4}° {ew}", here.0.abs(), here.1.abs());
        let title = if name.is_empty() { coords } else { format!("{name} | {coords}") };
        ui.painter().with_clip_rect(header).text(
            header.left_center() + vec2(22.0, 0.0),
            egui::Align2::LEFT_CENTER,
            title,
            egui::FontId::proportional(13.0),
            ui.visuals().text_color(),
        );
        let (rect, _) = ui.allocate_exact_size(vec2(width, 165.0), egui::Sense::hover());
        ui.data_mut(|d| d.insert_temp(egui::Id::unique("mini_rect"), rect));
        let dark = dark_map(theme(ui.ctx(), dir), ui.visuals().dark_mode);
        for pin in draw_map(ui, rect, view, &[here], dir, dark, false) {
            let painter = ui.painter().with_clip_rect(rect);
            paint_icon(&painter, pin - vec2(0.0, 9.0), Icon::Pin, red);
        }
        let square = |x: f32, y: f32| Rect::from_min_size(rect.min + vec2(x, y), vec2(30.0, 30.0));
        if button(ui, square(8.0, 87.0), Icon::Plus, "") {
            zoom_by(view, 1);
        }
        if button(ui, square(8.0, 127.0), Icon::Minus, "") {
            zoom_by(view, -1);
        }
        let open = Rect::from_min_size(rect.right_top() + vec2(-148.0, 8.0), vec2(140.0, 30.0));
        if button(ui, open, Icon::External, "Open in Full Map") {
            view.mode = Mode::Full;
        }
    });
}

fn full_map(
    entries: &[ImageEntry],
    current_index: Option<usize>,
    ui: &mut egui::Ui,
    size: egui::Vec2,
    view: &mut View,
    here: Coords,
    dir: &Path,
    open: f32,
) -> Option<usize> {
    let photos: Vec<(usize, ImageEntry, Coords)> = entries
        .iter()
        .enumerate()
        .filter_map(|(index, entry)| {
            Some((index, entry.clone(), coordinates(entry, ui.ctx())??))
        })
        .collect();
    let (rect, _) = ui.allocate_exact_size(size, egui::Sense::hover());
    let pins: Vec<Coords> = photos.iter().map(|photo| photo.2).collect();
    let chosen = theme(ui.ctx(), dir);
    let dark = dark_map(chosen, ui.visuals().dark_mode);
    let positions = draw_map(ui, rect, view, &pins, dir, dark, true);
    let painter = ui.painter().with_clip_rect(rect);
    let orange = Color32::from_rgb(226, 150, 115);
    let mut tooltip = None;
    let mut picked = None;
    const SIDE: f32 = 54.0;
    // Each group is one row of cards above its pins, ordered left to right
    // like the pins themselves so the leader lines do not cross.
    let row = |group: &[usize]| {
        let count = group.len() as f32;
        let step = (SIDE + 8.0).min((rect.width() - SIDE - 16.0) / count.max(1.0));
        let width = step * (count - 1.0) + SIDE;
        let mean = group.iter().map(|&i| positions[i].x).sum::<f32>() / count;
        let top = group.iter().map(|&i| positions[i].y).fold(f32::MAX, f32::min);
        let left = (mean - width / 2.0).min(rect.right() - width - 8.0).max(rect.left() + 8.0);
        let lift = if count > 1.0 { 26.0 } else { 9.0 };
        let y = (top - lift - SIDE).max(rect.top() + 8.0);
        (Rect::from_min_size(Pos2::new(left, y), vec2(width, SIDE)), step)
    };
    let mut groups: Vec<Vec<usize>> = (0..photos.len())
        .filter(|&i| rect.contains(positions[i]))
        .map(|i| vec![i])
        .collect();
    // Merge groups until no two rows touch.
    'merge: loop {
        for a in 0..groups.len() {
            for b in a + 1..groups.len() {
                if row(&groups[a]).0.expand(3.0).intersects(row(&groups[b]).0) {
                    let other = groups.remove(b);
                    groups[a].extend(other);
                    continue 'merge;
                }
            }
        }
        break;
    }
    for group in &mut groups {
        group.sort_by(|&a, &b| positions[a].x.total_cmp(&positions[b].x));
    }
    let slots: Vec<(usize, Pos2)> = groups
        .iter()
        .flat_map(|group| {
            let (area, step) = row(group);
            group.iter().enumerate().map(move |(n, &i)| {
                (i, Pos2::new(area.left() + SIDE / 2.0 + step * n as f32, area.center().y))
            })
        })
        .collect();
    for (number, slot) in slots {
        let (index, photo, at) = &photos[number];
        let pin = positions[number];
        let current = Some(*index) == current_index;
        let id = ui.scope_id().with(("pin", *index));
        // Offsets are animated relative to the pin, so panning stays direct
        // while a change of layout glides.
        let x = ui.ctx().animate_value_with_time(id.with("x"), slot.x - pin.x, 0.3);
        let y = ui.ctx().animate_value_with_time(id.with("y"), slot.y - pin.y, 0.3);
        let center = pin + vec2(x, y);
        let response = ui.interact(
            Rect::from_center_size(center, vec2(SIDE, SIDE)),
            id,
            egui::Sense::click(),
        );
        let hover = ui.ctx().animate_bool_with_time(id.with("hover"), response.hovered(), 0.15);
        let card = Rect::from_center_size(center, egui::Vec2::splat(SIDE + 6.0 * hover));
        let border = if current { orange } else { Color32::WHITE };
        let radius: u8 = if current { 30 } else { 9 };
        let base = Pos2::new(center.x, card.bottom());
        painter.line_segment([pin, base], egui::Stroke::new(2.0, border));
        painter.circle_filled(pin, 4.0, border);
        if current {
            painter.circle_filled(center, card.width() / 2.0 + 6.0, orange.gamma_multiply(0.45));
        }
        painter.rect_filled(card, radius, border);
        let owned = photo.clone();
        let load = move || thumbnail(&owned);
        if let Some(image) = texture(&THUMBS, &THUMB_JOBS, photo.get_id(), ui.ctx(), load) {
            egui::Image::new(&image)
                .maintain_aspect_ratio(false)
                .corner_radius(radius.saturating_sub(3))
                .paint_at(ui, card.shrink(3.0));
        }
        let badge = card.left_top() + vec2(9.0, 9.0);
        painter.circle_filled(badge, 8.0, Color32::from_black_alpha(200));
        let font = egui::FontId::proportional(10.0);
        painter.text(badge, egui::Align2::CENTER_CENTER, number + 1, font, Color32::WHITE);
        if response.hovered() {
            tooltip = Some((photo, *at, card, hover));
        }
        if response.clicked() {
            picked = Some(*index);
        }
    }
    // Arrows on the edge point towards photos that are out of view.
    if open >= 1.0 {
        let inner = rect.shrink(28.0);
        let mut edges: Vec<(Pos2, Pos2, Vec<usize>)> = Vec::new();
        for (number, &pin) in positions.iter().enumerate() {
            if rect.contains(pin) {
                continue;
            }
            let mut at = pin.clamp(inner.min, inner.max);
            if at.x > rect.right() - 340.0 && at.y < rect.top() + 120.0 {
                at.y = rect.top() + 120.0;
            }
            match edges.iter_mut().find(|edge| edge.0.distance(at) < 46.0) {
                Some(edge) => edge.2.push(number),
                None => edges.push((at, pin, vec![number])),
            }
        }
        for (slot, (at, towards, members)) in edges.into_iter().enumerate() {
            let hit = Rect::from_center_size(at, vec2(36.0, 36.0));
            let id = ui.scope_id().with(("edge", slot));
            let response = ui.interact(hit, id, egui::Sense::click());
            let way = (towards - at).normalized();
            let side = vec2(-way.y, way.x) * 8.0;
            let tip = at + way * 26.0;
            let tail = vec![at + way * 14.0 + side, tip, at + way * 14.0 - side];
            painter.add(egui::Shape::convex_polygon(tail, orange, egui::Stroke::NONE));
            painter.circle_filled(at, if response.hovered() { 18.0 } else { 16.0 }, orange);
            let label = if members.len() == 1 {
                (members[0] + 1).to_string()
            } else {
                format!("+{}", members.len())
            };
            let font = egui::FontId::proportional(13.0);
            painter.text(at, egui::Align2::CENTER_CENTER, label, font, Color32::BLACK);
            if response.clicked() {
                let count = members.len() as f64;
                let sum = members.iter().fold((0.0, 0.0), |sum, &i| {
                    let point = project(photos[i].2);
                    (sum.0 + point.0, sum.1 + point.1)
                });
                view.goal = Some((sum.0 / count, sum.1 / count));
            }
        }
    }
    if let Some((photo, at, card, fade)) = tooltip {
        use crate::app::ui::{SvgIcon, paint_svg_icon};
        let mut rows = vec![(SvgIcon::Image, file_name(photo))];
        let name = place_name(dir, at, ui.ctx());
        if !name.is_empty() {
            rows.push((SvgIcon::ContextLocate, name));
        }
        rows.push((SvgIcon::Pin, format!("{:.4}, {:.4}", at.0, at.1)));
        if let Some(date) = date_taken(photo) {
            rows.push((SvgIcon::Interval, date));
        }
        let ink = ui.visuals().text_color().gamma_multiply(fade);
        let galleys: Vec<_> = rows
            .into_iter()
            .map(|(icon, text)| {
                let font = egui::FontId::proportional(13.0);
                (icon, painter.layout_no_wrap(text, font, ink))
            })
            .collect();
        let widest = galleys.iter().map(|row| row.1.size().x).fold(0.0, f32::max);
        let size = vec2(widest + 44.0, galleys.len() as f32 * 20.0 + 12.0);
        let mut min = card.left_top() - vec2(size.x + 8.0, 0.0);
        if min.x < rect.left() {
            min.x = card.right() + 8.0;
        }
        let fill = ui.visuals().panel_fill.gamma_multiply(0.95 * fade);
        painter.rect_filled(Rect::from_min_size(min, size), 6.0, fill);
        for (row, (icon, galley)) in galleys.into_iter().enumerate() {
            let at = min + vec2(9.0, 8.0 + row as f32 * 20.0);
            paint_svg_icon(ui, Rect::from_min_size(at, vec2(15.0, 15.0)), icon, ink);
            painter.galley(at + vec2(24.0, 0.0), galley, ink);
        }
    }
    // The controls appear once the map has finished expanding.
    if open < 0.9 {
        return picked;
    }
    let corner = |x: f32, y: f32| {
        Rect::from_min_size(rect.right_top() + vec2(x, y), vec2(34.0, 34.0))
    };
    if button(ui, corner(-42.0, 8.0), Icon::Close, "") {
        view.mode = Mode::Mini;
        view.goal = Some(project(here));
    }
    if button(ui, corner(-92.0, 52.0), Icon::Minus, "") {
        zoom_by(view, -1);
    }
    if button(ui, corner(-42.0, 52.0), Icon::Plus, "") {
        zoom_by(view, 1);
    }
    let entry = |row: f32| {
        Rect::from_min_size(rect.right_top() + vec2(-308.0, 52.0 + row * 36.0), vec2(206.0, 34.0))
    };
    let label = format!("Theme: {}", THEMES[usize::from(chosen)]);
    if button(ui, entry(0.0), Icon::Map, &label) {
        view.menu = !view.menu;
    }
    // A painted drop-down arrow.
    let tip = entry(0.0).right_center() - vec2(14.0, -3.0);
    ui.painter().add(egui::Shape::convex_polygon(
        vec![tip + vec2(-4.0, -5.0), tip + vec2(4.0, -5.0), tip],
        ui.visuals().text_color(),
        egui::Stroke::NONE,
    ));
    if view.menu {
        for (choice, name) in (0u8..).zip(THEMES) {
            let mark = if choice == chosen { "• " } else { "   " };
            let text = format!("{mark}{name}");
            if button(ui, entry(f32::from(choice) + 1.0), Icon::Map, &text) {
                view.menu = false;
                set_theme(ui.ctx(), dir, choice);
            }
        }
    }
    let width = (rect.width() - 70.0).min(270.0);
    let search = Rect::from_min_size(rect.right_top() + vec2(-width - 50.0, 8.0), vec2(width, 34.0));
    let field = egui::TextEdit::singleline(&mut view.query)
        .hint_text("🔍 Search location...")
        .align(egui::Align2::LEFT_CENTER);
    let entered = ui.input(|i| i.key_pressed(egui::Key::Enter));
    if ui.put(search, field).lost_focus() && entered {
        view.search = view.query.trim().to_owned();
    }
    if !view.search.is_empty() {
        let query: String = view.search.bytes().map(|b| format!("%{b:02X}")).collect();
        let url = format!("{NOMINATIM}/search?format=jsonv2&limit=1&q={query}");
        if let Some(found) = lookup(dir, url, ui.ctx()) {
            let number = |key: &str| found[0][key].as_str()?.parse::<f64>().ok();
            if let (Some(lat), Some(lon)) = (number("lat"), number("lon")) {
                (view.goal, view.zoom) = (Some(project((lat, lon))), 13);
            }
            view.search.clear();
        }
    }
    picked
}
