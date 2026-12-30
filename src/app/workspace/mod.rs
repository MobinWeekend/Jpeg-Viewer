//! Workspace state and the browser-style Viewer, Home, Masonry, and Compare surfaces.
//!
//! The original ViewerApp remains the renderer/decoder for the primary image viewer.
//! This module owns workspace data and delegates each substantial workflow to a
//! focused child module so tab management, browsing, file operations, and comparison
//! behavior can be maintained independently.

use crate::app::types::LoadedImage;
use crate::app::virtual_texture::VirtualTexture;
use crate::imaging::entry::ImageEntry;
use eframe::egui;
use std::collections::{HashMap, HashSet};
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::Receiver;

const WELCOME_RECENT_LIMIT: usize = 8;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum WorkspaceTabKind {
    Viewer,
    Image,
    Masonry,
    Compare,
    Welcome,
    Map,
}

impl WorkspaceTabKind {
    /// Masonry, Compare and Map fill the central view and have no image navigation.
    pub(crate) fn is_collection_surface(self) -> bool {
        matches!(self, Self::Masonry | Self::Compare | Self::Map)
    }

    /// Glyph shown before the tab title. Masonry paints its own icon.
    pub(crate) fn glyph(self, viewer: &'static str) -> &'static str {
        match self {
            Self::Viewer => viewer,
            Self::Image => "▧",
            Self::Masonry => "",
            Self::Compare => "⇄",
            Self::Welcome => "⌂",
            Self::Map => "⌖",
        }
    }
}

pub(crate) struct MasonryGroupLayoutCache {
    pub fingerprint: u64,
    pub local_tile_rects: Arc<Vec<egui::Rect>>,
    /// Entry indices grouped by column and ordered from top to bottom. This
    /// makes viewport lookup logarithmic instead of walking every off-screen card.
    pub column_indices: Arc<Vec<Vec<usize>>>,
    pub content_height: f32,
}

pub(crate) struct MasonryGroupsCache {
    pub fingerprint: u64,
    /// Filtered/grouped source indices. Keeping indices instead of borrowed
    /// entries lets the immediate-mode renderer reuse this across frames.
    pub groups: Arc<Vec<(String, Vec<usize>)>>,
}

pub(crate) struct WorkspaceTab {
    pub id: u64,
    pub title: String,
    pub kind: WorkspaceTabKind,
    /// Viewer/Image tabs store their collection snapshot here. Masonry and
    /// Compare tabs store their own entries here.
    pub entries: Vec<ImageEntry>,
    pub current_index: usize,
    pub directory: Option<PathBuf>,
    pub folder_masonry: bool,
    /// Explicit filesystem roots used to rebuild a directory-backed collection after
    /// visibility changes. On Viewer tabs this records the collection's origin; local
    /// Masonry copies it. Explicit selections, playlists, Queue and Favorites stay exact lists.
    pub masonry_source_directories: Vec<PathBuf>,
    /// Whether the source roots were opened recursively.
    pub masonry_source_recursive: bool,
    pub zoom: f32,
    pub pan: egui::Vec2,
    pub fit_to_window: bool,
    pub zoom_used: bool,

    // Masonry state.
    pub recursive: bool,
    pub selection_mode: bool,
    pub selected: HashSet<String>,
    pub search: String,
    /// Stable built-in or exclusion-header identifiers selected in the Masonry tag filter.
    pub masonry_tag_filters: Vec<String>,
    pub extension_filter: String,
    /// A right-click highlight is visual context only; it is not part of the
    /// multi-selection set and does not activate selection mode.
    pub context_highlight: Option<String>,
    /// Entry to reveal after the next Masonry layout has enough dimensions to
    /// produce stable tile geometry. This is transient and is not session state.
    pub masonry_focus_entry_id: Option<String>,
    /// Persistent visual emphasis for the image that was active when Masonry
    /// opened. Kept separate from the short-lived right-click context highlight.
    pub masonry_focus_highlight_id: Option<String>,
    /// Folder groups the user has collapsed in this Masonry workspace.
    pub collapsed_folders: HashSet<String>,
    /// Preferred Masonry tile width in logical points; columns are auto-filled.
    pub masonry_tile_size: f32,
    /// Image aspect ratios retained independently of thumbnail texture residency.
    /// LRU eviction must never change a tile's dimensions or Masonry column layout.
    pub masonry_aspect_ratios: HashMap<String, f32>,
    /// Original pixel dimensions discovered in the fast metadata-first pass.
    /// Kept separately from thumbnail texture residency and aspect ratios.
    pub masonry_dimensions: HashMap<String, (u32, u32)>,
    /// Collection revision whose fast-dimension pass has completed for every
    /// entry. Masonry can render each completed 32-entry prefix before this is set.
    pub masonry_dimensions_prepared_revision: Option<u64>,
    /// Revision whose dimensions are being revealed progressively in Masonry.
    pub masonry_dimensions_progress_revision: Option<u64>,
    /// Number of leading source entries whose 32-entry dimension batch is ready.
    /// Rendering is limited to this prefix so chunks appear in collection order.
    pub masonry_dimensions_ready_count: usize,
    /// End index of the currently running 32-entry dimension batch.
    pub masonry_dimensions_scan_chunk_end: Option<usize>,
    /// Revision currently being scanned for fast source dimensions.
    pub masonry_dimensions_scan_pending_revision: Option<u64>,
    /// Cancellation for a superseded collection dimension batch.
    pub masonry_dimensions_scan_cancellation: Option<Arc<AtomicBool>>,
    /// Background header/EXIF scan for the currently active 32-entry prefix.
    pub masonry_dimensions_scan_receiver:
        Option<Receiver<Vec<(String, String, Option<(u32, u32)>)>>>,
    /// Per-folder geometry retained between frames. Fingerprints include the
    /// entry order, aspect ratios, viewport width, and tile settings.
    pub masonry_layout_cache: HashMap<String, MasonryGroupLayoutCache>,
    /// Filtered/grouped entries retained between frames so scrolling does not
    /// lowercase names, walk folder paths, or rebuild group vectors each frame.
    pub masonry_groups_cache: Option<MasonryGroupsCache>,
    /// Unique extensions present in the current Masonry collection. Cached
    /// separately from text filtering so typing in the filename search does not
    /// rescan every entry just to rebuild the format dropdown.
    pub masonry_available_extensions: Option<Vec<String>>,
    /// Incremented whenever the Masonry source order or aspect ratios change.
    pub masonry_layout_revision: u64,
    /// Incremented only when the filtered/grouped source-index list can change.
    pub masonry_groups_revision: u64,

    // Compare state. Anchor coordinates are normalized image coordinates.
    pub anchors: Vec<Option<[f32; 2]>>,
    pub anchors_second: Vec<Option<[f32; 2]>>,
    pub offsets: Vec<[f32; 2]>,
    /// Pane currently awaiting anchor placement.
    pub anchor_editing: Option<usize>,
    /// 0 = first anchor, 1 = second anchor.
    pub anchor_editing_point: usize,
    /// Normalized image coordinate captured by a pane right-click. This lets
    /// the context menu assign an anchor at the exact pointer location.
    pub anchor_context_position: Option<(usize, [f32; 2])>,
    pub show_anchors: bool,
    pub sync_pan: bool,
    pub sync_zoom: bool,
    pub sync_navigation: bool,
    pub pane_zoom: Vec<f32>,
    /// Per-pane clockwise image rotation in radians, used to align corresponding anchors.
    pub pane_rotation: Vec<f32>,
    /// Whether each pane participates as a target in synchronized pan/zoom.
    pub pane_sync: Vec<bool>,
    /// Per-pane width/height factors; 1.0 means the adaptive default size.
    pub pane_size: Vec<[f32; 2]>,
    /// Legacy saved column count retained for old session files.
    pub compare_columns: usize,
    /// Compare panes are arranged either as side-by-side columns or full-width rows.
    pub compare_rows: bool,
    /// Additional explicit empty comparison panes beyond the two default panes.
    /// The renderer always keeps at least two panes even when this is zero.
    pub compare_empty_panes: usize,
}

impl WorkspaceTab {
    /// Set the known filesystem origin for a Viewer or local Masonry collection.
    /// Empty roots mean the collection is an explicit selection and must not grow
    /// to include neighboring files.
    pub(crate) fn set_masonry_source_directories(
        &mut self,
        mut directories: Vec<PathBuf>,
        recursive: bool,
    ) {
        directories.sort();
        directories.dedup();
        self.masonry_source_directories = directories;
        self.masonry_source_recursive = recursive && !self.masonry_source_directories.is_empty();
    }

    /// Folder Masonry has a known, explicit source even when it contains no images.
    pub(crate) fn refresh_masonry_source_directories(&mut self) {
        if self.folder_masonry {
            self.set_masonry_source_directories(
                self.directory.iter().cloned().collect(),
                self.recursive,
            );
        }
    }

    pub(crate) fn invalidate_masonry_layout(&mut self) {
        self.masonry_layout_revision = self.masonry_layout_revision.wrapping_add(1);
        self.masonry_groups_revision = self.masonry_groups_revision.wrapping_add(1);
        self.masonry_layout_cache.clear();
        self.masonry_groups_cache = None;
        self.masonry_available_extensions = None;
    }

    /// Invalidate only tile geometry when a visible source's dimensions change.
    /// Folder grouping and text filtering remain valid and should stay cached.
    pub(crate) fn invalidate_masonry_geometry(&mut self) {
        self.masonry_layout_revision = self.masonry_layout_revision.wrapping_add(1);
        self.masonry_layout_cache.clear();
    }

    fn viewer() -> Self {
        Self {
            id: 1,
            title: "Viewer".to_owned(),
            kind: WorkspaceTabKind::Viewer,
            entries: Vec::new(),
            current_index: 0,
            directory: None,
            folder_masonry: false,
            masonry_source_directories: Vec::new(),
            masonry_source_recursive: false,
            zoom: 1.0,
            pan: egui::Vec2::ZERO,
            fit_to_window: true,
            zoom_used: false,
            recursive: false,
            selection_mode: false,
            selected: HashSet::new(),
            search: String::new(),
            masonry_tag_filters: Vec::new(),
            extension_filter: String::new(),
            context_highlight: None,
            masonry_focus_entry_id: None,
            masonry_focus_highlight_id: None,
            collapsed_folders: HashSet::new(),
            masonry_tile_size: 220.0,
            masonry_aspect_ratios: HashMap::new(),
            masonry_dimensions: HashMap::new(),
            masonry_dimensions_prepared_revision: None,
            masonry_dimensions_progress_revision: None,
            masonry_dimensions_ready_count: 0,
            masonry_dimensions_scan_chunk_end: None,
            masonry_dimensions_scan_pending_revision: None,
            masonry_dimensions_scan_cancellation: None,
            masonry_dimensions_scan_receiver: None,
            masonry_layout_cache: HashMap::new(),
            masonry_groups_cache: None,
            masonry_available_extensions: None,
            masonry_layout_revision: 0,
            masonry_groups_revision: 0,
            anchors: Vec::new(),
            anchors_second: Vec::new(),
            offsets: Vec::new(),
            anchor_editing: None,
            anchor_editing_point: 0,
            anchor_context_position: None,
            show_anchors: true,
            sync_pan: true,
            sync_zoom: true,
            sync_navigation: false,
            pane_zoom: Vec::new(),
            pane_rotation: Vec::new(),
            pane_sync: Vec::new(),
            pane_size: Vec::new(),
            compare_columns: 0,
            compare_rows: false,
            compare_empty_panes: 0,
        }
    }

    fn new(id: u64, title: String, kind: WorkspaceTabKind) -> Self {
        let mut tab = Self::viewer();
        tab.id = id;
        tab.title = title;
        tab.kind = kind;
        tab
    }
}

#[cfg(test)]
mod masonry_source_directory_tests {
    use super::{WorkspaceTab, WorkspaceTabKind};
    use std::path::PathBuf;

    #[test]
    fn source_roots_are_sorted_and_deduplicated() {
        let mut tab = WorkspaceTab::new(2, "Masonry".into(), WorkspaceTabKind::Masonry);
        tab.set_masonry_source_directories(
            vec![
                PathBuf::from("photos/trips"),
                PathBuf::from("photos"),
                PathBuf::from("photos/trips"),
            ],
            true,
        );

        assert_eq!(
            tab.masonry_source_directories,
            vec![PathBuf::from("photos"), PathBuf::from("photos/trips")]
        );
        assert!(tab.masonry_source_recursive);
    }

    #[test]
    fn an_explicit_selection_has_no_rebuild_roots() {
        let mut tab = WorkspaceTab::new(2, "Masonry".into(), WorkspaceTabKind::Masonry);
        tab.set_masonry_source_directories(Vec::new(), true);
        assert!(tab.masonry_source_directories.is_empty());
        assert!(!tab.masonry_source_recursive);
    }

    #[test]
    fn folder_masonry_uses_only_its_selected_root_and_recursive_setting() {
        let mut tab = WorkspaceTab::new(2, "Masonry".into(), WorkspaceTabKind::Masonry);
        tab.directory = Some(PathBuf::from("photos"));
        tab.folder_masonry = true;
        tab.recursive = true;
        tab.refresh_masonry_source_directories();

        assert_eq!(
            tab.masonry_source_directories,
            vec![PathBuf::from("photos")]
        );
        assert!(tab.masonry_source_recursive);
    }
}

pub(crate) struct WorkspaceManager {
    pub tabs: Vec<WorkspaceTab>,
    pub active_index: usize,
    pub next_id: u64,
    pub last_image_tab_id: Option<u64>,
    /// Workspace to return to after leaving the singleton Masonry view.
    pub masonry_return_tab_id: Option<u64>,
    /// Existing comparison workspace awaiting additional entries from Masonry.
    pending_compare_target_id: Option<u64>,
    pub delete_confirmation: Option<(u64, Vec<ImageEntry>, usize)>,
    pending_file_operation: Option<PendingFileOperation>,
    pub(crate) batch_convert_dialog: Option<BatchConvertDialog>,
    pub(crate) batch_rename_dialog: Option<BatchRenameDialog>,
    pub session_checked: bool,
    pub session_prompt: bool,
    pub pending_session: Option<RestorableSession>,
    /// Preserve the startup preference captured before the asynchronous read began.
    pub session_restore_requires_confirmation: bool,
    /// One-shot result channel for asynchronous session loading/preparation.
    pub session_restore_receiver: Option<Receiver<SessionRestoreMessage>>,
    /// Cancellation shared with the currently running startup restore worker.
    pub session_restore_cancellation: Option<Arc<AtomicBool>>,
    /// Tab currently being dragged in the browser-style workspace strip.
    dragging_tab_id: Option<u64>,
    /// Full-resolution comparison images rendered through the same tiled texture system as the main viewer.
    compare_images: HashMap<String, VirtualTexture>,
    compare_pending: HashSet<String>,
    compare_failed: HashSet<String>,
    compare_receivers: Vec<Receiver<(String, Result<VirtualTexture, String>)>>,
    /// Recently opened folders, saved queue lists, and archives displayed on Home pages.
    pub(crate) welcome_recent: Vec<PathBuf>,
    /// User-pinned images, folders, and .jvq playlists displayed on Home pages.
    pub(crate) welcome_pinned: Vec<PathBuf>,
    /// Resolved Masonry entries for Home card previews, cached to avoid rescanning
    /// folders, archives, and queue lists on every immediate-mode UI frame.
    pub(crate) welcome_thumbnail_sources: HashMap<PathBuf, Option<ImageEntry>>,
    /// Directory/file kind detected alongside preview discovery on a worker.
    pub(crate) welcome_path_is_directory: HashMap<PathBuf, bool>,
    /// Prevent duplicate Home preview scans while their background jobs run.
    pub(crate) welcome_preview_pending: HashSet<PathBuf>,
    welcome_data_loaded: bool,
    welcome_data_pending: bool,
    /// Let the first Home frame reach the platform before starting its worker pool.
    pub(crate) welcome_first_frame_rendered: bool,
    welcome_data_receiver: Option<Receiver<(Vec<PathBuf>, Vec<PathBuf>, bool)>>,
    /// The Home surface is shown inside the primary Viewer workspace, never as a tab.
    pub(crate) home_page_visible: bool,
}

impl Default for WorkspaceManager {
    fn default() -> Self {
        Self {
            tabs: vec![WorkspaceTab::viewer()],
            active_index: 0,
            next_id: 2,
            last_image_tab_id: None,
            masonry_return_tab_id: None,
            pending_compare_target_id: None,
            delete_confirmation: None,
            pending_file_operation: None,
            batch_convert_dialog: None,
            batch_rename_dialog: None,
            session_checked: false,
            session_prompt: false,
            pending_session: None,
            session_restore_requires_confirmation: false,
            session_restore_receiver: None,
            session_restore_cancellation: None,
            dragging_tab_id: None,
            compare_images: HashMap::new(),
            compare_pending: HashSet::new(),
            compare_failed: HashSet::new(),
            compare_receivers: Vec::new(),
            welcome_recent: Vec::new(),
            welcome_pinned: Vec::new(),
            welcome_thumbnail_sources: HashMap::new(),
            welcome_path_is_directory: HashMap::new(),
            welcome_preview_pending: HashSet::new(),
            welcome_data_loaded: false,
            welcome_data_pending: false,
            welcome_first_frame_rendered: false,
            welcome_data_receiver: None,
            home_page_visible: true,
        }
    }
}

impl WorkspaceManager {
    pub fn active_kind(&self) -> WorkspaceTabKind {
        self.tabs
            .get(self.active_index)
            .map(|tab| tab.kind)
            .unwrap_or(WorkspaceTabKind::Viewer)
    }

    pub fn should_preload(&self) -> bool {
        matches!(
            self.active_kind(),
            WorkspaceTabKind::Viewer | WorkspaceTabKind::Image
        )
    }

    pub(crate) fn active_tab(&self) -> Option<&WorkspaceTab> {
        self.tabs.get(self.active_index)
    }

    pub(crate) fn active_tab_mut(&mut self) -> Option<&mut WorkspaceTab> {
        self.tabs.get_mut(self.active_index)
    }

    /// Cancel any in-progress tab-strip drag before starting a global window gesture.
    pub(crate) fn cancel_tab_drag(&mut self) {
        self.dragging_tab_id = None;
    }

    fn allocate_id(&mut self) -> u64 {
        let id = self.next_id;
        self.next_id = self.next_id.wrapping_add(1).max(2);
        id
    }

    pub(crate) fn active_tab_title(&self) -> Option<&str> {
        self.active_tab().map(|tab| tab.title.as_str())
    }
}
pub(crate) type RestorableSession = (Vec<WorkspaceTab>, u64, u64, Option<u64>);

pub(crate) enum SessionRestoreMessage {
    Loaded(Option<RestorableSession>),
    Prepared(RestorableSession),
}

struct PendingFileOperation {
    entries: Vec<ImageEntry>,
    destination: PathBuf,
    move_files: bool,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ConflictResolution {
    Replace,
    Skip,
    KeepBoth,
    Cancel,
}

/// Actions emitted by Masonry cards, context menus, and selection controls.
#[derive(Clone)]
enum MasonryAction {
    Open(ImageEntry),
    OpenNewTab(ImageEntry),
    Share(Vec<ImageEntry>),
    ShareSelected,
    PrintEntries(Vec<ImageEntry>),
    BatchConvert(Vec<ImageEntry>),
    ToggleSelection(String),
    CompareEntries(Vec<ImageEntry>),
    CopyEntries(Vec<ImageEntry>),
    MoveEntries(Vec<ImageEntry>),
    DeleteEntries(Vec<ImageEntry>),
    AddToQueue(Vec<PathBuf>),
    AddToFavorites(Vec<PathBuf>),
    RemoveFromFavorites(Vec<PathBuf>),
    Rename(Vec<ImageEntry>),
    RenameSelected,
    Reveal(PathBuf),
    OpenWith(PathBuf),
    OpenArchive(PathBuf),
    CopyText(String),
    ViewSelected,
    Print,
    Compare,
    Copy,
    Move,
    Delete,
}

// Workspace lifecycle and tab navigation.
mod core;
mod new_tab;
mod session;
mod tabs;

// Masonry presentation and actions.
mod batch_convert;
mod batch_rename;
pub(crate) use batch_convert::BatchConvertDialog;
pub(crate) use batch_rename::{BatchRenameDialog, rename_all};
mod file_operations;
pub(crate) mod masonry;
mod masonry_actions;
mod masonry_group;
mod masonry_prefetch;
mod masonry_search;
mod relist;
pub(crate) mod tag_index;
pub(crate) mod visibility_menu;

// Compare rendering and shared entry/file helpers.
mod compare;
mod compare_menu;
mod compare_tools;
mod entry_context;
mod helpers;

/// Read an entry as bytes for OS share targets, extracting archive members when needed.
pub(crate) fn read_archive_entry_for_share(
    entry: &ImageEntry,
) -> Result<std::sync::Arc<Vec<u8>>, String> {
    helpers::read_archive_entry(entry)
}
