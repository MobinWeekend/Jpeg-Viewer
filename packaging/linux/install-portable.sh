#!/bin/sh
set -eu

SOURCE_DIR="$(CDPATH= cd -- "$(dirname -- "$0")" && pwd)"
DATA_HOME="${XDG_DATA_HOME:-$HOME/.local/share}"
APP_DIR="$HOME/.local/opt/jpeg-viewer"
APPLICATIONS_DIR="$DATA_HOME/applications"
ICON_DIR="$DATA_HOME/icons/hicolor/512x512/apps"
MIME_PACKAGES_DIR="$DATA_HOME/mime/packages"
DESKTOP_ID="com.jpegviewer.JpegViewer"
STAGE_SUFFIX="$$"
EXE_STAGE="$APP_DIR/.jpeg_viewer-stage-$STAGE_SUFFIX"
THEMES_STAGE="$APP_DIR/.themes-stage-$STAGE_SUFFIX"
EXE_BACKUP="$APP_DIR/.jpeg_viewer-backup-$STAGE_SUFFIX"
THEMES_BACKUP="$APP_DIR/.themes-backup-$STAGE_SUFFIX"

cleanup_staging() {
    rm -f -- "$EXE_STAGE"
    rm -rf -- "$THEMES_STAGE"
}
trap cleanup_staging EXIT HUP INT TERM

for required in jpeg_viewer icon.png com.jpegviewer.JpegViewer.desktop jpeg-viewer-queue.xml; do
    if [ ! -s "$SOURCE_DIR/$required" ]; then
        printf 'Required portable package file is missing: %s\n' "$required" >&2
        exit 1
    fi
done

if [ ! -d "$SOURCE_DIR/filetype-icons" ]; then
    printf 'Required file-type icons are missing: %s\n' "$SOURCE_DIR/filetype-icons" >&2
    exit 1
fi

for theme in jpeg-viewer cosmic gnome win98; do
    if [ ! -s "$SOURCE_DIR/themes/$theme/theme.toml" ]; then
        printf 'Required bundled theme definition is missing: %s\n' "$SOURCE_DIR/themes/$theme/theme.toml" >&2
        exit 1
    fi
done

mkdir -p "$APP_DIR" "$APPLICATIONS_DIR" "$ICON_DIR" "$MIME_PACKAGES_DIR"
install -m 755 "$SOURCE_DIR/jpeg_viewer" "$EXE_STAGE"
cp -a -- "$SOURCE_DIR/themes" "$THEMES_STAGE"

# Replace the executable and bundled themes as one recoverable operation. This
# also makes the same installer safe for portable auto-updates.
HAD_EXE=0
HAD_THEMES=0
if [ -e "$APP_DIR/jpeg_viewer" ]; then
    mv -- "$APP_DIR/jpeg_viewer" "$EXE_BACKUP"
    HAD_EXE=1
fi
if [ -e "$APP_DIR/themes" ]; then
    if ! mv -- "$APP_DIR/themes" "$THEMES_BACKUP"; then
        if [ "$HAD_EXE" -eq 1 ]; then mv -- "$EXE_BACKUP" "$APP_DIR/jpeg_viewer"; fi
        exit 1
    fi
    HAD_THEMES=1
fi

if ! mv -- "$THEMES_STAGE" "$APP_DIR/themes"; then
    if [ "$HAD_THEMES" -eq 1 ]; then mv -- "$THEMES_BACKUP" "$APP_DIR/themes"; fi
    if [ "$HAD_EXE" -eq 1 ]; then mv -- "$EXE_BACKUP" "$APP_DIR/jpeg_viewer"; fi
    exit 1
fi
if ! mv -- "$EXE_STAGE" "$APP_DIR/jpeg_viewer"; then
    rm -rf -- "$APP_DIR/themes"
    if [ "$HAD_THEMES" -eq 1 ]; then mv -- "$THEMES_BACKUP" "$APP_DIR/themes"; fi
    if [ "$HAD_EXE" -eq 1 ]; then mv -- "$EXE_BACKUP" "$APP_DIR/jpeg_viewer"; fi
    exit 1
fi
rm -f -- "$EXE_BACKUP"
rm -rf -- "$THEMES_BACKUP"

trap - EXIT HUP INT TERM
cleanup_staging
install -m 644 "$SOURCE_DIR/icon.png" "$ICON_DIR/$DESKTOP_ID.png"
install -m 644 "$SOURCE_DIR/jpeg-viewer-queue.xml" "$MIME_PACKAGES_DIR/jpeg-viewer-queue.xml"
mkdir -p "$DATA_HOME/icons/hicolor"
cp -R "$SOURCE_DIR/filetype-icons/." "$DATA_HOME/icons/hicolor/"

# Preserve the package's MIME declarations while replacing only the executable
# and icon locations with absolute paths for this user's installation.
awk -v exe="$APP_DIR/jpeg_viewer" -v icon="$DESKTOP_ID" '
    /^Exec=/ { printf "Exec=\"%s\" %%F\n", exe; next }
    /^TryExec=/ { next }
    /^Icon=/ { printf "Icon=%s\n", icon; next }
    { print }
' "$SOURCE_DIR/com.jpegviewer.JpegViewer.desktop" > "$APPLICATIONS_DIR/$DESKTOP_ID.desktop"
chmod 644 "$APPLICATIONS_DIR/$DESKTOP_ID.desktop"

if command -v update-mime-database >/dev/null 2>&1; then
    update-mime-database "$DATA_HOME/mime" >/dev/null 2>&1 || true
fi
if command -v update-desktop-database >/dev/null 2>&1; then
    update-desktop-database "$APPLICATIONS_DIR" >/dev/null 2>&1 || true
fi
if command -v gtk-update-icon-cache >/dev/null 2>&1; then
    gtk-update-icon-cache -q -t -f "$DATA_HOME/icons/hicolor" >/dev/null 2>&1 || true
fi

printf 'JPEG Viewer installed for the current user.\n'
printf 'Application: %s\n' "$APP_DIR/jpeg_viewer"
printf 'Uninstall:   %s/uninstall.sh\n' "$SOURCE_DIR"
printf 'Your user settings are stored separately and are not changed.\n'
