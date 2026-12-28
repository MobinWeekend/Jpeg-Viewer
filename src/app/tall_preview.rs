//! Sharp top-of-image previews for very tall pictures in Masonry. The shared
//! thumbnail fits the longest side, leaving such files only a few pixels wide.

use eframe::egui;
use image::ImageDecoder;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{LazyLock, Mutex};

const WIDTH: u32 = 480;
/// Height of the preview, in widths.
const ASPECT: u32 = 3;

static PREVIEWS: LazyLock<Mutex<HashMap<PathBuf, Option<egui::TextureHandle>>>> =
    LazyLock::new(Default::default);
/// One decode at a time: these sources can take hundreds of MB each.
static BUSY: AtomicBool = AtomicBool::new(false);

fn decode_top(path: &Path) -> Option<egui::ColorImage> {
    let mut reader = image::ImageReader::open(path).ok()?.with_guessed_format().ok()?;
    reader.no_limits();
    let mut decoder = reader.into_decoder().ok()?;
    let orientation = decoder.orientation().ok()?;
    let mut image = image::DynamicImage::from_decoder(decoder).ok()?;
    image.apply_orientation(orientation);
    let height = image.height().min(image.width().saturating_mul(ASPECT));
    let top = image.crop_imm(0, 0, image.width(), height);
    drop(image);
    let small = top.thumbnail(WIDTH, WIDTH * ASPECT).to_rgba8();
    Some(egui::ColorImage::from_rgba_unmultiplied(
        [small.width() as usize, small.height() as usize],
        small.as_raw(),
    ))
}

/// The preview if ready; otherwise starts loading it when the worker is free.
pub(crate) fn get(ctx: &egui::Context, path: &Path) -> Option<egui::TextureHandle> {
    let mut previews = PREVIEWS.lock().ok()?;
    if let Some(slot) = previews.get(path) {
        return slot.clone();
    }
    if BUSY.swap(true, Ordering::AcqRel) {
        return None;
    }
    if previews.len() >= 64 {
        previews.clear();
    }
    previews.insert(path.to_owned(), None);
    let (ctx, path) = (ctx.clone(), path.to_owned());
    std::thread::spawn(move || {
        let texture = decode_top(&path)
            .map(|image| ctx.load_texture("tall_preview", image, egui::TextureOptions::LINEAR));
        if let Ok(mut previews) = PREVIEWS.lock() {
            previews.insert(path, texture);
        }
        BUSY.store(false, Ordering::Release);
        ctx.request_repaint();
    });
    None
}
