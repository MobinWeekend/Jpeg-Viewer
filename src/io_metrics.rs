//! Optional aggregate counters for application-level I/O.
//!
//! Debug-build-only aggregate counters used by the in-app diagnostics window.
//! This module is not part of release builds.
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

static DEBUG_ENABLED: AtomicBool = AtomicBool::new(false);
static SOURCE_OPENS: AtomicU64 = AtomicU64::new(0);
static HEADER_PROBES: AtomicU64 = AtomicU64::new(0);
static SOURCE_READS: AtomicU64 = AtomicU64::new(0);
static SOURCE_CACHE_HITS: AtomicU64 = AtomicU64::new(0);
static SOURCE_CACHE_MISSES: AtomicU64 = AtomicU64::new(0);
static SOURCE_CACHE_WAITS: AtomicU64 = AtomicU64::new(0);
static SOURCE_BYTES: AtomicU64 = AtomicU64::new(0);
static ARCHIVE_OPENS: AtomicU64 = AtomicU64::new(0);
static ARCHIVE_EXTRACTS: AtomicU64 = AtomicU64::new(0);
static ARCHIVE_BYTES: AtomicU64 = AtomicU64::new(0);
static METADATA_QUERIES: AtomicU64 = AtomicU64::new(0);
static THUMBNAIL_CACHE_READS: AtomicU64 = AtomicU64::new(0);
static THUMBNAIL_CACHE_BYTES: AtomicU64 = AtomicU64::new(0);
static THUMBNAIL_CACHE_WRITES: AtomicU64 = AtomicU64::new(0);
static THUMBNAIL_TEMP_READS: AtomicU64 = AtomicU64::new(0);
static THUMBNAIL_TEMP_BYTES: AtomicU64 = AtomicU64::new(0);
static SETTINGS_SAVES: AtomicU64 = AtomicU64::new(0);
static SETTINGS_BYTES: AtomicU64 = AtomicU64::new(0);
static PRELOAD_CANCELLATIONS: AtomicU64 = AtomicU64::new(0);

pub(crate) fn enabled() -> bool {
    DEBUG_ENABLED.load(Ordering::Relaxed)
}

pub(crate) fn set_debug_enabled(enabled: bool) {
    DEBUG_ENABLED.store(enabled, Ordering::Relaxed);
}

/// Snapshot of the aggregate I/O counters for the debug window and reports.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Snapshot {
    pub source_opens: u64,
    pub header_probes: u64,
    pub source_reads: u64,
    pub source_bytes: u64,
    pub source_cache_hits: u64,
    pub source_cache_misses: u64,
    pub source_cache_waits: u64,
    pub archive_opens: u64,
    pub archive_extractions: u64,
    pub archive_bytes: u64,
    pub metadata_queries: u64,
    pub thumbnail_cache_reads: u64,
    pub thumbnail_cache_bytes: u64,
    pub thumbnail_cache_writes: u64,
    pub thumbnail_temp_reads: u64,
    pub thumbnail_temp_bytes: u64,
    pub settings_saves: u64,
    pub settings_bytes: u64,
    pub preload_cancellations: u64,
}

pub(crate) fn snapshot() -> Snapshot {
    Snapshot {
        source_opens: SOURCE_OPENS.load(Ordering::Relaxed),
        header_probes: HEADER_PROBES.load(Ordering::Relaxed),
        source_reads: SOURCE_READS.load(Ordering::Relaxed),
        source_bytes: SOURCE_BYTES.load(Ordering::Relaxed),
        source_cache_hits: SOURCE_CACHE_HITS.load(Ordering::Relaxed),
        source_cache_misses: SOURCE_CACHE_MISSES.load(Ordering::Relaxed),
        source_cache_waits: SOURCE_CACHE_WAITS.load(Ordering::Relaxed),
        archive_opens: ARCHIVE_OPENS.load(Ordering::Relaxed),
        archive_extractions: ARCHIVE_EXTRACTS.load(Ordering::Relaxed),
        archive_bytes: ARCHIVE_BYTES.load(Ordering::Relaxed),
        metadata_queries: METADATA_QUERIES.load(Ordering::Relaxed),
        thumbnail_cache_reads: THUMBNAIL_CACHE_READS.load(Ordering::Relaxed),
        thumbnail_cache_bytes: THUMBNAIL_CACHE_BYTES.load(Ordering::Relaxed),
        thumbnail_cache_writes: THUMBNAIL_CACHE_WRITES.load(Ordering::Relaxed),
        thumbnail_temp_reads: THUMBNAIL_TEMP_READS.load(Ordering::Relaxed),
        thumbnail_temp_bytes: THUMBNAIL_TEMP_BYTES.load(Ordering::Relaxed),
        settings_saves: SETTINGS_SAVES.load(Ordering::Relaxed),
        settings_bytes: SETTINGS_BYTES.load(Ordering::Relaxed),
        preload_cancellations: PRELOAD_CANCELLATIONS.load(Ordering::Relaxed),
    }
}

/// Reset the aggregate counters without changing whether instrumentation is enabled.
pub(crate) fn reset_counters() {
    SOURCE_OPENS.store(0, Ordering::Relaxed);
    HEADER_PROBES.store(0, Ordering::Relaxed);
    SOURCE_READS.store(0, Ordering::Relaxed);
    SOURCE_CACHE_HITS.store(0, Ordering::Relaxed);
    SOURCE_CACHE_MISSES.store(0, Ordering::Relaxed);
    SOURCE_CACHE_WAITS.store(0, Ordering::Relaxed);
    SOURCE_BYTES.store(0, Ordering::Relaxed);
    ARCHIVE_OPENS.store(0, Ordering::Relaxed);
    ARCHIVE_EXTRACTS.store(0, Ordering::Relaxed);
    ARCHIVE_BYTES.store(0, Ordering::Relaxed);
    METADATA_QUERIES.store(0, Ordering::Relaxed);
    THUMBNAIL_CACHE_READS.store(0, Ordering::Relaxed);
    THUMBNAIL_CACHE_BYTES.store(0, Ordering::Relaxed);
    THUMBNAIL_CACHE_WRITES.store(0, Ordering::Relaxed);
    THUMBNAIL_TEMP_READS.store(0, Ordering::Relaxed);
    THUMBNAIL_TEMP_BYTES.store(0, Ordering::Relaxed);
    SETTINGS_SAVES.store(0, Ordering::Relaxed);
    SETTINGS_BYTES.store(0, Ordering::Relaxed);
    PRELOAD_CANCELLATIONS.store(0, Ordering::Relaxed);
}

#[inline]
pub(crate) fn source_open() {
    if enabled() {
        SOURCE_OPENS.fetch_add(1, Ordering::Relaxed);
    }
}

#[inline]
pub(crate) fn header_probe() {
    if enabled() {
        HEADER_PROBES.fetch_add(1, Ordering::Relaxed);
    }
}

#[inline]
pub(crate) fn source_cache_hit() {
    if enabled() {
        SOURCE_CACHE_HITS.fetch_add(1, Ordering::Relaxed);
    }
}

#[inline]
pub(crate) fn source_cache_miss() {
    if enabled() {
        SOURCE_CACHE_MISSES.fetch_add(1, Ordering::Relaxed);
    }
}

#[inline]
pub(crate) fn source_cache_wait() {
    if enabled() {
        SOURCE_CACHE_WAITS.fetch_add(1, Ordering::Relaxed);
    }
}

#[inline]
pub(crate) fn source_read(bytes: usize) {
    if enabled() {
        SOURCE_READS.fetch_add(1, Ordering::Relaxed);
        SOURCE_BYTES.fetch_add(bytes as u64, Ordering::Relaxed);
    }
}

#[inline]
pub(crate) fn archive_open() {
    if enabled() {
        ARCHIVE_OPENS.fetch_add(1, Ordering::Relaxed);
    }
}

#[inline]
pub(crate) fn archive_extraction(bytes: usize) {
    if enabled() {
        ARCHIVE_EXTRACTS.fetch_add(1, Ordering::Relaxed);
        ARCHIVE_BYTES.fetch_add(bytes as u64, Ordering::Relaxed);
    }
}

#[inline]
pub(crate) fn metadata_query() {
    if enabled() {
        METADATA_QUERIES.fetch_add(1, Ordering::Relaxed);
    }
}

#[cfg(target_os = "linux")]
#[inline]
pub(crate) fn thumbnail_cache_read(bytes: usize) {
    if enabled() {
        THUMBNAIL_CACHE_READS.fetch_add(1, Ordering::Relaxed);
        THUMBNAIL_CACHE_BYTES.fetch_add(bytes as u64, Ordering::Relaxed);
    }
}

#[cfg(target_os = "linux")]
#[inline]
pub(crate) fn thumbnail_temp_read(bytes: usize) {
    if enabled() {
        THUMBNAIL_TEMP_READS.fetch_add(1, Ordering::Relaxed);
        THUMBNAIL_TEMP_BYTES.fetch_add(bytes as u64, Ordering::Relaxed);
    }
}

#[cfg(target_os = "linux")]
#[inline]
pub(crate) fn thumbnail_cache_write() {
    if enabled() {
        THUMBNAIL_CACHE_WRITES.fetch_add(1, Ordering::Relaxed);
    }
}

#[inline]
pub(crate) fn settings_save(bytes: usize) {
    if enabled() {
        SETTINGS_SAVES.fetch_add(1, Ordering::Relaxed);
        SETTINGS_BYTES.fetch_add(bytes as u64, Ordering::Relaxed);
    }
}

#[inline]
pub(crate) fn preload_cancelled() {
    if enabled() {
        PRELOAD_CANCELLATIONS.fetch_add(1, Ordering::Relaxed);
    }
}

pub(crate) fn report() {
    if !enabled() {
        return;
    }
    eprintln!(
        "[Jpeg-Viewer I/O] source_opens={} header_probes={} source_reads={} source_bytes={} source_cache_hits={} source_cache_misses={} source_cache_waits={} archive_opens={} archive_extractions={} archive_bytes={} metadata_queries={} thumbnail_cache_reads={} thumbnail_cache_bytes={} thumbnail_cache_writes={} thumbnail_temp_reads={} thumbnail_temp_bytes={} settings_saves={} settings_bytes={} preload_cancellations={}",
        SOURCE_OPENS.load(Ordering::Relaxed),
        HEADER_PROBES.load(Ordering::Relaxed),
        SOURCE_READS.load(Ordering::Relaxed),
        SOURCE_BYTES.load(Ordering::Relaxed),
        SOURCE_CACHE_HITS.load(Ordering::Relaxed),
        SOURCE_CACHE_MISSES.load(Ordering::Relaxed),
        SOURCE_CACHE_WAITS.load(Ordering::Relaxed),
        ARCHIVE_OPENS.load(Ordering::Relaxed),
        ARCHIVE_EXTRACTS.load(Ordering::Relaxed),
        ARCHIVE_BYTES.load(Ordering::Relaxed),
        METADATA_QUERIES.load(Ordering::Relaxed),
        THUMBNAIL_CACHE_READS.load(Ordering::Relaxed),
        THUMBNAIL_CACHE_BYTES.load(Ordering::Relaxed),
        THUMBNAIL_CACHE_WRITES.load(Ordering::Relaxed),
        THUMBNAIL_TEMP_READS.load(Ordering::Relaxed),
        THUMBNAIL_TEMP_BYTES.load(Ordering::Relaxed),
        SETTINGS_SAVES.load(Ordering::Relaxed),
        SETTINGS_BYTES.load(Ordering::Relaxed),
        PRELOAD_CANCELLATIONS.load(Ordering::Relaxed),
    );
}
