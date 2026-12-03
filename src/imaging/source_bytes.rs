//! Bounded source-byte reuse shared by the viewer and thumbnail pipeline.
//!
//! The cache is identity-aware, never reads image contents during indexing,
//! and coalesces concurrent requests for the same unchanged file/archive item.
use lru::LruCache;
use std::collections::HashMap;
use std::io::Read;
use std::num::NonZeroUsize;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex, OnceLock};
use std::time::SystemTime;

const CACHE_BUDGET_BYTES: usize = 128 * 1024 * 1024;
const MAX_CACHED_SOURCE_BYTES: usize = 128 * 1024 * 1024;
const CACHE_ENTRY_CAPACITY: usize = 128;
const READ_CHUNK_BYTES: usize = 256 * 1024;

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
enum CacheKey {
    File(PathBuf),
    ArchiveMember { archive: PathBuf, member: String },
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
struct SourceIdentity {
    key: CacheKey,
    size: u64,
    modified: Option<SystemTime>,
}

struct CachedBytes {
    source_size: u64,
    modified: Option<SystemTime>,
    bytes: Arc<Vec<u8>>,
}

struct LoadSlot {
    result: Mutex<Option<Result<Arc<Vec<u8>>, String>>>,
    ready: Condvar,
    active_users: AtomicUsize,
}

struct SlotUserGuard(Arc<LoadSlot>);

impl Drop for SlotUserGuard {
    fn drop(&mut self) {
        self.0.active_users.fetch_sub(1, Ordering::AcqRel);
    }
}

#[derive(Default)]
struct CacheState {
    entries: Option<LruCache<CacheKey, CachedBytes>>,
    total_bytes: usize,
    in_flight: HashMap<SourceIdentity, Arc<LoadSlot>>,
}

impl CacheState {
    fn entries(&mut self) -> &mut LruCache<CacheKey, CachedBytes> {
        self.entries.get_or_insert_with(|| {
            LruCache::new(NonZeroUsize::new(CACHE_ENTRY_CAPACITY).expect("non-zero cache size"))
        })
    }

    fn remove_key(&mut self, key: &CacheKey) {
        if let Some(entry) = self.entries().pop(key) {
            self.total_bytes = self.total_bytes.saturating_sub(entry.bytes.len());
        }
    }

    fn cached(&mut self, identity: &SourceIdentity) -> Option<Arc<Vec<u8>>> {
        let cached = self
            .entries()
            .get(&identity.key)
            .map(|entry| (entry.source_size, entry.modified, Arc::clone(&entry.bytes)))?;
        if cached.0 == identity.size && cached.1 == identity.modified {
            Some(cached.2)
        } else {
            self.remove_key(&identity.key);
            None
        }
    }

    fn insert(&mut self, identity: &SourceIdentity, bytes: Arc<Vec<u8>>) {
        if bytes.len() > MAX_CACHED_SOURCE_BYTES {
            return;
        }
        self.remove_key(&identity.key);
        while self.entries().len() >= CACHE_ENTRY_CAPACITY {
            let Some((_key, entry)) = self.entries().pop_lru() else {
                break;
            };
            self.total_bytes = self.total_bytes.saturating_sub(entry.bytes.len());
        }
        self.total_bytes = self.total_bytes.saturating_add(bytes.len());
        self.entries().put(
            identity.key.clone(),
            CachedBytes {
                source_size: identity.size,
                modified: identity.modified,
                bytes,
            },
        );
        while self.total_bytes > CACHE_BUDGET_BYTES {
            let Some((_key, entry)) = self.entries().pop_lru() else {
                self.total_bytes = 0;
                break;
            };
            self.total_bytes = self.total_bytes.saturating_sub(entry.bytes.len());
        }
    }
}

fn state() -> &'static Mutex<CacheState> {
    static STATE: OnceLock<Mutex<CacheState>> = OnceLock::new();
    STATE.get_or_init(|| Mutex::new(CacheState::default()))
}

fn identity_for(path: &Path, key: CacheKey) -> Result<SourceIdentity, String> {
    #[cfg(debug_assertions)]
    crate::io_metrics::metadata_query();
    let metadata = std::fs::metadata(path)
        .map_err(|error| format!("Failed to inspect {}: {error}", path.display()))?;
    // Keep the shared filesystem-information cache synchronized with the
    // exact metadata snapshot used to validate the byte-cache identity. The
    // main metadata builder can then reuse it without issuing another stat.
    crate::imaging::source_info::refresh_from_metadata(path, &metadata);
    Ok(SourceIdentity {
        key,
        size: metadata.len(),
        modified: metadata.modified().ok(),
    })
}

fn read_source_file(
    path: &Path,
    cancellation: Option<&std::sync::atomic::AtomicBool>,
    active_users: &AtomicUsize,
) -> Result<Arc<Vec<u8>>, String> {
    use std::sync::atomic::Ordering;
    if cancellation.is_some_and(|token| {
        token.load(Ordering::Acquire) && active_users.load(Ordering::Acquire) <= 1
    }) {
        return Err("Preload cancelled".to_owned());
    }

    #[cfg(debug_assertions)]
    crate::io_metrics::source_open();
    let mut file = std::fs::File::open(path)
        .map_err(|error| format!("Failed to open {}: {error}", path.display()))?;
    let mut bytes = Vec::new();
    let mut chunk = vec![0_u8; READ_CHUNK_BYTES];
    let read_result = (|| -> Result<(), String> {
        loop {
            if cancellation.is_some_and(|token| {
                token.load(Ordering::Acquire) && active_users.load(Ordering::Acquire) <= 1
            }) {
                return Err("Preload cancelled".to_owned());
            }
            let count = file
                .read(&mut chunk)
                .map_err(|error| format!("Failed to read {}: {error}", path.display()))?;
            if count == 0 {
                break;
            }
            bytes.extend_from_slice(&chunk[..count]);
        }
        if cancellation.is_some_and(|token| {
            token.load(Ordering::Acquire) && active_users.load(Ordering::Acquire) <= 1
        }) {
            return Err("Preload cancelled".to_owned());
        }
        Ok(())
    })();
    // Count partially completed reads too. A cancelled read still consumed
    // bytes from the source and must be visible in the diagnostic totals.
    if !bytes.is_empty() {
        #[cfg(debug_assertions)]
        crate::io_metrics::source_read(bytes.len());
    }
    read_result?;
    Ok(Arc::new(bytes))
}

fn get_or_load(
    identity: SourceIdentity,
    cancellation: Option<&std::sync::atomic::AtomicBool>,
    loader: impl FnOnce(&AtomicUsize) -> Result<Arc<Vec<u8>>, String>,
) -> Result<Arc<Vec<u8>>, String> {
    use std::sync::atomic::Ordering;
    if cancellation.is_some_and(|token| token.load(Ordering::Acquire)) {
        return Err("Preload cancelled".to_owned());
    }

    let (slot, is_loader) = {
        let mut state = state()
            .lock()
            .map_err(|_| "Source byte cache poisoned".to_owned())?;
        if let Some(bytes) = state.cached(&identity) {
            #[cfg(debug_assertions)]
            crate::io_metrics::source_cache_hit();
            return Ok(bytes);
        }
        if let Some(slot) = state.in_flight.get(&identity) {
            slot.active_users.fetch_add(1, Ordering::AcqRel);
            (Arc::clone(slot), false)
        } else {
            let slot = Arc::new(LoadSlot {
                result: Mutex::new(None),
                ready: Condvar::new(),
                active_users: AtomicUsize::new(1),
            });
            state.in_flight.insert(identity.clone(), Arc::clone(&slot));
            #[cfg(debug_assertions)]
            crate::io_metrics::source_cache_miss();
            (slot, true)
        }
    };

    if is_loader {
        let _user = SlotUserGuard(Arc::clone(&slot));
        let result = loader(&slot.active_users);
        if let Ok(bytes) = &result
            && let Ok(mut state) = state().lock()
        {
            state.insert(&identity, Arc::clone(bytes));
        }
        if let Ok(mut published) = slot.result.lock() {
            *published = Some(result.clone());
            slot.ready.notify_all();
        }
        if let Ok(mut state) = state().lock() {
            state.in_flight.remove(&identity);
        }
        return result;
    }

    let _user = SlotUserGuard(Arc::clone(&slot));
    #[cfg(debug_assertions)]
    crate::io_metrics::source_cache_wait();
    let mut published = slot
        .result
        .lock()
        .map_err(|_| "Source byte load slot poisoned".to_owned())?;
    loop {
        if let Some(result) = published.as_ref() {
            return result.clone();
        }
        if cancellation.is_some_and(|token| token.load(Ordering::Acquire)) {
            return Err("Preload cancelled".to_owned());
        }
        let (next, _) = slot
            .ready
            .wait_timeout(published, std::time::Duration::from_millis(25))
            .map_err(|_| "Source byte load slot poisoned".to_owned())?;
        published = next;
    }
}

/// Read or reuse the unchanged file's source bytes. Concurrent requests for
/// the same path/size/mtime share one read operation and one allocation.
fn read_source_identity(
    path: &Path,
    identity: SourceIdentity,
    cancellation: Option<&std::sync::atomic::AtomicBool>,
) -> Result<Arc<Vec<u8>>, String> {
    get_or_load(identity, cancellation, |active_users| {
        read_source_file(path, cancellation, active_users)
    })
}

pub fn read_source_bytes(
    path: &Path,
    cancellation: Option<&std::sync::atomic::AtomicBool>,
) -> Result<Arc<Vec<u8>>, String> {
    let identity = identity_for(path, CacheKey::File(path.to_path_buf()))?;
    read_source_identity(path, identity, cancellation)
}

/// Read or reuse a file only when its filesystem size is within the caller's
/// limit. The limit check and cache identity share one metadata query.
pub fn read_source_bytes_limited(
    path: &Path,
    cancellation: Option<&std::sync::atomic::AtomicBool>,
    max_bytes: u64,
) -> Result<Option<Arc<Vec<u8>>>, String> {
    let identity = identity_for(path, CacheKey::File(path.to_path_buf()))?;
    if identity.size > max_bytes {
        return Ok(None);
    }
    let bytes = read_source_identity(path, identity, cancellation)?;
    if bytes.len() as u64 > max_bytes {
        return Ok(None);
    }
    Ok(Some(bytes))
}

/// Reuse decompressed archive members across the main viewer, thumbnail and
/// GIF-upgrade paths. The archive's size/mtime invalidates cached members.
pub fn read_archive_member_bytes(
    archive_path: &Path,
    member_key: &str,
    cancellation: Option<&std::sync::atomic::AtomicBool>,
    loader: impl FnOnce(&AtomicUsize) -> Result<Vec<u8>, String>,
) -> Result<Arc<Vec<u8>>, String> {
    let identity = identity_for(
        archive_path,
        CacheKey::ArchiveMember {
            archive: archive_path.to_path_buf(),
            member: member_key.to_owned(),
        },
    )?;
    get_or_load(identity, cancellation, |active_users| {
        use std::sync::atomic::Ordering;
        let cancelled = || {
            cancellation.is_some_and(|token| {
                token.load(Ordering::Acquire) && active_users.load(Ordering::Acquire) <= 1
            })
        };
        if cancelled() {
            return Err("Preload cancelled".to_owned());
        }
        #[cfg(debug_assertions)]
        crate::io_metrics::archive_open();
        let bytes = loader(active_users)?;
        // Extraction work has happened even if cancellation arrives immediately
        // afterward, so account for it before the cancellation checkpoint.
        #[cfg(debug_assertions)]
        crate::io_metrics::archive_extraction(bytes.len());
        if cancelled() {
            return Err("Preload cancelled".to_owned());
        }
        Ok(Arc::new(bytes))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn repeated_requests_reuse_the_same_arc_allocation() {
        // Use a small fixture rather than the test executable. The byte cache
        // deliberately skips files larger than MAX_CACHED_SOURCE_BYTES, and
        // debug test binaries can exceed that limit on Linux CI runners.
        let unique = format!(
            "jpeg-viewer-source-bytes-cache-test-{}-{:032x}.bin",
            std::process::id(),
            rand::random::<u128>()
        );
        let path = std::env::temp_dir().join(unique);
        std::fs::write(&path, b"source bytes for cache reuse").unwrap();

        let first = read_source_bytes(&path, None).unwrap();
        let second = read_source_bytes(&path, None).unwrap();
        let _ = std::fs::remove_file(path);

        assert!(Arc::ptr_eq(&first, &second));
    }

    #[test]
    fn limited_read_rejects_large_sources_before_opening_them() {
        let path = std::env::current_exe().unwrap();
        let size = std::fs::metadata(&path).unwrap().len();
        let result = read_source_bytes_limited(&path, None, size.saturating_sub(1)).unwrap();
        assert!(result.is_none());
    }

    #[test]
    fn archive_member_loader_is_reused() {
        let path = std::env::current_exe().unwrap();
        let member = format!("test-member-{}", std::process::id());
        let first =
            read_archive_member_bytes(&path, &member, None, |_| Ok(b"payload".to_vec())).unwrap();
        let second = read_archive_member_bytes(&path, &member, None, |_| {
            panic!("cached archive member should not be extracted again")
        })
        .unwrap();
        assert!(Arc::ptr_eq(&first, &second));
    }
}
