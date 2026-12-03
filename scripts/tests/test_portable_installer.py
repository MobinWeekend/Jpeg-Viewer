from __future__ import annotations

import os
import shutil
import subprocess
import tempfile
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
INSTALLER = ROOT / "packaging/linux/install-portable.sh"
THEME_IDS = ("jpeg-viewer", "cosmic", "gnome", "win98")


def make_portable_source(root: Path) -> Path:
    root.mkdir(parents=True)
    (root / "jpeg_viewer").write_text("new executable\n", encoding="utf-8")
    (root / "icon.png").write_bytes(b"icon")
    (root / "com.jpegviewer.JpegViewer.desktop").write_text(
        "[Desktop Entry]\nName=JPEG Viewer\nExec=jpeg_viewer\nIcon=old\nType=Application\n",
        encoding="utf-8",
    )
    (root / "jpeg-viewer-queue.xml").write_text("<mime-info/>\n", encoding="utf-8")
    for theme_id in THEME_IDS:
        theme_dir = root / "themes" / theme_id
        theme_dir.mkdir(parents=True)
        (theme_dir / "theme.toml").write_text(
            f'[theme]\nid = "{theme_id}"\n', encoding="utf-8"
        )
    shutil.copy2(INSTALLER, root / "install.sh")
    return root


@unittest.skipUnless(os.name == "posix", "portable installer integration tests require a POSIX shell")
class PortableInstallerTests(unittest.TestCase):
    def run_installer(self, source: Path, home: Path, extra_path: Path | None = None) -> subprocess.CompletedProcess[str]:
        data_home = home / ".local" / "share"
        env = os.environ.copy()
        env["HOME"] = str(home)
        env["XDG_DATA_HOME"] = str(data_home)
        if extra_path is not None:
            env["PATH"] = f"{extra_path}{os.pathsep}{env['PATH']}"
        return subprocess.run(
            ["sh", str(source / "install.sh")],
            check=False,
            capture_output=True,
            text=True,
            env=env,
        )

    def test_installs_executable_and_all_themes(self) -> None:
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp)
            source = make_portable_source(root / "source")
            home = root / "home"
            result = self.run_installer(source, home)
            self.assertEqual(result.returncode, 0, result.stderr)
            app_dir = home / ".local" / "opt" / "jpeg-viewer"
            self.assertEqual((app_dir / "jpeg_viewer").read_text(encoding="utf-8"), "new executable\n")
            self.assertTrue(os.access(app_dir / "jpeg_viewer", os.X_OK))
            for theme_id in THEME_IDS:
                self.assertTrue((app_dir / "themes" / theme_id / "theme.toml").is_file())

    def test_incomplete_source_does_not_replace_existing_install(self) -> None:
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp)
            source = make_portable_source(root / "source")
            home = root / "home"
            app_dir = home / ".local" / "opt" / "jpeg-viewer"
            app_dir.mkdir(parents=True)
            (app_dir / "jpeg_viewer").write_text("old executable\n", encoding="utf-8")
            old_theme = app_dir / "themes" / "jpeg-viewer"
            old_theme.mkdir(parents=True)
            (old_theme / "theme.toml").write_text("old theme\n", encoding="utf-8")
            (source / "themes" / "win98" / "theme.toml").unlink()

            result = self.run_installer(source, home)
            self.assertNotEqual(result.returncode, 0)
            self.assertEqual((app_dir / "jpeg_viewer").read_text(encoding="utf-8"), "old executable\n")
            self.assertEqual((old_theme / "theme.toml").read_text(encoding="utf-8"), "old theme\n")

    def test_failed_theme_swap_rolls_back_executable_and_themes(self) -> None:
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp)
            source = make_portable_source(root / "source")
            home = root / "home"
            app_dir = home / ".local" / "opt" / "jpeg-viewer"
            app_dir.mkdir(parents=True)
            (app_dir / "jpeg_viewer").write_text("old executable\n", encoding="utf-8")
            old_theme = app_dir / "themes" / "jpeg-viewer"
            old_theme.mkdir(parents=True)
            (old_theme / "theme.toml").write_text("old theme\n", encoding="utf-8")

            shim_dir = root / "shim"
            shim_dir.mkdir()
            shim = shim_dir / "mv"
            marker = root / "failed-once"
            shim.write_text(
                "#!/bin/sh\n"
                f"if [ ! -e '{marker}' ] && [ \"$1\" = '--' ] && "
                "case \"$2\" in */.themes-stage-*) true;; *) false;; esac && "
                "case \"$3\" in */themes) true;; *) false;; esac; then\n"
                f"  : > '{marker}'\n"
                "  exit 1\n"
                "fi\n"
                "exec /bin/mv \"$@\"\n",
                encoding="utf-8",
            )
            shim.chmod(0o755)

            result = self.run_installer(source, home, shim_dir)
            self.assertNotEqual(result.returncode, 0)
            self.assertTrue(marker.exists())
            self.assertEqual((app_dir / "jpeg_viewer").read_text(encoding="utf-8"), "old executable\n")
            self.assertEqual((old_theme / "theme.toml").read_text(encoding="utf-8"), "old theme\n")
            self.assertFalse(any(path.name.startswith(".themes-backup-") for path in app_dir.iterdir()))


    def test_failed_executable_swap_rolls_back_new_themes_and_old_install(self) -> None:
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp)
            source = make_portable_source(root / "source")
            home = root / "home"
            app_dir = home / ".local" / "opt" / "jpeg-viewer"
            app_dir.mkdir(parents=True)
            (app_dir / "jpeg_viewer").write_text("old executable\n", encoding="utf-8")
            old_theme = app_dir / "themes" / "jpeg-viewer"
            old_theme.mkdir(parents=True)
            (old_theme / "theme.toml").write_text("old theme\n", encoding="utf-8")

            shim_dir = root / "shim"
            shim_dir.mkdir()
            shim = shim_dir / "mv"
            marker = root / "failed-executable-once"
            shim.write_text(
                "#!/bin/sh\n"
                f"if [ ! -e '{marker}' ] && [ \"$1\" = '--' ] && "
                "case \"$2\" in */.jpeg_viewer-stage-*) true;; *) false;; esac && "
                "case \"$3\" in */jpeg_viewer) true;; *) false;; esac; then\n"
                f"  : > '{marker}'\n"
                "  exit 1\n"
                "fi\n"
                "exec /bin/mv \"$@\"\n",
                encoding="utf-8",
            )
            shim.chmod(0o755)

            result = self.run_installer(source, home, shim_dir)
            self.assertNotEqual(result.returncode, 0)
            self.assertTrue(marker.exists())
            self.assertEqual((app_dir / "jpeg_viewer").read_text(encoding="utf-8"), "old executable\n")
            self.assertEqual((old_theme / "theme.toml").read_text(encoding="utf-8"), "old theme\n")
            self.assertFalse(any(path.name.startswith(".themes-backup-") for path in app_dir.iterdir()))
            self.assertFalse(any(path.name.startswith(".jpeg_viewer-backup-") for path in app_dir.iterdir()))
            self.assertFalse(any(path.name.startswith(".themes-stage-") for path in app_dir.iterdir()))
            self.assertFalse(any(path.name.startswith(".jpeg_viewer-stage-") for path in app_dir.iterdir()))


if __name__ == "__main__":
    unittest.main()
