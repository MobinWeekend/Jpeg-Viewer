//! Window sizing around the active image.
use super::types::ViewerApp;
use eframe::egui;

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
        let selected_monitor = crate::platform::monitors::resolve_default_monitor_at(
            &monitors,
            &settings.window_default_monitor,
            outer_rect,
        );
        let monitor_padding = if settings.fit_window_limit == "monitor" {
            settings.fit_window_monitor_offset.clamp(0.0, 4096.0)
        } else {
            0.0
        };
        let selected_bounds = selected_monitor.map(|monitor| monitor.inset_bounds(monitor_padding));
        let reported_usable_size = reported_monitor_size.map(|size| {
            egui::vec2(
                (size.x - monitor_padding * 2.0).max(1.0),
                (size.y - monitor_padding * 2.0).max(1.0),
            )
        });
        let monitor = selected_bounds
            .map(|bounds| bounds.size())
            .or(reported_usable_size)
            .unwrap_or_else(|| {
                ctx.input(|input| input.viewport().inner_rect.map(|rect| rect.size()))
                    .unwrap_or(egui::vec2(1920.0, 1080.0))
            });
        let zoom = ctx.zoom_factor().max(0.01);
        // The monitor offset is an inset on every edge, already reflected in
        // `monitor`; do not subtract it again from the width and height.
        let constrained_monitor = egui::vec2(monitor.x.max(512.0), monitor.y.max(512.0));
        let (min_width, max_width, min_height, max_height) =
            if settings.fit_window_limit == "custom" {
                (
                    settings.fit_window_min_width,
                    settings.fit_window_max_width,
                    settings.fit_window_min_height,
                    settings.fit_window_max_height,
                )
            } else {
                (512.0, constrained_monitor.x, 512.0, constrained_monitor.y)
            };

        let left_panel = if settings.show_file_sidebar {
            self.sidebar_actual_width.max(0.0)
        } else {
            0.0
        };
        let right_panel = self.right_sidebar_actual_width.max(0.0);
        let effective_padding = self.effective_view_padding(ctx);
        let (_, _, fit_mode) = crate::app::settings_menu::viewing::theme_viewport_geometry(ctx);
        let padding = if settings.fit_window_to_image {
            crate::app::settings_menu::viewing::apply_fit_window_padding(
                effective_padding,
                fit_mode,
                true,
            )
        } else {
            effective_padding
        };
        let [reserve_top, reserve_right, reserve_bottom, reserve_left] =
            self.navigation_overlay_reserve(ctx);
        let horizontal_padding = padding[1].max(reserve_right) + padding[3].max(reserve_left);
        let vertical_padding = padding[0].max(reserve_top) + padding[2].max(reserve_bottom);
        let top_chrome = (if !crate::app::ui::uses_native_titlebar(&settings) {
            crate::app::ui::custom_titlebar_height(ctx)
        } else {
            0.0
        }) + (if crate::app::ui::uses_desktop_menu_bar(ctx) {
            crate::app::ui::desktop_menu_bar_height(ctx)
        } else {
            0.0
        });

        let surface_insets = if crate::app::ui::window_frame_active_for_settings(&settings) {
            let radius = crate::app::ui::main_window_frame_corner_radius(ctx);
            let corner_inset = [radius.nw, radius.ne, radius.sw, radius.se]
                .into_iter()
                .max()
                .unwrap_or(0)
                .min(32) as f32;
            let inner_margin = corner_inset.max(1.0);
            let border_inset = ctx
                .global_style()
                .visuals
                .window_stroke
                .width
                .max(1.0)
                .ceil();
            crate::app::ui::main_window_surface_inset(ctx) * 2.0
                + (inner_margin + border_inset) * 2.0
        } else {
            0.0
        };
        let fixed_width = left_panel + right_panel + horizontal_padding + surface_insets;
        let fixed_height = top_chrome + vertical_padding + surface_insets;
        let min_image_width = (min_width - fixed_width).max(1.0);
        let max_image_width = (max_width - fixed_width).max(1.0);
        let min_image_height = (min_height - fixed_height).max(1.0);
        let max_image_height = (max_height - fixed_height).max(1.0);

        let mut fitted_image = if settings.fit_window_preserve_aspect {
            let min_scale = (min_image_width / image_size.x).max(min_image_height / image_size.y);
            let max_scale = (max_image_width / image_size.x).min(max_image_height / image_size.y);
            // If the custom constraints are contradictory, prioritize the maximum
            // dimensions so the window never exceeds the selected upper bounds.
            let scale = if max_scale >= min_scale {
                1.0_f32.clamp(min_scale, max_scale)
            } else {
                max_scale
            };
            image_size * scale
        } else {
            egui::vec2(
                image_size.x.clamp(min_image_width, max_image_width),
                image_size.y.clamp(min_image_height, max_image_height),
            )
        };
        if !fitted_image.x.is_finite() || !fitted_image.y.is_finite() {
            self.window_fit_pending = false;
            return false;
        }
        fitted_image.x = fitted_image.x.max(1.0);
        fitted_image.y = fitted_image.y.max(1.0);

        let target_inner = egui::vec2(
            (fitted_image.x + fixed_width).clamp(min_width, max_width),
            (fitted_image.y + fixed_height).clamp(min_height, max_height),
        );
        let native_inner = target_inner / zoom;
        ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(native_inner));

        let frame_delta = match (outer_rect, inner_size) {
            (Some(outer), Some(inner)) => (outer.size() - inner).max(egui::Vec2::ZERO),
            _ => egui::Vec2::ZERO,
        };
        // Viewport geometry and enumerated monitor bounds use egui logical points;
        // only InnerSize is converted to native logical points above.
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
    /// Room (top, right, bottom, left) of the main view that floating
    /// navigation covers. Navigation that auto-hides reserves nothing. This
    /// follows the auto-hide setting, not whether the controls are showing right
    /// now, so the image does not resize each time they come and go.
    pub(crate) fn navigation_overlay_reserve(&self, ctx: &egui::Context) -> [f32; 4] {
        /// Gap to the window edge, one button row and a little breathing room.
        const EDGE_AND_ROW: f32 = 48.0;
        let settings = self.settings_manager.get();
        if self.active_workspace_hides_image_navigation()
            || crate::ui_theme::navigation_auto_hide_enabled(settings, ctx)
        {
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
        let (top, bottom) = match placement {
            "floating_top" if !in_titlebar => (height, 0.0),
            "floating_bottom" if !in_titlebar => (0.0, height),
            _ => (0.0, 0.0),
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
