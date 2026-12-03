from __future__ import annotations

import sys
import tempfile
import tarfile
import unittest
import zipfile
from pathlib import Path

SCRIPTS = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(SCRIPTS))

from theme_package import stage, verify_archive, verify_directory  # noqa: E402

THEME_IDS = ("jpeg-viewer", "cosmic", "gnome", "win98")


def make_theme_source(root: Path) -> Path:
    themes = root / "themes"
    for theme_id in THEME_IDS:
        assets = themes / theme_id / "assets"
        assets.mkdir(parents=True)
        (themes / theme_id / "theme.toml").write_text(
            f'[theme]\nid = "{theme_id}"\nname = "{theme_id}"\n',
            encoding="utf-8",
        )
        (assets / "preview.bin").write_bytes(f"asset:{theme_id}".encode())
    return themes


class ThemePackageTests(unittest.TestCase):
    def test_stage_and_verify_preserves_nested_assets(self) -> None:
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp)
            source = make_theme_source(root / "source")
            destination = root / "package" / "themes"
            stage(destination, source=source)
            verify_directory(destination.parent, "themes", source=source)
            self.assertEqual(
                (destination / "cosmic" / "assets" / "preview.bin").read_bytes(),
                b"asset:cosmic",
            )

    def test_zip_archive_verification(self) -> None:
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp)
            source = make_theme_source(root / "source")
            stage(root / "package" / "themes", source=source)
            archive_path = root / "portable.zip"
            with zipfile.ZipFile(archive_path, "w", zipfile.ZIP_DEFLATED) as archive:
                for path in sorted((root / "package" / "themes").rglob("*")):
                    if path.is_file():
                        archive.write(path, path.relative_to(root / "package").as_posix())
            verify_archive(archive_path, "themes", source=source)

    def test_tar_archive_verification(self) -> None:
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp)
            source = make_theme_source(root / "source")
            stage(root / "package" / "themes", source=source)
            archive_path = root / "portable.tar.gz"
            with tarfile.open(archive_path, "w:gz") as archive:
                archive.add(root / "package" / "themes", arcname="JPEG-Viewer/themes")
            verify_archive(archive_path, "JPEG-Viewer/themes", source=source)

    def test_missing_theme_asset_is_rejected(self) -> None:
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp)
            source = make_theme_source(root / "source")
            destination = root / "package" / "themes"
            stage(destination, source=source)
            (destination / "win98" / "assets" / "preview.bin").unlink()
            with self.assertRaisesRegex(RuntimeError, "missing theme files"):
                verify_directory(destination.parent, "themes", source=source)

    def test_unexpected_top_level_file_is_rejected(self) -> None:
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp)
            source = make_theme_source(root / "source")
            (source / "README.txt").write_text("not a theme directory", encoding="utf-8")
            with self.assertRaisesRegex(RuntimeError, "unexpected non-directory"):
                stage(root / "package" / "themes", source=source)

    def test_modified_theme_definition_is_rejected(self) -> None:
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp)
            source = make_theme_source(root / "source")
            destination = root / "package" / "themes"
            stage(destination, source=source)
            (destination / "gnome" / "theme.toml").write_text(
                '[theme]\nid = "not-gnome"\n', encoding="utf-8"
            )
            with self.assertRaisesRegex(RuntimeError, "ID mismatch"):
                verify_directory(destination.parent, "themes", source=source)


if __name__ == "__main__":
    unittest.main()
