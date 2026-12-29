//! Platform-specific desktop detection, accent settings, and font loading.

use crate::ui_theme::external::ResolvedThemeVariant;
use eframe::egui;

/// Returns the desktop profile reported by the current Linux desktop session.
/// COSMIC is checked first because sessions may expose more than one desktop name.
pub(super) fn detect_desktop_look() -> &'static str {
    #[cfg(target_os = "linux")]
    {
        let current = std::env::var("XDG_CURRENT_DESKTOP").unwrap_or_default();
        let session = std::env::var("DESKTOP_SESSION").unwrap_or_default();
        let session_desktop = std::env::var("XDG_SESSION_DESKTOP").unwrap_or_default();
        let cosmic_session = std::env::var_os("COSMIC_SESSION").is_some()
            || std::env::var_os("COSMIC_DATA_DIR").is_some();

        let combined = format!("{current}:{session}:{session_desktop}").to_ascii_lowercase();
        let tokens: Vec<&str> = combined
            .split(|c: char| !c.is_ascii_alphanumeric())
            .filter(|part| !part.is_empty())
            .collect();

        if cosmic_session || tokens.iter().any(|part| *part == "cosmic") {
            return "cosmic";
        }
        if tokens.iter().any(|part| *part == "gnome") {
            return "gnome";
        }
    }

    "native"
}

/// Build the platform's neutral font fallback set.
///
/// Theme identity is deliberately not consulted here. The active theme's declared
/// family preferences are added separately by `font_definitions_for_theme`.
pub fn font_definitions_for_platform() -> egui::FontDefinitions {
    #[cfg(debug_assertions)]
    let font_fallback_timer =
        crate::app::ui::debug_window::startup_timer("Build platform font fallback definitions");
    let mut fonts = egui::FontDefinitions::default();

    #[cfg(target_os = "linux")]
    {
        // Prefer the host's generic UI families. Theme-declared family names are
        // inserted after these defaults, as fallback candidates, below.
        add_fontconfig_font(
            &mut fonts,
            "sans-serif",
            "desktop_proportional",
            egui::FontFamily::Proportional,
        );
        add_fontconfig_font(
            &mut fonts,
            "monospace",
            "desktop_monospace",
            egui::FontFamily::Monospace,
        );
    }

    #[cfg(target_os = "windows")]
    {
        let windows = std::env::var_os("WINDIR")
            .map(std::path::PathBuf::from)
            .unwrap_or_else(|| std::path::PathBuf::from(r"C:\Windows"));
        let candidates = [
            (
                "desktop_proportional",
                windows.join("Fonts/segoeui.ttf"),
                egui::FontFamily::Proportional,
            ),
            (
                "desktop_monospace",
                windows.join("Fonts/consola.ttf"),
                egui::FontFamily::Monospace,
            ),
        ];
        for (name, path, family) in candidates {
            if let Ok(data) = std::fs::read(path) {
                fonts
                    .font_data
                    .insert(name.to_owned(), egui::FontData::from_owned(data).into());
                let entries = fonts.families.entry(family).or_default();
                entries.retain(|entry| entry != name);
                entries.insert(0, name.to_owned());
            }
        }
    }

    #[cfg(target_os = "macos")]
    {
        let candidates = [
            (
                "desktop_proportional",
                "/System/Library/Fonts/SFNS.ttf",
                egui::FontFamily::Proportional,
            ),
            (
                "desktop_monospace",
                "/System/Library/Fonts/SFNSMono.ttf",
                egui::FontFamily::Monospace,
            ),
            (
                "desktop_proportional_fallback",
                "/Library/Fonts/Arial.ttf",
                egui::FontFamily::Proportional,
            ),
        ];
        for (name, path, family) in candidates {
            if let Ok(data) = std::fs::read(path) {
                fonts
                    .font_data
                    .insert(name.to_owned(), egui::FontData::from_owned(data).into());
                let entries = fonts.families.entry(family).or_default();
                entries.retain(|entry| entry != name);
                entries.insert(0, name.to_owned());
            }
        }
    }

    add_emoji_fallback(&mut fonts);
    #[cfg(debug_assertions)]
    font_fallback_timer
        .finish("Platform font fallback candidates and bundled emoji fallback prepared");
    fonts
}

/// Add the active theme's declared system-font family preferences.
///
/// Family names come from the resolved theme variant, not its ID. On Linux they
/// are resolved through fontconfig and appended after the host's generic family
/// so they act as fallback choices. Explicit theme font assets are merged after
/// this function and take precedence. Other platforms retain their native system
/// font fallback and can still use explicit theme font assets.
pub fn font_definitions_for_theme(theme: &ResolvedThemeVariant) -> egui::FontDefinitions {
    // Build the platform fallback exactly once, then add the selected theme's
    // declared system-family preferences to that same definition set.
    #[cfg(target_os = "linux")]
    let mut fonts = font_definitions_for_platform();
    #[cfg(not(target_os = "linux"))]
    let fonts = font_definitions_for_platform();

    #[cfg(not(target_os = "linux"))]
    let _ = theme;

    #[cfg(all(debug_assertions, target_os = "linux"))]
    let theme_system_font_timer =
        crate::app::ui::debug_window::startup_timer("Resolve theme-specific Linux system fonts");

    #[cfg(target_os = "linux")]
    {
        let ui_family = theme.string("fonts", "ui_family");
        let monospace_family = theme.string("fonts", "monospace_family");
        let fallback_families = theme
            .table("fonts")
            .and_then(|table| table.get("fallback_families"))
            .and_then(toml::Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(toml::Value::as_str)
            .collect::<Vec<_>>();

        let mut ui_candidates = Vec::new();
        if let Some(family) = ui_family {
            ui_candidates.push(family);
        }
        ui_candidates.extend(fallback_families);
        add_fontconfig_fallbacks(
            &mut fonts,
            &ui_candidates,
            "theme_proportional",
            egui::FontFamily::Proportional,
            "desktop_proportional",
        );
        if let Some(family) = monospace_family {
            add_fontconfig_fallbacks(
                &mut fonts,
                &[family],
                "theme_monospace",
                egui::FontFamily::Monospace,
                "desktop_monospace",
            );
        }
    }

    #[cfg(all(debug_assertions, target_os = "linux"))]
    theme_system_font_timer
        .finish("Theme UI, monospace, and fallback family lookups through fontconfig completed");

    fonts
}

fn add_emoji_fallback(fonts: &mut egui::FontDefinitions) {
    // Keep emoji separate from normal text; it remains the last font fallback.
    fonts.font_data.insert(
        "noto_emoji".to_owned(),
        egui::FontData::from_static(include_bytes!("../../assets/fonts/NotoEmoji-Regular.ttf"))
            .into(),
    );
    for family in [egui::FontFamily::Proportional, egui::FontFamily::Monospace] {
        let entries = fonts.families.entry(family).or_default();
        if !entries.iter().any(|name| name == "noto_emoji") {
            entries.push("noto_emoji".to_owned());
        }
    }
}

#[cfg(target_os = "linux")]
fn add_fontconfig_font(
    fonts: &mut egui::FontDefinitions,
    family_name: &str,
    font_data_name: &str,
    family: egui::FontFamily,
) {
    let Some(data) = load_font_from_fontconfig(family_name) else {
        return;
    };
    fonts.font_data.insert(
        font_data_name.to_owned(),
        egui::FontData::from_owned(data).into(),
    );
    let entries = fonts.families.entry(family).or_default();
    entries.retain(|entry| entry != font_data_name);
    entries.insert(0, font_data_name.to_owned());
}

#[cfg(target_os = "linux")]
fn add_fontconfig_fallbacks(
    fonts: &mut egui::FontDefinitions,
    candidates: &[&str],
    name_prefix: &str,
    family: egui::FontFamily,
    preferred_anchor: &str,
) {
    let entries = fonts.families.entry(family).or_default();
    let insert_at = entries
        .iter()
        .position(|name| name == preferred_anchor)
        .map(|index| index + 1)
        .unwrap_or(0);
    let mut inserted = 0;
    let mut seen = std::collections::BTreeSet::new();

    for candidate in candidates.iter().map(|value| value.trim()) {
        if candidate.is_empty() || !seen.insert(candidate.to_ascii_lowercase()) {
            continue;
        }
        let Some(data) = load_font_from_fontconfig(candidate) else {
            continue;
        };
        let font_name = format!("{name_prefix}_{inserted}");
        fonts
            .font_data
            .insert(font_name.clone(), egui::FontData::from_owned(data).into());
        entries.insert(insert_at + inserted, font_name);
        inserted += 1;
    }
}

#[cfg(target_os = "linux")]
fn load_font_from_fontconfig(family: &str) -> Option<Vec<u8>> {
    use std::process::Command;

    let output = Command::new("fc-match")
        .args(["-f", "%{file}", family])
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }

    let path = String::from_utf8(output.stdout).ok()?;
    let path = path.trim();
    if path.is_empty() {
        return None;
    }

    std::fs::read(path).ok()
}

#[cfg(target_os = "linux")]
pub(super) fn detect_gnome_accent() -> Option<&'static str> {
    // Read only the existing desktop preference. Missing schemas, commands, or
    // unsupported GNOME versions simply fall back to GNOME's standard blue.
    if detect_desktop_look() != "gnome" {
        return None;
    }

    let output = std::process::Command::new("gsettings")
        .args(["get", "org.gnome.desktop.interface", "accent-color"])
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    let value = String::from_utf8(output.stdout).ok()?;
    let value = value
        .trim()
        .trim_matches(|ch| ch == '\'' || ch == '"')
        .to_ascii_lowercase();
    match value.as_str() {
        "blue" => Some("blue"),
        "teal" => Some("teal"),
        "green" => Some("green"),
        "yellow" => Some("yellow"),
        "orange" => Some("orange"),
        "red" => Some("red"),
        "pink" | "rose" => Some("rose"),
        "purple" => Some("purple"),
        _ => None,
    }
}

#[cfg(not(target_os = "linux"))]
pub(super) fn detect_gnome_accent() -> Option<&'static str> {
    None
}

#[cfg(target_os = "linux")]
pub(super) fn detect_cosmic_accent(dark: bool) -> Option<egui::Color32> {
    if detect_desktop_look() != "cosmic" {
        return None;
    }

    let value = cosmic_theme_config_value_for_mode(dark, "accent", &["v2", "v1"])?;
    parse_cosmic_color(&value)
}

#[cfg(not(target_os = "linux"))]
pub(super) fn detect_cosmic_accent(_dark: bool) -> Option<egui::Color32> {
    None
}

#[cfg(target_os = "linux")]
fn cosmic_theme_config_value_for_mode(dark: bool, key: &str, versions: &[&str]) -> Option<String> {
    let mode = if dark { "Dark" } else { "Light" };
    let mut roots = Vec::new();
    if let Some(home) = dirs::home_dir() {
        roots.push(home.join(".config/cosmic"));
    }
    roots.push(std::path::PathBuf::from("/usr/share/cosmic"));

    // Prefer user customizations, and within each location prefer the newest config
    // schema. COSMIC has both ordinary theme files and Builder variants on some
    // installations, with v1/v2 schemas coexisting during upgrades.
    for root in roots {
        for theme_name in [
            format!("com.system76.CosmicTheme.{mode}"),
            format!("com.system76.CosmicTheme.{mode}.Builder"),
        ] {
            for version in versions {
                let path = root.join(&theme_name).join(version).join(key);
                if let Ok(value) = std::fs::read_to_string(path) {
                    return Some(value);
                }
            }
        }
    }
    None
}

#[cfg(target_os = "linux")]
pub(super) fn detect_platform_frosted_windows(dark: bool) -> Option<bool> {
    if detect_desktop_look() != "cosmic" {
        return None;
    }

    // Current COSMIC themes expose the application-window toggle as
    // `frosted_windows`; older theme schemas used a generic `frosted` flag.
    let value = cosmic_theme_config_value_for_mode(dark, "frosted_windows", &["v2", "v1"])
        .or_else(|| cosmic_theme_config_value_for_mode(dark, "frosted", &["v2"]))
        .or_else(|| cosmic_theme_config_value_for_mode(dark, "is_frosted", &["v1"]))?;
    parse_cosmic_bool(&value)
}

#[cfg(not(target_os = "linux"))]
pub(super) fn detect_platform_frosted_windows(_dark: bool) -> Option<bool> {
    None
}

/// Whether COSMIC also frosts maximized and fullscreen windows.
#[cfg(target_os = "linux")]
pub(super) fn detect_platform_frosted_maximized(dark: bool) -> Option<bool> {
    if detect_desktop_look() != "cosmic" {
        return None;
    }
    let value = cosmic_theme_config_value_for_mode(dark, "frosted_maximized_apps", &["v2"])?;
    parse_cosmic_bool(&value)
}

#[cfg(not(target_os = "linux"))]
pub(super) fn detect_platform_frosted_maximized(_dark: bool) -> Option<bool> {
    None
}

#[cfg(target_os = "linux")]
fn parse_cosmic_bool(value: &str) -> Option<bool> {
    match value
        .trim()
        .trim_matches(|ch| ch == '"' || ch == '\'')
        .to_ascii_lowercase()
        .as_str()
    {
        "true" | "some(true)" => Some(true),
        "false" | "some(false)" => Some(false),
        _ => None,
    }
}

/// COSMIC's theme values are serialized configuration files, not an ABI. Parse the
/// common RON/numeric color representation conservatively; unknown formats fall back
/// to the standard blue accent rather than affecting startup.
#[cfg(target_os = "linux")]
fn parse_cosmic_color(value: &str) -> Option<egui::Color32> {
    let value = value.trim();
    if let Some(hex_start) = value.find('#') {
        let hex = value[hex_start + 1..]
            .chars()
            .take_while(|c| c.is_ascii_hexdigit())
            .collect::<String>();
        if hex.len() == 6 {
            let r = u8::from_str_radix(&hex[0..2], 16).ok()?;
            let g = u8::from_str_radix(&hex[2..4], 16).ok()?;
            let b = u8::from_str_radix(&hex[4..6], 16).ok()?;
            return Some(egui::Color32::from_rgb(r, g, b));
        }
    }

    let mut numbers = Vec::new();
    let mut token = String::new();
    for ch in value.chars().chain(std::iter::once(' ')) {
        if ch.is_ascii_digit() || ch == '.' || ch == '-' || ch == '+' || ch == 'e' || ch == 'E' {
            token.push(ch);
        } else if !token.is_empty() {
            if let Ok(number) = token.parse::<f32>() {
                if number.is_finite() {
                    numbers.push(number);
                }
            }
            token.clear();
        }
    }

    if numbers.len() < 3 {
        return None;
    }
    let components = &numbers[..3];
    let scale = if components.iter().all(|v| (0.0..=1.0).contains(v)) {
        255.0
    } else {
        1.0
    };
    let to_u8 = |v: f32| (v * scale).round().clamp(0.0, 255.0) as u8;
    Some(egui::Color32::from_rgb(
        to_u8(components[0]),
        to_u8(components[1]),
        to_u8(components[2]),
    ))
}

/// The appearance to use for "system" when the windowing system reports none,
/// as is usual on Linux: dark only if the desktop actually asks for it.
pub fn fallback_appearance() -> egui::Theme {
    #[cfg(target_os = "linux")]
    {
        let gsetting = |key: &str| {
            std::process::Command::new("gsettings")
                .args(["get", "org.gnome.desktop.interface", key])
                .output()
                .ok()
                .filter(|output| output.status.success())
                .map(|output| String::from_utf8_lossy(&output.stdout).into_owned())
        };
        let kde_scheme = dirs::config_dir()
            .and_then(|config| std::fs::read_to_string(config.join("kdeglobals")).ok())
            .and_then(|text| {
                text.lines()
                    .find_map(|line| line.strip_prefix("ColorScheme=").map(str::to_owned))
            });
        if asks_for_dark(&[
            std::env::var("GTK_THEME").ok(),
            gsetting("color-scheme"),
            gsetting("gtk-theme"),
            kde_scheme,
        ]) {
            return egui::Theme::Dark;
        }
        egui::Theme::Light
    }
    #[cfg(not(target_os = "linux"))]
    {
        // Windows and macOS report their appearance to the window directly.
        egui::Theme::Dark
    }
}

/// Theme and color-scheme names mark their dark variants with the word "dark".
#[cfg(any(target_os = "linux", test))]
fn asks_for_dark(values: &[Option<String>]) -> bool {
    values
        .iter()
        .flatten()
        .any(|value| value.to_ascii_lowercase().contains("dark"))
}

#[cfg(test)]
mod appearance_tests {
    use super::asks_for_dark;

    #[test]
    fn dark_is_only_chosen_when_something_asks_for_it() {
        let some = |value: &str| Some(value.to_owned());
        assert!(!asks_for_dark(&[None, None]));
        assert!(!asks_for_dark(&[some("'default'"), some("'Adwaita'")]));
        assert!(asks_for_dark(&[None, some("'prefer-dark'")]));
        assert!(asks_for_dark(&[some("Adwaita:dark")]));
        assert!(asks_for_dark(&[some("BreezeDark")]));
    }
}
