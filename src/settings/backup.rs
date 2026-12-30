//! Backs up and restores all settings and data as one ZIP file. Inside it, the
//! layout matches a data folder, plus a manifest naming the original folders.

use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};

use zip::write::SimpleFileOptions;

const MANIFEST: &str = "jpeg-viewer-backup.txt";
const HEADER: &str = "JPEG Viewer backup 1";

fn add(
    zip: &mut zip::ZipWriter<File>,
    folder: &Path,
    prefix: &str,
    seen: &mut std::collections::HashSet<String>,
) -> io::Result<()> {
    for entry in fs::read_dir(folder)? {
        let entry = entry?;
        let file_name = entry.file_name().to_string_lossy().into_owned();
        if file_name.starts_with("jpeg-viewer.instance") {
            continue;
        }
        let name = format!("{prefix}{file_name}");
        let kind = entry.file_type()?;
        if kind.is_dir() {
            add(zip, &entry.path(), &format!("{name}/"), seen)?;
        } else if kind.is_file() && seen.insert(name.to_lowercase()) {
            let mut file = File::open(entry.path())?;
            let large = file.metadata()?.len() >= u64::from(u32::MAX);
            zip.start_file(name, SimpleFileOptions::default().large_file(large))?;
            io::copy(&mut file, zip)?;
        }
    }
    Ok(())
}

/// Writes `parts` (folder, place in the data folder) to `archive`.
pub fn create(parts: &[(PathBuf, &str)], archive: &Path) -> Result<(), String> {
    if parts.iter().any(|(folder, _)| archive.starts_with(folder)) {
        return Err("Save the backup outside the data folders".to_owned());
    }
    let partial = archive.with_extension("zip.partial");
    let write = || -> io::Result<()> {
        let mut zip = zip::ZipWriter::new(File::create(&partial)?);
        let mut manifest = format!("{HEADER}\n");
        for (folder, sub) in parts {
            manifest.push_str(&format!("{sub}\t{}\n", folder.display()));
        }
        zip.start_file(MANIFEST, SimpleFileOptions::default())?;
        zip.write_all(manifest.as_bytes())?;
        let mut seen = std::collections::HashSet::new();
        for (folder, sub) in parts.iter().filter(|(folder, _)| folder.is_dir()) {
            let prefix = if sub.is_empty() {
                String::new()
            } else {
                format!("{sub}/")
            };
            add(&mut zip, folder, &prefix, &mut seen)?;
        }
        zip.finish()?.sync_all()?;
        fs::rename(&partial, archive)
    };
    write().map_err(|error| {
        let _ = fs::remove_file(&partial);
        format!("Could not write the backup: {error}")
    })
}

/// Backs up the data in use.
pub fn create_current(archive: &Path) -> Result<(), String> {
    create(&super::location::active_parts(), archive)
}

fn open(archive: &Path) -> Result<(zip::ZipArchive<File>, String), String> {
    let not_backup = |_| "This is not a JPEG Viewer backup".to_owned();
    let file = File::open(archive).map_err(|error| error.to_string())?;
    let mut zip = zip::ZipArchive::new(file).map_err(|error| error.to_string())?;
    let mut manifest = String::new();
    zip.by_name(MANIFEST)
        .map_err(|error| not_backup(error.to_string()))?
        .read_to_string(&mut manifest)
        .map_err(|error| not_backup(error.to_string()))?;
    if manifest.lines().next() != Some(HEADER) {
        return Err(not_backup(manifest));
    }
    Ok((zip, manifest))
}

pub fn validate(archive: &Path) -> Result<(), String> {
    open(archive).map(|_| ())
}

/// Unpacks into `target` and returns the folders the data came from.
pub fn extract(archive: &Path, target: &Path) -> Result<Vec<(PathBuf, &'static str)>, String> {
    let (mut zip, manifest) = open(archive)?;
    let fail = |error: String| format!("Could not read the backup: {error}");
    for index in 0..zip.len() {
        let mut entry = zip.by_index(index).map_err(|e| fail(e.to_string()))?;
        // Refuses absolute paths and "..", which could write anywhere.
        let name = entry
            .enclosed_name()
            .ok_or_else(|| fail("it contains an unsafe file name".to_owned()))?;
        if entry.is_dir() || name == Path::new(MANIFEST) {
            continue;
        }
        let path = target.join(name);
        path.parent()
            .map_or(Ok(()), fs::create_dir_all)
            .and_then(|()| File::create(&path))
            .and_then(|mut file| io::copy(&mut entry, &mut file))
            .map_err(|e| fail(e.to_string()))?;
    }
    Ok(manifest
        .lines()
        .filter_map(|line| line.split_once('\t'))
        .filter_map(|(sub, folder)| {
            let sub = ["", "themes", "cache/jvp-images"]
                .into_iter()
                .find(|known| *known == sub)?;
            Some((PathBuf::from(folder), sub))
        })
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn backup_round_trips() {
        let root = std::env::temp_dir().join(format!("jv-backup-{:x}", rand::random::<u64>()));
        let data = root.join("data");
        fs::create_dir_all(data.join("cache")).unwrap();
        fs::write(data.join("cache").join("a"), "abc").unwrap();
        let archive = root.join("b.zip");

        create(&[(data.clone(), "")], &archive).unwrap();
        let origins = extract(&archive, &root.join("out")).unwrap();

        assert_eq!(origins, vec![(data, "")]);
        assert_eq!(
            fs::read_to_string(root.join("out").join("cache").join("a")).unwrap(),
            "abc"
        );
        fs::remove_dir_all(root).unwrap();
    }
}
