#!/usr/bin/env bash
# Run the app briefly on a virtual display with an isolated data
# folder, then show its log and the files it wrote.
set -eu
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$HOME/.cache/search-linux-target}"
DATA_DIR="$(mktemp -d /tmp/search-check.XXXXXX)"
Xvfb :99 -screen 0 1280x800x24 >/dev/null 2>&1 &
XVFB_PID=$!
trap 'kill $XVFB_PID 2>/dev/null || true; rm -rf "$DATA_DIR"' EXIT
sleep 1
env -u WAYLAND_DISPLAY DISPLAY=:99 GDK_BACKEND=x11 SEARCH_LINUX_HOME_URL="https://example.com" \
  SEARCH_LINUX_DATA_DIR="$DATA_DIR" \
  timeout 8 "$CARGO_TARGET_DIR/debug/search-linux" >/tmp/app-check.log 2>&1 || true
echo "--- app log ---"
cat /tmp/app-check.log
echo "--- files written ---"
find "$DATA_DIR" -type f | sort
echo "--- history.json ---"
cat "$DATA_DIR/history.json" 2>/dev/null || echo "(no history file)"
