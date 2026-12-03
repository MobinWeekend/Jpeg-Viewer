#!/usr/bin/env python3
"""Static guardrails for optional native theme-file auto reload (Stage 11)."""
from pathlib import Path
import tomllib

ROOT = Path(__file__).resolve().parents[1]


def read(path: str) -> str:
    return (ROOT / path).read_text(encoding="utf-8")


def require(condition: bool, message: str) -> None:
    if not condition:
        raise SystemExit(f"FAIL: {message}")


def main() -> None:
    watcher = read("src/app/theme_watcher.rs")
    management = read("src/app/theme_management.rs")
    update = read("src/app/update.rs")
    settings = read("src/settings/mod.rs")
    load = read("src/settings/load.rs")
    save = read("src/settings/save.rs")
    settings_ui = read("src/app/settings_menu/external_themes.rs")
    cache = read("src/ui_theme/external/cache.rs")
    docs = read("docs/THEME_AUTO_RELOAD.md")

    require("auto_reload_external_themes: bool" in settings,
            "auto-reload setting is missing")
    require("auto_reload_external_themes: false" in settings,
            "auto-reload must be opt-in by default")
    require("const SETTINGS_SCHEMA_VERSION: u32 = 18" in settings,
            "settings schema must include the auto-reload setting")
    require('section.get("auto_reload_external_themes")' in load,
            "auto-reload setting is not loaded from INI")
    require('"auto_reload_external_themes"' in save,
            "auto-reload setting is not saved to INI")
    require('"Automatically reload selected theme files"' in settings_ui,
            "Settings checkbox is missing")
    require("refresh_theme_auto_reload_watchers(ctx)" in settings_ui,
            "changing the setting does not reconfigure the watcher set")

    require("inotify_init1" in watcher and "inotify_add_watch" in watcher and "parse_inotify_events" in watcher,
            "Linux inotify backend or filename filtering is missing")
    require("FindFirstChangeNotificationW" in watcher
            and "FindNextChangeNotification" in watcher
            and "WaitForSingleObject" in watcher,
            "Windows native directory notification backend is missing")
    require("kqueue" in watcher and "EVFILT_VNODE" in watcher
            and "reopen_theme_file_if_needed" in watcher,
            "macOS must watch both directory replacements and the current file vnode")
    require("RELOAD_QUIET_PERIOD: Duration = Duration::from_millis(350)" in watcher,
            "native events need a documented debounce interval")
    require("WATCH_WAIT: Duration = Duration::from_millis(100)" in watcher,
            "native waits must be bounded for responsive worker shutdown")
    require("fs::metadata" in watcher and "last_event" in watcher,
            "event-triggered file signature comparison/debounce is missing")
    worker_body = watcher.split("fn spawn_debounced_worker", 1)[1].split(
        '#[cfg(target_os = "linux")]', 1
    )[0]
    require("wait_for_event(WATCH_WAIT)" in worker_body
            and worker_body.count("file_signature(&target)") == 2,
            "file metadata must be sampled initially and after notifications, not in a polling loop")
    require("std::thread" in watcher and "try_iter" in watcher,
            "watcher events must be delivered to the UI thread")
    require("struct WorkerStatus" in watcher and "self.watchers.iter().all(ThemeFileWatch::is_running)" in watcher,
            "stopped workers must be detectable so a later refresh can restart them")

    logic_body = update.split("fn logic(", 1)[1].split("\n    }", 1)[0]
    require("poll_theme_auto_reload(ctx)" in logic_body,
            "UI frame loop must only drain notifications")
    require("read_to_end" not in logic_body and "fs::metadata" not in logic_body,
            "UI frame loop must not read or poll theme files")
    poll_body = management.split("pub(crate) fn poll_theme_auto_reload", 1)[1].split("pub(crate) fn reload_theme_file", 1)[0]
    require("drain_events()" in poll_body and "reload_theme_file(ctx, &path)" in poll_body,
            "UI thread must reload only after receiving a native event")
    require("prepare_reload_file(path)" in management
            and "apply_prepared_external_theme_with_definition" in management
            and ".commit_reload(prepared)" in management,
            "reload must prepare and apply before committing registry state")
    prepare_body = cache.split("pub fn prepare_reload_file", 1)[1].split("pub fn commit_reload", 1)[0]
    require("self.themes.insert" not in prepare_body and "self.active_selection =" not in prepare_body,
            "reload preparation must not mutate the registry")
    commit_body = cache.split("pub fn commit_reload", 1)[1].split("pub fn reload_file", 1)[0]
    require("expected_generation" in commit_body and "self.themes\n            .insert(" in commit_body,
            "registry commit must reject stale candidates and swap a validated definition")
    require("previously active theme remains unchanged" in management,
            "automatic reload errors must explain that the previous theme stays active")
    require("std::thread::sleep" not in watcher and "thread::sleep" not in watcher,
            "watchers must not use a polling sleep loop")

    require("inotify" in docs and "FindFirstChangeNotificationW" in docs and "kqueue" in docs,
            "documentation must describe all three native platforms")
    require("asset-only watching is not implemented" in docs,
            "documentation must state that theme.toml, not referenced assets, is watched")
    require("prepare/apply/commit" in docs,
            "documentation must describe the transactional reload pipeline")

    with (ROOT / "Cargo.toml").open("rb") as handle:
        manifest = tomllib.load(handle)
    require("notify" not in manifest.get("dependencies", {}),
            "Stage 11 should not add an unreviewed generic watcher dependency")

    print("Theme auto-reload validation passed (native backends, opt-in setting, event-driven reload, transactional commit, and documentation).")


if __name__ == "__main__":
    main()
