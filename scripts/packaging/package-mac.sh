#!/usr/bin/env bash
# Packages Playhead into a signed, notarized macOS Playhead.app bundle, Squirrel.Mac-compatible
# .zip, and .dmg matching Electron 0.4's asset names (`Playhead-mac-<arch>.{zip,dmg}`).
set -euo pipefail

ARCH=""
BINARY=""
VERSION=""
OUT_DIR="release"
SIGN=false
NOTARIZE=false

while [[ $# -gt 0 ]]; do
  case "$1" in
    --arch) ARCH="$2"; shift 2 ;;
    --binary) BINARY="$2"; shift 2 ;;
    --version) VERSION="${2#v}"; shift 2 ;;
    --out) OUT_DIR="$2"; shift 2 ;;
    --sign) SIGN=true; shift ;;
    --notarize) NOTARIZE=true; shift ;;
    *) echo "Unknown arg: $1" >&2; exit 1 ;;
  esac
done

if [[ -z "$ARCH" || -z "$BINARY" || -z "$VERSION" ]]; then
  echo "Usage: package-mac.sh --arch arm64|x64 --binary <path> --version <ver> [--out release] [--sign] [--notarize]" >&2
  exit 1
fi

REPO_ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
WORK_DIR="$(mktemp -d)"
trap 'rm -rf "$WORK_DIR"' EXIT

APP_DIR="$WORK_DIR/Playhead.app"
mkdir -p "$APP_DIR/Contents/MacOS" "$APP_DIR/Contents/Resources" "$OUT_DIR"

cp "$BINARY" "$APP_DIR/Contents/MacOS/Playhead"
chmod +x "$APP_DIR/Contents/MacOS/Playhead"
cp "$REPO_ROOT/resources/playhead.icns" "$APP_DIR/Contents/Resources/playhead.icns"

# CFBundleVersion stays strictly numeric (major.minor.patch) while CFBundleShortVersionString holds semver.
NUMERIC_VERSION="${VERSION%%-*}"

cat > "$APP_DIR/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
  <dict>
    <key>CFBundleDevelopmentRegion</key>
    <string>en</string>
    <key>CFBundleDisplayName</key>
    <string>Playhead</string>
    <key>CFBundleExecutable</key>
    <string>Playhead</string>
    <key>CFBundleIconFile</key>
    <string>playhead.icns</string>
    <key>CFBundleIdentifier</key>
    <string>com.playhead.app</string>
    <key>CFBundleInfoDictionaryVersion</key>
    <string>6.0</string>
    <key>CFBundleName</key>
    <string>Playhead</string>
    <key>CFBundlePackageType</key>
    <string>APPL</string>
    <key>CFBundleShortVersionString</key>
    <string>${VERSION}</string>
    <key>CFBundleVersion</key>
    <string>${NUMERIC_VERSION}</string>
    <key>LSApplicationCategoryType</key>
    <string>public.app-category.music</string>
    <key>LSMinimumSystemVersion</key>
    <string>12.0</string>
    <key>NSHighResolutionCapable</key>
    <true/>
    <key>NSHumanReadableCopyright</key>
    <string>Copyright © 2026 Edin</string>
    <key>NSSupportsAutomaticGraphicsSwitching</key>
    <true/>
    <key>NSAppTransportSecurity</key>
    <dict>
      <key>NSAllowsArbitraryLoads</key>
      <true/>
      <key>NSAllowsLocalNetworking</key>
      <true/>
    </dict>
    <key>CFBundleDocumentTypes</key>
    <array>
      <dict>
        <key>CFBundleTypeName</key>
        <string>Audio File</string>
        <key>CFBundleTypeRole</key>
        <string>Viewer</string>
        <key>LSHandlerRank</key>
        <string>Alternate</string>
        <key>LSItemContentTypes</key>
        <array>
          <string>public.mp3</string>
          <string>org.xiph.flac</string>
          <string>com.microsoft.waveform-audio</string>
          <string>public.mpeg-4-audio</string>
          <string>public.aac-audio</string>
          <string>public.aiff-audio</string>
          <string>org.xiph.ogg-audio</string>
          <string>org.xiph.opus</string>
          <string>com.sony.dsf-audio</string>
          <string>com.philips.dff-audio</string>
        </array>
      </dict>
    </array>
    <key>UTImportedTypeDeclarations</key>
    <array>
      <dict>
        <key>UTTypeIdentifier</key>
        <string>org.xiph.ogg-audio</string>
        <key>UTTypeDescription</key>
        <string>Ogg Audio</string>
        <key>UTTypeConformsTo</key>
        <array>
          <string>public.audio</string>
        </array>
        <key>UTTypeTagSpecification</key>
        <dict>
          <key>public.filename-extension</key>
          <array>
            <string>ogg</string>
          </array>
          <key>public.mime-type</key>
          <array>
            <string>audio/ogg</string>
          </array>
        </dict>
      </dict>
      <dict>
        <key>UTTypeIdentifier</key>
        <string>org.xiph.opus</string>
        <key>UTTypeDescription</key>
        <string>Opus Audio</string>
        <key>UTTypeConformsTo</key>
        <array>
          <string>public.audio</string>
        </array>
        <key>UTTypeTagSpecification</key>
        <dict>
          <key>public.filename-extension</key>
          <array>
            <string>opus</string>
          </array>
          <key>public.mime-type</key>
          <array>
            <string>audio/opus</string>
          </array>
        </dict>
      </dict>
      <dict>
        <key>UTTypeIdentifier</key>
        <string>com.sony.dsf-audio</string>
        <key>UTTypeDescription</key>
        <string>DSD Stream File</string>
        <key>UTTypeConformsTo</key>
        <array>
          <string>public.audio</string>
        </array>
        <key>UTTypeTagSpecification</key>
        <dict>
          <key>public.filename-extension</key>
          <array>
            <string>dsf</string>
          </array>
        </dict>
      </dict>
      <dict>
        <key>UTTypeIdentifier</key>
        <string>com.philips.dff-audio</string>
        <key>UTTypeDescription</key>
        <string>DSDIFF Audio</string>
        <key>UTTypeConformsTo</key>
        <array>
          <string>public.audio</string>
        </array>
        <key>UTTypeTagSpecification</key>
        <dict>
          <key>public.filename-extension</key>
          <array>
            <string>dff</string>
          </array>
        </dict>
      </dict>
    </array>
    <key>CFBundleURLTypes</key>
    <array>
      <dict>
        <key>CFBundleURLName</key>
        <string>com.playhead.app.url</string>
        <key>CFBundleURLSchemes</key>
        <array>
          <string>playhead</string>
        </array>
      </dict>
    </array>
  </dict>
</plist>
PLIST

IDENTITY=""
if [[ "$SIGN" == true ]]; then
  IDENTITY="$(security find-identity -v -p codesigning | sed -n 's/.*"\(Developer ID Application:.*\)"/\1/p' | head -n 1)"
  if [[ -z "$IDENTITY" ]]; then
    echo "No Developer ID Application signing identity found." >&2
    exit 1
  fi
  codesign --sign "$IDENTITY" --options runtime --timestamp --deep --force "$APP_DIR"
  codesign --verify --deep --strict --verbose=2 "$APP_DIR"
fi

ZIP_OUT="$OUT_DIR/Playhead-mac-${ARCH}.zip"
rm -f "$ZIP_OUT"
# ditto preserves resource forks, symlinks, and code signature metadata required by Squirrel.Mac.
ditto -c -k --sequesterRsrc --keepParent "$APP_DIR" "$ZIP_OUT"

if [[ "$NOTARIZE" == true && -n "$IDENTITY" ]]; then
  xcrun notarytool submit "$ZIP_OUT" \
    --apple-id "$APPLE_ID" \
    --password "$APPLE_APP_SPECIFIC_PASSWORD" \
    --team-id "$APPLE_TEAM_ID" \
    --wait
  xcrun stapler staple "$APP_DIR"
  rm -f "$ZIP_OUT"
  ditto -c -k --sequesterRsrc --keepParent "$APP_DIR" "$ZIP_OUT"
fi

DMG_STAGE="$WORK_DIR/dmg-stage"
mkdir -p "$DMG_STAGE"
cp -R "$APP_DIR" "$DMG_STAGE/Playhead.app"
ln -s /Applications "$DMG_STAGE/Applications"

DMG_OUT="$OUT_DIR/Playhead-mac-${ARCH}.dmg"
rm -f "$DMG_OUT"
hdiutil create -volname "Playhead" -srcfolder "$DMG_STAGE" -ov -format UDZO "$DMG_OUT"

if [[ "$SIGN" == true && -n "$IDENTITY" ]]; then
  codesign --sign "$IDENTITY" --timestamp --force "$DMG_OUT"
  if [[ "$NOTARIZE" == true ]]; then
    xcrun notarytool submit "$DMG_OUT" \
      --apple-id "$APPLE_ID" \
      --password "$APPLE_APP_SPECIFIC_PASSWORD" \
      --team-id "$APPLE_TEAM_ID" \
      --wait
    xcrun stapler staple "$DMG_OUT"
    spctl --assess --type open --context context:primary-signature --verbose "$DMG_OUT"
  fi
fi

echo "Packaged macOS ($ARCH): $ZIP_OUT and $DMG_OUT"
