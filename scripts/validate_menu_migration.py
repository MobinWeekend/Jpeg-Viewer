#!/usr/bin/env python3
"""Static guardrails for the shared native menu migration."""

from pathlib import Path
import re
import sys

ROOT = Path(__file__).resolve().parents[1]
APP = ROOT / "src" / "app"


def fail(message: str) -> None:
    print(f"FAIL: {message}", file=sys.stderr)
    raise SystemExit(1)


def read(relative: str) -> str:
    path = ROOT / relative
    if not path.is_file():
        fail(f"missing expected source file: {relative}")
    return path.read_text(encoding="utf-8")


menus = read("src/app/ui/menus.rs")
if "Popup::context_menu(response)" not in menus:
    fail("shared helper no longer uses egui's native context-menu popup")
if "MenuButton::new(label)" not in menus or "SubMenuButton::new(label)" not in menus:
    fail("shared helper must retain native menu-button and submenu widgets")
if "ThemeContextMenuBorderStyle::Beveled => egui::Stroke::new" not in menus:
    fail("beveled menus must fall back to a solid stroke when no bevel palette exists")
if "if tokens.context_menu_style == ThemeContextMenuStyle::Flat" not in menus:
    fail("flat menus must handle inherited popup borders explicitly")
if "tokens.context_menu_style != ThemeContextMenuStyle::Classic" in menus:
    fail("beveled border rendering must be independent of the overall popup style")

rust_sources = [path for path in APP.rglob("*.rs")]
all_source = "\n".join(path.read_text(encoding="utf-8") for path in rust_sources)

raw_context_menus = re.findall(r"\.context_menu\s*\(", all_source)
if raw_context_menus:
    fail("found a direct Response::context_menu call outside AppMenu")

raw_menu_buttons = re.findall(r"\.menu_button\s*\(", all_source)
if raw_menu_buttons:
    fail("found a direct Ui::menu_button call outside AppMenu")

context_sites = re.findall(r"AppMenu::context_menu\s*\(", all_source)
if len(context_sites) != 10:
    fail(f"expected 10 migrated context-menu call sites, found {len(context_sites)}")

menu_bar_calls = re.findall(r"AppMenu::menu_button\s*\(", read("src/app/ui/desktop_menu_bar.rs"))
if len(menu_bar_calls) != 7:
    fail(f"expected 7 shared desktop menu-bar dropdowns, found {len(menu_bar_calls)}")

# Menu implementation files must not create ordinary command buttons or use
# egui's raw enabled-button helper directly. Specialized non-menu widgets live
# elsewhere and are intentionally not part of this check.
menu_files = [
    "src/app/ui/desktop_menu_bar.rs",
    "src/app/ui/overlay/title_bar.rs",
    "src/app/workspace/entry_context.rs",
    "src/app/workspace/masonry_group.rs",
    "src/app/workspace/compare.rs",
    "src/app/queues/ui/thumbnail_card.rs",
    "src/app/queues/sidebar.rs",
]
for relative in menu_files:
    source = read(relative)
    if re.search(r"\.(?:add_enabled|button)\s*\(", source):
        fail(f"raw menu button construction remains in {relative}")

for required in (
    "item_enabled",
    "item_selected",
    "item_enabled_selected",
    "item_with_shortcut_enabled",
    "toggle",
    "icon_item",
    "icon_action",
    "separator",
    "label",
):
    if f"fn {required}(" not in menus:
        fail(f"shared menu API is missing {required}()")
if not re.search(r"fn submenu\s*<", menus):
    fail("shared menu API is missing submenu()")

print("PASS: 10 context menus and 7 desktop dropdowns use AppMenu")
print("PASS: native context/menu/submenu primitives remain centralized")
print("PASS: beveled border policy and fallback are style-independent")
print("PASS: migrated menu files contain no raw button constructors")
print("PASS: shared enabled/selected/toggle/shortcut/icon/separator APIs exist")
