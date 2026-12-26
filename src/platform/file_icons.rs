//! Applies the user's file-icon preferences to the operating system.
//!
//! Windows: rewrites the per-user `DefaultIcon` of the ProgIDs the installer
//! created. Linux: writes a per-user shared-mime-info override. macOS takes
//! document icons from the signed application bundle, so nothing happens there.

#![cfg_attr(not(any(windows, target_os = "linux")), allow(dead_code))]

use std::sync::Mutex;

#[derive(Clone, Copy, Debug)]
#[allow(dead_code)] // Not every platform reads every field.
pub struct IconPolicy {
    /// Show JPEG Viewer file icons at all.
    pub enabled: bool,
    /// Keep the OS or icon theme's own icon for a format when it has one.
    pub prefer_system: bool,
    /// Only use JPEG Viewer icons for formats it is the default application for.
    pub only_associated: bool,
}

#[allow(dead_code)] // Windows reads extensions; Linux reads MIME types.
struct FileType {
    key: &'static str,
    extensions: &'static [&'static str],
    mimes: &'static [&'static str],
}

/// Same order as `scripts/file_icons.py`; the order fixes Windows resource IDs.
const FILE_TYPES: &[FileType] = &[
    FileType {
        key: "jpeg",
        extensions: &["jpg", "jpeg", "jpe"],
        mimes: &["image/jpeg"],
    },
    FileType {
        key: "png",
        extensions: &["png"],
        mimes: &["image/png", "image/apng"],
    },
    FileType {
        key: "gif",
        extensions: &["gif"],
        mimes: &["image/gif"],
    },
    FileType {
        key: "bmp",
        extensions: &["bmp"],
        mimes: &["image/bmp"],
    },
    FileType {
        key: "webp",
        extensions: &["webp"],
        mimes: &["image/webp"],
    },
    FileType {
        key: "tiff",
        extensions: &["tif", "tiff"],
        mimes: &["image/tiff"],
    },
    FileType {
        key: "avif",
        extensions: &["avif"],
        mimes: &["image/avif"],
    },
    FileType {
        key: "heif",
        extensions: &["heic", "heif"],
        mimes: &["image/heif", "image/heic"],
    },
    FileType {
        key: "jxl",
        extensions: &["jxl"],
        mimes: &["image/jxl"],
    },
    FileType {
        key: "svg",
        extensions: &["svg"],
        mimes: &["image/svg+xml"],
    },
    FileType {
        key: "ico",
        extensions: &["ico"],
        mimes: &["image/vnd.microsoft.icon"],
    },
    FileType {
        key: "tga",
        extensions: &["tga"],
        mimes: &["image/x-tga"],
    },
    FileType {
        key: "dds",
        extensions: &["dds"],
        mimes: &["image/x-dds"],
    },
    FileType {
        key: "exr",
        extensions: &["exr"],
        mimes: &["image/x-exr"],
    },
    FileType {
        key: "hdr",
        extensions: &["hdr"],
        mimes: &["image/vnd.radiance"],
    },
    FileType {
        key: "qoi",
        extensions: &["qoi"],
        mimes: &["image/qoi"],
    },
    FileType {
        key: "farbfeld",
        extensions: &["ff"],
        mimes: &["image/x-farbfeld"],
    },
    FileType {
        key: "pnm",
        extensions: &["pnm"],
        mimes: &[
            "image/x-portable-anymap",
            "image/x-portable-bitmap",
            "image/x-portable-graymap",
            "image/x-portable-pixmap",
        ],
    },
    FileType {
        key: "raw",
        extensions: &[
            "cr2", "cr3", "nef", "nrw", "arw", "dng", "raf", "orf", "rw2", "pef", "srw", "3fr",
            "fff", "iiq", "kdc", "mos", "mrw", "rwl", "x3f",
        ],
        mimes: &[
            "image/x-camera-raw",
            "image/x-dcraw",
            "image/x-canon-cr2",
            "image/x-canon-cr3",
            "image/x-nikon-nef",
            "image/x-nikon-nrw",
            "image/x-sony-arw",
            "image/x-adobe-dng",
            "image/x-fuji-raf",
            "image/x-olympus-orf",
            "image/x-panasonic-rw2",
            "image/x-pentax-pef",
            "image/x-samsung-srw",
            "image/x-hasselblad-3fr",
            "image/x-hasselblad-fff",
            "image/x-phaseone-iiq",
            "image/x-kodak-kdc",
            "image/x-leaf-mos",
            "image/x-minolta-mrw",
            "image/x-leica-rwl",
            "image/x-sigma-x3f",
        ],
    },
    FileType {
        key: "zip",
        extensions: &["zip"],
        mimes: &["application/zip"],
    },
    FileType {
        key: "7z",
        extensions: &["7z"],
        mimes: &["application/x-7z-compressed"],
    },
    FileType {
        key: "rar",
        extensions: &["rar"],
        mimes: &["application/vnd.rar"],
    },
    FileType {
        key: "queue",
        extensions: &["jvq"],
        mimes: &["application/x-jpeg-viewer-queue"],
    },
];

/// Applies the policy on a background thread. Calls are serialized, and nothing
/// happens unless this copy of JPEG Viewer has installed file icons.
pub fn apply_in_background(policy: IconPolicy) {
    static LOCK: Mutex<()> = Mutex::new(());
    static LATEST: Mutex<Option<IconPolicy>> = Mutex::new(None);

    if let Ok(mut latest) = LATEST.lock() {
        *latest = Some(policy);
    }
    std::thread::spawn(|| {
        let Ok(_guard) = LOCK.lock() else { return };
        // Take the newest policy, so quick successive toggles cannot apply stale state.
        let Some(policy) = LATEST.lock().ok().and_then(|mut latest| latest.take()) else {
            return;
        };
        if let Err(error) = apply(policy) {
            eprintln!("Could not apply file icon settings: {error}");
        }
    });
}

#[cfg(not(any(windows, target_os = "linux")))]
fn apply(_policy: IconPolicy) -> Result<(), String> {
    Ok(())
}

#[cfg(windows)]
fn reg(args: &[&str]) -> Option<String> {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;

    let output = std::process::Command::new("reg.exe")
        .args(args)
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .ok()?;
    output
        .status
        .success()
        .then(|| String::from_utf8_lossy(&output.stdout).into_owned())
}

/// The default value of a registry key, if it looks like an icon location.
#[cfg(windows)]
fn reg_default(key: &str) -> Option<String> {
    let output = reg(&["query", key, "/ve"])?;
    output.lines().find_map(|line| {
        let (_, value) = line
            .split_once("REG_EXPAND_SZ")
            .or_else(|| line.split_once("REG_SZ"))?;
        Some(value.trim().to_owned()).filter(|value| !value.is_empty())
    })
}

/// The machine-wide icon for a format. HKLM is read on purpose: the merged view
/// would return JPEG Viewer's own per-user registration.
#[cfg(windows)]
fn system_icon(extensions: &[&str]) -> Option<String> {
    let usable =
        |value: &String| value.contains(',') || value.to_ascii_lowercase().ends_with(".ico");
    extensions.iter().find_map(|extension| {
        let classes = r"HKLM\Software\Classes";
        reg_default(&format!(
            r"{classes}\SystemFileAssociations\.{extension}\DefaultIcon"
        ))
        .filter(usable)
        .or_else(|| {
            let prog_id = reg_default(&format!(r"{classes}\.{extension}"))?;
            reg_default(&format!(r"{classes}\{prog_id}\DefaultIcon")).filter(usable)
        })
    })
}

// Windows only shows a ProgID's icon for extensions that use it as the default,
// so `only_associated` is always true here.
#[cfg(windows)]
fn apply(policy: IconPolicy) -> Result<(), String> {
    use windows::Win32::UI::Shell::{SHCNE_ASSOCCHANGED, SHCNF_IDLIST, SHChangeNotify};

    let executable = std::env::current_exe().map_err(|error| error.to_string())?;
    let executable = executable.to_string_lossy();
    let mut changed = false;

    for (index, file_type) in FILE_TYPES.iter().enumerate() {
        let prog_id = format!(r"HKCU\Software\Classes\JPEGViewer.{}", file_type.key);
        // Leave alone anything this installation did not register.
        let command = reg_default(&format!(r"{prog_id}\shell\open\command"));
        if !command
            .is_some_and(|command| command.to_lowercase().contains(&executable.to_lowercase()))
        {
            continue;
        }

        let own = format!("{executable},-{}", 101 + index);
        let system = if policy.prefer_system || !policy.enabled {
            system_icon(file_type.extensions)
        } else {
            None
        };
        let wanted = system.unwrap_or_else(|| {
            if policy.enabled {
                own
            } else {
                format!("{executable},0")
            }
        });

        let icon_key = format!(r"{prog_id}\DefaultIcon");
        if reg_default(&icon_key).as_deref() != Some(wanted.as_str()) {
            reg(&[
                "add",
                &icon_key,
                "/ve",
                "/t",
                "REG_EXPAND_SZ",
                "/d",
                &wanted,
                "/f",
            ])
            .ok_or_else(|| format!("Could not update {icon_key}"))?;
            changed = true;
        }
    }

    if changed {
        // SAFETY: this notification takes no item pointers.
        unsafe { SHChangeNotify(SHCNE_ASSOCCHANGED, SHCNF_IDLIST, None, None) };
    }
    Ok(())
}

#[cfg(target_os = "linux")]
const APP_ID: &str = "com.jpegviewer.JpegViewer";

#[cfg(target_os = "linux")]
fn command_output(program: &str, args: &[&str]) -> Option<String> {
    let output = std::process::Command::new(program)
        .args(args)
        .output()
        .ok()?;
    let text = String::from_utf8_lossy(&output.stdout).trim().to_owned();
    (output.status.success() && !text.is_empty()).then_some(text)
}

#[cfg(target_os = "linux")]
fn data_dirs() -> Vec<std::path::PathBuf> {
    let system = std::env::var("XDG_DATA_DIRS")
        .ok()
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| "/usr/local/share:/usr/share".to_owned());
    dirs::data_dir()
        .into_iter()
        .chain(std::env::split_paths(&system))
        .collect()
}

#[cfg(target_os = "linux")]
fn ini_value(text: &str, section: &str, key: &str) -> Option<String> {
    let mut in_section = false;
    for line in text.lines().map(str::trim) {
        if line.starts_with('[') {
            in_section = line == format!("[{section}]");
        } else if in_section
            && let Some((name, value)) = line.split_once('=')
            && name.trim() == key
        {
            return Some(value.trim().to_owned());
        }
    }
    None
}

#[cfg(target_os = "linux")]
fn current_icon_theme() -> Option<String> {
    let desktop = std::env::var("XDG_CURRENT_DESKTOP")
        .unwrap_or_default()
        .to_ascii_uppercase();
    let config = dirs::config_dir()?;
    let theme = if desktop.contains("KDE") {
        std::fs::read_to_string(config.join("kdeglobals"))
            .ok()
            .and_then(|text| ini_value(&text, "Icons", "Theme"))
            .or_else(|| Some("breeze".to_owned()))
    } else if desktop.contains("COSMIC") {
        std::fs::read_to_string(config.join("cosmic/com.system76.CosmicTk/v1/icon_theme"))
            .ok()
            .or_else(|| Some("Cosmic".to_owned()))
    } else if desktop.contains("XFCE") {
        command_output(
            "xfconf-query",
            &["-c", "xsettings", "-p", "/Net/IconThemeName"],
        )
    } else {
        command_output(
            "gsettings",
            &["get", "org.gnome.desktop.interface", "icon-theme"],
        )
    }?;
    Some(theme.trim().trim_matches(['\'', '"']).to_owned())
}

#[cfg(target_os = "linux")]
fn collect_icon_names(
    directory: &std::path::Path,
    depth: u8,
    names: &mut std::collections::HashSet<String>,
) {
    let Ok(entries) = std::fs::read_dir(directory) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            if depth > 0 {
                collect_icon_names(&path, depth - 1, names);
            }
        } else if let Some(stem) = path.file_stem() {
            names.insert(stem.to_string_lossy().into_owned());
        }
    }
}

/// Icon names provided by the active theme and the themes it inherits.
/// `hicolor` is skipped: it holds application-supplied icons, including ours.
#[cfg(target_os = "linux")]
fn theme_icon_names() -> std::collections::HashSet<String> {
    let mut roots: Vec<_> = data_dirs()
        .into_iter()
        .map(|dir| dir.join("icons"))
        .collect();
    roots.extend(dirs::home_dir().map(|home| home.join(".icons")));

    let mut names = std::collections::HashSet::new();
    let mut pending: Vec<String> = current_icon_theme().into_iter().collect();
    let mut seen = std::collections::HashSet::new();
    while let Some(theme) = pending.pop() {
        if theme == "hicolor" || !seen.insert(theme.clone()) {
            continue;
        }
        for root in &roots {
            let directory = root.join(&theme);
            if let Ok(index) = std::fs::read_to_string(directory.join("index.theme"))
                && let Some(parents) = ini_value(&index, "Icon Theme", "Inherits")
            {
                pending.extend(parents.split(',').map(|name| name.trim().to_owned()));
            }
            collect_icon_names(&directory, 3, &mut names);
        }
    }
    names
}

#[cfg(target_os = "linux")]
fn apply(policy: IconPolicy) -> Result<(), String> {
    // A Flatpak sandbox cannot update the host's MIME database.
    if std::path::Path::new("/.flatpak-info").exists() {
        return Ok(());
    }
    let data_home = dirs::data_dir().ok_or("No user data directory")?;
    let mime_dir = data_home.join("mime");
    let target = mime_dir.join("packages/zz-jpeg-viewer-icons.xml");
    let previous = std::fs::read_to_string(&target).ok();

    let installed = data_dirs().iter().any(|dir| {
        dir.join(format!("icons/hicolor/48x48/mimetypes/{APP_ID}-jpeg.png"))
            .is_file()
    });

    let mut body = String::new();
    if policy.enabled && installed {
        let system_names = if policy.prefer_system {
            theme_icon_names()
        } else {
            Default::default()
        };
        let desktop_file = format!("{APP_ID}.desktop");
        for file_type in FILE_TYPES {
            for mime in file_type.mimes {
                if system_names.contains(&mime.replace('/', "-")) {
                    continue;
                }
                if policy.only_associated
                    && command_output("xdg-mime", &["query", "default", mime]).as_deref()
                        != Some(desktop_file.as_str())
                {
                    continue;
                }
                let icon = format!("{APP_ID}-{}", file_type.key);
                body.push_str(&format!(
                    "  <mime-type type=\"{mime}\">\n    <icon name=\"{icon}\"/>\n    <generic-icon name=\"{icon}\"/>\n  </mime-type>\n"
                ));
            }
        }
    }

    let wanted = (!body.is_empty()).then(|| {
        format!(
            "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<mime-info xmlns=\"http://www.freedesktop.org/standards/shared-mime-info\">\n{body}</mime-info>\n"
        )
    });
    if wanted == previous {
        return Ok(());
    }
    match wanted {
        Some(text) => {
            std::fs::create_dir_all(mime_dir.join("packages"))
                .map_err(|error| error.to_string())?;
            std::fs::write(&target, text).map_err(|error| error.to_string())?;
        }
        None => std::fs::remove_file(&target).map_err(|error| error.to_string())?,
    }
    let status = std::process::Command::new("update-mime-database")
        .arg(&mime_dir)
        .status()
        .map_err(|error| error.to_string())?;
    status
        .success()
        .then_some(())
        .ok_or_else(|| "update-mime-database failed".to_owned())
}
