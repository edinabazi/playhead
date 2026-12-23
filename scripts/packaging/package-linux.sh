#!/usr/bin/env bash
# Packages Playhead on Linux into, for x86_64 (the names 0.4 shipped, which its updater looks for):
#   - Playhead-linux-x86_64.AppImage (for 0.4 AppImageUpdater + 1.x self-update), and its .zsync
#     for AppImageUpdate and the AppImage managers that use it (needs zsyncmake)
#   - Playhead-linux-amd64.deb
#   - Playhead-linux-x64.tar.gz
# and for aarch64: Playhead-linux-aarch64.AppImage, Playhead-linux-arm64.deb, Playhead-linux-arm64.tar.gz.
set -euo pipefail

BINARY=""
VERSION=""
OUT_DIR="release"
ARCH="$(uname -m)"

while [[ $# -gt 0 ]]; do
  case "$1" in
    --binary) BINARY="$2"; shift 2 ;;
    --version) VERSION="${2#v}"; shift 2 ;;
    --out) OUT_DIR="$2"; shift 2 ;;
    --arch) ARCH="$2"; shift 2 ;;
    *) echo "Unknown arg: $1" >&2; exit 1 ;;
  esac
done

if [[ -z "$BINARY" || -z "$VERSION" ]]; then
  echo "Usage: package-linux.sh --binary <path> --version <ver> [--out release] [--arch x86_64|aarch64]" >&2
  exit 1
fi

# Each format names the architecture its own way.
case "$ARCH" in
  x86_64|amd64|x64) APPIMAGE_ARCH="x86_64"; DEB_ARCH="amd64"; TAR_ARCH="x64" ;;
  aarch64|arm64) APPIMAGE_ARCH="aarch64"; DEB_ARCH="arm64"; TAR_ARCH="arm64" ;;
  *) echo "Unsupported arch: $ARCH" >&2; exit 1 ;;
esac

GITHUB_REPO="edinabazi/playhead"
REPO_ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
WORK_DIR="$(mktemp -d)"
trap 'rm -rf "$WORK_DIR"' EXIT
mkdir -p "$OUT_DIR"

# --- 1. AppImage ---
APPDIR="$WORK_DIR/Playhead.AppDir"
mkdir -p "$APPDIR/usr/bin" "$APPDIR/usr/share/icons/hicolor/512x512/apps" "$APPDIR/usr/share/applications"

cp "$BINARY" "$APPDIR/usr/bin/Playhead"
chmod +x "$APPDIR/usr/bin/Playhead"
cp "$REPO_ROOT/resources/playhead-icon.png" "$APPDIR/playhead.png"
cp "$REPO_ROOT/resources/playhead-icon.png" "$APPDIR/usr/share/icons/hicolor/512x512/apps/playhead.png"

cat > "$APPDIR/playhead.desktop" <<DESKTOP
[Desktop Entry]
Name=Playhead
Comment=Local-first desktop music player
Exec=Playhead %U
Icon=playhead
Type=Application
Categories=AudioVideo;Audio;Player;
MimeType=x-scheme-handler/playhead;audio/mpeg;audio/flac;audio/x-flac;audio/wav;audio/x-wav;audio/mp4;audio/x-m4a;audio/aac;audio/ogg;audio/opus;audio/x-opus+ogg;audio/aiff;audio/x-aiff;audio/x-dsf;audio/x-dff;
StartupWMClass=playhead
DESKTOP
# AppImage managers read these to name the app, tell its version and find newer ones (#123).
cat >> "$APPDIR/playhead.desktop" <<DESKTOP
X-AppImage-Name=Playhead
X-AppImage-Version=${VERSION}
X-AppImage-Arch=${APPIMAGE_ARCH}
X-AppImage-Homepage=https://github.com/${GITHUB_REPO}
X-AppImage-UpdateURL=https://github.com/${GITHUB_REPO}
DESKTOP
cp "$APPDIR/playhead.desktop" "$APPDIR/usr/share/applications/playhead.desktop"

cat > "$APPDIR/AppRun" <<'APPRUN'
#!/bin/sh
HERE="$(dirname "$(readlink -f "$0")")"
exec "$HERE/usr/bin/Playhead" "$@"
APPRUN
chmod +x "$APPDIR/AppRun"

# appimagetool runs on the build machine and takes the runtime for the target from ARCH, so the
# runner must match the target (an arm64 runner for aarch64).
APPIMAGETOOL="$WORK_DIR/appimagetool-$(uname -m).AppImage"
curl -fsSL -o "$APPIMAGETOOL" \
  "https://github.com/AppImage/appimagetool/releases/download/continuous/appimagetool-$(uname -m).AppImage"
chmod +x "$APPIMAGETOOL"

APPIMAGE_NAME="Playhead-linux-${APPIMAGE_ARCH}.AppImage"
APPIMAGE_OUT="$OUT_DIR/$APPIMAGE_NAME"
rm -f "$APPIMAGE_OUT" "$APPIMAGE_OUT.zsync"
# The update information goes into the AppImage. With it, appimagetool also runs zsyncmake, which
# writes the .zsync into the current folder; without zsyncmake it only warns, hence the check.
(
  cd "$OUT_DIR"
  ARCH="$APPIMAGE_ARCH" "$APPIMAGETOOL" --appimage-extract-and-run \
    --updateinformation "gh-releases-zsync|${GITHUB_REPO/\//|}|latest|$APPIMAGE_NAME.zsync" \
    "$APPDIR" "$APPIMAGE_NAME"
)
if [[ ! -f "$APPIMAGE_OUT.zsync" ]]; then
  echo "No $APPIMAGE_NAME.zsync was made: install zsync (zsyncmake)." >&2
  exit 1
fi
chmod +x "$APPIMAGE_OUT"

# --- 2. .deb ---
DEB_STAGE="$WORK_DIR/deb-stage"
mkdir -p "$DEB_STAGE/DEBIAN" "$DEB_STAGE/usr/bin" "$DEB_STAGE/usr/share/applications" "$DEB_STAGE/usr/share/icons/hicolor/512x512/apps"
cp "$BINARY" "$DEB_STAGE/usr/bin/playhead"
chmod 0755 "$DEB_STAGE/usr/bin/playhead"
cp "$REPO_ROOT/resources/playhead-icon.png" "$DEB_STAGE/usr/share/icons/hicolor/512x512/apps/playhead.png"

cat > "$DEB_STAGE/usr/share/applications/playhead.desktop" <<DESKTOP
[Desktop Entry]
Name=Playhead
Comment=Local-first desktop music player
Exec=/usr/bin/playhead %U
Icon=playhead
Type=Application
Categories=AudioVideo;Audio;Player;
MimeType=x-scheme-handler/playhead;audio/mpeg;audio/flac;audio/x-flac;audio/wav;audio/x-wav;audio/mp4;audio/x-m4a;audio/aac;audio/ogg;audio/opus;audio/x-opus+ogg;audio/aiff;audio/x-aiff;audio/x-dsf;audio/x-dff;
StartupWMClass=playhead
DESKTOP

# Debian package versions use ~ before prerelease identifiers so 1.0.0~beta.1 < 1.0.0.
DEB_VERSION="${VERSION/-/\~}"
cat > "$DEB_STAGE/DEBIAN/control" <<CONTROL
Package: playhead
Version: ${DEB_VERSION}
Section: sound
Priority: optional
Architecture: ${DEB_ARCH}
Maintainer: Edin <hello@edinabazi.com>
Depends: libasound2 | libasound2t64, libx11-6, libxcb1, libxkbcommon0, libxkbcommon-x11-0, libvulkan1, libfontconfig1, xdg-utils
Description: Local-first desktop music player with waveform playback
CONTROL

DEB_OUT="$OUT_DIR/Playhead-linux-${DEB_ARCH}.deb"
rm -f "$DEB_OUT"
dpkg-deb --build --root-owner-group "$DEB_STAGE" "$DEB_OUT"

# --- 3. .tar.gz ---
TAR_STAGE="$WORK_DIR/Playhead-${VERSION}-linux-${TAR_ARCH}"
mkdir -p "$TAR_STAGE"
cp "$BINARY" "$TAR_STAGE/Playhead"
chmod +x "$TAR_STAGE/Playhead"
cp "$REPO_ROOT/resources/playhead-icon.png" "$TAR_STAGE/playhead-icon.png"
TAR_OUT="$OUT_DIR/Playhead-linux-${TAR_ARCH}.tar.gz"
rm -f "$TAR_OUT"
tar -czf "$TAR_OUT" -C "$WORK_DIR" "Playhead-${VERSION}-linux-${TAR_ARCH}"

echo "Packaged Linux: $APPIMAGE_OUT, $APPIMAGE_OUT.zsync, $DEB_OUT, $TAR_OUT"
