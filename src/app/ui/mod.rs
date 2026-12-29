mod buttons;
use eframe::egui;
pub(crate) mod central_panel;
pub(crate) mod color_picker;
#[cfg(debug_assertions)]
pub(crate) mod debug_window;
mod desktop_menu_bar;
mod error_ui;
mod hamburger_ui;
mod help_window;
pub(crate) mod helpers;
mod info_panel;
pub(crate) mod inspect_overlay;
mod masonry_icon;
mod menus;
mod metainfo;
mod navigation_ui;
pub(crate) mod overlay;
mod svg_icons;
pub(crate) mod theme_assets;
mod toast;
pub(crate) mod tricks;
mod view_menu;
mod visibility_recovery;
mod welcome_ui;
mod window_frame;

pub(crate) use window_frame::{
    MAIN_WINDOW_DEFAULT_INNER_SIZE, MAIN_WINDOW_MIN_INNER_SIZE,
    main_window_caption_button_corner_radius, main_window_custom_surface_active,
    main_window_frame_corner_radius, main_window_frame_rect, main_window_surface_bottom_inset,
    main_window_surface_inset, main_window_surface_rect, main_window_surface_top_inset,
    native_decorations_enabled, refresh_main_window_shadow, show_main_window_frame,
    sync_native_window_decorations, uses_native_titlebar, window_frame_active_for_settings,
};

pub(crate) use crate::app::settings_menu::{render_settings_viewport, toggle_settings_menu};
pub(crate) use buttons::{AppButton, button, small_button, small_icon_button};
pub use desktop_menu_bar::{
    bump_help_window_generation, desktop_menu_bar_enabled, desktop_menu_bar_generation_for_help,
    desktop_menu_bar_height, desktop_menu_bar_in_custom_titlebar, render_desktop_menu_bar,
    render_desktop_menu_bar_in_titlebar, set_desktop_menu_bar_preference, uses_desktop_menu_bar,
};
pub(crate) use masonry_icon::{draw_home_icon, masonry_button, masonry_toggle_button};
pub(crate) use menus::AppMenu;
pub use overlay::{
    custom_titlebar_height, render_compare_header_controls, render_masonry_header,
    render_overlay_ui, reserve_custom_titlebar_space, toolbar_frame, update_overlay_visibility,
};
pub(crate) use svg_icons::{
    SvgIcon, favorite_svg_icon, paint_application_icon, paint_svg_icon, svg_icon_texture,
};
pub(crate) use toast::{notify, show_toasts};
pub(crate) use view_menu::switch_row;
pub(crate) use visibility_recovery::{
    render as render_visibility_recovery,
    render_secondary_viewport_shield as render_visibility_recovery_shield,
};

/// Return a viewport-local rectangle for effects that must stay attached to the
/// window. `ViewportInfo::inner_rect` can carry a desktop-space origin; using it
/// directly makes a backdrop's UV mapping shift when the native window moves.
pub(crate) fn tricks_backdrop_window_rect(
    ctx: &eframe::egui::Context,
    fallback: eframe::egui::Rect,
) -> eframe::egui::Rect {
    let size = ctx.input(|input| input.viewport().inner_rect.map(|rect| rect.size()));
    size.filter(|size| size.x.is_finite() && size.y.is_finite() && size.x > 0.0 && size.y > 0.0)
        .map(|size| eframe::egui::Rect::from_min_size(eframe::egui::Pos2::ZERO, size))
        .unwrap_or_else(|| {
            eframe::egui::Rect::from_min_size(eframe::egui::Pos2::ZERO, fallback.size())
        })
}

/// A small icon that sits inside a button or drop-down label.
pub(crate) fn icon_atom<'a>(icon: SvgIcon) -> egui::Atom<'a> {
    egui::Atom::paint(egui::Vec2::splat(16.0), move |ui, args| {
        paint_svg_icon(ui, args.rect, icon, ui.visuals().text_color());
    })
}
