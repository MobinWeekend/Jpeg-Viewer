//! Settings menu UI

mod advanced;
mod copy_buttons;
mod external_themes;
pub mod general;
mod hidden_items;
mod look;
mod search;
mod settings_file;
pub(crate) mod slideshow;
mod theme_editor;
mod transitions;
pub(crate) mod updater;
pub(crate) mod viewing;
mod visibility;

use crate::app::types::ViewerApp;
use crate::app::ui::tricks;
use eframe::egui;

fn settings_search_pending_id() -> egui::Id {
    static ID: std::sync::OnceLock<egui::Id> = std::sync::OnceLock::new();
    *ID.get_or_init(|| egui::Id::unique("jpeg_viewer_settings_search_pending"))
}

fn settings_search_highlight_id() -> egui::Id {
    static ID: std::sync::OnceLock<egui::Id> = std::sync::OnceLock::new();
    *ID.get_or_init(|| egui::Id::unique("jpeg_viewer_settings_search_highlight"))
}

fn settings_search_highlight_until_id() -> egui::Id {
    static ID: std::sync::OnceLock<egui::Id> = std::sync::OnceLock::new();
    *ID.get_or_init(|| egui::Id::unique("jpeg_viewer_settings_search_highlight_until"))
}

pub(super) fn settings_search_pending_target(ctx: &egui::Context) -> Option<String> {
    ctx.data(|data| data.get_temp::<String>(settings_search_pending_id()))
}

fn set_settings_search_target(ctx: &egui::Context, target: &'static str) {
    ctx.data_mut(|data| data.insert_temp(settings_search_pending_id(), target.to_owned()));
    ctx.request_repaint();
}

/// Draw a settings group with a temporary highlight and bring it into view
/// after a search result is selected. The pending target is consumed exactly
/// once, so subsequent user scrolling is never fought by repeated auto-scrolls.
pub(crate) fn settings_search_anchor(
    ui: &mut egui::Ui,
    target: &'static str,
    contents: impl FnOnce(&mut egui::Ui),
) {
    let ctx = ui.ctx().clone();
    let pending = settings_search_pending_target(&ctx);
    let active = ctx.data(|data| data.get_temp::<String>(settings_search_highlight_id()));
    let highlight_until =
        ctx.data(|data| data.get_temp::<std::time::Instant>(settings_search_highlight_until_id()));
    let now = std::time::Instant::now();
    let is_pending = pending.as_deref() == Some(target);
    let is_highlighted = is_pending
        || (active.as_deref() == Some(target) && highlight_until.is_some_and(|until| until > now));

    let response = if is_highlighted {
        egui::Frame::new()
            .fill(crate::ui_theme::with_alpha(
                ui.visuals().selection.bg_fill,
                48,
            ))
            .stroke(egui::Stroke::new(1.0, ui.visuals().selection.stroke.color))
            .corner_radius(crate::ui_theme::widget_corner_radius(ui.ctx()))
            .inner_margin(egui::Margin::same(0))
            .show(ui, contents)
            .response
    } else {
        egui::Frame::new()
            .fill(egui::Color32::TRANSPARENT)
            .stroke(egui::Stroke::NONE)
            .inner_margin(egui::Margin::same(0))
            .show(ui, contents)
            .response
    };

    if is_pending {
        ui.scroll_to_rect(response.rect.expand(10.0), Some(egui::Align::Center));
        ctx.data_mut(|data| {
            data.remove::<String>(settings_search_pending_id());
            data.insert_temp(settings_search_highlight_id(), target.to_owned());
            data.insert_temp(
                settings_search_highlight_until_id(),
                now + std::time::Duration::from_secs(2),
            );
        });
        ctx.request_repaint_after(std::time::Duration::from_secs(2));
    } else if active.as_deref() == Some(target) && highlight_until.is_some_and(|until| until <= now)
    {
        ctx.data_mut(|data| {
            data.remove::<String>(settings_search_highlight_id());
            data.remove::<std::time::Instant>(settings_search_highlight_until_id());
        });
    }
}

/// Collapsible settings section with a consistent SVG icon and hover state.
pub(crate) fn section(
    ui: &mut egui::Ui,
    id: &'static str,
    icon: crate::app::ui::SvgIcon,
    title: &str,
    default_open: bool,
    contents: impl FnOnce(&mut egui::Ui),
) {
    let section_id = egui::Id::unique(("jpeg_viewer_settings_section", id));
    let search_targeted = settings_search_pending_target(ui.ctx()).as_deref() == Some(id);
    let mut open = ui
        .ctx()
        .data(|data| data.get_temp::<bool>(section_id))
        .unwrap_or(default_open);
    if search_targeted {
        open = true;
        ui.ctx().data_mut(|data| data.insert_temp(section_id, true));
    }
    let width = ui.available_width().max(1.0);
    let (rect, response) = ui.allocate_exact_size(egui::vec2(width, 28.0), egui::Sense::click());
    if response.hovered() || response.is_pointer_button_down_on() {
        let visuals = if response.is_pointer_button_down_on() {
            &ui.visuals().widgets.active
        } else {
            &ui.visuals().widgets.hovered
        };
        ui.painter().rect_filled(
            rect,
            crate::ui_theme::widget_corner_radius(ui.ctx()),
            visuals.bg_fill,
        );
    }
    let center_y = rect.center().y;
    let chevron = if open { "▾" } else { "▸" };
    ui.painter().text(
        egui::pos2(rect.left() + 10.0, center_y),
        egui::Align2::CENTER_CENTER,
        chevron,
        egui::FontId::proportional(14.0),
        ui.visuals().weak_text_color(),
    );
    let icon_rect = egui::Rect::from_center_size(
        egui::pos2(rect.left() + 31.0, center_y),
        egui::vec2(16.0, 16.0),
    );
    crate::app::ui::paint_svg_icon(ui, icon_rect, icon, ui.visuals().text_color());
    ui.painter().text(
        egui::pos2(rect.left() + 46.0, center_y),
        egui::Align2::LEFT_CENTER,
        title,
        egui::FontId::proportional(14.0),
        ui.visuals().text_color(),
    );
    if response.clicked() {
        open = !open;
        ui.ctx().data_mut(|data| data.insert_temp(section_id, open));
    }
    if open {
        ui.add_space(2.0);
        ui.indent(section_id, |contents_ui| {
            settings_search_anchor(contents_ui, id, contents);
        });
        ui.add_space(3.0);
    }
}

/// Compact icon-and-label heading used for grouped options inside a section.
pub(crate) fn subsection_heading(ui: &mut egui::Ui, icon: crate::app::ui::SvgIcon, title: &str) {
    let draw_heading = |ui: &mut egui::Ui| {
        ui.horizontal(|ui| {
            let (rect, _) = ui.allocate_exact_size(egui::vec2(16.0, 16.0), egui::Sense::hover());
            crate::app::ui::paint_svg_icon(ui, rect, icon, ui.visuals().text_color());
            ui.label(egui::RichText::new(title).strong());
        });
    };
    draw_heading(ui);
}

/// Navigation destinations shown in the dedicated Settings window.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
enum SettingsPage {
    Look = 0,
    General = 1,
    Viewing = 2,
    Slideshow = 3,
    Transitions = 4,
    Tricks = 5,
    Advanced = 6,
    Updates = 7,
    SettingsFile = 8,
    Visibility = 9,
}

impl SettingsPage {
    const ALL: [Self; 10] = [
        Self::Look,
        Self::General,
        Self::Viewing,
        Self::Slideshow,
        Self::Transitions,
        Self::Tricks,
        Self::Advanced,
        Self::Updates,
        Self::SettingsFile,
        Self::Visibility,
    ];

    fn from_index(index: u8) -> Self {
        Self::ALL.get(index as usize).copied().unwrap_or(Self::Look)
    }

    fn index(self) -> u8 {
        self as u8
    }

    fn label(self) -> &'static str {
        match self {
            Self::Look => "Look",
            Self::General => "General",
            Self::Viewing => "Viewing",
            Self::Slideshow => "Slideshow",
            Self::Transitions => "Navigation transitions",
            Self::Tricks => "Tricks",
            Self::Advanced => "Advanced",
            Self::Updates => "Updates",
            Self::SettingsFile => "Settings file",
            Self::Visibility => "Visibility & Exclusions",
        }
    }

    fn description(self) -> &'static str {
        match self {
            Self::Look => "Appearance, layout, navigation, and window presentation.",
            Self::General => "Everyday behavior, input, browsing, and startup preferences.",
            Self::Viewing => "Image fit, zoom, padding, and window sizing.",
            Self::Slideshow => "Playback, timing, motion, and system sleep behavior.",
            Self::Transitions => {
                "Choose separate image transition effects for the main viewer and slideshow."
            }
            Self::Tricks => "Optional visual effects and decorative features.",
            Self::Advanced => "Performance, caching, frame limits, and low-level options.",
            Self::Updates => "Release checks and application updates.",
            Self::SettingsFile => "Configuration file location and diagnostics.",
            Self::Visibility => "Choose which files and folders are left out of the app.",
        }
    }

    fn icon(self) -> crate::app::ui::SvgIcon {
        match self {
            Self::Look => crate::app::ui::SvgIcon::Palette,
            Self::General => crate::app::ui::SvgIcon::General,
            Self::Viewing => crate::app::ui::SvgIcon::Viewing,
            Self::Slideshow => crate::app::ui::SvgIcon::Slideshow,
            Self::Transitions => crate::app::ui::SvgIcon::Transition,
            Self::Tricks => crate::app::ui::SvgIcon::Image,
            Self::Advanced => crate::app::ui::SvgIcon::Performance,
            Self::Updates => crate::app::ui::SvgIcon::Updates,
            Self::SettingsFile => crate::app::ui::SvgIcon::SettingsFile,
            Self::Visibility => crate::app::ui::SvgIcon::Inspect,
        }
    }
}

/// Opens Settings on the Visibility & Exclusions page, with its manager shown.
pub(crate) fn open_visibility_page(app: &mut ViewerApp, ctx: &egui::Context) {
    app.settings_active_page = SettingsPage::Visibility.index();
    visibility::expand_manager();
    toggle_settings_menu(app, ctx);
}

/// Start or focus the single Settings viewport. Existing settings controls still
/// mutate the shared in-memory settings so supported options preview immediately;
/// autosaving is suspended until the user explicitly presses Save.
pub fn toggle_settings_menu(app: &mut ViewerApp, ctx: &egui::Context) {
    if app.show_settings_menu {
        let id = settings_viewport_id(app.settings_window_generation);
        ctx.send_viewport_cmd_to(id, egui::ViewportCommand::Focus);
        ctx.request_repaint();
        return;
    }

    app.settings_window_generation = app.settings_window_generation.wrapping_add(1).max(1);
    app.settings_window_initialized = false;
    app.settings_session_snapshot = Some(app.settings_manager.get().clone());
    app.settings_session_was_dirty = app.settings_manager.is_dirty();
    let (fullscreen, maximized) = ctx.input_for(egui::ViewportId::ROOT, |input| {
        (
            input.viewport().fullscreen.unwrap_or(false),
            input.viewport().maximized.unwrap_or(false),
        )
    });
    app.settings_runtime_snapshot = Some(super::types::SettingsRuntimeSnapshot {
        fullscreen,
        maximized,
        always_on_top: app.window_always_on_top,
        slideshow_enabled: app.slideshow_enabled,
        slideshow_settings_loaded: app.slideshow_settings_loaded,
        slideshow_has_advanced: app.slideshow_has_advanced,
        startup_restore_maximize_pending: app.startup_restore_maximize_pending,
        startup_fullscreen_handled: app.startup_fullscreen_handled,
        startup_window_placement_handled: app.startup_window_placement_handled,
        preserve_reset_window_geometry: app.preserve_reset_window_geometry,
    });
    app.settings_reset_all_previewed = false;
    app.settings_close_prompt = false;
    app.settings_save_error = None;
    app.theme_selection_error = None;
    app.theme_management_status = None;
    app.show_settings_menu = true;
    app.show_edit_menu = false;
    app.crop_tool_active = false;
    app.crop_drag_start_image = None;
    app.crop_drag_state = None;
    app.perspective_tool_active = false;
    app.perspective_drag_state = None;
    ctx.request_repaint();
}

fn settings_viewport_id(generation: u64) -> egui::ViewportId {
    egui::ViewportId::from_hash_of(("jpeg_viewer_settings_viewport", generation))
}

pub(crate) fn centered_on_main_monitor(ctx: &egui::Context, size: egui::Vec2) -> egui::Pos2 {
    let root_rect = ctx.input_for(egui::ViewportId::ROOT, |input| input.viewport().outer_rect);
    let monitors = crate::platform::monitors::available_monitors();
    let monitor = crate::platform::monitors::resolve_default_monitor_at(
        &monitors,
        crate::platform::monitors::CURRENT_WINDOW_MONITOR,
        root_rect,
    )
    .or_else(|| monitors.iter().find(|monitor| monitor.is_primary))
    .or_else(|| monitors.first());

    if let Some(monitor) = monitor {
        return monitor.bounds().center() - size * 0.5;
    }

    // Best-effort fallback when platform monitor enumeration is unavailable.
    root_rect
        .map(|rect| rect.center() - size * 0.5)
        .unwrap_or(egui::pos2(120.0, 120.0))
}

/// Register and render the independent native Settings viewport.
pub fn render_settings_viewport(app: &mut ViewerApp, ctx: &egui::Context) {
    if !app.show_settings_menu {
        return;
    }

    let viewport_id = settings_viewport_id(app.settings_window_generation);
    let size = egui::vec2(920.0, 720.0);
    let mut builder = egui::ViewportBuilder::default()
        .with_app_id("com.jpegviewer.JpegViewer")
        .with_icon(crate::application_window_icon_data())
        .with_title("Settings · JPEG Viewer")
        .with_min_inner_size([680.0, 500.0])
        .with_resizable(true)
        .with_decorations(true)
        // Utility windows must remain opaque even when the main viewer uses
        // the OS backdrop / transparent native surface.
        .with_transparent(false)
        .with_clamp_size_to_monitor_size(true);
    if !app.settings_window_initialized {
        // Geometry is initial-only. Reapplying a centered position every frame
        // would fight native dragging and snap the window back to the center.
        builder = builder
            .with_inner_size(size)
            .with_position(centered_on_main_monitor(ctx, size))
            .with_active(true);
        app.settings_window_initialized = true;
    }

    let mut native_close_without_changes = false;
    ctx.show_viewport_immediate(viewport_id, builder, |ui, _class| {
        let viewport_ctx = ui.ctx().clone();
        let close_requested = viewport_ctx.input(|input| input.viewport().close_requested());
        if close_requested {
            if app.settings_have_unsaved_changes() {
                viewport_ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
                app.settings_close_prompt = true;
            } else {
                native_close_without_changes = true;
                viewport_ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
            return;
        }

        // The root application window may use an alpha clear color for glass
        // and Pop-out support. Paint an opaque base first so this child viewport
        // never exposes the desktop background, regardless of the main window.
        let [r, g, b, _] = ui.visuals().panel_fill.to_srgba_unmultiplied();
        ui.painter().rect_filled(
            ui.max_rect(),
            crate::ui_theme::square_corner_radius(ui.ctx()),
            egui::Color32::from_rgb(r, g, b),
        );

        egui::Frame::central_panel(&viewport_ctx.global_style())
            .inner_margin(egui::Margin::same(12))
            .show(ui, |ui| {
                render_settings_window_contents(app, ui, &viewport_ctx);
            });

        if app.settings_close_prompt {
            render_settings_close_prompt(app, &viewport_ctx);
        }
        crate::app::ui::render_visibility_recovery_shield(&viewport_ctx);
    });

    if native_close_without_changes {
        app.finish_settings_window();
        ctx.request_repaint();
    }
}

impl ViewerApp {
    fn save_visibility_draft(&mut self) -> Result<(), String> {
        let changed = crate::imaging::visibility::has_draft_changes();
        crate::imaging::visibility::commit_draft()?;
        if changed {
            self.apply_visibility_change();
        }
        Ok(())
    }

    pub(crate) fn settings_have_unsaved_changes(&self) -> bool {
        if crate::imaging::visibility::has_draft_changes() {
            return true;
        }
        // Reset All also previews runtime-only changes (for example stopping a
        // slideshow or leaving fullscreen), even when the saved values were
        // already equal to their defaults.
        if self.settings_reset_all_previewed {
            return true;
        }
        let Some(snapshot) = &self.settings_session_snapshot else {
            return false;
        };
        let current = self.settings_manager.get();
        let mut baseline = snapshot.clone();
        // These fields are maintained by the background updater rather than by
        // Settings controls; don't prompt users for updater bookkeeping changes.
        baseline.update_check_last_attempt_unix = current.update_check_last_attempt_unix;
        baseline.update_available_release_json = current.update_available_release_json.clone();
        &baseline != current
    }

    pub(crate) fn finish_settings_window(&mut self) {
        crate::imaging::visibility::discard_draft();
        self.show_settings_menu = false;
        self.settings_window_initialized = false;
        self.settings_session_snapshot = None;
        self.settings_session_was_dirty = false;
        self.settings_runtime_snapshot = None;
        self.settings_reset_all_previewed = false;
        self.settings_close_prompt = false;
        self.settings_save_error = None;
        self.theme_selection_error = None;
        self.theme_management_status = None;
    }

    pub(crate) fn discard_settings_session(&mut self, ctx: &egui::Context) {
        let runtime_snapshot = self.settings_runtime_snapshot.take();
        let reset_all_previewed = self.settings_reset_all_previewed;
        if let Some(mut snapshot) = self.settings_session_snapshot.take() {
            let preview_settings = self.settings_manager.get().clone();
            let updater_metadata_changed = snapshot.update_check_last_attempt_unix
                != preview_settings.update_check_last_attempt_unix
                || snapshot.update_available_release_json
                    != preview_settings.update_available_release_json;
            snapshot.update_check_last_attempt_unix =
                preview_settings.update_check_last_attempt_unix;
            snapshot.update_available_release_json =
                preview_settings.update_available_release_json.clone();
            self.settings_manager.restore_in_memory(
                snapshot,
                self.settings_session_was_dirty || updater_metadata_changed,
            );
            restore_preview_runtime(
                self,
                ctx,
                &preview_settings,
                runtime_snapshot,
                reset_all_previewed,
            );
        }
        self.finish_settings_window();
    }
}

fn restore_preview_runtime(
    app: &mut ViewerApp,
    ctx: &egui::Context,
    preview_settings: &crate::settings::AppSettings,
    runtime_snapshot: Option<super::types::SettingsRuntimeSnapshot>,
    reset_all_previewed: bool,
) {
    let settings = app.settings_manager.get().clone();
    let image_reload_needed = preview_settings.texture_filter != settings.texture_filter
        || preview_settings.tile_size != settings.tile_size
        || preview_settings.virtual_texture_threshold != settings.virtual_texture_threshold;
    let image_fit_mode_changed = preview_settings.image_fit_mode != settings.image_fit_mode;

    app.load_frame_limiter_settings();
    if image_fit_mode_changed && !app.image_entries.is_empty() {
        app.b_fit_to_window = true;
    }
    app.b_ctrl_invert = settings.b_ctrl_invert;
    app.compactui = settings.compact_mode;
    app.update_cache_radius(settings.cache_radius.clamp(1, 100));
    app.cache_delta_factor = settings.cache_delta_factor;
    app.max_cache_task = settings.max_cache_task;
    app.slideshow_interval = std::time::Duration::from_millis(settings.slideshow_interval_ms);
    app.slideshow_loop = settings.slideshow_loop;
    app.slideshow_random = settings.slideshow_random;
    app.main_view_transition = settings.main_view_transition.clone();
    app.slideshow_transition = settings.slideshow_transition.clone();
    app.main_view_previous_texture = None;
    app.main_view_previous_rect = None;
    app.main_view_previous_texture_id = None;
    app.main_view_transition_started = None;
    app.navigation_transition_from_slideshow = false;
    app.slideshow_motion = settings.slideshow_motion.clone();
    app.slideshow_motion_strength = settings.slideshow_motion_strength;

    ctx.set_theme(crate::ui_theme::effective_theme_preference(
        &settings.theme_preference,
        &settings.look_preference,
    ));
    crate::ui_theme::set_look_profile(ctx, &settings.look_preference);
    ctx.set_fonts(crate::ui_theme::font_definitions_for_platform());
    crate::ui_theme::apply_polished_style_with_options(
        ctx,
        &settings.ui_accent_color,
        settings.ui_scale,
        settings.ui_text_scale,
    );
    app.apply_external_theme_from_settings(ctx, &settings);
    crate::ui_theme::set_os_background_blur_preference(ctx, &settings);
    crate::ui_theme::set_disable_os_background_blur_in_fullscreen(
        ctx,
        settings.disable_os_background_blur_in_fullscreen,
    );
    crate::ui_theme::set_disable_os_background_blur_when_tiled(
        ctx,
        settings.disable_os_background_blur_when_tiled,
    );
    let maximized_or_fullscreen = ctx.input(|input| {
        input.viewport().maximized.unwrap_or(false) || input.viewport().fullscreen.unwrap_or(false)
    });
    crate::ui_theme::platform_backdrop::set_native_window_shape(
        crate::ui_theme::native_window_rounding_enabled(&settings, ctx),
        maximized_or_fullscreen,
    );
    crate::app::ui::set_desktop_menu_bar_preference(ctx, &settings.desktop_menu_bar_preference);
    ctx.send_viewport_cmd_to(
        egui::ViewportId::ROOT,
        egui::ViewportCommand::Decorations(crate::app::ui::native_decorations_enabled(&settings)),
    );
    if let Some(runtime_snapshot) = runtime_snapshot {
        // Reset All temporarily changes native window state, pinning, and
        // slideshow playback. Restore those runtime-only states on Discard.
        if reset_all_previewed {
            app.window_always_on_top = runtime_snapshot.always_on_top;
            ctx.send_viewport_cmd_to(
                egui::ViewportId::ROOT,
                egui::ViewportCommand::WindowLevel(if runtime_snapshot.always_on_top {
                    egui::WindowLevel::AlwaysOnTop
                } else {
                    egui::WindowLevel::Normal
                }),
            );
            ctx.send_viewport_cmd_to(
                egui::ViewportId::ROOT,
                egui::ViewportCommand::Fullscreen(runtime_snapshot.fullscreen),
            );
            ctx.send_viewport_cmd_to(
                egui::ViewportId::ROOT,
                egui::ViewportCommand::Maximized(runtime_snapshot.maximized),
            );
            app.slideshow_enabled = runtime_snapshot.slideshow_enabled;
            app.slideshow_settings_loaded = runtime_snapshot.slideshow_settings_loaded;
            app.slideshow_has_advanced = runtime_snapshot.slideshow_has_advanced;
            app.slideshow_previous_texture = None;
            app.slideshow_previous_rect = None;
            app.slideshow_transition_started = None;
            app.slideshow_last_advance = std::time::Instant::now();
            app.power_inhibitor
                .set_active(runtime_snapshot.slideshow_enabled);
            app.startup_restore_maximize_pending =
                runtime_snapshot.startup_restore_maximize_pending;
            app.startup_fullscreen_handled = runtime_snapshot.startup_fullscreen_handled;
            app.startup_window_placement_handled =
                runtime_snapshot.startup_window_placement_handled;
            app.preserve_reset_window_geometry = runtime_snapshot.preserve_reset_window_geometry;
        }
    }
    crate::ui_theme::sync_os_background_blur(ctx);
    app.update_window_title(ctx);

    if image_reload_needed && !app.image_entries.is_empty() {
        app.virtual_texture = None;
        app.vt_progress = None;
        app.vt_total_tiles = 0;
        app.virtual_texture_thread = None;
        app.invalidate_compare_textures();
        if app.inspect_mode {
            app.refresh_inspect_texture(ctx);
        }
        if app.load_from_cache(app.current_index) {
            app.set_loading_state(crate::app::types::LoadingState::Idle);
            app.image_error = None;
        } else {
            app.load_current_image_preserving_cache();
        }
    }
    ctx.request_repaint();
}

fn render_settings_window_contents(app: &mut ViewerApp, ui: &mut egui::Ui, ctx: &egui::Context) {
    // Keep the wider slider preference local to this Settings window. Applying it
    // to the shared Context style would also widen sliders in the main viewer.
    ui.scope(|ui| {
        ui.spacing_mut().slider_width *= 2.0;
        render_settings_window_contents_inner(app, ui, ctx);
    });
}

fn render_settings_window_contents_inner(
    app: &mut ViewerApp,
    ui: &mut egui::Ui,
    ctx: &egui::Context,
) {
    let page = SettingsPage::from_index(app.settings_active_page);
    let search_id = egui::Id::unique((
        "jpeg_viewer_settings_search",
        app.settings_window_generation,
    ));
    let mut search_query = ctx
        .data(|data| data.get_temp::<String>(search_id))
        .unwrap_or_default();
    let visuals = ui.visuals().clone();

    let box_id = search_id.with("box");
    let selection_id = search_id.with("selected");
    let keys = search::read_keys(ctx, box_id, !search_query.trim().is_empty());
    let mut selected = ctx
        .data(|data| data.get_temp::<usize>(selection_id))
        .unwrap_or(0);
    let mut opened = None;
    let mut clear_search = keys.clear;

    ui.vertical(|ui| {
        ui.horizontal(|header| {
            let (icon_rect, _) = header.allocate_exact_size(egui::vec2(28.0, 28.0), egui::Sense::hover());
            crate::app::ui::paint_svg_icon(
                header,
                icon_rect,
                crate::app::ui::SvgIcon::Settings,
                header.visuals().text_color(),
            );
            header.vertical(|title| {
                title.label(egui::RichText::new("Settings").size(17.0).strong());
                title.label(
                    egui::RichText::new("Most changes preview immediately. Startup and worker-pool options need a restart; Save writes to settings.ini.")
                        .size(11.5)
                        .color(title.visuals().weak_text_color()),
                );
            });
        });
        ui.add_space(8.0);
        ui.separator();

        // Reserve only the space the footer actually needs. Reset feedback and
        // save errors get additional room when present, avoiding both clipped
        // buttons on short windows and the oversized empty strip above the footer.
        let reset_feedback_height = if advanced::reset_all::feedback_is_visible(ctx) {
            48.0
        } else {
            0.0
        };
        let save_error_height = if app.settings_save_error.is_some() { 28.0 } else { 0.0 };
        let footer_reserved = 52.0 + reset_feedback_height + save_error_height;
        let body_height = (ui.available_height() - footer_reserved).max(0.0);
        let body_width = ui.available_width();
        ui.allocate_ui_with_layout(
            egui::vec2(body_width, body_height),
            egui::Layout::left_to_right(egui::Align::Min),
            |body| {
                let nav_width = 184.0_f32.min((body.available_width() * 0.34).max(150.0));
                egui::Frame::new()
                    .fill(visuals.extreme_bg_color)
                    .stroke(egui::Stroke::new(0.7, visuals.widgets.noninteractive.bg_stroke.color))
                    .corner_radius(crate::ui_theme::widget_corner_radius(body.ctx()))
                    .inner_margin(egui::Margin::same(8))
                    .show(body, |nav| {
                        // A Frame inherits its parent's layout. The body is
                        // left-to-right, so use a top-down child layout for the
                        // navigation column without changing the parent body.
                        nav.with_layout(egui::Layout::top_down(egui::Align::Min), |nav| {
                            nav.set_min_width(nav_width);
                            nav.set_max_width(nav_width);
                            nav.label(egui::RichText::new("PREFERENCES").small().strong().weak());
                            nav.add_space(7.0);
                            let mut search_changed = false;
                            nav.horizontal(|search| {
                                let width = (nav_width - 48.0).max(80.0);
                                let response = search.add_sized(
                                    [width, 28.0],
                                    egui::TextEdit::singleline(&mut search_query)
                                        .id(box_id)
                                        .hint_text("Search settings…")
                                        .margin(egui::vec2(7.0, 5.0)),
                                );
                                search_changed = response.changed();
                                response.on_hover_text("Search settings (Ctrl/⌘+F)");
                                if !search_query.is_empty()
                                    && crate::app::ui::small_icon_button(search, crate::app::ui::SvgIcon::CaptionClose, "Clear settings search").clicked()
                                {
                                    clear_search = true;
                                }
                            });
                            if search_changed {
                                selected = 0;
                                ctx.data_mut(|data| data.insert_temp(search_id, search_query.clone()));
                            }
                            nav.add_space(8.0);

                            let searching = !search_query.trim().is_empty();
                            for destination in SettingsPage::ALL {
                                // No page is "current" while results are shown.
                                let is_current = !searching && page == destination;
                                let response = crate::ui_theme::vertical_tab(
                                    nav,
                                    destination.label(),
                                    is_current,
                                    |nav, icon_rect, foreground| {
                                        crate::app::ui::paint_svg_icon(
                                            nav,
                                            icon_rect,
                                            destination.icon(),
                                            foreground,
                                        );
                                    },
                                );
                                if response.clicked() {
                                    app.settings_active_page = destination.index();
                                    clear_search = true;
                                }
                            }
                        });
                    });

                body.add_space(12.0);
                body.vertical(|content| {
                    let content_width = content.available_width();
                    content.set_min_width(content_width);
                    if !search_query.trim().is_empty() {
                        let hits = search::search(&search_query);
                        let last = hits.len().saturating_sub(1);
                        if keys.down {
                            selected = (selected + 1).min(last);
                        }
                        if keys.up {
                            selected = selected.saturating_sub(1);
                        }
                        selected = selected.min(last);
                        if keys.open {
                            opened = hits.get(selected).map(|hit| hit.entry);
                        }
                        match search::render_results(
                            content,
                            &search_query,
                            &hits,
                            selected,
                            keys.up || keys.down,
                        ) {
                            Some(search::ResultsAction::Open(entry)) => opened = Some(entry),
                            Some(search::ResultsAction::Clear) => clear_search = true,
                            None => {}
                        }
                        return;
                    }
                    content.label(egui::RichText::new(page.label()).size(19.0).strong());
                    content.label(
                        egui::RichText::new(page.description())
                            .size(12.0)
                            .color(content.visuals().weak_text_color()),
                    );
                    content.add_space(8.0);
                    egui::ScrollArea::vertical()
                        .id_salt(("settings_page_scroll", page.index()))
                        .auto_shrink([false, false])
                        .show(content, |content| {
                            match page {
                                SettingsPage::Look => look::render(app, content, ctx),
                                SettingsPage::General => {
                                    content.label(
                                        egui::RichText::new("Live preview is used where possible. Startup and worker-pool options take effect after restarting JPEG Viewer.")
                                            .small()
                                            .weak(),
                                    );
                                    copy_buttons::render(app, content);
                                    general::render(app, content, ctx);
                                }
                                SettingsPage::Viewing => viewing::render(app, content, ctx),
                                SettingsPage::Slideshow => slideshow::render(app, content, ctx),
                                SettingsPage::Transitions => transitions::render(app, content, ctx),
                                SettingsPage::Tricks => tricks::render(app, content, ctx),
                                SettingsPage::Advanced => advanced::render(app, content, ctx),
                                SettingsPage::Updates => settings_search_anchor(content, "page_updates", |content| updater::ui::render(app, content, ctx)),
                                SettingsPage::SettingsFile => settings_search_anchor(content, "page_settings_file", |content| settings_file::render(app, content, ctx)),
                                SettingsPage::Visibility => settings_search_anchor(content, "page_visibility", |content| {
                                    crate::imaging::visibility::draft_scope(|| visibility::render(app, content, ctx))
                                }),
                            }
                            content.add_space(12.0);
                        });
                });
            },
        );

        ui.separator();
        if let Some(error) = &app.settings_save_error {
            ui.colored_label(
                ui.visuals().error_fg_color,
                format!("Could not save settings: {error}"),
            );
            ui.add_space(3.0);
        }
        ui.horizontal(|footer| {
            settings_search_anchor(footer, "advanced_reset_all", |footer| {
                advanced::reset_all::render(app, footer, ctx);
            });
            footer.with_layout(egui::Layout::right_to_left(egui::Align::Center), |actions| {
                let save = settings_icon_button(
                    actions,
                    crate::app::ui::SvgIcon::ContextArchive,
                    "Save",
                    egui::vec2(88.0, 34.0),
                    app.settings_manager.is_dirty()
                        || app.settings_reset_all_previewed
                        || crate::imaging::visibility::has_draft_changes(),
                );
                if save.clicked() {
                    match app.save_visibility_draft().and_then(|()| app.settings_manager.save_if_dirty()) {
                        Ok(()) => {
                            app.finish_settings_window();
                            actions.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
                        }
                        Err(error) => app.settings_save_error = Some(error),
                    }
                }
                if settings_icon_button(
                    actions,
                    crate::app::ui::SvgIcon::Undo,
                    "Discard",
                    egui::vec2(90.0, 34.0),
                    true,
                )
                .clicked()
                {
                    app.discard_settings_session(ctx);
                    actions.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
                }
            });
        });
        ui.add_space(2.0);
    });

    if let Some(entry) = opened {
        app.settings_active_page = entry.page.index();
        set_settings_search_target(ctx, search::settings_search_target(entry));
        clear_search = true;
    }
    if clear_search {
        selected = 0;
        ctx.data_mut(|data| data.insert_temp(search_id, String::new()));
        ctx.request_repaint();
    }
    ctx.data_mut(|data| data.insert_temp(selection_id, selected));
}

/// A compact Settings action button. The shared AppButton owns interaction,
/// focus, state painting, icon tint, and text/icon layout; this wrapper only
/// preserves the Settings-specific width and height policy.
pub(crate) fn settings_icon_button(
    ui: &mut egui::Ui,
    icon: crate::app::ui::SvgIcon,
    label: &str,
    min_size: egui::Vec2,
    enabled: bool,
) -> egui::Response {
    use crate::app::constants::{
        BTN_GSIZE, BTN_SETTINGS_ACTION_HORIZONTAL_PADDING, BTN_SETTINGS_ACTION_ICON_LABEL_GAP,
        BTN_SETTINGS_ACTION_ICON_SIZE, BTN_SETTINGS_ACTION_MIN_HEIGHT,
    };

    let text_size = crate::ui_theme::scaled_text_size(ui.ctx(), 13.0);
    let measured = ui.painter().layout_no_wrap(
        label.to_owned(),
        egui::FontId::proportional(text_size),
        ui.visuals().text_color(),
    );
    let content_width = BTN_SETTINGS_ACTION_HORIZONTAL_PADDING
        + BTN_SETTINGS_ACTION_ICON_SIZE
        + BTN_SETTINGS_ACTION_ICON_LABEL_GAP
        + measured.size().x;
    let desired_size = egui::vec2(
        min_size.x.max(content_width),
        min_size.y.max(BTN_SETTINGS_ACTION_MIN_HEIGHT),
    );

    ui.add(
        crate::app::ui::AppButton::new(egui::RichText::new(label).size(text_size))
            .icon(icon)
            .icon_size_multiplier(BTN_SETTINGS_ACTION_ICON_SIZE / BTN_GSIZE)
            .enabled(enabled)
            .accessible_name(label)
            .min_size(desired_size),
    )
}

fn render_settings_close_prompt(app: &mut ViewerApp, ctx: &egui::Context) {
    let mut keep_open = true;
    egui::Window::new("Unsaved changes")
        .id(egui::Id::unique((
            "jpeg_viewer_settings_close_prompt",
            app.settings_window_generation,
        )))
        .collapsible(false)
        .resizable(false)
        .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
        .open(&mut keep_open)
        .show(ctx, |ui| {
            ui.label("You have unsaved changes to your settings.");
            ui.label("Save them before closing Settings?");
            if let Some(error) = &app.settings_save_error {
                ui.colored_label(ui.visuals().error_fg_color, format!("Save failed: {error}"));
            }
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                if crate::app::ui::button(ui, "Save and close").clicked() {
                    match app
                        .save_visibility_draft()
                        .and_then(|()| app.settings_manager.save_if_dirty())
                    {
                        Ok(()) => {
                            app.finish_settings_window();
                            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                        }
                        Err(error) => app.settings_save_error = Some(error),
                    }
                }
                if crate::app::ui::button(ui, "Discard changes").clicked() {
                    app.discard_settings_session(ctx);
                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                }
                if crate::app::ui::button(ui, "Continue editing").clicked() {
                    app.settings_close_prompt = false;
                }
            });
        });
    if !keep_open {
        app.settings_close_prompt = false;
    }
}
