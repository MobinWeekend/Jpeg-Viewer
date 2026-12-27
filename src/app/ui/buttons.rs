//! Shared application button component.
//!
//! Ordinary actions should use [`button`] or [`AppButton`]. The component
//! delegates interaction, focus, keyboard activation, selected/toggle
//! semantics, and painting to egui's native `Button` widget. Application-owned
//! constants define sizing policy; the active egui theme defines appearance.

use super::svg_icons::{SvgIcon, svg_icon_texture};
use crate::app::constants::{
    BTN_COMPACT_HEIGHT_MULTIPLIER, BTN_COMPACT_PADDING_MULTIPLIER, BTN_GSIZE,
    BTN_ICON_ONLY_WIDTH_MULTIPLIER, BTN_ICON_SIZE_MULTIPLIER, BTN_STANDARD_HEIGHT_MULTIPLIER,
    BTN_TOUCH_TARGET_MULTIPLIER,
};
use crate::ui_theme::{active_theme_paint_tokens, scaled_text_size};
use eframe::egui;

/// Shared application button with text, optional SVG icon, toggle state,
/// tooltip, accessible name, and application-owned sizing.
///
/// `egui::Button` remains responsible for interaction and visual states so
/// hover, pressed, disabled, and keyboard-focus behavior stays native to egui.
pub(crate) struct AppButton {
    label: Option<egui::WidgetText>,
    icon: Option<SvgIcon>,
    accessible_name: Option<String>,
    tooltip: Option<String>,
    enabled: bool,
    selected: Option<bool>,
    frame: Option<bool>,
    compact: bool,
    min_size: Option<egui::Vec2>,
    width_multiplier: Option<f32>,
    height_multiplier: Option<f32>,
    icon_size_multiplier: Option<f32>,
}

impl AppButton {
    /// Create a normal text button whose width follows its content.
    pub(crate) fn new(label: impl Into<egui::WidgetText>) -> Self {
        Self {
            label: Some(label.into()),
            icon: None,
            accessible_name: None,
            tooltip: None,
            enabled: true,
            selected: None,
            frame: None,
            compact: false,
            min_size: None,
            width_multiplier: None,
            height_multiplier: None,
            icon_size_multiplier: None,
        }
    }

    /// Add a theme-tinted application SVG icon to the left of the label.
    pub(crate) fn icon(mut self, icon: SvgIcon) -> Self {
        self.icon = Some(icon);
        self
    }

    /// Create an icon-only button. The accessible name is required so the
    /// control remains identifiable to assistive technology and UI tests.
    pub(crate) fn icon_only(icon: SvgIcon, accessible_name: impl Into<String>) -> Self {
        Self {
            label: None,
            icon: Some(icon),
            accessible_name: Some(accessible_name.into()),
            tooltip: None,
            enabled: true,
            selected: None,
            frame: None,
            compact: false,
            min_size: None,
            width_multiplier: Some(BTN_ICON_ONLY_WIDTH_MULTIPLIER),
            height_multiplier: None,
            icon_size_multiplier: None,
        }
    }

    /// Set whether the button can currently be activated.
    pub(crate) fn enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }

    /// Mark this as a selectable/toggle button and expose its state through
    /// egui's selected-button semantics.
    pub(crate) fn selected(mut self, selected: bool) -> Self {
        self.selected = Some(selected);
        self
    }

    /// Set a semantic name when the visible label is abbreviated or symbolic.
    pub(crate) fn accessible_name(mut self, name: impl Into<String>) -> Self {
        self.accessible_name = Some(name.into());
        self
    }

    /// Explicitly control the frame while retaining egui button interaction.
    pub(crate) fn frame(mut self, frame: bool) -> Self {
        self.frame = Some(frame);
        self
    }

    /// Use the compact button class and compact application height policy.
    pub(crate) fn compact(mut self) -> Self {
        self.compact = true;
        self
    }

    /// Set a minimum width in multiples of the global button size.
    pub(crate) fn width_multiplier(mut self, multiplier: f32) -> Self {
        self.width_multiplier = Some(safe_multiplier(multiplier));
        self
    }

    /// Set a minimum widget size in logical points. The policy height and
    /// egui's natural text/padding height are still enforced.
    pub(crate) fn min_size(mut self, size: egui::Vec2) -> Self {
        self.min_size = Some(egui::vec2(safe_dimension(size.x), safe_dimension(size.y)));
        self
    }

    /// Set the requested height as a multiple of the shared global button size.
    pub(crate) fn height_multiplier(mut self, multiplier: f32) -> Self {
        self.height_multiplier = Some(safe_multiplier(multiplier));
        self
    }

    /// Set width and height in multiples of the shared global button size.
    pub(crate) fn size_multiplier(mut self, width: f32, height: f32) -> Self {
        self.width_multiplier = Some(safe_multiplier(width));
        self.height_multiplier = Some(safe_multiplier(height));
        self
    }

    /// Override the icon size as a multiple of the shared global button size.
    /// This is intended for established button classes whose icon proportions
    /// differ from the standard icon-only controls.
    pub(crate) fn icon_size_multiplier(mut self, multiplier: f32) -> Self {
        self.icon_size_multiplier = Some(safe_multiplier(multiplier));
        self
    }

    /// Set a tooltip. Prefer a short action description rather than repeating
    /// the visible button label.
    pub(crate) fn tooltip(mut self, tooltip: impl Into<String>) -> Self {
        self.tooltip = Some(tooltip.into());
        self
    }

    fn target_min_size(&self, ui: &egui::Ui) -> egui::Vec2 {
        let text_scale = scaled_text_size(ui.ctx(), 1.0).max(0.1);
        let base_height_multiplier = if self.compact {
            BTN_COMPACT_HEIGHT_MULTIPLIER
        } else {
            BTN_STANDARD_HEIGHT_MULTIPLIER
        };
        let height_multiplier = self.height_multiplier.unwrap_or(base_height_multiplier);
        let policy_height =
            BTN_GSIZE * text_scale * BTN_TOUCH_TARGET_MULTIPLIER * height_multiplier;
        let button_padding_scale = if self.compact {
            BTN_COMPACT_PADDING_MULTIPLIER
        } else {
            1.0
        };
        let text_style = if self.compact {
            egui::TextStyle::Small
        } else {
            egui::TextStyle::Button
        };
        let natural_height = ui.text_style_height(&text_style)
            + ui.spacing().button_padding.y * button_padding_scale * 2.0;
        let requested_size = self.min_size.unwrap_or(egui::Vec2::ZERO);
        let min_height = policy_height.max(natural_height).max(requested_size.y);
        let width_from_multiplier = self
            .width_multiplier
            .map(|multiplier| BTN_GSIZE * text_scale * BTN_TOUCH_TARGET_MULTIPLIER * multiplier)
            .unwrap_or(0.0);

        egui::vec2(requested_size.x.max(width_from_multiplier), min_height)
    }
}

impl egui::Widget for AppButton {
    fn ui(self, ui: &mut egui::Ui) -> egui::Response {
        let min_size = self.target_min_size(ui);
        let icon_size_multiplier = self
            .icon_size_multiplier
            .unwrap_or(BTN_ICON_SIZE_MULTIPLIER);
        let image = self.icon.and_then(|icon| {
            let side = scaled_text_size(ui.ctx(), BTN_GSIZE * icon_size_multiplier).max(8.0);
            let texture = svg_icon_texture(ui.ctx(), icon, side)?;
            let size = egui::vec2(side, side);
            Some(egui::Image::from_texture((texture.id(), size)).fit_to_exact_size(size))
        });

        let theme_corner_radius = active_theme_paint_tokens(ui.ctx()).map(|tokens| {
            tokens
                .button_corner_shape
                .resolve(tokens.corner_radii, min_size.y)
        });
        let mut button = match (image, self.label) {
            (Some(image), Some(label)) => {
                egui::Button::image_and_text(image, label).image_tint_follows_text_color(true)
            }
            (Some(image), None) => egui::Button::image(image).image_tint_follows_text_color(true),
            (None, Some(label)) => egui::Button::new(label),
            (None, None) => egui::Button::new(""),
        }
        .min_size(min_size);

        if let Some(corner_radius) = theme_corner_radius {
            button = button.corner_radius(corner_radius);
        }
        if let Some(frame) = self.frame {
            button = button.frame(frame);
        }
        if let Some(selected) = self.selected {
            button = button.selected(selected);
        }
        if self.compact {
            button = button.small();
        }

        let mut response = if self.compact {
            ui.scope(|ui| {
                let base_padding = ui.spacing().button_padding;
                ui.spacing_mut().button_padding = base_padding * BTN_COMPACT_PADDING_MULTIPLIER;
                ui.add_enabled(self.enabled, button)
            })
            .inner
        } else {
            ui.add_enabled(self.enabled, button)
        };
        if let Some(accessible_name) = self.accessible_name {
            response = response.accessible_name(accessible_name);
        }
        response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
        if let Some(tooltip) = self.tooltip {
            response = response.on_hover_text(tooltip);
        }
        response
    }
}

/// Add a standard application action button.
pub(crate) fn button(ui: &mut egui::Ui, label: impl Into<egui::WidgetText>) -> egui::Response {
    ui.add(AppButton::new(label))
}

/// Add a compact application button, suitable for inline actions.
pub(crate) fn small_button(
    ui: &mut egui::Ui,
    label: impl Into<egui::WidgetText>,
) -> egui::Response {
    ui.add(AppButton::new(label).compact())
}

/// Add a compact icon-only application button for inline close and dismiss
/// actions. The accessible name remains mandatory.
pub(crate) fn small_icon_button(
    ui: &mut egui::Ui,
    icon: SvgIcon,
    accessible_name: impl Into<String>,
) -> egui::Response {
    ui.add(
        AppButton::icon_only(icon, accessible_name)
            .compact()
            .width_multiplier(crate::app::constants::BTN_COMPACT_ICON_ONLY_WIDTH_MULTIPLIER),
    )
}

fn safe_dimension(value: f32) -> f32 {
    if value.is_finite() {
        value.clamp(0.0, 10_000.0)
    } else {
        0.0
    }
}

fn safe_multiplier(multiplier: f32) -> f32 {
    if multiplier.is_finite() {
        multiplier.clamp(0.0, 20.0)
    } else {
        0.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn button_width_multipliers_reject_invalid_values() {
        assert_eq!(safe_multiplier(f32::NAN), 0.0);
        assert_eq!(safe_multiplier(f32::INFINITY), 0.0);
        assert_eq!(safe_multiplier(-2.0), 0.0);
        assert_eq!(safe_multiplier(100.0), 20.0);
        assert_eq!(safe_multiplier(2.5), 2.5);
    }

    #[test]
    fn explicit_button_dimensions_reject_non_finite_values() {
        assert_eq!(safe_dimension(f32::NAN), 0.0);
        assert_eq!(safe_dimension(f32::INFINITY), 0.0);
        assert_eq!(safe_dimension(-1.0), 0.0);
        assert_eq!(safe_dimension(12.0), 12.0);
        assert_eq!(safe_dimension(20_000.0), 10_000.0);
    }
}
