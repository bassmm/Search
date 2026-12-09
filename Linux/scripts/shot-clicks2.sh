#!/usr/bin/env bash
set -eu
cd "$(dirname "$0")/.." || exit 1
export PATH="$HOME/.cargo/bin:$PATH"
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$HOME/.cache/search-linux-target}"
pkill -f search-linux 2>/dev/null || true
pkill Xvfb 2>/dev/null || true
sleep 1
mkdir -p /tmp/clickpage
printf '<!doctype html><title>Personal</title><h1>PERSONAL PAGE</h1>' > /tmp/clickpage/a.html
printf '<!doctype html><title>Work</title><h1>WORK PAGE</h1>' > /tmp/clickpage/b.html
(cd /tmp/clickpage && python3 -m http.server 8981 >/dev/null 2>&1 &)
sleep 1
DATA_DIR="$(mktemp -d /tmp/search-clicks2.XXXXXX)"
printf '{"spaces_on":true}' >"$DATA_DIR/prefs.json"
cat >"$DATA_DIR/session.json" <<'JSON'
{"tabs":[
 {"url":"http://127.0.0.1:8981/a.html","title":"Personal","space":""},
 {"url":"http://127.0.0.1:8981/b.html","title":"Work","space":"work"}
],"active":1,"recently_closed":[],
 "spaces":[
  {"id":"00000000-0000-0000-0000-000000000001","name":"Personal"},
  {"id":"work","name":"Work","colour":1}
 ],"active_space":"work"}
JSON
Xvfb :120 -screen 0 1280x800x24 >/dev/null 2>&1 &
XVFB_PID=$!
trap 'kill $XVFB_PID 2>/dev/null || true; pkill -f search-linux 2>/dev/null || true; pkill -f "http.server 8981" 2>/dev/null || true; echo "DATA_DIR=$DATA_DIR"' EXIT
sleep 1
D=:120
export DISPLAY=$D
env -u WAYLAND_DISPLAY DISPLAY=$D GDK_BACKEND=x11 \
  SEARCH_LINUX_COLOR_SCHEME=light SEARCH_LINUX_DATA_DIR="$DATA_DIR" \
  "$CARGO_TARGET_DIR/debug/search-linux" >"$DATA_DIR/app.log" 2>&1 &
sleep 12
shot() { env -u WAYLAND_DISPLAY DISPLAY=$D import -window root "clicks-$1.png"; }
click() { xdotool mousemove --sync "$1" "$2" click 1; sleep 2; }
open_menu() { click 24 695; }
px() { convert "clicks-$1.png" -format "%[pixel:p{100,400}] %[pixel:p{700,770}]\n" info: 2>/dev/null || true; }
open_menu
click 198 425
xdotool key Escape; sleep 1
shot 4-orange
echo "orange:"; px 4-orange
open_menu
click 185 520
xdotool key Escape; sleep 1
shot 5-rich
echo "rich:"; px 5-rich
open_menu
click 278 568
xdotool key Escape; sleep 1
shot 6-lagoon
echo "lagoon:"; px 6-lagoon
open_menu
click 110 568
xdotool key Escape; sleep 1
shot 7-off
echo "off:"; px 7-off
python3 -c "import json; s=json.load(open('$DATA_DIR/session.json')); print(s['spaces'])"
echo done