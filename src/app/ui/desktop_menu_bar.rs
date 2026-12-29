//! Compact, single-row application menu bar.
//!
//! The widgets are rendered by egui so the menu bar remains available on every
//! platform. An explicit user choice wins; Automatic follows the active theme's
//! generic menu-bar preference and defaults to off when none is declared.

use crate::app::types::{LoadingState, ViewerApp};
use crate::input::shortcuts::ViewerCommand;
use eframe::egui;

const MENU_BAR_LAYOUT_HEIGHT_ID: &str = "jpeg_viewer_desktop_menu_bar_layout_height";
const MENU_BAR_INLINE_ID: &str = "jpeg_viewer_desktop_menu_bar_inline_in_titlebar";
const MENU_BAR_PREF_ID: &str = "jpeg_viewer_desktop_menu_bar_preference";
const HELP_WINDOW_GENERATION_ID: &str = "jpeg_viewer_help_window_generation";

/// Cache the persisted preference in the egui context so geometry and overlay
/// helpers that only receive a Context can use the same setting.
pub fn set_desktop_menu_bar_preference(ctx: &egui::Context, preference: &str) {
    let safe = match preference {
        "on" | "off" => preference,
        _ => "auto",
    };
    ctx.data_mut(|data| {
        data.insert_temp(egui::Id::unique(MENU_BAR_PREF_ID), safe.to_owned());
    });
}

pub fn uses_desktop_menu_bar(ctx: &egui::Context) -> bool {
    // Fullscreen hides the menu strip, independently of the saved preference.
    if ctx.input(|input| input.viewport().fullscreen.unwrap_or(false)) {
        return false;
    }
    desktop_menu_bar_enabled(ctx)
}

/// Whether the user or theme turned the menu bar on, even while fullscreen
/// temporarily hides it.
pub fn desktop_menu_bar_enabled(ctx: &egui::Context) -> bool {
    let preference = ctx.data(|data| {
        data.get_temp::<String>(egui::Id::unique(MENU_BAR_PREF_ID))
            .unwrap_or_else(|| "auto".to_owned())
    });
    // Explicit application On/Off choices win over the theme's non-binding
    // default. Auto with no theme request uses the safe application default (off).
    let theme = crate::ui_theme::active_theme_feature_preferences(ctx);
    let effective = crate::ui_theme::resolve_choice_preference(
        preference.as_str(),
        theme.desktop_menu_bar.as_deref(),
    );
    matches!(effective, "on")
}

/// Whether the desktop menu belongs to the custom title-bar row instead of a
/// separate top panel. This is the layout used when custom-title-bar navigation
/// is disabled: the menu occupies the left side of the title bar.
pub fn desktop_menu_bar_in_custom_titlebar(app: &ViewerApp, ctx: &egui::Context) -> bool {
    !ctx.input(|input| input.viewport().fullscreen.unwrap_or(false))
        && !crate::app::ui::uses_native_titlebar(app.settings_manager.get())
        && !crate::ui_theme::custom_titlebar_navigation_enabled(app.settings_manager.get(), ctx)
        && uses_desktop_menu_bar(ctx)
}

/// Total vertical space occupied by top chrome. When both panels exist, egui's
/// panel response reports only the menu panel's own height, so add the measured
/// custom title-bar height as well. In inline mode the title bar already includes
/// the menu and must only be counted once.
pub fn desktop_menu_bar_height(ctx: &egui::Context) -> f32 {
    if !uses_desktop_menu_bar(ctx) {
        return 0.0;
    }
    let (menu_height, inline) = ctx.data(|data| {
        (
            data.get_temp::<f32>(egui::Id::unique(MENU_BAR_LAYOUT_HEIGHT_ID))
                .unwrap_or(0.0),
            data.get_temp::<bool>(egui::Id::unique(MENU_BAR_INLINE_ID))
                .unwrap_or(false),
        )
    });
    let titlebar_height = crate::app::ui::custom_titlebar_height(ctx);
    if inline {
        titlebar_height
    } else {
        titlebar_height + menu_height
    }
}

/// Render the desktop menu in its own row only when it is not embedded in the
/// custom title bar. The inline flag is refreshed every frame to prevent stale
/// geometry after settings or fullscreen changes.
pub fn render_desktop_menu_bar(app: &mut ViewerApp, ui: &mut egui::Ui, ctx: &egui::Context) {
    let inline = desktop_menu_bar_in_custom_titlebar(app, ctx);
    ctx.data_mut(|data| {
        data.insert_temp(egui::Id::unique(MENU_BAR_INLINE_ID), inline);
    });
    if !uses_desktop_menu_bar(ctx) || inline {
        return;
    }

    // The custom title bar is registered as its own top panel before this one,
    // so egui naturally places the menu bar immediately beneath it. No guessed
    // title-bar or menu-bar heights are needed.
    let theme_tokens = crate::ui_theme::active_theme_paint_tokens(ctx);
    let menu_bar_style = theme_tokens
        .as_ref()
        .map(|tokens| tokens.desktop_menu_bar_style);
    let classic_menu = menu_bar_style == Some(crate::ui_theme::ThemeMenuBarStyle::Classic);
    let flat_menu = menu_bar_style == Some(crate::ui_theme::ThemeMenuBarStyle::Flat);
    let horizontal_padding = theme_tokens
        .as_ref()
        .map(|tokens| tokens.desktop_menu_bar_horizontal_padding)
        .unwrap_or(8.0);
    // A theme-specific menu surface takes precedence when present. Otherwise the
    // app's configured main-view surface remains the fallback for compatibility.
    let dark_mode = ctx.global_style().visuals.dark_mode;
    let settings = app.settings_manager.get();
    let custom_surface_active = crate::app::ui::main_window_custom_surface_active(ctx);
    // With native decorations disabled, the custom title bar and menu are part
    // of the app's shared chrome even while maximized (when the rounded parent
    // frame itself is hidden). Keep their background source identical in both
    // windowed and maximized states.
    let custom_chrome = !crate::app::ui::uses_native_titlebar(settings);
    let main_view_surface = crate::ui_theme::main_view_surface_color(
        ctx,
        &settings.main_view_background,
        settings.main_view_background_opacity,
    );
    let titlebar_color_mode = crate::ui_theme::title_bar_color_mode(settings, ctx);
    let titlebar_surface = crate::ui_theme::title_bar_surface_color_for_settings(ctx, settings);
    // Custom chrome shares the selected title-bar color. Follow-main-view is
    // still exactly the parent's single background layer, so it remains clear
    // here rather than compositing a second translucent copy.
    let background = if custom_chrome {
        titlebar_surface
    } else {
        theme_tokens
            .as_ref()
            .and_then(|tokens| tokens.menu_bar_background)
            .unwrap_or(main_view_surface)
    };
    let mut visuals = ctx.global_style().visuals.clone();
    visuals.panel_fill = background;
    visuals.window_fill = background;
    if crate::ui_theme::os_background_blur_enabled(ctx)
        && !classic_menu
        && !flat_menu
        && !custom_chrome
    {
        let alpha = |color: egui::Color32, opacity: u8| {
            let [r, g, b, _] = color.to_srgba_unmultiplied();
            egui::Color32::from_rgba_unmultiplied(r, g, b, opacity)
        };
        visuals.panel_fill = alpha(visuals.panel_fill, 224);
        visuals.window_fill = alpha(visuals.window_fill, 250);
        visuals.extreme_bg_color = alpha(visuals.extreme_bg_color, 250);
        visuals.faint_bg_color = alpha(visuals.faint_bg_color, 232);
        visuals.code.bg_color = alpha(visuals.code.bg_color, 238);
        visuals.text_edit_bg_color = Some(alpha(visuals.text_edit_bg_color(), 250));
        visuals.widgets.noninteractive.bg_fill = alpha(visuals.widgets.noninteractive.bg_fill, 228);
        visuals.widgets.inactive.bg_fill = alpha(visuals.widgets.inactive.bg_fill, 246);
        visuals.widgets.inactive.weak_bg_fill = alpha(visuals.widgets.inactive.weak_bg_fill, 242);
        visuals.widgets.hovered.bg_fill = alpha(visuals.widgets.hovered.bg_fill, 248);
        visuals.widgets.hovered.weak_bg_fill = alpha(visuals.widgets.hovered.weak_bg_fill, 248);
        visuals.widgets.active.bg_fill = alpha(visuals.widgets.active.bg_fill, 250);
        visuals.widgets.active.weak_bg_fill = alpha(visuals.widgets.active.weak_bg_fill, 250);
        visuals.widgets.open.bg_fill = alpha(visuals.widgets.open.bg_fill, 248);
        visuals.widgets.open.weak_bg_fill = alpha(visuals.widgets.open.weak_bg_fill, 248);
    }
    if classic_menu {
        let face = theme_tokens
            .as_ref()
            .map(|tokens| tokens.palette_panel)
            .unwrap_or(visuals.widgets.noninteractive.bg_fill);
        let sunken = theme_tokens
            .as_ref()
            .and_then(|tokens| tokens.menu_bar_item_open)
            .or_else(|| {
                theme_tokens
                    .as_ref()
                    .map(|tokens| tokens.palette_surface_alt)
            })
            .unwrap_or(visuals.widgets.active.bg_fill);
        let inner = theme_tokens
            .as_ref()
            .map(|tokens| tokens.palette_surface_sunken)
            .unwrap_or(visuals.extreme_bg_color);
        let border = theme_tokens
            .as_ref()
            .and_then(|tokens| tokens.menu_bar_border)
            .or_else(|| theme_tokens.as_ref().map(|tokens| tokens.palette_border))
            .unwrap_or(visuals.window_stroke.color);
        let accent = crate::ui_theme::main_accent_color(ctx);
        let hover = theme_tokens
            .as_ref()
            .and_then(|tokens| tokens.menu_bar_item_hover)
            .unwrap_or_else(|| {
                if dark_mode {
                    accent.linear_multiply(0.48)
                } else {
                    accent
                }
            });
        let text = theme_tokens
            .as_ref()
            .and_then(|tokens| tokens.menu_bar_foreground)
            .or_else(|| theme_tokens.as_ref().map(|tokens| tokens.palette_text))
            .unwrap_or(visuals.text_color());
        visuals.dark_mode = dark_mode;
        visuals.panel_fill = face;
        visuals.window_fill = face;
        visuals.extreme_bg_color = inner;
        visuals.faint_bg_color = sunken;
        visuals.code.bg_color = inner;
        visuals.text_edit_bg_color = Some(inner);
        visuals.widgets.noninteractive.bg_fill = face;
        visuals.widgets.noninteractive.bg_stroke = egui::Stroke::new(1.0_f32, border);
        visuals.widgets.noninteractive.fg_stroke = egui::Stroke::new(1.0_f32, text);
        visuals.widgets.inactive.bg_fill = face;
        visuals.widgets.inactive.weak_bg_fill = face;
        visuals.widgets.inactive.fg_stroke = egui::Stroke::new(1.0_f32, text);
        visuals.widgets.hovered.bg_fill = hover;
        visuals.widgets.hovered.weak_bg_fill = hover;
        visuals.widgets.hovered.fg_stroke = egui::Stroke::new(
            1.0_f32,
            if dark_mode || crate::ui_theme::contrast_prefers_light_text(hover) {
                egui::Color32::WHITE
            } else {
                egui::Color32::BLACK
            },
        );
        visuals.widgets.active.bg_fill = if dark_mode {
            accent.linear_multiply(0.34)
        } else {
            sunken
        };
        visuals.widgets.active.weak_bg_fill = visuals.widgets.active.bg_fill;
        visuals.widgets.active.fg_stroke = egui::Stroke::new(1.0_f32, text);
        visuals.widgets.open.bg_fill = theme_tokens
            .as_ref()
            .and_then(|tokens| tokens.menu_bar_item_open)
            .unwrap_or(if dark_mode { hover } else { sunken });
        visuals.widgets.open.weak_bg_fill = visuals.widgets.open.bg_fill;
        visuals.widgets.open.fg_stroke = egui::Stroke::new(
            1.0_f32,
            crate::ui_theme::ensure_theme_text_contrast(text, visuals.widgets.open.bg_fill),
        );
        // MenuBar temporarily installs its own visuals on the child UI. Reapply
        // the resolved theme radii so this local style cannot override the theme.
        let widget_radius = theme_tokens
            .as_ref()
            .map(|tokens| tokens.widget_corner_radius)
            .unwrap_or(visuals.widgets.inactive.corner_radius);
        let window_radius = theme_tokens
            .as_ref()
            .map(|tokens| tokens.window_corner_radius)
            .unwrap_or(visuals.window_corner_radius);
        let menu_radius = theme_tokens
            .as_ref()
            .map(|tokens| tokens.context_menu_corner_radius)
            .unwrap_or(visuals.menu_corner_radius);
        visuals.widgets.noninteractive.corner_radius = widget_radius;
        visuals.widgets.inactive.corner_radius = widget_radius;
        visuals.widgets.hovered.corner_radius = widget_radius;
        visuals.widgets.active.corner_radius = widget_radius;
        visuals.widgets.open.corner_radius = widget_radius;
        visuals.window_corner_radius = window_radius;
        visuals.menu_corner_radius = menu_radius;
        visuals.window_shadow = egui::epaint::Shadow {
            offset: [0, 0],
            blur: 0,
            spread: 0,
            color: egui::Color32::TRANSPARENT,
        };
        visuals.popup_shadow = visuals.window_shadow;
        visuals.window_stroke = egui::Stroke::new(1.0_f32, border);
        visuals.hyperlink_color = theme_tokens
            .as_ref()
            .map(|tokens| tokens.palette_accent)
            .unwrap_or(visuals.hyperlink_color);
    }
    // Apply menu-bar color tokens for every style, not only the classic
    // Classic menu treatment. A configured foreground is contrast-checked against
    // the menu surface and each interactive state.
    if let Some(tokens) = theme_tokens.as_ref() {
        if let Some(hover) = tokens.menu_bar_item_hover {
            visuals.widgets.hovered.bg_fill = hover;
            visuals.widgets.hovered.weak_bg_fill = hover;
        }
        if let Some(open) = tokens.menu_bar_item_open {
            visuals.widgets.open.bg_fill = open;
            visuals.widgets.open.weak_bg_fill = open;
        }
        if let Some(border) = tokens.menu_bar_border {
            let stroke = egui::Stroke::new(1.0, border);
            visuals.widgets.noninteractive.bg_stroke = stroke;
            visuals.window_stroke = stroke;
        }
        if let Some(preferred) = tokens.menu_bar_foreground {
            visuals.widgets.noninteractive.fg_stroke = egui::Stroke::new(
                1.0,
                crate::ui_theme::ensure_theme_text_contrast(preferred, background),
            );
            visuals.widgets.inactive.fg_stroke = visuals.widgets.noninteractive.fg_stroke;
            visuals.widgets.hovered.fg_stroke = egui::Stroke::new(
                1.0,
                crate::ui_theme::ensure_theme_text_contrast(
                    preferred,
                    visuals.widgets.hovered.bg_fill,
                ),
            );
            visuals.widgets.active.fg_stroke = egui::Stroke::new(
                1.0,
                crate::ui_theme::ensure_theme_text_contrast(
                    preferred,
                    visuals.widgets.active.bg_fill,
                ),
            );
            visuals.widgets.open.fg_stroke = egui::Stroke::new(
                1.0,
                crate::ui_theme::ensure_theme_text_contrast(
                    preferred,
                    visuals.widgets.open.bg_fill,
                ),
            );
        }
        if let Some(secondary) = tokens
            .menu_bar_disabled_foreground
            .or(tokens.menu_bar_shortcut_foreground)
        {
            visuals.weak_text_color = Some(crate::ui_theme::ensure_theme_text_contrast(
                secondary, background,
            ));
        }
    }

    // Keep the panel surface aligned with the selected menu bar background.
    visuals.panel_fill = background;
    // Status and secondary labels stay fully legible on the menu.
    visuals.weak_text_alpha = 1.0;
    let fill = background;
    let bar_visuals = visuals.clone();

    // Keep the top panel only as a dynamic-height layout reservation. The
    // visible menu frame is a content-wrapping frame, not a full-window strip.
    let panel_response = egui::Panel::top("jpeg_viewer_desktop_menu_bar")
        .show_separator_line(false)
        .frame(
            egui::Frame::new()
                .fill(egui::Color32::TRANSPARENT)
                .inner_margin(egui::Margin::ZERO)
                .outer_margin(egui::Margin::ZERO)
                .stroke(egui::Stroke::NONE),
        )
        .show(ui, |panel_ui| {
            panel_ui.style_mut().visuals = bar_visuals.clone();
            let total_width = panel_ui.available_width().max(0.0);
            let compact_labels = total_width < 520.0;
            let item_spacing = theme_tokens
                .as_ref()
                .map(|tokens| {
                    if compact_labels {
                        tokens.desktop_menu_bar_compact_item_spacing
                    } else {
                        tokens.desktop_menu_bar_item_spacing
                    }
                })
                .unwrap_or(if compact_labels { 6.0 } else { 18.0 });
            let button_padding_x = theme_tokens
                .as_ref()
                .map(|tokens| {
                    if compact_labels {
                        tokens.desktop_menu_bar_compact_button_padding_x
                    } else {
                        tokens.desktop_menu_bar_button_padding_x
                    }
                })
                .unwrap_or(if compact_labels { 8.0 } else { 12.0 });
            let is_loading = app.is_loading();
            let native_titlebar = crate::app::ui::uses_native_titlebar(app.settings_manager.get());
            // Keep the menu row compact in both native and custom-titlebar
            // configurations. The former full interact height created a visible
            // empty band between the menu strip and the main view.
            let minimum_menu_item_height = theme_tokens
                .as_ref()
                .map(|tokens| tokens.menu_metrics.item_min_height)
                .unwrap_or(24.0);
            let row_height = (panel_ui.spacing().interact_size.y - 8.0)
                .max(minimum_menu_item_height)
                .max(22.0);
            let max_frame_inset = (total_width.max(0.0) * 0.5).floor().min(i8::MAX as f32);
            let frame_horizontal_inset = if native_titlebar {
                // Keeps the leading icon off the window edge.
                6
            } else {
                horizontal_padding.round().clamp(0.0, max_frame_inset) as i8
            };
            // Frame inner margins are integer pixel values and are part of the
            // frame's total width. Subtract their exact rounded width from the
            // child so the filled frame lands on both panel edges without a
            // one-pixel rounding overflow or a clipped strip.
            let content_width = (total_width - f32::from(frame_horizontal_inset) * 2.0).max(0.0);
            let parent_already_has_menu_surface =
                custom_surface_active && custom_chrome && titlebar_color_mode == "main_view";
            let bar_frame = egui::Frame::new()
                .fill(if parent_already_has_menu_surface {
                    egui::Color32::TRANSPARENT
                } else {
                    fill
                })
                .inner_margin(egui::Margin::symmetric(frame_horizontal_inset, 0))
                .outer_margin(egui::Margin::ZERO)
                .stroke(egui::Stroke::NONE);

            let bar_response = bar_frame.show(panel_ui, |bar_ui| {
                // Child content plus the frame's two horizontal insets exactly
                // equals total_width, so the theme surface spans the whole window.
                bar_ui.set_min_width(content_width);
                bar_ui.set_max_width(content_width);
                bar_ui.set_min_height(row_height);
                bar_ui.set_max_height(row_height);
                bar_ui.spacing_mut().item_spacing.y = 0.0;
                bar_ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Extend);
                bar_ui.horizontal(|row| {
                    row.spacing_mut().item_spacing.x = item_spacing;
                    row.spacing_mut().item_spacing.y = 0.0;
                    row.spacing_mut().button_padding.x = button_padding_x;
                    row.spacing_mut().button_padding.y = 0.0;
                    row.spacing_mut().interact_size.y = row_height;
                    let row_style = row.style().clone();
                    render_menus(app, ctx, row, compact_labels);
                    // Workspace tabs follow the menus, with their own visuals.
                    row.set_style(row_style);
                    app.render_workspace_tabs_inline(row, ctx);

                    // In standalone mode the indicator is part of the menu row;
                    // inline-titlebar mode skips this panel and places it in the view.
                    if is_loading {
                        row.add_space(4.0);
                        let spinner = row.add(egui::Spinner::new().size(14.0));
                        spinner.on_hover_text(loading_status_text(app));
                        if total_width >= 700.0 {
                            row.add_space(4.0);
                            row.label(egui::RichText::new(loading_status_text(app)).small().weak());
                        }
                    }
                });
            });
            bar_response.response.rect.height()
        });
    ctx.data_mut(|data| {
        data.insert_temp(
            egui::Id::unique(MENU_BAR_LAYOUT_HEIGHT_ID),
            panel_response.response.rect.height(),
        );
    });
}

/// Draw the desktop menu widgets inside a caller-owned title-bar row. The menu
/// takes only the width its items use; excess width remains available for the
/// title. There is intentionally no horizontal scroll area.
pub fn render_desktop_menu_bar_in_titlebar(
    app: &mut ViewerApp,
    ctx: &egui::Context,
    ui: &mut egui::Ui,
    row_height: f32,
    available_width: f32,
    foreground: egui::Color32,
) {
    if !uses_desktop_menu_bar(ctx) || available_width <= 0.0 {
        return;
    }

    // This helper is deliberately content-sized. Do not give it the title bar's
    // remaining width or put it in a width-constrained child UI: either can make
    // the menu consume the title's drag region. Loading feedback belongs in the
    // main view while the menu is inline, not beside these menu items.
    let compact_labels = available_width < 540.0;
    let previous_style = ui.style().as_ref().clone();
    ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Extend);
    let theme_tokens = crate::ui_theme::active_theme_paint_tokens(ctx);
    ui.spacing_mut().item_spacing.x = theme_tokens
        .as_ref()
        .map(|tokens| {
            if compact_labels {
                tokens.desktop_menu_bar_compact_item_spacing
            } else {
                tokens.desktop_menu_bar_item_spacing
            }
        })
        .unwrap_or(if compact_labels { 6.0 } else { 12.0 });
    ui.spacing_mut().item_spacing.y = 0.0;
    ui.spacing_mut().button_padding.x = theme_tokens
        .as_ref()
        .map(|tokens| {
            if compact_labels {
                tokens.desktop_menu_bar_compact_button_padding_x
            } else {
                tokens.desktop_menu_bar_button_padding_x
            }
        })
        .unwrap_or(if compact_labels { 8.0 } else { 12.0 });
    ui.spacing_mut().button_padding.y = 0.0;
    ui.spacing_mut().interact_size.y = row_height;
    // Menu labels sit directly on the title bar, so they use its text color.
    // The theme's ordinary text color can vanish there (black on Win98 navy).
    let visuals = ui.visuals_mut();
    visuals.override_text_color = Some(foreground);
    visuals.widgets.noninteractive.fg_stroke.color = foreground;
    // The caller already owns a horizontal title-bar row. Render menu buttons
    // directly into it instead of nesting another MenuBar container, whose
    // allocation can expand to the full available width and erase the title area.
    render_menus(app, ctx, ui, compact_labels);
    *ui.style_mut() = previous_style;
}

fn loading_status_text(app: &ViewerApp) -> String {
    match app.loading_state {
        LoadingState::Indexing => "Indexing…".to_owned(),
        LoadingState::LoadingFullGif => "Loading GIF…".to_owned(),
        LoadingState::VirtualTextureLoading => {
            if let Some(progress) = app.vt_progress
                && progress.total_tiles > 0
            {
                let percent =
                    (progress.prepared_tiles.saturating_mul(100) / progress.total_tiles).min(100);
                return format!("Loading {percent}%");
            }
            "Loading image…".to_owned()
        }
        LoadingState::Loading => "Loading…".to_owned(),
        LoadingState::Idle => String::new(),
    }
}

fn render_leading_icons(app: &mut ViewerApp, ctx: &egui::Context, ui: &mut egui::Ui) {
    let size = ui.spacing().interact_size.y;
    ui.scope(|group| {
        group.spacing_mut().item_spacing.x = 2.0;
        group.spacing_mut().button_padding.x = 0.0;
        app.sidebar_drawer_ui(ctx, group);
        let active =
            app.workspace.active_kind() == crate::app::workspace::WorkspaceTabKind::Masonry;
        let comparing =
            app.workspace.active_kind() == crate::app::workspace::WorkspaceTabKind::Compare;
        let enabled = comparing || app.masonry_toggle_available();
        if crate::app::ui::masonry_toggle_button(group, active, enabled, size)
            .on_hover_text(if active {
                "Return to Viewer"
            } else if comparing {
                "Open Masonry"
            } else {
                "Open current entries in Masonry"
            })
            .clicked()
        {
            app.activate_masonry_from_navigation_button();
        }
    });
}

fn render_menus(app: &mut ViewerApp, ctx: &egui::Context, ui: &mut egui::Ui, compact_labels: bool) {
    // In its own row the bar leads with the sidebar and Masonry icons. An
    // inline bar finds them already beside it in the title bar.
    if !desktop_menu_bar_in_custom_titlebar(app, ctx) {
        render_leading_icons(app, ctx, ui);
    }

    // Keep the popup's normal fills and hover feedback, but remove widget
    // outlines from every command inside the dropdowns. The top-level triggers
    // use a separate fully-transparent style below.
    let mut popup_style = ui.style().as_ref().clone();
    popup_style.visuals.widgets.noninteractive.bg_stroke = egui::Stroke::NONE;
    popup_style.visuals.widgets.inactive.bg_stroke = egui::Stroke::NONE;
    popup_style.visuals.widgets.hovered.bg_stroke = egui::Stroke::NONE;
    popup_style.visuals.widgets.active.bg_stroke = egui::Stroke::NONE;
    popup_style.visuals.widgets.open.bg_stroke = egui::Stroke::NONE;

    // The top-level menu triggers are transparent in every state. Their
    // horizontal button padding is intentionally kept slightly wider to make
    // File/Edit/View/etc. easier to target without making the bar bulky.
    let mut trigger_style = popup_style.clone();
    // MenuButton builds its trigger from Button::new, which otherwise inherits
    // `visuals.button_frame` even when the individual widget fills/strokes are
    // transparent. Disable the frame at the style level as well so no theme can
    // reintroduce a solid button surface or outline.
    trigger_style.visuals.button_frame = false;
    trigger_style.visuals.widgets.inactive.bg_fill = egui::Color32::TRANSPARENT;
    trigger_style.visuals.widgets.inactive.weak_bg_fill = egui::Color32::TRANSPARENT;
    trigger_style.visuals.widgets.inactive.bg_stroke = egui::Stroke::NONE;
    trigger_style.visuals.widgets.noninteractive.bg_fill = egui::Color32::TRANSPARENT;
    trigger_style.visuals.widgets.noninteractive.weak_bg_fill = egui::Color32::TRANSPARENT;
    trigger_style.visuals.widgets.noninteractive.bg_stroke = egui::Stroke::NONE;
    trigger_style.visuals.widgets.hovered.bg_fill = egui::Color32::TRANSPARENT;
    trigger_style.visuals.widgets.hovered.weak_bg_fill = egui::Color32::TRANSPARENT;
    trigger_style.visuals.widgets.hovered.bg_stroke = egui::Stroke::NONE;
    trigger_style.visuals.widgets.active.bg_fill = egui::Color32::TRANSPARENT;
    trigger_style.visuals.widgets.active.weak_bg_fill = egui::Color32::TRANSPARENT;
    trigger_style.visuals.widgets.active.bg_stroke = egui::Stroke::NONE;
    trigger_style.visuals.widgets.open.bg_fill = egui::Color32::TRANSPARENT;
    trigger_style.visuals.widgets.open.weak_bg_fill = egui::Color32::TRANSPARENT;
    trigger_style.visuals.widgets.open.bg_stroke = egui::Stroke::NONE;
    // Triggers have no fill in any state, so a text color picked to contrast
    // with a hover or open fill could vanish. Keep the bar's own text color.
    let bar_text = trigger_style.visuals.widgets.noninteractive.fg_stroke;
    trigger_style.visuals.widgets.inactive.fg_stroke = bar_text;
    trigger_style.visuals.widgets.hovered.fg_stroke = bar_text;
    trigger_style.visuals.widgets.active.fg_stroke = bar_text;
    trigger_style.visuals.widgets.open.fg_stroke = bar_text;
    *ui.style_mut() = trigger_style;

    // Keep the conventional File/Edit/View structure, with Compare under View.
    crate::app::ui::AppMenu::menu_button(ui, "File", |ui| {
        if crate::app::ui::AppMenu::item(ui, "Open File…").clicked() {
            app.handle_command(ctx, ViewerCommand::OpenFile);
            ui.close();
        }
        if crate::app::ui::AppMenu::item(ui, "Open Folder…").clicked() {
            app.handle_command(ctx, ViewerCommand::OpenFolder);
            ui.close();
        }
        if crate::app::ui::AppMenu::item(ui, "⌂  Home").clicked() {
            app.open_home_page();
            ui.close();
        }
        if crate::app::ui::AppMenu::item(ui, "Open Folder + Subfolders…").clicked() {
            app.open_folder_recursively_dialog();
            ui.close();
        }
        let masonry_active =
            app.workspace.active_kind() == crate::app::workspace::WorkspaceTabKind::Masonry;
        let can_print_current = if masonry_active {
            app.workspace
                .active_tab()
                .is_some_and(|tab| !tab.selected.is_empty())
        } else {
            matches!(
                app.workspace.active_kind(),
                crate::app::workspace::WorkspaceTabKind::Viewer
                    | crate::app::workspace::WorkspaceTabKind::Image
            ) && !app.is_home_surface_active()
                && app.image_entries.get(app.current_index).is_some()
        };
        let print_label = if masonry_active {
            "Print selected…  Ctrl+P"
        } else {
            "Print…  Ctrl+P"
        };
        if crate::app::ui::AppMenu::item_enabled(ui, can_print_current, print_label).clicked() {
            app.print_current_image(ctx);
            ui.close();
        }
        let can_share_current =
            !app.is_home_surface_active() && app.image_entries.get(app.current_index).is_some();
        if crate::app::ui::AppMenu::item_enabled(ui, can_share_current, "Share…").clicked() {
            app.share_current_image();
            ui.close();
        }
        let has_path = !app.is_home_surface_active()
            && app
                .current_image_path
                .as_ref()
                .is_some_and(|path| path.is_file());
        if crate::app::ui::AppMenu::item_enabled(ui, has_path, "Open With…").clicked() {
            if let Some(path) = app.current_image_path.as_deref()
                && let Err(error) = crate::app::external_open::open_with(path)
            {
                app.queue_status = Some(format!("Could not open the Open With dialog: {error}"));
            }
            ui.close();
        }
        let locate_path = app
            .current_image_path
            .as_deref()
            .filter(|path| !app.is_home_surface_active() && path.is_file());
        if crate::app::ui::AppMenu::item_enabled(
            ui,
            locate_path.is_some(),
            "Locate in File Manager",
        )
        .clicked()
        {
            if let Some(path) = locate_path
                && let Err(error) = crate::app::external_open::reveal_in_file_manager(path)
            {
                app.queue_status = Some(format!("Could not locate file: {error}"));
            }
            ui.close();
        }
        let can_delete_current = !app.is_home_surface_active()
            && matches!(
                app.image_entries.get(app.current_index),
                Some(crate::imaging::entry::ImageEntry::File(_))
            );
        if crate::app::ui::AppMenu::item_enabled(ui, can_delete_current, "Delete Image…").clicked()
        {
            app.show_delete_confirmation = true;
            ui.close();
        }
        crate::app::ui::AppMenu::separator(ui);
        if crate::app::ui::AppMenu::item(ui, "Settings…").clicked() {
            crate::app::ui::toggle_settings_menu(app, ctx);
            ui.close();
        }
        crate::app::ui::AppMenu::separator(ui);
        if crate::app::ui::AppMenu::item(ui, "Quit").clicked() {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            ui.close();
        }
    });

    crate::app::ui::AppMenu::menu_button(ui, "Edit", |ui| {
        let has_image = !app.image_entries.is_empty();
        if crate::app::ui::AppMenu::item_enabled(ui, has_image, "Copy Image").clicked() {
            app.copy_image_to_clipboard();
            ui.close();
        }
        crate::app::ui::AppMenu::separator(ui);
        let can_edit =
            !app.is_home_surface_active() && !app.image_entries.is_empty() && !app.is_loading();
        if crate::app::ui::AppMenu::item_enabled(ui, can_edit, "Edit Image…").clicked() {
            app.start_editing(ctx);
            ui.close();
        }
        if crate::app::ui::AppMenu::item_enabled(ui, can_edit, "Crop Image…").clicked() {
            app.start_crop_tool(ctx);
            ui.close();
        }
        crate::app::ui::AppMenu::separator(ui);
        if crate::app::ui::AppMenu::item_enabled(ui, can_edit, "Rotate Clockwise").clicked() {
            app.rotate_current_clockwise(ctx);
            ui.close();
        }
        if crate::app::ui::AppMenu::item_enabled(ui, can_edit, "Rotate Counterclockwise").clicked()
        {
            app.rotate_current_counterclockwise(ctx);
            ui.close();
        }
    });

    crate::app::ui::AppMenu::menu_button(ui, "View", |ui| {
        let pinned = app.window_always_on_top;
        if crate::app::ui::AppMenu::item_selected(
            ui,
            pinned,
            if pinned {
                "Unpin Window"
            } else {
                "Pin Window to Top"
            },
        )
        .clicked()
        {
            app.window_always_on_top = !pinned;
            let level = if app.window_always_on_top {
                egui::WindowLevel::AlwaysOnTop
            } else {
                egui::WindowLevel::Normal
            };
            ctx.send_viewport_cmd(egui::ViewportCommand::WindowLevel(level));
            ui.close();
        }
        let current_is_raw = app
            .image_entries
            .get(app.current_index)
            .is_some_and(|entry| {
                let name = match entry {
                    crate::imaging::entry::ImageEntry::File(path) => path.as_path(),
                    crate::imaging::entry::ImageEntry::Zip(item) => {
                        std::path::Path::new(&item.name)
                    }
                    crate::imaging::entry::ImageEntry::S7z(item) => {
                        std::path::Path::new(&item.name)
                    }
                    crate::imaging::entry::ImageEntry::Rar(item) => {
                        std::path::Path::new(&item.name)
                    }
                };
                name.extension()
                    .and_then(|extension| extension.to_str())
                    .and_then(crate::imaging::core::ImageFormat::from_extension)
                    == Some(crate::imaging::core::ImageFormat::CameraRaw)
            });
        if current_is_raw {
            let raw_label = if app.showing_raw_developed {
                "RAW developed (full resolution)"
            } else {
                "View RAW (full quality)"
            };
            if crate::app::ui::AppMenu::item_enabled(
                ui,
                !app.showing_raw_developed && !app.is_loading(),
                raw_label,
            )
            .clicked()
            {
                app.load_current_image_as_raw();
                ui.close();
            }
        }
        if app.current_entry_is_svg() {
            let svg_label = if app.current_svg_rasterized() {
                "View SVG as vector"
            } else {
                "Rasterize SVG"
            };
            if crate::app::ui::AppMenu::item(ui, svg_label).clicked() {
                app.toggle_svg_rasterized();
                ui.close();
            }
        }
        crate::app::ui::AppMenu::separator(ui);
        if crate::app::ui::AppMenu::item(ui, "Compare")
            .on_hover_text("Open the side-by-side image comparison workspace")
            .clicked()
        {
            let entries = if app.is_home_surface_active() {
                Vec::new()
            } else {
                app.image_entries
                    .get(app.current_index)
                    .cloned()
                    .into_iter()
                    .collect()
            };
            app.open_compare_workspace(entries);
            ui.close();
        }
        if crate::app::ui::AppMenu::item_enabled(
            ui,
            !app.image_entries.is_empty(),
            "Masonry · Current entries",
        )
        .clicked()
        {
            app.open_local_masonry();
            ui.close();
        }
        if crate::app::ui::AppMenu::item_enabled(
            ui,
            app.current_directory.is_some(),
            "Masonry · Current folder",
        )
        .clicked()
        {
            app.open_folder_masonry();
            ui.close();
        }
        crate::app::ui::AppMenu::separator(ui);
        if crate::app::ui::AppMenu::item_selected(
            ui,
            !app.sidebar_queue_tab && !app.sidebar_favorites_tab && !app.sidebar_info_tab,
            "Browse Sidebar",
        )
        .clicked()
        {
            select_sidebar_tab(app, "browse");
            ui.close();
        }
        if crate::app::ui::AppMenu::item_selected(ui, app.sidebar_queue_tab, "Queue Sidebar")
            .clicked()
        {
            select_sidebar_tab(app, "queue");
            ui.close();
        }
        if crate::app::ui::AppMenu::item_selected(
            ui,
            app.sidebar_favorites_tab,
            "Favorites Sidebar",
        )
        .clicked()
        {
            select_sidebar_tab(app, "favorites");
            ui.close();
        }
        if crate::app::ui::AppMenu::item_selected(ui, app.sidebar_info_tab, "File Information")
            .clicked()
        {
            select_sidebar_tab(app, "info");
            ui.close();
        }
        if crate::app::ui::AppMenu::item_selected(
            ui,
            app.settings_manager.get().show_file_sidebar,
            if app.settings_manager.get().show_file_sidebar {
                "Hide Sidebar"
            } else {
                "Show Sidebar"
            },
        )
        .clicked()
        {
            let visible = !app.settings_manager.get().show_file_sidebar;
            let _ = app
                .settings_manager
                .update(|settings| settings.show_file_sidebar = visible);
            ui.close();
        }
        if crate::app::ui::AppMenu::item_enabled_selected(
            ui,
            !app.is_home_surface_active() && !app.image_entries.is_empty(),
            app.inspect_mode,
            if app.inspect_mode {
                "Inspect ✓"
            } else {
                "Inspect"
            },
        )
        .clicked()
        {
            app.toggle_inspect_mode(ctx);
            ui.close();
        }
        crate::app::ui::AppMenu::separator(ui);
        if crate::app::ui::AppMenu::item_enabled(ui, !app.image_entries.is_empty(), "Zoom In")
            .clicked()
        {
            app.handle_command(ctx, ViewerCommand::ZoomIn);
            ui.close();
        }
        if crate::app::ui::AppMenu::item_enabled(ui, !app.image_entries.is_empty(), "Zoom Out")
            .clicked()
        {
            app.handle_command(ctx, ViewerCommand::ZoomOut);
            ui.close();
        }
        if crate::app::ui::AppMenu::item_enabled(ui, !app.image_entries.is_empty(), "Fit to Window")
            .clicked()
        {
            app.handle_command(ctx, ViewerCommand::MakeFit);
            ui.close();
        }
        if crate::app::ui::AppMenu::item_with_shortcut_enabled(
            ui,
            !app.is_home_surface_active() && !app.image_entries.is_empty(),
            "Wrap Window Around Image",
            "Ctrl+Alt+W",
        )
        .clicked()
        {
            app.handle_command(ctx, ViewerCommand::WrapWindowToImage);
            ui.close();
        }
        if crate::app::ui::AppMenu::item_enabled(
            ui,
            !app.image_entries.is_empty(),
            "Actual Size (100%)",
        )
        .clicked()
        {
            app.handle_command(ctx, ViewerCommand::ResetZoom);
            ui.close();
        }
        let fullscreen = ctx.input(|input| input.viewport().fullscreen.unwrap_or(false));
        if crate::app::ui::AppMenu::item_selected(
            ui,
            fullscreen,
            if fullscreen {
                "Exit Fullscreen"
            } else {
                "Fullscreen"
            },
        )
        .clicked()
        {
            app.handle_command(ctx, ViewerCommand::ToggleFullscreen);
            ui.close();
        }
        if app.is_gif && crate::app::ui::AppMenu::item(ui, "Play / Pause GIF").clicked() {
            app.handle_command(ctx, ViewerCommand::ToggleGifPlay);
            ui.close();
        }
        if crate::app::ui::AppMenu::item(ui, "Compact Controls").clicked() {
            app.handle_command(ctx, ViewerCommand::ToggleCompact);
            ui.close();
        }
    });

    crate::app::ui::AppMenu::menu_button(ui, "Queue", |ui| {
        // Keep queue actions flat rather than nesting submenus. This follows
        // desktop menu guidance to group related actions with separators and
        // avoid nested menu hierarchies that are difficult to navigate.
        let has_image = !app.image_entries.is_empty();
        if crate::app::ui::AppMenu::item(ui, "Add Files…").clicked() {
            if let Some(paths) = rfd::FileDialog::new().pick_files() {
                let mut added = 0usize;
                for path in paths {
                    added += usize::from(app.add_queue_path(path));
                }
                app.queue_status = Some(format!("Added {added} file(s)."));
            }
            ui.close();
        }
        if crate::app::ui::AppMenu::item_enabled(ui, has_image, "Add Current Image").clicked() {
            app.add_current_image_to_queue();
            ui.close();
        }
        if crate::app::ui::AppMenu::item_enabled(ui, has_image, "Add Current View Images").clicked()
        {
            app.add_current_folder_images();
            ui.close();
        }
        if crate::app::ui::AppMenu::item(ui, "Use Browse List If Queue Is Empty").clicked() {
            if app.queue_paths.is_empty() {
                app.add_current_folder_images();
            } else {
                app.queue_status =
                    Some("Queue is not empty; existing items were preserved.".into());
            }
            ui.close();
        }
        if crate::app::ui::AppMenu::item(ui, "Add Folder Recursively…").clicked() {
            if let Some(folder) = rfd::FileDialog::new().pick_folder() {
                let added = app.add_folder_recursively(&folder);
                app.queue_status = Some(format!("Added {added} image(s) from folder tree."));
            }
            ui.close();
        }
        if crate::app::ui::AppMenu::item(ui, "Add Folder as One Entry…").clicked() {
            if let Some(folder) = rfd::FileDialog::new().pick_folder() {
                let added = app.add_queue_path(folder);
                app.queue_status = Some(if added {
                    "Added folder as one queue entry.".into()
                } else {
                    "Folder is already in the queue.".into()
                });
            }
            ui.close();
        }

        crate::app::ui::AppMenu::separator(ui);
        if crate::app::ui::AppMenu::item_enabled(
            ui,
            !app.queue_paths.is_empty(),
            "Open Queue in Viewer",
        )
        .clicked()
        {
            app.open_queue_in_viewer(ctx);
            ui.close();
        }
        if crate::app::ui::AppMenu::item_enabled(
            ui,
            app.queue_previous_entries.is_some(),
            "Return to Previous View",
        )
        .clicked()
        {
            app.return_to_previous_view(ctx);
            ui.close();
        }
        crate::app::ui::AppMenu::separator(ui);
        if crate::app::ui::AppMenu::item(ui, "Save Queue…").clicked() {
            app.save_queue_dialog();
            ui.close();
        }
        if crate::app::ui::AppMenu::item(ui, "Load Queue…").clicked() {
            app.load_queue_dialog();
            ui.close();
        }
        if crate::app::ui::AppMenu::item(ui, "Export Queue Paths…").clicked() {
            app.export_queue_paths();
            ui.close();
        }
        crate::app::ui::AppMenu::separator(ui);
        let mut repeat = app.queue_repeat;
        if crate::app::ui::AppMenu::toggle(ui, &mut repeat, "Repeat Queue").changed() {
            app.queue_repeat = repeat;
        }
        if crate::app::ui::AppMenu::item_enabled(ui, !app.queue_paths.is_empty(), "Clear Queue")
            .clicked()
        {
            if app.queue_mode && !app.return_to_previous_view(ctx) {
                ui.close();
                return;
            }
            app.queue_paths.clear();
            app.queue_root = None;
            app.queue_mode = false;
            app.queue_status = Some("Queue cleared.".into());
            ui.close();
        }
    });

    crate::app::ui::AppMenu::menu_button(
        ui,
        if compact_labels { "Fav." } else { "Favorites" },
        |ui| {
            app.ensure_favorites_loaded();
            if crate::app::ui::AppMenu::item_enabled(
                ui,
                !app.image_entries.is_empty(),
                "Toggle Current Image Favorite",
            )
            .clicked()
            {
                app.add_current_image_to_favorites();
                ui.close();
            }
            if crate::app::ui::AppMenu::item(ui, "Add Files…").clicked() {
                if let Some(paths) = rfd::FileDialog::new().pick_files() {
                    for path in paths {
                        app.add_favorite_path(path);
                    }
                }
                ui.close();
            }
            if crate::app::ui::AppMenu::item(ui, "Add Folder as Entry…").clicked() {
                if let Some(folder) = rfd::FileDialog::new().pick_folder() {
                    app.add_favorite_path(folder);
                }
                ui.close();
            }
            if crate::app::ui::AppMenu::item(ui, "Remove Unavailable Favorites").clicked() {
                let before = app.favorite_paths.len();
                app.favorite_paths.retain(|path| path.exists());
                app.save_favorites_for_ui();
                app.queue_status = Some(format!(
                    "Removed {} unavailable favorite(s).",
                    before - app.favorite_paths.len()
                ));
                ui.close();
            }
            crate::app::ui::AppMenu::separator(ui);
            if crate::app::ui::AppMenu::item(ui, "Show Favorites Sidebar").clicked() {
                select_sidebar_tab(app, "favorites");
                ui.close();
            }
            crate::app::ui::AppMenu::label(
                ui,
                format!("{} saved item(s)", app.favorite_paths.len()),
            );
        },
    );

    #[cfg(debug_assertions)]
    crate::app::ui::AppMenu::menu_button(ui, "Debug", |ui| {
        if crate::app::ui::AppMenu::item_with_shortcut(ui, "Toggle Debug Window", "F12").clicked() {
            app.toggle_debug_window(ctx);
            ui.close();
        }
    });

    crate::app::ui::AppMenu::menu_button(ui, "Help", |ui| {
        if crate::app::ui::AppMenu::item(ui, "Help and About JPEG Viewer…").clicked() {
            app.toggle_help_menu(ctx);
            ui.close();
        }
        ui.separator();
        if crate::app::ui::AppMenu::item(ui, "Report an Issue…").clicked() {
            app.open_feedback(crate::app::feedback::Feedback::Issue);
            ui.close();
        }
        if crate::app::ui::AppMenu::item(ui, "Suggest a Feature…").clicked() {
            app.open_feedback(crate::app::feedback::Feedback::Feature);
            ui.close();
        }
    });

    *ui.style_mut() = popup_style;
}

fn select_sidebar_tab(app: &mut ViewerApp, tab: &str) {
    let _ = app
        .settings_manager
        .update(|settings| settings.show_file_sidebar = true);
    app.sidebar_queue_tab = tab == "queue";
    app.sidebar_favorites_tab = tab == "favorites";
    app.sidebar_info_tab = tab == "info";
    app.queue_drop_rect = None;
    if tab == "favorites" {
        app.ensure_favorites_loaded();
    }
}

/// Incremented on each opening so the Help window starts centered each time,
/// but remains movable for the duration of that opening.
pub fn desktop_menu_bar_generation_for_help(ctx: &egui::Context) -> u64 {
    ctx.data(|data| {
        data.get_temp::<u64>(egui::Id::unique(HELP_WINDOW_GENERATION_ID))
            .unwrap_or(0)
    })
}

pub fn bump_help_window_generation(ctx: &egui::Context) {
    ctx.data_mut(|data| {
        let id = egui::Id::unique(HELP_WINDOW_GENERATION_ID);
        let next = data.get_temp::<u64>(id).unwrap_or(0).wrapping_add(1);
        data.insert_temp(id, next);
    });
}

#[cfg(test)]
mod preference_tests {
    use super::*;

    #[test]
    fn desktop_menu_bar_respects_user_then_theme_then_safe_default() {
        let ctx = egui::Context::default();
        crate::ui_theme::set_look_profile(&ctx, "native");
        crate::ui_theme::set_theme_feature_preferences(
            &ctx,
            crate::ui_theme::ThemeFeaturePreferences {
                desktop_menu_bar: Some("on".to_owned()),
                ..Default::default()
            },
        );
        set_desktop_menu_bar_preference(&ctx, "auto");
        assert!(uses_desktop_menu_bar(&ctx));

        set_desktop_menu_bar_preference(&ctx, "off");
        assert!(!uses_desktop_menu_bar(&ctx));

        set_desktop_menu_bar_preference(&ctx, "on");
        crate::ui_theme::set_look_profile(&ctx, "native");
        assert!(uses_desktop_menu_bar(&ctx));
    }

    #[test]
    fn automatic_menu_bar_does_not_infer_from_profile_identity() {
        let ctx = egui::Context::default();
        crate::ui_theme::set_look_profile(&ctx, "win98");
        crate::ui_theme::set_theme_feature_preferences(
            &ctx,
            crate::ui_theme::ThemeFeaturePreferences::default(),
        );
        set_desktop_menu_bar_preference(&ctx, "auto");
        assert!(!uses_desktop_menu_bar(&ctx));
    }
}
