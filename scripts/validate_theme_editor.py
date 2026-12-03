#!/usr/bin/env python3
"""Static and fixture checks for the optional TOML theme editor."""

from pathlib import Path
import tomllib

ROOT = Path(__file__).resolve().parents[1]

def require(condition: bool, message: str) -> None:
    if not condition:
        raise SystemExit(f"FAIL: {message}")


def main() -> None:
    app_state = (ROOT / "src/app/theme_editor.rs").read_text(encoding="utf-8")
    app_types = (ROOT / "src/app/types.rs").read_text(encoding="utf-8")
    settings_editor = (ROOT / "src/app/settings_menu/theme_editor.rs").read_text(encoding="utf-8")
    cache = (ROOT / "src/ui_theme/external/cache.rs").read_text(encoding="utf-8")
    loader = (ROOT / "src/ui_theme/external/loader.rs").read_text(encoding="utf-8")
    docs = (ROOT / "docs/THEME_EDITOR.md").read_text(encoding="utf-8")

    require("MAX_THEME_EDITOR_SOURCE_BYTES: usize = 1024 * 1024" in app_state,
            "editor source limit is missing")
    require("pub(crate) theme_editor:" in app_types,
            "ViewerApp does not own editor working-copy state")
    require("pub fn validate_source(" in cache,
            "ThemeRegistry validation entry point is missing")
    require("load_theme_source_for_editor" in cache and "validate_document" in loader,
            "editor validation must use the normal loader/schema path")
    require("TextEdit::multiline" in settings_editor and ".code_editor()" in settings_editor,
            "TOML working-copy editor is missing")
    require("ThemeRegistry::validate_source" in settings_editor,
            "editor validation does not call the shared theme loader")
    require("ThemeMode::Light" in settings_editor and "ThemeMode::Dark" in settings_editor,
            "Light/Dark preview support is missing")
    require("preview_light" in app_state and "preview_dark" in app_state,
            "resolved Light/Dark preview cache is missing")
    preview_body = settings_editor.split("fn render_validated_preview", 1)[1].split("fn render_variant_preview", 1)[0]
    require("resolve_variant" not in preview_body,
            "preview must not resolve/clone theme variants during every UI frame")
    require("fs::create_dir(destination_root)" in settings_editor,
            "export must create a new destination directory exclusively")
    require("create_new(true)" in settings_editor,
            "export must create files without overwriting existing files")
    require("MAX_THEME_BUNDLE_BYTES" in settings_editor and "bytes.len() as u64 > remaining" in settings_editor,
            "bounded aggregate export writing is missing")
    require("ResolvedThemeAsset" in settings_editor and "asset.bytes()" in settings_editor,
            "export must write the exact validated asset bytes rather than reopening source paths")
    require("validate_relative_path" in settings_editor and "Component::Normal" in settings_editor,
            "asset path traversal validation is missing")
    require("fs::remove_dir_all(destination_root)" in settings_editor,
            "failed exports must clean up their own partial directory")
    require("apply_external_theme_from_settings" not in settings_editor,
            "editor preview must not change the active application theme")
    require("never overwritten" in docs and "does not apply" in docs,
            "editor documentation must explain the working-copy and non-invasive preview behavior")

    with (ROOT / "docs/theme-schema/theme-editor-template.toml").open("rb") as handle:
        template = tomllib.load(handle)
    require(template["theme"]["id"] == "my-theme", "fixture theme ID is unexpected")
    require("light" in template and "dark" in template,
            "starter template must provide Light and Dark variants")
    for variant in ("light", "dark"):
        colors = template[variant]["colors"]
        for role in ("window", "panel", "surface", "text", "accent"):
            require(role in colors, f"{variant} palette is missing {role}")

    print("Theme editor validation passed (working-copy isolation, shared schema path, preview, export safety, and TOML fixture).")


if __name__ == "__main__":
    main()
