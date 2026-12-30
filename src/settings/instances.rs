//! Detects other running copies, whether or not single-instance mode is on.
//! Every process holds an OS lock on its own file for as long as it lives.

use std::fs::{self, File, TryLockError};
use std::path::PathBuf;
use std::sync::OnceLock;

static PRESENCE: OnceLock<Option<File>> = OnceLock::new();

fn folder() -> PathBuf {
    dirs::cache_dir()
        .unwrap_or_else(std::env::temp_dir)
        .join("jpeg-viewer-running")
}

fn own_name() -> String {
    format!("{}.lock", std::process::id())
}

fn open(path: &std::path::Path) -> std::io::Result<File> {
    File::options()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(path)
}

pub fn register() {
    PRESENCE.get_or_init(|| {
        fs::create_dir_all(folder()).ok()?;
        let file = open(&folder().join(own_name())).ok()?;
        file.try_lock().ok()?;
        Some(file)
    });
}

/// Number of other running copies. Files left by closed ones are removed.
pub fn others() -> usize {
    let Ok(entries) = fs::read_dir(folder()) else {
        return 0;
    };
    let own = own_name();
    entries
        .flatten()
        .filter(|entry| entry.file_name().to_string_lossy() != own.as_str())
        .filter(|entry| {
            let Ok(file) = open(&entry.path()) else {
                return false;
            };
            match file.try_lock() {
                Ok(()) => {
                    drop(file);
                    let _ = fs::remove_file(entry.path());
                    false
                }
                Err(TryLockError::WouldBlock) => true,
                Err(TryLockError::Error(_)) => false,
            }
        })
        .count()
}
