# File-type icons

One PNG per format. To change an icon:

1. Replace `<name>.png` here with your art (square, 1024x1024, transparent background).
2. Run `python scripts/file_icons.py` (needs Pillow: `pip install pillow`).
3. Commit the PNG and the regenerated `packaging/icons/filetypes/` folder.

To give one size different art (for example a simpler 16 px icon), edit the
generator, because every size is currently scaled from the single PNG.
