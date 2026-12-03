#!/usr/bin/env python3
"""Validate the bundled JPEG Viewer v1 theme definitions using only stdlib."""
from __future__ import annotations

import math
import re
import sys
import tomllib
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
THEME_ROOT = ROOT / "themes"
EXPECTED_IDS = {"jpeg-viewer", "cosmic", "gnome", "win98"}
HEX = re.compile(r"^#[0-9A-Fa-f]{6}([0-9A-Fa-f]{2})?$")
ID = re.compile(r"^[a-z0-9][a-z0-9._-]{0,63}$")

TOP_LEVEL = {"theme", "capabilities", "preferences", "common", "light", "dark", "extensions"}
COLOR_KEYS = {
    "window", "panel", "surface", "surface_alt", "surface_sunken", "code_background",
    "text", "text_muted", "text_disabled", "border", "border_subtle", "border_strong",
    "accent", "accent_text", "selection", "selection_text", "focus", "link",
    "danger", "warning", "success",
}
VARIANT_TABLES = {
    "colors", "geometry", "windows", "titlebar", "desktop_menu_bar", "toolbar", "tabs",
    "masonry_dock", "sidebar", "bevel", "widgets", "buttons", "context_menus", "shadows", "fonts", "icons",
    "textures", "effects",
}
PREFERENCE_KEYS = {
    "main_ui_placement", "desktop_menu_bar", "navigation_auto_hide",
    "custom_titlebar_navigation", "dialup_reveal", "os_background_blur", "button_animations",
}
FEATURE_KEYS = {
    "custom_titlebar_styling", "desktop_menu_bar_styling", "window_transparency",
    "button_animations", "dialup_reveal",
}
ENUMS = {
    "density": {"compact", "normal", "comfortable"},
    "masonry_dock_style": {"floating", "classic"},
    "sidebar_background_source": {"main_view", "panel"},
    "corner_style": {"square", "subtle", "rounded", "pill"},
    "window_corner_style": {"square", "subtle", "rounded"},
    "button_style": {"standard", "flat", "outlined", "raised", "classic"},
    "context_menu_style": {"standard", "flat", "classic"},
    "border_style": {"none", "solid", "beveled", "inherit"},
    "shadow_style": {"none", "soft", "raised", "system"},
    "titlebar_style": {"standard", "flat", "classic"},
    "desktop_menu_bar_style": {"standard", "flat", "classic"},
    "toolbar_style": {"floating", "flat", "classic"},
    "tabs_style": {"standard", "flat", "classic"},
    "tabs_shape": {"inherit", "square", "subtle", "rounded"},
    "slider_style": {"standard", "bordered", "classic"},
    "switch_style": {"standard", "classic"},
    "button_shape": {"inherit", "square", "subtle", "rounded", "pill"},
    "context_corner": {"inherit", "square", "subtle", "rounded"},
}


def fail(path: Path, message: str) -> None:
    raise ValueError(f"{path.relative_to(ROOT)}: {message}")


def check_keys(path: Path, table: dict, allowed: set[str], where: str) -> None:
    extra = set(table) - allowed
    if extra:
        fail(path, f"unknown keys in {where}: {', '.join(sorted(extra))}")


def check_colors(path: Path, table: dict, where: str, allowed: set[str] = COLOR_KEYS) -> None:
    check_keys(path, table, allowed, where)
    for key, value in table.items():
        if not isinstance(value, str) or not HEX.fullmatch(value):
            fail(path, f"{where}.{key} must be #RRGGBB or #RRGGBBAA")


def validate(path: Path) -> str:
    try:
        data = tomllib.loads(path.read_text(encoding="utf-8"))
    except (OSError, UnicodeError, tomllib.TOMLDecodeError) as exc:
        fail(path, f"cannot parse TOML: {exc}")
    check_keys(path, data, TOP_LEVEL, "root")

    meta = data.get("theme")
    if not isinstance(meta, dict):
        fail(path, "missing [theme]")
    required_meta = {"id", "name", "version", "schema_version"}
    if required_meta - set(meta):
        fail(path, f"missing required metadata: {', '.join(sorted(required_meta - set(meta)))}")
    if isinstance(meta["schema_version"], bool) or not isinstance(meta["schema_version"], int) or meta["schema_version"] != 1:
        fail(path, "schema_version must equal 1")
    if not isinstance(meta["id"], str) or not ID.fullmatch(meta["id"]):
        fail(path, "theme.id is not a valid stable lowercase ID")
    if meta["id"] != path.parent.name:
        fail(path, f"theme.id {meta['id']!r} does not match directory {path.parent.name!r}")
    for field in ("name", "version"):
        if not isinstance(meta[field], str) or not meta[field].strip():
            fail(path, f"theme.{field} must be a non-empty string")

    caps = data.get("capabilities", {})
    if not isinstance(caps, dict):
        fail(path, "[capabilities] must be a table")
    check_keys(path, caps, {"features", "preferences", "assets"}, "capabilities")
    for list_key in ("features", "preferences", "assets"):
        value = caps.get(list_key, [])
        if not isinstance(value, list) or not all(isinstance(item, str) for item in value):
            fail(path, f"capabilities.{list_key} must be an array of strings")
    features = set(caps.get("features", []))
    declared_prefs = set(caps.get("preferences", []))
    if not features <= FEATURE_KEYS:
        fail(path, f"unknown features: {', '.join(sorted(features - FEATURE_KEYS))}")
    if not declared_prefs <= PREFERENCE_KEYS:
        fail(path, f"unknown preferences: {', '.join(sorted(declared_prefs - PREFERENCE_KEYS))}")

    prefs = data.get("preferences", {})
    if not isinstance(prefs, dict):
        fail(path, "[preferences] must be a table")
    check_keys(path, prefs, PREFERENCE_KEYS, "preferences")
    if not set(prefs) <= declared_prefs:
        fail(path, f"preferences not declared in capabilities: {', '.join(sorted(set(prefs) - declared_prefs))}")
    for key, allowed in (("main_ui_placement", {"auto", "native", "cosmic", "gnome", "win98"}),
                         ("desktop_menu_bar", {"auto", "on", "off"}),
                         ("navigation_auto_hide", {"auto", "on", "off"})):
        if key in prefs and prefs[key] not in allowed:
            fail(path, f"unsupported {key} value {prefs[key]!r}")
    for key in ("custom_titlebar_navigation", "dialup_reveal", "os_background_blur", "button_animations"):
        if key in prefs and not isinstance(prefs[key], bool):
            fail(path, f"{key} must be boolean")

    common = data.get("common", {})
    if not isinstance(common, dict):
        fail(path, "[common] must be a table")
    check_keys(path, common, {"density", "corner_style", "window_corner_style", "button_style", "context_menu_style"}, "common")
    for key, value in common.items():
        if key in ENUMS and value not in ENUMS[key]:
            fail(path, f"unsupported common.{key} value {value!r}")

    variants = [name for name in ("light", "dark") if name in data]
    if not variants:
        fail(path, "at least one of [light] or [dark] is required")
    for variant_name in variants:
        variant = data[variant_name]
        if not isinstance(variant, dict):
            fail(path, f"[{variant_name}] must be a table")
        check_keys(path, variant, VARIANT_TABLES, variant_name)
        colors = variant.get("colors")
        if not isinstance(colors, dict):
            fail(path, f"[{variant_name}.colors] is required")
        check_colors(path, colors, f"{variant_name}.colors")
        required_colors = {"window", "panel", "surface", "text", "accent"}
        if required_colors - set(colors):
            fail(path, f"{variant_name}.colors missing: {', '.join(sorted(required_colors - set(colors)))}")

        if "geometry" in variant:
            geometry = variant["geometry"]
            check_keys(path, geometry, {"density", "corner_style", "window_corner_style"}, f"{variant_name}.geometry")
            for k, v in geometry.items():
                if k in ENUMS and v not in ENUMS[k]:
                    fail(path, f"unsupported {variant_name}.geometry.{k} value {v!r}")
        if "windows" in variant:
            windows = variant["windows"]
            check_keys(path, windows, {"border_style", "shadow_style"}, f"{variant_name}.windows")
            for k, v in windows.items():
                if k in ENUMS and v not in ENUMS[k]:
                    fail(path, f"unsupported {variant_name}.windows.{k} value {v!r}")

        component_specs = {
            "titlebar": ({"style", "corner_style", "caption_button_style", "colors"}, "custom_titlebar_styling", "titlebar_style"),
            "masonry_dock": ({"style", "corner_style", "border_style"}, None, "masonry_dock_style"),
            "sidebar": ({"background_source"}, None, None),
            "desktop_menu_bar": ({"style", "colors"}, "desktop_menu_bar_styling", "desktop_menu_bar_style"),
            "toolbar": ({"style", "corner_style", "border_style", "shadow_style", "colors"}, None, "toolbar_style"),
            "tabs": ({"style", "shape", "colors"}, None, "tabs_style"),
            "widgets": ({"border_style", "slider_style", "switch_style", "colors", "foregrounds"}, None, None),
            "buttons": ({"style", "shape", "border_style", "colors"}, None, "button_style"),
            "context_menus": ({"style", "corner_style", "border_style", "colors"}, None, "context_menu_style"),
        }
        nested_color_keys = {
            "titlebar": {"background", "foreground", "border", "caption_hover", "caption_pressed", "caption_close_hover", "active_tab", "inactive_tab"},
            "desktop_menu_bar": {"background", "foreground", "border", "item_hover", "item_open", "disabled_foreground", "shortcut_foreground"},
            "toolbar": {"background", "foreground", "border"},
            "tabs": {"strip_background", "active_background", "active_foreground", "inactive_background", "inactive_foreground", "hover_background", "border"},
            "widgets": {"inactive", "hovered", "active", "open", "disabled", "slider_rail_border"},
            "buttons": {"background", "foreground", "hovered_background", "pressed_background", "selected_background", "disabled_background", "disabled_foreground"},
            "context_menus": {"background", "foreground", "border", "separator", "item_hover", "item_hover_foreground", "item_selected", "item_selected_foreground", "disabled_foreground", "shortcut_foreground"},
        }
        for table_name, (allowed, capability, enum_name) in component_specs.items():
            if table_name not in variant:
                continue
            table = variant[table_name]
            if capability and capability not in features:
                fail(path, f"{variant_name}.{table_name} requires feature {capability}")
            check_keys(path, table, allowed, f"{variant_name}.{table_name}")
            if enum_name and "style" in table and table["style"] not in ENUMS[enum_name]:
                fail(path, f"unsupported {variant_name}.{table_name}.style value {table['style']!r}")
            if table_name == "masonry_dock":
                for key in ("corner_style", "border_style"):
                    enum_key = "corner_style" if key == "corner_style" else "border_style"
                    if key in table and table[key] not in ({"square", "subtle", "rounded"} if key == "corner_style" else ENUMS[enum_key]):
                        fail(path, f"unsupported {variant_name}.masonry_dock.{key}")
            if table_name == "sidebar" and table.get("background_source") not in {"main_view", "panel"}:
                fail(path, f"unsupported {variant_name}.sidebar.background_source")
            if table_name == "titlebar" and table.get("corner_style") not in {None, "inherit", "square", "subtle", "rounded"}:
                fail(path, f"unsupported {variant_name}.titlebar.corner_style")
            if table_name == "titlebar" and table.get("caption_button_style") not in {None, "integrated", "classic"}:
                fail(path, f"unsupported {variant_name}.titlebar.caption_button_style")
            if table_name == "toolbar":
                for key in ("corner_style", "border_style", "shadow_style"):
                    if key in table and table[key] not in ENUMS[key]:
                        fail(path, f"unsupported {variant_name}.toolbar.{key}")
            if table_name == "tabs" and table.get("shape") not in {None, "inherit", "square", "subtle", "rounded"}:
                fail(path, f"unsupported {variant_name}.tabs.shape")
            if table_name == "widgets":
                for key in ("border_style", "slider_style", "switch_style"):
                    if key in table and table[key] not in ENUMS[key]:
                        fail(path, f"unsupported {variant_name}.widgets.{key}")
            if table_name == "buttons":
                for key, enum_key in (("shape", "button_shape"), ("border_style", "border_style")):
                    if key in table and table[key] not in ENUMS[enum_key]:
                        fail(path, f"unsupported {variant_name}.buttons.{key}")
            if table_name == "context_menus":
                for key, enum_key in (("corner_style", "context_corner"), ("border_style", "border_style")):
                    if key in table and table[key] not in ENUMS[enum_key]:
                        fail(path, f"unsupported {variant_name}.context_menus.{key}")
            for color_table_name in ("colors", "foregrounds"):
                if color_table_name in table:
                    allowed_colors = nested_color_keys[table_name]
                    check_colors(path, table[color_table_name], f"{variant_name}.{table_name}.{color_table_name}", allowed_colors)

        if "bevel" in variant:
            bevel_keys = {"highlight_outer", "highlight_inner", "shadow_inner", "shadow_outer"}
            check_colors(path, variant["bevel"], f"{variant_name}.bevel", bevel_keys)
        if "shadows" in variant:
            check_keys(path, variant["shadows"], {"window", "popup"}, f"{variant_name}.shadows")
            for name, shadow in variant["shadows"].items():
                check_keys(path, shadow, {"offset_x", "offset_y", "blur", "spread", "color"}, f"{variant_name}.shadows.{name}")
                check_colors(path, {"color": shadow.get("color")}, f"{variant_name}.shadows.{name}", {"color"})
                for numeric in ("offset_x", "offset_y", "blur", "spread"):
                    if numeric in shadow and (not isinstance(shadow[numeric], (int, float)) or not math.isfinite(shadow[numeric])):
                        fail(path, f"{variant_name}.shadows.{name}.{numeric} must be finite numeric data")
                for offset in ("offset_x", "offset_y"):
                    if offset in shadow and abs(shadow[offset]) > 2048:
                        fail(path, f"{variant_name}.shadows.{name}.{offset} exceeds the safe range [-2048, 2048]")
                for nonnegative in ("blur", "spread"):
                    if nonnegative in shadow and shadow[nonnegative] < 0:
                        fail(path, f"{variant_name}.shadows.{name}.{nonnegative} must be non-negative")

        if "fonts" in variant:
            check_keys(path, variant["fonts"], {"ui_family", "monospace_family", "ui_regular", "ui_bold", "monospace", "emoji", "fallback_families"}, f"{variant_name}.fonts")

        if "effects" in variant:
            if "window_transparency" not in features:
                fail(path, f"{variant_name}.effects requires window_transparency capability")
            effects = variant["effects"]
            effect_keys = {"panel_opacity", "window_opacity", "popup_opacity", "toolbar_opacity", "toolbar_opacity_compact", "titlebar_opacity", "button_animation", "button_transition_ms"}
            check_keys(path, effects, effect_keys, f"{variant_name}.effects")
            for k, v in effects.items():
                if k.endswith("_opacity") or k == "toolbar_opacity_compact":
                    if isinstance(v, bool) or not isinstance(v, (int, float)) or not math.isfinite(v) or not 0 <= v <= 1:
                        fail(path, f"{variant_name}.effects.{k} must be a finite number in [0, 1]")
            if "button_animation" in effects and effects["button_animation"] not in {"none", "subtle", "full"}:
                fail(path, f"unsupported {variant_name}.effects.button_animation")
            if "button_transition_ms" in effects:
                value = effects["button_transition_ms"]
                if isinstance(value, bool) or not isinstance(value, int) or not 0 <= value <= 1000:
                    fail(path, f"{variant_name}.effects.button_transition_ms must be an integer in [0, 1000]")
        if "assets" not in caps and any(k in variant for k in ("icons", "textures")):
            fail(path, f"{variant_name} icon/texture tables require asset declarations")

    return meta["id"]


def main() -> int:
    files = sorted(THEME_ROOT.glob("*/theme.toml"))
    if not files:
        print("No bundled themes found.", file=sys.stderr)
        return 1
    seen = set()
    try:
        for path in files:
            theme_id = validate(path)
            if theme_id in seen:
                fail(path, f"duplicate theme ID {theme_id!r}")
            seen.add(theme_id)
        missing = EXPECTED_IDS - seen
        extra = seen - EXPECTED_IDS
        if missing or extra:
            raise ValueError(f"expected theme IDs {sorted(EXPECTED_IDS)}; missing={sorted(missing)}, extra={sorted(extra)}")
    except ValueError as exc:
        print(f"Theme validation failed: {exc}", file=sys.stderr)
        return 1
    print(f"Validated {len(files)} bundled themes: {', '.join(sorted(seen))}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
