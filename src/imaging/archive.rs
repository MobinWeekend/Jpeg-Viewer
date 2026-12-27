#[cfg(not(target_arch = "x86"))]
use crate::imaging::entry::RarArchiveImage;
use crate::imaging::entry::{ArchiveImage, ImageEntry, S7ArchiveImage};
use crate::imaging::helpers::is_supported_image;
use sevenz_rust2::Archive as SevenZipArchive;
use std::fs::File;
use std::path::Path;
#[cfg(not(target_arch = "x86"))]
use unrar::Archive as RarArchive;
use zip::ZipArchive;

pub fn scan_zip(path: &Path) -> Vec<ImageEntry> {
    scan_zip_with_visibility(path, crate::imaging::visibility::is_path_visible(path))
}

pub(crate) fn scan_zip_after_admit(path: &Path) -> Vec<ImageEntry> {
    scan_zip_with_visibility(path, true)
}

/// Expand an archive for a list whose per-header visibility settings allow it.
pub(crate) fn scan_zip_for_list(
    path: &Path,
    kind: crate::imaging::visibility::ListKind,
) -> Vec<ImageEntry> {
    scan_zip_with_visibility(path, crate::imaging::visibility::is_in_list(path, kind))
}

fn scan_zip_with_visibility(path: &Path, visible: bool) -> Vec<ImageEntry> {
    let mut images = Vec::new();
    if !visible {
        return images;
    }

    #[cfg(debug_assertions)]
    crate::io_metrics::archive_open();
    let file = match File::open(path) {
        Ok(file) => file,
        Err(err) => {
            eprintln!("Failed to open ZIP: {}", err);
            return images;
        }
    };

    let mut archive = match ZipArchive::new(file) {
        Ok(archive) => archive,
        Err(err) => {
            eprintln!("Failed to read ZIP: {}", err);
            return images;
        }
    };

    for i in 0..archive.len() {
        let entry = match archive.by_index(i) {
            Ok(entry) => entry,
            Err(_) => continue,
        };

        if entry.is_dir() {
            continue;
        }

        let name = match entry.name() {
            Ok(name) => name.into_owned(),
            Err(err) => {
                eprintln!("Warning: Failed to read ZIP entry name: {err}");
                continue;
            }
        };
        if is_supported_image(Path::new(&name)) {
            images.push(ImageEntry::Zip(ArchiveImage {
                archive_path: path.to_path_buf(),
                entry_index: i,
                name,
                size_bytes: entry.size(),
            }));
        }
    }

    println!("Found {} image(s) in ZIP.", images.len());

    images
}

pub fn scan_7z(path: &Path) -> Vec<ImageEntry> {
    scan_7z_with_visibility(path, crate::imaging::visibility::is_path_visible(path))
}

pub(crate) fn scan_7z_after_admit(path: &Path) -> Vec<ImageEntry> {
    scan_7z_with_visibility(path, true)
}

pub(crate) fn scan_7z_for_list(
    path: &Path,
    kind: crate::imaging::visibility::ListKind,
) -> Vec<ImageEntry> {
    scan_7z_with_visibility(path, crate::imaging::visibility::is_in_list(path, kind))
}

fn scan_7z_with_visibility(path: &Path, visible: bool) -> Vec<ImageEntry> {
    let mut images = Vec::new();
    if !visible {
        return images;
    }

    #[cfg(debug_assertions)]
    crate::io_metrics::archive_open();
    let archive = match SevenZipArchive::open(path) {
        Ok(archive) => archive,
        Err(err) => {
            eprintln!("Failed to open 7z archive: {}", err);
            return images;
        }
    };

    for entry in &archive.files {
        if entry.is_directory() {
            continue;
        }

        let name = entry.name().to_string();

        if is_supported_image(Path::new(&name)) {
            images.push(ImageEntry::S7z(S7ArchiveImage {
                archive_path: path.to_path_buf(),
                name,
                size_bytes: entry.size,
            }));
        }
    }

    println!("Found {} image(s) in 7z.", images.len());

    images
}

#[cfg(not(target_arch = "x86"))]
pub fn scan_rar(path: &Path) -> Vec<ImageEntry> {
    scan_rar_with_visibility(path, crate::imaging::visibility::is_path_visible(path))
}

#[cfg(not(target_arch = "x86"))]
pub(crate) fn scan_rar_after_admit(path: &Path) -> Vec<ImageEntry> {
    scan_rar_with_visibility(path, true)
}

#[cfg(not(target_arch = "x86"))]
pub(crate) fn scan_rar_for_list(
    path: &Path,
    kind: crate::imaging::visibility::ListKind,
) -> Vec<ImageEntry> {
    scan_rar_with_visibility(path, crate::imaging::visibility::is_in_list(path, kind))
}

#[cfg(not(target_arch = "x86"))]
fn scan_rar_with_visibility(path: &Path, visible: bool) -> Vec<ImageEntry> {
    let mut images = Vec::new();
    if !visible {
        return images;
    }

    #[cfg(debug_assertions)]
    crate::io_metrics::archive_open();
    let mut archive = match RarArchive::new(path).open_for_listing() {
        Ok(archive) => archive,
        Err(err) => {
            eprintln!("Failed to open RAR: {}", err);
            return images;
        }
    };

    while let Some(header) = archive.read_header().unwrap_or(None) {
        let entry = header.entry();

        if !entry.is_directory() {
            let name = entry.filename.to_string_lossy().to_string();

            if is_supported_image(Path::new(&name)) {
                images.push(ImageEntry::Rar(RarArchiveImage {
                    archive_path: path.to_path_buf(),
                    name,
                    size_bytes: entry.unpacked_size,
                }));
            }
        }

        archive = match header.skip() {
            Ok(next) => next,
            Err(err) => {
                eprintln!("Failed reading RAR entry: {}", err);
                break;
            }
        };
    }

    println!("Found {} image(s) in RAR.", images.len());

    images
}

#[cfg(target_arch = "x86")]
pub(crate) fn scan_rar_after_admit(path: &Path) -> Vec<ImageEntry> {
    scan_rar(path)
}

#[cfg(target_arch = "x86")]
pub(crate) fn scan_rar_for_list(
    path: &Path,
    _kind: crate::imaging::visibility::ListKind,
) -> Vec<ImageEntry> {
    scan_rar(path)
}

#[cfg(target_arch = "x86")]
pub fn scan_rar(path: &Path) -> Vec<ImageEntry> {
    eprintln!(
        "RAR archive support is unavailable in this 32-bit x86 build: {}",
        path.display()
    );
    Vec::new()
}

/// Resolve an archive member's uncompressed size without extracting its contents.
pub fn archive_member_size_bytes(
    archive_path: &Path,
    kind: &str,
    name: &str,
    entry_index: Option<usize>,
) -> Option<u64> {
    match kind {
        "zip" => {
            #[cfg(debug_assertions)]
            crate::io_metrics::archive_open();
            let file = File::open(archive_path).ok()?;
            let mut archive = ZipArchive::new(file).ok()?;
            let member = archive.by_index(entry_index?).ok()?;
            (member.name().ok()?.as_ref() == name).then(|| member.size())
        }
        "7z" => {
            #[cfg(debug_assertions)]
            crate::io_metrics::archive_open();
            let archive = SevenZipArchive::open(archive_path).ok()?;
            archive
                .files
                .iter()
                .find(|entry| entry.name() == name)
                .map(|entry| entry.size)
        }
        "rar" => {
            #[cfg(target_arch = "x86")]
            {
                let _ = (archive_path, name);
                None
            }
            #[cfg(not(target_arch = "x86"))]
            {
                let mut archive = RarArchive::new(archive_path).open_for_listing().ok()?;
                loop {
                    let header = archive.read_header().ok()??;
                    let entry = header.entry();
                    if entry.filename.to_string_lossy() == name {
                        return Some(entry.unpacked_size);
                    }
                    archive = header.skip().ok()?;
                }
            }
        }
        _ => None,
    }
}
