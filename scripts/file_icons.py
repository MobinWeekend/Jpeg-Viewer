#!/usr/bin/env python3
"""Build the per-format document icons for Windows, macOS, and Linux.

Each format has these designs in assets/icons/filetypes. The label tag grows
as the icon shrinks:

    <key>.svg         full design, used above 64 px
    <key>-small.svg   large-label design, used at 64 px and below
    <key>-<size>.svg  hand-fitted design for one size in SIZED, used instead

Edit them, then run `python scripts/file_icons.py`. It needs Pillow, plus
Inkscape or rsvg-convert to render the SVGs (set INKSCAPE to the executable if
it is not found). The generated files under packaging/icons/filetypes are
committed, so builds need none of these tools.
"""

from __future__ import annotations

import os
import shutil
import subprocess
import tempfile
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
SOURCES = ROOT / "assets/icons/filetypes"
OUTPUT = ROOT / "packaging/icons/filetypes"
APP_ID = "com.jpegviewer.JpegViewer"

# Order matters: it fixes the Windows resource IDs (101, 102, ...). Append only.
TYPES = {
    "jpeg": ("jpg", "jpeg", "jpe"),
    "png": ("png",),
    "gif": ("gif",),
    "bmp": ("bmp",),
    "webp": ("webp",),
    "tiff": ("tif", "tiff"),
    "avif": ("avif",),
    "heif": ("heic", "heif"),
    "jxl": ("jxl",),
    "svg": ("svg",),
    "ico": ("ico",),
    "tga": ("tga",),
    "dds": ("dds",),
    "exr": ("exr",),
    "hdr": ("hdr",),
    "qoi": ("qoi",),
    "farbfeld": ("ff",),
    "pnm": ("pnm",),
    "raw": ("cr2", "cr3", "nef", "nrw", "arw", "dng", "raf", "orf", "rw2", "pef", "srw", "3fr", "fff", "iiq", "kdc", "mos", "mrw", "rwl", "x3f"),
    "zip": ("zip",),
    "7z": ("7z",),
    "rar": ("rar",),
    "queue": ("jvq",),
}

ICO_SIZES = (16, 20, 24, 32, 40, 48, 64, 128, 256)
ICNS_SIZES = (32, 64, 128, 256, 512, 1024)
LINUX_SIZES = (16, 22, 24, 32, 48, 64, 128, 256, 512)
SMALL_LIMIT = 64
# Sizes with their own source; 32 px and below are drawn on the pixel grid.
SIZED = (16, 20, 22, 24, 32, 128)


def source_name(key: str, size: int) -> str:
    if size in SIZED:
        return f"{key}-{size}.svg"
    return f"{key}-small.svg" if size <= SMALL_LIMIT else f"{key}.svg"


def linux_icon_name(key: str) -> str:
    # The application ID prefix is required for Flatpak to export the icon.
    return f"{APP_ID}-{key}"


def find_renderer():
    """Return a function building the command that renders one SVG to a PNG."""
    candidates = (
        os.environ.get("INKSCAPE"),
        shutil.which("inkscape"),
        r"C:\Program Files\Inkscape\bin\inkscape.com",
        "/Applications/Inkscape.app/Contents/MacOS/inkscape",
    )
    for inkscape in candidates:
        if inkscape and Path(inkscape).is_file():
            return lambda source, target, size: [
                inkscape, str(source), "--export-type=png",
                f"--export-filename={target}", "-w", str(size), "-h", str(size),
            ]
    rsvg = shutil.which("rsvg-convert")
    if rsvg:
        return lambda source, target, size: [
            rsvg, "-w", str(size), "-h", str(size), "-o", str(target), str(source),
        ]
    raise SystemExit("Install Inkscape or rsvg-convert to render the SVG icons.")


def main() -> None:
    from PIL import Image

    command = find_renderer()
    sizes = sorted({*ICO_SIZES, *ICNS_SIZES, *LINUX_SIZES})
    needed = dict.fromkeys(source_name(key, size) for key in TYPES for size in sizes)
    missing = [name for name in needed if not (SOURCES / name).is_file()]
    if missing:
        raise SystemExit(f"Missing sources in {SOURCES}: {', '.join(missing)}")

    shutil.rmtree(OUTPUT, ignore_errors=True)
    (OUTPUT / "windows").mkdir(parents=True)
    (OUTPUT / "macos").mkdir()
    with tempfile.TemporaryDirectory() as temporary:
        for key in TYPES:
            art = {}
            for size in sizes:
                target = Path(temporary) / f"{key}-{size}.png"
                subprocess.run(command(SOURCES / source_name(key, size), target, size),
                               check=True, capture_output=True)
                with Image.open(target) as opened:
                    art[size] = opened.convert("RGBA")
            art[ICO_SIZES[-1]].save(
                OUTPUT / f"windows/{key}.ico",
                sizes=[(size, size) for size in ICO_SIZES],
                append_images=[art[size] for size in ICO_SIZES[:-1]],
            )
            art[1024].save(OUTPUT / f"macos/{key}.icns",
                           append_images=[art[size] for size in ICNS_SIZES[:-1]])
            for size in LINUX_SIZES:
                folder = OUTPUT / f"linux/hicolor/{size}x{size}/mimetypes"
                folder.mkdir(parents=True, exist_ok=True)
                art[size].save(folder / f"{linux_icon_name(key)}.png", optimize=True)
    print(f"Built {len(TYPES)} file-type icons in {OUTPUT}")


if __name__ == "__main__":
    main()
