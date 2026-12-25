# File-type icons

Two SVGs per format:

- `<name>.svg`: the full design, used above 48 px.
- `<name>-small.svg`: the large-label design, used at 48 px and below.

Edit them, then run `python scripts/file_icons.py` and commit the SVGs together
with `packaging/icons/filetypes/`. The script needs Pillow (`pip install pillow`)
and Inkscape or rsvg-convert. Set `INKSCAPE` if Inkscape is not found.

Labels are stored as paths, so no font is needed to render them.
