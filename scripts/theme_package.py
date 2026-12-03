#!/usr/bin/env python3
"""Stage and verify the bundled external themes in release packages.

The app has embedded TOML definitions as a last-resort fallback, but installed
packages must also ship the complete theme directories so relative assets remain
available and the on-disk themes can be updated with the application.
"""
from __future__ import annotations

import argparse
import shutil
import stat
import sys
import tarfile
import tomllib
import zipfile
from pathlib import Path, PurePosixPath

ROOT = Path(__file__).resolve().parents[1]
SOURCE_THEMES = ROOT / "themes"
THEME_IDS = ("jpeg-viewer", "cosmic", "gnome", "win98")


def require(condition: bool, message: str) -> None:
    if not condition:
        raise RuntimeError(message)


def _checked_relative(value: str, label: str) -> str:
    normalized = value.replace("\\", "/")
    path = PurePosixPath(normalized)
    require(not path.is_absolute(), f"{label} contains an absolute path: {value!r}")
    require(".." not in path.parts, f"{label} contains path traversal: {value!r}")
    require("." not in path.parts, f"{label} contains a dot path component: {value!r}")
    return path.as_posix().rstrip("/")


def _scan_directory(root: Path) -> dict[str, bytes]:
    require(root.is_dir() and not root.is_symlink(), f"Theme directory is missing or is a symlink: {root}")
    files: dict[str, bytes] = {}
    for theme_id in THEME_IDS:
        theme_dir = root / theme_id
        require(theme_dir.is_dir() and not theme_dir.is_symlink(), f"Bundled theme directory missing: {theme_id}")
        for path in sorted(theme_dir.rglob("*")):
            require(not path.is_symlink(), f"Theme package must not contain symlinks: {path}")
            if not path.is_file():
                continue
            relative = path.relative_to(root).as_posix()
            _checked_relative(relative, "Theme source path")
            files[relative] = path.read_bytes()
        manifest = theme_dir / "theme.toml"
        require(manifest.is_file(), f"Bundled theme definition missing: {manifest}")
        try:
            parsed = tomllib.loads(manifest.read_text(encoding="utf-8"))
        except (OSError, UnicodeDecodeError, tomllib.TOMLDecodeError) as error:
            raise RuntimeError(f"Bundled theme TOML is invalid ({theme_id}): {error}") from error
        metadata = parsed.get("theme")
        require(isinstance(metadata, dict), f"Bundled theme {theme_id} has no [theme] metadata table")
        require(metadata.get("id") == theme_id,
                f"Bundled theme ID mismatch: directory={theme_id!r}, TOML={metadata.get('id')!r}")
    children = list(root.iterdir())
    for child in children:
        require(not child.is_symlink(), f"Theme root must not contain symlinks: {child}")
        require(child.is_dir(), f"Theme root contains an unexpected non-directory entry: {child.name}")
    actual_ids = sorted(path.name for path in children)
    require(actual_ids == sorted(THEME_IDS),
            f"Bundled theme directory set differs: expected {sorted(THEME_IDS)}, got {actual_ids}")
    return files


def stage(destination: Path, source: Path = SOURCE_THEMES) -> int:
    expected = _scan_directory(source)
    destination = destination.expanduser().absolute()
    require(destination != source.absolute(), "Destination cannot be the source themes directory")
    require(not destination.is_symlink(), f"Refusing to stage themes through a symlink: {destination}")
    if destination.exists():
        require(destination.is_dir(), f"Theme destination is not a directory: {destination}")
        require(not any(destination.iterdir()), f"Theme destination is not empty: {destination}")
        destination.rmdir()
    destination.parent.mkdir(parents=True, exist_ok=True)
    destination.mkdir()
    try:
        for theme_id in THEME_IDS:
            shutil.copytree(source / theme_id, destination / theme_id, symlinks=False)
        actual = _scan_directory(destination)
        _compare_files(actual, expected, f"Staged themes {destination}")
    except Exception:
        shutil.rmtree(destination, ignore_errors=True)
        raise
    print(f"Staged {len(THEME_IDS)} bundled themes ({len(expected)} files) at {destination}")
    return 0


def _compare_files(actual: dict[str, bytes], expected: dict[str, bytes], label: str) -> None:
    missing = sorted(expected.keys() - actual.keys())
    extra = sorted(actual.keys() - expected.keys())
    require(not missing, f"{label} is missing theme files: {', '.join(missing)}")
    require(not extra, f"{label} contains unexpected theme files: {', '.join(extra)}")
    different = sorted(name for name in expected if actual[name] != expected[name])
    require(not different, f"{label} theme files differ from source: {', '.join(different)}")


def verify_directory(root: Path, themes_path: str = "themes", source: Path = SOURCE_THEMES) -> int:
    relative = _checked_relative(themes_path, "Package theme path")
    package_root = root.expanduser().resolve()
    theme_root = package_root.joinpath(*PurePosixPath(relative).parts)
    expected = _scan_directory(source)
    actual = _scan_directory(theme_root)
    _compare_files(actual, expected, f"Package directory {theme_root}")
    print(f"Verified {len(THEME_IDS)} bundled themes ({len(actual)} files) in {theme_root}")
    return 0


def _archive_files_zip(archive_path: Path, prefix: str) -> dict[str, bytes]:
    files: dict[str, bytes] = {}
    base = prefix.rstrip("/") + "/"
    with zipfile.ZipFile(archive_path) as archive:
        for member in archive.infolist():
            name = member.filename.replace("\\", "/")
            if not name.startswith(base) or member.is_dir():
                continue
            relative = _checked_relative(name[len(base):], "ZIP theme member")
            mode = (member.external_attr >> 16) & 0o170000
            require(mode != stat.S_IFLNK, f"ZIP theme asset is a symlink: {name}")
            require(relative not in files, f"ZIP contains duplicate theme path: {relative}")
            with archive.open(member, "r") as stream:
                files[relative] = stream.read()
    return files


def _archive_files_tar(archive_path: Path, prefix: str) -> dict[str, bytes]:
    files: dict[str, bytes] = {}
    base = prefix.rstrip("/") + "/"
    with tarfile.open(archive_path, mode="r:*") as archive:
        for member in archive.getmembers():
            name = member.name.replace("\\", "/")
            if not name.startswith(base) or member.isdir():
                continue
            require(member.isfile(), f"TAR theme asset is not a regular file: {name}")
            relative = _checked_relative(name[len(base):], "TAR theme member")
            require(relative not in files, f"TAR contains duplicate theme path: {relative}")
            stream = archive.extractfile(member)
            require(stream is not None, f"Could not read TAR theme member: {name}")
            with stream:
                files[relative] = stream.read()
    return files


def verify_archive(archive_path: Path, themes_prefix: str, source: Path = SOURCE_THEMES) -> int:
    archive_path = archive_path.expanduser().resolve()
    require(archive_path.is_file(), f"Package archive does not exist: {archive_path}")
    prefix = _checked_relative(themes_prefix, "Archive theme prefix")
    expected = _scan_directory(source)
    if zipfile.is_zipfile(archive_path):
        actual = _archive_files_zip(archive_path, prefix)
    elif tarfile.is_tarfile(archive_path):
        actual = _archive_files_tar(archive_path, prefix)
    else:
        raise RuntimeError(f"Unsupported archive format for theme verification: {archive_path.name}")
    _compare_files(actual, expected, f"Package archive {archive_path} at {prefix}")
    print(f"Verified {len(THEME_IDS)} bundled themes ({len(actual)} files) in {archive_path}")
    return 0


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    subparsers = parser.add_subparsers(dest="command", required=True)

    stage_parser = subparsers.add_parser("stage", help="Copy all bundled theme directories to a package staging path")
    stage_parser.add_argument("destination", type=Path, help="Dedicated destination directory for the themes tree")

    directory_parser = subparsers.add_parser("verify-directory", help="Verify themes inside an extracted package root")
    directory_parser.add_argument("root", type=Path, help="Extracted package root")
    directory_parser.add_argument("--themes-path", default="themes", help="Theme directory relative to package root")

    archive_parser = subparsers.add_parser("verify-archive", help="Verify themes inside a ZIP or TAR archive")
    archive_parser.add_argument("archive", type=Path)
    archive_parser.add_argument("--themes-prefix", required=True, help="Theme directory prefix inside the archive")

    args = parser.parse_args()
    if args.command == "stage":
        return stage(args.destination)
    if args.command == "verify-directory":
        return verify_directory(args.root, args.themes_path)
    return verify_archive(args.archive, args.themes_prefix)


if __name__ == "__main__":
    try:
        raise SystemExit(main())
    except (RuntimeError, OSError, ValueError, zipfile.BadZipFile, tarfile.TarError) as exc:
        print(f"Theme package validation failed: {exc}", file=sys.stderr)
        raise SystemExit(1)
