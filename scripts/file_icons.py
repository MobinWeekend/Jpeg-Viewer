#!/usr/bin/env python3
"""Build the per-format document icons for Windows, macOS, and Linux.

Edit assets/icons/filetypes/<key>.png (square, ideally 1024x1024), then run:

    python scripts/file_icons.py

A missing source PNG is replaced by a placeholder; existing art is never
overwritten. The generated files under packaging/icons/filetypes are committed,
so builds do not need Python imaging libraries. Requires Pillow to run.
"""

from __future__ import annotations

import shutil
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
SOURCES = ROOT / "assets/icons/filetypes"
OUTPUT = ROOT / "packaging/icons/filetypes"
APP_ID = "com.jpegviewer.JpegViewer"

# key: (placeholder label, placeholder color, extensions)
# Order matters: it fixes the Windows resource IDs (101, 102, ...). Append only.
TYPES = {
    "jpeg": ("JPEG", "#d9822b", ("jpg", "jpeg", "jpe")),
    "png": ("PNG", "#2b7bd9", ("png",)),
    "gif": ("GIF", "#8e44ad", ("gif",)),
    "bmp": ("BMP", "#607d8b", ("bmp",)),
    "webp": ("WEBP", "#2e9e5b", ("webp",)),
    "tiff": ("TIFF", "#795548", ("tif", "tiff")),
    "avif": ("AVIF", "#c0398b", ("avif",)),
    "heif": ("HEIC", "#d9443f", ("heic", "heif")),
    "jxl": ("JXL", "#00897b", ("jxl",)),
    "svg": ("SVG", "#e0a800", ("svg",)),
    "ico": ("ICO", "#3949ab", ("ico",)),
    "tga": ("TGA", "#6d8b32", ("tga",)),
    "dds": ("DDS", "#455a64", ("dds",)),
    "exr": ("EXR", "#5e35b1", ("exr",)),
    "hdr": ("HDR", "#ef6c00", ("hdr",)),
    "qoi": ("QOI", "#00838f", ("qoi",)),
    "farbfeld": ("FF", "#8d6e63", ("ff",)),
    "pnm": ("PNM", "#757575", ("pnm",)),
    "raw": ("RAW", "#263238", (
        "cr2", "cr3", "nef", "nrw", "arw", "dng", "raf", "orf", "rw2", "pef",
        "srw", "3fr", "fff", "iiq", "kdc", "mos", "mrw", "rwl", "x3f",
    )),
    "zip": ("ZIP", "#a1887f", ("zip",)),
    "7z": ("7Z", "#546e7a", ("7z",)),
    "rar": ("RAR", "#7b1f4b", ("rar",)),
    "queue": ("JVQ", "#1565c0", ("jvq",)),
}

ICO_SIZES = (16, 20, 24, 32, 40, 48, 64, 128, 256)
LINUX_SIZES = (16, 22, 24, 32, 48, 64, 128, 256, 512)


def linux_icon_name(key: str) -> str:
    # The application ID prefix is required for Flatpak to export the icon.
    return f"{APP_ID}-{key}"


def placeholder(label: str, color: str):
    from PIL import Image, ImageDraw, ImageFont

    image = Image.new("RGBA", (1024, 1024), (0, 0, 0, 0))
    draw = ImageDraw.Draw(image)
    page = [(192, 64), (640, 64), (832, 256), (832, 960), (192, 960)]
    draw.polygon(page, fill="#f5f5f5")
    draw.line(page + page[:1], fill="#777777", width=24, joint="curve")
    draw.polygon([(640, 64), (640, 256), (832, 256)], fill="#cccccc")
    draw.rounded_rectangle((96, 520, 928, 840), radius=48, fill=color)
    size = 230
    while True:
        font = ImageFont.load_default(size=size)
        if draw.textlength(label, font=font) <= 740:
            break
        size -= 10
    draw.text((512, 680), label, font=font, fill="white", anchor="mm",
              stroke_width=6, stroke_fill="white")
    return image


def main() -> None:
    from PIL import Image

    SOURCES.mkdir(parents=True, exist_ok=True)
    shutil.rmtree(OUTPUT, ignore_errors=True)
    (OUTPUT / "windows").mkdir(parents=True)
    (OUTPUT / "macos").mkdir()
    for key, (label, color, _extensions) in TYPES.items():
        source = SOURCES / f"{key}.png"
        if not source.exists():
            placeholder(label, color).save(source, optimize=True)
        with Image.open(source) as opened:
            art = opened.convert("RGBA")
        if art.width != art.height:
            raise SystemExit(f"{source} must be square, got {art.width}x{art.height}")
        art = art.resize((1024, 1024), Image.Resampling.LANCZOS)
        art.save(OUTPUT / f"windows/{key}.ico", sizes=[(s, s) for s in ICO_SIZES])
        art.save(OUTPUT / f"macos/{key}.icns")
        for size in LINUX_SIZES:
            folder = OUTPUT / f"linux/hicolor/{size}x{size}/mimetypes"
            folder.mkdir(parents=True, exist_ok=True)
            art.resize((size, size), Image.Resampling.LANCZOS).save(
                folder / f"{linux_icon_name(key)}.png", optimize=True)
    print(f"Built {len(TYPES)} file-type icons in {OUTPUT}")


if __name__ == "__main__":
    main()
