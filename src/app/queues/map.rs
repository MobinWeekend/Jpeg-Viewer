//! Mini map and full map for geotagged photos. Tiles come from OpenStreetMap
//! through the system `curl`, only once the map is open, and are kept on disk.
use crate::input::shortcuts::ViewerCommand;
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
struct View {
    angle: f32, mode: Mode, zoom: u8, center: (f64, f64), at: Coords, query: String, search: String, shown: f32, goal: Option<(f64, f64)>, menu: bool }

fn project((lat, lon): Coords) -> (f64, f64) {
    let lat = lat.clamp(-85.05, 85.05).to_radians();
    let y = (1.0 - (lat.tan() + 1.0 / lat.cos()).ln() / std::f64::consts::PI) / 2.0;
    ((lon + 180.0) / 360.0, y)
}

/// The theme choice, shared by the mini map and every full map.
fn theme(ctx: &egui::Context) -> u8 {
    ctx.data(|d| d.get_temp::<u8>(egui::Id::unique("map_theme")))
        .filter(|&theme| usize::from(theme) < THEMES.len())
        .unwrap_or(0)
}

fn set_theme(ctx: &egui::Context, choice: u8) {
    ctx.data_mut(|d| {
        d.insert_temp(egui::Id::unique("map_theme"), choice);
        d.insert_temp(egui::Id::unique("map_theme_chosen"), choice);
    });
    ctx.request_repaint();
}

/// Saves a choice made on the map, then hands the saved theme to the maps.
fn sync_theme(app: &mut ViewerApp, ctx: &egui::Context) {
    let chosen = ctx.data_mut(|d| d.remove_temp::<u8>(egui::Id::unique("map_theme_chosen")));
    if let Some(choice) = chosen {
        let _ = app
            .settings_manager
            .update(|settings| settings.map_theme = choice);
    }
    let saved = app.settings_manager.get().map_theme;
    ctx.data_mut(|d| d.insert_temp(egui::Id::unique("map_theme"), saved));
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
const PIN_RED: Color32 = Color32::from_rgb(232, 62, 62);

fn button(ui: &mut egui::Ui, rect: Rect, icon: Icon, text: &str) -> bool {
    let id = ui.scope_id().with((icon as u8, text));
    let response = ui.interact(rect, id, egui::Sense::click());
    let visuals = ui.visuals().clone();
    let fill = if response.hovered() {
        visuals.widgets.hovered.bg_fill
    } else {
        visuals.panel_fill.gamma_multiply(0.92)
    };
    let radius = crate::ui_theme::widget_corner_radius(ui.ctx());
    ui.painter().rect_filled(rect, radius, fill);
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
    // Right-drag or Shift+wheel rotates; Ctrl+wheel and pinch zoom.
    if response.dragged_by(egui::PointerButton::Secondary) {
        view.angle += response.drag_delta().x * 0.008;
    }
    if response.hovered() {
        let (turn, pinch) = ui.input(|i| (i.smooth_scroll_delta.x, i.zoom_delta()));
        view.angle += turn * 0.004;
        let id = response.id.with("pinch");
        let total = ui.data_mut(|d| d.get_temp::<f32>(id).unwrap_or(1.0)) * pinch;
        let step = if total > 1.25 { 1 } else if total < 0.8 { -1 } else { 0 };
        if step != 0 {
            zoom_by(view, step);
        }
        ui.data_mut(|d| d.insert_temp(id, if step == 0 { total } else { 1.0 }));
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
    let drag = if response.dragged_by(egui::PointerButton::Primary) {
        response.drag_delta()
    } else {
        egui::Vec2::ZERO
    };
    let turn = egui::emath::Rot2::from_angle(view.angle);
    let drag = turn.inverse() * drag;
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
    painter.rect_filled(rect, 0.0, ui.visuals().extreme_bg_color);
    // A rotated map needs tiles out to the corners' radius.
    let reach = if view.angle == 0.0 { rect.size() } else { egui::Vec2::splat(rect.size().length()) };
    let left = view.center.0 * world - f64::from(reach.x) / 2.0;
    let top = view.center.1 * world - f64::from(reach.y) / 2.0;
    let origin = rect.center() - reach / 2.0;
    let uv = Rect::from_min_max(Pos2::ZERO, egui::pos2(1.0, 1.0));
    for x in (left / tile_side).floor() as i64..=((left + f64::from(reach.x)) / tile_side) as i64 {
        for y in (top / tile_side).floor() as i64..=((top + f64::from(reach.y)) / tile_side) as i64 {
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
                    origin + offset,
                    egui::Vec2::splat(tile_side as f32 + 0.5),
                );
                let mut mesh = egui::Mesh::with_texture(tile.id());
                mesh.add_rect_with_uv(place, uv, Color32::WHITE);
                mesh.rotate(turn, rect.center());
                painter.add(egui::Shape::mesh(mesh));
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
            let offset = vec2(((x - view.center.0) * world) as f32, ((y - view.center.1) * world) as f32);
            rect.center() + turn * offset
        })
        .collect()
}

/// Escape closes the Map tab. Runs before the app's own key handling and
/// consumes the key, so Escape does not also leave fullscreen or the window.
pub fn close_map_on_escape(app: &mut ViewerApp, ctx: &egui::Context) {
    if app.workspace.active_kind() == crate::app::workspace::WorkspaceTabKind::Map
        && ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape))
    {
        close_map_tab(app, ctx);
    }
}

fn close_map_tab(app: &mut ViewerApp, ctx: &egui::Context) {
    let Some(map) = app.workspace.active_tab().map(|tab| tab.id) else {
        return;
    };
    if let Some(source) = ctx.data_mut(|d| d.get_temp::<u64>(map_source_id())) {
        app.activate_workspace_tab(source);
    }
    app.close_workspace_tab(map);
    ctx.request_repaint();
}

fn map_view_id() -> egui::Id {
    egui::Id::unique("map_tab_view")
}

/// The tab the Map tab was opened from.
fn map_source_id() -> egui::Id {
    egui::Id::unique("map_tab_source")
}

fn new_view(mode: Mode, zoom: u8, here: Coords) -> View {
    View {
        angle: 0.0, mode, zoom, center: project(here), at: here, shown: f32::from(zoom),
        query: String::new(), search: String::new(), goal: None, menu: false,
    }
}

/// Records where the Map tab was opened from. The mini map's view carries over
/// so the tab continues exactly where the opening animation ended.
pub(crate) fn reset_map_view(ctx: &egui::Context, source: Option<u64>, here: Coords) {
    ctx.data_mut(|d| {
        if let Some(source) = source {
            d.insert_temp(map_source_id(), source);
        }
        let mut view = d
            .get_temp::<View>(egui::Id::unique("photo_map"))
            .filter(|view| view.at == here)
            .unwrap_or_else(|| new_view(Mode::Full, 12, here));
        view.mode = Mode::Full;
        d.insert_temp(map_view_id(), view);
        d.remove::<usize>(selected_id());
    });
    ctx.request_repaint();
}

/// The photo picked with the keyboard, when it differs from the viewer's.
fn selected_id() -> egui::Id {
    egui::Id::unique("map_tab_selected")
}

fn current_in(app: &ViewerApp, entries: &[ImageEntry]) -> Option<usize> {
    let id = app.image_entries.get(app.current_index)?.get_id();
    entries.iter().position(|entry| entry.get_id() == id)
}

/// Shows `entry` in the main viewer, from the Browse queue when it is there.
fn show_in_viewer(app: &mut ViewerApp, entry: ImageEntry, ctx: &egui::Context) {
    app.activate_primary_viewer_tab();
    let id = entry.get_id();
    match app.image_entries.iter().position(|other| other.get_id() == id) {
        Some(index) => app.open_primary_viewer_at_index(ctx, index),
        None => app.open_entry_in_image_tab(entry, true, ctx),
    }
}

/// The viewer's keys and mouse buttons, applied to the Map tab.
/// Returns true for commands the map handles or that do not apply to it.
pub(crate) fn map_command(app: &mut ViewerApp, ctx: &egui::Context, command: &ViewerCommand) -> bool {
    use ViewerCommand as C;
    let step = match command {
        C::NextImage => 1,
        C::PreviousImage => -1,
        C::JumpToFirst => isize::MIN,
        C::JumpToLast => isize::MAX,
        C::ZoomIn | C::ZoomOut | C::ResetZoom | C::MakeFit => 0,
        C::ToggleFullscreen | C::ShowFileSidebar | C::Settings | C::HelpWindow
        | C::OpenFile | C::OpenFolder | C::OpenFolderTree | C::ToggleCompact => return false,
        _ => return true,
    };
    let Some(entries) = app.workspace.active_tab().map(|tab| tab.entries.clone()) else {
        return true;
    };
    let Some(mut view) = ctx.data_mut(|d| d.get_temp::<View>(map_view_id())) else {
        return true;
    };
    let located: Vec<(usize, Coords)> = entries
        .iter()
        .enumerate()
        .filter_map(|(i, entry)| Some((i, coordinates(entry, ctx)??)))
        .collect();
    match command {
        C::ZoomIn => zoom_by(&mut view, 1),
        C::ZoomOut => zoom_by(&mut view, -1),
        C::ResetZoom | C::MakeFit => fit(&mut view, &located, ctx),
        _ if !located.is_empty() => {
            let chosen = ctx
                .data(|d| d.get_temp::<usize>(selected_id()))
                .or_else(|| current_in(app, &entries));
            let at = located.iter().position(|p| Some(p.0) == chosen).unwrap_or(0);
            let next = (at as isize).saturating_add(step).clamp(0, located.len() as isize - 1);
            let (index, coords) = located[next as usize];
            view.goal = Some(project(coords));
            ctx.data_mut(|d| d.insert_temp(selected_id(), index));
        }
        _ => {}
    }
    ctx.data_mut(|d| d.insert_temp(map_view_id(), view));
    ctx.request_repaint();
    true
}

/// Centres all photos and zooms out until they fit.
fn fit(view: &mut View, located: &[(usize, Coords)], ctx: &egui::Context) {
    let points: Vec<(f64, f64)> = located.iter().map(|p| project(p.1)).collect();
    let Some(&first) = points.first() else { return };
    let (min, max) = points.iter().fold((first, first), |(a, b), p| {
        ((a.0.min(p.0), a.1.min(p.1)), (b.0.max(p.0), b.1.max(p.1)))
    });
    let span = (max.0 - min.0).max(max.1 - min.1).max(1e-6);
    let side = f64::from(ctx.content_rect().size().min_elem()) * 0.6;
    view.zoom = (side / (256.0 * span)).log2().floor().clamp(1.0, 16.0) as u8;
    view.goal = Some(((min.0 + max.0) / 2.0, (min.1 + max.1) / 2.0));
}

/// Map-only keys, plus the mouse side and middle buttons.
pub(crate) fn map_input(app: &mut ViewerApp, ctx: &egui::Context) {
    use egui::{Key, Modifiers, PointerButton};
    let (back, forward, middle, enter, left, right, north) = ctx.input_mut(|i| {
        (
            i.pointer.button_pressed(PointerButton::Extra1),
            i.pointer.button_pressed(PointerButton::Extra2),
            i.pointer.button_pressed(PointerButton::Middle),
            i.consume_key(Modifiers::NONE, Key::Enter),
            i.consume_key(Modifiers::NONE, Key::OpenBracket),
            i.consume_key(Modifiers::NONE, Key::CloseBracket),
            i.consume_key(Modifiers::NONE, Key::N),
        )
    });
    for (pressed, command) in [
        (back, ViewerCommand::PreviousImage),
        (forward, ViewerCommand::NextImage),
        (middle, ViewerCommand::MakeFit),
    ] {
        if pressed {
            map_command(app, ctx, &command);
        }
    }
    if let Some(mut view) = ctx.data_mut(|d| d.get_temp::<View>(map_view_id())) {
        if north {
            view.angle = 0.0;
        }
        view.angle += (f32::from(u8::from(right)) - f32::from(u8::from(left)))
            * std::f32::consts::FRAC_PI_8;
        ctx.data_mut(|d| d.insert_temp(map_view_id(), view));
    }
    if enter
        && let Some(index) = ctx.data(|d| d.get_temp::<usize>(selected_id()))
        && let Some(entry) = app.workspace.active_tab().and_then(|tab| tab.entries.get(index))
    {
        show_in_viewer(app, entry.clone(), ctx);
    }
}

pub(crate) fn render_map_tab(app: &mut ViewerApp, ui: &mut egui::Ui, ctx: &egui::Context) {
    sync_theme(app, ctx);
    let Some(dir) = app.settings_manager.path().parent().map(|p| p.join("cache")) else {
        return;
    };
    let Some(entries) = app.workspace.active_tab().map(|tab| tab.entries.clone()) else {
        return;
    };
    let id = map_view_id();
    // A restored session has no view yet: start at the first located photo.
    let stored = ctx.data_mut(|d| d.get_temp::<View>(id));
    let start = || {
        let here = entries.iter().find_map(|entry| coordinates(entry, ctx).flatten())?;
        Some(new_view(Mode::Full, 12, here))
    };
    let Some(mut view) = stored.or_else(start) else {
        ui.centered_and_justified(|ui| ui.label("Looking for photo locations…"));
        return;
    };
    view.mode = Mode::Full;
    let frame = ctx.cumulative_frame_nr();
    ctx.data_mut(|d| d.insert_temp(egui::Id::unique("map_tab_seen"), frame));
    let current = ctx
        .data(|d| d.get_temp::<usize>(selected_id()))
        .or_else(|| current_in(app, &entries));
    let (here, size) = (view.at, ui.available_size());
    let picked = full_map(&entries, current, ui, size, &mut view, here, &dir, 1.0);
    let closed = view.mode != Mode::Full;
    ctx.data_mut(|d| d.insert_temp(id, view));
    if let Some(entry) = picked.and_then(|index| entries.get(index)) {
        show_in_viewer(app, entry.clone(), ctx);
    } else if closed {
        close_map_tab(app, ctx);
    }
}

/// Great-circle distance in metres.
fn distance(a: Coords, b: Coords) -> f64 {
    let (lat_a, lat_b) = (a.0.to_radians(), b.0.to_radians());
    let half = |x: f64| (x / 2.0).sin().powi(2);
    let h = half(lat_b - lat_a) + lat_a.cos() * lat_b.cos() * half((b.1 - a.1).to_radians());
    12_742_000.0 * h.sqrt().min(1.0).asin()
}

fn length(metres: f64) -> String {
    if metres < 1000.0 {
        format!("{metres:.0} m")
    } else if metres < 10_000.0 {
        format!("{:.1} km", metres / 1000.0)
    } else {
        format!("{:.0} km", metres / 1000.0)
    }
}

/// A round distance and its on-screen length, bottom left.
fn scale_bar(ui: &egui::Ui, rect: Rect, view: &View) {
    let lat = (std::f64::consts::PI * (1.0 - 2.0 * view.center.1)).sinh().atan();
    let per_point = 40_075_016.7 * lat.cos() / (256.0 * f64::from(view.shown).exp2());
    let most = per_point * 140.0;
    let base = 10f64.powf(most.log10().floor());
    let nice = [5.0, 2.0, 1.0].into_iter().map(|n| n * base).find(|&n| n <= most).unwrap_or(base);
    let width = (nice / per_point) as f32;
    let back = Rect::from_min_size(
        rect.left_bottom() + vec2(8.0, -40.0),
        vec2(width + 20.0, 32.0),
    );
    let painter = ui.painter();
    let radius = crate::ui_theme::widget_corner_radius(ui.ctx());
    painter.rect_filled(back, radius, ui.visuals().panel_fill.to_opaque());
    let ink = ui.visuals().strong_text_color();
    let stroke = egui::Stroke::new(2.0, ink);
    let (left, right, y) = (back.left() + 10.0, back.left() + 10.0 + width, back.bottom() - 8.0);
    painter.hline(left..=right, y, stroke);
    painter.vline(left, y - 5.0..=y, stroke);
    painter.vline(right, y - 5.0..=y, stroke);
    painter.text(
        egui::pos2(back.center().x, back.top() + 10.0),
        egui::Align2::CENTER_CENTER,
        length(nice),
        egui::FontId::proportional(12.0),
        ink,
    );
}

pub fn render_map_overlay(app: &mut ViewerApp, ctx: &egui::Context, canvas: Rect) {
    sync_theme(app, ctx);
    use crate::app::workspace::WorkspaceTabKind as Kind;
    if !matches!(app.workspace.active_kind(), Kind::Viewer | Kind::Image)
        || app.is_home_surface_active()
    {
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
    let start = || new_view(Mode::Closed, 14, here);
    let mut view = ctx.data_mut(|d| d.get_temp::<View>(id)).unwrap_or_else(start);
    if view.at != here {
        // Another photo: follow it.
        (view.at, view.center) = (here, project(here));
    }
    let grow = id.with("grow");
    let frame = ctx.cumulative_frame_nr();
    let seen = ctx.data_mut(|d| d.remove_temp::<u64>(egui::Id::unique("map_tab_seen")));
    if seen.is_some_and(|seen| frame.saturating_sub(seen) <= 1) {
        // The Map tab was just left: shrink it back into the mini map.
        if let Some(tab) = ctx.data_mut(|d| d.get_temp::<View>(map_view_id())) {
            (view.center, view.shown, view.angle) = (tab.center, tab.shown, 0.0);
        }
        (view.mode, view.goal) = (Mode::Mini, Some(project(here)));
        ctx.animate_bool_with_time(grow, true, 0.0);
    }
    let open = ctx.animate_bool_with_time(grow, view.mode == Mode::Full, 0.34);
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
    if open > 0.0 {
        let small = ctx
            .data(|d| d.get_temp::<Rect>(egui::Id::unique("mini_rect")))
            .unwrap_or_else(|| Rect::from_min_size(canvas.max - vec2(268.0, 228.0), vec2(260.0, 180.0)));
        let surface = map_surface(small, canvas, open, view.mode == Mode::Full);
        let entries = app.image_entries.clone();
        let current = Some(app.current_index);
        area(id.with("grow_area")).fixed_pos(surface.min).show(ctx, |ui| {
            ui.spacing_mut().item_spacing = egui::Vec2::ZERO;
            full_map(&entries, current, ui, surface.size(), &mut view, here, &dir, open.min(0.89));
        });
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
                    let rect = ui.min_rect();
                    ui.data_mut(|d| d.insert_temp(egui::Id::unique("mini_rect"), rect));
                });
        }
    }
    // "Open in Full Map" asks for the Map tab; the mini map stays as it was.
    if view.mode == Mode::Full && open >= 1.0 {
        ctx.data_mut(|d| d.insert_temp(id, view.clone()));
        view.mode = Mode::Mini;
        ctx.animate_bool_with_time(grow, false, 0.0);
        let entries = app.image_entries.clone();
        app.open_map_tab(ctx, entries, here);
    }
    ctx.data_mut(|d| d.insert_temp(id, view));
}

/// The red location pin, centred slightly above `tip`.
/// The growing map's rectangle at linear animation time `t`. Opening sweeps
/// out sideways first and then unfolds vertically; closing dips slightly below
/// the mini map's size and springs back into it.
fn map_surface(small: Rect, full: Rect, t: f32, opening: bool) -> Rect {
    let (x, y) = if opening {
        (1.0 - (1.0 - t).powi(5), t * t * (3.0 - 2.0 * t))
    } else {
        const SPRING: f32 = 0.7;
        // Dips below zero just before settling.
        let shape = t * t * ((SPRING + 1.0) * t - SPRING);
        (shape, shape)
    };
    let edge = |from: f32, to: f32, amount: f32| from + (to - from) * amount;
    Rect::from_min_max(
        Pos2::new(edge(small.left(), full.left(), x), edge(small.top(), full.top(), y)),
        Pos2::new(edge(small.right(), full.right(), x), edge(small.bottom(), full.bottom(), y)),
    )
}

pub(crate) fn paint_location_pin(painter: &egui::Painter, center: Pos2) {
    paint_icon(painter, center, Icon::Pin, PIN_RED);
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
        let red = PIN_RED;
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
        let dark = dark_map(theme(ui.ctx()), ui.visuals().dark_mode);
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
    let chosen = theme(ui.ctx());
    let dark = dark_map(chosen, ui.visuals().dark_mode);
    let positions = draw_map(ui, rect, view, &pins, dir, dark, true);
    let painter = ui.painter().with_clip_rect(rect);
    let accent = crate::ui_theme::main_accent_color(ui.ctx());
    let on_accent = crate::ui_theme::contrast_foreground(accent);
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
        let border = if current { accent } else { Color32::WHITE };
        let radius: u8 = if current { 30 } else { 9 };
        let base = Pos2::new(center.x, card.bottom());
        painter.line_segment([pin, base], egui::Stroke::new(2.0, border));
        painter.circle_filled(pin, 4.0, border);
        if current {
            painter.circle_filled(center, card.width() / 2.0 + 6.0, accent.gamma_multiply(0.45));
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
            if at.x > rect.right() - 340.0 && at.y < rect.top() + 220.0 {
                at.y = rect.top() + 220.0;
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
            painter.add(egui::Shape::convex_polygon(tail, accent, egui::Stroke::NONE));
            painter.circle_filled(at, if response.hovered() { 18.0 } else { 16.0 }, accent);
            let label = if members.len() == 1 {
                (members[0] + 1).to_string()
            } else {
                format!("+{}", members.len())
            };
            let font = egui::FontId::proportional(13.0);
            painter.text(at, egui::Align2::CENTER_CENTER, label, font, on_accent);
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
        let from = photos.iter().find(|p| Some(p.0) == current_index);
        if let Some(from) = from.filter(|p| p.1.get_id() != photo.get_id()) {
            let away = format!("{} from current photo", length(distance(from.2, at)));
            rows.push((SvgIcon::ContextLocate, away));
        }
        let ink = ui.visuals().strong_text_color().gamma_multiply(fade);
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
        let fill = ui.visuals().panel_fill.to_opaque().gamma_multiply(fade);
        let edge = ui.visuals().widgets.noninteractive.bg_stroke;
        let radius = crate::ui_theme::widget_corner_radius(ui.ctx());
        painter.rect(Rect::from_min_size(min, size), radius, fill, edge, egui::StrokeKind::Outside);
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
    if ui.put(corner(-42.0, 96.0), egui::Button::new("⟲")).on_hover_text("Rotate left ([)").clicked() {
        view.angle -= std::f32::consts::FRAC_PI_8;
    }
    let north = corner(-42.0, 134.0);
    if ui.put(north, egui::Button::new("")).on_hover_text("Reset north (N)").clicked() {
        view.angle = 0.0;
    }
    let turn = egui::emath::Rot2::from_angle(view.angle);
    let (up, side) = (turn * vec2(0.0, -12.0), turn * vec2(5.0, 0.0));
    let c = north.center();
    for (tip, color) in [(up, PIN_RED), (-up, ui.visuals().weak_text_color())] {
        let needle = vec![c + side, c + tip, c - side];
        ui.painter().add(egui::Shape::convex_polygon(needle, color, egui::Stroke::NONE));
    }
    if ui.put(corner(-42.0, 172.0), egui::Button::new("⟳")).on_hover_text("Rotate right (])").clicked() {
        view.angle += std::f32::consts::FRAC_PI_8;
    }
    scale_bar(ui, rect, view);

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
                set_theme(ui.ctx(), choice);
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
