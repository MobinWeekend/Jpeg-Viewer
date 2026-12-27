import plistlib
import re
import sys
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "scripts"))

from file_icons import LINUX_SIZES, SIZED, TYPES, linux_icon_name  # noqa: E402

ICONS = ROOT / "packaging/icons/filetypes"


def read(relative):
    return (ROOT / relative).read_text(encoding="utf-8")


class FileIconTests(unittest.TestCase):
    def test_every_type_has_all_icon_files(self):
        for key in TYPES:
            for suffix in ("", "-small", *(f"-{size}" for size in SIZED)):
                self.assertTrue((ROOT / f"assets/icons/filetypes/{key}{suffix}.svg").is_file(), key)
            self.assertTrue((ICONS / f"windows/{key}.ico").is_file(), key)
            self.assertTrue((ICONS / f"macos/{key}.icns").is_file(), key)
            for size in LINUX_SIZES:
                name = f"linux/hicolor/{size}x{size}/mimetypes/{linux_icon_name(key)}.png"
                self.assertTrue((ICONS / name).is_file(), name)

    def test_every_supported_extension_has_an_icon_type(self):
        source = read("src/imaging/core.rs")
        block = source[source.index("fn extensions(self)"):source.index("fn preferred_extension")]
        supported = set(re.findall(r'"([a-z0-9]+)"', block))
        covered = {ext for exts in TYPES.values() for ext in exts}
        self.assertEqual(set(), supported - covered)

    def test_windows_registration_matches_resource_ids(self):
        installer = read("packaging/windows/installer.iss")
        build = read("build.rs")
        block = build[build.index("for (index, name) in ["):build.index(".iter()", build.index("for (index, name) in ["))]
        self.assertEqual(list(TYPES), re.findall(r'"([a-z0-9]+)"', block))
        for index, (key, extensions) in enumerate(TYPES.items()):
            self.assertIn(
                f'JPEGViewer.{key}\\DefaultIcon"; ValueType: string; ValueName: ""; '
                f'ValueData: "{{app}}\\jpeg_viewer.exe,-{101 + index}"',
                installer,
            )
            for ext in extensions:
                self.assertIn(f'ValueName: ".{ext}"; ValueData: "JPEGViewer.{key}"', installer)

    def test_macos_document_types_name_existing_icons(self):
        with (ROOT / "packaging/macos/Info.plist").open("rb") as handle:
            plist = plistlib.load(handle)
        names = {d["CFBundleTypeIconFile"] for d in plist["CFBundleDocumentTypes"]
                 if "CFBundleTypeIconFile" in d}
        self.assertEqual({f"{key}.icns" for key in TYPES}, names)

    def test_runtime_table_matches_the_icon_types(self):
        source = read("src/platform/file_icons.rs")
        self.assertEqual(list(TYPES), re.findall(r'key: "([a-z0-9]+)"', source))

    def test_packaged_mime_file_does_not_force_icons(self):
        self.assertNotIn("<icon ", read("packaging/linux/jpeg-viewer-queue.xml"))


if __name__ == "__main__":
    unittest.main()
