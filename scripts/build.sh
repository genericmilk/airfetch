#!/usr/bin/env bash
# Close any running Airfetch instances, rebuild, and relaunch.
#
# Usage:
#   scripts/build.sh           # release build
#   scripts/build.sh --dev     # debug build with verbose logging (AIRFETCH_DEV=1)

set -euo pipefail

DEV=0
for arg in "$@"; do
  case "$arg" in
    -d|--dev) DEV=1 ;;
    -h|--help) sed -n '2,6p' "$0"; exit 0 ;;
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
  BIN="target/debug/$BIN_NAME"
  AIRFETCH_DEV=1 "$BIN" &
else
  cargo build --release
  BIN="target/release/$BIN_NAME"
  "$BIN" &
fi

disown 2>/dev/null || true
echo "Launched $APP_NAME ($BIN)."
