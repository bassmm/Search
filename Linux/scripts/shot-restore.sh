#!/usr/bin/env bash
# Prove session restore: run once on a page and quit, then run again
# with no start page and screenshot the restored tab.
# Usage: shot-restore.sh [url] [output.png]
set -eu
export PATH="$HOME/.cargo/bin:$PATH"
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$HOME/.cache/search-linux-target}"
URL="${1:-https://example.com}"
OUT="${2:-shot-restore.png}"
cd "$(dirname "$0")/.." || exit 1
DATA_DIR="$(mktemp -d /tmp/search-restore.XXXXXX)"

Xvfb :99 -screen 0 1280x800x24 >/dev/null 2>&1 &
XVFB_PID=$!
trap 'kill $XVFB_PID 2>/dev/null || true; rm -rf "$DATA_DIR"' EXIT
sleep 1

echo "--- first run: visit $URL ---"
env -u WAYLAND_DISPLAY DISPLAY=:99 GDK_BACKEND=x11 SEARCH_LINUX_HOME_URL="$URL" \
  SEARCH_LINUX_DATA_DIR="$DATA_DIR" \
  timeout 8 "$CARGO_TARGET_DIR/debug/search-linux" >/dev/null 2>&1 || true
echo "--- saved session ---"
cat "$DATA_DIR/session.json"

echo "--- second run: restore ---"
env -u WAYLAND_DISPLAY DISPLAY=:99 GDK_BACKEND=x11 \
  SEARCH_LINUX_DATA_DIR="$DATA_DIR" \
  "$CARGO_TARGET_DIR/debug/search-linux" >/dev/null 2>&1 &
APP_PID=$!
sleep 8
env -u WAYLAND_DISPLAY DISPLAY=:99 import -window root "$OUT"
kill $APP_PID 2>/dev/null || true
echo "Wrote $OUT"
