use crate::app::types::ViewerApp;
//use crate::app::settings_menu::general::sort_method_horizontal_ui;
use eframe::egui;

const MENU_OFFSET: f32 = 8.0;

fn toolbar_frame_with_mode(ctx: &egui::Context, compact: bool) -> egui::Frame {
    let visuals = ctx.global_style().visuals.clone();
    let tokens = crate::ui_theme::active_theme_paint_tokens(ctx);
    let glass = crate::ui_theme::os_background_blur_enabled(ctx);
    let opacity = tokens
        .as_ref()
        .and_then(|tokens| {
            if compact {
                tokens.toolbar_opacity_compact.or(tokens.toolbar_opacity)
            } else {
                tokens.toolbar_opacity
            }
        })
        .unwrap_or(if compact { 0.792_156_9 } else { 0.776_470_6 });
    let surface = tokens
        .as_ref()
        .and_then(|tokens| tokens.toolbar_background)
        .unwrap_or(visuals.panel_fill);
    let [r, g, b, _] = surface.to_srgba_unmultiplied();
    let alpha = if glass {
        (opacity.clamp(0.0, 1.0) * 255.0).round() as u8
    } else {
        255
    };
    let fill = egui::Color32::from_rgba_unmultiplied(r, g, b, alpha);
    let (padding_x, padding_y, shadow_style, border_style, border_color) = tokens
        .as_ref()
        .map(|tokens| {
            (
                if compact {
                    tokens.toolbar_compact_padding_x
                } else {
                    tokens.toolbar_padding_x
                },
                if compact {
                    tokens.toolbar_compact_padding_y
                } else {
                    tokens.toolbar_padding_y
                },
                tokens.toolbar_shadow_style,
                tokens.toolbar_border_style,
                tokens.toolbar_border.unwrap_or(visuals.window_stroke.color),
            )
        })
        .unwrap_or((
            if compact { 4.0 } else { 6.0 },
            if compact { -4.0 } else { 3.0 },
            crate::ui_theme::ThemeToolbarShadowStyle::Soft,
            crate::ui_theme::ThemeBorderStyle::None,
            visuals.window_stroke.color,
        ));
    let has_bevel_palette = tokens.as_ref().is_some_and(|tokens| tokens.bevel.is_some());
    let stroke = match border_style {
        crate::ui_theme::ThemeBorderStyle::None => egui::Stroke::NONE,
        crate::ui_theme::ThemeBorderStyle::Beveled if has_bevel_palette => egui::Stroke::NONE,
        crate::ui_theme::ThemeBorderStyle::Solid | crate::ui_theme::ThemeBorderStyle::Beveled => {
            egui::Stroke::new(visuals.window_stroke.width.max(1.0), border_color)
        }
    };
    let shadow_style = if tokens.as_ref().is_some_and(|tokens| {
        matches!(
            tokens.toolbar_style,
            crate::ui_theme::external::ThemeToolbarStyle::Flat
                | crate::ui_theme::external::ThemeToolbarStyle::Classic
        )
    }) {
        crate::ui_theme::ThemeToolbarShadowStyle::None
    } else {
        shadow_style
    };
    let shadow = match shadow_style {
        crate::ui_theme::ThemeToolbarShadowStyle::None => egui::epaint::Shadow {
            offset: [0, 0],
            blur: 0,
            spread: 0,
            color: egui::Color32::TRANSPARENT,
        },
        crate::ui_theme::ThemeToolbarShadowStyle::System => egui::epaint::Shadow::default(),
        crate::ui_theme::ThemeToolbarShadowStyle::Soft => visuals.popup_shadow,
        crate::ui_theme::ThemeToolbarShadowStyle::Raised => visuals.window_shadow,
    };
    egui::Frame::new()
        .fill(fill)
        .stroke(stroke)
        .corner_radius(crate::ui_theme::toolbar_corner_radius(ctx))
        .inner_margin(egui::Margin::symmetric(
            padding_x.round() as i8,
            padding_y.round() as i8,
        ))
        .shadow(shadow)
}

pub fn toolbar_frame(ctx: &egui::Context) -> egui::Frame {
    toolbar_frame_with_mode(ctx, false)
}

pub(super) fn toolbar_frame_mode(ctx: &egui::Context, compact: bool) -> egui::Frame {
    toolbar_frame_with_mode(ctx, compact)
}

/// Apply the optional toolbar foreground to text and interactive controls inside
/// the toolbar's local child UI. This keeps the theme override scoped to toolbar
/// contents instead of changing the application's global widget palette.
pub(crate) fn apply_toolbar_foreground(ui: &mut egui::Ui, ctx: &egui::Context) {
    let tokens = crate::ui_theme::active_theme_paint_tokens(ctx);
    let preferred = tokens.as_ref().and_then(|tokens| tokens.toolbar_foreground);
    let background = tokens
        .as_ref()
        .and_then(|tokens| tokens.toolbar_background)
        .unwrap_or_else(|| ctx.global_style().visuals.panel_fill);
    let base_foreground = preferred
        .map(|foreground| crate::ui_theme::ensure_theme_text_contrast(foreground, background))
        .unwrap_or_else(|| ui.visuals().text_color());
    let accent = tokens
        .as_ref()
        .map(|tokens| tokens.palette_accent)
        .unwrap_or_else(|| crate::ui_theme::main_accent_color(ctx));
    let accent_mix = tokens
        .as_ref()
        .map(|tokens| tokens.accent_hover_mix)
        .unwrap_or(0.38);

    crate::ui_theme::apply_accent_foreground_hover(ui, base_foreground, accent, accent_mix);
}

fn overlay_area(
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

pub fn render_top_toolbar(
    app: &mut ViewerApp,
    ctx: &egui::Context,
    offset_x: f32,
    offset_y: f32,
    max_width: f32,
) {
    let no_image = !app.image_entries.is_empty();
    let compact = app.compactui;
    // === Position of the top bar
    // egui remembers an Area's prior auto-size. Invalidate that measurement when
    // compact mode, theme metrics, toolbar contents, or the available width changes.
    let width_bucket = (max_width.max(0.0) / 24.0).round() as i32;
    let sizing_changed = toolbar_area_sizing_changed(
        ctx,
        "top_center",
        toolbar_theme_signature(ctx),
        compact,
        false,
        width_bucket,
        !app.image_entries.is_empty(),
        app.is_gif,
        crate::app::ui::uses_desktop_menu_bar(ctx),
        app.slideshow_enabled,
    );
    egui::Area::new(egui::Id::unique("toolbar_top_center"))
        .sizing_pass(sizing_changed)
        .order(egui::Order::Foreground)
        .anchor(egui::Align2::LEFT_TOP, egui::vec2(offset_x, offset_y))
        .constrain_to(crate::app::ui::main_window_surface_rect(ctx))
        .show(ctx, |ui| {
            // Override the Area's previous-frame content width. The external viewport
            // budget is authoritative when compact mode is toggled back to full size.
            ui.set_max_width(max_width.max(0.0));
            let content_width = toolbar_content_width_budget(ctx, compact, max_width);
            render_toolbar_ui(
                app,
                ctx,
                ui,
                content_width,
                |this, ui, budget, row_start| {
                    let native_window_titlebar =
                        crate::app::ui::uses_native_titlebar(this.settings_manager.get());
                    let fullscreen =
                        ctx.input(|input| input.viewport().fullscreen.unwrap_or(false));
                    let hamburger_is_in_tab_strip =
                        this.workspace_tab_strip_hosts_hamburger(ctx);
                    let show_hamburger = !hamburger_is_in_tab_strip
                        && (fullscreen
                            || !crate::app::ui::uses_desktop_menu_bar(ctx)
                            || native_window_titlebar);
                    if fullscreen && show_hamburger {
                        this.sidebar_drawer_ui(ctx, ui);
                    }
                    if show_hamburger {
                        this.render_hamburger_ui(ui);
                    }
                    let masonry_is_in_fullscreen_strip =
                        fullscreen && this.workspace_tab_strip_visible(ctx);
                    if !crate::app::ui::uses_desktop_menu_bar(ctx)
                        && this.masonry_toggle_available()
                        && !masonry_is_in_fullscreen_strip
                    {
                        let active = this.workspace.active_kind()
                            == crate::app::workspace::WorkspaceTabKind::Masonry;
                        let toggle = crate::app::ui::masonry_toggle_button(ui, active, true, 30.0)
                            .on_hover_text(if active {
                                "Return to Viewer"
                            } else {
                                "Open current entries in Masonry"
                            });
                        if toggle.clicked() {
                            this.activate_masonry_from_navigation_button();
                        }
                    }
                    let space = if compact { 8.0 } else { 1.0 };
                    if no_image && max_width >= 156.0 {
                        separator(ui, space);
                        this.zoom_out_ui(ctx, ui);
                        this.zoom_text(ctx, ui);
                        this.zoom_in_ui(ctx, ui);
                    }
                    if this.is_gif && max_width >= 300.0 {
                        separator(ui, space);
                        this.gif_controls_ui(ui);
                    }
                    if no_image && max_width >= 340.0 {
                        separator(ui, space);
                        let consumed = (ui.next_widget_position().x - row_start).max(0.0);
                        this.file_metadata_button_with_width(ui, (budget - consumed).max(0.0));
                    }
                },
            );
        });
}

pub fn render_bottom_toolbar(
    app: &mut ViewerApp,
    ctx: &egui::Context,
    left_offset: f32,
    max_width: f32,
) {
    if app.image_entries.is_empty() {
        return;
    }

    // `max_width` is derived from the actual CentralPanel rectangle. Do not
    // recalculate it from the outer window and saved sidebar preferences here.
    let usable_width = max_width.max(0.0);
    if usable_width < 96.0 {
        return;
    }

    let compact = app.compactui;

    let custom_titlebar_navigation =
        !crate::app::ui::uses_native_titlebar(app.settings_manager.get())
            && crate::ui_theme::custom_titlebar_navigation_enabled(app.settings_manager.get(), ctx)
            && !ctx.input(|input| input.viewport().fullscreen.unwrap_or(false));

    // In custom-titlebar mode, the lower strip only hosts optional GIF controls
    // and metadata. Do not construct its frame when both are absent and no
    // slideshow row is active; otherwise a blank floating background remains.
    if custom_titlebar_navigation
        && !crate::ui_theme::navigation_metadata_enabled(app.settings_manager.get(), ctx)
        && !app.is_gif
        && !app.slideshow_enabled
    {
        return;
    }

    let sizing_changed = toolbar_area_sizing_changed(
        ctx,
        "jpeg_view_bottom",
        toolbar_theme_signature(ctx),
        compact,
        false,
        (usable_width / 24.0).round() as i32,
        true,
        app.is_gif,
        crate::app::ui::uses_desktop_menu_bar(ctx) || custom_titlebar_navigation,
        app.slideshow_enabled,
    );

    overlay_area(
        "toolbar_bot_center",
        egui::Align2::LEFT_BOTTOM,
        egui::vec2(
            left_offset,
            -MENU_OFFSET - crate::app::ui::main_window_surface_bottom_inset(ctx),
        ),
        ctx,
    )
    .sizing_pass(sizing_changed)
    .show(ctx, |ui| {
        // Make the viewport-derived width the actual Area width.
        ui.set_max_width(usable_width);

        let content_width = toolbar_content_width_budget(ctx, compact, usable_width);

        render_toolbar_ui(
            app,
            ctx,
            ui,
            content_width,
            |this, ui, budget, _row_start| {
                ui.vertical(|ui| {
                    if this.slideshow_enabled {
                        render_slideshow_options_row(this, ctx, ui);
                        ui.separator();
                    }

                    if custom_titlebar_navigation {
                        ui.horizontal_centered(|ui| {
                            // Measure from the beginning of THIS row.
                            let row_start = ui.next_widget_position().x;

                            if this.is_gif {
                                this.gif_controls_ui(ui);
                                separator(ui, if compact { 8.0 } else { 1.0 });
                            }

                            let consumed = (ui.next_widget_position().x - row_start).max(0.0);

                            let remaining = (budget - consumed).min(ui.available_width()).max(0.0);

                            this.file_metadata_button_with_width(ui, remaining);
                        });
                    } else {
                        ui.horizontal_centered(|ui| {
                            this.navigation_slideshow_controls_ui(ctx, ui, 0.0);
                        });
                    }
                });
            },
        );
    });
}

/// Render the primary controls and image navigation in a single overlay using
/// the active theme's generic placement preference. Native/original placement
/// continues to use the separate top and bottom bars.
pub fn render_positioned_toolbar(
    app: &mut ViewerApp,
    ctx: &egui::Context,
    placement: &str,
    center_offset_x: f32,
    max_width: f32,
    top_offset_y: f32,
) {
    let (anchor, offset, id) = match placement {
        "floating_bottom" => (
            egui::Align2::CENTER_BOTTOM,
            egui::vec2(
                center_offset_x,
                -MENU_OFFSET - crate::app::ui::main_window_surface_bottom_inset(ctx),
            ),
            "toolbar_floating_bottom_center",
        ),
        "floating_top" => (
            egui::Align2::CENTER_TOP,
            egui::vec2(center_offset_x, top_offset_y),
            "toolbar_floating_top_center",
        ),
        "full_width_top" => (
            egui::Align2::LEFT_TOP,
            egui::vec2(center_offset_x, top_offset_y),
            "toolbar_full_width_top",
        ),
        _ => return,
    };

    let has_desktop_menu_bar = crate::app::ui::uses_desktop_menu_bar(ctx);
    // Floating layouts can rely on the menu bar for actions when no image is loaded.
    // Full-width layouts retain their primary row below the menu bar on Home.
    if app.image_entries.is_empty()
        && has_desktop_menu_bar
        && !crate::app::ui::uses_native_titlebar(app.settings_manager.get())
        && placement != "full_width_top"
    {
        return;
    }

    let original_compact = app.compactui;
    let auto_compact = max_width < 600.0 || (app.is_gif && max_width < 700.0);
    if auto_compact {
        app.compactui = true;
    }
    let compact = app.compactui;
    let ultra_compact = if placement == "full_width_top" {
        max_width < 440.0
    } else {
        max_width < 300.0
    };

    // The prior Area size is stale whenever the layout signature changes; force a
    // one-frame sizing pass so the toolbar can expand and shrink to the new content.
    let width_bucket = (max_width.max(0.0) / 24.0).round() as i32;
    let sizing_changed = toolbar_area_sizing_changed(
        ctx,
        id,
        toolbar_theme_signature(ctx),
        compact,
        ultra_compact,
        width_bucket,
        !app.image_entries.is_empty(),
        app.is_gif,
        has_desktop_menu_bar,
        app.slideshow_enabled,
    );
    egui::Area::new(egui::Id::unique(id))
        .sizing_pass(sizing_changed)
        .order(egui::Order::Foreground)
        .anchor(anchor, offset)
        .constrain_to(crate::app::ui::main_window_surface_rect(ctx))
        .show(ctx, |ui| {
            let full_width_layout = placement == "full_width_top";
            // Full-width placement stretches across the central viewport; floating
            // placements size to their content and remain centered.
            let frame_width = max_width.max(1.0);
            if full_width_layout {
                ui.set_min_width(frame_width);
            }
            ui.set_max_width(frame_width);
            let content_width = toolbar_content_width_budget(ctx, compact, frame_width);
            let frame_response = toolbar_frame_mode(ctx, compact).show(ui, |ui| {
                apply_toolbar_foreground(ui, ctx);
                ui.set_max_width(content_width);
                if full_width_layout {
                    // The full-width toolbar fills only the central viewport between
                    // docked sidebars, with the action group aligned to the left edge.
                    ui.vertical(|ui| {
                        // Keep the main toolbar on a stable one-line baseline while the
                        // slideshow options row appears/disappears below it. Without a
                        // fixed row allocation, GIF controls and slider height can inflate
                        // the whole overlay on the first slideshow frame.
                        const PRIMARY_ROW_HEIGHT: f32 = 42.0;
                        let primary_width = ui.available_width().max(1.0);
                        ui.allocate_ui_with_layout(
                            egui::vec2(primary_width, PRIMARY_ROW_HEIGHT),
                            egui::Layout::left_to_right(egui::Align::Center),
                            |row| {
                                row.set_min_height(PRIMARY_ROW_HEIGHT);
                                row.set_max_height(PRIMARY_ROW_HEIGHT);
                                row.set_min_width(primary_width);
                                row.set_max_width(primary_width);
                                render_full_width_primary_row(
                                    app,
                                    ctx,
                                    row,
                                    ultra_compact,
                                    primary_width,
                                );
                            },
                        );
                        if app.slideshow_enabled && !app.image_entries.is_empty() {
                            ui.separator();
                            render_slideshow_options_row(app, ctx, ui);
                        }
                    });
                } else {
                    // A plain vertical layout lets each row keep its natural width;
                    // the Area's center anchor positions the resulting content block.
                    ui.vertical(|ui| {
                        if app.slideshow_enabled
                            && crate::ui_theme::active_theme_paint_tokens(ctx).is_some_and(
                                |tokens| {
                                    tokens.toolbar_slideshow_position
                                    == crate::ui_theme::ThemeToolbarSlideshowPosition::BeforePrimary
                                },
                            )
                            && !app.image_entries.is_empty()
                        {
                            render_slideshow_options_row_intrinsic(app, ctx, ui);
                            ui.separator();
                        }
                        render_positioned_primary_row(
                            app,
                            ctx,
                            ui,
                            has_desktop_menu_bar,
                            compact,
                            ultra_compact,
                            placement,
                            content_width,
                        );
                        if app.slideshow_enabled
                            && crate::ui_theme::active_theme_paint_tokens(ctx).is_none_or(
                                |tokens| {
                                    tokens.toolbar_slideshow_position
                                    == crate::ui_theme::ThemeToolbarSlideshowPosition::AfterPrimary
                                },
                            )
                            && !app.image_entries.is_empty()
                        {
                            ui.separator();
                            render_slideshow_options_row_intrinsic(app, ctx, ui);
                        }
                    });
                }
            });
            if crate::ui_theme::active_theme_paint_tokens(ctx).is_some_and(|tokens| {
                tokens.toolbar_border_style == crate::ui_theme::ThemeBorderStyle::Beveled
                    && tokens.bevel.is_some()
            }) {
                crate::ui_theme::paint_theme_bevel(ui, frame_response.response.rect, false);
            }
        });

    app.compactui = original_compact;
}

fn render_full_width_primary_row(
    app: &mut ViewerApp,
    ctx: &egui::Context,
    ui: &mut egui::Ui,
    ultra_compact: bool,
    width_budget: f32,
) {
    let row_start = ui.next_widget_position().x;
    let fullscreen = ctx.input(|input| input.viewport().fullscreen.unwrap_or(false));
    let native_window_titlebar = crate::app::ui::uses_native_titlebar(app.settings_manager.get());
    let hamburger_is_in_tab_strip = app.workspace_tab_strip_hosts_hamburger(ctx);
    let show_hamburger = !hamburger_is_in_tab_strip && (native_window_titlebar || fullscreen);
    if fullscreen && show_hamburger {
        app.sidebar_drawer_ui(ctx, ui);
    }
    if show_hamburger {
        app.render_hamburger_ui(ui);
        separator(ui, 1.0);
    }
    let masonry_is_in_fullscreen_strip = fullscreen && app.workspace_tab_strip_visible(ctx);
    if native_window_titlebar
        && !crate::app::ui::uses_desktop_menu_bar(ctx)
        && app.masonry_toggle_available()
        && !masonry_is_in_fullscreen_strip
    {
        let active =
            app.workspace.active_kind() == crate::app::workspace::WorkspaceTabKind::Masonry;
        let toggle = crate::app::ui::masonry_toggle_button(ui, active, true, 30.0).on_hover_text(
            if active {
                "Return to Viewer"
            } else {
                "Open current entries in Masonry"
            },
        );
        if toggle.clicked() {
            app.activate_masonry_from_navigation_button();
        }
        separator(ui, 1.0);
    }
    // Classic controls are aligned left within the central viewport, never over
    // the docked sidebars. Narrow viewports use only the essential navigation trio.
    if !app.image_entries.is_empty() {
        app.navigation_slideshow_controls_ui(ctx, ui, 0.0);
        if !ultra_compact {
            separator(ui, 1.0);
            app.zoom_out_ui(ctx, ui);
            app.zoom_text(ctx, ui);
            app.zoom_in_ui(ctx, ui);
            if app.is_gif {
                separator(ui, 1.0);
                app.gif_controls_ui(ui);
            }
        }
        // Metadata is optional and may be wider than the remaining viewport in
        // ultra-compact mode. Hide it rather than letting the toolbar escape the
        // main-view rectangle between the docked sidebars.
        if width_budget >= 340.0
            && crate::ui_theme::navigation_metadata_enabled(app.settings_manager.get(), ctx)
        {
            separator(ui, 1.0);
            let consumed = (ui.next_widget_position().x - row_start).max(0.0);
            app.file_metadata_button_with_width(ui, (width_budget - consumed).max(0.0));
        }
    } else if crate::app::ui::button(ui, "Open Image…").clicked() {
        app.handle_command(ctx, crate::input::shortcuts::ViewerCommand::OpenFile);
    }
}

fn render_slideshow_options_row_intrinsic(
    app: &mut ViewerApp,
    ctx: &egui::Context,
    ui: &mut egui::Ui,
) {
    // Slideshow settings contain several controls. Let them wrap instead of
    // extending beyond the centered toolbar or being clipped at narrower widths.
    slideshow_options_frame(ui, |row| app.slideshow_speed_ui(ctx, row));
}

fn render_slideshow_options_row(app: &mut ViewerApp, ctx: &egui::Context, ui: &mut egui::Ui) {
    // The original JPEG Viewer layout has a narrower, floating toolbar than the
    // theme-positioned layouts. Wrap controls directly in the available region so
    // the content determines the height instead of reserving a zero-height row.
    slideshow_options_frame(ui, |row| app.slideshow_speed_ui(ctx, row));
}

fn slideshow_options_frame(ui: &mut egui::Ui, content: impl FnOnce(&mut egui::Ui)) {
    let visuals = ui.visuals().clone();
    egui::Frame::new()
        .fill(visuals.faint_bg_color)
        .stroke(egui::Stroke::new(
            0.8,
            visuals.widgets.noninteractive.bg_stroke.color,
        ))
        .corner_radius(crate::ui_theme::toolbar_corner_radius(ui.ctx()))
        .inner_margin(egui::Margin::symmetric(8, 6))
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            ui.horizontal_wrapped(content);
        });
}

fn render_positioned_primary_row(
    app: &mut ViewerApp,
    ctx: &egui::Context,
    ui: &mut egui::Ui,
    has_desktop_menu_bar: bool,
    compact: bool,
    ultra_compact: bool,
    placement: &str,
    width_budget: f32,
) {
    ui.horizontal_centered(|ui| {
        let row_start = ui.next_widget_position().x;
        let has_images = !app.image_entries.is_empty();
        let fullscreen = ctx.input(|input| input.viewport().fullscreen.unwrap_or(false));
        let has_hamburger = if app.workspace_tab_strip_hosts_hamburger(ctx) {
            false
        } else if fullscreen {
            // If the sole Viewer hides the row, keep the menu reachable here.
            !app.workspace_tab_strip_visible(ctx)
        } else {
            crate::app::ui::uses_native_titlebar(app.settings_manager.get())
                || (!has_desktop_menu_bar && (!ultra_compact || !has_images))
        };
        if fullscreen && has_hamburger {
            app.sidebar_drawer_ui(ctx, ui);
        }
        if has_hamburger {
            app.render_hamburger_ui(ui);
        }
        let masonry_is_in_fullscreen_strip = fullscreen && app.workspace_tab_strip_visible(ctx);
        if !has_desktop_menu_bar
            && app.masonry_toggle_available()
            && !masonry_is_in_fullscreen_strip
        {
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

        if has_images {
            if has_hamburger || has_images {
                separator(ui, if compact { 8.0 } else { 1.0 });
            }

            // The primary navigation trio remains available even when sidebars
            // leave a narrow central view. Optional controls are progressively
            // omitted rather than forcing the overlay outside the main viewport.
            app.navigation_slideshow_controls_ui(ctx, ui, 0.0);

            let narrow_view = width_budget < 280.0;
            if !ultra_compact && !narrow_view {
                separator(ui, if compact { 8.0 } else { 1.0 });
                app.zoom_out_ui(ctx, ui);
                app.zoom_text(ctx, ui);
                app.zoom_in_ui(ctx, ui);
            }

            if app.is_gif && !auto_compact_for_toolbar(compact, ultra_compact) && !narrow_view {
                separator(ui, if compact { 8.0 } else { 1.0 });
                app.gif_controls_ui(ui);
            }

            if width_budget >= 340.0
                && crate::ui_theme::navigation_metadata_enabled(app.settings_manager.get(), ctx)
            {
                separator(ui, 1.0);
                let consumed = (ui.next_widget_position().x - row_start).max(0.0);
                app.file_metadata_button_with_width(ui, (width_budget - consumed).max(0.0));
            }
        } else if placement == "full_width_top"
            && crate::app::ui::button(ui, "Open Image…").clicked()
        {
            app.handle_command(ctx, crate::input::shortcuts::ViewerCommand::OpenFile);
        }
    });
}

fn auto_compact_for_toolbar(compact: bool, ultra_compact: bool) -> bool {
    compact || ultra_compact
}

pub fn render_bottom_right_toolbar(app: &mut ViewerApp, ctx: &egui::Context, right_offset: f32) {
    if app.image_entries.is_empty()
        || !crate::ui_theme::navigation_image_counter_enabled(app.settings_manager.get(), ctx)
    {
        return;
    }

    let placement = crate::ui_theme::resolve_main_ui_placement(
        &app.settings_manager.get().main_ui_placement_preference,
        ctx,
    );
    let fullscreen = ctx.input(|input| input.viewport().fullscreen.unwrap_or(false));
    let (anchor, offset, id) = if placement == "floating_bottom" {
        let top_offset = (if fullscreen && app.workspace_tab_strip_visible(ctx) {
            // Keep the fullscreen image counter below the reserved workspace tabs.
            MENU_OFFSET + 44.0
        } else if fullscreen {
            MENU_OFFSET
        } else if crate::app::ui::uses_desktop_menu_bar(ctx) {
            crate::app::ui::desktop_menu_bar_height(ctx)
                + 2.0
                + if app.workspace_tab_strip_visible(ctx) {
                    44.0
                } else {
                    0.0
                }
        } else if crate::app::ui::uses_native_titlebar(app.settings_manager.get()) {
            MENU_OFFSET
                + if app.workspace_tab_strip_visible(ctx) {
                    44.0
                } else {
                    0.0
                }
        } else {
            40.0 + if app.workspace_tab_strip_visible(ctx) {
                44.0
            } else {
                0.0
            }
        }) + crate::app::ui::main_window_surface_top_inset(ctx);
        (
            egui::Align2::RIGHT_TOP,
            egui::vec2(-right_offset - MENU_OFFSET, top_offset),
            "toolbar_floating_bottom_top_right_counter",
        )
    } else {
        (
            egui::Align2::RIGHT_BOTTOM,
            egui::vec2(
                -right_offset,
                -MENU_OFFSET - crate::app::ui::main_window_surface_bottom_inset(ctx),
            ),
            "toolbar_bot_right",
        )
    };

    let counter = overlay_area(id, anchor, offset, ctx).show(ctx, |ui| {
        render_toolbar_ui(app, ctx, ui, 0.0, |this, ui, _budget, _row_start| {
            render_image_counter(this, ui);
        });
    });
    // Lets the Map button keep clear of the counter.
    let shown = (ctx.cumulative_frame_nr(), counter.response.rect);
    ctx.data_mut(|data| data.insert_temp(egui::Id::unique("counter_rect"), shown));
}

/// Force egui to remeasure an auto-sized toolbar when its layout constraints change.
/// Area state normally remembers the previous content size; that stale size can survive
/// a compact/full toggle and prevent the metadata button from expanding again.
fn toolbar_theme_signature(ctx: &egui::Context) -> String {
    // Theme identity is used only to invalidate egui's remembered auto-size when
    // switching themes; no appearance or placement decision is made from the ID.
    crate::ui_theme::active_theme_paint_tokens(ctx)
        .map(|tokens| {
            format!(
                "{}:{:?}:{:?}:{:?}:{:?}:{:?}:{:.1}:{:.1}:{:.1}:{:.1}:{:.1}:{:.1}",
                tokens.theme_id,
                tokens.mode,
                tokens.toolbar_style,
                tokens.toolbar_border_style,
                tokens.toolbar_shadow_style,
                tokens.toolbar_slideshow_position,
                tokens.toolbar_padding_x,
                tokens.toolbar_padding_y,
                tokens.toolbar_compact_padding_x,
                tokens.toolbar_compact_padding_y,
                tokens.toolbar_content_margin_x,
                tokens.toolbar_compact_content_margin_x,
            )
        })
        .unwrap_or_else(|| "default".to_owned())
}

fn toolbar_area_sizing_changed(
    ctx: &egui::Context,
    area_key: &'static str,
    theme_signature: String,
    compact: bool,
    ultra_compact: bool,
    width_bucket: i32,
    has_images: bool,
    is_gif: bool,
    has_desktop_menu_bar: bool,
    slideshow_enabled: bool,
) -> bool {
    let state_id = egui::Id::unique(("toolbar_layout_signature", area_key));
    let current = (
        theme_signature,
        compact,
        ultra_compact,
        width_bucket,
        has_images,
        is_gif,
        has_desktop_menu_bar,
        slideshow_enabled,
    );
    let previous = ctx
        .data(|data| data.get_temp::<(String, bool, bool, i32, bool, bool, bool, bool)>(state_id));
    ctx.data_mut(|data| data.insert_temp(state_id, current.clone()));
    previous.is_some_and(|previous| previous != current)
}

fn toolbar_content_width_budget(ctx: &egui::Context, compact: bool, outer_width: f32) -> f32 {
    let Some(tokens) = crate::ui_theme::active_theme_paint_tokens(ctx) else {
        return (outer_width - if compact { 8.0 } else { 12.0 }).max(0.0);
    };
    let margin_x = if compact {
        tokens.toolbar_compact_content_margin_x
    } else {
        tokens.toolbar_content_margin_x
    };
    let border_width = if tokens.toolbar_border_style == crate::ui_theme::ThemeBorderStyle::None {
        0.0
    } else {
        ctx.global_style().visuals.window_stroke.width.max(1.0) * 2.0
    };
    (outer_width - margin_x * 2.0 - border_width).max(0.0)
}

fn render_toolbar_ui(
    app: &mut ViewerApp,
    ctx: &egui::Context,
    ui: &mut egui::Ui,
    content_width: f32,
    content: impl FnOnce(&mut ViewerApp, &mut egui::Ui, f32, f32),
) -> egui::Rect {
    let compact = app.compactui;

    let frame_response = toolbar_frame_mode(ctx, compact).show(ui, |ui| {
        apply_toolbar_foreground(ui, ctx);
        ui.horizontal_centered(|ui| {
            let row_start = ui.next_widget_position().x;
            content(app, ui, content_width, row_start);
        });
    });
    let rect = frame_response.response.rect;
    if crate::ui_theme::active_theme_paint_tokens(ctx).is_some_and(|tokens| {
        tokens.toolbar_border_style == crate::ui_theme::ThemeBorderStyle::Beveled
            && tokens.bevel.is_some()
    }) {
        crate::ui_theme::paint_theme_bevel(ui, rect, false);
    }

    rect
}

fn render_image_counter(app: &ViewerApp, ui: &mut egui::Ui) {
    let total = app.image_entries.len();
    let text = format!("{}/{}", app.current_index + 1, total);

    ui.label(
        egui::RichText::new(text)
            .size(14.0)
            .color(ui.style().visuals.text_color()),
    );
}

fn separator(ui: &mut egui::Ui, space: f32) {
    ui.add_space(MENU_OFFSET / (4.0 * space));
    ui.separator();
    ui.add_space(MENU_OFFSET / (4.0 * space));
}
