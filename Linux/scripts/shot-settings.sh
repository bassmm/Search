#!/usr/bin/env bash
# Screenshot the settings window on a virtual display.
# Usage: shot-settings.sh [output.png] [light|dark]
set -eu
export PATH="$HOME/.cargo/bin:$PATH"
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$HOME/.cache/search-linux-target}"
OUT="${1:-shot-settings.png}"
SCHEME="${2:-}"
cd "$(dirname "$0")/.." || exit 1
DATA_DIR="$(mktemp -d /tmp/search-settings.XXXXXX)"

Xvfb :99 -screen 0 1280x800x24 >/dev/null 2>&1 &
XVFB_PID=$!
trap 'kill $XVFB_PID 2>/dev/null || true; rm -rf "$DATA_DIR"' EXIT
sleep 1

env -u WAYLAND_DISPLAY DISPLAY=:99 GDK_BACKEND=x11 SEARCH_LINUX_HOME_URL="about:blank" \
  SEARCH_LINUX_COLOR_SCHEME="$SCHEME" SEARCH_LINUX_DATA_DIR="$DATA_DIR" \
  SEARCH_LINUX_OPEN_SETTINGS=1 \
  "$CARGO_TARGET_DIR/debug/search-linux" >/dev/null 2>&1 &
APP_PID=$!
sleep 10

env -u WAYLAND_DISPLAY DISPLAY=:99 import -window root "$OUT"
kill $APP_PID 2>/dev/null || true
echo "Wrote $OUT"
