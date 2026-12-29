//! Overlay UI components for the viewer

mod rename_warning;
mod resize_handles;
mod title_bar;
mod toolbar;
mod visibility;

pub(crate) use toolbar::apply_toolbar_foreground; // used by hamburger_ui
pub use toolbar::toolbar_frame;
pub use visibility::update_overlay_visibility; // used by hardcoded_input
// render_overlay_ui is defined below and is already public.

use crate::app::types::ViewerApp;
use eframe::egui;

/// Render the complete overlay UI
pub fn render_overlay_ui(app: &mut ViewerApp, ctx: &egui::Context) {
    const MENU_OFFSET: f32 = 8.0;
    let desktop_menu_bar = crate::app::ui::uses_desktop_menu_bar(ctx);
    let (maximized, fullscreen) = ctx.input(|input| {
        (
            input.viewport().maximized.unwrap_or(false),
            input.viewport().fullscreen.unwrap_or(false),
        )
    });
    // Keep fullscreen distinct from ordinary maximization: Windows 11 can
    // otherwise retain rounded top corners on a borderless fullscreen HWND.
    crate::ui_theme::platform_backdrop::set_native_window_fullscreen(fullscreen);
    crate::ui_theme::platform_backdrop::set_native_window_shape(
        crate::ui_theme::native_window_rounding_enabled(app.settings_manager.get(), ctx),
        maximized || fullscreen || crate::ui_theme::platform_backdrop::window_is_tiled(),
    );
    let custom_titlebar = !crate::app::ui::uses_native_titlebar(app.settings_manager.get())
        && !fullscreen
        && crate::ui_theme::custom_titlebar_navigation_enabled(app.settings_manager.get(), ctx);
    // With native decorations, Home keeps its landing-page navigation available;
    // in other workspaces the floating controls follow the navigation auto-hide state.
    let native_window_titlebar = crate::app::ui::uses_native_titlebar(app.settings_manager.get());
    if desktop_menu_bar
        && ((!fullscreen && !native_window_titlebar) || app.is_home_surface_active())
    {
        app.hamburger_menu_open = false;
    }
    // The edge drawer is a fallback for layouts where the custom title bar does
    // not host the sidebar toggle. Fullscreen places it beside the hamburger when
    // that menu is available, retaining the edge handle only on menu-less surfaces.
    let placement = crate::ui_theme::resolve_main_ui_placement(
        &app.settings_manager.get().main_ui_placement_preference,
        ctx,
    );
    // Rename is a modal action, not an overlay control: keep it available even
    // when the user hides the viewer overlays or the file sidebar.
    crate::app::queues::render_rename_dialog(app, ctx);
    if !app.overlay_visible {
        // Native-titlebar navigation auto-hides with the rest of the toolbar. Home
        // is the exception: its navigation entry points remain available.
        if native_window_titlebar
            && !fullscreen
            && app.is_home_surface_active()
            && !desktop_menu_bar
        {
            // Home remains a navigable landing surface even when image overlays are
            // hidden; other workspaces do not leave floating navigation buttons behind.
            let central_rect = app.main_view_rect(ctx);
            render_main_surface_navigation_controls(
                app,
                ctx,
                egui::pos2(
                    central_rect.left() + MENU_OFFSET,
                    get_menu_offset_y(app, ctx),
                ),
            );
        }
        // Theme-enabled desktop menu bars remain visible, even while the floating
        // viewer controls are hidden. Their application menu must remain usable.
        if app.hamburger_menu_open
            && (!desktop_menu_bar || custom_titlebar || native_window_titlebar)
        {
            render_hamburger_menu(app, ctx, placement);
        }
        render_window_edge_resize_handles(app, ctx);
        return;
    }

    // The titlebar owns the sidebar toggle both when navigation is integrated
    // there and when a theme places its desktop menu in that same row (COSMIC,
    // GNOME, and similar layouts). Fullscreen toolbar/tab-strip rows own it when
    // they also show the hamburger; otherwise keep the edge handle as a fallback.
    let fullscreen = ctx.input(|input| input.viewport().fullscreen.unwrap_or(false));
    let titlebar_hosts_sidebar = !native_window_titlebar
        && !fullscreen
        && (custom_titlebar || crate::app::ui::desktop_menu_bar_in_custom_titlebar(app, ctx));
    let fullscreen_has_navigation_menu = app.workspace_tab_strip_hosts_hamburger(ctx)
        || !app.active_workspace_hides_image_navigation();
    // Masonry and Compare put these controls in their own header row.
    // A desktop menu bar, or the title bar holding it, has the sidebar button.
    if !desktop_menu_bar
        && !has_workspace_header(app)
        && should_render_sidebar_drawer_button(
            native_window_titlebar,
            fullscreen,
            titlebar_hosts_sidebar,
            fullscreen_has_navigation_menu,
        )
    {
        render_sidebar_drawer_button(app, ctx);
    }

    let is_fullscreen = ctx.input(|input| input.viewport().fullscreen.unwrap_or(false));
    let menu_offset_y = if placement == "full_width_top" {
        let base = if is_fullscreen && app.workspace_tab_strip_visible(ctx) {
            // Fullscreen's tab row reserves the first 40px of the central view.
            52.0
        } else if is_fullscreen {
            // With only the primary Viewer tab, the workspace strip is hidden.
            MENU_OFFSET
        } else {
            let chrome = if crate::app::ui::uses_desktop_menu_bar(ctx) {
                crate::app::ui::desktop_menu_bar_height(ctx) + 2.0
            } else if !crate::app::ui::uses_native_titlebar(&app.settings_manager.settings) {
                crate::app::ui::custom_titlebar_height(ctx) + 2.0
            } else {
                2.0
            };
            chrome
                + if app.workspace_tab_strip_visible(ctx) {
                    44.0
                } else {
                    0.0
                }
        };
        base + crate::app::ui::main_window_surface_top_inset(ctx)
    } else {
        get_menu_offset_y(app, ctx)
    };

    // Hamburger button
    // render_hamburger_button(app, ctx, menu_offset_y);

    // Z-order contract: the image and sidebars are built in the central layout
    // before this module runs. Toolbar Areas use egui::Order::Foreground, keeping
    // navigation above the main view and both sidebars. The full-width layout menu-bar height is
    // included in `menu_offset_y`, so its toolbar sits below (never over) that bar.
    // All overlay widths and offsets use the same authoritative rectangle as
    // Masonry and Compare. CentralPanel has already removed docked sidebars.
    let central_rect = app.main_view_rect(ctx);
    let central_left = central_rect.left();
    let central_width = app.main_view_width(ctx);
    let toolbar_left = central_left + MENU_OFFSET;
    let toolbar_width = (central_width - MENU_OFFSET * 2.0).max(0.0);
    let hide_image_navigation = app.active_workspace_hides_image_navigation();
    if !hide_image_navigation {
        crate::app::edge_button::show_image_navigation(app, ctx);
    }

    if hide_image_navigation {
        if has_workspace_header(app) {
            // Drawn by render_workspace_header, inside the layout.
        } else if crate::app::ui::uses_native_titlebar(app.settings_manager.get())
            && !is_fullscreen
            && !desktop_menu_bar
        {
            render_main_surface_navigation_controls(
                app,
                ctx,
                egui::pos2(central_left + MENU_OFFSET, menu_offset_y),
            );
        } else if !custom_titlebar
            && !is_fullscreen
            && !desktop_menu_bar
            && !app.workspace_tab_strip_hosts_hamburger(ctx)
        {
            // The non-image workspace surfaces use the same hamburger/Masonry
            // navigation row as Home whenever these controls are visible.
            render_main_surface_navigation_controls(
                app,
                ctx,
                egui::pos2(central_left + MENU_OFFSET, menu_offset_y),
            );
        }
    } else {
        if custom_titlebar {
            toolbar::render_bottom_toolbar(app, ctx, toolbar_left, toolbar_width);
        } else if placement == "native" {
            toolbar::render_top_toolbar(app, ctx, toolbar_left, menu_offset_y, toolbar_width);
            toolbar::render_bottom_toolbar(app, ctx, toolbar_left, toolbar_width);
        } else if placement == "full_width_top" {
            if central_width >= 136.0 {
                toolbar::render_positioned_toolbar(
                    app,
                    ctx,
                    placement,
                    toolbar_left,
                    toolbar_width,
                    menu_offset_y,
                );
            }
        } else {
            let center_offset_x = app.main_view_center_offset_x(ctx);
            if central_width >= 136.0 {
                toolbar::render_positioned_toolbar(
                    app,
                    ctx,
                    placement,
                    center_offset_x,
                    toolbar_width,
                    menu_offset_y,
                );
            }
        }
        let right_gap = app.main_view_right_gap(ctx);
        toolbar::render_bottom_right_toolbar(app, ctx, right_gap + MENU_OFFSET);
    }

    // Inspect controls belong to normal image navigation, not the Masonry browser.
    if app.inspect_mode && !hide_image_navigation {
        crate::app::ui::inspect_overlay::render_inspect_window(app, ctx, menu_offset_y + 48.0);
    }

    // Render the popup after the toolbar so it can use the button's actual screen rect.
    if !desktop_menu_bar || is_fullscreen || native_window_titlebar {
        render_hamburger_menu(app, ctx, placement);
    }

    // Rename warning
    rename_warning::rename_warning(app, ctx);

    // Render resize hit areas last. This matters for the four generous corner targets:
    // the top corners intentionally occupy part of the custom title-bar area and must
    // receive pointer drags before the title-bar drag region or caption UI.
    render_window_edge_resize_handles(app, ctx);
}

fn render_window_edge_resize_handles(app: &ViewerApp, ctx: &egui::Context) {
    let settings = app.settings_manager.get();
    // These are window-edge handles, not frame handles: keep them available
    // when the app has no native decorations even if the desktop/OS switch or
    // Window Frame setting disables the decorative parent surface. When native
    // decorations are enabled, the OS already owns edge resizing.
    let (maximized, fullscreen, minimized) = ctx.input(|input| {
        (
            input.viewport().maximized.unwrap_or(false),
            input.viewport().fullscreen.unwrap_or(false),
            input.viewport().minimized.unwrap_or(false),
        )
    });
    if !should_render_window_edge_resize_handles(
        crate::app::ui::native_decorations_enabled(settings),
        app.window_mouse_operation_active,
        maximized,
        fullscreen,
        minimized,
    ) {
        return;
    }
    let thickness = settings.custom_window_frame_thickness;
    let visuals = ctx.global_style().visuals.clone();
    let border = crate::ui_theme::active_theme_paint_tokens(ctx)
        .map(|tokens| tokens.palette_border)
        .unwrap_or(visuals.window_stroke.color);
    resize_handles::render_resize_handles(
        ctx,
        thickness,
        border,
        !crate::app::ui::uses_native_titlebar(settings),
    );
}

fn should_render_window_edge_resize_handles(
    native_decorations_enabled: bool,
    mouse_operation_active: bool,
    maximized: bool,
    fullscreen: bool,
    minimized: bool,
) -> bool {
    !native_decorations_enabled
        && !mouse_operation_active
        && !maximized
        && !fullscreen
        && !minimized
}

#[cfg(test)]
mod resize_handle_visibility_tests {
    use super::should_render_window_edge_resize_handles;

    #[test]
    fn resize_handles_remain_available_without_a_decorative_frame() {
        // A frameless window with no native decorations still needs app-owned
        // edge hit targets even when the decorative parent surface is disabled.
        assert!(should_render_window_edge_resize_handles(
            false, false, false, false, false
        ));
    }

    #[test]
    fn native_decorations_keep_resize_handling_os_owned() {
        assert!(!should_render_window_edge_resize_handles(
            true, false, false, false, false
        ));
    }

    #[test]
    fn resize_handles_are_hidden_during_window_operations_and_non_resizable_states() {
        assert!(!should_render_window_edge_resize_handles(
            false, true, false, false, false
        ));
        assert!(!should_render_window_edge_resize_handles(
            false, false, true, false, false
        ));
        assert!(!should_render_window_edge_resize_handles(
            false, false, false, true, false
        ));
        assert!(!should_render_window_edge_resize_handles(
            false, false, false, false, true
        ));
    }
}

/*
pub fn render_hamburger_button(app: &mut ViewerApp, ctx: &egui::Context) {
    overlay_area(
        "hamburger_button",
        egui::Align2::LEFT_TOP,
        egui::vec2(0.0, 0.0),
    )
    .show(ctx, |ui| app.render_hamburger_ui(ui));
}
 */

fn should_render_sidebar_drawer_button(
    native_window_titlebar: bool,
    fullscreen: bool,
    custom_titlebar_has_sidebar: bool,
    fullscreen_has_navigation_menu: bool,
) -> bool {
    if fullscreen {
        !fullscreen_has_navigation_menu
    } else {
        native_window_titlebar || !custom_titlebar_has_sidebar
    }
}

/// Navigation actions for non-image surfaces. Keep the hamburger and Masonry
/// controls in one row wherever this entry point is shown, independent of whether
/// the window uses native or custom decorations. A desktop menu bar hosts its own
/// entry points, so this row is not duplicated in that configuration.
fn render_main_surface_navigation_controls(
    app: &mut ViewerApp,
    ctx: &egui::Context,
    position: egui::Pos2,
) {
    if crate::app::ui::uses_desktop_menu_bar(ctx) {
        return;
    }

    // Keep this navigation group inside the rounded surface in every non-image
    // workspace. Home and the other views share the same hit targets and inset.
    let unframed_custom_titlebar =
        !crate::app::ui::uses_native_titlebar(app.settings_manager.get());

    egui::Area::new(egui::Id::unique("main_surface_navigation_controls"))
        .order(egui::Order::Foreground)
        .fixed_pos(position)
        .constrain_to(crate::app::ui::main_window_surface_rect(ctx))
        .show(ctx, |ui| {
            if unframed_custom_titlebar {
                render_main_surface_navigation_row(app, ui);
            } else {
                toolbar::toolbar_frame_mode(ctx, true)
                    .show(ui, |ui| render_main_surface_navigation_row(app, ui));
            }
        });
}

fn render_main_surface_navigation_row(app: &mut ViewerApp, ui: &mut egui::Ui) {
    let base_foreground = ui.visuals().text_color();
    let accent = crate::ui_theme::main_accent_color(ui.ctx());
    let hover_mix = crate::ui_theme::active_theme_paint_tokens(ui.ctx())
        .map(|tokens| tokens.accent_hover_mix)
        .unwrap_or(0.38);
    crate::ui_theme::apply_accent_foreground_hover(ui, base_foreground, accent, hover_mix);
    ui.horizontal(|ui| {
        app.render_hamburger_ui(ui);
        if app.masonry_toggle_available() {
            let active =
                app.workspace.active_kind() == crate::app::workspace::WorkspaceTabKind::Masonry;
            let toggle = crate::app::ui::masonry_toggle_button(ui, active, true, 30.0)
                .on_hover_text(if active {
                    "Return to Viewer"
                } else {
                    "Open current entries in Masonry"
                });
            if toggle.clicked() {
                app.activate_masonry_from_navigation_button();
            }
        }
    });
}

/// Masonry and Compare fill the central view with things to click, so their
/// controls take a row of their own instead of floating over that content.
fn has_workspace_header(app: &ViewerApp) -> bool {
    use crate::app::workspace::WorkspaceTabKind;
    matches!(
        app.workspace.active_kind(),
        WorkspaceTabKind::Masonry | WorkspaceTabKind::Compare
    )
}

/// Menu and sidebar controls of Masonry and Compare. They are part of the
/// layout, so they never cover content and neither fullscreen nor navigation
/// auto-hide removes them. Returns which of the two still need a place: those
/// hosted by the title bar, menu bar or tab strip are left out.
fn workspace_controls_needed(app: &ViewerApp, ctx: &egui::Context) -> (bool, bool) {
    let fullscreen = ctx.input(|input| input.viewport().fullscreen.unwrap_or(false));
    let native = crate::app::ui::uses_native_titlebar(app.settings_manager.get());
    let desktop_menu_bar = crate::app::ui::uses_desktop_menu_bar(ctx);
    let custom_titlebar = !native
        && !fullscreen
        && crate::ui_theme::custom_titlebar_navigation_enabled(app.settings_manager.get(), ctx);
    let strip_has_menu = app.workspace_tab_strip_hosts_hamburger(ctx);
    let titlebar_has_sidebar = !native
        && !fullscreen
        && (custom_titlebar || crate::app::ui::desktop_menu_bar_in_custom_titlebar(app, ctx));

    let navigation = !desktop_menu_bar && !custom_titlebar && !strip_has_menu;
    let sidebar = !desktop_menu_bar
        && should_render_sidebar_drawer_button(
            native,
            fullscreen,
            titlebar_has_sidebar,
            strip_has_menu,
        );
    (navigation, sidebar)
}

/// Masonry's header row, above the grid.
pub fn render_masonry_header(app: &mut ViewerApp, ui: &mut egui::Ui, ctx: &egui::Context) {
    let (navigation, sidebar) = workspace_controls_needed(app, ctx);
    if !navigation && !sidebar {
        return;
    }

    egui::Frame::new()
        // Lines the group up with the tiles under it.
        .inner_margin(egui::Margin {
            left: 16,
            right: 16,
            top: 6,
            bottom: 4,
        })
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                toolbar::toolbar_frame_mode(ctx, true).show(ui, |ui| {
                    ui.horizontal(|ui| {
                        if sidebar {
                            render_header_sidebar_toggle(app, ui);
                        }
                        if navigation {
                            render_main_surface_navigation_row(app, ui);
                        }
                    });
                });
            });
        });
}

/// Compare already has a toolbar, so its controls lead that row. Its own
/// Masonry button makes the Masonry toggle unnecessary.
pub fn render_compare_header_controls(app: &mut ViewerApp, ui: &mut egui::Ui, ctx: &egui::Context) {
    let (navigation, sidebar) = workspace_controls_needed(app, ctx);
    if sidebar {
        render_header_sidebar_toggle(app, ui);
    }
    if navigation {
        app.render_hamburger_ui(ui);
    }
    if navigation || sidebar {
        ui.separator();
    }
}

fn render_header_sidebar_toggle(app: &mut ViewerApp, ui: &mut egui::Ui) {
    let open = app.settings_manager.get().show_file_sidebar;
    let (rect, response) = ui.allocate_exact_size(egui::Vec2::splat(30.0), egui::Sense::click());
    if response.hovered() || open {
        let visuals = &ui.visuals().widgets;
        let fill = if response.hovered() {
            visuals.hovered.weak_bg_fill
        } else {
            visuals.inactive.weak_bg_fill
        };
        let radius = crate::ui_theme::square_corner_radius(ui.ctx());
        ui.painter().rect_filled(rect, radius, fill);
    }
    crate::app::ui::helpers::paint_sidebar_drawer_icon(ui, rect, !open);
    let response = response.on_hover_text(if open {
        "Hide sidebar (F3)"
    } else {
        "Show sidebar (F3)"
    });
    if response.clicked() {
        let _ = app.settings_manager.update(|settings| {
            settings.show_file_sidebar = !open;
        });
        ui.ctx().request_repaint();
    }
}

fn render_sidebar_drawer_button(app: &mut ViewerApp, ctx: &egui::Context) {
    const DRAWER_WIDTH: f32 = 26.0;
    const DRAWER_HEIGHT: f32 = 48.0;

    let sidebar_open = app.settings_manager.get().show_file_sidebar;
    let surface_rect = crate::app::ui::main_window_surface_rect(ctx);
    let viewport_size = surface_rect.size();
    // Closed: flush with the main surface edge. Open: flush with the inner/right edge of
    // the left sidebar so the same affordance closes the drawer.
    let x = if sidebar_open {
        (app.sidebar_actual_width - DRAWER_WIDTH).max(0.0)
    } else {
        0.0
    };
    let y = (viewport_size.y * 0.25 - DRAWER_HEIGHT * 0.5).max(0.0);

    egui::Area::new(egui::Id::unique("sidebar_drawer_handle"))
        .order(egui::Order::Foreground)
        .fixed_pos(surface_rect.min + egui::vec2(x, y))
        .constrain_to(surface_rect)
        .show(ctx, |ui| {
            let (rect, response) = ui.allocate_exact_size(
                egui::vec2(DRAWER_WIDTH, DRAWER_HEIGHT),
                egui::Sense::click(),
            );
            let visuals = ui.visuals().clone();
            let tokens = crate::ui_theme::active_theme_paint_tokens(ctx);
            let fill = tokens
                .as_ref()
                .map(|tokens| match tokens.sidebar_background {
                    crate::ui_theme::external::ThemeSidebarBackground::Panel => {
                        tokens.palette_panel
                    }
                    crate::ui_theme::external::ThemeSidebarBackground::MainView => {
                        let settings = app.settings_manager.get();
                        crate::ui_theme::main_view_surface_color(
                            ctx,
                            &settings.main_view_background,
                            settings.main_view_background_opacity,
                        )
                    }
                })
                .unwrap_or(visuals.panel_fill);
            let radius = crate::ui_theme::square_corner_radius(ui.ctx());
            ui.painter().rect_filled(rect, radius, fill);
            let border_style = tokens
                .as_ref()
                .map(|tokens| tokens.widget_border_style)
                .unwrap_or(crate::ui_theme::ThemeBorderStyle::Solid);
            match border_style {
                crate::ui_theme::ThemeBorderStyle::None => {}
                crate::ui_theme::ThemeBorderStyle::Beveled
                    if tokens.as_ref().is_some_and(|tokens| tokens.bevel.is_some()) =>
                {
                    crate::ui_theme::paint_theme_bevel(ui, rect, sidebar_open);
                }
                crate::ui_theme::ThemeBorderStyle::Beveled
                | crate::ui_theme::ThemeBorderStyle::Solid => {
                    ui.painter().rect_stroke(
                        rect,
                        radius,
                        egui::Stroke::new(1.0, visuals.widgets.noninteractive.bg_stroke.color),
                        egui::StrokeKind::Inside,
                    );
                }
            }
            crate::app::ui::helpers::paint_sidebar_drawer_icon(ui, rect, !sidebar_open);
            let response = response.on_hover_text(if sidebar_open {
                "Hide sidebar (F3)"
            } else {
                "Show sidebar (F3)"
            });
            if response.clicked() {
                let _ = app.settings_manager.update(|settings| {
                    settings.show_file_sidebar = !sidebar_open;
                });
                ctx.request_repaint();
            }
        });
}

fn render_hamburger_menu(app: &mut ViewerApp, ctx: &egui::Context, placement: &str) {
    if !app.hamburger_menu_open {
        return;
    }

    let button_rect = app
        .hamburger_button_rect
        .unwrap_or_else(|| egui::Rect::from_min_size(egui::pos2(8.0, 8.0), egui::vec2(58.0, 28.0)));
    let popup_gap = 6.0;
    // A desktop menu-bar button always opens downward. The bottom-floating toolbar
    // opens upward only when the original floating button is still in use.
    let opens_above = !crate::app::ui::uses_desktop_menu_bar(ctx) && placement == "floating_bottom";
    let position = if opens_above {
        egui::pos2(button_rect.left(), button_rect.top() - popup_gap)
    } else {
        egui::pos2(button_rect.left(), button_rect.bottom() + popup_gap)
    };
    let pivot = if opens_above {
        egui::Align2::LEFT_BOTTOM
    } else {
        egui::Align2::LEFT_TOP
    };

    egui::Area::new(egui::Id::unique("hamburger_menu"))
        .order(egui::Order::Foreground)
        .fixed_pos(position)
        .pivot(pivot)
        .constrain_to(crate::app::ui::main_window_surface_rect(ctx))
        .show(ctx, |ui| app.render_hamburger_menu_ui(ctx, ui));
}

fn get_menu_offset_y(app: &ViewerApp, ctx: &egui::Context) -> f32 {
    const MENU_OFFSET: f32 = 8.0;

    let fullscreen = ctx.input(|input| input.viewport().fullscreen.unwrap_or(false));
    if fullscreen {
        if app.workspace_tab_strip_visible(ctx) {
            // The fullscreen workspace tab row reserves the first 40px of the central view.
            MENU_OFFSET + 44.0
        } else {
            MENU_OFFSET
        }
    } else {
        let base = if crate::app::ui::uses_desktop_menu_bar(ctx) {
            // Use the sum of the actually rendered top rows; inline menu/titlebar
            // mode is counted only once by desktop_menu_bar_height().
            crate::app::ui::desktop_menu_bar_height(ctx) + 2.0
        } else if crate::app::ui::uses_native_titlebar(&app.settings_manager.settings) {
            MENU_OFFSET
        } else {
            crate::app::ui::custom_titlebar_height(ctx) + (MENU_OFFSET / 2.0)
        };
        base + (if app.workspace_tab_strip_visible(ctx) {
            44.0
        } else {
            0.0
        }) + crate::app::ui::main_window_surface_top_inset(ctx)
    }
}

/// Helper to create an overlay area – used internally by child modules.
pub fn overlay_area(
    id: &'static str,
    anchor: egui::Align2,
    offset: egui::Vec2,
    ctx: &egui::Context,
) -> egui::Area {
    egui::Area::new(egui::Id::unique(id))
        .order(egui::Order::Foreground)
        .anchor(anchor, offset)
        .constrain_to(crate::app::ui::main_window_surface_rect(ctx))
}

/// Reserve the top layout strip for a custom title bar before docked panels are drawn.
pub fn reserve_custom_titlebar_space(app: &mut ViewerApp, ui: &mut egui::Ui, ctx: &egui::Context) {
    title_bar::reserve_layout_space(app, ui, ctx);
}

pub fn custom_titlebar_height(ctx: &egui::Context) -> f32 {
    title_bar::custom_titlebar_height(ctx)
}

#[cfg(test)]
mod sidebar_drawer_visibility_tests {
    use super::should_render_sidebar_drawer_button;

    #[test]
    fn custom_titlebar_owns_the_drawer_in_windowed_mode() {
        assert!(!should_render_sidebar_drawer_button(
            false, false, true, false
        ));
    }

    #[test]
    fn fullscreen_moves_the_drawer_before_the_hamburger() {
        assert!(!should_render_sidebar_drawer_button(
            false, true, false, true
        ));
        assert!(!should_render_sidebar_drawer_button(
            false, true, true, true
        ));
        assert!(!should_render_sidebar_drawer_button(
            true, true, false, true
        ));
    }

    #[test]
    fn fullscreen_keeps_the_edge_handle_when_no_menu_is_available() {
        assert!(should_render_sidebar_drawer_button(
            false, true, false, false
        ));
        assert!(should_render_sidebar_drawer_button(
            false, true, true, false
        ));
    }

    #[test]
    fn native_titlebar_and_unhosted_custom_titlebar_keep_the_drawer() {
        assert!(should_render_sidebar_drawer_button(
            true, false, false, false
        ));
        assert!(should_render_sidebar_drawer_button(
            false, false, false, false
        ));
    }
}
