#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
APP_BIN="${APP_BIN:-${ROOT_DIR}/target/release/rustyflash-app}"
ICON_SRC="${ROOT_DIR}/assets/icon.icns"
APP_BUNDLE="${ROOT_DIR}/target/release/RustyFlash.app"
ARCH="${ARCH:-$(uname -m)}"
DMG_PATH="${ROOT_DIR}/target/release/RustyFlash-macos-${ARCH}.dmg"

if [[ ! -f "${APP_BIN}" ]]; then
  echo "error: release binary not found at ${APP_BIN}" >&2
  echo "run: cargo build --release -p rustyflash-app" >&2
  exit 1
fi

if [[ ! -f "${ICON_SRC}" ]]; then
  echo "error: macOS icon not found at ${ICON_SRC}" >&2
  exit 1
fi

rm -rf "${APP_BUNDLE}"
mkdir -p "${APP_BUNDLE}/Contents/MacOS" "${APP_BUNDLE}/Contents/Resources"

cp "${APP_BIN}" "${APP_BUNDLE}/Contents/MacOS/RustyFlash"
chmod +x "${APP_BUNDLE}/Contents/MacOS/RustyFlash"
cp "${ICON_SRC}" "${APP_BUNDLE}/Contents/Resources/icon.icns"

cat > "${APP_BUNDLE}/Contents/Info.plist" << 'EOF'
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>CFBundleDevelopmentRegion</key>
    <string>en</string>
    <key>CFBundleDisplayName</key>
    <string>RustyFlash</string>
    <key>CFBundleExecutable</key>
    <string>RustyFlash</string>
    <key>CFBundleIconFile</key>
    <string>icon.icns</string>
    <key>CFBundleIdentifier</key>
    <string>dev.rustyflash.app</string>
    <key>CFBundleInfoDictionaryVersion</key>
    <string>6.0</string>
    <key>CFBundleName</key>
    <string>RustyFlash</string>
    <key>CFBundlePackageType</key>
    <string>APPL</string>
    <key>CFBundleShortVersionString</key>
    <string>0.1.0</string>
    <key>CFBundleVersion</key>
    <string>1</string>
    <key>LSMinimumSystemVersion</key>
    <string>13.0</string>
    <key>NSHighResolutionCapable</key>
    <true/>
</dict>
</plist>
EOF

/usr/bin/plutil -lint "${APP_BUNDLE}/Contents/Info.plist"

# Strip extended attributes and sign the app bundle
xattr -cr "${APP_BUNDLE}"
if [[ -n "${APPLE_SIGNING_IDENTITY:-}" ]]; then
  codesign --force --deep --options runtime --sign "${APPLE_SIGNING_IDENTITY}" "${APP_BUNDLE}"
else
  codesign --force --deep --sign - "${APP_BUNDLE}"
fi
codesign --verify --deep --strict "${APP_BUNDLE}"

# Stage clean DMG directory with RustyFlash.app and /Applications symlink
DMG_STAGE="$(mktemp -d "${TMPDIR:-/tmp}/rustyflash-dmg.XXXXXX")"
trap 'rm -rf "${DMG_STAGE}"' EXIT

ditto "${APP_BUNDLE}" "${DMG_STAGE}/RustyFlash.app"
ln -s /Applications "${DMG_STAGE}/Applications"

# Build compressed read-only disk image and verify integrity
rm -f "${DMG_PATH}"
hdiutil create \
  -volname "RustyFlash" \
  -srcfolder "${DMG_STAGE}" \
  -ov \
  -format UDZO \
  "${DMG_PATH}"

hdiutil verify "${DMG_PATH}"

echo "Bundled ${APP_BUNDLE} ($(du -sh "${APP_BUNDLE}" | awk '{print $1}'))"
echo "Packaged ${DMG_PATH} ($(du -sh "${DMG_PATH}" | awk '{print $1}'))"
