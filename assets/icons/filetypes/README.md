# File-type icons

The label tag grows as the icon shrinks. Per format:

- `<name>.svg`: the full design, used above 64 px.
- `<name>-small.svg`: the large-label design, used at 40, 48 and 64 px.
- `<name>-128.svg`: medium design with a slightly larger label.
- `<name>-16.svg`, `-20`, `-22`, `-24`, `-32`: pixel-fitted small sizes.
- `<name>.png`: 1024 px preview of the full design.

Edit them, then run `python scripts/file_icons.py` and commit the SVGs together
with `packaging/icons/filetypes/`. The script needs Pillow (`pip install pillow`)
and Inkscape or rsvg-convert. Set `INKSCAPE` if Inkscape is not found.

Labels are stored as paths, so no font is needed to render them.
