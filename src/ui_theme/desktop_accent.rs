//! The accent colour chosen in the OS or desktop environment.
//!
//! Asking the desktop can start a helper process, so the value is cached and
//! refreshed on a background thread.

use eframe::egui::{self, Color32};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

const REFRESH: Duration = Duration::from_secs(3);

#[derive(Clone, Copy)]
struct Cache {
    light: Option<Color32>,
    dark: Option<Color32>,
    read_at: Instant,
}

static CACHE: Mutex<Option<Cache>> = Mutex::new(None);
static READING: AtomicBool = AtomicBool::new(false);

fn read() -> Cache {
    let shared = system_accent();
    Cache {
        light: super::platform::detect_cosmic_accent(false).or(shared),
        dark: super::platform::detect_cosmic_accent(true).or(shared),
        read_at: Instant::now(),
    }
}

/// The desktop accent, or `None` when the desktop does not report one.
pub(crate) fn desktop_accent(dark: bool) -> Option<Color32> {
    let cache = *CACHE.lock().ok()?.get_or_insert_with(read);
    if dark { cache.dark } else { cache.light }
}

/// Re-reads in the background and returns true once after the colour changed.
pub(crate) fn poll_desktop_accent(ctx: &egui::Context) -> bool {
    static CHANGED: AtomicBool = AtomicBool::new(false);
    ctx.request_repaint_after(REFRESH);
    let stale = CACHE
        .lock()
        .ok()
        .and_then(|cache| *cache)
        .is_some_and(|cache| cache.read_at.elapsed() >= REFRESH);
    if stale && !READING.swap(true, Ordering::AcqRel) {
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let next = read();
            if let Ok(mut cache) = CACHE.lock() {
                if cache.is_some_and(|old| (old.light, old.dark) != (next.light, next.dark)) {
                    CHANGED.store(true, Ordering::Release);
                    ctx.request_repaint();
                }
                *cache = Some(next);
            }
            READING.store(false, Ordering::Release);
        });
    }
    CHANGED.swap(false, Ordering::AcqRel)
}

fn output(program: &str, args: &[&str]) -> Option<String> {
    let mut command = std::process::Command::new(program);
    command.args(args);
    #[cfg(windows)]
    std::os::windows::process::CommandExt::creation_flags(&mut command, 0x0800_0000); // no console
    let result = command.output().ok().filter(|out| out.status.success())?;
    String::from_utf8(result.stdout).ok()
}

#[cfg(target_os = "linux")]
fn system_accent() -> Option<Color32> {
    portal_accent().or_else(kde_accent).or_else(gnome_accent)
}

/// The freedesktop portal setting: GNOME, KDE and others, also inside Flatpak.
#[cfg(target_os = "linux")]
fn portal_accent() -> Option<Color32> {
    let args = [
        "call",
        "--session",
        "--timeout",
        "2",
        "--dest",
        "org.freedesktop.portal.Desktop",
        "--object-path",
        "/org/freedesktop/portal/desktop",
        "--method",
        "org.freedesktop.portal.Settings.Read",
        "org.freedesktop.appearance",
        "accent-color",
    ];
    parse_portal(&output("gdbus", &args)?)
}

/// Reads `(<<(r, g, b)>>,)`; values outside 0..=1 mean "no preference".
#[cfg(any(target_os = "linux", test))]
fn parse_portal(reply: &str) -> Option<Color32> {
    let inner = reply.rsplit_once('(')?.1.split_once(')')?.0;
    let mut parts = inner.split(',').map(|part| part.trim().parse::<f32>().ok());
    let mut channel = || {
        let value = parts.next()??;
        (0.0..=1.0).contains(&value).then(|| (value * 255.0).round() as u8)
    };
    Some(Color32::from_rgb(channel()?, channel()?, channel()?))
}

#[cfg(target_os = "linux")]
fn kde_accent() -> Option<Color32> {
    let file = std::fs::read_to_string(dirs::config_dir()?.join("kdeglobals")).ok()?;
    let value = file.lines().find_map(|line| line.strip_prefix("AccentColor="))?;
    let mut parts = value.split(',').map(|part| part.trim().parse::<u8>().ok());
    Some(Color32::from_rgb(parts.next()??, parts.next()??, parts.next()??))
}

#[cfg(target_os = "linux")]
fn gnome_accent() -> Option<Color32> {
    let name = super::platform::detect_gnome_accent()?;
    let [r, g, b] = match name {
        "blue" => [53, 132, 228],
        "teal" => [33, 144, 164],
        "green" => [58, 148, 74],
        "yellow" => [200, 136, 0],
        "orange" => [237, 91, 0],
        "red" => [230, 45, 66],
        "rose" => [213, 97, 153],
        "purple" => [145, 65, 172],
        _ => return None,
    };
    Some(Color32::from_rgb(r, g, b))
}

#[cfg(windows)]
fn system_accent() -> Option<Color32> {
    let reply = output(
        "reg",
        &["query", r"HKCU\Software\Microsoft\Windows\DWM", "/v", "AccentColor"],
    )?;
    let hex = reply.split_whitespace().last()?.strip_prefix("0x")?;
    // Stored as AABBGGRR.
    let value = u32::from_str_radix(hex, 16).ok()?;
    let [r, g, b, _] = value.to_le_bytes();
    Some(Color32::from_rgb(r, g, b))
}

#[cfg(target_os = "macos")]
fn system_accent() -> Option<Color32> {
    // The key is absent for the default "multicolour" setting, which is blue.
    let value = output("defaults", &["read", "-g", "AppleAccentColor"]);
    let [r, g, b] = match value.as_deref().map(str::trim) {
        Some("-1") => [140, 140, 140],
        Some("0") => [255, 82, 87],
        Some("1") => [247, 130, 27],
        Some("2") => [255, 198, 0],
        Some("3") => [98, 186, 70],
        Some("5") => [165, 80, 167],
        Some("6") => [247, 79, 158],
        _ => [0, 122, 255],
    };
    Some(Color32::from_rgb(r, g, b))
}

#[cfg(not(any(target_os = "linux", windows, target_os = "macos")))]
fn system_accent() -> Option<Color32> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn portal_replies_are_parsed() {
        let blue = parse_portal("(<<(0.0, 0.5, 1.0)>>,)");
        assert_eq!(blue, Some(Color32::from_rgb(0, 128, 255)));
        assert_eq!(parse_portal("(<<(-1.0, -1.0, -1.0)>>,)"), None);
    }
}
