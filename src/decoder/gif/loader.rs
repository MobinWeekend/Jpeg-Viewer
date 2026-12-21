use crate::decoder::gif::animation::GifAnimation;
use crate::imaging::entry::ImageEntry;
use sevenz_rust2::{ArchiveReader, Password};
use std::fs::File;
use std::io::Read;
//use std::path::PathBuf;
#[cfg(not(target_arch = "x86"))]
use unrar::Archive as RarArchive;
use zip::ZipArchive;

// ---------- Preview loaders ----------
/*
pub fn load_gif_preview_from_path(path: PathBuf) -> Option<GifAnimation> {
    std::fs::read(&path)
        .ok()
        .and_then(|data| GifAnimation::from_bytes_preview(&data).ok())
}
 */

// ---------- Full GIF loader (from ImageEntry) ----------
// This was load_entry_content_full_gif in loading.rs

pub fn load_full_gif_from_entry(
    entry: ImageEntry,
) -> Result<super::animation::GifAnimation, String> {
    println!("[FULL GIF] Starting load_full_gif_from_entry");
    let result = match entry {
        ImageEntry::File(path) => {
            println!("[FULL GIF] File variant, path: {:?}", path);
            let bytes = crate::imaging::source_bytes::read_source_bytes(&path, None)?;
            println!("[FULL GIF] Reused/read {} bytes from file", bytes.len());
            let gif = GifAnimation::from_bytes(bytes.as_slice())?;
            println!("[FULL GIF] Decoded {} frames", gif.frame_count());
            Ok(gif)
        }
        ImageEntry::Zip(zip) => {
            println!("[FULL GIF] ZIP variant, name: {}", zip.name);
            let bytes = crate::imaging::source_bytes::read_archive_member_bytes(
                &zip.archive_path,
                &format!("zip:{}:{}", zip.entry_index, zip.name),
                None,
                |_| {
                    let file = File::open(&zip.archive_path)
                        .map_err(|e| format!("Failed to open archive: {}", e))?;
                    let mut archive = ZipArchive::new(file)
                        .map_err(|e| format!("Failed to read archive: {}", e))?;
                    let mut entry = archive
                        .by_index(zip.entry_index)
                        .map_err(|e| format!("Failed to read entry: {}", e))?;
                    let mut bytes = Vec::new();
                    entry
                        .read_to_end(&mut bytes)
                        .map_err(|e| format!("Failed to read data: {}", e))?;
                    Ok(bytes)
                },
            )?;
            println!("[FULL GIF] Reused/read {} bytes from ZIP", bytes.len());
            let gif = GifAnimation::from_bytes(bytes.as_slice())?;
            println!("[FULL GIF] Decoded {} frames from ZIP", gif.frame_count());
            Ok(gif)
        }
        ImageEntry::S7z(s7z) => {
            println!("[FULL GIF] 7z variant, name: {}", s7z.name);
            let bytes = crate::imaging::source_bytes::read_archive_member_bytes(
                &s7z.archive_path,
                &format!("7z:{}", s7z.name),
                None,
                |_| {
                    let mut reader = ArchiveReader::open(&s7z.archive_path, Password::empty())
                        .map_err(|e| format!("Failed to open 7z archive: {}", e))?;
                    reader
                        .read_file(&s7z.name)
                        .map_err(|e| format!("Failed to read file from 7z: {}", e))
                },
            )?;
            println!("[FULL GIF] Reused/read {} bytes from 7z", bytes.len());
            let gif = GifAnimation::from_bytes(bytes.as_slice())?;
            println!("[FULL GIF] Decoded {} frames from 7z", gif.frame_count());
            Ok(gif)
        }
        #[cfg(not(target_arch = "x86"))]
        ImageEntry::Rar(rar) => {
            println!("[FULL GIF] RAR variant, name: {}", rar.name);
            let bytes = crate::imaging::source_bytes::read_archive_member_bytes(
                &rar.archive_path,
                &format!("rar:{}", rar.name),
                None,
                |_| {
                    let mut archive = RarArchive::new(&rar.archive_path)
                        .open_for_processing()
                        .map_err(|e| format!("Failed to open RAR archive: {}", e))?;
                    loop {
                        let header = archive
                            .read_header()
                            .map_err(|e| format!("Failed to read RAR header: {}", e))?
                            .ok_or_else(|| format!("File not found in archive: {}", rar.name))?;
                        let filename = header.entry().filename.to_string_lossy().to_string();
                        if filename == rar.name {
                            let (bytes, _) = header
                                .read()
                                .map_err(|e| format!("Failed to read file from RAR: {}", e))?;
                            break Ok(bytes);
                        }
                        archive = header
                            .skip()
                            .map_err(|e| format!("Failed to skip RAR entry: {}", e))?;
                    }
                },
            )?;
            println!("[FULL GIF] Reused/read {} bytes from RAR", bytes.len());
            let gif = GifAnimation::from_bytes(bytes.as_slice())?;
            println!("[FULL GIF] Decoded {} frames from RAR", gif.frame_count());
            Ok(gif)
        }
        #[cfg(target_arch = "x86")]
        ImageEntry::Rar(_) => {
            Err("RAR archive support is unavailable in this 32-bit x86 build.".to_owned())
        }
    };
    println!("[FULL GIF] load_full_gif_from_entry returning result");
    result
}
