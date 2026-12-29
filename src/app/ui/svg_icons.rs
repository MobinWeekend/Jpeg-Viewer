//! Theme-tinted SVG assets for the application's custom UI icons.
//!
//! eframe/egui does not install an SVG loader by default. This small renderer
//! uses the `resvg` dependency already used by the image decoder, so the icon
//! assets stay as editable SVG files without adding another runtime dependency.

use eframe::egui;
use resvg::tiny_skia;

// egui draws textures, not vector paths, so each icon is rendered from its SVG
// at exactly the number of physical pixels it covers. Nothing is resampled.

/// Largest icon texture side; far above any icon the UI draws.
const MAX_ICON_PIXELS: u32 = 512;

fn icon_pixels(ctx: &egui::Context, side_points: f32) -> u32 {
    ((side_points * ctx.pixels_per_point()).round() as u32).clamp(1, MAX_ICON_PIXELS)
}

/// Paint the full-color application logo from its SVG source. (The native
/// window icon stays a PNG: window systems only accept pixels.)
pub(crate) fn paint_application_icon(ui: &egui::Ui, rect: egui::Rect) {
    let px = icon_pixels(ui.ctx(), rect.width().min(rect.height()));
    let Some(texture) = icon_texture(ui.ctx(), SvgIcon::AppLogo, px) else {
        return;
    };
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
    ScrollStart          => "scroll-start",
    ScrollEnd            => "scroll-end",
    FillWidth            => "fill-width",
    ScrollUp             => "scroll-up",
    ScrollDown           => "scroll-down",
    SelectOn             => "select-on",
    SelectOff            => "select-off",
    BatchConvert         => "batch-convert",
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
    Map                  => "map",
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
            Self::Map => Some("map"),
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
            Self::ScrollStart | Self::ScrollEnd | Self::FillWidth => None,
            Self::ScrollUp | Self::ScrollDown => None,
            Self::SelectOn | Self::SelectOff | Self::BatchConvert => None,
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
/// Each pixel size is rendered once per egui context and the texture is reused.
pub(crate) fn paint_svg_icon(ui: &egui::Ui, rect: egui::Rect, icon: SvgIcon, tint: egui::Color32) {
    let side = rect.width().min(rect.height());
    if !side.is_finite() || side <= 0.0 {
        return;
    }

    let icon_rect = egui::Rect::from_center_size(rect.center(), egui::Vec2::splat(side));
    let Some(texture) = svg_icon_texture(ui.ctx(), icon, side) else {
        return;
    };

    egui::Image::from_texture((texture.id(), icon_rect.size()))
        .fit_to_exact_size(icon_rect.size())
        .tint(tint)
        .paint_at(ui, icon_rect);
}

pub(crate) fn svg_icon_texture(
    ctx: &egui::Context,
    icon: SvgIcon,
    side_points: f32,
) -> Option<egui::TextureHandle> {
    let px = icon_pixels(ctx, side_points);
    if let Some(theme_key) = icon.theme_key() {
        if let Some(texture) = crate::ui_theme::active_theme_icon_texture(ctx, theme_key, px) {
            return Some(texture);
        }
    }
    icon_texture(ctx, icon, px)
}

fn icon_texture(ctx: &egui::Context, icon: SvgIcon, px: u32) -> Option<egui::TextureHandle> {
    let (name, svg_bytes) = icon.source();
    let cache_id = egui::Id::unique(("jpeg_viewer_svg_icon", name, px));

    if let Some(texture) = ctx.data(|data| data.get_temp::<egui::TextureHandle>(cache_id)) {
        return Some(texture);
    }

    let image = rasterize_svg(svg_bytes, px)?;
    let texture = ctx.load_texture(
        format!("jpeg_viewer_svg_icon_{name}_{px}"),
        image,
        egui::TextureOptions::LINEAR,
    );

    ctx.data_mut(|data| data.insert_temp(cache_id, texture.clone()));

    Some(texture)
}

fn rasterize_svg(bytes: &[u8], px: u32) -> Option<egui::ColorImage> {
    let tree = crate::decoder::SvgDecoder::parse_tree(bytes).ok()?;
    let intrinsic_size = tree.size();
    if intrinsic_size.width() <= 0.0 || intrinsic_size.height() <= 0.0 {
        return None;
    }

    let scale = (px as f32 / intrinsic_size.width()).min(px as f32 / intrinsic_size.height());
    if !scale.is_finite() || scale <= 0.0 {
        return None;
    }
    let render_width = (intrinsic_size.width() * scale).round();
    let render_height = (intrinsic_size.height() * scale).round();
    let offset_x = (px as f32 - render_width) * 0.5;
    let offset_y = (px as f32 - render_height) * 0.5;
    let transform =
        tiny_skia::Transform::from_scale(scale, scale).post_translate(offset_x, offset_y);
    let mut pixmap = tiny_skia::Pixmap::new(px, px)?;
    resvg::render(&tree, transform, &mut pixmap.as_mut());

    // Take ownership and convert from tiny-skia's premultiplied format once.
    let rgba = pixmap.take_demultiplied();

    Some(egui::ColorImage::from_rgba_unmultiplied(
        [px as usize, px as usize],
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
                rasterize_svg(bytes, 24).is_some(),
                "SVG icon {name} did not rasterize"
            );
        }
    }
}
