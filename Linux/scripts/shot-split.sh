#!/usr/bin/env bash
set -eu
export PATH="$HOME/.cargo/bin:$PATH"
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$HOME/.cache/search-linux-target}"
cd "$(dirname "$0")/.." || exit 1
DATA_DIR="$(mktemp -d /tmp/search-split.XXXXXX)"
Xvfb :99 -screen 0 1280x800x24 >/dev/null 2>&1 &
XVFB_PID=$!
trap 'kill $XVFB_PID 2>/dev/null || true; echo "kept $DATA_DIR"' EXIT
sleep 1
env -u WAYLAND_DISPLAY DISPLAY=:99 GDK_BACKEND=x11 \
  SEARCH_LINUX_HOME_URL="https://en.wikipedia.org/wiki/WebKit" SEARCH_LINUX_SPLIT=1 \
  SEARCH_LINUX_COLOR_SCHEME=light SEARCH_LINUX_DATA_DIR="$DATA_DIR" \
  "$CARGO_TARGET_DIR/debug/search-linux" >"$DATA_DIR/app.log" 2>&1 &
APP_PID=$!
sleep 20
env -u WAYLAND_DISPLAY DISPLAY=:99 import -window root shot-split.png
kill $APP_PID 2>/dev/null || true
sleep 1
echo "--- session after split ---"
cat "$DATA_DIR/session.json" 2>/dev/null || true
# Relaunch on the same data dir: the split must come back.
env -u WAYLAND_DISPLAY DISPLAY=:99 GDK_BACKEND=x11 \
  SEARCH_LINUX_COLOR_SCHEME=light SEARCH_LINUX_DATA_DIR="$DATA_DIR" \
  "$CARGO_TARGET_DIR/debug/search-linux" >"$DATA_DIR/app2.log" 2>&1 &
APP2_PID=$!
sleep 16
env -u WAYLAND_DISPLAY DISPLAY=:99 import -window root shot-split-restored.png
kill $APP2_PID 2>/dev/null || true
echo "Wrote shot-split.png and shot-split-restored.png"
