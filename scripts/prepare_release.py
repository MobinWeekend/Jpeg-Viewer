#!/usr/bin/env python3
"""Synchronize Cargo and platform package metadata with a release tag."""

from __future__ import annotations

import argparse
import os
import re
import sys
import tomllib
from dataclasses import dataclass
from pathlib import Path


# Strict SemVer 2.0.0, with an optional Git-tag ``v`` prefix.
_NUM = r"(?:0|[1-9][0-9]*)"
_PRE_ID = r"(?:0|[1-9][0-9]*|[0-9A-Za-z-]*[A-Za-z-][0-9A-Za-z-]*)"
_BUILD_ID = r"[0-9A-Za-z-]+"
_SEMVER_RE = re.compile(
    rf"^(?:v)?(?P<major>{_NUM})\.(?P<minor>{_NUM})\.(?P<patch>{_NUM})"
    rf"(?:-(?P<prerelease>{_PRE_ID}(?:\.{_PRE_ID})*))?"
    rf"(?:\+(?P<build>{_BUILD_ID}(?:\.{_BUILD_ID})*))?$"
)


class ReleaseVersionError(ValueError):
    """Raised when a release tag is not a valid supported SemVer version."""


@dataclass(frozen=True)
class ReleaseVersion:
    tag: str
    version: str
    major: int
    minor: int
    patch: int
    prerelease: str | None
    build: str | None

    @property
    def is_prerelease(self) -> bool:
        return self.prerelease is not None

    @property
    def file_version(self) -> str:
        return f"{self.major}.{self.minor}.{self.patch}.0"

    @property
    def deb_version(self) -> str:
        return _distribution_version(self)

    @property
    def rpm_version(self) -> str:
        return _distribution_version(self)

    @property
    def arch_version(self) -> str:
        # makepkg's pkgver cannot contain hyphens. Preserve prerelease and build
        # identifiers while converting their separators to Arch-safe dots.
        suffix = f".{self.prerelease.replace('-', '.')}" if self.prerelease else ""
        build = f"+{self.build.replace('-', '.')}" if self.build else ""
        return f"{self.major}.{self.minor}.{self.patch}{suffix}{build}"


def _distribution_version(parsed: ReleaseVersion) -> str:
    # Debian and RPM both understand '~' as sorting before the final release.
    version = f"{parsed.major}.{parsed.minor}.{parsed.patch}"
    if parsed.prerelease:
        version += f"~{parsed.prerelease}"
    if parsed.build:
        version += f"+{parsed.build}"
    return version


def parse_release_tag(tag: str) -> ReleaseVersion:
    """Parse a v-prefixed or plain SemVer tag and return normalized metadata."""
    candidate = tag.strip()
    match = _SEMVER_RE.fullmatch(candidate)
    if not match:
        raise ReleaseVersionError(
            f"Invalid release version {tag!r}. Expected SemVer such as "
            "v1.2.3, 1.2.3-rc.1, or v1.2.3+build.5."
        )

    values = match.groupdict()
    version = candidate[1:] if candidate.startswith("v") else candidate
    parsed = ReleaseVersion(
        tag=f"v{version}",
        version=version,
        major=int(values["major"]),
        minor=int(values["minor"]),
        patch=int(values["patch"]),
        prerelease=values["prerelease"],
        build=values["build"],
    )

    # Windows PE version resources use four unsigned 16-bit integers.
    if any(part > 65535 for part in (parsed.major, parsed.minor, parsed.patch)):
        raise ReleaseVersionError(
            "The major, minor, and patch components must each be <= 65535 "
            "to fit the Windows file-version resource."
        )
    return parsed


def _replace_once(text: str, pattern: str, replacement: str, label: str) -> str:
    updated, count = re.subn(pattern, replacement, text, count=1, flags=re.MULTILINE)
    if count != 1:
        raise RuntimeError(f"Could not find exactly one {label} entry to update.")
    return updated


def _updated_project_files(root: Path, release: ReleaseVersion) -> dict[Path, str]:
    cargo_toml = root / "Cargo.toml"
    cargo_lock = root / "Cargo.lock"
    pkbuild = root / "packaging" / "arch" / "PKGBUILD"
    info_plist = root / "packaging" / "macos" / "Info.plist"
    required = (cargo_toml, cargo_lock, pkbuild, info_plist)
    missing = [str(path.relative_to(root)) for path in required if not path.is_file()]
    if missing:
        raise FileNotFoundError("Missing release metadata files: " + ", ".join(missing))

    manifest_text = cargo_toml.read_text(encoding="utf-8")
    manifest_data = tomllib.loads(manifest_text)
    package = manifest_data.get("package", {})
    if package.get("name") != "jpeg_viewer":
        raise RuntimeError("Cargo.toml [package].name must be 'jpeg_viewer'.")
    manifest_text = _replace_once(
        manifest_text,
        r'(^\[package\]\s*\n(?:(?!^\[)[\s\S])*?^version\s*=\s*")[^"]+("\s*(?:#.*)?)$',
        rf"\g<1>{release.version}\g<2>",
        "Cargo.toml [package].version",
    )

    lock_text = cargo_lock.read_text(encoding="utf-8")
    lock_data = tomllib.loads(lock_text)
    matching_packages = [
        item for item in lock_data.get("package", [])
        if item.get("name") == "jpeg_viewer"
    ]
    if len(matching_packages) != 1:
        raise RuntimeError(
            "Cargo.lock must contain exactly one package named 'jpeg_viewer'."
        )
    lock_pattern = (
        r'(^\[\[package\]\]\s*\n(?:(?!^\[\[package\]\])[\s\S])*?'
        r'^name\s*=\s*"jpeg_viewer"\s*\nversion\s*=\s*")[^"]+(")'
    )
    lock_text = _replace_once(
        lock_text,
        lock_pattern,
        rf"\g<1>{release.version}\g<2>",
        "Cargo.lock jpeg_viewer package version",
    )

    pkbuild_text = pkbuild.read_text(encoding="utf-8")
    pkbuild_text = _replace_once(
        pkbuild_text,
        r"^pkgver=.*$",
        f"pkgver={release.arch_version}",
        "Arch PKGBUILD pkgver",
    )
    pkbuild_text = _replace_once(
        pkbuild_text,
        r'^_release_tag=.*$',
        f'_release_tag="{release.tag}"',
        "Arch PKGBUILD _release_tag",
    )

    plist_text = info_plist.read_text(encoding="utf-8")
    for key in ("CFBundleVersion", "CFBundleShortVersionString"):
        plist_text = _replace_once(
            plist_text,
            rf"(<key>{re.escape(key)}</key>\s*<string>)[^<]*(</string>)",
            rf"\g<1>{release.major}.{release.minor}.{release.patch}\g<2>",
            f"macOS Info.plist {key}",
        )

    return {
        cargo_toml: manifest_text,
        cargo_lock: lock_text,
        pkbuild: pkbuild_text,
        info_plist: plist_text,
    }


def _write_github_environment(release: ReleaseVersion) -> None:
    values = {
        "JPEG_VIEWER_RELEASE_TAG": release.tag,
        "JPEG_VIEWER_VERSION": release.version,
        "JPEG_VIEWER_FILE_VERSION": release.file_version,
        "JPEG_VIEWER_DEB_VERSION": release.deb_version,
        "JPEG_VIEWER_RPM_VERSION": release.rpm_version,
        "JPEG_VIEWER_ARCH_VERSION": release.arch_version,
        "JPEG_VIEWER_IS_PRERELEASE": "true" if release.is_prerelease else "false",
    }
    env_path = os.environ.get("GITHUB_ENV")
    if env_path:
        with open(env_path, "a", encoding="utf-8", newline="\n") as handle:
            for key, value in values.items():
                handle.write(f"{key}={value}\n")

    output_path = os.environ.get("GITHUB_OUTPUT")
    if output_path:
        with open(output_path, "a", encoding="utf-8", newline="\n") as handle:
            for key, value in values.items():
                handle.write(f"{key}={value}\n")


def prepare_release(root: Path, tag: str, *, write_github_env: bool = False) -> ReleaseVersion:
    """Update all versioned release inputs under ``root``."""
    release = parse_release_tag(tag)
    updates = _updated_project_files(root, release)

    # Validate that the produced metadata remains parseable before changing files.
    tomllib.loads(updates[root / "Cargo.toml"])
    tomllib.loads(updates[root / "Cargo.lock"])

    for path, content in updates.items():
        path.write_text(content, encoding="utf-8", newline="\n")

    if write_github_env:
        _write_github_environment(release)
    return release


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("release_tag", help="SemVer release tag, with or without a leading v")
    args = parser.parse_args(argv)

    root = Path(__file__).resolve().parents[1]
    try:
        release = prepare_release(root, args.release_tag, write_github_env=True)
    except (OSError, RuntimeError, ReleaseVersionError, tomllib.TOMLDecodeError) as error:
        print(f"::error::{error}", file=sys.stderr)
        return 1

    print(f"Prepared JPEG Viewer release {release.tag}.")
    print(f"  Cargo / application version: {release.version}")
    print(f"  Debian / RPM version:        {release.deb_version}")
    print(f"  Arch package version:        {release.arch_version}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
