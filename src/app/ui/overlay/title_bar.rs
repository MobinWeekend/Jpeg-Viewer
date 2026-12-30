//! Custom title bar used when native window decorations are disabled.
//!
//! The title bar is rendered inside its own top panel, so the reserved layout
//! height and the visible/hit-testable chrome are always identical.
use crate::app::constants::BTN_GSIZE;
use crate::app::types::ViewerApp;
use crate::app::ui::{SvgIcon, paint_svg_icon};
use eframe::egui;

const CUSTOM_TITLEBAR_LAYOUT_HEIGHT_ID: &str = "jpeg_viewer_custom_titlebar_layout_height";

enum CaptionControl {
    Minimize,
    Maximize,
    Close,
}

/// Render and reserve the custom title bar in one top-panel pass. Keeping the
/// chrome inside the reservation prevents its frame, controls, or hover hitboxes
/// from extending into the desktop menu bar or main view.
pub fn custom_titlebar_height(ctx: &egui::Context) -> f32 {
    ctx.data(|data| {
        data.get_temp::<f32>(egui::Id::unique(CUSTOM_TITLEBAR_LAYOUT_HEIGHT_ID))
            .unwrap_or(0.0)
    })
}

pub fn reserve_layout_space(app: &mut ViewerApp, ui: &mut egui::Ui, ctx: &egui::Context) {
    if crate::app::ui::uses_native_titlebar(app.settings_manager.get())
        || ctx.input(|input| input.viewport().fullscreen.unwrap_or(false))
    {
        // Clear only when this frame genuinely stops rendering the custom
        // titlebar. Clearing on every frame would discard native hover state
        // while the mouse is stationary over the maximize button.
        crate::ui_theme::platform_backdrop::set_native_maximize_button_hit_rect(ctx, None, 1.0);
        crate::ui_theme::platform_backdrop::set_native_caption_buttons_hit_rect(None, 1.0);
        // Clear cached geometry when the custom title bar is not being rendered;
        // otherwise callers can mistake an old windowed height for live layout.
        ctx.data_mut(|data| {
            data.insert_temp(egui::Id::unique(CUSTOM_TITLEBAR_LAYOUT_HEIGHT_ID), 0.0_f32);
        });
        return;
    }

    let theme_tokens = crate::ui_theme::active_theme_paint_tokens(ctx);
    let classic_titlebar = theme_tokens.as_ref().is_some_and(|tokens| {
        tokens.titlebar_style == crate::ui_theme::ThemeTitlebarStyle::Classic
            || tokens.caption_button_style == crate::ui_theme::ThemeCaptionButtonStyle::Classic
    });
    // The titlebar style, rather than the theme's identity, selects the generic
    // classic or integrated caption-control geometry.
    let (panel_margin, button_size) = if classic_titlebar {
        (egui::Margin::same(4), egui::vec2(24.0, 24.0))
    } else {
        (
            egui::Margin {
                left: 0,
                right: 0,
                top: 0,
                bottom: 3,
            }, // all around margin
            egui::vec2(BTN_GSIZE * 1.99, BTN_GSIZE * 1.6),
        )
    };
    let mut maximize_button_rect = None;
    let mut caption_buttons_rect = None;
    let panel_response = egui::Panel::top("jpeg_viewer_custom_titlebar")
        // the look of the title bar
        .show_separator_line(false)
        .frame(
            egui::Frame::new()
                .fill(egui::Color32::TRANSPARENT)
                .inner_margin(egui::Margin {
                    left: -1,
                    right: -1,
                    top: -1,
                    bottom: 0,
                })
                .stroke(egui::Stroke::NONE),
        )
        .show(ui, |panel_ui| {
            let window_width = panel_ui.available_width().max(0.0);
            panel_ui.set_min_width(window_width);
            panel_ui.set_max_width(window_width);
            //panel_ui.set_clip_rect(panel_ui.max_rect());

            if ctx.input(|input| input.viewport().minimized.unwrap_or(false)) {
                maximize_button_rect = None;
                return;
            }

            // Resize hit areas live on the outer edge and must not reserve layout
            // width. The left inset keeps the first title-bar control clear of the
            // top-left resize strip; the caption controls themselves reach the
            // top and right edges of the reserved panel.
            if !window_width.is_finite() || window_width <= 0.0 {
                return;
            }

            let settings = app.settings_manager.get();
            let custom_surface_active = crate::app::ui::main_window_custom_surface_active(ctx);
            // Resolve the title-bar color from Appearance settings. The
            // Follow-main-view option returns the exact same color that the
            // parent frame used previously; alternate modes paint a distinct
            // theme-neutral or accent surface over the title-bar row.
            let titlebar_color_mode = crate::ui_theme::title_bar_color_mode(settings, ctx);
            let titlebar_follows_main_view = titlebar_color_mode == "main_view";
            let background = crate::ui_theme::title_bar_surface_color_for_settings(ctx, settings);
            let maximized = ctx.input(|input| input.viewport().maximized.unwrap_or(false));
            let fullscreen = ctx.input(|input| input.viewport().fullscreen.unwrap_or(false));
            let radius = if custom_surface_active {
                crate::app::ui::main_window_frame_corner_radius(ctx)
            } else if maximized || fullscreen {
                egui::CornerRadius::ZERO
            } else {
                crate::ui_theme::titlebar_corner_radius(ctx)
            };
            let visuals = ctx.global_style().visuals.clone();
            let foreground = theme_tokens
                .as_ref()
                .and_then(|tokens| tokens.titlebar_foreground)
                .map(|preferred| crate::ui_theme::ensure_theme_text_contrast(preferred, background))
                .unwrap_or_else(|| {
                    if crate::ui_theme::contrast_prefers_light_text(background) {
                        egui::Color32::WHITE
                    } else {
                        egui::Color32::BLACK
                    }
                });

            // Paint the entire reserved panel, not just the inner row frame. This
            // prevents the transparent top-panel remainder from appearing as a
            // second dark/black strip beneath the visible title-bar controls.
            // `panel_ui.max_rect()` is the rectangle actually reserved by this
            // top panel. Use it instead of a window rectangle that is not in
            // scope here; it also follows the panel's current viewport geometry.
            let panel_rect = panel_ui.max_rect();
            // In Follow-main-view mode the parent already paints this exact
            // color. Do not layer a second translucent copy over it. Other
            // title-bar modes need their own fill even inside the custom shell.
            let paint_titlebar_surface = !custom_surface_active || !titlebar_follows_main_view;
            if paint_titlebar_surface {
                let (fill_rect, fill_radius) = if custom_surface_active {
                    let frame_rect = crate::app::ui::main_window_frame_rect(ctx);
                    let border_inset = visuals.window_stroke.width.max(1.0);
                    let bottom = panel_rect.bottom().min(frame_rect.bottom() - border_inset);
                    let fill_rect = egui::Rect::from_min_max(
                        egui::pos2(
                            frame_rect.left() + border_inset,
                            frame_rect.top() + border_inset,
                        ),
                        egui::pos2(frame_rect.right() - border_inset, bottom),
                    );
                    let inset = border_inset.ceil().clamp(0.0, u8::MAX as f32) as u8;
                    // Only the top follows the frame; the bar's lower edge
                    // meets the content and stays straight.
                    let fill_radius = egui::CornerRadius {
                        nw: radius.nw.saturating_sub(inset),
                        ne: radius.ne.saturating_sub(inset),
                        sw: 0,
                        se: 0,
                    };
                    (fill_rect, fill_radius)
                } else {
                    (panel_rect, radius)
                };
                // The panel clips to its own rectangle, which sits inside the
                // frame. Widen the clip so the fill reaches the rounded edge.
                let mut painter = panel_ui.painter().clone();
                painter.set_clip_rect(fill_rect);
                painter.rect_filled(fill_rect, fill_radius, background);
                if let Some(border) = theme_tokens
                    .as_ref()
                    .and_then(|tokens| tokens.titlebar_border)
                {
                    painter.line_segment(
                        [fill_rect.left_bottom(), fill_rect.right_bottom()],
                        egui::Stroke::new(1.0, border),
                    );
                }
            }

            // Reuse the same cached, asynchronously prepared Tricks backdrop as
            // the main image viewport. Paint it above the title-bar surface but
            // below controls so the blurred photo reaches into the custom chrome.
            if settings.tricks_backdrop_enabled {
                let backdrop_rect = crate::app::ui::tricks_backdrop_window_rect(ctx, panel_rect);
                app.paint_tricks_backdrop(
                    panel_ui.painter(),
                    panel_rect,
                    backdrop_rect,
                    crate::ui_theme::main_accent_color(ctx),
                    settings.tricks_backdrop_tint,
                    settings.tricks_backdrop_opacity,
                );
            }

            // Both the custom shell and the native-titlebar layout keep this
            // inner frame transparent. In custom-shell mode the parent frame
            // already supplied the only background and border.
            egui::Frame::new()
                .fill(egui::Color32::TRANSPARENT)
                .stroke(egui::Stroke::NONE)
                .corner_radius(radius)
                .inner_margin(panel_margin)
                .show(panel_ui, |ui| {
                    let horizontal_margin = if classic_titlebar { 6.0 } else { 4.0 };
                    let inner_width = (window_width - horizontal_margin).max(button_size.x * 3.0);
                    let row_height = button_size.y;
                    ui.set_min_width(inner_width);
                    ui.set_max_width(inner_width);
                    ui.set_min_height(row_height);
                    //ui.set_max_height(row_height);

                    ui.horizontal_centered(|ui| {
                        let default_row_visuals = ui.visuals().clone();
                        let hover_accent = theme_tokens
                            .as_ref()
                            .map(|tokens| tokens.palette_accent)
                            .unwrap_or_else(|| crate::ui_theme::main_accent_color(ctx));
                        let hover_mix = theme_tokens
                            .as_ref()
                            .map(|tokens| tokens.accent_hover_mix)
                            .unwrap_or(0.38);
                        crate::ui_theme::apply_accent_foreground_hover(
                            ui,
                            foreground,
                            hover_accent,
                            hover_mix,
                        );
                        ui.spacing_mut().item_spacing.x = 2.0;
                        // Include the two gaps between the three caption buttons so
                        // the draggable title region never overlaps their hitboxes.
                        let controls_width = button_size.x * 3.0 + 4.0;
                        let integrate_navigation =
                            crate::ui_theme::custom_titlebar_navigation_enabled(
                                app.settings_manager.get(),
                                ctx,
                            );
                        let inner_available = ui.available_width().max(0.0);
                        let has_desktop_menu = crate::app::ui::uses_desktop_menu_bar(ctx);
                        // Keep this decision shared with the desktop-menu panel so
                        // the sidebar/Masonry controls and the menu always use the
                        // same custom-titlebar layout mode.
                        let inline_desktop_menu =
                            crate::app::ui::desktop_menu_bar_in_custom_titlebar(app, ctx);
                        let compact = inner_available < 900.0;
                        let action_budget = (inner_available - controls_width).max(0.0);
                        let ultra_compact = action_budget < 300.0;
                        let previous_compact = app.compactui;
                        app.compactui = compact;

                        // The custom title bar owns the sidebar affordance whenever
                        // navigation is integrated or the desktop menu is inline.
                        // This keeps the drawer button beside Masonry instead of
                        // duplicating it as a floating edge handle in the main view.
                        // A menu bar in its own row takes the sidebar and Masonry icons.
                        let menu_row_has_icons = has_desktop_menu && !inline_desktop_menu;
                        let titlebar_hosts_sidebar =
                            !menu_row_has_icons && (integrate_navigation || inline_desktop_menu);
                        let nav_gap = if ultra_compact {
                            2.0
                        } else if compact {
                            5.0
                        } else {
                            10.0
                        };
                        if titlebar_hosts_sidebar {
                            ui.add_space(8.0);
                            app.sidebar_drawer_ui(ctx, ui);
                        }

                        // Masonry is an icon-only title-bar action, not a text menu
                        // entry. Keep it immediately after the sidebar toggle and
                        // before File/Edit/View in inline desktop-menu mode.
                        let masonry_active = app.workspace.active_kind()
                            == crate::app::workspace::WorkspaceTabKind::Masonry;
                        let masonry_enabled = app.masonry_toggle_available()
                            || (has_desktop_menu
                                && app.workspace.active_kind()
                                    == crate::app::workspace::WorkspaceTabKind::Compare);
                        let show_masonry_toggle =
                            !menu_row_has_icons && (has_desktop_menu || masonry_enabled);
                        if (integrate_navigation && !has_desktop_menu) || show_masonry_toggle {
                            ui.add_space(nav_gap / 2.0);
                            ui.horizontal_centered(|group| {
                                group.spacing_mut().item_spacing.x = 2.0;
                                if integrate_navigation && !has_desktop_menu {
                                    app.render_hamburger_ui(group);
                                }
                                if show_masonry_toggle {
                                    let tip = if masonry_active {
                                        "Return to Viewer"
                                    } else {
                                        "Open current entries in Masonry"
                                    };
                                    if crate::app::ui::masonry_toggle_button(
                                        group,
                                        masonry_active,
                                        masonry_enabled,
                                        30.0,
                                    )
                                    .on_hover_text(tip)
                                    .clicked()
                                    {
                                        app.activate_masonry_from_navigation_button();
                                    }
                                }
                            });
                        }

                        // The inline menu follows the icon-only title-bar actions.
                        // It remains content-sized so the rest of the row can be used
                        // for workspace tabs and the draggable window-title region.
                        if inline_desktop_menu {
                            ui.add_space(nav_gap);
                            let menu_available_width =
                                (ui.available_width() - controls_width).max(0.0);
                            crate::app::ui::render_desktop_menu_bar_in_titlebar(
                                app,
                                ctx,
                                ui,
                                row_height,
                                menu_available_width,
                                foreground,
                            );
                        }

                        if integrate_navigation
                            && !app.image_entries.is_empty()
                            && !app.active_workspace_hides_image_navigation()
                        {
                            ui.add_space(nav_gap * 2.0);
                            app.navigation_slideshow_controls_ui(ctx, ui, nav_gap);
                            ui.add_space(nav_gap * 2.0);
                            // Match the floating toolbar's compact rules: retain the
                            // essential navigation trio and drop zoom controls first.
                            if !ultra_compact {
                                app.zoom_out_ui(ctx, ui);
                                // The percentage sits directly on the title bar,
                                // which may be much darker than a toolbar.
                                let previous = ui.visuals().override_text_color;
                                ui.visuals_mut().override_text_color = Some(foreground);
                                app.zoom_text(ctx, ui);
                                ui.visuals_mut().override_text_color = previous;
                                app.zoom_in_ui(ctx, ui);
                                app.fullscreen_button_ui(ctx, ui);
                            }
                        }

                        // Workspace tabs keep their own tab-theme hover and selection
                        // states. Restore the row palette before rendering them; caption
                        // buttons below also use their dedicated close/minimize/maximize
                        // treatment rather than the accent-only action hover.
                        *ui.visuals_mut() = default_row_visuals;
                        // Workspace tabs occupy the same horizontal row as the title,
                        // between navigation controls and the draggable title region.
                        if !menu_row_has_icons {
                            app.render_workspace_tabs_inline(ui, ctx);
                        }

                        let actions_end = ui.next_widget_position().x;
                        let caption_start = ui.max_rect().right() - controls_width;
                        let drag_width = (caption_start - actions_end).max(0.0);
                        let title_click_rename =
                            app.settings_manager.get().rename_file_from_titlebar
                                && !app.is_home_surface_active();
                        let (drag_rect, _) = ui.allocate_exact_size(
                            egui::vec2(drag_width, row_height),
                            egui::Sense::hover(),
                        );
                        let title_font = egui::FontId::proportional(BTN_GSIZE / 1.8);
                        let title_text = app.window_title(); //actural window title
                        let title_width = ui
                            .painter()
                            .layout_no_wrap(title_text.clone(), title_font.clone(), foreground)
                            .size()
                            .x;
                        let title_visible = drag_width >= (title_width + 16.0);
                        // The tab strip consumes only the width its visible tabs need.
                        // Use any remaining space for the centered window title; even
                        // when the title is too wide, the full remainder stays draggable.
                        let show_window_title = title_visible;
                        let title_response = ui.interact(
                            drag_rect,
                            egui::Id::unique("custom_titlebar_title"),
                            egui::Sense::click_and_drag(),
                        );
                        if show_window_title {
                            let title = title_text.clone();
                            let center_title = crate::ui_theme::center_custom_window_title_enabled(
                                app.settings_manager.get(),
                                ctx,
                            );
                            // Prefer the exact window midpoint. If the title would
                            // overlap the left-side actions or caption controls, center
                            // it in the remaining title area instead.
                            let window_center_x = panel_rect.center().x;
                            let exact_center_fits = window_center_x - title_width * 0.5
                                >= drag_rect.left()
                                && window_center_x + title_width * 0.5 <= drag_rect.right();
                            let title_pos = if center_title {
                                egui::pos2(
                                    if exact_center_fits {
                                        window_center_x
                                    } else {
                                        drag_rect.center().x
                                    },
                                    drag_rect.center().y,
                                )
                            } else {
                                egui::pos2(drag_rect.left() + 7.0, drag_rect.center().y)
                            };
                            let title_align = if center_title {
                                egui::Align2::CENTER_CENTER
                            } else {
                                egui::Align2::LEFT_CENTER
                            };
                            ui.painter().with_clip_rect(drag_rect).text(
                                title_pos,
                                title_align,
                                title,
                                title_font,
                                foreground,
                            );
                            if title_click_rename {
                                title_response
                                    .clone()
                                    .on_hover_text("Click to rename this file");
                            }
                        }

                        if title_response.double_clicked() {
                            let maximized =
                                ctx.input(|input| input.viewport().maximized.unwrap_or(false));
                            ctx.send_viewport_cmd(egui::ViewportCommand::Maximized(!maximized));
                        } else if show_window_title
                            && title_click_rename
                            && title_response.clicked()
                        {
                            app.begin_rename_current();
                        } else if title_response.drag_started()
                            && !app.window_mouse_operation_active
                        {
                            ctx.send_viewport_cmd(egui::ViewportCommand::StartDrag);
                            #[cfg(target_os = "linux")]
                            crate::platform::linux_pointer_recovery::after_native_window_operation(
                                ctx,
                            );
                        }
                        crate::app::ui::AppMenu::context_menu(&title_response, |menu| {
                            let maximized =
                                ctx.input(|input| input.viewport().maximized.unwrap_or(false));
                            if crate::app::ui::AppMenu::item_enabled(menu, maximized, "Restore")
                                .clicked()
                            {
                                ctx.send_viewport_cmd(egui::ViewportCommand::Maximized(false));
                                menu.close();
                            }
                            if crate::app::ui::AppMenu::item_enabled(menu, !maximized, "Maximize")
                                .clicked()
                            {
                                ctx.send_viewport_cmd(egui::ViewportCommand::Maximized(true));
                                menu.close();
                            }
                            if crate::app::ui::AppMenu::item(menu, "Minimize").clicked() {
                                ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(true));
                                menu.close();
                            }
                            crate::app::ui::AppMenu::separator(menu);
                            if crate::app::ui::AppMenu::item(menu, "Close").clicked() {
                                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                                menu.close();
                            }
                        });

                        let minimize_response = render_caption_button(
                            ui,
                            CaptionControl::Minimize,
                            "Minimize",
                            foreground,
                            &visuals,
                            custom_surface_active,
                        );
                        if minimize_response.clicked() {
                            ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(true));
                        }
                        let maximize_response = render_caption_button(
                            ui,
                            CaptionControl::Maximize,
                            if ctx.input(|input| input.viewport().maximized.unwrap_or(false)) {
                                "Restore"
                            } else {
                                "Maximize"
                            },
                            foreground,
                            &visuals,
                            custom_surface_active,
                        );
                        maximize_button_rect = Some(maximize_response.rect);
                        if maximize_response.clicked() {
                            let maximized =
                                ctx.input(|input| input.viewport().maximized.unwrap_or(false));
                            ctx.send_viewport_cmd(egui::ViewportCommand::Maximized(!maximized));
                        }
                        let close_response = render_caption_button(
                            ui,
                            CaptionControl::Close,
                            "Close",
                            foreground,
                            &visuals,
                            custom_surface_active,
                        );
                        caption_buttons_rect = Some(
                            minimize_response
                                .rect
                                .union(maximize_response.rect)
                                .union(close_response.rect),
                        );
                        if close_response.clicked() {
                            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                        }
                        app.compactui = previous_compact;
                    });
                });
        });
    ctx.data_mut(|data| {
        data.insert_temp(
            egui::Id::unique(CUSTOM_TITLEBAR_LAYOUT_HEIGHT_ID),
            panel_response.response.rect.height(),
        );
    });
    if let Some(rect) = maximize_button_rect {
        let native_pixels_per_point = ctx
            .input(|input| input.viewport().native_pixels_per_point)
            .unwrap_or_else(|| ctx.pixels_per_point());
        crate::ui_theme::platform_backdrop::set_native_maximize_button_hit_rect(
            ctx,
            Some(rect),
            native_pixels_per_point,
        );
    } else {
        crate::ui_theme::platform_backdrop::set_native_maximize_button_hit_rect(ctx, None, 1.0);
    }
    let native_pixels_per_point = ctx
        .input(|input| input.viewport().native_pixels_per_point)
        .unwrap_or_else(|| ctx.pixels_per_point());
    crate::ui_theme::platform_backdrop::set_native_caption_buttons_hit_rect(
        caption_buttons_rect,
        native_pixels_per_point,
    );
}

fn render_caption_button(
    ui: &mut egui::Ui,
    control: CaptionControl,
    tooltip: &str,
    foreground: egui::Color32,
    visuals: &egui::style::Visuals,
    custom_frame_active: bool,
) -> egui::Response {
    let classic_titlebar =
        crate::ui_theme::active_theme_paint_tokens(ui.ctx()).is_some_and(|tokens| {
            tokens.titlebar_style == crate::ui_theme::ThemeTitlebarStyle::Classic
                || tokens.caption_button_style == crate::ui_theme::ThemeCaptionButtonStyle::Classic
        });
    let size = if classic_titlebar {
        egui::vec2(BTN_GSIZE * 0.9, BTN_GSIZE * 0.9)
    } else {
        // Match the 40px titlebar reservation: buttons begin at its top edge,
        // while the remaining 4px belongs to the lower titlebar surface.
        egui::vec2(BTN_GSIZE * 2.0, BTN_GSIZE * 1.5)
    };
    let (rect, response) = ui.allocate_exact_size(size, egui::Sense::click());
    let native_maximize_button = matches!(control, CaptionControl::Maximize);
    let hovered = response.hovered()
        || (native_maximize_button
            && crate::ui_theme::platform_backdrop::native_maximize_button_hovered());
    let pressed = response.is_pointer_button_down_on()
        || (native_maximize_button
            && crate::ui_theme::platform_backdrop::native_maximize_button_pressed());
    let is_close = matches!(control, CaptionControl::Close);
    let close_hover = crate::ui_theme::active_theme_paint_tokens(ui.ctx())
        .and_then(|tokens| tokens.caption_close_hover)
        .unwrap_or_else(|| egui::Color32::from_rgb(196, 43, 28));
    let fill = if is_close && response.hovered() {
        close_hover
    } else if classic_titlebar {
        // Classic caption controls remain gray on hover; only Close turns red.
        visuals.widgets.inactive.bg_fill
    } else if hovered {
        visuals.widgets.hovered.bg_fill
    } else {
        egui::Color32::TRANSPARENT
    };
    let subtle_radius = crate::ui_theme::subtle_corner_radius(ui.ctx());
    let radius = if custom_frame_active {
        // Unlike the native-titlebar fallback, the custom shell has rounded
        // outer geometry, so all three caption controls use four rounded
        // corners while that shell is actually enabled.
        crate::app::ui::main_window_caption_button_corner_radius(ui.ctx())
    } else if classic_titlebar {
        crate::ui_theme::square_corner_radius(ui.ctx())
    } else if is_close {
        // Keep Close square against the window's top/right edges; only soften
        // its lower-left inside corner so the control reads as part of the bar.
        egui::CornerRadius {
            nw: 0,
            ne: 0,
            sw: subtle_radius,
            se: 0,
        }
    } else {
        egui::CornerRadius {
            nw: 0,
            ne: 0,
            sw: subtle_radius,
            se: subtle_radius,
        }
    };
    ui.painter().rect_filled(rect, radius, fill);
    if classic_titlebar {
        if custom_frame_active {
            // Keep the active theme's classic raised/sunken treatment, but
            // follow the rounded four-corner silhouette of the custom frame.
            crate::ui_theme::paint_theme_bevel_rounded(ui, rect, radius, pressed);
        } else {
            crate::ui_theme::paint_theme_bevel(ui, rect, pressed);
        }
    } else if hovered {
        let stroke = if is_close {
            egui::Stroke::NONE
        } else {
            egui::Stroke::new(1.0_f32, visuals.widgets.hovered.bg_stroke.color)
        };
        ui.painter()
            .rect_stroke(rect, radius, stroke, egui::StrokeKind::Inside);
    }

    let icon_color = if is_close && response.hovered() {
        egui::Color32::WHITE
    } else if classic_titlebar {
        crate::ui_theme::contrast_foreground(fill)
    } else {
        foreground
    };
    let maximized = ui
        .ctx()
        .input(|input| input.viewport().maximized.unwrap_or(false));
    let icon = match control {
        CaptionControl::Minimize => SvgIcon::CaptionMinimize,
        CaptionControl::Maximize if maximized => SvgIcon::CaptionRestore,
        CaptionControl::Maximize => SvgIcon::CaptionMaximize,
        CaptionControl::Close => SvgIcon::CaptionClose,
    };
    let icon_size = if classic_titlebar {
        BTN_GSIZE * 0.5
    } else {
        BTN_GSIZE * 0.6
    };
    let icon_rect = egui::Rect::from_center_size(rect.center(), egui::vec2(icon_size, icon_size));
    paint_svg_icon(ui, icon_rect, icon, icon_color);
    response.on_hover_text(tooltip)
}
