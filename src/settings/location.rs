//! Where settings and generated data live: the user's config folder, or a
//! folder beside the executable. Portable builds prefer the latter.

use std::fs::{self, File};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock};

use super::instances;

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

/// Holds the folder the person chose to keep, so they are not asked again.
const CHOICE_FILE: &str = "location-choice";
/// Release archives ship this file beside portable builds.
const PORTABLE_MARKER: &str = "portable";
const DATA_FILES: [&str; 5] = [
    "settings.ini",
    "favorites.jvq",
    "welcome_links.txt",
    "visibility.json",
    "workspace_session.txt",
];

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Place {
    User,
    Beside,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Issue {
    /// Both folders hold data.
    Both,
    /// The only data is not where this kind of build keeps it.
    Misplaced(Place),
}

impl Place {
    pub fn folder(self) -> Option<PathBuf> {
        match self {
            Self::User => Some(user_dir()),
            Self::Beside => portable_dir(),
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::User => "your user folder",
            Self::Beside => "the program folder",
        }
    }
}

fn has_data(place: Place) -> bool {
    place
        .folder()
        .is_some_and(|dir| DATA_FILES.iter().any(|name| dir.join(name).is_file()))
}

pub fn portable_build() -> bool {
    let Ok(program) = std::env::current_exe() else {
        return false;
    };
    let Some(folder) = program.parent() else {
        return false;
    };
    if folder.join(PORTABLE_MARKER).is_file() {
        return true;
    }
    // Windows portable ZIPs from before the marker: not installed by setup.
    cfg!(all(windows, not(debug_assertions)))
        && !folder.join("unins000.exe").is_file()
        && !dirs::data_local_dir().is_some_and(|local| folder.starts_with(local.join("Programs")))
}

pub fn preferred() -> Place {
    if portable_build() {
        Place::Beside
    } else {
        Place::User
    }
}

fn writable(folder: &Path) -> Result<(), String> {
    let probe = folder.join(format!(".jpeg-viewer-write-test-{}", std::process::id()));
    fs::create_dir_all(folder)
        .and_then(|()| fs::create_dir(&probe))
        .and_then(|()| fs::remove_dir(&probe))
        .map_err(|error| format!("Cannot write to {}: {error}", folder.display()))
}

/// The folder in use, decided once per run.
pub fn active() -> Place {
    static ACTIVE: OnceLock<Place> = OnceLock::new();
    if cfg!(test) {
        return Place::User;
    }
    *ACTIVE.get_or_init(|| {
        let empty_portable = preferred() == Place::Beside
            && !has_data(Place::User)
            && portable_dir()
                .and_then(|dir| dir.parent().map(writable))
                .is_some_and(|result| result.is_ok());
        if has_data(Place::Beside) || empty_portable {
            Place::Beside
        } else {
            Place::User
        }
    })
}

pub fn is_portable() -> bool {
    !cfg!(test) && active() == Place::Beside
}

pub fn data_dir() -> PathBuf {
    active().folder().unwrap_or_else(user_dir)
}

fn user_themes() -> Option<PathBuf> {
    Some(dirs::data_local_dir()?.join("JPEG Viewer").join("themes"))
}

pub fn portable_themes() -> Option<PathBuf> {
    is_portable().then(|| portable_dir().map(|dir| dir.join("themes")))?
}

fn issue_for(user: bool, beside: bool, preferred: Place, confirmed: bool) -> Option<Issue> {
    let only = match (user, beside) {
        (true, true) => return Some(Issue::Both),
        (true, false) => Place::User,
        (false, true) => Place::Beside,
        (false, false) => return None,
    };
    (only != preferred && !confirmed).then_some(Issue::Misplaced(only))
}

/// Reads the disk, so call it off the UI thread.
pub fn check() -> Option<Issue> {
    let confirmed = active().folder().is_some_and(|dir| {
        fs::read_to_string(dir.join(CHOICE_FILE))
            .is_ok_and(|choice| Path::new(choice.trim()) == dir)
    });
    issue_for(
        has_data(Place::User),
        has_data(Place::Beside),
        preferred(),
        confirmed,
    )
}

/// Remembers that the person wants their data where it is.
pub fn confirm(place: Place) {
    if let Some(dir) = place.folder() {
        // A failed write only means they are asked again.
        let _ = fs::write(dir.join(CHOICE_FILE), dir.display().to_string());
    }
}

/// Set in the restarted process when the job before it has something to say.
const MOVE_MESSAGE_ENV: &str = "JPEG_VIEWER_MOVE_MESSAGE";

/// Data changes that run after the app has closed, so nothing is still writing.
#[derive(Clone, PartialEq, Debug)]
pub enum Job {
    /// Move everything to the other folder.
    Move(Place),
    /// Keep one folder's data and delete the other's.
    Keep(Place),
    /// Combine both into one folder, the newer file winning.
    Merge(Place),
    /// Replace the current data with a backup.
    Restore(PathBuf),
}

static PENDING: Mutex<Option<Job>> = Mutex::new(None);
static RESTART: AtomicBool = AtomicBool::new(false);

fn pending() -> std::sync::MutexGuard<'static, Option<Job>> {
    PENDING
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

pub fn pending_job() -> Option<Job> {
    pending().clone()
}

pub fn cancel_job() {
    *pending() = None;
    RESTART.store(false, Ordering::Relaxed);
}

pub fn request_restart() {
    RESTART.store(true, Ordering::Relaxed);
}

pub fn last_job_message() -> Option<String> {
    std::env::var(MOVE_MESSAGE_ENV).ok()
}

fn close_others() -> Result<(), String> {
    match instances::others() {
        0 => Ok(()),
        count => Err(format!(
            "Close the other JPEG Viewer windows first ({count} still running), then try again."
        )),
    }
}

/// Checks that the job can run, then schedules it for shutdown.
pub fn request(job: Job) -> Result<(), String> {
    close_others()?;
    let beside = portable_dir().ok_or("Could not find the program folder")?;
    let destination = match &job {
        Job::Move(place) | Job::Keep(place) | Job::Merge(place) => *place,
        Job::Restore(archive) => {
            super::backup::validate(archive)?;
            active()
        }
    };
    // Old folders get removed, so the program must not be inside one.
    let data = [Some(user_dir()), user_themes(), jvp_cache()];
    if data.iter().flatten().any(|dir| beside.starts_with(dir)) {
        return Err("The program is inside a data folder; move the program first".to_owned());
    }
    let folder = destination
        .folder()
        .ok_or("Could not find the destination")?;
    writable(
        folder
            .parent()
            .ok_or("The destination has no parent folder")?,
    )?;
    *pending() = Some(job);
    Ok(())
}

/// The data folders of a place, with where each one sits in a data folder.
fn parts(place: Place) -> Vec<(PathBuf, &'static str)> {
    let mut parts: Vec<_> = place.folder().map(|dir| (dir, "")).into_iter().collect();
    if place == Place::User {
        parts.extend(user_themes().map(|dir| (dir, "themes")));
        parts.extend(jvp_cache().map(|dir| (dir, "cache/jvp-images")));
    }
    parts
}

/// What a backup holds: the folders in use now.
pub(super) fn active_parts() -> Vec<(PathBuf, &'static str)> {
    parts(active())
}

/// True when `path` is inside `folder`, ignoring case as macOS does.
fn inside(path: &Path, folder: &Path) -> bool {
    let lower = |p: &Path| PathBuf::from(p.to_string_lossy().to_lowercase());
    if cfg!(any(windows, target_os = "macos")) {
        lower(path).starts_with(lower(folder))
    } else {
        path.starts_with(folder)
    }
}

/// Deletes a data folder, `settings.ini` first because it marks the one in use.
fn discard(folders: &[PathBuf], warnings: &mut Vec<String>) {
    for folder in folders {
        let _ = fs::remove_file(folder.join("settings.ini"));
        if let Err(error) = fs::remove_dir_all(folder)
            && error.kind() != std::io::ErrorKind::NotFound
        {
            warnings.push(format!("Could not remove {}: {error}", folder.display()));
        }
        // The parent goes too when nothing else is in it.
        if let Some(parent) = folder.parent()
            && parent
                .file_name()
                .is_some_and(|name| name.eq_ignore_ascii_case("jpeg viewer"))
        {
            let _ = fs::remove_dir(parent);
        }
    }
}

/// Swaps the finished folder into place, then deletes what it replaces.
fn install(
    staged: &Path,
    target: &Path,
    obsolete: &[PathBuf],
    warnings: &mut Vec<String>,
) -> std::io::Result<()> {
    let old = target.with_extension(format!("replaced-{}", stamp()));
    let had_target = target.exists();
    if had_target {
        fs::rename(target, &old)?;
    }
    if let Err(error) = fs::rename(staged, target) {
        if had_target {
            let _ = fs::rename(&old, target);
        }
        return Err(error);
    }
    let obsolete: Vec<_> = obsolete
        .iter()
        .filter(|folder| !inside(folder, target))
        .cloned()
        .collect();
    discard(&obsolete, warnings);
    if had_target && let Err(error) = fs::remove_dir_all(&old) {
        warnings.push(format!("Could not remove {}: {error}", old.display()));
    }
    Ok(())
}

/// Builds `target` from the source folders in order, then installs it. Later
/// sources win unless `newest` is set. Nothing is removed until all is copied.
fn combine(
    sources: &[(PathBuf, &str)],
    target: &Path,
    newest: bool,
    moves: &[(PathBuf, PathBuf)],
) -> Result<Vec<String>, String> {
    let fail = |error: std::io::Error| format!("Could not change the data: {error}");
    for (source, _) in sources {
        if fs::symlink_metadata(source).is_ok_and(|data| data.is_symlink()) {
            return Err(format!("{} is a link; move it manually", source.display()));
        }
    }
    let staged = target.with_extension("partial");
    if staged.exists() {
        fs::remove_dir_all(&staged).map_err(fail)?;
    }
    let mut warnings = Vec::new();
    let result = fs::create_dir_all(&staged)
        .and_then(|()| {
            sources
                .iter()
                .filter(|(source, _)| source.is_dir())
                .try_for_each(|(source, sub)| copy_tree(source, &staged.join(sub), newest))
        })
        .and_then(|()| rewrite_paths(&staged, moves))
        .and_then(|()| {
            let obsolete: Vec<_> = sources.iter().map(|part| part.0.clone()).collect();
            install(&staged, target, &obsolete, &mut warnings)
        });
    if let Err(error) = result {
        let _ = fs::remove_dir_all(&staged);
        return Err(fail(error));
    }
    Ok(warnings)
}

/// Themes of the user folder live elsewhere, so put them back there.
fn place_themes(target: &Path, warnings: &mut Vec<String>) {
    let staged = target.join("themes");
    let Some(themes) = user_themes() else {
        return;
    };
    let same = inside(&themes, &staged) && inside(&staged, &themes);
    if same || !staged.is_dir() {
        return;
    }
    match copy_tree(&staged, &themes, false).and_then(|()| fs::remove_dir_all(&staged)) {
        Ok(()) => {}
        Err(error) => warnings.push(format!("Themes are still in {}: {error}", staged.display())),
    }
}

/// Where saved paths under `sources` end up once they are in `place`.
fn path_moves(sources: &[(PathBuf, &str)], place: Place) -> Vec<(PathBuf, PathBuf)> {
    let Some(target) = place.folder() else {
        return Vec::new();
    };
    let mut moves: Vec<_> = sources
        .iter()
        .map(|(source, sub)| {
            let new = match user_themes() {
                Some(themes) if place == Place::User && *sub == "themes" => themes,
                _ => target.join(sub),
            };
            (source.clone(), new)
        })
        .collect();
    // Portable themes are a subfolder but belong elsewhere for the user folder.
    if place == Place::User
        && let (Some(beside), Some(themes)) = (portable_dir(), user_themes())
    {
        moves.push((beside.join("themes"), themes));
    }
    // Longest first, so a subfolder is not rewritten as its parent.
    moves.sort_by_key(|(old, _)| std::cmp::Reverse(old.as_os_str().len()));
    moves
}

/// Zips both folders' data before a step that throws some of it away.
fn safety_backup(warnings: &mut Vec<String>) -> Result<(), String> {
    for place in [Place::User, Place::Beside] {
        if !has_data(place) {
            continue;
        }
        let name = match place {
            Place::User => "user",
            Place::Beside => "program",
        };
        let folder = dirs::document_dir()
            .or_else(dirs::home_dir)
            .ok_or("Could not find a folder for the safety backup")?;
        fs::create_dir_all(&folder).map_err(|error| error.to_string())?;
        let archive = folder.join(format!("JPEG Viewer {name} data {}.zip", stamp()));
        super::backup::create(&parts(place), &archive)?;
        warnings.push(format!("A safety backup is in {}", archive.display()));
    }
    Ok(())
}

fn run(job: &Job) -> Result<Vec<String>, String> {
    close_others()?;
    let mut warnings = Vec::new();
    let place = match job {
        Job::Move(place) | Job::Merge(place) => {
            let other = match place {
                Place::User => Place::Beside,
                Place::Beside => Place::User,
            };
            let merge = matches!(job, Job::Merge(_));
            if merge {
                safety_backup(&mut warnings)?;
            }
            // The destination goes first so the moved data wins over leftovers.
            let mut sources = parts(*place);
            sources.extend(parts(other));
            let target = place.folder().ok_or("Could not find the destination")?;
            let moves = path_moves(&sources, *place);
            warnings.extend(combine(&sources, &target, merge, &moves)?);
            *place
        }
        Job::Keep(place) => {
            safety_backup(&mut warnings)?;
            let other = match place {
                Place::User => Place::Beside,
                Place::Beside => Place::User,
            };
            let keep = place.folder().ok_or("Could not find the data")?;
            let folders: Vec<_> = parts(other)
                .into_iter()
                .map(|part| part.0)
                .filter(|folder| !inside(folder, &keep))
                .collect();
            discard(&folders, &mut warnings);
            *place
        }
        Job::Restore(archive) => {
            safety_backup(&mut warnings)?;
            let place = active();
            let target = place.folder().ok_or("Could not find the data")?;
            let staged = target.with_extension("partial");
            if staged.exists() {
                fs::remove_dir_all(&staged).map_err(|error| error.to_string())?;
            }
            let restored = super::backup::extract(archive, &staged).and_then(|origins| {
                let moves = path_moves(&origins, place);
                rewrite_paths(&staged, &moves)
                    .and_then(|()| {
                        let obsolete: Vec<_> =
                            parts(place).into_iter().map(|part| part.0).collect();
                        install(&staged, &target, &obsolete, &mut warnings)
                    })
                    .map_err(|error| format!("Could not restore: {error}"))
            });
            if restored.is_err() {
                let _ = fs::remove_dir_all(&staged);
            }
            restored?;
            place
        }
    };
    if place == Place::User {
        place_themes(&user_dir(), &mut warnings);
    }
    confirm(place);
    Ok(warnings)
}

/// Call once the app has fully shut down.
pub fn finish_pending_job() {
    let Some(job) = pending().take() else {
        return;
    };
    let message = match run(&job) {
        Ok(warnings) => (!warnings.is_empty()).then(|| warnings.join("\n")),
        Err(error) => Some(format!("Your data was not changed. {error}")),
    };
    if let Some(message) = &message {
        eprintln!("{message}");
    }
    if !RESTART.load(Ordering::Relaxed) {
        return;
    }
    let Some(program) = std::env::var_os("APPIMAGE")
        .map(PathBuf::from)
        .or_else(|| std::env::current_exe().ok())
    else {
        return;
    };
    let mut command = std::process::Command::new(program);
    command.env_remove(MOVE_MESSAGE_ENV);
    if let Some(message) = message {
        command.env(MOVE_MESSAGE_ENV, message);
    }
    if let Err(error) = command.spawn() {
        eprintln!("Could not restart JPEG Viewer: {error}");
    }
}

fn jvp_cache() -> Option<PathBuf> {
    Some(dirs::cache_dir()?.join("Jpeg Viewer").join("jvp-images"))
}

/// Copies a file, checks every byte and keeps its time. With `newest`, two
/// differing copies keep the newer one, and lists keep the entries of both.
fn copy_file(source: &Path, target: &Path, newest: bool) -> std::io::Result<()> {
    let modified = fs::metadata(source)?.modified()?;
    if newest && target.is_file() {
        let older = fs::metadata(target)?.modified()? >= modified;
        let name = target.file_name().and_then(|name| name.to_str());
        match name {
            Some("favorites.jvq") => return merge_queue(source, target),
            Some("welcome_links.txt") => return merge_lines(source, target, older),
            _ if older => return Ok(()),
            _ => {}
        }
    }
    fs::copy(source, target)?;
    if fs::read(source)? != fs::read(target)? {
        return Err(std::io::Error::other(format!(
            "{} did not copy correctly",
            source.display()
        )));
    }
    // Only merge order depends on the time, so a read-only copy may keep its own.
    if let Ok(file) = File::options().write(true).open(target) {
        file.set_modified(modified)?;
    }
    Ok(())
}

fn merge_queue(source: &Path, target: &Path) -> std::io::Result<()> {
    use crate::app::queues::storage::{paths_equal, read_queue, write_queue};
    let other = std::io::Error::other;
    let (mut items, _) = read_queue(target).map_err(other)?;
    for item in read_queue(source).map_err(other)?.0 {
        if !items.iter().any(|known| paths_equal(known, &item)) {
            items.push(item);
        }
    }
    write_queue(target, &items, None).map_err(other)
}

fn merge_lines(source: &Path, target: &Path, target_first: bool) -> std::io::Result<()> {
    let (source, current) = (fs::read_to_string(source)?, fs::read_to_string(target)?);
    let (first, second) = if target_first {
        (&current, &source)
    } else {
        (&source, &current)
    };
    let mut lines: Vec<&str> = Vec::new();
    for line in first.lines().chain(second.lines()) {
        if !lines.contains(&line) {
            lines.push(line);
        }
    }
    fs::write(target, lines.join("\n") + "\n")
}

/// Copies a folder.
fn copy_tree(from: &Path, to: &Path, newest: bool) -> std::io::Result<()> {
    fs::create_dir_all(to)?;
    for entry in fs::read_dir(from)? {
        let entry = entry?;
        let name = entry.file_name();
        // Instance lock files belong to the running process, not to the data.
        if name.to_string_lossy().starts_with("jpeg-viewer.instance") {
            continue;
        }
        let (source, target) = (entry.path(), to.join(name));
        let kind = entry.file_type()?;
        if kind.is_dir() {
            copy_tree(&source, &target, newest)?;
        } else if kind.is_file() {
            copy_file(&source, &target, newest)?;
        } else {
            // Removing the source would lose it, so stop here.
            return Err(std::io::Error::other(format!(
                "{} is a link or special file",
                source.display()
            )));
        }
    }
    Ok(())
}

/// Updates saved absolute paths that point into a folder that is moving.
fn rewrite_paths(folder: &Path, moves: &[(PathBuf, PathBuf)]) -> std::io::Result<()> {
    for entry in fs::read_dir(folder)? {
        let path = entry?.path();
        if path.is_dir() {
            rewrite_paths(&path, moves)?;
            continue;
        }
        let extension = path.extension().and_then(|e| e.to_str());
        if !matches!(extension, Some("ini" | "txt" | "json" | "jvq")) {
            continue;
        }
        let Ok(text) = fs::read_to_string(&path) else {
            continue;
        };
        let mut updated = text.clone();
        for (old, new) in moves {
            let separator = std::path::MAIN_SEPARATOR;
            updated = updated.replace(
                &format!("{}{separator}", old.display()),
                &format!("{}{separator}", new.display()),
            );
        }
        if updated != text {
            fs::write(&path, updated)?;
        }
    }
    Ok(())
}

fn stamp() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |time| time.as_secs())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp() -> PathBuf {
        std::env::temp_dir().join(format!("jv-move-{:x}", rand::random::<u64>()))
    }

    #[test]
    fn combine_moves_everything_and_rewrites_paths() {
        let root = temp();
        let (from, to) = (root.join("from"), root.join("to"));
        fs::create_dir_all(from.join("cache")).unwrap();
        let inside = from.join("cache").join("a.png");
        fs::write(&inside, "x").unwrap();
        fs::write(from.join("settings.ini"), inside.display().to_string()).unwrap();

        let moves = [(from.clone(), to.clone())];
        let warnings = combine(&[(from.clone(), "")], &to, false, &moves).unwrap();

        assert!(warnings.is_empty());
        assert!(!from.exists());
        assert_eq!(
            fs::read_to_string(to.join("settings.ini")).unwrap(),
            to.join("cache").join("a.png").display().to_string()
        );
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn merge_keeps_newer_files_and_every_link() {
        let root = temp();
        let (old, new) = (root.join("old"), root.join("new"));
        for (dir, text, age) in [(&old, "old", 100), (&new, "new", 0)] {
            fs::create_dir_all(dir).unwrap();
            for name in ["settings.ini", "welcome_links.txt"] {
                fs::write(dir.join(name), text).unwrap();
                let time = std::time::SystemTime::now() - std::time::Duration::from_secs(age);
                let file = File::options().write(true).open(dir.join(name)).unwrap();
                file.set_modified(time).unwrap();
            }
        }
        // The newer folder comes first, so order alone would lose it.
        combine(&[(new.clone(), ""), (old.clone(), "")], &new, true, &[]).unwrap();

        assert!(!old.exists());
        assert_eq!(fs::read_to_string(new.join("settings.ini")).unwrap(), "new");
        assert_eq!(
            fs::read_to_string(new.join("welcome_links.txt")).unwrap(),
            "new\nold\n"
        );
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn asks_only_when_data_is_doubled_or_misplaced() {
        assert_eq!(issue_for(true, true, Place::User, true), Some(Issue::Both));
        assert_eq!(issue_for(true, false, Place::User, false), None);
        assert_eq!(issue_for(false, false, Place::Beside, false), None);
        assert_eq!(
            issue_for(true, false, Place::Beside, false),
            Some(Issue::Misplaced(Place::User))
        );
        assert_eq!(issue_for(false, true, Place::User, true), None);
    }
}
