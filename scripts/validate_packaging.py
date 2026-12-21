#!/usr/bin/env python3
"""Validate release metadata and the files consumed by package workflows."""

from __future__ import annotations

import plistlib
import re
import sys
import tomllib
from pathlib import Path

from theme_package import REQUIRED_THEMES, validate_theme_directory
from prepare_release import parse_release_tag


ROOT = Path(__file__).resolve().parents[1]
REQUIRED_FILES = (
    "Cargo.toml",
    "Cargo.lock",
    "README.md",
    "QUICK_START.md",
    "LICENSE",
    ".github/actions/prepare-release/action.yml",
    ".github/workflows/release.yml",
    "packaging/arch/PKGBUILD",
    "packaging/fedora/post-install.sh",
    "packaging/fedora/post-remove.sh",
    "packaging/flatpak/com.jpegviewer.JpegViewer.yml",
    "packaging/flatpak/com.jpegviewer.JpegViewer.desktop",
    "packaging/flatpak/com.jpegviewer.JpegViewer.metainfo.xml",
    "packaging/linux/com.jpegviewer.JpegViewer.desktop",
    "packaging/linux/com.jpegviewer.JpegViewer.deb.desktop",
    "packaging/linux/com.jpegviewer.JpegViewer.metainfo.xml",
    "packaging/linux/jpeg-viewer-queue.xml",
    "packaging/linux/install-portable.sh",
    "packaging/linux/install-latest.sh",
    "packaging/linux/uninstall-portable.sh",
    "packaging/macos/Info.plist",
    "packaging/windows/installer.iss",
    "packaging/icons/512x512/com.jpegviewer.JpegViewer.png",
    "scripts/prepare_release.py",
    "scripts/theme_package.py",
    "scripts/tests",
)


def _require(condition: bool, message: str) -> None:
    if not condition:
        raise RuntimeError(message)


def validate(root: Path = ROOT) -> list[str]:
    errors: list[str] = []
    for relative in REQUIRED_FILES:
        if not (root / relative).exists():
            errors.append(f"Missing required release input: {relative}")
    if errors:
        raise RuntimeError("\n".join(errors))

    manifest = tomllib.loads((root / "Cargo.toml").read_text(encoding="utf-8"))
    package = manifest.get("package", {})
    _require(package.get("name") == "jpeg_viewer", "Cargo package name must be jpeg_viewer.")
    version = package.get("version")
    _require(isinstance(version, str), "Cargo.toml is missing [package].version.")
    release = parse_release_tag(version)

    lock = tomllib.loads((root / "Cargo.lock").read_text(encoding="utf-8"))
    locked = [item for item in lock.get("package", []) if item.get("name") == "jpeg_viewer"]
    _require(len(locked) == 1, "Cargo.lock must contain exactly one jpeg_viewer package entry.")
    _require(
        locked[0].get("version") == version,
        f"Cargo.lock version {locked[0].get('version')!r} does not match Cargo.toml {version!r}.",
    )

    plist_path = root / "packaging/macos/Info.plist"
    with plist_path.open("rb") as handle:
        plist = plistlib.load(handle)
    base_version = f"{release.major}.{release.minor}.{release.patch}"
    for key in ("CFBundleVersion", "CFBundleShortVersionString"):
        _require(
            plist.get(key) == base_version,
            f"Info.plist {key} {plist.get(key)!r} does not match {base_version!r}.",
        )

    pkbuild = (root / "packaging/arch/PKGBUILD").read_text(encoding="utf-8")
    pkgver_match = re.search(r"(?m)^pkgver=(.+)$", pkbuild)
    tag_match = re.search(r"(?m)^_release_tag=\"([^\"]+)\"$", pkbuild)
    if pkgver_match is None:
        raise RuntimeError("Arch PKGBUILD is missing pkgver.")
    if tag_match is None:
        raise RuntimeError("Arch PKGBUILD is missing _release_tag.")

    _require(
        pkgver_match.group(1) == release.arch_version,
        f"Arch pkgver {pkgver_match.group(1)!r} does not match {release.arch_version!r}.",
    )
    _require(
        tag_match.group(1) == release.tag,
        f"Arch release tag {tag_match.group(1)!r} does not match {release.tag!r}.",
    )

    workflow = (root / ".github/workflows/release.yml").read_text(encoding="utf-8")
    for marker, message in (
        ("LDAI_UPDATE_INFORMATION", "AppImage update information is not configured."),
        ("gh-releases-zsync|", "AppImages must use GitHub Releases zsync update metadata."),
        ("LDAI_OUTPUT=", "AppImage output names must be fixed before zsync generation."),
        (".AppImage.zsync", "The matching AppImage .zsync sidecar is not published."),
        ("readelf -p .upd_info", "The AppImage update metadata is not verified during release builds."),
    ):
        _require(marker in workflow, message)

    themes = validate_theme_directory(root / "themes")
    _require(tuple(themes) == REQUIRED_THEMES, "Unexpected built-in theme list.")

    return [
        f"Cargo version: {version}",
        f"Cargo.lock version: {locked[0]['version']}",
        f"Platform package versions: synchronized for {release.tag}",
        f"Built-in themes: {', '.join(themes)}",
    ]


def main() -> int:
    try:
        checks = validate()
    except (OSError, RuntimeError, ValueError, tomllib.TOMLDecodeError, plistlib.InvalidFileException) as error:
        print(f"::error::{error}", file=sys.stderr)
        return 1
    for check in checks:
        print(f"OK: {check}")
    print("Packaging metadata validation passed.")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
