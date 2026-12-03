#!/usr/bin/env python3
"""Static guardrails for external theme Settings integration (Stage 8)."""

from pathlib import Path
import re
import sys

ROOT = Path(__file__).resolve().parents[1]

def read(path: str) -> str:
    return (ROOT / path).read_text(encoding="utf-8")

def require(condition: bool, message: str) -> None:
    if not condition:
        raise AssertionError(message)


def main() -> int:
    settings_mod = read("src/settings/mod.rs")
    settings_load = read("src/settings/load.rs")
    settings_save = read("src/settings/save.rs")
    app_types = read("src/app/types.rs")
    app_main = read("src/main.rs")
    app_update = read("src/app/update.rs")
    app_settings = read("src/app/settings_menu/mod.rs")
    look_ui = read("src/app/settings_menu/look.rs")
    general_ui = read("src/app/settings_menu/general.rs")
    reset_all = read("src/app/settings_menu/advanced/reset_all.rs")
    theme_ui = read("src/app/settings_menu/external_themes.rs")
    theme_cache = read("src/ui_theme/external/cache.rs")
    theme_external = read("src/ui_theme/external/mod.rs")

    schema_match = re.search(r"const SETTINGS_SCHEMA_VERSION: u32 = (\d+);", settings_mod)
    require(schema_match is not None and int(schema_match.group(1)) >= 17,
            "settings schema must be version 17 or newer")
    for key in (
        "external_theme_id",
        "external_theme_light_id",
        "external_theme_dark_id",
        "external_theme_use_separate_modes",
    ):
        require(key in settings_mod and key in settings_load and key in settings_save,
                f"{key} must have a default, load, and save path")

    require('"auto"' in settings_mod, "external theme defaults must follow the legacy Look profile")
    require("app.apply_external_theme_from_settings(&cc.egui_ctx, &settings)" in app_main,
            "startup must apply the selected external theme")
    require("self.sync_external_theme_mode(ctx)" in app_update,
            "runtime must switch cached Light/Dark variants when System appearance changes")
    require("super::external_themes::render(app, ui, ctx)" in look_ui,
            "external theme controls must be reachable in the existing Settings window")
    require("Appearance mode" in general_ui and "System" in general_ui,
            "appearance mode must remain a separate Light/Dark/System setting")
    require("apply_external_theme_from_settings(ctx, &settings)" in app_settings,
            "Discard must restore the committed external theme")
    require("apply_external_theme_from_settings(ctx, &defaults)" in reset_all,
            "Reset All preview must reapply default theme selection")

    for label in (
        "Use different themes for Light and Dark",
        "Import theme",
        "Reload selected",
        "Export selected",
        "Open user theme folder",
        "Restore theme defaults",
    ):
        require(label in theme_ui, f"Settings UI is missing '{label}'")
    require("render_palette_preview" in theme_ui,
            "Settings must show a palette preview of the active theme")
    require("pick_file()" in theme_ui and 'Some("theme.toml")' in theme_ui,
            "Import must browse for a theme.toml file")
    require("pick_folder()" in theme_ui,
            "Export must allow the user to select a destination folder")

    require("pub fn embedded_theme_source" in theme_cache,
            "embedded themes must expose their compiled-in TOML for export")
    require("embedded_theme_source" in theme_external,
            "embedded theme TOML export helper must be publicly reachable within the crate")
    require("symlink_metadata" in theme_ui,
            "import/export destination checks must detect dangling symlinks")
    require("canonicalize(source_root.join(&relative))" in theme_ui
            and "!source.starts_with(&source_root)" in theme_ui,
            "asset copying must enforce canonical source-root containment")
    require("source_file.take(remaining.saturating_add(1))" in theme_ui
            and "io::copy" in theme_ui,
            "asset copying must enforce byte limits while reading")
    require("fs::copy" not in theme_ui,
            "theme bundles must not use unbounded fs::copy")
    require('"this embedded theme references external assets' in theme_ui,
            "embedded export must fail clearly if future built-ins require unembedded assets")

    print("Stage 8 theme Settings validation passed.")
    print("Validated persisted selection, startup/mode switching, Save/Discard, Reset All, controls, preview, embedded export, and safe bundle copying.")
    return 0


if __name__ == "__main__":
    try:
        raise SystemExit(main())
    except (AssertionError, OSError) as exc:
        print(f"Stage 8 theme Settings validation failed: {exc}", file=sys.stderr)
        raise SystemExit(1)
