#!/usr/bin/env bash
set -eu
export PATH="$HOME/.cargo/bin:$PATH"
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$HOME/.cache/search-linux-target}"
cd "$(dirname "$0")/.." || exit 1
DATA_DIR="$(mktemp -d /tmp/search-dusk.XXXXXX)"
printf '{"dusk":true}' >"$DATA_DIR/prefs.json"
cat >"$DATA_DIR/session.json" <<'JSON'
{"tabs":[
 {"url":"https://example.com/","title":"Example Domain","space":""}
],"active":0,"recently_closed":[],"spaces":[],"active_space":""}
JSON
Xvfb :99 -screen 0 1280x800x24 >/dev/null 2>&1 &
XVFB_PID=$!
trap 'kill $XVFB_PID 2>/dev/null || true; echo "kept $DATA_DIR"' EXIT
sleep 1
env -u WAYLAND_DISPLAY DISPLAY=:99 GDK_BACKEND=x11 \
  SEARCH_LINUX_COLOR_SCHEME=dark SEARCH_LINUX_DATA_DIR="$DATA_DIR" \
  "$CARGO_TARGET_DIR/debug/search-linux" >"$DATA_DIR/app.log" 2>&1 &
APP_PID=$!
sleep 16
env -u WAYLAND_DISPLAY DISPLAY=:99 import -window root shot-dusk.png
kill $APP_PID 2>/dev/null || true
sleep 1
echo "page pixel (darkened example.com, expect dark grey):"
env -u WAYLAND_DISPLAY DISPLAY=:99 convert shot-dusk.png -format "%[pixel:p{640,300}]\n" info: 2>/dev/null || true
echo "Wrote shot-dusk.png"