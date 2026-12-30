//! Settings search: the searchable index, fuzzy ranking, and the results list.
//!
//! Matching is direct (whole word, prefix, substring) first. Typo and
//! abbreviation matching applies only to a query word that nothing matches
//! directly, so "snow" never drags in every "show" setting.

use super::SettingsPage;
use eframe::egui;

#[derive(Clone, Copy)]
pub(super) struct SettingsSearchEntry {
    pub(super) label: &'static str,
    pub(super) page: SettingsPage,
    keywords: &'static str,
}

/// Human-readable search aliases for settings. Clicking a result opens the
/// relevant page, scrolls the matching settings group into view, and briefly
/// highlights it. This index stays separate from the INI storage schema.
const SETTINGS_SEARCH_ENTRIES: &[SettingsSearchEntry] = &[
    SettingsSearchEntry {
        label: "Keep intended JPEG Viewer look",
        page: SettingsPage::Look,
        keywords: "theme layout placement original positions style only",
    },
    SettingsSearchEntry {
        label: "Theme",
        page: SettingsPage::Look,
        keywords: "theme for both modes theme selection light dark appearance bundled imported user theme",
    },
    SettingsSearchEntry {
        label: "Custom user themes",
        page: SettingsPage::Look,
        keywords: "import export edit reload delete theme file user theme folder",
    },
    SettingsSearchEntry {
        label: "Light or dark",
        page: SettingsPage::Look,
        keywords: "appearance mode colors brightness dark mode light mode system appearance",
    },
    SettingsSearchEntry {
        label: "Accent color",
        page: SettingsPage::Look,
        keywords: "main color accent highlight selection tint custom color",
    },
    SettingsSearchEntry {
        label: "Interface size",
        page: SettingsPage::Look,
        keywords: "ui scale interface size scaling density controls",
    },
    SettingsSearchEntry {
        label: "Text size",
        page: SettingsPage::Look,
        keywords: "text scale font size typography readability",
    },
    SettingsSearchEntry {
        label: "Favorites icon",
        page: SettingsPage::Viewing,
        keywords: "star heart bookmark favorite symbol",
    },
    SettingsSearchEntry {
        label: "Toolbar and navigation placement",
        page: SettingsPage::Look,
        keywords: "layout top bottom center sidebar controls",
    },
    SettingsSearchEntry {
        label: "Desktop menu bar",
        page: SettingsPage::Look,
        keywords: "menu hamburger native titlebar COSMIC GNOME",
    },
    SettingsSearchEntry {
        label: "Navigation auto-hide",
        page: SettingsPage::Look,
        keywords: "toolbar hide show timeout fullscreen inactivity",
    },
    SettingsSearchEntry {
        label: "Navigation UI elements",
        page: SettingsPage::Viewing,
        keywords: "metadata exif image information file details image counter index total visibility show hide",
    },
    SettingsSearchEntry {
        label: "OS/DE blur or glass",
        page: SettingsPage::Look,
        keywords: "backdrop transparency blur background compositor",
    },
    SettingsSearchEntry {
        label: "Main view opacity",
        page: SettingsPage::Look,
        keywords: "transparency alpha glass background",
    },
    SettingsSearchEntry {
        label: "Native title bar and window frame",
        page: SettingsPage::Look,
        keywords: "decorations custom titlebar resize border thickness",
    },
    SettingsSearchEntry {
        label: "Workspace tabs in title bar",
        page: SettingsPage::Look,
        keywords: "tabs window title navigation",
    },
    SettingsSearchEntry {
        label: "Center window title",
        page: SettingsPage::Look,
        keywords: "caption title alignment",
    },
    SettingsSearchEntry {
        label: "Click title to rename",
        page: SettingsPage::Look,
        keywords: "rename file titlebar",
    },
    SettingsSearchEntry {
        label: "Compact interface",
        page: SettingsPage::General,
        keywords: "compact UI spacing controls density",
    },
    SettingsSearchEntry {
        label: "Invert scroll zoom",
        page: SettingsPage::General,
        keywords: "mouse wheel reverse direction zoom",
    },
    SettingsSearchEntry {
        label: "Window mouse shortcuts",
        page: SettingsPage::General,
        keywords: "mouse gestures drag middle right button Alt Shift move resize",
    },
    SettingsSearchEntry {
        label: "Open dropped folders recursively",
        page: SettingsPage::General,
        keywords: "drag drop subfolders recursive directory",
    },
    SettingsSearchEntry {
        label: "Show Masonry folder headers",
        page: SettingsPage::General,
        keywords: "folder groups gallery sections",
    },
    SettingsSearchEntry {
        label: "Recently opened rows",
        page: SettingsPage::General,
        keywords: "Home recent folders queues archives",
    },
    SettingsSearchEntry {
        label: "Image texture filtering",
        page: SettingsPage::General,
        keywords: "nearest linear filtering sharp smooth quality",
    },
    SettingsSearchEntry {
        label: "Startup fullscreen",
        page: SettingsPage::General,
        keywords: "launch start maximized full screen",
    },
    SettingsSearchEntry {
        label: "Start centered on screen",
        page: SettingsPage::General,
        keywords: "startup position monitor placement",
    },
    SettingsSearchEntry {
        label: "Restore previous session",
        page: SettingsPage::General,
        keywords: "startup reopen tabs folders state",
    },
    SettingsSearchEntry {
        label: "File icons",
        page: SettingsPage::General,
        keywords: "explorer file manager icon theme association default system",
    },
    SettingsSearchEntry {
        label: "Single-instance mode",
        page: SettingsPage::General,
        keywords: "one process multiple opens file explorer",
    },
    SettingsSearchEntry {
        label: "Zoom sensitivity",
        page: SettingsPage::Viewing,
        keywords: "zoom step scroll mouse button speed",
    },
    SettingsSearchEntry {
        label: "Fit images to Window",
        page: SettingsPage::Viewing,
        keywords: "fit zoom enlarge upscale small images all images",
    },
    SettingsSearchEntry {
        label: "Fit only big images to Window",
        page: SettingsPage::Viewing,
        keywords: "fit shrink reduce large images small original size default",
    },
    SettingsSearchEntry {
        label: "Image padding",
        page: SettingsPage::Viewing,
        keywords: "space around image margin fit canvas",
    },
    SettingsSearchEntry {
        label: "Window sizing around image",
        page: SettingsPage::Viewing,
        keywords: "resize fit current photo automatic one-time",
    },
    SettingsSearchEntry {
        label: "Enable slideshow",
        page: SettingsPage::Slideshow,
        keywords: "play pause start stop presentation",
    },
    SettingsSearchEntry {
        label: "Prevent system sleep",
        page: SettingsPage::Slideshow,
        keywords: "keep awake screensaver idle suspend",
    },
    SettingsSearchEntry {
        label: "Slideshow interval",
        page: SettingsPage::Slideshow,
        keywords: "seconds timing delay duration",
    },
    SettingsSearchEntry {
        label: "Loop slideshow",
        page: SettingsPage::Slideshow,
        keywords: "repeat cycle end",
    },
    SettingsSearchEntry {
        label: "Main view transition effect",
        page: SettingsPage::Transitions,
        keywords: "navigation transition main viewer fade crossfade slide dial-up modem cyberpunk glitch dissolve blocks dithering gradient instant duration direction intensity",
    },
    SettingsSearchEntry {
        label: "Slideshow transition effect",
        page: SettingsPage::Transitions,
        keywords: "slideshow transition fade crossfade slide dial-up modem cyberpunk glitch dissolve blocks dithering gradient instant duration direction intensity",
    },
    SettingsSearchEntry {
        label: "Slideshow motion",
        page: SettingsPage::Slideshow,
        keywords: "Ken Burns pan zoom smart random",
    },
    SettingsSearchEntry {
        label: "Motion strength",
        page: SettingsPage::Slideshow,
        keywords: "animation amount intensity",
    },
    SettingsSearchEntry {
        label: "Falling particles",
        page: SettingsPage::Tricks,
        keywords: "snow effect overlay speed density size color",
    },
    SettingsSearchEntry {
        label: "Watermark",
        page: SettingsPage::Tricks,
        keywords: "logo text image opacity size position bounce DVD",
    },
    SettingsSearchEntry {
        label: "Blurred photo backdrop",
        page: SettingsPage::Tricks,
        keywords: "background blur tint transparency radius",
    },
    SettingsSearchEntry {
        label: "Graphics renderer",
        page: SettingsPage::Advanced,
        keywords: "wgpu glow OpenGL GPU rendering backend graphics renderer",
    },
    SettingsSearchEntry {
        label: "Virtual texture",
        page: SettingsPage::Advanced,
        keywords: "large image tiled rendering texture size",
    },
    SettingsSearchEntry {
        label: "Image cache",
        page: SettingsPage::Advanced,
        keywords: "memory cache capacity cleanup performance",
    },
    SettingsSearchEntry {
        label: "Frame limiter",
        page: SettingsPage::Advanced,
        keywords: "FPS refresh rate repaint performance",
    },
    SettingsSearchEntry {
        label: "Thumbnail worker count",
        page: SettingsPage::Advanced,
        keywords: "threads workers CPU concurrency restart sidebar",
    },
    SettingsSearchEntry {
        label: "Reset all settings",
        page: SettingsPage::Advanced,
        keywords: "defaults restore factory reset preferences",
    },
    SettingsSearchEntry {
        label: "Check for updates",
        page: SettingsPage::Updates,
        keywords: "latest release version GitHub manual automatic",
    },
    SettingsSearchEntry {
        label: "Install application update",
        page: SettingsPage::Updates,
        keywords: "download upgrade release stable",
    },
    SettingsSearchEntry {
        label: "Automatic update checks",
        page: SettingsPage::Updates,
        keywords: "weekly background check new version",
    },
    SettingsSearchEntry {
        label: "Settings file location",
        page: SettingsPage::SettingsFile,
        keywords: "INI configuration path file location",
    },
    SettingsSearchEntry {
        label: "Open settings folder",
        page: SettingsPage::SettingsFile,
        keywords: "file manager config directory",
    },
    SettingsSearchEntry {
        label: "Settings file status",
        page: SettingsPage::SettingsFile,
        keywords: "loaded successfully error diagnostics",
    },
    SettingsSearchEntry {
        label: "Main view background",
        page: SettingsPage::Viewing,
        keywords: "light dark follow theme custom canvas behind image",
    },
    SettingsSearchEntry {
        label: "On/off switches",
        page: SettingsPage::Look,
        keywords: "switch appearance switch toggle control style round standard square blocky Japanese O X checkbox",
    },
    SettingsSearchEntry {
        label: "Transparency checkerboard",
        page: SettingsPage::Viewing,
        keywords: "alpha transparent PNG background squares pattern",
    },
    SettingsSearchEntry {
        label: "Checkerboard size and brightness",
        page: SettingsPage::Viewing,
        keywords: "transparency alpha pattern grid size shade",
    },
    SettingsSearchEntry {
        label: "Windows 98 dial-up image reveal",
        page: SettingsPage::Look,
        keywords: "slow download connection kbps strip reveal retro",
    },
    SettingsSearchEntry {
        label: "Title bar color",
        page: SettingsPage::Look,
        keywords: "custom title bar color caption system main color background",
    },
    SettingsSearchEntry {
        label: "Window frame",
        page: SettingsPage::Look,
        keywords: "application managed os de managed window decoration border native title bar",
    },
    SettingsSearchEntry {
        label: "Integrate navigation into title bar",
        page: SettingsPage::Look,
        keywords: "sidebar menu previous next zoom controls",
    },
    SettingsSearchEntry {
        label: "OS-managed rounded corners",
        page: SettingsPage::Look,
        keywords: "window shape native corner rounding system desktop environment",
    },
    SettingsSearchEntry {
        label: "Padding mode",
        page: SettingsPage::Viewing,
        keywords: "look defaults fine tune custom image margins",
    },
    SettingsSearchEntry {
        label: "Top right bottom left padding",
        page: SettingsPage::Viewing,
        keywords: "individual side spacing image viewport margin",
    },
    SettingsSearchEntry {
        label: "Automatically fit window to each image",
        page: SettingsPage::Viewing,
        keywords: "resize on image change automatic dimensions",
    },
    SettingsSearchEntry {
        label: "Default monitor for window sizing",
        page: SettingsPage::Viewing,
        keywords: "display screen monitor selection",
    },
    SettingsSearchEntry {
        label: "Window minimum and maximum size",
        page: SettingsPage::Viewing,
        keywords: "width height constraints logical points",
    },
    SettingsSearchEntry {
        label: "Monitor edge padding",
        page: SettingsPage::Viewing,
        keywords: "screen bounds work area gap margin",
    },
    SettingsSearchEntry {
        label: "Keep window centered after resizing",
        page: SettingsPage::Viewing,
        keywords: "position center resize fit",
    },
    SettingsSearchEntry {
        label: "Mouse wheel zoom sensitivity",
        page: SettingsPage::Viewing,
        keywords: "wheel scroll zoom step",
    },
    SettingsSearchEntry {
        label: "Right mouse button zoom sensitivity",
        page: SettingsPage::Viewing,
        keywords: "right click drag zoom step",
    },
    SettingsSearchEntry {
        label: "Thumbnail worker multiplier",
        page: SettingsPage::Advanced,
        keywords: "thumbnail threads dimension workers CPU restart",
    },
    SettingsSearchEntry {
        label: "Virtual texture tile size",
        page: SettingsPage::Advanced,
        keywords: "large image texture tiles chunks memory",
    },
    SettingsSearchEntry {
        label: "Virtual texture threshold",
        page: SettingsPage::Advanced,
        keywords: "large image pixel limit activate tiled rendering",
    },
    SettingsSearchEntry {
        label: "Cache radius",
        page: SettingsPage::Advanced,
        keywords: "preload neighboring images memory cache",
    },
    SettingsSearchEntry {
        label: "Cache delta factor",
        page: SettingsPage::Advanced,
        keywords: "preload radius multiplier",
    },
    SettingsSearchEntry {
        label: "Maximum cache tasks",
        page: SettingsPage::Advanced,
        keywords: "concurrent preload jobs workers",
    },
    SettingsSearchEntry {
        label: "Preload throttle",
        page: SettingsPage::Advanced,
        keywords: "delay milliseconds cache decoding rate",
    },
    SettingsSearchEntry {
        label: "Publish generated thumbnails to desktop cache",
        page: SettingsPage::Advanced,
        keywords: "Linux XDG shared thumbnails OS file manager",
    },
    SettingsSearchEntry {
        label: "Maximum FPS",
        page: SettingsPage::Advanced,
        keywords: "frame rate limit rendering refresh",
    },
    SettingsSearchEntry {
        label: "Idle FPS",
        page: SettingsPage::Advanced,
        keywords: "frame rate inactive quiet",
    },
    SettingsSearchEntry {
        label: "Unfocused FPS and timeout",
        page: SettingsPage::Advanced,
        keywords: "background inactive window performance sleep",
    },
    SettingsSearchEntry {
        label: "Falling particle color, size, speed, and density",
        page: SettingsPage::Tricks,
        keywords: "snow particle overlay configure",
    },
    SettingsSearchEntry {
        label: "Watermark text, logo, and position",
        page: SettingsPage::Tricks,
        keywords: "image stamp text overlay custom logo placement",
    },
    SettingsSearchEntry {
        label: "Watermark opacity and size",
        page: SettingsPage::Tricks,
        keywords: "transparency scale image overlay",
    },
    SettingsSearchEntry {
        label: "DVD watermark bounce speed",
        page: SettingsPage::Tricks,
        keywords: "bouncing logo movement speed",
    },
    SettingsSearchEntry {
        label: "Blur radius and tint",
        page: SettingsPage::Tricks,
        keywords: "photo backdrop blur effect main color transparency",
    },
    SettingsSearchEntry {
        label: "Visibility & Exclusions",
        page: SettingsPage::Visibility,
        keywords: "hide hidden files folders exclusion rules tags markers dot hidden system nomedia",
    },
    SettingsSearchEntry {
        label: "Manage hidden items",
        page: SettingsPage::Visibility,
        keywords: "find search locate reveal unhide edit remove blocked excluded images folders archive",
    },
    SettingsSearchEntry {
        label: "Metadata tag exclusion rules",
        page: SettingsPage::Visibility,
        keywords: "EXIF XMP keywords artist title subject rating metadata hidden filters",
    },
    SettingsSearchEntry {
        label: "Maximum frame rate and idle timeout",
        page: SettingsPage::Advanced,
        keywords: "FPS idle rendering delay unfocused",
    },
];

pub(super) fn settings_search_target(entry: &SettingsSearchEntry) -> &'static str {
    match entry.label {
        "Visibility & Exclusions" => "page_visibility",
        "Manage hidden items" => "visibility_manage_hidden_items",
        "Metadata tag exclusion rules" => "visibility_tag_rules",
        // Look.
        "Theme" | "Light or dark" => "look_appearance",
        "Custom user themes" => "look_custom_user_themes",
        "Title bar color" | "Window frame" => "look_appearance",
        "Toolbar and navigation placement"
        | "Desktop menu bar"
        | "Navigation auto-hide"
        | "Workspace tabs in title bar"
        | "Center window title"
        | "Click title to rename"
        | "Integrate navigation into title bar" => "look_layout",
        "OS/DE blur or glass"
        | "Main view opacity"
        | "Native title bar and window frame"
        | "OS-managed rounded corners" => "look_window",

        // General.
        "Compact interface" => "general_interface",
        "Invert scroll zoom" | "Window mouse shortcuts" | "Open dropped folders recursively" => {
            "general_input"
        }
        "Show Masonry folder headers" => "general_masonry",
        "Recently opened rows" => "general_home",
        "Image texture filtering" => "general_image_rendering",
        "File icons" => "general_file_icons",
        "Startup fullscreen"
        | "Start centered on screen"
        | "Restore previous session"
        | "Single-instance mode" => "general_startup",

        // Viewing.
        "Favorites icon" | "Navigation UI elements" => "viewing_navigation",
        "Main view background" => "viewing_main_view",
        "Transparency checkerboard" | "Checkerboard size and brightness" => "viewing_transparency",
        "Fit images to Window" | "Fit only big images to Window" => "viewing_fit_mode",
        "Zoom sensitivity"
        | "Mouse wheel zoom sensitivity"
        | "Right mouse button zoom sensitivity" => "viewing_zoom_sensitivity",
        "Image padding" | "Padding mode" | "Top right bottom left padding" => "viewing_padding",
        "Window sizing around image"
        | "Automatically fit window to each image"
        | "Default monitor for window sizing"
        | "Window minimum and maximum size"
        | "Monitor edge padding"
        | "Keep window centered after resizing" => "viewing_window_sizing",

        // Slideshow.
        "Prevent system sleep" => "slideshow_system_sleep",
        "Enable slideshow" | "Slideshow interval" | "Loop slideshow" | "Slideshow motion"
        | "Motion strength" => "slideshow_playback",

        // Navigation transitions.
        "Main view transition effect" => "navigation_main_view_transition",
        "Slideshow transition effect" => "navigation_slideshow_transition",

        // Tricks.
        "Falling particles" | "Falling particle color, size, speed, and density" => "tricks_snow",
        "Watermark"
        | "Watermark text, logo, and position"
        | "Watermark opacity and size"
        | "DVD watermark bounce speed" => "tricks_watermark",
        "Blurred photo backdrop" | "Blur radius and tint" => "tricks_backdrop",

        // Advanced.
        "Graphics renderer" | "Preferred renderer" | "WGPU" | "WGPU (Experimental)" | "Glow" => {
            "advanced_graphics_renderer"
        }
        "Virtual texture" | "Virtual texture tile size" | "Virtual texture threshold" => {
            "advanced_virtual_texture"
        }
        "Image cache"
        | "Cache radius"
        | "Cache delta factor"
        | "Maximum cache tasks"
        | "Preload throttle"
        | "Publish generated thumbnails to desktop cache" => "advanced_cache",
        "Frame limiter"
        | "Maximum FPS"
        | "Idle FPS"
        | "Unfocused FPS and timeout"
        | "Maximum frame rate and idle timeout" => "advanced_frame_limiter",
        "Thumbnail worker count" | "Thumbnail worker multiplier" => "advanced_thumbnail_workers",
        "Reset all settings" => "advanced_reset_all",
        "Check for updates" | "Install application update" | "Automatic update checks" => {
            "page_updates"
        }
        "Settings file location" | "Open settings folder" | "Settings file status" => {
            "page_settings_file"
        }

        // All remaining Look entries are in Appearance.
        _ if entry.page == SettingsPage::Look => "look_appearance",
        _ => "page_top",
    }
}

/// Scores at or above this are direct matches; lower non-zero scores are fuzzy.
const DIRECT: u32 = 50;
const ROW_HEIGHT: f32 = 50.0;

pub(super) struct SearchHit {
    pub(super) entry: &'static SettingsSearchEntry,
    score: u32,
    /// True when at least one query word needed typo or abbreviation matching.
    fuzzy: bool,
    /// Character positions in the label to highlight.
    highlights: Vec<bool>,
    /// Keywords that explain a match the label does not show.
    reasons: Vec<String>,
}

/// Lowercases one character without changing the character count.
fn lower(character: char) -> char {
    character.to_lowercase().next().unwrap_or(character)
}

/// Words with their character offsets in the original text.
fn words(text: &str) -> Vec<(usize, Vec<char>)> {
    let mut result = Vec::new();
    let mut current = Vec::new();
    let mut start = 0;
    for (index, character) in text.chars().enumerate() {
        if character.is_alphanumeric() {
            if current.is_empty() {
                start = index;
            }
            current.push(lower(character));
        } else if !current.is_empty() {
            result.push((start, std::mem::take(&mut current)));
        }
    }
    if !current.is_empty() {
        result.push((start, current));
    }
    result
}

/// Words plus adjacent pairs, so "fullscreen" finds "full screen".
fn terms(text: &str) -> Vec<Vec<char>> {
    let single: Vec<Vec<char>> = words(text).into_iter().map(|(_, word)| word).collect();
    let pairs: Vec<Vec<char>> = single.windows(2).map(|pair| pair.concat()).collect();
    single.into_iter().chain(pairs).collect()
}

fn find(haystack: &[char], needle: &[char]) -> Option<usize> {
    if needle.is_empty() {
        return None;
    }
    haystack
        .windows(needle.len())
        .position(|window| window == needle)
}

/// Edit distance where swapping two neighbouring letters counts as one edit.
fn edit_distance(a: &[char], b: &[char]) -> usize {
    let mut rows = vec![vec![0; b.len() + 1]; a.len() + 1];
    for (i, row) in rows.iter_mut().enumerate() {
        row[0] = i;
    }
    for (j, cell) in rows[0].iter_mut().enumerate() {
        *cell = j;
    }
    for i in 1..=a.len() {
        for j in 1..=b.len() {
            let cost = usize::from(a[i - 1] != b[j - 1]);
            let mut best = (rows[i - 1][j] + 1)
                .min(rows[i][j - 1] + 1)
                .min(rows[i - 1][j - 1] + cost);
            if i > 1 && j > 1 && a[i - 1] == b[j - 2] && a[i - 2] == b[j - 1] {
                best = best.min(rows[i - 2][j - 2] + 1);
            }
            rows[i][j] = best;
        }
    }
    rows[a.len()][b.len()]
}

fn word_score(token: &[char], word: &[char]) -> u32 {
    if token == word {
        return 100;
    }
    if word.starts_with(token) {
        return 80;
    }
    // Short fragments in the middle of a word are mostly noise.
    if token.len() >= 3 && find(word, token).is_some() {
        return 60;
    }
    let length = token.len();
    if length < 3 || token.first() != word.first() {
        return 0;
    }
    if length >= 4 {
        let allowed = if length >= 8 { 2 } else { 1 };
        // Compare whole words and prefixes, so half-typed words still match.
        let distance = (length - 1..=length + 1)
            .filter(|&end| end <= word.len())
            .map(|end| edit_distance(token, &word[..end]))
            .chain(std::iter::once(edit_distance(token, word)))
            .min()
            .unwrap_or(usize::MAX);
        if distance <= allowed {
            return if distance == 1 { 40 } else { 30 };
        }
    }
    // Abbreviations such as "slsh" for "slideshow".
    let mut remaining = word.iter();
    if word.len() <= length * 2 + 1 && token.iter().all(|c| remaining.any(|w| w == c)) {
        return 20;
    }
    0
}

fn best_score(token: &[char], terms: &[Vec<char>]) -> u32 {
    terms
        .iter()
        .map(|term| word_score(token, term))
        .max()
        .unwrap_or(0)
}

pub(super) fn search(query: &str) -> Vec<SearchHit> {
    let tokens: Vec<Vec<char>> = words(query).into_iter().map(|(_, word)| word).collect();
    if tokens.is_empty() {
        return Vec::new();
    }
    let index: Vec<_> = SETTINGS_SEARCH_ENTRIES
        .iter()
        .map(|entry| {
            (
                entry,
                terms(entry.label),
                terms(&format!("{} {}", entry.page.label(), entry.keywords)),
            )
        })
        .collect();
    let has_direct: Vec<bool> = tokens
        .iter()
        .map(|token| {
            index.iter().any(|(_, label, other)| {
                best_score(token, label).max(best_score(token, other)) >= DIRECT
            })
        })
        .collect();
    let phrase = query.trim().to_lowercase();

    let mut hits: Vec<SearchHit> = index
        .iter()
        .filter_map(|(entry, label, other)| {
            let mut score = 0;
            let mut fuzzy = false;
            let mut highlights = vec![false; entry.label.chars().count()];
            let mut reasons: Vec<String> = Vec::new();
            for (token, &direct_elsewhere) in tokens.iter().zip(&has_direct) {
                let minimum = if direct_elsewhere { DIRECT } else { 1 };
                let in_label = best_score(token, label);
                let in_other = best_score(token, other);
                let in_label = if in_label >= minimum { in_label } else { 0 };
                let in_other = if in_other >= minimum { in_other } else { 0 };
                if in_label == 0 && in_other == 0 {
                    return None;
                }
                // A label match outranks the same quality of keyword match.
                score += (in_label * 3).max(in_other);
                fuzzy |= in_label.max(in_other) < DIRECT;
                if in_label > 0 {
                    highlight(entry.label, token, in_label, &mut highlights);
                } else if let Some(term) = other.iter().find(|t| word_score(token, t) == in_other) {
                    let reason: String = term.iter().collect();
                    if !reasons.contains(&reason) {
                        reasons.push(reason);
                    }
                }
            }
            let label_lower = entry.label.to_lowercase();
            if label_lower == phrase {
                score += 600;
            } else if label_lower.starts_with(&phrase) {
                score += 300;
            } else if label_lower.contains(&phrase) {
                score += 200;
            }
            Some(SearchHit {
                entry: *entry,
                score,
                fuzzy,
                highlights,
                reasons,
            })
        })
        .collect();
    hits.sort_by(|a, b| {
        b.score
            .cmp(&a.score)
            .then_with(|| a.entry.label.len().cmp(&b.entry.label.len()))
    });
    hits
}

fn highlight(label: &str, token: &[char], score: u32, highlights: &mut [bool]) {
    let mut ranges = Vec::new();
    for (start, word) in words(label) {
        if word_score(token, &word) != score {
            continue;
        }
        ranges.push(match find(&word, token) {
            Some(offset) => (start + offset, token.len()),
            None => (start, word.len()),
        });
    }
    for (start, length) in ranges {
        highlights
            .iter_mut()
            .skip(start)
            .take(length)
            .for_each(|h| *h = true);
    }
}

/// Keyboard actions for the search box. Read these before adding the text field
/// so that it does not also act on the same key presses.
#[derive(Default)]
pub(super) struct SearchKeys {
    pub(super) up: bool,
    pub(super) down: bool,
    pub(super) open: bool,
    pub(super) clear: bool,
}

pub(super) fn read_keys(ctx: &egui::Context, box_id: egui::Id, searching: bool) -> SearchKeys {
    use egui::{Key, Modifiers};
    if ctx.input_mut(|input| input.consume_key(Modifiers::COMMAND, Key::F)) {
        ctx.memory_mut(|memory| memory.request_focus(box_id));
    }
    if !searching {
        return SearchKeys::default();
    }
    let focused = ctx.memory(|memory| memory.has_focus(box_id));
    ctx.input_mut(|input| SearchKeys {
        up: focused && input.consume_key(Modifiers::NONE, Key::ArrowUp),
        down: focused && input.consume_key(Modifiers::NONE, Key::ArrowDown),
        open: focused && input.consume_key(Modifiers::NONE, Key::Enter),
        clear: input.consume_key(Modifiers::NONE, Key::Escape),
    })
}

pub(super) enum ResultsAction {
    Open(&'static SettingsSearchEntry),
    Clear,
}

pub(super) fn render_results(
    ui: &mut egui::Ui,
    query: &str,
    hits: &[SearchHit],
    selected: usize,
    reveal_selected: bool,
) -> Option<ResultsAction> {
    let mut action = None;
    let weak = ui.visuals().weak_text_color();
    ui.label(egui::RichText::new("Search results").size(19.0).strong());

    if hits.is_empty() {
        ui.add_space(16.0);
        ui.label(egui::RichText::new(format!("Nothing matches “{}”", query.trim())).strong());
        ui.label(
            egui::RichText::new("Try a shorter or simpler word, such as zoom, theme, or cache.")
                .color(weak),
        );
        ui.add_space(8.0);
        if crate::app::ui::button(ui, "Clear search").clicked() {
            action = Some(ResultsAction::Clear);
        }
        return action;
    }

    let count = match hits.len() {
        1 => "1 setting".to_owned(),
        count => format!("{count} settings"),
    };
    let summary = if hits.iter().all(|hit| hit.fuzzy) {
        format!("No exact match. Showing {count} with similar words.")
    } else {
        format!("{count} found")
    };
    ui.label(egui::RichText::new(summary).size(12.0).color(weak));
    ui.label(
        egui::RichText::new("Arrow keys to move, Enter to open, Esc to clear.")
            .size(11.0)
            .color(weak),
    );
    ui.add_space(8.0);

    egui::ScrollArea::vertical()
        .id_salt("settings_search_results")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            for (index, hit) in hits.iter().enumerate() {
                let response = result_row(ui, hit, index == selected);
                if reveal_selected && index == selected {
                    response.scroll_to_me(None);
                }
                if response.clicked() {
                    action = Some(ResultsAction::Open(hit.entry));
                }
                ui.add_space(3.0);
            }
        });
    action
}

fn result_row(ui: &mut egui::Ui, hit: &SearchHit, selected: bool) -> egui::Response {
    let width = (ui.available_width() - 8.0).max(1.0);
    let (rect, response) =
        ui.allocate_exact_size(egui::vec2(width, ROW_HEIGHT), egui::Sense::click());
    let visuals = ui.visuals().clone();
    let radius = crate::ui_theme::widget_corner_radius(ui.ctx());
    if selected {
        ui.painter().rect(
            rect,
            radius,
            crate::ui_theme::with_alpha(visuals.selection.bg_fill, 56),
            egui::Stroke::new(1.0, visuals.selection.bg_fill),
            egui::StrokeKind::Inside,
        );
    } else if response.hovered() {
        ui.painter()
            .rect_filled(rect, radius, visuals.widgets.hovered.bg_fill);
    }

    let icon_rect = egui::Rect::from_center_size(
        egui::pos2(rect.left() + 20.0, rect.center().y),
        egui::vec2(18.0, 18.0),
    );
    crate::app::ui::paint_svg_icon(ui, icon_rect, hit.entry.page.icon(), visuals.text_color());

    let text_left = rect.left() + 40.0;
    let text_width = (rect.right() - text_left - 10.0).max(1.0);
    let title_font = egui::FontId::proportional(crate::ui_theme::scaled_text_size(ui.ctx(), 13.5));
    let mut title = egui::text::LayoutJob::default();
    for (character, &highlighted) in hit.entry.label.chars().zip(&hit.highlights) {
        let mut format = egui::TextFormat {
            font_id: title_font.clone(),
            color: visuals.text_color(),
            ..Default::default()
        };
        if highlighted {
            format.color = visuals.strong_text_color();
            format.background = crate::ui_theme::with_alpha(visuals.selection.bg_fill, 110);
        }
        title.append(character.encode_utf8(&mut [0; 4]), 0.0, format);
    }
    title.wrap = egui::text::TextWrapping::truncate_at_width(text_width);
    let title = ui.painter().layout_job(title);
    ui.painter().galley(
        egui::pos2(text_left, rect.top() + 7.0),
        title,
        visuals.text_color(),
    );

    let mut detail = hit.entry.page.label().to_owned();
    if !hit.reasons.is_empty() {
        detail.push_str(&format!("  (matches {})", hit.reasons.join(", ")));
    }
    ui.painter().with_clip_rect(rect.shrink(2.0)).text(
        egui::pos2(text_left, rect.bottom() - 13.0),
        egui::Align2::LEFT_CENTER,
        detail,
        egui::FontId::proportional(crate::ui_theme::scaled_text_size(ui.ctx(), 11.0)),
        visuals.weak_text_color(),
    );

    response.widget_info(|| {
        egui::WidgetInfo::labeled(
            egui::Role::Button,
            true,
            format!("{}, {}", hit.entry.label, hit.entry.page.label()),
        )
    });
    response
}

#[cfg(test)]
mod tests {
    use super::*;

    fn labels(query: &str) -> Vec<&'static str> {
        search(query).iter().map(|hit| hit.entry.label).collect()
    }

    #[test]
    fn every_setting_is_the_top_result_for_its_own_name() {
        for entry in SETTINGS_SEARCH_ENTRIES {
            assert_eq!(labels(entry.label).first(), Some(&entry.label));
        }
    }

    #[test]
    fn tolerates_typos_and_abbreviations() {
        assert!(labels("chekerboard").contains(&"Transparency checkerboard"));
        assert!(labels("slidshow").contains(&"Loop slideshow"));
        assert!(labels("thme").contains(&"Theme"));
        assert!(labels("slsh").contains(&"Enable slideshow"));
    }

    #[test]
    fn direct_matches_suppress_lookalike_words() {
        let results = labels("snow");
        assert!(results.contains(&"Falling particles"));
        assert!(!results.contains(&"Show Masonry folder headers"));
    }

    #[test]
    fn every_word_must_match() {
        assert!(labels("zoom qqqqqq").is_empty());
        assert!(labels("").is_empty());
    }
}
