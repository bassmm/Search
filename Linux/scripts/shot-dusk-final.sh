#!/usr/bin/env bash
set -eu
cd "$(dirname "$0")/.." || exit 1
export PATH="$HOME/.cargo/bin:$PATH"
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$HOME/.cache/search-linux-target}"
pkill -f search-linux 2>/dev/null || true
pkill Xvfb 2>/dev/null || true
sleep 1
DATA_DIR="$(mktemp -d /tmp/search-duskf.XXXXXX)"
printf '{"dusk":true}' >"$DATA_DIR/prefs.json"
printf '{"tabs":[{"url":"https://en.wikipedia.org/wiki/WebKit","title":"WebKit - Wikipedia","space":""}],"active":0,"recently_closed":[],"spaces":[],"active_space":""}' >"$DATA_DIR/session.json"
Xvfb :110 -screen 0 1280x800x24 >/dev/null 2>&1 &
XVFB_PID=$!
trap 'kill $XVFB_PID 2>/dev/null || true; pkill -f search-linux 2>/dev/null || true; echo "kept $DATA_DIR"' EXIT
sleep 1
env -u WAYLAND_DISPLAY DISPLAY=:110 GDK_BACKEND=x11 \
  SEARCH_LINUX_COLOR_SCHEME=dark SEARCH_LINUX_DATA_DIR="$DATA_DIR" \
  "$CARGO_TARGET_DIR/debug/search-linux" >"$DATA_DIR/app.log" 2>&1 &
sleep 18
env -u WAYLAND_DISPLAY DISPLAY=:110 import -window root shot-dusk-final.png
echo done