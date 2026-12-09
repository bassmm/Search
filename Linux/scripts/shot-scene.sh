#!/usr/bin/env bash
# A seeded sidebar for layout work: three tabs in a green Personal
# space, spaces on. Usage: shot-scene.sh [light|dark] [output.png]
set -eu
export PATH="$HOME/.cargo/bin:$PATH"
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$HOME/.cache/search-linux-target}"
cd "$(dirname "$0")/.." || exit 1
SCHEME="${1:-light}"
OUT="${2:-shot-scene.png}"
DATA_DIR="$(mktemp -d /tmp/search-scene.XXXXXX)"
printf '{"spaces_on":true,"keywords":[{"id":"kw-yt","keyword":"yt","template":"https://www.youtube.com/results?search_query=%%s"}]}' >"$DATA_DIR/prefs.json"
cat >"$DATA_DIR/session.json" <<'JSON'
{"tabs":[
 {"url":"https://en.wikipedia.org/wiki/Grid_(graphic_design)","title":"Grid (graphic design) - Wikipedia","space":"00000000-0000-0000-0000-000000000001"},
 {"url":"https://www.are.na/","title":"Are.na Editorial","space":"00000000-0000-0000-0000-000000000001"},
 {"url":"https://commons.wikimedia.org/","title":"Wikimedia Commons","space":"00000000-0000-0000-0000-000000000001"}
],"active":0,"recently_closed":[],
 "spaces":[
  {"id":"00000000-0000-0000-0000-000000000001","name":"Personal","colour":2,"strength":"rich"},
  {"id":"work","name":"Work","colour":1}
 ],"active_space":"00000000-0000-0000-0000-000000000001"}
JSON
Xvfb :99 -screen 0 1280x800x24 >/dev/null 2>&1 &
XVFB_PID=$!
trap 'kill $XVFB_PID 2>/dev/null || true; rm -rf "$DATA_DIR"' EXIT
sleep 1
env -u WAYLAND_DISPLAY DISPLAY=:99 GDK_BACKEND=x11 \
  SEARCH_LINUX_COLOR_SCHEME="$SCHEME" SEARCH_LINUX_DATA_DIR="$DATA_DIR" \
  ${SEARCH_LINUX_LAYOUT_DEBUG:+SEARCH_LINUX_LAYOUT_DEBUG=1} \
  "$CARGO_TARGET_DIR/debug/search-linux" >"$DATA_DIR/app.log" 2>&1 &
APP_PID=$!
sleep 16
if [ -n "${SEARCH_LINUX_CLICK_MENU:-}" ]; then
  env -u WAYLAND_DISPLAY DISPLAY=:99 xdotool mousemove 21 761 click 1
  sleep 2
fi
if [ -n "${SEARCH_LINUX_CLICK_SPACE:-}" ]; then
  env -u WAYLAND_DISPLAY DISPLAY=:99 xdotool mousemove 115 761 click 1
  sleep 1
fi
if [ -n "${SEARCH_LINUX_CLICK_SETTINGS:-}" ]; then
  env -u WAYLAND_DISPLAY DISPLAY=:99 xdotool mousemove 21 761 click 1
  sleep 1
  env -u WAYLAND_DISPLAY DISPLAY=:99 xdotool mousemove 62 696 click 1
  sleep 3
fi
if [ -n "${SEARCH_LINUX_CLICK_XY:-}" ]; then
  # shellcheck disable=SC2086
  env -u WAYLAND_DISPLAY DISPLAY=:99 xdotool mousemove $SEARCH_LINUX_CLICK_XY click 1
  sleep 2
fi
if [ -n "${SEARCH_LINUX_TYPE:-}" ]; then
  env -u WAYLAND_DISPLAY DISPLAY=:99 xdotool key ctrl+l
  sleep 1
  env -u WAYLAND_DISPLAY DISPLAY=:99 xdotool type --delay 40 "$SEARCH_LINUX_TYPE"
  sleep 1
  env -u WAYLAND_DISPLAY DISPLAY=:99 xdotool key Return
  sleep 8
fi
if [ -n "${SEARCH_LINUX_SELECT_DRAG:-}" ]; then
  # shellcheck disable=SC2086
  set -- $SEARCH_LINUX_SELECT_DRAG
  env -u WAYLAND_DISPLAY DISPLAY=:99 xdotool mousemove "$1" "$2" mousedown 1
  sleep 1
  env -u WAYLAND_DISPLAY DISPLAY=:99 xdotool mousemove "$3" "$4"
  sleep 1
  env -u WAYLAND_DISPLAY DISPLAY=:99 xdotool mouseup 1
  sleep 2
fi
if [ -n "${SEARCH_LINUX_RIGHT_CLICK:-}" ]; then
  # shellcheck disable=SC2086
  env -u WAYLAND_DISPLAY DISPLAY=:99 xdotool mousemove $SEARCH_LINUX_RIGHT_CLICK mousedown 3
  sleep 1
  env -u WAYLAND_DISPLAY DISPLAY=:99 xdotool mouseup 3
  sleep 2
fi
env -u WAYLAND_DISPLAY DISPLAY=:99 import -window root "$OUT"
kill $APP_PID 2>/dev/null || true
sleep 1
cat "$DATA_DIR/app.log" 2>/dev/null || true
echo "Wrote $OUT"
