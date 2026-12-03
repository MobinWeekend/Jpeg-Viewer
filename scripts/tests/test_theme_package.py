from __future__ import annotations

import sys
import tarfile
import tempfile
import unittest
import zipfile
from pathlib import Path

SCRIPTS = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(SCRIPTS))

from theme_package import (  # noqa: E402
    REQUIRED_THEMES,
    ThemePackageError,
    stage_themes,
    validate_theme_directory,
    verify_archive,
    verify_directory,
)


class ThemePackageTests(unittest.TestCase):
    def test_repository_themes_are_valid(self) -> None:
        root = SCRIPTS.parent / "themes"
        self.assertEqual(validate_theme_directory(root), list(REQUIRED_THEMES))

    def test_stage_and_verify_directory(self) -> None:
        source = SCRIPTS.parent / "themes"
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            destination = root / "share/jpeg-viewer/themes"
            stage_themes(destination, source)
            verify_directory(root, "share/jpeg-viewer/themes")

    def test_verify_archive(self) -> None:
        source = SCRIPTS.parent / "themes"
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            archive_path = root / "themes.zip"
            with zipfile.ZipFile(archive_path, "w") as archive:
                for theme_id in REQUIRED_THEMES:
                    archive.write(
                        source / theme_id / "theme.toml",
                        f"JPEG-Viewer/themes/{theme_id}/theme.toml",
                    )
            verify_archive(archive_path, "JPEG-Viewer/themes")

    def test_verify_tar_archive(self) -> None:
        source = SCRIPTS.parent / "themes"
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            archive_path = root / "themes.tar.gz"
            with tarfile.open(archive_path, "w:gz") as archive:
                for theme_id in REQUIRED_THEMES:
                    archive.add(
                        source / theme_id / "theme.toml",
                        arcname=f"JPEG Viewer.app/Contents/Resources/themes/{theme_id}/theme.toml",
                    )
            verify_archive(archive_path, "JPEG Viewer.app/Contents/Resources/themes")

    def test_reject_incomplete_theme_set(self) -> None:
        with tempfile.TemporaryDirectory() as temporary:
            with self.assertRaises(ThemePackageError):
                validate_theme_directory(Path(temporary))


if __name__ == "__main__":
    unittest.main()
