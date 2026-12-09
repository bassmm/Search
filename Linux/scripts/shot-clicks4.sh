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
DATA_DIR="$(mktemp -d /tmp/search-clicks4.XXXXXX)"
printf '{}' >"$DATA_DIR/prefs.json"
printf '{"tabs":[{"url":"http://127.0.0.1:8981/b.html","title":"Work","space":""}],"active":0,"recently_closed":[],"spaces":[],"active_space":""}' >"$DATA_DIR/session.json"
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
click 45 718
xdotool key ctrl+l; sleep 1
xdotool type --delay 30 "127.0.0.1:8981/a.html"
sleep 1
xdotool key Return; sleep 4
shot 20-nav
click 20 760
shot 21-bookmarks
xdotool key Escape; sleep 1
click 110 760
sleep 3
click 660 150
sleep 1
click 300 105
sleep 5
shot 22-duskdark
xdotool key alt+F4; sleep 2
shot 23-darkmain
xdotool mousemove --sync 100 75 click 3; sleep 2
shot 24-tabmenu
grep -o '"dusk":[^,]*' "$DATA_DIR/prefs.json" || cat "$DATA_DIR/prefs.json"
echo done