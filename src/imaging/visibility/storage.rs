//! Config file location and safe writing.
use super::*;
use std::fs;
use std::path::Path;
use std::path::PathBuf;
use std::time::Duration;
use std::time::Instant;
use std::time::SystemTime;
use std::time::UNIX_EPOCH;

pub(super) fn config_file() -> Option<PathBuf> {
    // Tests must not read or create the real user's file.
    if cfg!(test) {
        return None;
    }
    dirs::config_dir().map(|dir| dir.join("Jpeg Viewer").join("visibility.json"))
}

pub(super) fn backup_file(path: &Path) -> PathBuf {
    path.with_extension("json.bak")
}

pub(super) fn damaged_file_archive_path(path: &Path) -> PathBuf {
    let file_name = path
        .file_name()
        .unwrap_or(std::ffi::OsStr::new("visibility.json"))
        .to_string_lossy();
    let first = path.with_file_name(format!("{file_name}.corrupt"));
    if !first.exists() {
        return first;
    }

    let timestamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let mut suffix = 0_u32;
    loop {
        let candidate = path.with_file_name(format!("{file_name}.corrupt.{timestamp}.{suffix}"));
        if !candidate.exists() {
            return candidate;
        }
        suffix = suffix.wrapping_add(1);
    }
}

pub(super) fn create_default(path: &Path) {
    if path.exists() {
        return;
    }
    let backup = backup_file(path);
    if backup.exists() {
        // A missing main file should not destroy the only valid copy. An
        // existing but damaged backup is also a recovery failure, not a first run.
        match read_valid_config(&backup) {
            Ok((_, bytes, changed)) => {
                if let Err(error) = atomic_write(path, &bytes) {
                    eprintln!("Could not restore visibility.json from its backup: {error}");
                } else if changed && let Err(error) = atomic_write(&backup, &bytes) {
                    eprintln!("Could not update migrated visibility.json backup: {error}");
                }
            }
            Err(error) => {
                eprintln!("Could not read visibility.json backup: {error}");
            }
        }
        return;
    }
    let written = path
        .parent()
        .map_or(Ok(()), |parent| {
            fs::create_dir_all(parent).map_err(|error| error.to_string())
        })
        .and_then(|()| atomic_write(path, DEFAULT_CONFIG.as_bytes()))
        .and_then(|()| atomic_write(&backup, DEFAULT_CONFIG.as_bytes()));
    if let Err(error) = written {
        eprintln!("Could not create visibility.json: {error}");
    }
}

/// Writes a replacement through a unique sibling temporary file.
///
/// `std::fs::rename` replaces an existing destination on Unix, but not on
/// Windows. Use `MoveFileExW(REPLACE_EXISTING)` there so repeated visibility
/// edits can atomically replace an existing `visibility.json` on every OS.
pub(super) fn atomic_write(path: &Path, bytes: &[u8]) -> Result<(), String> {
    use std::{
        fs::OpenOptions,
        io::{self, Write},
        sync::atomic::{AtomicUsize, Ordering},
    };

    static NEXT_TEMPORARY_ID: AtomicUsize = AtomicUsize::new(0);

    let parent = path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let file_name = path
        .file_name()
        .unwrap_or(std::ffi::OsStr::new("visibility"))
        .to_string_lossy();
    let (temporary, mut file) = loop {
        let id = NEXT_TEMPORARY_ID.fetch_add(1, Ordering::Relaxed);
        let temporary = parent.join(format!(".{file_name}.{}.{}.tmp", std::process::id(), id));
        match OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&temporary)
        {
            Ok(file) => break (temporary, file),
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(error) => return Err(error.to_string()),
        }
    };

    let result = (|| -> io::Result<()> {
        file.write_all(bytes)?;
        file.sync_all()?;
        drop(file);
        replace_file_atomically(&temporary, path)
    })();

    if result.is_err() {
        let _ = fs::remove_file(&temporary);
    }

    result.map_err(|error| error.to_string())
}

#[cfg(windows)]
pub(super) fn replace_file_atomically(source: &Path, destination: &Path) -> std::io::Result<()> {
    use std::os::windows::ffi::OsStrExt;

    const MOVEFILE_REPLACE_EXISTING: u32 = 0x0000_0001;
    const MOVEFILE_WRITE_THROUGH: u32 = 0x0000_0008;

    #[link(name = "kernel32")]
    unsafe extern "system" {
        #[link_name = "MoveFileExW"]
        fn move_file_ex_w(
            existing_file_name: *const u16,
            new_file_name: *const u16,
            flags: u32,
        ) -> i32;
    }

    let source_wide: Vec<u16> = source
        .as_os_str()
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();
    let destination_wide: Vec<u16> = destination
        .as_os_str()
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();

    // Both paths are in the same directory, so replacement stays on one volume.
    let succeeded = unsafe {
        move_file_ex_w(
            source_wide.as_ptr(),
            destination_wide.as_ptr(),
            MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH,
        )
    };
    if succeeded == 0 {
        Err(std::io::Error::last_os_error())
    } else {
        Ok(())
    }
}

#[cfg(not(windows))]
pub(super) fn replace_file_atomically(source: &Path, destination: &Path) -> std::io::Result<()> {
    fs::rename(source, destination)
}

/// Replaces the file atomically and makes the next `config` call reread it.
pub(super) fn save(path: &Path, bytes: &[u8]) -> Result<(), String> {
    // Validate before touching either the main file or its recovery copy.
    let (validated, _) = migrate_config(bytes)?;
    parse_config(&validated)?;
    // Never replace the last-good backup with unreadable or malformed bytes.
    if let Ok((_, previous, _)) = read_valid_config(path) {
        atomic_write(&backup_file(path), &previous)?;
    }
    atomic_write(path, bytes)?;
    // The replacement itself is validated by callers. A backup failure must not
    // report the already-committed main-file edit as failed.
    if let Err(error) = atomic_write(&backup_file(path), bytes) {
        eprintln!("Could not update visibility.json backup: {error}");
    }
    remember_last_good_bytes(&validated);
    if let Some(state) = STATE.get() {
        let mut state = state.lock().unwrap_or_else(|p| p.into_inner());
        state.modified = None;
        state.checked = Instant::now()
            .checked_sub(Duration::from_secs(3))
            .unwrap_or(state.checked);
    }
    path_cache()
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .clear();
    Ok(())
}
