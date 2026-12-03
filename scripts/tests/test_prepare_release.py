from __future__ import annotations

import sys
import tempfile
import tomllib
import unittest
from pathlib import Path

SCRIPTS = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(SCRIPTS))

from prepare_release import ReleaseVersionError, parse_release_tag, prepare_release  # noqa: E402


class ParseReleaseTagTests(unittest.TestCase):
    def test_release_tag_with_v_prefix(self) -> None:
        release = parse_release_tag("v1.2.3")
        self.assertEqual(release.version, "1.2.3")
        self.assertEqual(release.tag, "v1.2.3")
        self.assertFalse(release.is_prerelease)
        self.assertEqual(release.file_version, "1.2.3.0")

    def test_prerelease_and_build_metadata(self) -> None:
        release = parse_release_tag("1.2.3-rc.1+build-5")
        self.assertTrue(release.is_prerelease)
        self.assertEqual(release.deb_version, "1.2.3~rc.1+build-5")
        self.assertEqual(release.rpm_version, "1.2.3~rc.1+build-5")
        self.assertEqual(release.arch_version, "1.2.3.rc.1+build.5")

    def test_rejects_non_semver_tags(self) -> None:
        for tag in ("", "release-1.2.3", "v1.02.3", "1.2", "1.2.3-01"):
            with self.subTest(tag=tag), self.assertRaises(ReleaseVersionError):
                parse_release_tag(tag)

    def test_rejects_windows_version_overflow(self) -> None:
        with self.assertRaises(ReleaseVersionError):
            parse_release_tag("65536.0.0")


class PrepareReleaseIntegrationTests(unittest.TestCase):
    def _create_project(self, root: Path) -> None:
        (root / "packaging/arch").mkdir(parents=True)
        (root / "packaging/macos").mkdir(parents=True)
        (root / "Cargo.toml").write_text(
            '[package]\nname = "jpeg_viewer"\nversion = "0.1.0"\n', encoding="utf-8"
        )
        (root / "Cargo.lock").write_text(
            'version = 4\n\n[[package]]\nname = "jpeg_viewer"\nversion = "0.1.0"\n',
            encoding="utf-8",
        )
        (root / "packaging/arch/PKGBUILD").write_text(
            'pkgname=jpeg-viewer\npkgver=0.1.0\npkgrel=1\n_release_tag="v0.1.0"\n',
            encoding="utf-8",
        )
        (root / "packaging/macos/Info.plist").write_text(
            '<key>CFBundleVersion</key>\n<string>0.1.0</string>\n'
            '<key>CFBundleShortVersionString</key>\n<string>0.1.0</string>\n',
            encoding="utf-8",
        )

    def test_synchronizes_all_version_files(self) -> None:
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            self._create_project(root)
            release = prepare_release(root, "v2.4.6-rc.2")

            manifest = tomllib.loads((root / "Cargo.toml").read_text(encoding="utf-8"))
            lock = tomllib.loads((root / "Cargo.lock").read_text(encoding="utf-8"))
            self.assertEqual(manifest["package"]["version"], "2.4.6-rc.2")
            self.assertEqual(lock["package"][0]["version"], "2.4.6-rc.2")
            self.assertIn("pkgver=2.4.6.rc.2", (root / "packaging/arch/PKGBUILD").read_text())
            self.assertIn('_release_tag="v2.4.6-rc.2"', (root / "packaging/arch/PKGBUILD").read_text())
            self.assertIn("<string>2.4.6</string>", (root / "packaging/macos/Info.plist").read_text())
            self.assertTrue(release.is_prerelease)


if __name__ == "__main__":
    unittest.main()
