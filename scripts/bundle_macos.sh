#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
APP_BIN="${APP_BIN:-${ROOT_DIR}/target/release/rustyflash-app}"
APP_BIN_ARM64="${APP_BIN_ARM64:-}"
APP_BIN_X86_64="${APP_BIN_X86_64:-}"
APP_VERSION="${APP_VERSION:-0.1.0}"
ICON_SRC="${ROOT_DIR}/assets/icon.icns"
DMG_BG_SRC="${ROOT_DIR}/assets/dmg-background.png"
APP_BUNDLE="${ROOT_DIR}/target/release/RustyFlash.app"
VOL_NAME="RustyFlash"

if [[ -n "${APP_BIN_ARM64}" && -n "${APP_BIN_X86_64}" ]]; then
  ARCH="${ARCH:-universal}"
  [[ -f "${APP_BIN_ARM64}" ]] || { echo "error: arm64 binary not found at ${APP_BIN_ARM64}" >&2; exit 1; }
  [[ -f "${APP_BIN_X86_64}" ]] || { echo "error: x86_64 binary not found at ${APP_BIN_X86_64}" >&2; exit 1; }
else
  ARCH="${ARCH:-$(uname -m)}"
  [[ -f "${APP_BIN}" ]] || { echo "error: release binary not found at ${APP_BIN}" >&2; exit 1; }
fi

[[ -f "${ICON_SRC}" ]] || { echo "error: macOS icon not found at ${ICON_SRC}" >&2; exit 1; }

FINAL_DMG="${ROOT_DIR}/target/release/RustyFlash-macos-${ARCH}.dmg"

rm -rf "${APP_BUNDLE}"
mkdir -p "${APP_BUNDLE}/Contents/MacOS" "${APP_BUNDLE}/Contents/Resources"

if [[ -n "${APP_BIN_ARM64}" && -n "${APP_BIN_X86_64}" ]]; then
  lipo -create "${APP_BIN_ARM64}" "${APP_BIN_X86_64}" -output "${APP_BUNDLE}/Contents/MacOS/RustyFlash"
  lipo -info "${APP_BUNDLE}/Contents/MacOS/RustyFlash"
else
  cp "${APP_BIN}" "${APP_BUNDLE}/Contents/MacOS/RustyFlash"
fi
chmod +x "${APP_BUNDLE}/Contents/MacOS/RustyFlash"
cp "${ICON_SRC}" "${APP_BUNDLE}/Contents/Resources/icon.icns"

cat > "${APP_BUNDLE}/Contents/Info.plist" << PLIST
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
    <string>${APP_VERSION}</string>
    <key>CFBundleVersion</key>
    <string>1</string>
    <key>LSMinimumSystemVersion</key>
    <string>13.0</string>
    <key>NSHighResolutionCapable</key>
    <true/>
</dict>
</plist>
PLIST

/usr/bin/plutil -lint "${APP_BUNDLE}/Contents/Info.plist"

xattr -cr "${APP_BUNDLE}"
if [[ -n "${APPLE_SIGNING_IDENTITY:-}" ]]; then
  codesign --force --deep --options runtime --sign "${APPLE_SIGNING_IDENTITY}" "${APP_BUNDLE}"
else
  codesign --force --deep --sign - "${APP_BUNDLE}"
fi
codesign --verify --deep --strict "${APP_BUNDLE}"

DMG_STAGE="$(mktemp -d "${TMPDIR:-/tmp}/rustyflash-dmg.XXXXXX")"
TEMP_DMG="${DMG_STAGE}/RustyFlash-rw.dmg"
MOUNT_DEV=""

cleanup() {
  if [[ -n "${MOUNT_DEV}" ]]; then
    hdiutil detach "${MOUNT_DEV}" -quiet 2>/dev/null || hdiutil detach "${MOUNT_DEV}" -force -quiet 2>/dev/null || true
  fi
  rm -rf "${DMG_STAGE}"
}
trap cleanup EXIT

STAGE_ROOT="${DMG_STAGE}/root"
mkdir -p "${STAGE_ROOT}"
ditto "${APP_BUNDLE}" "${STAGE_ROOT}/RustyFlash.app"
ln -s /Applications "${STAGE_ROOT}/Applications"

if [[ -f "${DMG_BG_SRC}" ]]; then
  mkdir -p "${STAGE_ROOT}/.background"
  cp "${DMG_BG_SRC}" "${STAGE_ROOT}/.background/dmg-background.png"
fi

rm -f "${FINAL_DMG}"

build_styled_dmg() {
  hdiutil create \
    -volname "${VOL_NAME}" \
    -srcfolder "${STAGE_ROOT}" \
    -fs HFS+ \
    -ov \
    -format UDRW \
    "${TEMP_DMG}" || return 1

  local attach_out
  attach_out="$(hdiutil attach -readwrite -noverify -noautoopen "${TEMP_DMG}")" || return 1
  MOUNT_DEV="$(echo "${attach_out}" | awk 'NR==1 {print $1}')"
  local mount_point
  mount_point="$(echo "${attach_out}" | awk -F'\t' '/\/Volumes\// {print $NF; exit}')"

  if [[ -z "${MOUNT_DEV}" || -z "${mount_point}" ]]; then
    return 1
  fi

  local vol_basename
  vol_basename="$(basename "${mount_point}")"

  if ! osascript << APPLESCRIPT
tell application "Finder"
    tell disk "${vol_basename}"
        open
        set current view of container window to icon view
        set toolbar visible of container window to false
        set statusbar visible of container window to false
        try
            set pathbar visible of container window to false
        end try
        try
            set sidebar width of container window to 0
        end try
        set the bounds of container window to {180, 120, 1060, 560}
        set viewOptions to the icon view options of container window
        set arrangement of viewOptions to not arranged
        set icon size of viewOptions to 112
        set text size of viewOptions to 13
        set shows item info of viewOptions to false
        set background picture of viewOptions to file ".background:dmg-background.png"
        set position of item "RustyFlash.app" of container window to {265, 224}
        set position of item "Applications" of container window to {615, 224}
        close
        open
        update without registering applications
        delay 2
        close
    end tell
end tell
APPLESCRIPT
  then
    hdiutil detach "${MOUNT_DEV}" -quiet 2>/dev/null || hdiutil detach "${MOUNT_DEV}" -force -quiet 2>/dev/null || true
    MOUNT_DEV=""
    return 1
  fi

  sync
  sleep 1
  hdiutil detach "${MOUNT_DEV}" || return 1
  MOUNT_DEV=""

  hdiutil convert "${TEMP_DMG}" \
    -format UDZO \
    -imagekey zlib-level=9 \
    -o "${FINAL_DMG}" || return 1
}

if [[ -f "${DMG_BG_SRC}" ]] && build_styled_dmg; then
  echo "Applied custom Obsidian Copper Finder layout to DMG"
else
  echo "Building plain compressed UDZO DMG (fallback without Finder styling)"
  rm -rf "${STAGE_ROOT}/.background"
  hdiutil create \
    -volname "${VOL_NAME}" \
    -srcfolder "${STAGE_ROOT}" \
    -ov \
    -format UDZO \
    "${FINAL_DMG}"
fi

hdiutil verify "${FINAL_DMG}"
codesign --verify --deep --strict "${APP_BUNDLE}"

echo "Bundled ${APP_BUNDLE} ($(du -sh "${APP_BUNDLE}" | awk '{print $1}'))"
echo "Packaged ${FINAL_DMG} ($(du -sh "${FINAL_DMG}" | awk '{print $1}'))"
