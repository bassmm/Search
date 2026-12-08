#!/usr/bin/env bash
set -eu
export PATH="$HOME/.cargo/bin:$PATH"
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$HOME/.cache/search-linux-target}"
cd "$(dirname "$0")/.." || exit 1
DATA_DIR="$(mktemp -d /tmp/search-rename.XXXXXX)"
Xvfb :99 -screen 0 1280x800x24 >/dev/null 2>&1 &
XVFB_PID=$!
trap 'kill $XVFB_PID 2>/dev/null || true; echo "kept $DATA_DIR"' EXIT
sleep 1
env -u WAYLAND_DISPLAY DISPLAY=:99 GDK_BACKEND=x11 \
  SEARCH_LINUX_HOME_URL="https://en.wikipedia.org/wiki/WebKit" SEARCH_LINUX_RENAME="WebKit notes" \
  SEARCH_LINUX_COLOR_SCHEME=light SEARCH_LINUX_DATA_DIR="$DATA_DIR" \
  "$CARGO_TARGET_DIR/debug/search-linux" >"$DATA_DIR/app.log" 2>&1 &
APP_PID=$!
sleep 14
env -u WAYLAND_DISPLAY DISPLAY=:99 import -window root shot-rename.png
kill $APP_PID 2>/dev/null || true
echo "--- session after rename ---"
cat "$DATA_DIR/session.json" 2>/dev/null || true
echo "Wrote shot-rename.png"
