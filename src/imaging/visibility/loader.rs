//! Loading, reloading and recovering the live config.
use super::*;
use std::fs;
use std::path::Path;
use std::sync::Mutex;
use std::sync::OnceLock;
use std::sync::atomic::AtomicBool;
use std::sync::atomic::Ordering;
use std::time::Duration;
use std::time::Instant;
use std::time::SystemTime;

pub(super) struct Loaded {
    pub(super) checked: Instant,
    pub(super) modified: Option<SystemTime>,
    pub(super) base: &'static Config,
    pub(super) config: &'static Config,
    pub(super) generation: u64,
    /// Changes whenever the effective rules are reloaded or session overrides change.
    pub(super) revision: u64,
}

/// Why the last attempt to load `visibility.json` failed, if it did.
pub(super) static PROBLEM: Mutex<Option<String>> = Mutex::new(None);

/// Serialized last-good bytes. This distinguishes a real prior configuration
/// from the default in-memory fallback used when startup parsing fails.
pub(super) static LAST_GOOD_BYTES: Mutex<Option<Vec<u8>>> = Mutex::new(None);

/// True only when a valid on-disk or in-memory last-good configuration exists.
pub(super) static RECOVERY_AVAILABLE: AtomicBool = AtomicBool::new(false);

pub(super) fn remember_last_good_bytes(bytes: &[u8]) {
    *LAST_GOOD_BYTES.lock().unwrap_or_else(|p| p.into_inner()) = Some(bytes.to_vec());
    RECOVERY_AVAILABLE.store(true, Ordering::Release);
}

pub(super) fn last_good_bytes() -> Option<Vec<u8>> {
    LAST_GOOD_BYTES
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .clone()
}

pub(super) fn read_valid_config(path: &Path) -> Result<(Config, Vec<u8>, bool), String> {
    let bytes = fs::read(path).map_err(|error| error.to_string())?;
    let (migrated, changed) = migrate_config(&bytes)?;
    let config = parse_config(&migrated)?;
    Ok((config, migrated, changed))
}

pub(super) fn read_config(path: &Path) -> Option<Config> {
    match read_valid_config(path) {
        Ok((config, migrated, changed)) => {
            if changed && let Err(error) = atomic_write(path, &migrated) {
                eprintln!("Could not migrate visibility.json: {error}");
            }
            // Refresh the backup only from a successfully parsed configuration.
            if let Err(error) = atomic_write(&backup_file(path), &migrated) {
                eprintln!("Could not update visibility.json backup: {error}");
            }
            remember_last_good_bytes(&migrated);
            *PROBLEM.lock().unwrap_or_else(|p| p.into_inner()) = None;
            Some(config)
        }
        Err(error) => {
            eprintln!("Could not load visibility.json: {error}");
            *PROBLEM.lock().unwrap_or_else(|p| p.into_inner()) = Some(error);

            // While the app is running, prefer the exact configuration that was
            // already loaded successfully. The disk backup can be older when a
            // backup write previously failed.
            if let Some(previous) = last_good_bytes()
                && let Ok((migrated, changed)) = migrate_config(&previous)
                && let Ok(config) = parse_config(&migrated)
            {
                if let Err(error) = atomic_write(&backup_file(path), &migrated) {
                    eprintln!("Could not refresh visibility.json backup: {error}");
                }
                if changed {
                    remember_last_good_bytes(&migrated);
                }
                RECOVERY_AVAILABLE.store(true, Ordering::Release);
                return Some(config);
            }

            // At startup there is no in-memory last-good value yet, so use the
            // durable backup. A default fallback is never considered a recovery.
            let backup = backup_file(path);
            match read_valid_config(&backup) {
                Ok((config, migrated, changed)) => {
                    if changed {
                        let _ = atomic_write(&backup, &migrated);
                    }
                    remember_last_good_bytes(&migrated);
                    Some(config)
                }
                Err(_) => {
                    RECOVERY_AVAILABLE.store(last_good_bytes().is_some(), Ordering::Release);
                    None
                }
            }
        }
    }
}

/// A load failure to show in the UI. Content loading remains paused until the
/// user explicitly continues with a last-good configuration or resets the file.
pub fn problem() -> Option<String> {
    config();
    PROBLEM.lock().unwrap_or_else(|p| p.into_inner()).clone()
}

pub fn recovery_has_last_good_config() -> bool {
    config();
    RECOVERY_AVAILABLE.load(Ordering::Acquire)
}

/// Continue with the last known-good rules and dismiss the recovery prompt.
pub fn keep_last_good_config() -> Result<(), String> {
    if !recovery_has_last_good_config() {
        return Err("no valid last-good visibility configuration is available".into());
    }

    let path = config_file();
    if let Some(path) = path.as_deref() {
        let backup = backup_file(path);
        let (last_good, bytes) = if let Some(bytes) = last_good_bytes() {
            // Prefer the exact in-memory version already used by the app. It
            // may be newer than the disk backup if a previous backup write failed.
            let (migrated, _) = migrate_config(&bytes)?;
            let config = parse_config(&migrated)?;
            (config, migrated)
        } else {
            let (config, bytes, _) = read_valid_config(&backup)?;
            (config, bytes)
        };

        // Restore the durable copy too, so the same damaged file does not
        // trigger recovery on every launch. Keep the original for inspection.
        let archived_main = if path.exists() {
            let archived = damaged_file_archive_path(path);
            fs::rename(path, &archived).map_err(|error| {
                format!("could not preserve the damaged settings file: {error}")
            })?;
            Some(archived)
        } else {
            None
        };
        let archived_backup = if backup.exists() && read_valid_config(&backup).is_err() {
            let archived = damaged_file_archive_path(&backup);
            if let Err(error) = fs::rename(&backup, &archived) {
                if let Some(main_archive) = archived_main.as_ref() {
                    let _ = fs::rename(main_archive, path);
                }
                return Err(format!("could not preserve the damaged backup: {error}"));
            }
            Some(archived)
        } else {
            None
        };
        if let Err(error) = atomic_write(path, &bytes) {
            if let Some(archived) = archived_main {
                let _ = fs::rename(archived, path);
            }
            if let Some(archived) = archived_backup {
                let _ = fs::rename(archived, &backup);
            }
            return Err(error);
        }
        if let Err(error) = atomic_write(&backup, &bytes) {
            eprintln!("Could not update visibility.json backup: {error}");
        }
        remember_last_good_bytes(&bytes);
        if let Some(state) = STATE.get() {
            let mut state = state.lock().unwrap_or_else(|p| p.into_inner());
            let (generation, session) = current_session();
            state.base = Box::leak(Box::new(last_good));
            state.config = Box::leak(Box::new(apply(state.base.clone(), &session)));
            state.generation = generation;
            state.modified = fs::metadata(path)
                .ok()
                .and_then(|metadata| metadata.modified().ok());
            state.checked = Instant::now();
            state.revision = state.revision.wrapping_add(1);
        }
    }

    *PROBLEM.lock().unwrap_or_else(|p| p.into_inner()) = None;
    RECOVERY_AVAILABLE.store(true, Ordering::Release);
    path_cache()
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .clear();
    Ok(())
}

/// Preserve the damaged file for manual recovery, reset the active config, and
/// continue with every visibility layer disabled.
pub fn discard_damaged_config_and_show_all() -> Result<(), String> {
    let path = config_file().ok_or("no config directory")?;
    let preserved_damaged = if path.exists() {
        let damaged = damaged_file_archive_path(&path);
        fs::rename(&path, &damaged)
            .map_err(|error| format!("could not preserve the damaged settings file: {error}"))?;
        Some(damaged)
    } else {
        None
    };
    let backup = backup_file(&path);
    let preserved_damaged_backup = if backup.exists() && read_valid_config(&backup).is_err() {
        let damaged = damaged_file_archive_path(&backup);
        if let Err(error) = fs::rename(&backup, &damaged) {
            if let Some(main_archive) = preserved_damaged.as_ref() {
                let _ = fs::rename(main_archive, &path);
            }
            return Err(format!("could not preserve the damaged backup: {error}"));
        }
        Some(damaged)
    } else {
        None
    };
    if let Err(error) = atomic_write(&path, DEFAULT_CONFIG.as_bytes()) {
        if let Some(damaged) = preserved_damaged {
            let _ = fs::rename(damaged, &path);
        }
        if let Some(damaged) = preserved_damaged_backup {
            let _ = fs::rename(damaged, &backup);
        }
        return Err(error);
    }
    if let Err(error) = atomic_write(&backup_file(&path), DEFAULT_CONFIG.as_bytes()) {
        eprintln!("Could not update visibility.json backup after reset: {error}");
    }
    let base = parse_config(DEFAULT_CONFIG.as_bytes())?;
    remember_last_good_bytes(DEFAULT_CONFIG.as_bytes());
    set_session(Session {
        show_all: true,
        ..Session::default()
    });
    if let Some(state) = STATE.get() {
        let mut state = state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let (generation, session) = current_session();
        state.base = Box::leak(Box::new(base));
        state.config = Box::leak(Box::new(apply(state.base.clone(), &session)));
        state.generation = generation;
        state.modified = fs::metadata(&path)
            .ok()
            .and_then(|metadata| metadata.modified().ok());
        state.checked = Instant::now();
        state.revision = state.revision.wrapping_add(1);
    }
    *PROBLEM.lock().unwrap_or_else(|p| p.into_inner()) = None;
    RECOVERY_AVAILABLE.store(true, Ordering::Release);
    path_cache()
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .clear();
    Ok(())
}

/// Current rules, reloaded when the file changes (checked every 2 seconds).
/// Each accepted edit is leaked so scans in progress keep a stable reference;
/// the cost is a few kilobytes per manual edit.
pub fn config() -> &'static Config {
    if let Some(draft) = draft_config() {
        return draft;
    }
    let file = config_file();
    let modified = || {
        file.as_deref()
            .and_then(|p| fs::metadata(p).ok()?.modified().ok())
    };
    let mut state = STATE
        .get_or_init(|| {
            if let Some(path) = &file {
                create_default(path);
            }
            let base_config = file.as_deref().and_then(read_config).unwrap_or_default();
            initialize_startup_session(&base_config);
            let (generation, session) = current_session();
            let base: &'static Config = Box::leak(Box::new(base_config));
            let config: &'static Config = Box::leak(Box::new(apply(base.clone(), &session)));
            Mutex::new(Loaded {
                checked: Instant::now(),
                modified: modified(),
                base,
                config,
                generation,
                revision: 0,
            })
        })
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    let mut changed = false;
    if state.checked.elapsed() >= Duration::from_secs(2) {
        state.checked = Instant::now();
        let latest = modified();
        if latest != state.modified {
            state.modified = latest;
            // An invalid or half-saved edit keeps the previous rules. At startup,
            // read_config falls back to the durable last-good backup when possible.
            if let Some(config) = file.as_deref().and_then(read_config) {
                state.base = Box::leak(Box::new(config));
                changed = true;
            }
        }
    }
    let (generation, session) = current_session();
    if changed || generation != state.generation {
        state.generation = generation;
        state.revision = state.revision.wrapping_add(1);
        state.config = Box::leak(Box::new(apply(state.base.clone(), &session)));
    }
    let config = state.config;
    drop(state);
    if changed {
        path_cache()
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .clear();
    }
    config
}

pub(super) static STATE: OnceLock<Mutex<Loaded>> = OnceLock::new();

/// The saved rules without quick-control overrides. Call `config` first.
pub(super) fn base_config() -> &'static Config {
    if let Some(draft) = draft_config() {
        return draft;
    }
    STATE.get().map_or_else(config, |state| {
        state.lock().unwrap_or_else(|p| p.into_inner()).base
    })
}
