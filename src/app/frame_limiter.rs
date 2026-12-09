use eframe::egui;
use std::time::{Duration, Instant};

use super::types::ViewerApp;

impl ViewerApp {
    // ─── Repaint scheduling ──────────────────────────────────────

    /// Schedule the next repaint according to the current application state.
    ///
    /// This is the main FPS limiter. Instead of allowing eframe to repaint
    /// continuously and then rejecting frames, we tell egui when the next
    /// repaint should happen.
    pub fn schedule_repaint(&mut self, ctx: &egui::Context) {
        let (has_input, has_key_down, has_focus) = self.get_input_state(ctx);

        // User interaction always gets the maximum FPS.
        if self.handle_interaction(has_input, has_key_down, has_focus) {
            self.update_idle_state(has_focus);
            self.request_repaint_at_fps(ctx, self.max_fps);
            return;
        }

        self.update_idle_state(has_focus);

        // Animated GIFs always run at maximum FPS.
        if self.is_animating {
            self.request_repaint_at_fps(ctx, self.max_fps);
            return;
        }

        // Combine slideshow and navigation auto-hide deadlines. Checking the
        // slideshow first used to postpone toolbar hiding until the next slide,
        // which could be several seconds after the configured inactivity timeout.
        let overlay_hide_after = self.overlay_hide_repaint_after(ctx);
        if self.slideshow_enabled && !self.image_entries.is_empty() && !self.is_loading() {
            let slideshow_elapsed = self.slideshow_last_advance.elapsed();
            let slideshow_after = self.slideshow_interval.saturating_sub(slideshow_elapsed);
            let next_repaint = overlay_hide_after
                .map(|overlay_after| overlay_after.min(slideshow_after))
                .unwrap_or(slideshow_after);
            if next_repaint.is_zero() {
                ctx.request_repaint();
            } else {
                ctx.request_repaint_after(next_repaint);
            }
            return;
        }

        if let Some(overlay_after) = overlay_hide_after {
            if overlay_after.is_zero() {
                ctx.request_repaint();
            } else {
                ctx.request_repaint_after(overlay_after);
            }
            return;
        }

        // Normal idle/non-idle FPS.
        if self.is_idle {
            self.request_repaint_at_idle_fps(ctx, has_focus);
        } else {
            self.request_repaint_at_fps(ctx, self.max_fps);
        }
    }

    /// Request another repaint at the requested FPS.
    ///
    /// This controls the periodic repaint rate instead of allowing eframe
    /// to continuously repaint.
    fn request_repaint_at_fps(&self, ctx: &egui::Context, fps: f32) {
        if !fps.is_finite() || fps <= 0.0 {
            return;
        }

        let frame_time = Duration::from_secs_f32(1.0 / fps);

        ctx.request_repaint_after(frame_time);
    }

    fn request_repaint_at_idle_fps(&self, ctx: &egui::Context, has_focus: bool) {
        let fps = if has_focus {
            self.idle_fps_limit
        } else if self.unfocused_idle_fps_limit.is_finite() && self.unfocused_idle_fps_limit > 0.0 {
            self.unfocused_idle_fps_limit
        } else {
            self.idle_fps_limit
        };

        self.request_repaint_at_fps(ctx, fps);
    }

    // ─── Overlay ─────────────────────────────────────────────────

    /// Time until the visible navigation overlay must be checked for auto-hide.
    /// `None` means no overlay timeout currently needs a scheduled repaint.
    fn overlay_hide_repaint_after(&self, ctx: &egui::Context) -> Option<Duration> {
        let settings = self.settings_manager.get();
        if !crate::ui_theme::navigation_auto_hide_enabled(settings, ctx)
            || !self.overlay_visible
            || self.hamburger_menu_open
            || egui::Popup::is_any_open(ctx)
            || self.image_entries.is_empty()
        {
            return None;
        }

        let hide_delay =
            Duration::from_millis(settings.navigation_ui_auto_hide_ms.clamp(500, 5000));
        Some(hide_delay.saturating_sub(self.last_interaction_time.elapsed()))
    }

    // ─── Input state ─────────────────────────────────────────────

    fn get_input_state(&self, ctx: &egui::Context) -> (bool, bool, bool) {
        ctx.input(|i| {
            let has_focus = i.viewport().focused.unwrap_or(false);

            let has_key_down = !i.keys_down.is_empty();

            // Pointer input only counts while our window is focused.
            //
            // Mouse movement outside the window therefore cannot wake the
            // viewer's high-FPS mode.
            let has_pointer_input = has_focus
                && (i.pointer.any_down()
                    || i.pointer.delta() != egui::Vec2::ZERO
                    || i.is_scrolling());

            (has_pointer_input, has_key_down, has_focus)
        })
    }

    // ─── Interaction ─────────────────────────────────────────────

    fn handle_interaction(
        &mut self,
        has_pointer_input: bool,
        has_key_down: bool,
        has_focus: bool,
    ) -> bool {
        let is_pointer_interaction = has_focus && has_pointer_input;
        let is_keyboard_interaction = has_key_down;

        if is_pointer_interaction || is_keyboard_interaction {
            self.last_interaction_time = Instant::now();
            self.is_idle = false;

            true
        } else {
            false
        }
    }

    // ─── Idle state ──────────────────────────────────────────────

    fn update_idle_state(&mut self, has_focus: bool) {
        let timeout = if has_focus {
            Duration::from_millis(self.idle_timeout_ms)
        } else {
            Duration::from_millis(self.unfocused_idle_timeout_ms)
        };

        self.is_idle = self.last_interaction_time.elapsed() >= timeout;
    }

    // ─── Public interaction API ──────────────────────────────────

    pub fn mark_interaction(&mut self) {
        self.last_interaction_time = Instant::now();
        self.is_idle = false;
    }

    // ─── Animation state ─────────────────────────────────────────

    pub fn set_animating(&mut self, animating: bool) {
        // Animation is background activity, not user input. In particular,
        // slideshow transitions and GIF playback must not restart the
        // navigation overlay's auto-hide timer.
        self.is_animating = animating;
    }

    // ─── Settings ────────────────────────────────────────────────

    pub fn load_frame_limiter_settings(&mut self) {
        let settings = self.settings_manager.get();

        self.max_fps = settings.max_fps;
        self.idle_fps_limit = settings.idle_fps_limit;
        self.unfocused_idle_fps_limit = settings.unfocused_idle_fps_limit;
        self.idle_timeout_ms = settings.idle_timeout_ms;
        self.unfocused_idle_timeout_ms = settings.unfocused_idle_timeout_ms;
    }
}
