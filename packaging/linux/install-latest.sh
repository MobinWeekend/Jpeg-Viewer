#!/usr/bin/env bash
set -Eeuo pipefail

# Download and install the latest (or explicitly selected) JPEG Viewer release.
# Native packages are preferred when they match the detected distribution.

readonly REPOSITORY="MobinWeekend/Jpeg-Viewer"
readonly API_BASE="https://api.github.com/repos/${REPOSITORY}/releases"

RELEASE_TAG=""
ASSUME_YES=0

usage() {
  cat <<'USAGE'
Usage: install-latest.sh [--tag RELEASE_TAG] [--yes]

Options:
  --tag TAG  Install a specific published GitHub Release (default: latest stable).
  --yes      Install the recommended compatible package without prompting.
  -h, --help Show this help.

The installer prefers the native package for supported Debian/Ubuntu, Fedora/RHEL,
and Arch Linux distributions. A Flatpak, portable TAR.GZ, or AppImage is offered
as an alternative when available.
USAGE
}

fail() {
  printf 'JPEG Viewer installer: %s\n' "$*" >&2
  exit 1
}

while (($#)); do
  case "$1" in
    --tag)
      (($# >= 2)) || fail '--tag requires a release tag.'
      RELEASE_TAG="$2"
      shift 2
      ;;
    --yes|-y)
      ASSUME_YES=1
      shift
      ;;
    -h|--help)
      usage
      exit 0
      ;;
    *)
      fail "Unknown argument: $1 (use --help for usage)."
      ;;
  esac
done

[[ "$(uname -s)" == Linux ]] || fail 'This installer supports Linux only.'
if ! command -v curl >/dev/null 2>&1 && ! command -v wget >/dev/null 2>&1; then
  fail 'curl or wget is required. Install either tool and run the command again.'
fi
command -v tar >/dev/null 2>&1 || fail 'tar is required.'
command -v install >/dev/null 2>&1 || fail 'The coreutils install command is required.'

fetch_url() {
  local url="$1"
  local output="$2"
  if command -v curl >/dev/null 2>&1; then
    curl --fail --location --silent --show-error --retry 3 \
      --connect-timeout 20 "$url" --output "$output"
  else
    wget --quiet --tries=3 --timeout=20 --output-document="$output" "$url"
  fi
}

if [[ -n "$RELEASE_TAG" ]]; then
  [[ "$RELEASE_TAG" =~ ^v?[0-9]+\.[0-9]+\.[0-9]+([-+][A-Za-z0-9.-]+)?$ ]] || \
    fail "Invalid release tag '$RELEASE_TAG'."
  RELEASE_API_URL="${API_BASE}/tags/${RELEASE_TAG}"
else
  RELEASE_API_URL="${API_BASE}/latest"
fi

case "$(uname -m)" in
  x86_64|amd64)
    LINUX_ARCH='x64'
    APPIMAGE_ARCH='x86_64'
    ;;
  aarch64|arm64)
    LINUX_ARCH='ARM64'
    APPIMAGE_ARCH='aarch64'
    ;;
  *)
    fail "Unsupported Linux CPU architecture: $(uname -m). Available Linux builds are x64 and ARM64."
    ;;
esac

WORK_DIR="$(mktemp -d "${TMPDIR:-/tmp}/jpeg-viewer-install.XXXXXX")"
trap 'rm -rf -- "$WORK_DIR"' EXIT
RELEASE_JSON="$WORK_DIR/release.json"
ASSET_LIST="$WORK_DIR/assets.tsv"

printf 'Checking JPEG Viewer release for Linux %s...\n' "$LINUX_ARCH"
fetch_url "$RELEASE_API_URL" "$RELEASE_JSON" || \
  fail 'Could not retrieve the GitHub Release. Check your internet connection and release tag.'

# Python's standard JSON parser is preferred. The AWK fallback supports minimal
# systems (notably a bare Arch install) without requiring Python or jq.
if command -v python3 >/dev/null 2>&1; then
  python3 - "$RELEASE_JSON" > "$ASSET_LIST" <<'PY_JSON'
import json
import pathlib
import sys

release_path = pathlib.Path(sys.argv[1])
try:
    release = json.loads(release_path.read_text(encoding="utf-8"))
except (OSError, json.JSONDecodeError) as error:
    raise SystemExit(f"Could not parse GitHub release metadata: {error}")

if release.get("draft"):
    raise SystemExit("The selected GitHub Release is still a draft.")

tag = release.get("tag_name")
if not isinstance(tag, str) or not tag:
    raise SystemExit("GitHub did not return a valid release tag.")
print(tag)
for asset in release.get("assets", []):
    name = asset.get("name")
    url = asset.get("browser_download_url")
    if isinstance(name, str) and isinstance(url, str):
        if "\t" not in name and "\n" not in name and "\t" not in url and "\n" not in url:
            print(f"{name}\t{url}")
PY_JSON
else
  awk '
    function field_value(line, key) {
      sub("^[[:space:]]*\"" key "\"[[:space:]]*:[[:space:]]*\"", "", line)
      sub(/".*$/, "", line)
      return line
    }
    {
      line = $0
      if (tag == "" && line ~ /"tag_name"[[:space:]]*:/) {
        tag = field_value(line, "tag_name")
      }
      if (line ~ /"assets"[[:space:]]*:[[:space:]]*\[/) in_assets = 1
      if (in_assets) {
        open_line = line
        open_count = gsub(/\{/, "", open_line)
        close_line = line
        close_count = gsub(/\}/, "", close_line)
        if (depth == 0 && open_count > 0) {
          in_asset = 1
          name = ""
          url = ""
        }
        depth += open_count
        if (in_asset && depth == 1) {
          if (line ~ /"name"[[:space:]]*:/) name = field_value(line, "name")
          if (line ~ /"browser_download_url"[[:space:]]*:/) url = field_value(line, "browser_download_url")
        }
        depth -= close_count
        if (in_asset && depth == 0) {
          if (name != "" && url != "") {
            asset_names[++asset_count] = name
            asset_urls[asset_count] = url
          }
          in_asset = 0
        }
        if (line ~ /^[[:space:]]*\]/) in_assets = 0
      }
    }
    END {
      if (tag == "") exit 2
      print tag
      for (i = 1; i <= asset_count; i++) {
        printf "%s\t%s\n", asset_names[i], asset_urls[i]
      }
    }
  ' "$RELEASE_JSON" > "$ASSET_LIST" || \
    fail 'Could not parse GitHub release metadata. Install Python 3 and retry.'
fi

mapfile -t RELEASE_DATA < "$ASSET_LIST"
((${#RELEASE_DATA[@]} >= 1)) || fail 'The selected GitHub Release has no downloadable metadata.'
RELEASE_TAG="${RELEASE_DATA[0]}"
VERSION="${RELEASE_TAG#v}"

declare -A ASSET_URLS=()
for row in "${RELEASE_DATA[@]:1}"; do
  IFS=$'\t' read -r asset_name asset_url <<< "$row"
  [[ -n "${asset_name:-}" && -n "${asset_url:-}" ]] || continue
  [[ "$asset_name" == "JPEG-Viewer-${VERSION}-"* ]] || continue
  [[ "$asset_url" == "https://github.com/${REPOSITORY}/releases/download/"* ]] || continue
  ASSET_URLS["$asset_name"]="$asset_url"
done

# Read os-release in subshells so its VERSION variable cannot overwrite the
# application release version parsed above.
DISTRO_ID=''
DISTRO_ID_LIKE=''
PRETTY_NAME='Linux'
if [[ -r /etc/os-release ]]; then
  DISTRO_ID="$(. /etc/os-release; printf '%s' "${ID:-}")"
  DISTRO_ID_LIKE="$(. /etc/os-release; printf '%s' "${ID_LIKE:-}")"
  PRETTY_NAME="$(. /etc/os-release; printf '%s' "${PRETTY_NAME:-${ID:-Linux}}")"
fi
DISTRO_TOKENS=" ${DISTRO_ID,,} ${DISTRO_ID_LIKE,,} "

has_distro_token() {
  [[ "$DISTRO_TOKENS" == *" $1 "* ]]
}

OPTIONS=()
OPTION_LABELS=()
OPTION_ASSETS=()
OPTION_URLS=()
RECOMMENDED_INDEX=0
NATIVE_INDEX=0
PORTABLE_INDEX=0
APPIMAGE_INDEX=0
FLATPAK_INDEX=0

add_option() {
  local option_id="$1"
  local label="$2"
  local asset="$3"
  local url="${ASSET_URLS[$asset]:-}"
  [[ -n "$url" ]] || return 0
  OPTIONS+=("$option_id")
  OPTION_LABELS+=("$label")
  OPTION_ASSETS+=("$asset")
  OPTION_URLS+=("$url")
  printf -v "${option_id^^}_INDEX" '%s' "${#OPTIONS[@]}"
}

NATIVE_ASSET=''
NATIVE_ID=''
NATIVE_LABEL=''
if has_distro_token arch || has_distro_token archlinux || [[ "$DISTRO_ID" == archlinux ]]; then
  if command -v pacman >/dev/null 2>&1; then
    NATIVE_ID='arch'
    NATIVE_LABEL='Arch Linux package (.pkg.tar.zst)'
    NATIVE_ASSET="JPEG-Viewer-${VERSION}-Arch-${LINUX_ARCH}.pkg.tar.zst"
  fi
elif has_distro_token debian || has_distro_token ubuntu || has_distro_token linuxmint || has_distro_token pop || has_distro_token elementary; then
  if command -v apt-get >/dev/null 2>&1; then
    NATIVE_ID='deb'
    NATIVE_LABEL='Debian / Ubuntu package (.deb)'
    NATIVE_ASSET="JPEG-Viewer-${VERSION}-Linux-${LINUX_ARCH}.deb"
  fi
elif has_distro_token fedora || has_distro_token rhel || has_distro_token centos || has_distro_token rocky || has_distro_token almalinux || has_distro_token ol; then
  if command -v dnf >/dev/null 2>&1 || command -v yum >/dev/null 2>&1; then
    NATIVE_ID='rpm'
    NATIVE_LABEL='Fedora / RHEL package (.rpm)'
    NATIVE_ASSET="JPEG-Viewer-${VERSION}-Fedora-${LINUX_ARCH}.rpm"
  fi
fi

if [[ -n "$NATIVE_ASSET" && -n "${ASSET_URLS[$NATIVE_ASSET]:-}" ]]; then
  add_option "$NATIVE_ID" "$NATIVE_LABEL" "$NATIVE_ASSET"
  NATIVE_INDEX="${#OPTIONS[@]}"
  RECOMMENDED_INDEX="$NATIVE_INDEX"
fi

# Flatpak bundles may need the GNOME runtime from Flathub, so offer this option
# only when Flatpak and a Flathub remote are already configured.
if command -v flatpak >/dev/null 2>&1 && \
  flatpak remotes --columns=name 2>/dev/null | grep -Fxq 'flathub'; then
  FLATPAK_ASSET="JPEG-Viewer-${VERSION}-Linux-${LINUX_ARCH}.flatpak"
  add_option flatpak 'Flatpak bundle' "$FLATPAK_ASSET"
fi

PORTABLE_ASSET="JPEG-Viewer-${VERSION}-Linux-${LINUX_ARCH}.tar.gz"
add_option portable 'Portable TAR.GZ (installs for the current user)' "$PORTABLE_ASSET"
APPIMAGE_ASSET="JPEG-Viewer-${VERSION}-${APPIMAGE_ARCH}.AppImage"
add_option appimage 'AppImage (single-file application)' "$APPIMAGE_ASSET"

if ((RECOMMENDED_INDEX == 0)); then
  if ((PORTABLE_INDEX > 0)); then
    RECOMMENDED_INDEX="$PORTABLE_INDEX"
  elif ((APPIMAGE_INDEX > 0)); then
    RECOMMENDED_INDEX="$APPIMAGE_INDEX"
  elif ((FLATPAK_INDEX > 0)); then
    RECOMMENDED_INDEX="$FLATPAK_INDEX"
  fi
fi

((${#OPTIONS[@]} > 0)) || fail "No Linux ${LINUX_ARCH} package is published in release ${RELEASE_TAG}."

printf '\nJPEG Viewer %s — %s (%s)\n' "$VERSION" "$PRETTY_NAME" "$LINUX_ARCH"
printf 'Compatible installation options:\n'
for index in "${!OPTIONS[@]}"; do
  number=$((index + 1))
  marker=''
  if ((number == RECOMMENDED_INDEX)); then
    marker=' (recommended)'
  fi
  printf '  %d) %s%s\n' "$number" "${OPTION_LABELS[$index]}" "$marker"
done

SELECTED_INDEX=$((RECOMMENDED_INDEX - 1))
if ((${#OPTIONS[@]} > 1)) && ((ASSUME_YES == 0)); then
  if [[ -r /dev/tty && -w /dev/tty ]]; then
    while true; do
      printf 'Choose an option [1-%d, Enter for %d]: ' \
        "${#OPTIONS[@]}" "$RECOMMENDED_INDEX" > /dev/tty
      selection=''
      IFS= read -r selection < /dev/tty || selection=''
      [[ -n "$selection" ]] || selection="$RECOMMENDED_INDEX"
      if [[ "$selection" =~ ^[0-9]+$ ]] && \
        ((selection >= 1 && selection <= ${#OPTIONS[@]})); then
        SELECTED_INDEX=$((selection - 1))
        break
      fi
      printf 'Please enter a number from 1 to %d.\n' "${#OPTIONS[@]}" > /dev/tty
    done
  else
    printf 'No interactive terminal detected; selecting the recommended option.\n'
  fi
fi

SELECTED_ID="${OPTIONS[$SELECTED_INDEX]}"
SELECTED_ASSET="${OPTION_ASSETS[$SELECTED_INDEX]}"
SELECTED_URL="${OPTION_URLS[$SELECTED_INDEX]}"
DOWNLOAD_PATH="$WORK_DIR/$SELECTED_ASSET"

printf '\nDownloading %s...\n' "$SELECTED_ASSET"
fetch_url "$SELECTED_URL" "$DOWNLOAD_PATH" || \
  fail "Could not download $SELECTED_ASSET."
[[ -s "$DOWNLOAD_PATH" ]] || fail 'The downloaded artifact is empty.'

run_privileged() {
  if ((EUID == 0)); then
    "$@"
  elif command -v sudo >/dev/null 2>&1; then
    sudo -- "$@"
  else
    fail 'This package needs administrator privileges, but sudo is not installed. Run the installer as root or install sudo.'
  fi
}

case "$SELECTED_ID" in
  deb)
    printf 'Installing the Debian package with apt...\n'
    run_privileged apt-get install -y --no-install-recommends "$DOWNLOAD_PATH"
    ;;
  rpm)
    printf 'Installing the RPM package...\n'
    if command -v dnf >/dev/null 2>&1; then
      run_privileged dnf install -y --nogpgcheck "$DOWNLOAD_PATH"
    else
      run_privileged yum install -y --nogpgcheck "$DOWNLOAD_PATH"
    fi
    ;;
  arch)
    printf 'Installing the Arch Linux package with pacman...\n'
    run_privileged pacman -U --noconfirm -- "$DOWNLOAD_PATH"
    ;;
  flatpak)
    printf 'Installing the Flatpak bundle for the current user...\n'
    flatpak install --user --noninteractive --assumeyes --bundle "$DOWNLOAD_PATH"
    ;;
  portable)
    EXTRACT_DIR="$WORK_DIR/extracted"
    mkdir -p "$EXTRACT_DIR"
    tar -xzf "$DOWNLOAD_PATH" -C "$EXTRACT_DIR" --no-same-owner
    PORTABLE_DIR="$EXTRACT_DIR/JPEG-Viewer"
    [[ -x "$PORTABLE_DIR/install.sh" && -x "$PORTABLE_DIR/uninstall.sh" ]] || \
      fail 'The portable archive does not contain its expected install scripts.'
    printf 'Installing the portable build for the current user...\n'
    if ! (cd "$PORTABLE_DIR" && ./install.sh) > "$WORK_DIR/portable-install.log" 2>&1; then
      cat "$WORK_DIR/portable-install.log" >&2
      fail 'The portable installer failed.'
    fi
    sed '/^Uninstall:/d' "$WORK_DIR/portable-install.log"
    install -Dm755 "$PORTABLE_DIR/uninstall.sh" "$HOME/.local/opt/jpeg-viewer/uninstall.sh"
    printf 'Uninstaller: %s\n' "$HOME/.local/opt/jpeg-viewer/uninstall.sh"
    ;;
  appimage)
    APP_DIR="$HOME/.local/opt/jpeg-viewer-appimage"
    DATA_HOME="${XDG_DATA_HOME:-$HOME/.local/share}"
    APP_PATH="$APP_DIR/$SELECTED_ASSET"
    DESKTOP_ID='com.jpegviewer.JpegViewer'
    SOURCE_BASE="https://raw.githubusercontent.com/${REPOSITORY}/${RELEASE_TAG}"
    fetch_url "$SOURCE_BASE/packaging/linux/com.jpegviewer.JpegViewer.desktop" \
      "$WORK_DIR/jpeg-viewer.desktop" || \
      fail 'Could not download the desktop integration file for this release.'
    fetch_url "$SOURCE_BASE/packaging/icons/512x512/com.jpegviewer.JpegViewer.png" \
      "$WORK_DIR/jpeg-viewer.png" || \
      fail 'Could not download the application icon for this release.'
    fetch_url "$SOURCE_BASE/packaging/linux/jpeg-viewer-queue.xml" \
      "$WORK_DIR/jpeg-viewer-queue.xml" || \
      fail 'Could not download the queue MIME definition for this release.'

    mkdir -p "$APP_DIR" "$HOME/.local/bin" \
      "$DATA_HOME/applications" \
      "$DATA_HOME/icons/hicolor/512x512/apps" \
      "$DATA_HOME/mime/packages"
    install -m755 "$DOWNLOAD_PATH" "$APP_PATH"

    awk -v exe="$APP_PATH" -v icon="$DESKTOP_ID" '
      /^Exec=/ { printf "Exec=\"%s\" %%F\n", exe; next }
      /^TryExec=/ { next }
      /^Icon=/ { printf "Icon=%s\n", icon; next }
      { print }
    ' "$WORK_DIR/jpeg-viewer.desktop" > "$DATA_HOME/applications/$DESKTOP_ID.desktop"
    install -m644 "$WORK_DIR/jpeg-viewer.png" \
      "$DATA_HOME/icons/hicolor/512x512/apps/$DESKTOP_ID.png"
    install -m644 "$WORK_DIR/jpeg-viewer-queue.xml" \
      "$DATA_HOME/mime/packages/jpeg-viewer-queue.xml"
    # The per-format file icons ship inside the AppImage. Releases that predate
    # them simply have nothing to extract.
    (cd "$WORK_DIR" && "$APP_PATH" --appimage-extract 'usr/share/icons/hicolor/*/mimetypes/*' >/dev/null 2>&1) || true
    if [[ -d "$WORK_DIR/squashfs-root/usr/share/icons/hicolor" ]]; then
      cp -R "$WORK_DIR/squashfs-root/usr/share/icons/hicolor/." "$DATA_HOME/icons/hicolor/"
    fi
    ln -sfn "$APP_PATH" "$HOME/.local/bin/jpeg_viewer"

    cat > "$APP_DIR/uninstall.sh" <<'UNINSTALL_APPIMAGE'
#!/usr/bin/env bash
set -eu
DATA_HOME="${XDG_DATA_HOME:-$HOME/.local/share}"
APP_DIR="$HOME/.local/opt/jpeg-viewer-appimage"
DESKTOP_ID='com.jpegviewer.JpegViewer'
rm -f -- "$HOME/.local/bin/jpeg_viewer" \
  "$DATA_HOME/applications/$DESKTOP_ID.desktop" \
  "$DATA_HOME/icons/hicolor/512x512/apps/$DESKTOP_ID.png" \
  "$DATA_HOME/mime/packages/jpeg-viewer-queue.xml" \
  "$DATA_HOME/mime/packages/zz-jpeg-viewer-icons.xml"
rm -f -- "$DATA_HOME"/icons/hicolor/*/mimetypes/com.jpegviewer.JpegViewer-*.png
rm -rf -- "$APP_DIR"
if command -v update-mime-database >/dev/null 2>&1; then
  update-mime-database "$DATA_HOME/mime" >/dev/null 2>&1 || true
fi
if command -v update-desktop-database >/dev/null 2>&1; then
  update-desktop-database "$DATA_HOME/applications" >/dev/null 2>&1 || true
fi
printf 'JPEG Viewer AppImage installation removed. User settings were preserved.\n'
UNINSTALL_APPIMAGE
    chmod 755 "$APP_DIR/uninstall.sh"

    if command -v update-mime-database >/dev/null 2>&1; then
      update-mime-database "$DATA_HOME/mime" >/dev/null 2>&1 || true
    fi
    if command -v update-desktop-database >/dev/null 2>&1; then
      update-desktop-database "$DATA_HOME/applications" >/dev/null 2>&1 || true
    fi
    if command -v gtk-update-icon-cache >/dev/null 2>&1; then
      gtk-update-icon-cache -q -t -f "$DATA_HOME/icons/hicolor" >/dev/null 2>&1 || true
    fi
    printf 'JPEG Viewer AppImage installed for the current user.\n'
    printf 'Application: %s\n' "$APP_PATH"
    printf 'Command:     %s\n' "$HOME/.local/bin/jpeg_viewer"
    printf 'Uninstall:   %s\n' "$APP_DIR/uninstall.sh"
    ;;
  *)
    fail "Internal error: unknown installation option '$SELECTED_ID'."
    ;;
esac

printf '\nJPEG Viewer %s installation completed.\n' "$VERSION"
printf 'User settings were not changed.\n'
