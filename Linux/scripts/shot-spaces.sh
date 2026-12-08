#!/usr/bin/env bash
set -eu
export PATH="$HOME/.cargo/bin:$PATH"
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$HOME/.cache/search-linux-target}"
cd "$(dirname "$0")/.." || exit 1
DATA_DIR="$(mktemp -d /tmp/search-spaces.XXXXXX)"
printf '{"spaces_on":true}' >"$DATA_DIR/prefs.json"
cat >"$DATA_DIR/session.json" <<'JSON'
{"tabs":[
 {"url":"https://en.wikipedia.org/wiki/WebKit","title":"WebKit - Wikipedia","space":""},
 {"url":"https://example.com/","title":"Example Domain","space":"work"}
],"active":1,"recently_closed":[],
 "spaces":[
  {"id":"00000000-0000-0000-0000-000000000001","name":"Personal"},
  {"id":"work","name":"Work","colour":1}
 ],"active_space":"work"}
JSON
Xvfb :99 -screen 0 1280x800x24 >/dev/null 2>&1 &
XVFB_PID=$!
trap 'kill $XVFB_PID 2>/dev/null || true; echo "kept $DATA_DIR"' EXIT
sleep 1
env -u WAYLAND_DISPLAY DISPLAY=:99 GDK_BACKEND=x11 \
  SEARCH_LINUX_COLOR_SCHEME=light SEARCH_LINUX_DATA_DIR="$DATA_DIR" \
  "$CARGO_TARGET_DIR/debug/search-linux" >"$DATA_DIR/app.log" 2>&1 &
APP_PID=$!
sleep 14
env -u WAYLAND_DISPLAY DISPLAY=:99 import -window root shot-spaces.png
kill $APP_PID 2>/dev/null || true
sleep 1
echo "--- session after run ---"
cat "$DATA_DIR/session.json" 2>/dev/null || true
echo "sidebar pixel (washed frame, expect near #e7ecf4):"
env -u WAYLAND_DISPLAY DISPLAY=:99 convert shot-spaces.png -format "%[pixel:p{100,400}]\n" info: 2>/dev/null || true
echo "Wrote shot-spaces.png"
