#!/usr/bin/env bash
# Close any running Airfetch instances, rebuild, and relaunch.
#
# Usage:
#   scripts/build.sh           # release build
#   scripts/build.sh --dev     # debug build with verbose logging (AIRFETCH_DEV=1)
#   scripts/build.sh --bundle  # launch a local macOS app bundle

set -euo pipefail

DEV=0
BUNDLE=0
for arg in "$@"; do
  case "$arg" in
    -d|--dev) DEV=1 ;;
    --bundle) BUNDLE=1 ;;
    -h|--help) sed -n '2,7p' "$0"; exit 0 ;;
    *) echo "unknown flag: $arg" >&2; exit 2 ;;
  esac
done

APP_NAME="Airfetch"
BIN_NAME="airfetch"

cd "$(dirname "$0")/.."

quit_running() {
  if pgrep -x "$APP_NAME" >/dev/null 2>&1 || pgrep -x "$BIN_NAME" >/dev/null 2>&1; then
    echo "Quitting ${APP_NAME}…"
    if [[ "$(uname -s)" == "Darwin" ]]; then
      osascript -e "tell application \"$APP_NAME\" to quit" 2>/dev/null || true
    fi
    for _ in 1 2 3 4 5; do
      pgrep -x "$APP_NAME" >/dev/null 2>&1 || pgrep -x "$BIN_NAME" >/dev/null 2>&1 || break
      sleep 0.5
    done
    pkill -x "$APP_NAME" 2>/dev/null || true
    pkill -x "$BIN_NAME" 2>/dev/null || true
  fi
}

quit_running

if [[ $DEV -eq 1 ]]; then
  cargo build
  PROFILE="debug"
else
  cargo build --release
  PROFILE="release"
fi
BIN="target/$PROFILE/$BIN_NAME"

# A local app bundle gives AppKit and desktop tools a stable application
# identity, without replacing an installed copy or packaging an installer.
if [[ $BUNDLE -eq 1 ]]; then
  if [[ "$(uname -s)" != "Darwin" ]]; then
    echo "--bundle currently supports macOS only" >&2
    exit 2
  fi
  APP_BUNDLE="$PWD/target/$PROFILE/$APP_NAME.app"
  mkdir -p "$APP_BUNDLE/Contents/MacOS" "$APP_BUNDLE/Contents/Resources"
  cp "$BIN" "$APP_BUNDLE/Contents/MacOS/$BIN_NAME"
  cp build/icon.png "$APP_BUNDLE/Contents/Resources/icon.png"
  cat > "$APP_BUNDLE/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
<key>CFBundleExecutable</key><string>$BIN_NAME</string>
<key>CFBundleIdentifier</key><string>com.peterday.airfetch</string>
<key>CFBundleName</key><string>$APP_NAME</string>
<key>CFBundlePackageType</key><string>APPL</string>
<key>CFBundleIconFile</key><string>icon.png</string>
<key>CFBundleVersion</key><string>1</string>
<key>NSHighResolutionCapable</key><true/>
</dict></plist>
PLIST
  open -n "$APP_BUNDLE"
  echo "Launched $APP_NAME ($APP_BUNDLE)."
else
  if [[ $DEV -eq 1 ]]; then
    AIRFETCH_DEV=1 "$BIN" &
  else
    "$BIN" &
  fi
  disown 2>/dev/null || true
  echo "Launched $APP_NAME ($BIN)."
fi
