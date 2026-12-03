#!/usr/bin/env python3
"""Stage and verify the built-in JPEG Viewer theme packages."""

from __future__ import annotations

import argparse
import shutil
import sys
import tarfile
import tempfile
import tomllib
import zipfile
from pathlib import Path, PurePosixPath


PROJECT_ROOT = Path(__file__).resolve().parents[1]
SOURCE_THEMES = PROJECT_ROOT / "themes"
REQUIRED_THEMES = ("jpeg-viewer", "cosmic", "gnome", "win98")


class ThemePackageError(RuntimeError):
    """Raised when a staged theme set is incomplete or invalid."""


def validate_theme_directory(theme_root: Path) -> list[str]:
    """Validate the required theme folders and their theme.toml metadata."""
    missing: list[str] = []
    for theme_id in REQUIRED_THEMES:
        theme_dir = theme_root / theme_id
        manifest = theme_dir / "theme.toml"
        if not manifest.is_file():
            missing.append(f"{theme_id}/theme.toml")
            continue
        try:
            data = tomllib.loads(manifest.read_text(encoding="utf-8"))
        except (OSError, tomllib.TOMLDecodeError) as error:
            raise ThemePackageError(f"Invalid {manifest}: {error}") from error
        declared_id = data.get("theme", {}).get("id")
        if declared_id != theme_id:
            raise ThemePackageError(
                f"{manifest} declares theme.id={declared_id!r}; expected {theme_id!r}."
            )
    if missing:
        raise ThemePackageError(
            f"Theme set is incomplete under {theme_root}: " + ", ".join(missing)
        )
    return list(REQUIRED_THEMES)


def stage_themes(destination: Path, source: Path = SOURCE_THEMES) -> None:
    """Copy the four shipped themes into a package's theme directory."""
    validate_theme_directory(source)
    destination.mkdir(parents=True, exist_ok=True)
    for theme_id in REQUIRED_THEMES:
        target = destination / theme_id
        if target.exists():
            shutil.rmtree(target)
        shutil.copytree(source / theme_id, target)
    validate_theme_directory(destination)
    print(f"Staged {len(REQUIRED_THEMES)} themes in {destination}.")


def verify_directory(root: Path, themes_path: str) -> None:
    theme_root = root / Path(themes_path)
    validate_theme_directory(theme_root)
    print(f"Verified all {len(REQUIRED_THEMES)} themes in {theme_root}.")


def _archive_theme_paths(archive: Path) -> set[str]:
    if zipfile.is_zipfile(archive):
        with zipfile.ZipFile(archive) as handle:
            return {
                PurePosixPath(name.replace("\\", "/")).as_posix().rstrip("/")
                for name in handle.namelist()
            }
    try:
        with tarfile.open(archive, mode="r:*") as handle:
            return {
                PurePosixPath(member.name.replace("\\", "/")).as_posix().rstrip("/")
                for member in handle.getmembers()
            }
    except (tarfile.TarError, OSError) as error:
        raise ThemePackageError(f"Unsupported or unreadable archive {archive}: {error}") from error


def verify_archive(archive: Path, themes_prefix: str) -> None:
    prefix = PurePosixPath(themes_prefix.replace("\\", "/")).as_posix().strip("/")
    entries = _archive_theme_paths(archive)
    missing = [
        f"{prefix + '/' if prefix else ''}{theme_id}/theme.toml"
        for theme_id in REQUIRED_THEMES
        if f"{prefix + '/' if prefix else ''}{theme_id}/theme.toml" not in entries
    ]
    if missing:
        raise ThemePackageError(
            f"Archive {archive} is missing required theme files: " + ", ".join(missing)
        )

    # Inspect the actual manifest bytes instead of only trusting archive names.
    with tempfile.TemporaryDirectory(prefix="jpeg-viewer-themes-") as temp_dir:
        destination = Path(temp_dir)
        if zipfile.is_zipfile(archive):
            with zipfile.ZipFile(archive) as handle:
                for theme_id in REQUIRED_THEMES:
                    member = f"{prefix + '/' if prefix else ''}{theme_id}/theme.toml"
                    target = destination / theme_id / "theme.toml"
                    target.parent.mkdir(parents=True, exist_ok=True)
                    target.write_bytes(handle.read(member))
        else:
            with tarfile.open(archive, mode="r:*") as handle:
                for theme_id in REQUIRED_THEMES:
                    member = f"{prefix + '/' if prefix else ''}{theme_id}/theme.toml"
                    info = handle.getmember(member)
                    extracted = handle.extractfile(info)
                    if extracted is None:
                        raise ThemePackageError(f"Archive entry is not a file: {member}")
                    target = destination / theme_id / "theme.toml"
                    target.parent.mkdir(parents=True, exist_ok=True)
                    target.write_bytes(extracted.read())
        validate_theme_directory(destination)

    print(f"Verified all {len(REQUIRED_THEMES)} themes in archive {archive}.")


def build_parser() -> argparse.ArgumentParser:
    parser = argparse.ArgumentParser(description=__doc__)
    commands = parser.add_subparsers(dest="command", required=True)

    stage_parser = commands.add_parser("stage", help="Copy built-in themes into a package directory")
    stage_parser.add_argument("destination", type=Path)

    directory_parser = commands.add_parser("verify-directory", help="Verify themes in a directory tree")
    directory_parser.add_argument("root", type=Path)
    directory_parser.add_argument("--themes-path", required=True)

    archive_parser = commands.add_parser("verify-archive", help="Verify themes inside ZIP/TAR archives")
    archive_parser.add_argument("archive", type=Path)
    archive_parser.add_argument("--themes-prefix", default="")
    return parser


def main(argv: list[str] | None = None) -> int:
    args = build_parser().parse_args(argv)
    try:
        if args.command == "stage":
            stage_themes(args.destination)
        elif args.command == "verify-directory":
            verify_directory(args.root, args.themes_path)
        elif args.command == "verify-archive":
            verify_archive(args.archive, args.themes_prefix)
    except (OSError, ThemePackageError, KeyError, tarfile.TarError, zipfile.BadZipFile) as error:
        print(f"::error::{error}", file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
