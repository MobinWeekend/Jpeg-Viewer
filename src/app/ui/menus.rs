//! Shared native menu architecture for desktop menus and context menus.
//!
//! This layer centralizes menu popup appearance and repeated item helpers while
//! delegating keyboard traversal, pointer interaction, submenu state, closing,
//! and accessibility to egui's native menu widgets.

use crate::app::ui::svg_icons::{SvgIcon, svg_icon_texture};
use crate::ui_theme::external::{
    ThemeContextMenuBorderStyle, ThemeContextMenuStyle, ThemeMenuMetrics, active_theme_paint_tokens,
};
use eframe::egui;

/// Application menu helpers. Methods deliberately return egui's native
/// responses so callers retain their existing command and close behavior.
pub(crate) struct AppMenu;

impl AppMenu {
    /// Show a pointer-anchored context menu with the shared theme and sizing
    /// policy. egui retains popup positioning, keyboard traversal, and normal
    /// dismissal; the wrapper prevents a secondary click that repositions an
    /// open context menu from also dismissing it on that same frame.
    pub(crate) fn context_menu(
        response: &egui::Response,
        add_contents: impl FnOnce(&mut egui::Ui),
    ) -> Option<egui::InnerResponse<()>> {
        // While a submenu of tick boxes is showing, only an outside click closes.
        let behavior = if menu_held_open(&response.ctx) {
            egui::PopupCloseBehavior::CloseOnClickOutside
        } else {
            egui::PopupCloseBehavior::CloseOnClick
        };
        Self::context_menu_closing(response, behavior, add_contents)
    }

    /// Context menu holding live controls: it stays open while they are used
    /// and closes on an outside click, Escape, or an explicit `ui.close()`.
    pub(crate) fn persistent_context_menu(
        response: &egui::Response,
        add_contents: impl FnOnce(&mut egui::Ui),
    ) -> Option<egui::InnerResponse<()>> {
        Self::context_menu_closing(
            response,
            egui::PopupCloseBehavior::CloseOnClickOutside,
            add_contents,
        )
    }

    fn context_menu_closing(
        response: &egui::Response,
        behavior: egui::PopupCloseBehavior,
        add_contents: impl FnOnce(&mut egui::Ui),
    ) -> Option<egui::InnerResponse<()>> {
        let style = menu_style_modifier(&response.ctx);
        let frame = context_menu_frame(&response.ctx);
        // A secondary click on the anchor reopens the context menu at the new
        // pointer position. Ignore that same click for popup dismissal; without
        // this, egui can treat the repositioning click as an outside click and
        // close the menu immediately after moving it.
        let close_behavior = if response.secondary_clicked() {
            egui::PopupCloseBehavior::IgnoreClicks
        } else {
            behavior
        };
        let shown = egui::Popup::context_menu(response)
            .close_behavior(close_behavior)
            .style(style)
            .frame(frame)
            .show(add_contents);

        if let Some(inner) = shown.as_ref() {
            paint_beveled_menu_border_if_needed(&response.ctx, &inner.response);
        }

        shown
    }

    /// Show a standard menu-bar trigger and its popup using the shared menu
    /// configuration. The returned pair matches egui's MenuButton API.
    pub(crate) fn menu_button<R>(
        ui: &mut egui::Ui,
        label: impl Into<egui::WidgetText>,
        add_contents: impl FnOnce(&mut egui::Ui) -> R,
    ) -> (egui::Response, Option<egui::InnerResponse<R>>) {
        let ctx = ui.ctx().clone();
        let config = menu_config(&ctx);
        let result = egui::containers::menu::MenuButton::new(label)
            .config(config)
            .ui(ui, add_contents);
        if let Some(inner) = result.1.as_ref() {
            paint_beveled_menu_border_if_needed(&ctx, &inner.response);
        }
        result
    }

    /// Show a hover-open submenu using egui's native submenu state machine.
    /// Retained as part of the shared menu API for menu migrations that need
    /// nested actions; current application menus do not yet define submenus.
    #[allow(dead_code)]
    pub(crate) fn submenu<R>(
        ui: &mut egui::Ui,
        label: impl Into<egui::WidgetText>,
        add_contents: impl FnOnce(&mut egui::Ui) -> R,
    ) -> Option<egui::InnerResponse<R>> {
        let ctx = ui.ctx().clone();
        let result = egui::containers::menu::SubMenuButton::new(label)
            .config(menu_config(&ctx))
            .ui(ui, add_contents);
        if let Some(inner) = result.1.as_ref() {
            paint_beveled_menu_border_if_needed(&ctx, &inner.response);
        }
        result.1
    }

    /// A submenu of tick boxes: using one closes neither it nor its parent.
    pub(crate) fn toggle_submenu<R>(
        ui: &mut egui::Ui,
        label: impl Into<egui::WidgetText>,
        add_contents: impl FnOnce(&mut egui::Ui) -> R,
    ) {
        Self::toggle_submenu_icon(ui, None, label, add_contents);
    }

    /// `toggle_submenu` with an optional leading icon on its row.
    pub(crate) fn toggle_submenu_icon<R>(
        ui: &mut egui::Ui,
        icon: Option<SvgIcon>,
        label: impl Into<egui::WidgetText>,
        add_contents: impl FnOnce(&mut egui::Ui) -> R,
    ) {
        let ctx = ui.ctx().clone();
        let config =
            menu_config(&ctx).close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside);
        let size = egui::Vec2::splat(menu_metrics(&ctx).icon_size);
        let image = icon
            .and_then(|icon| svg_icon_texture(&ctx, icon, size.x))
            .map(|texture| egui::Image::from_texture((texture.id(), size)).fit_to_exact_size(size));
        let submenu = if let Some(image) = image {
            egui::containers::menu::SubMenuButton::from_button(
                egui::Button::image_and_text(image, label)
                    .image_tint_follows_text_color(true)
                    .right_text(egui::containers::menu::SubMenuButton::arrow_atom(None)),
            )
        } else {
            egui::containers::menu::SubMenuButton::new(label)
        };
        let result = submenu.config(config).ui(ui, |ui| {
            let pass = ui.ctx().cumulative_pass_nr();
            ui.ctx()
                .data_mut(|data| data.insert_temp(menu_hold_id(), pass));
            add_contents(ui)
        });
        if let Some(inner) = result.1.as_ref() {
            paint_beveled_menu_border_if_needed(&ctx, &inner.response);
        }
    }

    /// Standard enabled menu command.
    pub(crate) fn item(ui: &mut egui::Ui, label: impl Into<egui::WidgetText>) -> egui::Response {
        let min_height = menu_metrics(ui.ctx()).item_min_height;
        ui.add(egui::Button::new(label).min_size(egui::vec2(0.0, min_height)))
    }

    /// Menu command with a separate availability condition. The widget remains
    /// in the menu when disabled, allowing users to discover unavailable work.
    pub(crate) fn item_enabled(
        ui: &mut egui::Ui,
        enabled: bool,
        label: impl Into<egui::WidgetText>,
    ) -> egui::Response {
        let min_height = menu_metrics(ui.ctx()).item_min_height;
        ui.add_enabled(
            enabled,
            egui::Button::new(label).min_size(egui::vec2(0.0, min_height)),
        )
    }

    /// Selected menu command. Uses egui's native selected-button semantics.
    pub(crate) fn item_selected(
        ui: &mut egui::Ui,
        selected: bool,
        label: impl Into<egui::WidgetText>,
    ) -> egui::Response {
        let min_height = menu_metrics(ui.ctx()).item_min_height;
        ui.add(
            egui::Button::new(label)
                .selected(selected)
                .min_size(egui::vec2(0.0, min_height)),
        )
    }

    /// Menu command with independent enabled and selected states.
    pub(crate) fn item_enabled_selected(
        ui: &mut egui::Ui,
        enabled: bool,
        selected: bool,
        label: impl Into<egui::WidgetText>,
    ) -> egui::Response {
        let min_height = menu_metrics(ui.ctx()).item_min_height;
        ui.add_enabled(
            enabled,
            egui::Button::new(label)
                .selected(selected)
                .min_size(egui::vec2(0.0, min_height)),
        )
    }

    /// A menu command with a visually subdued shortcut suffix. The full label
    /// remains a single native Button, preserving focus and activation behavior.
    #[cfg(debug_assertions)]
    pub(crate) fn item_with_shortcut(
        ui: &mut egui::Ui,
        label: &str,
        shortcut: &str,
    ) -> egui::Response {
        Self::item_with_shortcut_enabled(ui, true, label, shortcut)
    }

    /// Enabled/disabled variant of the shortcut-labelled menu command.
    pub(crate) fn item_with_shortcut_enabled(
        ui: &mut egui::Ui,
        enabled: bool,
        label: &str,
        shortcut: &str,
    ) -> egui::Response {
        let tokens = active_theme_paint_tokens(ui.ctx());
        let shortcut_color = if enabled {
            tokens
                .as_ref()
                .and_then(|tokens| tokens.context_menu_shortcut_foreground)
        } else {
            tokens
                .as_ref()
                .and_then(|tokens| tokens.context_menu_disabled_foreground)
        }
        .unwrap_or_else(|| ui.visuals().weak_text_color());
        let text = egui::WidgetText::concat(
            ui,
            [
                egui::RichText::new(label),
                egui::RichText::new(format!("    {shortcut}"))
                    .color(shortcut_color)
                    .size(ui.text_style_height(&egui::TextStyle::Small)),
            ],
        );
        Self::item_enabled(ui, enabled, text)
    }

    /// Checkbox/toggle menu entry. The mutable value and checkbox role are
    /// retained instead of disguising a stateful option as a command button.
    pub(crate) fn toggle(
        ui: &mut egui::Ui,
        checked: &mut bool,
        label: impl Into<egui::WidgetText>,
    ) -> egui::Response {
        let min_height = menu_metrics(ui.ctx()).item_min_height;
        ui.add_sized(
            [ui.available_width(), min_height],
            egui::Checkbox::new(checked, label),
        )
    }

    /// Cached-SVG icon and label menu entry. It uses a native Button instead of
    /// custom pointer painting, retaining keyboard focus and accessible text.
    pub(crate) fn icon_item(
        ui: &mut egui::Ui,
        icon: SvgIcon,
        label: impl Into<egui::WidgetText>,
    ) -> egui::Response {
        Self::icon_item_enabled(ui, true, icon, label)
    }

    /// Icon menu entry that stays visible, dimmed, while unavailable.
    pub(crate) fn icon_item_enabled(
        ui: &mut egui::Ui,
        enabled: bool,
        icon: SvgIcon,
        label: impl Into<egui::WidgetText>,
    ) -> egui::Response {
        let metrics = menu_metrics(ui.ctx());
        let image = svg_icon_texture(ui.ctx(), icon, metrics.icon_size).map(|texture| {
            let size = egui::vec2(metrics.icon_size, metrics.icon_size);
            egui::Image::from_texture((texture.id(), size)).fit_to_exact_size(size)
        });
        let button = if let Some(image) = image {
            egui::Button::image_and_text(image, label).image_tint_follows_text_color(true)
        } else {
            egui::Button::new(label)
        };
        ui.add_enabled(
            enabled,
            button.min_size(egui::vec2(0.0, metrics.item_min_height)),
        )
    }

    /// Square icon-only menu action used by the main image context-menu strip.
    /// The hover text is also assigned as the accessible name.
    pub(crate) fn icon_action(ui: &mut egui::Ui, icon: SvgIcon, label: &str) -> egui::Response {
        let metrics = menu_metrics(ui.ctx());
        let image = svg_icon_texture(ui.ctx(), icon, metrics.icon_size).map(|texture| {
            let size = egui::vec2(metrics.icon_size, metrics.icon_size);
            egui::Image::from_texture((texture.id(), size)).fit_to_exact_size(size)
        });
        let response = if let Some(image) = image {
            ui.add(
                egui::Button::image(image)
                    .image_tint_follows_text_color(true)
                    .min_size(egui::vec2(
                        metrics.icon_action_size,
                        metrics.icon_action_size,
                    )),
            )
        } else {
            ui.add(egui::Button::new("•").min_size(egui::vec2(
                metrics.icon_action_size,
                metrics.icon_action_size,
            )))
        };
        response
            .accessible_name(label.to_owned())
            .on_hover_text(label)
    }

    pub(crate) fn separator(ui: &mut egui::Ui) {
        ui.separator();
    }

    pub(crate) fn label(ui: &mut egui::Ui, text: impl Into<egui::WidgetText>) -> egui::Response {
        ui.label(text)
    }
}

fn menu_hold_id() -> egui::Id {
    egui::Id::unique("jpeg_viewer_menu_held_open")
}

/// Whether a tick box submenu was drawn in this pass or the one before.
fn menu_held_open(ctx: &egui::Context) -> bool {
    let drawn = ctx.data(|data| data.get_temp::<u64>(menu_hold_id()));
    drawn.is_some_and(|pass| ctx.cumulative_pass_nr().saturating_sub(pass) <= 1)
}

fn menu_metrics(ctx: &egui::Context) -> ThemeMenuMetrics {
    active_theme_paint_tokens(ctx)
        .map(|tokens| tokens.menu_metrics)
        .unwrap_or_default()
}

fn menu_config(ctx: &egui::Context) -> egui::containers::menu::MenuConfig {
    let metrics = menu_metrics(ctx);
    egui::containers::menu::MenuConfig::new()
        .submenu_gap(metrics.submenu_gap)
        .style(menu_style_modifier(ctx))
}

fn menu_style_modifier(ctx: &egui::Context) -> egui::style::StyleModifier {
    let tokens = active_theme_paint_tokens(ctx);
    let metrics = tokens
        .as_ref()
        .map(|tokens| tokens.menu_metrics)
        .unwrap_or_default();
    egui::style::StyleModifier::new(move |style| {
        egui::containers::menu::menu_style(style);
        style.spacing.menu_margin = egui::Margin::same(metrics.popup_margin);
        style.spacing.item_spacing = egui::vec2(metrics.item_spacing, metrics.item_spacing);
        style.spacing.button_padding.x = metrics.horizontal_padding;
        style.spacing.interact_size.y = style.spacing.interact_size.y.max(metrics.item_min_height);
        // Menu commands are not framed application buttons. Keep their row
        // backgrounds/hover feedback but remove per-widget outlines, matching
        // the previous desktop dropdown treatment.
        style.visuals.widgets.noninteractive.bg_stroke = egui::Stroke::NONE;
        style.visuals.widgets.inactive.bg_stroke = egui::Stroke::NONE;
        style.visuals.widgets.hovered.bg_stroke = egui::Stroke::NONE;
        style.visuals.widgets.active.bg_stroke = egui::Stroke::NONE;
        style.visuals.widgets.open.bg_stroke = egui::Stroke::NONE;

        let Some(tokens) = tokens.as_ref() else {
            return;
        };

        style.visuals.menu_corner_radius = tokens.context_menu_corner_radius;
        style.visuals.widgets.inactive.corner_radius = tokens.context_menu_corner_radius;
        style.visuals.widgets.hovered.corner_radius = tokens.context_menu_corner_radius;
        style.visuals.widgets.active.corner_radius = tokens.context_menu_corner_radius;
        style.visuals.widgets.open.corner_radius = tokens.context_menu_corner_radius;

        if let Some(background) = tokens.context_menu_background {
            style.visuals.window_fill = background;
        }
        style.visuals.window_stroke = match tokens.context_menu_border_style {
            ThemeContextMenuBorderStyle::None => egui::Stroke::NONE,
            ThemeContextMenuBorderStyle::Beveled if tokens.bevel.is_some() => egui::Stroke::NONE,
            ThemeContextMenuBorderStyle::Beveled => egui::Stroke::new(
                metrics.border_stroke,
                tokens.context_menu_border.unwrap_or(tokens.palette_border),
            ),
            ThemeContextMenuBorderStyle::Inherit => style.visuals.window_stroke,
            ThemeContextMenuBorderStyle::Solid => tokens
                .context_menu_border
                .map(|border| egui::Stroke::new(metrics.border_stroke, border))
                .unwrap_or(style.visuals.window_stroke),
        };

        let foreground = tokens
            .context_menu_foreground
            .unwrap_or(tokens.palette_text);
        // Foreground stroke width belongs to egui's text styling; only replace
        // the color here. Popup border width must not affect text/icon rendering.
        let mut inactive_foreground = style.visuals.widgets.inactive.fg_stroke;
        inactive_foreground.color = foreground;
        style.visuals.widgets.inactive.fg_stroke = inactive_foreground;
        let mut noninteractive_foreground = style.visuals.widgets.noninteractive.fg_stroke;
        noninteractive_foreground.color = foreground;
        style.visuals.widgets.noninteractive.fg_stroke = noninteractive_foreground;

        if let Some(hover) = tokens.context_menu_item_hover {
            style.visuals.widgets.hovered.bg_fill = hover;
            style.visuals.widgets.active.bg_fill = hover;
        }
        if let Some(foreground) = tokens.context_menu_item_hover_foreground {
            let mut hovered_stroke = style.visuals.widgets.hovered.fg_stroke;
            hovered_stroke.color = foreground;
            style.visuals.widgets.hovered.fg_stroke = hovered_stroke;
            let mut active_stroke = style.visuals.widgets.active.fg_stroke;
            active_stroke.color = foreground;
            style.visuals.widgets.active.fg_stroke = active_stroke;
        }
        if let Some(selected) = tokens.context_menu_item_selected {
            style.visuals.selection.bg_fill = selected;
            style.visuals.widgets.open.bg_fill = selected;
        }
        if let Some(foreground) = tokens.context_menu_item_selected_foreground {
            style.visuals.selection.stroke.color = foreground;
            style.visuals.widgets.open.fg_stroke.color = foreground;
        }
        if let Some(separator) = tokens.context_menu_separator {
            style.visuals.widgets.noninteractive.bg_stroke =
                egui::Stroke::new(metrics.separator_stroke, separator);
        }

        match tokens.context_menu_style {
            ThemeContextMenuStyle::Standard => {}
            ThemeContextMenuStyle::Flat => {
                if tokens.context_menu_border_style == ThemeContextMenuBorderStyle::Inherit {
                    style.visuals.window_stroke = egui::Stroke::NONE;
                }
                style.visuals.popup_shadow = egui::epaint::Shadow {
                    offset: [0, 0],
                    blur: 0,
                    spread: 0,
                    color: egui::Color32::TRANSPARENT,
                };
            }
            ThemeContextMenuStyle::Classic => {
                style.visuals.popup_shadow = egui::epaint::Shadow {
                    offset: [0, 0],
                    blur: 0,
                    spread: 0,
                    color: egui::Color32::TRANSPARENT,
                };
            }
        }
    })
}

fn context_menu_frame(ctx: &egui::Context) -> egui::Frame {
    let style = ctx.style_of(ctx.theme());
    let metrics = menu_metrics(ctx);
    let mut frame =
        egui::Frame::popup(&style).inner_margin(egui::Margin::same(metrics.popup_margin));
    if let Some(tokens) = active_theme_paint_tokens(ctx) {
        frame = frame.corner_radius(tokens.context_menu_corner_radius);
        if let Some(background) = tokens.context_menu_background {
            frame = frame.fill(background);
        }
        match tokens.context_menu_border_style {
            ThemeContextMenuBorderStyle::None => {
                frame = frame.stroke(egui::Stroke::NONE);
            }
            ThemeContextMenuBorderStyle::Beveled if tokens.bevel.is_some() => {
                frame = frame.stroke(egui::Stroke::NONE);
            }
            ThemeContextMenuBorderStyle::Beveled => {
                frame = frame.stroke(egui::Stroke::new(
                    metrics.border_stroke,
                    tokens.context_menu_border.unwrap_or(tokens.palette_border),
                ));
            }
            ThemeContextMenuBorderStyle::Solid => {
                if let Some(border) = tokens.context_menu_border {
                    frame = frame.stroke(egui::Stroke::new(metrics.border_stroke, border));
                }
            }
            ThemeContextMenuBorderStyle::Inherit => {
                if tokens.context_menu_style == ThemeContextMenuStyle::Flat {
                    frame = frame.stroke(egui::Stroke::NONE);
                }
            }
        }
        if matches!(
            tokens.context_menu_style,
            ThemeContextMenuStyle::Flat | ThemeContextMenuStyle::Classic
        ) {
            frame = frame.shadow(egui::epaint::Shadow {
                offset: [0, 0],
                blur: 0,
                spread: 0,
                color: egui::Color32::TRANSPARENT,
            });
        }
    }
    frame
}

fn paint_beveled_menu_border_if_needed(ctx: &egui::Context, response: &egui::Response) {
    let Some(tokens) = active_theme_paint_tokens(ctx) else {
        return;
    };
    if tokens.context_menu_border_style != ThemeContextMenuBorderStyle::Beveled {
        return;
    }
    if let Some(bevel) = tokens.bevel {
        paint_beveled_menu_border(response, bevel, tokens.menu_metrics);
    }
}

fn paint_beveled_menu_border(
    response: &egui::Response,
    bevel: crate::ui_theme::external::ThemeBevelPalette,
    metrics: ThemeMenuMetrics,
) {
    let rect = response.rect.shrink(0.5);
    let inner = rect.shrink(1.0);
    let painter = response.ctx.layer_painter(response.layer_id);
    let highlight_outer = egui::Stroke::new(metrics.bevel_stroke, bevel.highlight_outer);
    let shadow_outer = egui::Stroke::new(metrics.bevel_stroke, bevel.shadow_outer);
    let highlight_inner = egui::Stroke::new(metrics.bevel_stroke, bevel.highlight_inner);
    let shadow_inner = egui::Stroke::new(metrics.bevel_stroke, bevel.shadow_inner);

    painter.line_segment([rect.left_top(), rect.right_top()], highlight_outer);
    painter.line_segment([rect.left_top(), rect.left_bottom()], highlight_outer);
    painter.line_segment([rect.right_top(), rect.right_bottom()], shadow_outer);
    painter.line_segment([rect.left_bottom(), rect.right_bottom()], shadow_outer);

    painter.line_segment([inner.left_top(), inner.right_top()], highlight_inner);
    painter.line_segment([inner.left_top(), inner.left_bottom()], highlight_inner);
    painter.line_segment([inner.right_top(), inner.right_bottom()], shadow_inner);
    painter.line_segment([inner.left_bottom(), inner.right_bottom()], shadow_inner);
}
