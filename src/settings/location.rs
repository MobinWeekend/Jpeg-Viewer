//! Where settings and generated data live: the user's config folder, or a
//! "portable" folder beside the executable.

use std::fs;
use std::path::{Path, PathBuf};

const PORTABLE_DIR: &str = "Jpeg Viewer Data";

/// The folder beside the program. An AppImage runs from a read-only mount, so
/// the folder beside the AppImage file is used there.
pub fn portable_dir() -> Option<PathBuf> {
    let program = std::env::var_os("APPIMAGE")
        .map(PathBuf::from)
        .or_else(|| std::env::current_exe().ok())?;
    Some(program.parent()?.join(PORTABLE_DIR))
}

pub fn user_dir() -> PathBuf {
    dirs::config_dir()
        .or_else(dirs::home_dir)
        .unwrap_or_else(|| std::env::current_dir().unwrap_or_else(|_| PathBuf::from(".")))
        .join("Jpeg Viewer")
}

pub fn is_portable() -> bool {
    !cfg!(test) && portable_dir().is_some_and(|dir| dir.join("settings.ini").is_file())
}

pub fn data_dir() -> PathBuf {
    match portable_dir() {
        Some(dir) if is_portable() => dir,
        _ => user_dir(),
    }
}

fn user_themes() -> Option<PathBuf> {
    Some(dirs::data_local_dir()?.join("JPEG Viewer").join("themes"))
}

pub fn portable_themes() -> Option<PathBuf> {
    is_portable().then(|| portable_dir().map(|dir| dir.join("themes")))?
}

fn copy_tree(from: &Path, to: &Path) -> std::io::Result<()> {
    fs::create_dir_all(to)?;
    for entry in fs::read_dir(from)? {
        let entry = entry?;
        let target = to.join(entry.file_name());
        let kind = entry.file_type()?;
        if kind.is_dir() {
            copy_tree(&entry.path(), &target)?;
        } else if kind.is_file() {
            fs::copy(entry.path(), target)?;
        }
    }
    Ok(())
}

fn stamp() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |time| time.as_secs())
}

/// Copies everything beside the program. The user folder is left as a backup.
pub fn move_to_portable() -> Result<PathBuf, String> {
    let target = portable_dir().ok_or("Could not find the program folder")?;
    if target.exists() {
        return Err(format!("{} already exists", target.display()));
    }
    let partial = target.with_extension("partial");
    let result = copy_tree(&user_dir(), &partial)
        .and_then(|()| match user_themes().filter(|dir| dir.is_dir()) {
            Some(themes) => copy_tree(&themes, &partial.join("themes")),
            None => Ok(()),
        })
        .and_then(|()| fs::rename(&partial, &target));
    if let Err(error) = result {
        let _ = fs::remove_dir_all(&partial);
        return Err(format!("Could not write beside the program: {error}"));
    }
    Ok(target)
}

/// Copies the portable data into the user folder, keeping what was there as a
/// backup, then renames the portable folder so it is no longer picked up.
pub fn move_to_user() -> Result<PathBuf, String> {
    let source = portable_dir().ok_or("Could not find the program folder")?;
    let target = user_dir();
    let fail = |error: std::io::Error| format!("Could not move the data: {error}");
    if target.exists() {
        let backup = target.with_file_name(format!("Jpeg Viewer.backup-{}", stamp()));
        copy_tree(&target, &backup).map_err(fail)?;
    }
    copy_tree(&source, &target).map_err(fail)?;
    if let Some(themes) = user_themes().filter(|_| source.join("themes").is_dir()) {
        copy_tree(&source.join("themes"), &themes).map_err(fail)?;
    }
    let retired = source.with_file_name(format!("{PORTABLE_DIR}.backup-{}", stamp()));
    fs::rename(&source, retired).map_err(fail)?;
    Ok(target)
}
