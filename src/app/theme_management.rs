//! Application integration for the external theme registry.
//!
//! The selected theme is loaded during startup; the remaining catalog is
//! discovered on a worker when Appearance settings are opened. Explicit theme
//! actions and native file notifications retain their existing loading paths.
//! Unchanged frames only switch between cached Light/Dark variants; they do not
//! poll the filesystem.

use eframe::egui;
use std::sync::{Arc, mpsc};

use crate::settings::AppSettings;
use crate::ui_theme::external::{
    PreparedThemeSelection, ThemeApplyOptions, ThemeDefinition, ThemeMode, ThemeOrigin,
};

use super::types::ViewerApp;

impl ViewerApp {
    /// Start full theme-catalog discovery only when Appearance settings are
    /// opened. The selected startup theme is already loaded, so this background
    /// work cannot delay or visually replace the first Home frame.
    pub(crate) fn ensure_complete_theme_catalog(&mut self, ctx: &egui::Context) {
        if let Some(result) = self
            .theme_discovery_receiver
            .as_ref()
            .map(|receiver| receiver.try_recv())
        {
            match result {
                Ok(discovered) => {
                    self.theme_registry.merge_discovered(discovered);
                    self.theme_discovery_receiver = None;
                    self.theme_discovery_error = None;
                    ctx.request_repaint();
                }
                Err(mpsc::TryRecvError::Empty) => {
                    ctx.request_repaint_after(std::time::Duration::from_millis(100));
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.theme_discovery_receiver = None;
                    self.theme_discovery_error =
                        Some("Theme discovery stopped before returning its results.".to_owned());
                }
            }
        }

        if self.theme_registry.discovery_complete()
            || self.theme_discovery_started
            || self.theme_discovery_error.is_some()
        {
            return;
        }

        let (sender, receiver) = mpsc::channel();
        self.theme_discovery_receiver = Some(receiver);
        self.theme_discovery_started = true;
        let repaint_context = ctx.clone();
        let spawn_result = std::thread::Builder::new()
            .name("jpeg-viewer-theme-discovery".to_owned())
            .spawn(move || {
                #[cfg(debug_assertions)]
                let timer = crate::app::ui::debug_window::startup_timer(
                    "Deferred full theme catalog discovery (Appearance settings opened)",
                );
                let (registry, report) =
                    crate::ui_theme::external::ThemeRegistry::discover_default();
                #[cfg(debug_assertions)]
                timer.finish(format!(
                    "Discovered {} installed/embedded theme(s), {} diagnostic(s)",
                    registry.len(),
                    report.diagnostics.len()
                ));
                #[cfg(not(debug_assertions))]
                let _ = report;
                let _ = sender.send(registry);
                repaint_context.request_repaint();
            });

        if let Err(error) = spawn_result {
            self.theme_discovery_receiver = None;
            self.theme_discovery_started = false;
            self.theme_discovery_error = Some(format!(
                "Could not start background theme discovery: {error}"
            ));
        }
    }

    pub(crate) fn retry_complete_theme_catalog(&mut self, ctx: &egui::Context) {
        if self.theme_registry.discovery_complete() {
            return;
        }
        self.theme_discovery_error = None;
        self.theme_discovery_started = false;
        self.ensure_complete_theme_catalog(ctx);
    }

    pub(crate) fn apply_external_theme_from_settings(
        &mut self,
        ctx: &egui::Context,
        settings: &AppSettings,
    ) {
        // "auto" resolves to the desktop-selected default theme. The legacy
        // profile field is no longer user-selectable in Settings.
        let fallback_id = legacy_theme_id(&settings.look_preference);
        let shared = resolve_auto_theme_id(&settings.external_theme_id, fallback_id);
        let (requested_light, requested_dark) = (shared, shared);

        let mode = current_theme_mode(ctx);
        let mut notices = Vec::new();
        let light_id = self.available_theme_for_mode(
            &requested_light,
            &fallback_id,
            ThemeMode::Light,
            &mut notices,
        );
        let dark_id = self.available_theme_for_mode(
            &requested_dark,
            &fallback_id,
            ThemeMode::Dark,
            &mut notices,
        );

        // During initial startup there is no previously active theme to preserve.
        // If theme preparation/application fails, install the platform font set as
        // a real fallback rather than leaving egui's bare defaults in place.
        let had_active_theme = self.theme_registry.active_selection().is_some();
        let prepared = match self
            .theme_registry
            .prepare_selection(&light_id, &dark_id, mode)
        {
            Ok(selection) => selection,
            Err(error) => {
                if !had_active_theme {
                    self.install_initial_platform_font_fallback(ctx);
                }
                self.theme_selection_error = Some(format!(
                    "Could not prepare the selected themes ({error}); the previous appearance remains active."
                ));
                return;
            }
        };

        match self.apply_prepared_external_theme(ctx, settings, &prepared) {
            Ok(()) => {
                self.theme_registry.activate(prepared);
                self.refresh_theme_auto_reload_watchers(ctx);
                self.theme_selection_error = if notices.is_empty() {
                    None
                } else {
                    Some(notices.join(" "))
                };
            }
            Err(error) => {
                if !had_active_theme {
                    self.install_initial_platform_font_fallback(ctx);
                }
                self.theme_selection_error = Some(format!(
                    "Could not apply the selected theme: {error}. The previous appearance remains active."
                ));
            }
        }
    }

    fn install_initial_platform_font_fallback(&self, ctx: &egui::Context) {
        #[cfg(debug_assertions)]
        let timer = crate::app::ui::debug_window::startup_timer(
            "Install platform fonts after initial theme failure",
        );
        ctx.set_fonts(crate::ui_theme::font_definitions_for_platform());
        #[cfg(debug_assertions)]
        timer.finish("Initial theme could not be applied; platform font fallback installed");
    }

    pub(crate) fn sync_external_theme_mode(&mut self, ctx: &egui::Context) {
        let mode = current_theme_mode(ctx);
        let Some(current) = self.theme_registry.active_selection().cloned() else {
            return;
        };
        if current.active_mode == mode {
            return;
        }

        let settings = self.settings_manager.get().clone();
        let prepared = match self.theme_registry.prepare_selection(
            &current.light_theme_id,
            &current.dark_theme_id,
            mode,
        ) {
            Ok(selection) => selection,
            Err(error) => {
                self.theme_selection_error = Some(format!(
                    "Could not switch theme appearance mode: {error}. The previous appearance remains active."
                ));
                return;
            }
        };

        match self.apply_prepared_external_theme(ctx, &settings, &prepared) {
            Ok(()) => {
                self.theme_registry.activate(prepared);
                self.theme_selection_error = None;
            }
            Err(error) => {
                self.theme_selection_error = Some(format!(
                    "Could not apply the selected appearance variant: {error}. The previous appearance remains active."
                ));
            }
        }
    }

    /// Rebuild the native watcher set from the currently selected Light/Dark
    /// file themes. Embedded themes do not need filesystem notifications.
    pub(crate) fn refresh_theme_auto_reload_watchers(&mut self, ctx: &egui::Context) {
        let settings = self.settings_manager.get().clone();
        let paths = self.active_theme_file_paths();
        let errors =
            self.theme_auto_reload
                .configure(settings.auto_reload_external_themes, paths, ctx);
        self.theme_auto_reload_status = if errors.is_empty() {
            None
        } else {
            Some(errors.join("\n"))
        };
    }

    fn active_theme_file_paths(&self) -> Vec<std::path::PathBuf> {
        let mut paths = Vec::new();
        if let Some(selection) = self.theme_registry.active_selection() {
            for id in [&selection.light_theme_id, &selection.dark_theme_id] {
                if let Some(definition) = self.theme_registry.get(id)
                    && let ThemeOrigin::File(path) = &definition.origin
                    && !paths.contains(path)
                {
                    paths.push(path.clone());
                }
            }
        }
        paths
    }

    /// Consume only native change notifications. File IO, TOML parsing, asset
    /// resolution, and style preparation happen here in response to an event,
    /// never on every application frame.
    pub(crate) fn poll_theme_auto_reload(&mut self, ctx: &egui::Context) {
        let events = self.theme_auto_reload.drain_events();
        for event in events {
            match event {
                super::theme_watcher::ThemeWatchEvent::Changed(path) => {
                    if !self.settings_manager.get().auto_reload_external_themes
                        || !self.active_theme_file_paths().contains(&path)
                    {
                        continue;
                    }
                    match self.reload_theme_file(ctx, &path) {
                        Ok(name) => {
                            self.theme_selection_error = None;
                            self.theme_management_status =
                                Some(format!("Automatically reloaded theme '{name}'."));
                        }
                        Err(error) => {
                            self.theme_selection_error = Some(format!(
                                "Automatic reload failed for '{}': {error}. The previously active theme remains unchanged.",
                                path.display()
                            ));
                        }
                    }
                }
                super::theme_watcher::ThemeWatchEvent::Failed(path, error) => {
                    if !self.settings_manager.get().auto_reload_external_themes
                        || !self.active_theme_file_paths().contains(&path)
                    {
                        continue;
                    }
                    self.theme_auto_reload_status = Some(format!(
                        "Automatic reload watcher stopped for '{}': {error}",
                        path.display()
                    ));
                }
            }
        }
    }

    /// Reload one selected theme transactionally: prepare parsing, assets, and
    /// both selected variants; apply the active candidate; then commit registry
    /// state. Any failure before commit leaves the old definition and active UI.
    pub(crate) fn reload_theme_file(
        &mut self,
        ctx: &egui::Context,
        path: &std::path::Path,
    ) -> Result<String, String> {
        let prepared = self
            .theme_registry
            .prepare_reload_file(path)
            .map_err(|error| error.to_string())?;
        let candidate = Arc::clone(prepared.definition());
        let theme_name = candidate.metadata.name.clone();

        if prepared.changes_active_variant() {
            let selection = prepared
                .selection()
                .ok_or_else(|| "reload did not prepare the active theme selection".to_owned())?;
            let settings = self.settings_manager.get().clone();
            self.apply_prepared_external_theme_with_definition(
                ctx,
                &settings,
                selection,
                candidate.as_ref(),
            )?;
        }

        self.theme_registry
            .commit_reload(prepared)
            .map_err(|error| error.to_string())?;
        self.refresh_theme_auto_reload_watchers(ctx);
        ctx.request_repaint();
        Ok(theme_name)
    }

    fn available_theme_for_mode(
        &self,
        requested: &str,
        fallback: &str,
        mode: ThemeMode,
        notices: &mut Vec<String>,
    ) -> String {
        if self
            .theme_registry
            .get(requested)
            .is_some_and(|definition| definition.supports(mode))
        {
            return requested.to_owned();
        }

        if requested != fallback {
            notices.push(format!(
                "Theme '{requested}' does not provide the required {mode_label} appearance; using the Look-profile fallback.",
                mode_label = match mode { ThemeMode::Light => "Light", ThemeMode::Dark => "Dark" },
            ));
        }

        fallback.to_owned()
    }

    fn apply_prepared_external_theme(
        &self,
        ctx: &egui::Context,
        settings: &AppSettings,
        selection: &PreparedThemeSelection,
    ) -> Result<(), String> {
        let variant = &selection.active;
        let definition = self
            .theme_registry
            .get(&variant.theme_id)
            .ok_or_else(|| format!("theme '{}' is no longer registered", variant.theme_id))?;
        self.apply_prepared_external_theme_with_definition(
            ctx,
            settings,
            selection,
            definition.as_ref(),
        )
    }

    fn apply_prepared_external_theme_with_definition(
        &self,
        ctx: &egui::Context,
        settings: &AppSettings,
        selection: &PreparedThemeSelection,
        definition: &ThemeDefinition,
    ) -> Result<(), String> {
        let mut preferences = definition.feature_preferences();
        let mut variant = std::sync::Arc::clone(&selection.active);
        if settings.keep_viewer_look
            && let Some(viewer) = crate::ui_theme::external::viewer_layout_theme()
            && let Ok(layout) = viewer.resolve_variant(variant.mode)
        {
            preferences = preferences.with_layout_of(viewer.feature_preferences());
            variant = std::sync::Arc::new(variant.with_layout_of(&layout));
        }
        let variant = &variant;
        let previous_preferences = crate::ui_theme::active_theme_feature_preferences(ctx);

        crate::ui_theme::set_theme_feature_preferences(ctx, preferences);
        crate::ui_theme::set_os_background_blur_preference(ctx, settings);
        crate::ui_theme::set_disable_os_background_blur_in_fullscreen(
            ctx,
            settings.disable_os_background_blur_in_fullscreen,
        );
        crate::ui_theme::set_disable_os_background_blur_when_tiled(
            ctx,
            settings.disable_os_background_blur_when_tiled,
        );
        crate::ui_theme::sync_os_background_blur(ctx);

        let options = ThemeApplyOptions {
            allow_surface_opacity: definition
                .capabilities
                .features
                .contains("window_transparency")
                && crate::ui_theme::os_background_blur_enabled(ctx),
            accent_override: crate::ui_theme::accent_override_from_name(
                &settings.ui_accent_color,
                variant.mode == ThemeMode::Dark,
            ),
            corner_radius_overrides: crate::ui_theme::ThemeCornerRadiusOverrides {
                subtle: settings.theme_corner_radius_subtle_override,
                rounded: settings.theme_corner_radius_rounded_override,
            },
        };
        if let Err(error) = crate::ui_theme::apply_resolved_theme(ctx, variant, options) {
            crate::ui_theme::set_theme_feature_preferences(ctx, (*previous_preferences).clone());
            crate::ui_theme::set_os_background_blur_preference(ctx, settings);
            crate::ui_theme::sync_os_background_blur(ctx);
            return Err(error.to_string());
        }

        #[cfg(debug_assertions)]
        let theme_font_timer = crate::app::ui::debug_window::startup_timer(
            "Build and install active theme font definitions",
        );
        let baseline = crate::ui_theme::font_definitions_for_theme(variant);
        #[cfg(debug_assertions)]
        let theme_font_assets_timer =
            crate::app::ui::debug_window::startup_timer("Merge explicit active-theme font assets");
        let fonts = crate::ui_theme::merge_theme_font_assets(baseline, variant);
        #[cfg(debug_assertions)]
        theme_font_assets_timer.finish("Theme-provided font files merged into the fallback set");
        #[cfg(debug_assertions)]
        let install_theme_fonts_timer =
            crate::app::ui::debug_window::startup_timer("Install active theme font definitions");
        ctx.set_fonts(fonts);
        #[cfg(debug_assertions)]
        install_theme_fonts_timer
            .finish("egui accepted the complete active-theme font definitions");
        #[cfg(debug_assertions)]
        theme_font_timer
            .finish("Platform fallback and selected theme fonts resolved, merged, and installed");
        ctx.request_repaint();
        Ok(())
    }
}

pub(crate) fn current_theme_mode(ctx: &egui::Context) -> ThemeMode {
    if ctx.global_style().visuals.dark_mode {
        ThemeMode::Dark
    } else {
        ThemeMode::Light
    }
}

pub(crate) fn legacy_theme_id(look_preference: &str) -> &'static str {
    match crate::ui_theme::resolve_look_profile(look_preference) {
        "cosmic" => "cosmic",
        "gnome" => "gnome",
        "win98" => "win98",
        _ => "jpeg-viewer",
    }
}

fn resolve_auto_theme_id<'a>(value: &'a str, fallback: &'a str) -> &'a str {
    if value == "auto" { fallback } else { value }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn automatic_selection_tracks_the_desktop_default_compatibility_value() {
        assert_eq!(legacy_theme_id("native"), "jpeg-viewer");
        assert_eq!(legacy_theme_id("cosmic"), "cosmic");
        assert_eq!(legacy_theme_id("gnome"), "gnome");
        assert_eq!(legacy_theme_id("win98"), "win98");
    }

    #[test]
    fn explicit_theme_selection_is_independent_of_color_mode() {
        let fallback = "jpeg-viewer";
        assert_eq!(resolve_auto_theme_id("cosmic", fallback), "cosmic");
        assert_eq!(resolve_auto_theme_id("auto", fallback), fallback);
    }
}
