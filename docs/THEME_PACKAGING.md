# External theme packaging and installation

This document describes how the four bundled external theme definitions are carried through release artifacts and where the installed application discovers them.

## Bundled source set

The release source currently contains exactly four built-in theme directories:

- `themes/jpeg-viewer/`
- `themes/cosmic/`
- `themes/gnome/`
- `themes/win98/`

Each currently contains a `theme.toml`; there are no standalone theme asset files in the current tree. The packaging implementation is recursive, so future previews, fonts, icons, or textures placed below one of these directories are copied and verified too.

`scripts/theme_package.py` is the common staging/verification helper. Before staging, it parses every `theme.toml`, checks that its `[theme].id` matches its directory, rejects symlinks and unexpected root entries, and inventories every regular file. The package verifier compares the complete path-and-byte set against the source themes. ZIP and TAR archive verification also rejects traversal paths, duplicate members, and non-regular TAR theme members.

The package helper is intentionally strict about the bundled source set. Adding or removing a bundled theme requires updating `THEME_IDS` in the helper and the corresponding release/package checks. User-installed themes are not subject to this built-in allowlist.

## Installed lookup locations

`ThemeSearchRoots::for_current_installation()` searches user locations first, then installation locations. Earlier roots win when IDs collide, allowing user-installed themes to override bundled IDs.

| Distribution | Bundled theme location | How it is staged / discovered |
|---|---|---|
| Windows per-user setup | `{app}/themes` (normally `%LOCALAPPDATA%\Programs\JPEG Viewer\themes`) | Inno Setup recursively copies `themes/`; executable-adjacent discovery finds it. CI silently installs each built installer and byte-verifies the installed theme tree. |
| Windows portable ZIP | `themes/` beside `jpeg_viewer.exe` | Release job stages and verifies the ZIP. The portable updater now downloads this ZIP and replaces the executable and theme directory together with rollback backups. |
| Linux portable TAR.GZ | `JPEG-Viewer/themes/` in the archive; installed at `~/.local/opt/jpeg-viewer/themes` | The portable installer stages the executable and themes, checks all four definitions are present, and replaces both with rollback on a failed rename. The updater runs this same installer. |
| Debian package | `/usr/share/jpeg-viewer/themes` | CI injects the themes into the `.deb`, rebuilds it, then extracts and byte-verifies the rebuilt package. Lookup from `/usr/bin/jpeg_viewer` reaches this path through `../share/jpeg-viewer/themes`. |
| Fedora/RPM | `/usr/share/jpeg-viewer/themes` | FPM stages the tree; CI extracts the produced RPM with `rpm2cpio` and verifies every file. |
| Arch package | `/usr/share/jpeg-viewer/themes` | `PKGBUILD` stages and verifies the tree; CI extracts the final `.pkg.tar.zst` and verifies every file. |
| AppImage | `usr/share/jpeg-viewer/themes` inside the AppImage filesystem | The AppDir build stages the tree; CI extracts the generated AppImage and byte-verifies its filesystem. |
| Flatpak | `/app/share/jpeg-viewer/themes` | The manifest copies the tree below `/app/share`; CI verifies the builder export and installs the generated bundle to verify its installed contents. |
| macOS app ZIP / DMG | `JPEG Viewer.app/Contents/Resources/themes` | Themes are staged in the app's Resources directory; CI verifies the ZIP and mounts/verifies the DMG. |

A standalone Windows executable artifact does not include an adjacent theme folder. The application embeds the four theme definitions from the same source TOML files as a fallback, while user-installed themes remain available from the user data/configuration roots. Portable ZIPs and installed packages include the external directories so file editing and future relative assets work after installation.

## Updates and user themes

- Windows setup updates install through Inno Setup and include the complete `themes/` tree.
- Windows portable updates fetch `JPEG-Viewer-Portable-{architecture}.zip`, wait for the running viewer to exit, verify all four non-empty bundled theme manifests before changing the installation, stage the executable and themes, back up the previous pair, and restore the backups if either replacement fails.
- Linux portable updates extract the release TAR.GZ and invoke its `install.sh`, so executable and theme replacement follow the same staging/rollback code as a manual install.
- macOS updates replace the complete `.app` bundle. AppImage updates replace the complete AppImage. Debian, RPM, Arch, and Flatpak updates install the complete package/bundle.
- User-installed themes live in the platform user data/configuration directories, not beside the executable or in system package directories. Replacing bundled themes therefore does not overwrite user themes.

## Release validation

`python3 scripts/validate_packaging.py` checks the source theme inventory, TOML metadata, package manifests, installed lookup paths, and required release-workflow staging/verification calls. `scripts/tests/test_theme_packaging.py` tests recursive staging, ZIP/TAR verification, missing files, changed IDs, and unexpected root entries. `scripts/tests/test_portable_installer.py` exercises a successful portable installation, rejects incomplete sources before replacement, and injects failures at both the theme-directory and final executable rename steps to verify that the old executable and themes are restored and temporary staging/backup directories are removed.

The release workflow performs package-level checks on each platform runner. These checks are not a substitute for completing native Rust compilation, interactive UI testing, or real-world installation/update testing on each supported OS and architecture. Stage 12 remains partial until those CI jobs have run and passed.
