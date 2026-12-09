#!/usr/bin/env bash
set -eu
cd "$(dirname "$0")/.." || exit 1
export PATH="$HOME/.cargo/bin:$PATH"
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$HOME/.cache/search-linux-target}"
pkill -f search-linux 2>/dev/null || true
pkill Xvfb 2>/dev/null || true
sleep 1
mkdir -p /tmp/clickpage
printf '<!doctype html><title>Article</title><article><h1>An Article</h1><p>First paragraph of the article with enough words to read well and enjoy.</p><p>Second paragraph of the article with more detail and depth for the reader.</p><p>Third paragraph closing the piece, written so extraction has plenty to keep.</p></article>' > /tmp/clickpage/a.html
(cd /tmp/clickpage && python3 -m http.server 8981 >/dev/null 2>&1 &)
sleep 1
DATA_DIR="$PWD/.click10-data"
rm -rf "$DATA_DIR"; mkdir -p "$DATA_DIR"
printf '{"spaces_on":true}' >"$DATA_DIR/prefs.json"
printf '{"tabs":[{"url":"http://127.0.0.1:8981/a.html","title":"Article","space":"w1"}],"active":0,"recently_closed":[],"spaces":[{"id":"w1","name":"Work"}],"active_space":"w1"}' >"$DATA_DIR/session.json"
Xvfb :124 -screen 0 1280x800x24 >/dev/null 2>&1 &
XVFB_PID=$!
trap 'kill $XVFB_PID 2>/dev/null || true; pkill -f search-linux 2>/dev/null || true; pkill -f "http.server 8981" 2>/dev/null || true' EXIT
sleep 1
D=:124
export DISPLAY=$D
env -u WAYLAND_DISPLAY DISPLAY=$D GDK_BACKEND=x11 \
  SEARCH_LINUX_COLOR_SCHEME=light SEARCH_LINUX_DATA_DIR="$DATA_DIR" \
  "$CARGO_TARGET_DIR/debug/search-linux" >"$DATA_DIR/app.log" 2>&1 &
sleep 12
shot() { env -u WAYLAND_DISPLAY DISPLAY=$D import -window root "clicks-$1.png"; }
click() { xdotool mousemove --sync "$1" "$2" click 1; sleep 2; }
shot 55-baseline-space
xdotool key ctrl+l; sleep 1
click 985 82
sleep 3
shot 56-reader2
xdotool key Escape; sleep 1
click 28 62
shot 57-spacemenu
echo "--- reader log lines:"
grep -i reader "$DATA_DIR/app.log" || echo "(none)"
echo done