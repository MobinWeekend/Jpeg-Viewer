//! Opt-in OS notification watchers for selected external theme files.
//!
//! The worker threads block on native directory-change facilities. They do not
//! poll file metadata or parse theme data. Metadata is inspected only after an
//! operating-system event, then a short quiet period coalesces editor save bursts.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant, SystemTime};

const WATCH_WAIT: Duration = Duration::from_millis(100);
const RELOAD_QUIET_PERIOD: Duration = Duration::from_millis(350);

#[derive(Debug)]
pub(crate) enum ThemeWatchEvent {
    Changed(PathBuf),
    Failed(PathBuf, String),
}

struct ThemeFileWatch {
    stop: Arc<AtomicBool>,
    running: Arc<AtomicBool>,
    worker: Option<JoinHandle<()>>,
}

impl ThemeFileWatch {
    fn is_running(&self) -> bool {
        self.running.load(Ordering::Acquire)
    }
}

struct WorkerStatus(Arc<AtomicBool>);

impl Drop for WorkerStatus {
    fn drop(&mut self) {
        self.0.store(false, Ordering::Release);
    }
}

impl Drop for ThemeFileWatch {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        if let Some(worker) = self.worker.take() {
            // Native waits have a bounded timeout, so shutdown does not wait on
            // a filesystem operation or leave a detached worker behind.
            let _ = worker.join();
        }
    }
}

/// Owns the watchers for the active Light/Dark theme files and receives only
/// debounced OS change notifications. Bundled/embedded themes are never watched.
pub(crate) struct ThemeAutoReload {
    enabled: bool,
    watched_paths: Vec<PathBuf>,
    watchers: Vec<ThemeFileWatch>,
    sender: Sender<ThemeWatchEvent>,
    receiver: Receiver<ThemeWatchEvent>,
}

impl Default for ThemeAutoReload {
    fn default() -> Self {
        let (sender, receiver) = mpsc::channel();
        Self {
            enabled: false,
            watched_paths: Vec::new(),
            watchers: Vec::new(),
            sender,
            receiver,
        }
    }
}

impl ThemeAutoReload {
    /// Replace the watcher set. Duplicate Light/Dark paths are collapsed, and
    /// unchanged healthy watcher sets are retained instead of being restarted.
    pub(crate) fn configure(
        &mut self,
        enabled: bool,
        paths: impl IntoIterator<Item = PathBuf>,
        ctx: &egui::Context,
    ) -> Vec<String> {
        let mut canonical_paths = Vec::new();
        let mut errors = Vec::new();

        if enabled {
            for path in paths {
                match fs::canonicalize(&path) {
                    Ok(canonical) if canonical.is_file() => canonical_paths.push(canonical),
                    Ok(canonical) => errors.push(format!(
                        "Cannot watch theme '{}': it is not a regular file.",
                        canonical.display()
                    )),
                    Err(error) => {
                        errors.push(format!("Cannot watch theme '{}': {error}", path.display()))
                    }
                }
            }
        }
        canonical_paths.sort();
        canonical_paths.dedup();

        if !enabled {
            self.stop_all();
            self.enabled = false;
            self.watched_paths.clear();
            return errors;
        }

        if self.enabled
            && self.watched_paths == canonical_paths
            && self.watchers.len() == canonical_paths.len()
            && self.watchers.iter().all(ThemeFileWatch::is_running)
        {
            return errors;
        }

        self.stop_all();
        self.enabled = true;
        self.watched_paths = canonical_paths.clone();

        for path in canonical_paths {
            match start_file_watch(path.clone(), ctx.clone(), self.sender.clone()) {
                Ok(watcher) => self.watchers.push(watcher),
                Err(error) => errors.push(format!(
                    "Automatic reload could not watch '{}': {error}",
                    path.display()
                )),
            }
        }
        errors
    }

    pub(crate) fn watched_count(&self) -> usize {
        self.watchers.len()
    }

    pub(crate) fn drain_events(&mut self) -> Vec<ThemeWatchEvent> {
        self.receiver.try_iter().collect()
    }

    fn stop_all(&mut self) {
        self.watchers.clear();
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct FileSignature {
    len: u64,
    modified: Option<SystemTime>,
    #[cfg(unix)]
    device: u64,
    #[cfg(unix)]
    inode: u64,
    #[cfg(unix)]
    change_seconds: i64,
    #[cfg(unix)]
    change_nanoseconds: i64,
    #[cfg(windows)]
    created: Option<SystemTime>,
}

fn file_signature(path: &Path) -> Option<FileSignature> {
    let metadata = fs::metadata(path).ok()?;
    if !metadata.is_file() {
        return None;
    }
    #[cfg(unix)]
    use std::os::unix::fs::MetadataExt;

    Some(FileSignature {
        len: metadata.len(),
        modified: metadata.modified().ok(),
        #[cfg(unix)]
        device: metadata.dev(),
        #[cfg(unix)]
        inode: metadata.ino(),
        #[cfg(unix)]
        change_seconds: metadata.ctime(),
        #[cfg(unix)]
        change_nanoseconds: metadata.ctime_nsec(),
        #[cfg(windows)]
        created: metadata.created().ok(),
    })
}

fn start_file_watch(
    target: PathBuf,
    ctx: egui::Context,
    sender: Sender<ThemeWatchEvent>,
) -> Result<ThemeFileWatch, String> {
    let parent = target
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .ok_or_else(|| "theme path has no parent directory".to_owned())?
        .to_path_buf();
    let file_name = target
        .file_name()
        .ok_or_else(|| "theme path has no file name".to_owned())?
        .to_os_string();
    #[cfg(not(target_os = "linux"))]
    let _ = &file_name;
    let stop = Arc::new(AtomicBool::new(false));
    let running = Arc::new(AtomicBool::new(true));

    #[cfg(target_os = "linux")]
    let worker = platform::start_linux(
        target.clone(),
        parent,
        file_name,
        Arc::clone(&stop),
        Arc::clone(&running),
        ctx,
        sender,
    )?;

    #[cfg(target_os = "windows")]
    let worker = platform::start_windows(
        target.clone(),
        parent,
        Arc::clone(&stop),
        Arc::clone(&running),
        ctx,
        sender,
    )?;

    #[cfg(target_os = "macos")]
    let worker = platform::start_macos(
        target.clone(),
        parent,
        Arc::clone(&stop),
        Arc::clone(&running),
        ctx,
        sender,
    )?;

    #[cfg(not(any(target_os = "linux", target_os = "windows", target_os = "macos")))]
    let worker = {
        let _ = (target, parent, file_name, stop, running, ctx, sender);
        return Err(
            "this platform does not have a theme directory notification backend".to_owned(),
        );
    };

    Ok(ThemeFileWatch {
        stop,
        running,
        worker: Some(worker),
    })
}

fn spawn_debounced_worker<W>(
    target: PathBuf,
    stop: Arc<AtomicBool>,
    running: Arc<AtomicBool>,
    ctx: egui::Context,
    sender: Sender<ThemeWatchEvent>,
    mut wait_for_event: W,
) -> Result<JoinHandle<()>, String>
where
    W: FnMut(Duration) -> Result<bool, String> + Send + 'static,
{
    thread::Builder::new()
        .name("jpeg-viewer-theme-watch".to_owned())
        .spawn(move || {
            let _worker_status = WorkerStatus(running);
            let mut last_signature = file_signature(&target);
            let mut last_event: Option<Instant> = None;

            while !stop.load(Ordering::Acquire) {
                match wait_for_event(WATCH_WAIT) {
                    Ok(true) => last_event = Some(Instant::now()),
                    Ok(false) => {}
                    Err(error) => {
                        let _ = sender.send(ThemeWatchEvent::Failed(target.clone(), error));
                        ctx.request_repaint();
                        break;
                    }
                }

                if last_event.is_some_and(|event| event.elapsed() >= RELOAD_QUIET_PERIOD) {
                    last_event = None;
                    let current_signature = file_signature(&target);
                    if current_signature != last_signature {
                        last_signature = current_signature;
                        let _ = sender.send(ThemeWatchEvent::Changed(target.clone()));
                        ctx.request_repaint();
                    }
                }
            }
        })
        .map_err(|error| format!("could not start watcher thread: {error}"))
}

#[cfg(target_os = "linux")]
mod platform {
    use super::*;
    use std::ffi::{CString, c_char};
    use std::os::unix::ffi::OsStrExt;

    const IN_NONBLOCK: i32 = 0o4000;
    const IN_CLOEXEC: i32 = 0o2000000;
    const IN_ATTRIB: u32 = 0x0000_0004;
    const IN_CLOSE_WRITE: u32 = 0x0000_0008;
    const IN_MOVED_FROM: u32 = 0x0000_0040;
    const IN_MOVED_TO: u32 = 0x0000_0080;
    const IN_CREATE: u32 = 0x0000_0100;
    const IN_DELETE: u32 = 0x0000_0200;
    const IN_DELETE_SELF: u32 = 0x0000_0400;
    const IN_MOVE_SELF: u32 = 0x0000_0800;
    const IN_Q_OVERFLOW: u32 = 0x0000_4000;
    const IN_IGNORED: u32 = 0x0000_8000;
    const POLLIN: i16 = 0x001;
    const POLLERR: i16 = 0x008;
    const POLLHUP: i16 = 0x010;

    #[repr(C)]
    struct PollFd {
        fd: i32,
        events: i16,
        revents: i16,
    }

    unsafe extern "C" {
        fn inotify_init1(flags: i32) -> i32;
        fn inotify_add_watch(fd: i32, path: *const c_char, mask: u32) -> i32;
        fn poll(fds: *mut PollFd, count: usize, timeout_ms: i32) -> i32;
        fn read(fd: i32, buffer: *mut std::ffi::c_void, count: usize) -> isize;
        fn close(fd: i32) -> i32;
    }

    struct InotifyWatcher {
        fd: i32,
        watch_descriptor: i32,
        file_name: Vec<u8>,
    }

    impl Drop for InotifyWatcher {
        fn drop(&mut self) {
            // SAFETY: this watcher uniquely owns the inotify file descriptor.
            unsafe { close(self.fd) };
        }
    }

    impl InotifyWatcher {
        fn open(parent: &Path, file_name: &Path) -> Result<Self, String> {
            let parent = CString::new(parent.as_os_str().as_bytes())
                .map_err(|_| "theme directory contains an invalid NUL byte".to_owned())?;
            // SAFETY: inotify_init1 takes constant flags and returns a new descriptor.
            let fd = unsafe { inotify_init1(IN_NONBLOCK | IN_CLOEXEC) };
            if fd < 0 {
                return Err(std::io::Error::last_os_error().to_string());
            }
            let mask = IN_ATTRIB
                | IN_CLOSE_WRITE
                | IN_MOVED_FROM
                | IN_MOVED_TO
                | IN_CREATE
                | IN_DELETE
                | IN_DELETE_SELF
                | IN_MOVE_SELF;
            // SAFETY: parent is a valid NUL-terminated path and fd is open.
            let watch_descriptor = unsafe { inotify_add_watch(fd, parent.as_ptr(), mask) };
            if watch_descriptor < 0 {
                let error = std::io::Error::last_os_error();
                // SAFETY: fd was created above and has not been closed.
                unsafe { close(fd) };
                return Err(error.to_string());
            }
            Ok(Self {
                fd,
                watch_descriptor,
                file_name: file_name.as_os_str().as_bytes().to_vec(),
            })
        }

        fn wait(&mut self, timeout: Duration) -> Result<bool, String> {
            let mut poll_fd = PollFd {
                fd: self.fd,
                events: POLLIN,
                revents: 0,
            };
            let timeout_ms = timeout.as_millis().min(i32::MAX as u128) as i32;
            // SAFETY: poll_fd is a valid one-element array for the duration of the call.
            let ready = unsafe { poll(&mut poll_fd, 1, timeout_ms) };
            if ready < 0 {
                let error = std::io::Error::last_os_error();
                if error.kind() == std::io::ErrorKind::Interrupted {
                    return Ok(false);
                }
                return Err(error.to_string());
            }
            if ready == 0 {
                return Ok(false);
            }
            if poll_fd.revents & (POLLERR | POLLHUP) != 0 {
                return Err("inotify directory watch was closed".to_owned());
            }
            if poll_fd.revents & POLLIN == 0 {
                return Ok(false);
            }

            let mut changed = false;
            let mut buffer = [0_u8; 8192];
            loop {
                // SAFETY: buffer is writable and fd is a valid nonblocking inotify descriptor.
                let bytes_read = unsafe {
                    read(self.fd, buffer.as_mut_ptr().cast(), buffer.len())
                };
                if bytes_read <= 0 {
                    break;
                }
                match parse_inotify_events(
                    &buffer[..bytes_read as usize],
                    self.watch_descriptor,
                    &self.file_name,
                ) {
                    Ok(relevant) => changed |= relevant,
                    Err(()) => {
                        return Err("the watched theme directory was moved or removed".to_owned());
                    }
                }
            }
            Ok(changed)
        }
    }

    fn parse_inotify_events(
        bytes: &[u8],
        watch_descriptor: i32,
        file_name: &[u8],
    ) -> Result<bool, ()> {
        let mut offset = 0_usize;
        while offset + 16 <= bytes.len() {
            let wd = i32::from_ne_bytes(bytes[offset..offset + 4].try_into().unwrap());
            let mask = u32::from_ne_bytes(bytes[offset + 4..offset + 8].try_into().unwrap());
            let name_len =
                u32::from_ne_bytes(bytes[offset + 12..offset + 16].try_into().unwrap()) as usize;
            let event_end = offset.saturating_add(16).saturating_add(name_len);
            if event_end > bytes.len() {
                break;
            }
            if mask & IN_Q_OVERFLOW != 0 {
                return Ok(true);
            }
            if wd == watch_descriptor {
                if mask & (IN_DELETE_SELF | IN_MOVE_SELF | IN_IGNORED) != 0 {
                    return Err(());
                }
                let name_field = &bytes[offset + 16..event_end];
                let name = name_field
                    .split(|byte| *byte == 0)
                    .next()
                    .unwrap_or_default();
                let target_event = mask
                    & (IN_ATTRIB
                        | IN_CLOSE_WRITE
                        | IN_MOVED_FROM
                        | IN_MOVED_TO
                        | IN_CREATE
                        | IN_DELETE)
                    != 0;
                if target_event && name == file_name {
                    return Ok(true);
                }
            }
            offset = event_end;
        }
        Ok(false)
    }

    pub(super) fn start_linux(
        target: PathBuf,
        parent: PathBuf,
        file_name: std::ffi::OsString,
        stop: Arc<AtomicBool>,
        running: Arc<AtomicBool>,
        ctx: egui::Context,
        sender: Sender<ThemeWatchEvent>,
    ) -> Result<JoinHandle<()>, String> {
        let mut watcher = InotifyWatcher::open(&parent, Path::new(&file_name))?;
        spawn_debounced_worker(target, stop, running, ctx, sender, move |timeout| {
            watcher.wait(timeout)
        })
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn ignores_changes_to_other_files_in_the_theme_directory() {
            let mut bytes = Vec::new();
            let name = b"other.txt\0";
            bytes.extend_from_slice(&7_i32.to_ne_bytes());
            bytes.extend_from_slice(&IN_CLOSE_WRITE.to_ne_bytes());
            bytes.extend_from_slice(&0_u32.to_ne_bytes());
            bytes.extend_from_slice(&(name.len() as u32).to_ne_bytes());
            bytes.extend_from_slice(name);
            while bytes.len() % 4 != 0 {
                bytes.push(0);
            }
            assert_eq!(parse_inotify_events(&bytes, 7, b"theme.toml"), Ok(false));
        }

        #[test]
        fn accepts_atomic_replace_event_for_theme_file() {
            let mut bytes = Vec::new();
            let name = b"theme.toml\0";
            bytes.extend_from_slice(&7_i32.to_ne_bytes());
            bytes.extend_from_slice(&IN_MOVED_TO.to_ne_bytes());
            bytes.extend_from_slice(&0_u32.to_ne_bytes());
            bytes.extend_from_slice(&(name.len() as u32).to_ne_bytes());
            bytes.extend_from_slice(name);
            while bytes.len() % 4 != 0 {
                bytes.push(0);
            }
            assert_eq!(parse_inotify_events(&bytes, 7, b"theme.toml"), Ok(true));
        }
    }
}

#[cfg(target_os = "windows")]
mod platform {
    use super::*;
    use std::ffi::c_void;
    use std::os::windows::ffi::OsStrExt;

    const FILE_NOTIFY_CHANGE_FILE_NAME: u32 = 0x0000_0001;
    const FILE_NOTIFY_CHANGE_SIZE: u32 = 0x0000_0008;
    const FILE_NOTIFY_CHANGE_LAST_WRITE: u32 = 0x0000_0010;
    const WAIT_OBJECT_0: u32 = 0;
    const WAIT_TIMEOUT: u32 = 258;
    const WAIT_FAILED: u32 = u32::MAX;

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn FindFirstChangeNotificationW(
            path: *const u16,
            watch_subtree: i32,
            filter: u32,
        ) -> *mut c_void;
        fn FindNextChangeNotification(handle: *mut c_void) -> i32;
        fn FindCloseChangeNotification(handle: *mut c_void) -> i32;
        fn WaitForSingleObject(handle: *mut c_void, milliseconds: u32) -> u32;
    }

    struct DirectoryChangeHandle(usize);

    impl Drop for DirectoryChangeHandle {
        fn drop(&mut self) {
            // SAFETY: the handle was returned by FindFirstChangeNotificationW.
            unsafe { FindCloseChangeNotification(self.0 as *mut c_void) };
        }
    }

    impl DirectoryChangeHandle {
        fn open(parent: &Path) -> Result<Self, String> {
            let path: Vec<u16> = parent.as_os_str().encode_wide().chain(Some(0)).collect();
            // SAFETY: path is a NUL-terminated UTF-16 directory path.
            let handle = unsafe {
                FindFirstChangeNotificationW(
                    path.as_ptr(),
                    0,
                    FILE_NOTIFY_CHANGE_FILE_NAME
                        | FILE_NOTIFY_CHANGE_SIZE
                        | FILE_NOTIFY_CHANGE_LAST_WRITE,
                )
            };
            if handle.is_null() || handle as isize == -1 {
                return Err(std::io::Error::last_os_error().to_string());
            }
            Ok(Self(handle as usize))
        }

        fn wait(&mut self, timeout: Duration) -> Result<bool, String> {
            let milliseconds = timeout.as_millis().min(u32::MAX as u128) as u32;
            // SAFETY: handle remains open until this watcher is dropped.
            let result = unsafe { WaitForSingleObject(self.0 as *mut c_void, milliseconds) };
            match result {
                WAIT_OBJECT_0 => {
                    // SAFETY: the notification handle is valid and must be re-armed after a signal.
                    let armed = unsafe { FindNextChangeNotification(self.0 as *mut c_void) };
                    if armed == 0 {
                        Err(std::io::Error::last_os_error().to_string())
                    } else {
                        Ok(true)
                    }
                }
                WAIT_TIMEOUT => Ok(false),
                WAIT_FAILED => Err(std::io::Error::last_os_error().to_string()),
                other => Err(format!("unexpected directory notification result {other}")),
            }
        }
    }

    pub(super) fn start_windows(
        target: PathBuf,
        parent: PathBuf,
        stop: Arc<AtomicBool>,
        running: Arc<AtomicBool>,
        ctx: egui::Context,
        sender: Sender<ThemeWatchEvent>,
    ) -> Result<JoinHandle<()>, String> {
        let mut watcher = DirectoryChangeHandle::open(&parent)?;
        // Windows' directory notification primitive reports any matching change
        // in the parent directory. The common worker compares the target file's
        // metadata after the event, so unrelated asset or sibling edits are ignored.
        spawn_debounced_worker(target, stop, running, ctx, sender, move |timeout| {
            watcher.wait(timeout)
        })
    }
}

#[cfg(target_os = "macos")]
mod platform {
    use super::*;
    use std::ffi::{c_long, c_void};
    use std::fs::File;
    use std::mem::MaybeUninit;
    use std::os::fd::AsRawFd;

    const EV_ADD: u16 = 0x0001;
    const EV_CLEAR: u16 = 0x0020;
    const EVFILT_VNODE: i16 = -4;
    const NOTE_DELETE: u32 = 0x0000_0001;
    const NOTE_WRITE: u32 = 0x0000_0002;
    const NOTE_EXTEND: u32 = 0x0000_0004;
    const NOTE_ATTRIB: u32 = 0x0000_0008;
    const NOTE_RENAME: u32 = 0x0000_0020;

    const DIRECTORY_EVENTS: u32 =
        NOTE_DELETE | NOTE_WRITE | NOTE_EXTEND | NOTE_ATTRIB | NOTE_RENAME;
    const FILE_EVENTS: u32 = NOTE_WRITE | NOTE_EXTEND | NOTE_ATTRIB | NOTE_DELETE | NOTE_RENAME;

    #[repr(C)]
    struct KEvent {
        ident: usize,
        filter: i16,
        flags: u16,
        fflags: u32,
        data: isize,
        udata: *mut c_void,
    }

    #[repr(C)]
    struct TimeSpec {
        tv_sec: c_long,
        tv_nsec: c_long,
    }

    unsafe extern "C" {
        fn kqueue() -> i32;
        fn kevent(
            queue: i32,
            changes: *const KEvent,
            change_count: i32,
            events: *mut KEvent,
            event_count: i32,
            timeout: *const TimeSpec,
        ) -> i32;
        fn close(fd: i32) -> i32;
    }

    struct KqueueDirectoryWatcher {
        queue: i32,
        directory: File,
        target: PathBuf,
        theme_file: Option<File>,
    }

    impl Drop for KqueueDirectoryWatcher {
        fn drop(&mut self) {
            // SAFETY: this watcher uniquely owns its kqueue descriptor.
            unsafe { close(self.queue) };
        }
    }

    impl KqueueDirectoryWatcher {
        fn register_vnode(queue: i32, file: &File, events: u32) -> Result<(), String> {
            let change = KEvent {
                ident: file.as_raw_fd() as usize,
                filter: EVFILT_VNODE,
                flags: EV_ADD | EV_CLEAR,
                fflags: events,
                data: 0,
                udata: std::ptr::null_mut(),
            };
            // SAFETY: change points to one initialized kevent record; queue and file are open.
            let result =
                unsafe { kevent(queue, &change, 1, std::ptr::null_mut(), 0, std::ptr::null()) };
            if result < 0 {
                Err(std::io::Error::last_os_error().to_string())
            } else {
                Ok(())
            }
        }

        fn open(parent: &Path, target: &Path) -> Result<Self, String> {
            let directory = File::open(parent).map_err(|error| error.to_string())?;
            let theme_file = File::open(target).map_err(|error| error.to_string())?;
            // SAFETY: kqueue creates a new queue descriptor.
            let queue = unsafe { kqueue() };
            if queue < 0 {
                return Err(std::io::Error::last_os_error().to_string());
            }

            let registration = Self::register_vnode(queue, &directory, DIRECTORY_EVENTS)
                .and_then(|()| Self::register_vnode(queue, &theme_file, FILE_EVENTS));
            if let Err(error) = registration {
                // SAFETY: queue was created above and has not been closed.
                unsafe { close(queue) };
                return Err(error);
            }

            Ok(Self {
                queue,
                directory,
                target: target.to_path_buf(),
                theme_file: Some(theme_file),
            })
        }

        fn reopen_theme_file_if_needed(&mut self) -> Result<(), String> {
            if self.theme_file.is_some() {
                return Ok(());
            }
            // Atomic-save editors replace the directory entry. Re-open and
            // register the new vnode so later in-place writes are also seen.
            match File::open(&self.target) {
                Ok(file) => {
                    Self::register_vnode(self.queue, &file, FILE_EVENTS)?;
                    self.theme_file = Some(file);
                }
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
                Err(error) => return Err(error.to_string()),
            }
            Ok(())
        }

        fn wait(&mut self, timeout: Duration) -> Result<bool, String> {
            let timeout = TimeSpec {
                tv_sec: timeout.as_secs() as c_long,
                tv_nsec: timeout.subsec_nanos() as c_long,
            };
            let mut event = MaybeUninit::<KEvent>::uninit();
            // SAFETY: event points to writable storage for one event; timeout is initialized.
            let result = unsafe {
                kevent(
                    self.queue,
                    std::ptr::null(),
                    0,
                    event.as_mut_ptr(),
                    1,
                    &timeout,
                )
            };
            if result < 0 {
                let error = std::io::Error::last_os_error();
                if error.kind() == std::io::ErrorKind::Interrupted {
                    return Ok(false);
                }
                return Err(error.to_string());
            }
            if result == 0 {
                return Ok(false);
            }

            // SAFETY: kevent initialized one record because it returned 1.
            let event = unsafe { event.assume_init() };
            let directory_fd = self.directory.as_raw_fd() as usize;
            let theme_fd = self
                .theme_file
                .as_ref()
                .map(|file| file.as_raw_fd() as usize);

            if event.ident == directory_fd {
                if event.fflags & (NOTE_DELETE | NOTE_RENAME) != 0 {
                    return Err("the watched theme directory was moved or removed".to_owned());
                }
                self.reopen_theme_file_if_needed()?;
                return Ok(true);
            }

            if Some(event.ident) == theme_fd {
                if event.fflags & (NOTE_DELETE | NOTE_RENAME) != 0 {
                    // Closing the old vnode removes its kevent registration.
                    self.theme_file = None;
                    self.reopen_theme_file_if_needed()?;
                }
                return Ok(true);
            }

            Ok(false)
        }
    }

    pub(super) fn start_macos(
        target: PathBuf,
        parent: PathBuf,
        stop: Arc<AtomicBool>,
        running: Arc<AtomicBool>,
        ctx: egui::Context,
        sender: Sender<ThemeWatchEvent>,
    ) -> Result<JoinHandle<()>, String> {
        let mut watcher = KqueueDirectoryWatcher::open(&parent, &target)?;
        spawn_debounced_worker(target, stop, running, ctx, sender, move |timeout| {
            watcher.wait(timeout)
        })
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn file_vnode_events_include_write_and_atomic_replacement() {
            assert_ne!(FILE_EVENTS & NOTE_WRITE, 0);
            assert_ne!(FILE_EVENTS & NOTE_RENAME, 0);
            assert_ne!(FILE_EVENTS & NOTE_DELETE, 0);
        }

        #[test]
        fn directory_vnode_events_include_atomic_replacement() {
            assert_ne!(DIRECTORY_EVENTS & NOTE_WRITE, 0);
            assert_ne!(DIRECTORY_EVENTS & NOTE_RENAME, 0);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn worker_status_marks_a_finished_backend_inactive() {
        let running = Arc::new(AtomicBool::new(true));
        drop(WorkerStatus(Arc::clone(&running)));
        assert!(!running.load(Ordering::Acquire));
    }

    #[test]
    fn file_signature_distinguishes_a_missing_file_from_a_regular_file() {
        let path = std::env::temp_dir().join(format!(
            "jpeg-viewer-theme-watch-test-{}-{}.toml",
            std::process::id(),
            Instant::now().elapsed().as_nanos()
        ));
        assert!(file_signature(&path).is_none());
        fs::write(&path, "first").unwrap();
        let first = file_signature(&path).unwrap();
        fs::write(&path, "a longer second value").unwrap();
        let second = file_signature(&path).unwrap();
        assert_ne!(first, second);
        let _ = fs::remove_file(path);
    }
}
