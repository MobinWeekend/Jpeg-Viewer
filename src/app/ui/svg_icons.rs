//! Theme-tinted SVG assets for the application's custom UI icons.
//!
//! eframe/egui does not install an SVG loader by default. This small renderer
//! uses the `resvg` dependency already used by the image decoder, so the icon
//! assets stay as editable SVG files without adding another runtime dependency.

use crate::app::constants::ICON_RASTER_SIZE;
use eframe::egui;
use resvg::tiny_skia;

// Rasterize well above normal UI icon size, then downsample through egui's
// linear texture sampler. This produces cleaner diagonals at fractional UI scales.

/// Paint the same full-color PNG used by the native application window icon.
pub(crate) fn paint_application_icon(ui: &egui::Ui, rect: egui::Rect) {
    static TEXTURE_ID: std::sync::OnceLock<egui::Id> = std::sync::OnceLock::new();
    let texture_id =
        *TEXTURE_ID.get_or_init(|| egui::Id::unique("jpeg_viewer_application_icon_texture"));

    let texture = ui
        .ctx()
        .data(|data| data.get_temp::<egui::TextureHandle>(texture_id));
    let texture = texture.unwrap_or_else(|| {
        // Reuse the same decoded PNG pixels that are supplied to native OS
        // window icons. This keeps the Help/Settings branding identical and
        // avoids introducing another image-decoding path in the UI module.
        let icon = crate::application_window_icon_data();
        let color_image = egui::ColorImage::from_rgba_unmultiplied(
            [icon.width as usize, icon.height as usize],
            &icon.rgba,
        );
        let texture = ui.ctx().load_texture(
            "jpeg_viewer_application_icon",
            color_image,
            egui::TextureOptions::LINEAR,
        );
        ui.ctx()
            .data_mut(|data| data.insert_temp(texture_id, texture.clone()));
        texture
    });

    ui.painter().image(
        texture.id(),
        rect,
        egui::Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1.0, 1.0)),
        egui::Color32::WHITE,
    );
}

/// Declares the `SvgIcon` enum, its `source()` lookup, and the test-only
/// `ALL_SVG_ICONS` slice from a single table. Each variant is written once as
/// `Variant => "file-stem"`; the SVG path is built at compile time.
macro_rules! svg_icons {
    ($($variant:ident => $file:literal),* $(,)?) => {
        #[derive(Clone, Copy)]
        pub(crate) enum SvgIcon {
            $($variant,)*
        }

        impl SvgIcon {
            fn source(self) -> (&'static str, &'static [u8]) {
                match self {
                    $(Self::$variant => (
                        $file,
                        include_bytes!(concat!("../../../assets/icons/ui/", $file, ".svg")),
                    ),)*
                }
            }
        }

        #[cfg(test)]
        pub(crate) const ALL_SVG_ICONS: &[SvgIcon] = &[$(SvgIcon::$variant,)*];
    };
}

svg_icons! {
    AppLogo              => "app-logo",
    Hamburger            => "hamburger",
    NavigationPrevious   => "navigation-previous",
    NavigationNext       => "navigation-next",
    ZoomIn               => "zoom-in",
    ZoomOut              => "zoom-out",
    OneToOne             => "one-to-one",
    Fit                  => "fit",
    CaptionMinimize      => "caption-minimize",
    CaptionMaximize      => "caption-maximize",
    CaptionRestore       => "caption-restore",
    CaptionClose         => "caption-close",
    Eye                  => "eye",
    Undo                 => "undo",
    Redo                 => "redo",
    RotateLeft           => "rotate-left",
    RotateRight          => "rotate-right",
    FlipHorizontal       => "flip-horizontal",
    FlipVertical         => "flip-vertical",
    Crop                 => "crop",
    Resize               => "resize",
    Brightness           => "brightness",
    Contrast             => "contrast",
    Saturation           => "saturation",
    Hue                  => "hue",
    Fullscreen           => "fullscreen",
    Pin                  => "pin",
    Unpin                => "unpin",
    SidebarShow          => "sidebar-show",
    SidebarHide          => "sidebar-hide",
    Masonry              => "masonry",
    ReturnToViewer       => "return-to-viewer",
    Home                 => "home",
    ContextShare         => "context-share",
    ContextLocate        => "context-locate",
    ContextQueue         => "context-queue",
    ContextReorder       => "context-reorder",
    ContextArchive       => "context-archive",
    ContextCopyName      => "context-copy-name",
    ContextNewTab        => "context-new-tab",
    ContextCompare       => "context-compare",
    ContextCopy          => "context-copy",
    ContextMove          => "context-move",
    ContextDelete        => "context-delete",
    ContextEdit          => "context-edit",
    ContextOpenWith      => "context-open-with",
    ContextRename        => "context-rename",
    ContextCopyPath      => "context-copy-path",
    FavoriteStarOutline  => "favorite-star-outline",
    FavoriteStarFilled   => "favorite-star-filled",
    FavoriteHeartOutline => "favorite-heart-outline",
    FavoriteHeartFilled  => "favorite-heart-filled",
    OpenFile             => "open-file",
    Printer              => "printer",
    OpenFolder           => "open-folder",
    FolderTree           => "folder-tree",
    Wrap                 => "wrap",
    Inspect              => "inspect",
    Raw                  => "raw",
    Settings             => "settings",
    Help                 => "help",
    Exit                 => "exit",
    Slideshow            => "slideshow",
    SlideshowPause       => "slideshow-pause",
    Sleep                => "sleep",
    Interval             => "interval",
    Loop                 => "loop",
    Transition           => "transition",
    Motion               => "motion",
    Palette              => "palette",
    Layout               => "layout",
    General              => "general",
    Viewing              => "viewing",
    WindowFrame          => "window-frame",
    Cache                => "cache",
    Performance          => "performance",
    VirtualTexture       => "virtual-texture",
    Reset                => "reset",
    Updates              => "updates",
    SettingsFile         => "settings-file",
    Interface            => "interface",
    Input                => "input",
    MasonryFolder        => "masonry-folder",
    HomeStart            => "home-start",
    Image                => "image",
    Startup              => "startup",
}

impl SvgIcon {
    /// Stable external-theme semantic key for icons with a schema-v1 mapping.
    /// The application logo is intentionally excluded so a theme cannot
    /// replace JPEG Viewer's product identity.
    pub(crate) const fn theme_key(self) -> Option<&'static str> {
        match self {
            Self::Hamburger => Some("menu"),
            Self::NavigationPrevious => Some("back"),
            Self::NavigationNext => Some("forward"),
            Self::ZoomIn => Some("zoom_in"),
            Self::ZoomOut => Some("zoom_out"),
            Self::OneToOne => Some("one_to_one"),
            Self::Fit => Some("fit"),
            Self::CaptionMinimize => Some("minimize"),
            Self::CaptionMaximize => Some("maximize"),
            Self::CaptionRestore => Some("restore"),
            Self::CaptionClose => Some("close"),
            Self::Eye => Some("eye"),
            Self::Undo => Some("undo"),
            Self::Redo => Some("redo"),
            Self::RotateLeft => Some("rotate_left"),
            Self::RotateRight => Some("rotate_right"),
            Self::FlipHorizontal => Some("flip_horizontal"),
            Self::FlipVertical => Some("flip_vertical"),
            Self::Crop => Some("crop"),
            Self::Resize => Some("resize"),
            Self::Brightness => Some("brightness"),
            Self::Contrast => Some("contrast"),
            Self::Saturation => Some("saturation"),
            Self::Hue => Some("hue"),
            Self::Fullscreen => Some("fullscreen"),
            Self::Pin => Some("pin"),
            Self::Unpin => Some("unpin"),
            Self::SidebarShow => Some("sidebar_show"),
            Self::SidebarHide => Some("sidebar_hide"),
            Self::Masonry => Some("masonry"),
            Self::Home | Self::HomeStart => Some("home"),
            Self::ContextShare => Some("share"),
            Self::ContextLocate => Some("locate"),
            Self::ContextQueue => Some("queue"),
            Self::ContextReorder => Some("reorder"),
            Self::ContextArchive => Some("archive"),
            Self::ContextCopyName | Self::ContextCopy | Self::ContextCopyPath => Some("copy"),
            Self::ContextNewTab => Some("new_tab"),
            Self::ContextCompare => Some("compare"),
            Self::ContextMove => Some("move"),
            Self::ContextDelete => Some("delete"),
            Self::ContextEdit => Some("edit"),
            Self::ContextOpenWith => Some("open_with"),
            Self::ContextRename => Some("rename"),
            Self::FavoriteStarOutline | Self::FavoriteHeartOutline => Some("favorite_outline"),
            Self::FavoriteStarFilled | Self::FavoriteHeartFilled => Some("favorite_filled"),
            Self::OpenFile => Some("open"),
            Self::Printer => Some("printer"),
            Self::OpenFolder | Self::MasonryFolder => Some("folder"),
            Self::FolderTree => Some("folder_tree"),
            Self::Wrap => Some("wrap"),
            Self::Inspect => Some("inspect"),
            Self::Raw => Some("raw"),
            Self::Settings => Some("settings"),
            Self::Help => Some("help"),
            Self::Exit => Some("exit"),
            Self::Slideshow => Some("play"),
            Self::SlideshowPause => Some("pause"),
            Self::Sleep => Some("sleep"),
            Self::Interval => Some("interval"),
            Self::Loop => Some("loop"),
            Self::Transition => Some("transition"),
            Self::Motion => Some("motion"),
            Self::Palette => Some("palette"),
            Self::Layout => Some("layout"),
            Self::General => Some("general"),
            Self::Viewing => Some("viewing"),
            Self::WindowFrame => Some("window_frame"),
            Self::Cache => Some("cache"),
            Self::Performance => Some("performance"),
            Self::VirtualTexture => Some("virtual_texture"),
            Self::Reset => Some("reset"),
            Self::Updates => Some("updates"),
            Self::SettingsFile => Some("settings_file"),
            Self::Interface => Some("interface"),
            Self::Input => Some("input"),
            Self::Image => Some("image"),
            Self::Startup => Some("startup"),
            Self::AppLogo | Self::ReturnToViewer => None,
        }
    }
}

/// Select the configured favorite mark while keeping added/removed states distinct.
pub(crate) fn favorite_svg_icon(style: &str, filled: bool) -> SvgIcon {
    match (style, filled) {
        ("heart", false) => SvgIcon::FavoriteHeartOutline,
        ("heart", true) => SvgIcon::FavoriteHeartFilled,
        (_, false) => SvgIcon::FavoriteStarOutline,
        (_, true) => SvgIcon::FavoriteStarFilled,
    }
}

/// Paint an SVG icon into an existing rectangle without affecting layout.
/// The SVG is rasterized only once per egui context and the texture is reused.
pub(crate) fn paint_svg_icon(ui: &egui::Ui, rect: egui::Rect, icon: SvgIcon, tint: egui::Color32) {
    let side = rect.width().min(rect.height());
    if !side.is_finite() || side <= 0.0 {
        return;
    }

    let icon_rect = egui::Rect::from_center_size(rect.center(), egui::Vec2::splat(side));
    let Some(texture) = svg_icon_texture(ui.ctx(), icon) else {
        return;
    };

    egui::Image::from_texture((texture.id(), icon_rect.size()))
        .fit_to_exact_size(icon_rect.size())
        .tint(tint)
        .paint_at(ui, icon_rect);
}

pub(crate) fn svg_icon_texture(ctx: &egui::Context, icon: SvgIcon) -> Option<egui::TextureHandle> {
    if let Some(theme_key) = icon.theme_key() {
        if let Some(texture) = crate::ui_theme::active_theme_icon_texture(ctx, theme_key) {
            return Some(texture);
        }
    }
    icon_texture(ctx, icon)
}

fn icon_texture(ctx: &egui::Context, icon: SvgIcon) -> Option<egui::TextureHandle> {
    let (name, svg_bytes) = icon.source();
    let cache_id = egui::Id::unique(("jpeg_viewer_svg_icon", name));

    if let Some(texture) = ctx.data(|data| data.get_temp::<egui::TextureHandle>(cache_id)) {
        return Some(texture);
    }

    let image = rasterize_svg(svg_bytes)?;
    let texture = ctx.load_texture(
        format!("jpeg_viewer_svg_icon_{name}"),
        image,
        egui::TextureOptions::LINEAR,
    );

    ctx.data_mut(|data| data.insert_temp(cache_id, texture.clone()));

    Some(texture)
}

fn rasterize_svg(bytes: &[u8]) -> Option<egui::ColorImage> {
    let tree = crate::decoder::SvgDecoder::parse_tree(bytes).ok()?;
    let intrinsic_size = tree.size();
    if intrinsic_size.width() <= 0.0 || intrinsic_size.height() <= 0.0 {
        return None;
    }

    let scale = (ICON_RASTER_SIZE as f32 / intrinsic_size.width())
        .min(ICON_RASTER_SIZE as f32 / intrinsic_size.height());
    if !scale.is_finite() || scale <= 0.0 {
        return None;
    }
    let render_width = (intrinsic_size.width() * scale).round();
    let render_height = (intrinsic_size.height() * scale).round();
    let offset_x = (ICON_RASTER_SIZE as f32 - render_width) * 0.5;
    let offset_y = (ICON_RASTER_SIZE as f32 - render_height) * 0.5;
    let transform =
        tiny_skia::Transform::from_scale(scale, scale).post_translate(offset_x, offset_y);
    let mut pixmap = tiny_skia::Pixmap::new(ICON_RASTER_SIZE, ICON_RASTER_SIZE)?;
    resvg::render(&tree, transform, &mut pixmap.as_mut());

    // Take ownership and convert from tiny-skia's premultiplied format once.
    let rgba = pixmap.take_demultiplied();

    Some(egui::ColorImage::from_rgba_unmultiplied(
        [ICON_RASTER_SIZE as usize, ICON_RASTER_SIZE as usize],
        &rgba,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_embedded_ui_icon_parses_and_rasterizes() {
        for &icon in ALL_SVG_ICONS {
            let (name, bytes) = icon.source();
            assert!(
                rasterize_svg(bytes).is_some(),
                "SVG icon {name} did not rasterize"
            );
        }
    }
}
