#!/usr/bin/env bash
set -eu
cd "$(dirname "$0")/.." || exit 1
export PATH="$HOME/.cargo/bin:$PATH"
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$HOME/.cache/search-linux-target}"
pkill -f search-linux 2>/dev/null || true
pkill Xvfb 2>/dev/null || true
sleep 1
mkdir -p /tmp/clickpage
printf '<!doctype html><title>Work</title><h1>WORK PAGE</h1>' > /tmp/clickpage/b.html
(cd /tmp/clickpage && python3 -m http.server 8981 >/dev/null 2>&1 &)
sleep 1
DATA_DIR="$PWD/.click13-data"
rm -rf "$DATA_DIR"; mkdir -p "$DATA_DIR"
printf '{"spaces_on":true}' >"$DATA_DIR/prefs.json"
printf '{"tabs":[{"url":"http://127.0.0.1:8981/b.html","title":"Work","space":"w1"}],"active":0,"recently_closed":[],"spaces":[{"id":"w1","name":"Work"}],"active_space":"w1"}' >"$DATA_DIR/session.json"
Xvfb :127 -screen 0 1280x800x24 >/dev/null 2>&1 &
XVFB_PID=$!
trap 'kill $XVFB_PID 2>/dev/null || true; pkill -f search-linux 2>/dev/null || true; pkill -f "http.server 8981" 2>/dev/null || true' EXIT
sleep 1
D=:127
export DISPLAY=$D
env -u WAYLAND_DISPLAY DISPLAY=$D GDK_BACKEND=x11 \
  SEARCH_LINUX_COLOR_SCHEME=light SEARCH_LINUX_DATA_DIR="$DATA_DIR" \
  "$CARGO_TARGET_DIR/debug/search-linux" >"$DATA_DIR/app.log" 2>&1 &
sleep 12
shot() { env -u WAYLAND_DISPLAY DISPLAY=$D import -window root "clicks-$1.png"; }
click() { xdotool mousemove --sync "$1" "$2" click 1; sleep 2; }
click 24 696
shot 62-popover-again
click 115 508
sleep 6
shot 63-after-folder-click
echo "--- visible windows:"
xdotool search --onlyvisible --name '.*' getwindowname %@ 2>/dev/null || true
echo "--- log tail:"
tail -5 "$DATA_DIR/app.log" || true
echo done