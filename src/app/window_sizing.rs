//! Window sizing around the active image.
use super::types::ViewerApp;
use eframe::egui;

fn scale_rect(rect: egui::Rect, factor: f32) -> egui::Rect {
    egui::Rect::from_min_max(
        (rect.min.to_vec2() * factor).to_pos2(),
        (rect.max.to_vec2() * factor).to_pos2(),
    )
}

/// Size the image should be shown at so that the view around it can stay within
/// `min` and `max`. 1:1 when the limits allow it.
fn wrapped_image_size(
    image: egui::Vec2,
    min: egui::Vec2,
    max: egui::Vec2,
    preserve_aspect: bool,
) -> egui::Vec2 {
    let min = min.max(egui::Vec2::splat(1.0));
    let max = max.max(egui::Vec2::splat(1.0));
    if !preserve_aspect {
        return egui::vec2(
            image.x.clamp(min.x.min(max.x), max.x),
            image.y.clamp(min.y.min(max.y), max.y),
        );
    }
    let min_scale = (min.x / image.x).max(min.y / image.y);
    let max_scale = (max.x / image.x).min(max.y / image.y);
    // A minimum window size never upscales past what the maximum allows.
    // Not `clamp`: it panics when the two limits cross.
    #[allow(clippy::manual_clamp)]
    let scale = 1.0_f32.max(min_scale).min(max_scale);
    image * scale
}

impl ViewerApp {
    /// Resize the window once the active image dimensions are available.
    /// The passed size is the decoded image size in pixels (treated as logical
    /// points for a 1:1 fit, then constrained by the selected limits).
    pub fn wrap_window_around_image(
        &mut self,
        ctx: &egui::Context,
        image_size: egui::Vec2,
    ) -> bool {
        if !image_size.x.is_finite()
            || !image_size.y.is_finite()
            || image_size.x <= 0.0
            || image_size.y <= 0.0
        {
            self.window_fit_pending = false;
            return false;
        }
        let (fullscreen, maximized, reported_monitor_size, outer_rect, inner_size) =
            ctx.input(|input| {
                let viewport = input.viewport();
                (
                    viewport.fullscreen.unwrap_or(false),
                    viewport.maximized.unwrap_or(false),
                    viewport.monitor_size,
                    viewport.outer_rect,
                    viewport.inner_rect.map(|rect| rect.size()),
                )
            });
        // Fitting is a windowed operation. Do not queue a surprise resize for later
        // when the user leaves fullscreen or restores a maximized window.
        if fullscreen || maximized {
            self.window_fit_pending = false;
            return false;
        }

        let settings = self.settings_manager.get().clone();
        let monitors = crate::platform::monitors::available_monitors();
        // Monitor geometry and the size settings are logical points; egui
        // viewport sizes and commands are UI points, which differ by UI scale.
        let zoom = ctx.zoom_factor().max(0.01);
        let selected_monitor = crate::platform::monitors::resolve_default_monitor_at(
            &monitors,
            &settings.window_default_monitor,
            outer_rect.map(|rect| scale_rect(rect, zoom)),
        );
        let monitor_padding = if settings.fit_window_limit == "monitor" {
            settings.fit_window_monitor_offset.clamp(0.0, 4096.0)
        } else {
            0.0
        };
        let selected_bounds = selected_monitor
            .map(|monitor| scale_rect(monitor.inset_bounds(monitor_padding), 1.0 / zoom));
        let reported_usable_size = reported_monitor_size.map(|size| {
            egui::vec2(
                (size.x - monitor_padding * 2.0 / zoom).max(1.0),
                (size.y - monitor_padding * 2.0 / zoom).max(1.0),
            )
        });
        let monitor = selected_bounds
            .map(|bounds| bounds.size())
            .or(reported_usable_size)
            .unwrap_or_else(|| {
                ctx.input(|input| input.viewport().inner_rect.map(|rect| rect.size()))
                    .unwrap_or(egui::vec2(1920.0, 1080.0))
            });
        // The monitor offset is an inset on every edge, already reflected in
        // `monitor`; do not subtract it again from the width and height.
        let constrained_monitor = egui::vec2(monitor.x.max(512.0), monitor.y.max(512.0));
        // The OS frame counts against the monitor too.
        let frame_delta = match (outer_rect, inner_size) {
            (Some(outer), Some(inner)) => (outer.size() - inner).max(egui::Vec2::ZERO),
            _ => egui::Vec2::ZERO,
        };
        let usable = (constrained_monitor - frame_delta).max(egui::Vec2::splat(1.0));
        let (min_width, max_width, min_height, max_height) =
            if settings.fit_window_limit == "custom" {
                (
                    settings.fit_window_min_width / zoom,
                    settings.fit_window_max_width / zoom,
                    settings.fit_window_min_height / zoom,
                    settings.fit_window_max_height / zoom,
                )
            } else {
                (512.0, usable.x, 512.0, usable.y)
            };
        // Contradictory limits resolve in favour of the maximum.
        let (min_width, min_height) = (min_width.min(max_width), min_height.min(max_height));

        // Whatever the theme draws around the image view (title and menu bars,
        // tabs, sidebars, frames) is measured rather than estimated.
        let view = self.central_panel_rect.size();
        if !(view.x.is_finite() && view.y.is_finite() && view.x > 0.0 && view.y > 0.0) {
            return false;
        }
        let chrome = (ctx.content_rect().size() - view).max(egui::Vec2::ZERO);

        let effective_padding = self.effective_view_padding(ctx);
        let (_, _, fit_mode) = crate::app::settings_menu::viewing::theme_viewport_geometry(ctx);
        let reserve = self.navigation_overlay_reserve(ctx);
        // The view picks its padding by whether the image is shown at 1:1.
        let size_for = |at_full_size: bool| {
            let padding = if settings.fit_window_to_image {
                crate::app::settings_menu::viewing::apply_fit_window_padding(
                    effective_padding,
                    fit_mode,
                    at_full_size,
                )
            } else {
                effective_padding
            };
            let around: [f32; 4] = std::array::from_fn(|side| padding[side].max(reserve[side]));
            let fixed = chrome + egui::vec2(around[1] + around[3], around[0] + around[2]);
            let image = wrapped_image_size(
                image_size,
                egui::vec2(min_width, min_height) - fixed,
                egui::vec2(max_width, max_height) - fixed,
                settings.fit_window_preserve_aspect,
            );
            (image, fixed)
        };
        let (mut fitted_image, mut fixed) = size_for(true);
        if fitted_image.x < image_size.x - 0.5 || fitted_image.y < image_size.y - 0.5 {
            (fitted_image, fixed) = size_for(false);
        }
        if !fitted_image.x.is_finite() || !fitted_image.y.is_finite() {
            self.window_fit_pending = false;
            return false;
        }
        // Rounded up so that pixel snapping cannot leave the image a hair short.
        let target_inner = egui::vec2(
            (fitted_image.x + fixed.x)
                .ceil()
                .clamp(min_width, max_width),
            (fitted_image.y + fixed.y)
                .ceil()
                .clamp(min_height, max_height),
        );
        ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(target_inner));

        let target_outer = target_inner + frame_delta;
        if settings.fit_window_center {
            if let Some(bounds) = selected_bounds {
                let centered =
                    bounds.min + ((constrained_monitor - target_outer) * 0.5).max(egui::Vec2::ZERO);
                ctx.send_viewport_cmd(egui::ViewportCommand::OuterPosition(centered));
            }
        } else if let (Some(outer), Some(bounds)) = (outer_rect, selected_bounds) {
            // Choosing a default monitor also affects image-fit commands: move the
            // window there when it currently lives on a different display, without
            // changing the user's preference for centered vs. top-left placement.
            let max_pos = (bounds.max - target_outer).max(bounds.min);
            let outside_usable_area = outer.min.x < bounds.min.x - 1.0
                || outer.min.y < bounds.min.y - 1.0
                || outer.max.x > bounds.max.x + 1.0
                || outer.max.y > bounds.max.y + 1.0;
            if !bounds.contains(outer.center()) || outside_usable_area {
                let target_pos = egui::pos2(
                    outer.min.x.clamp(bounds.min.x, max_pos.x),
                    outer.min.y.clamp(bounds.min.y, max_pos.y),
                );
                ctx.send_viewport_cmd(egui::ViewportCommand::OuterPosition(target_pos));
            }
        }
        self.window_fit_pending = false;
        true
    }

    /// Request the quick command or the automatic-on-navigation behavior.
    pub fn request_wrap_window_around_image(&mut self, ctx: &egui::Context) {
        if self.image_entries.is_empty()
            || ctx.input(|input| {
                let viewport = input.viewport();
                viewport.fullscreen.unwrap_or(false) || viewport.maximized.unwrap_or(false)
            })
        {
            return;
        }
        self.window_fit_pending = true;
        self.b_fit_to_window = true;
        self.b_zoom_used = false;
        self.zoom = 1.0;
        self.pan = egui::Vec2::ZERO;
        ctx.request_repaint();
    }

    /// Resolve the active theme's default viewport padding with user adjustments.
    /// Whether navigation is currently the fading kind: by setting, or because a
    /// slideshow is playing and nothing asks to keep it on screen.
    pub(crate) fn navigation_auto_hides(&self, ctx: &egui::Context) -> bool {
        let settings = self.settings_manager.get();
        crate::ui_theme::navigation_auto_hide_enabled(settings, ctx)
            || (self.slideshow_enabled
                && !crate::ui_theme::navigation_kept_on_screen(settings, ctx))
    }

    /// Room (top, right, bottom, left) of the main view that floating
    /// navigation covers. Navigation that auto-hides reserves nothing. This
    /// follows the auto-hide setting, not whether the controls are showing right
    /// now, so the image does not resize each time they come and go.
    pub(crate) fn navigation_overlay_reserve(&self, ctx: &egui::Context) -> [f32; 4] {
        /// Gap to the window edge, one button row and a little breathing room.
        const EDGE_AND_ROW: f32 = 48.0;
        let settings = self.settings_manager.get();
        if self.active_workspace_hides_image_navigation() || self.navigation_auto_hides(ctx) {
            return [0.0; 4];
        }
        let side = if self.image_entries.len() >= 2
            && crate::ui_theme::side_navigation_buttons_enabled(settings, ctx)
        {
            crate::app::edge_button::SIDE_RESERVE
        } else {
            0.0
        };
        let fullscreen = ctx.input(|input| input.viewport().fullscreen.unwrap_or(false));
        let in_titlebar = !fullscreen
            && !crate::app::ui::uses_native_titlebar(settings)
            && crate::ui_theme::custom_titlebar_navigation_enabled(settings, ctx);
        let padding_y = crate::ui_theme::active_theme_paint_tokens(ctx)
            .map_or(6.0, |tokens| tokens.toolbar_padding_y);
        let height = EDGE_AND_ROW + padding_y * 2.0;
        let placement =
            crate::ui_theme::resolve_main_ui_placement(&settings.main_ui_placement_preference, ctx);
        // Every other placement ("native", "full_width_top", "floating_top")
        // draws its main bar across the top of the view.
        let (top, bottom) = match placement {
            _ if in_titlebar => (0.0, 0.0),
            "floating_bottom" => (0.0, height),
            _ => (height, 0.0),
        };
        [top, side, bottom, side]
    }

    pub fn effective_view_padding(&self, ctx: &egui::Context) -> [f32; 4] {
        let settings = self.settings_manager.get();
        let (theme_id, theme_default, _) =
            crate::app::settings_menu::viewing::theme_viewport_geometry(ctx);
        crate::app::settings_menu::viewing::effective_padding(settings, &theme_id, theme_default)
    }
}

#[cfg(test)]
mod wrap_size_tests {
    use super::wrapped_image_size;
    use eframe::egui::vec2;

    #[test]
    fn keeps_full_size_when_it_fits() {
        let size = wrapped_image_size(
            vec2(800.0, 600.0),
            vec2(400.0, 400.0),
            vec2(1600.0, 900.0),
            true,
        );
        assert_eq!(size, vec2(800.0, 600.0));
    }

    #[test]
    fn large_images_shrink_with_their_aspect() {
        let size = wrapped_image_size(
            vec2(4000.0, 2000.0),
            vec2(400.0, 100.0),
            vec2(1000.0, 900.0),
            true,
        );
        assert_eq!(size, vec2(1000.0, 500.0));
    }
}
