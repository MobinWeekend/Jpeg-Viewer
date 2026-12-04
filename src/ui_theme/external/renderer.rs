//! Lazy decoding and bounded GPU texture caching for theme assets.
//!
//! Theme files and asset bytes are validated/loaded before this module runs.
//! This adapter performs decoding only on the first visible use of an asset;
//! ordinary frames reuse a cached texture handle. The cache is deliberately
//! bounded so changing themes repeatedly cannot retain every old GPU texture.

use std::collections::VecDeque;
use std::path::PathBuf;

use eframe::egui;

use super::adapter::active_resolved_theme;
use super::assets::{ResolvedThemeAsset, ThemeAssetKind};
use super::model::{ResolvedThemeVariant, ThemeMode};

const THEME_TEXTURE_CACHE_ID: &str = "jpeg_viewer_theme_asset_texture_cache";
const MAX_TEXTURE_CACHE_ENTRIES: usize = 24;
const PREVIEW_TEXTURE_DIMENSION: u32 = 512;
const ICON_TEXTURE_DIMENSION: u32 = 192;
const SURFACE_TEXTURE_DIMENSION: u32 = 512;

#[derive(Clone, Debug, PartialEq, Eq)]
struct ThemeTextureKey {
    theme_id: String,
    mode: ThemeMode,
    relative_path: PathBuf,
    fingerprint: u64,
    max_dimension: u32,
}

#[derive(Clone)]
enum CachedTexture {
    Ready(egui::TextureHandle),
    Failed,
}

#[derive(Clone, Default)]
struct ThemeTextureCache {
    entries: VecDeque<(ThemeTextureKey, CachedTexture)>,
}

impl ThemeTextureCache {
    /// `Some(None)` represents a cached decode failure; `None` is a cache miss.
    fn get(&mut self, key: &ThemeTextureKey) -> Option<Option<egui::TextureHandle>> {
        let index = self
            .entries
            .iter()
            .position(|(existing, _)| existing == key)?;
        let entry = self.entries.remove(index)?;
        let result = match &entry.1 {
            CachedTexture::Ready(texture) => Some(texture.clone()),
            CachedTexture::Failed => None,
        };
        self.entries.push_back(entry);
        Some(result)
    }

    fn insert(&mut self, key: ThemeTextureKey, texture: Option<egui::TextureHandle>) {
        self.entries.retain(|(existing, _)| existing != &key);
        while self.entries.len() >= MAX_TEXTURE_CACHE_ENTRIES {
            self.entries.pop_front();
        }
        let value = texture
            .map(CachedTexture::Ready)
            .unwrap_or(CachedTexture::Failed);
        self.entries.push_back((key, value));
    }
}

/// Return the active theme's custom semantic icon, when one is defined.
/// The application falls back to its bundled SVG when this returns `None`.
pub fn active_theme_icon_texture(
    ctx: &egui::Context,
    semantic_name: &str,
) -> Option<egui::TextureHandle> {
    let theme = active_resolved_theme(ctx)?;
    let asset = theme.assets.icon(theme.mode, semantic_name)?;
    texture_for_asset(ctx, &theme, asset, ICON_TEXTURE_DIMENSION)
}

/// Return the selected theme's optional preview image as a cached texture.
pub fn active_theme_preview_texture(ctx: &egui::Context) -> Option<egui::TextureHandle> {
    let theme = active_resolved_theme(ctx)?;
    let asset = theme.assets.preview.as_deref()?;
    texture_for_asset(ctx, &theme, asset, PREVIEW_TEXTURE_DIMENSION)
}

/// Return a theme surface texture by semantic key (`panel`, `sidebar`, etc.).
pub fn active_theme_surface_texture(
    ctx: &egui::Context,
    semantic_name: &str,
) -> Option<egui::TextureHandle> {
    let theme = active_resolved_theme(ctx)?;
    let asset = theme.assets.texture(theme.mode, semantic_name)?;
    texture_for_asset(ctx, &theme, asset, SURFACE_TEXTURE_DIMENSION)
}

/// Display an existing theme surface texture over the surface's base color.
/// Transparent areas in the image reveal the theme's configured background.
pub fn paint_theme_surface_texture(ui: &egui::Ui, rect: egui::Rect, semantic_name: &str) -> bool {
    let Some(texture) = active_theme_surface_texture(ui.ctx(), semantic_name) else {
        return false;
    };
    ui.painter().image(
        texture.id(),
        rect,
        egui::Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1.0, 1.0)),
        egui::Color32::WHITE,
    );
    true
}

fn texture_for_asset(
    ctx: &egui::Context,
    theme: &ResolvedThemeVariant,
    asset: &ResolvedThemeAsset,
    max_dimension: u32,
) -> Option<egui::TextureHandle> {
    let key = ThemeTextureKey {
        theme_id: theme.theme_id.clone(),
        mode: theme.mode,
        relative_path: asset.relative_path.clone(),
        fingerprint: asset.fingerprint,
        max_dimension,
    };

    let mut cache = ctx
        .data(|data| data.get_temp::<ThemeTextureCache>(egui::Id::unique(THEME_TEXTURE_CACHE_ID)))
        .unwrap_or_default();
    if let Some(cached) = cache.get(&key) {
        ctx.data_mut(|data| data.insert_temp(egui::Id::unique(THEME_TEXTURE_CACHE_ID), cache));
        return cached;
    }

    let color_image = decode_asset(asset, max_dimension);
    let texture = color_image.map(|image| {
        ctx.load_texture(
            format!(
                "jpeg_viewer_theme_{}_{}_{}",
                theme.theme_id,
                theme.mode.table_name(),
                asset.relative_path.display()
            ),
            image,
            egui::TextureOptions::LINEAR,
        )
    });
    if texture.is_none() {
        eprintln!(
            "Theme '{}' asset '{}' could not be decoded; using the application fallback.",
            theme.theme_id,
            asset.relative_path.display()
        );
    }
    cache.insert(key, texture.clone());
    ctx.data_mut(|data| data.insert_temp(egui::Id::unique(THEME_TEXTURE_CACHE_ID), cache));
    texture
}

fn decode_asset(asset: &ResolvedThemeAsset, max_dimension: u32) -> Option<egui::ColorImage> {
    match asset.kind {
        ThemeAssetKind::Preview | ThemeAssetKind::RasterIcon | ThemeAssetKind::Texture => {
            let decoded = crate::decoder::decode_theme_raster(asset.bytes(), max_dimension).ok()?;
            let expected = (decoded.width as usize)
                .checked_mul(decoded.height as usize)?
                .checked_mul(4)?;
            if decoded.data.len() != expected {
                return None;
            }
            Some(egui::ColorImage::from_rgba_unmultiplied(
                [decoded.width as usize, decoded.height as usize],
                &decoded.data,
            ))
        }
        ThemeAssetKind::VectorIcon => rasterize_svg(asset.bytes(), max_dimension),
        ThemeAssetKind::Font => None,
    }
}

fn rasterize_svg(bytes: &[u8], max_dimension: u32) -> Option<egui::ColorImage> {
    use resvg::{tiny_skia, usvg};

    if max_dimension == 0 {
        return None;
    }
    let tree = usvg::Tree::from_data(bytes, &usvg::Options::default()).ok()?;
    let intrinsic = tree.size();
    let width = intrinsic.width();
    let height = intrinsic.height();
    if !width.is_finite() || !height.is_finite() || width <= 0.0 || height <= 0.0 {
        return None;
    }

    // Render into a square buffer to match the application's icon layout.
    // Preserve the SVG's aspect ratio and center it rather than stretching it.
    let scale = (max_dimension as f32 / width).min(max_dimension as f32 / height);
    if !scale.is_finite() || scale <= 0.0 {
        return None;
    }
    let render_width = (width * scale).round().clamp(1.0, max_dimension as f32);
    let render_height = (height * scale).round().clamp(1.0, max_dimension as f32);
    let offset_x = (max_dimension as f32 - render_width) * 0.5;
    let offset_y = (max_dimension as f32 - render_height) * 0.5;
    let mut pixmap = tiny_skia::Pixmap::new(max_dimension, max_dimension)?;
    let transform =
        tiny_skia::Transform::from_scale(scale, scale).post_translate(offset_x, offset_y);
    resvg::render(&tree, transform, &mut pixmap.as_mut());

    // Convert tiny-skia premultiplied RGBA to egui's straight-alpha format.
    let mut rgba = pixmap.data().to_vec();
    for pixel in rgba.chunks_exact_mut(4) {
        let alpha = pixel[3] as u16;
        if alpha == 0 {
            pixel[..3].fill(0);
        } else {
            for channel in &mut pixel[..3] {
                *channel = (((*channel as u16 * 255) + alpha / 2) / alpha).min(255) as u8;
            }
        }
    }

    Some(egui::ColorImage::from_rgba_unmultiplied(
        [max_dimension as usize, max_dimension as usize],
        &rgba,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cache_is_bounded_and_updates_recency() {
        let mut cache = ThemeTextureCache::default();
        let keys = (0..MAX_TEXTURE_CACHE_ENTRIES)
            .map(|index| ThemeTextureKey {
                theme_id: "test".to_owned(),
                mode: ThemeMode::Light,
                relative_path: PathBuf::from(format!("{index}.png")),
                fingerprint: index as u64,
                max_dimension: 128,
            })
            .collect::<Vec<_>>();
        for key in &keys {
            cache.insert(key.clone(), None);
        }

        // Touch the oldest entry so the next insert must evict the second one.
        assert!(matches!(cache.get(&keys[0]), Some(None)));
        cache.insert(
            ThemeTextureKey {
                theme_id: "test".to_owned(),
                mode: ThemeMode::Light,
                relative_path: PathBuf::from("new.png"),
                fingerprint: 99,
                max_dimension: 128,
            },
            None,
        );

        assert_eq!(cache.entries.len(), MAX_TEXTURE_CACHE_ENTRIES);
        assert!(cache.entries.iter().any(|(key, _)| key == &keys[0]));
        assert!(!cache.entries.iter().any(|(key, _)| key == &keys[1]));
    }

    #[test]
    fn svg_assets_keep_aspect_ratio_inside_the_bounded_texture() {
        let svg = br##"
            <svg xmlns="http://www.w3.org/2000/svg" width="24" height="12">
                <rect width="24" height="12" fill="#ffffff"/>
            </svg>
        "##;
        let image = rasterize_svg(svg, 64).expect("valid SVG should rasterize");
        assert_eq!(image.resolution(), [64, 64]);
        assert_eq!(image.pixels().len(), 64 * 64);
        assert!(image.pixels().iter().any(|pixel| pixel.a() > 0));
    }

    #[test]
    fn cached_failures_are_distinguished_from_cache_misses() {
        let key = ThemeTextureKey {
            theme_id: "test".to_owned(),
            mode: ThemeMode::Dark,
            relative_path: PathBuf::from("icon.svg"),
            fingerprint: 42,
            max_dimension: 192,
        };
        let mut cache = ThemeTextureCache::default();
        assert!(cache.get(&key).is_none());
        cache.insert(key.clone(), None);
        assert!(matches!(cache.get(&key), Some(None)));
    }
}
