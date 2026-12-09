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
printf '<!doctype html><title>Other</title><h1>OTHER PAGE</h1>' > /tmp/clickpage/c.html
printf '<!doctype html><title>Article</title><article><h1>An Article</h1><p>First paragraph of the article with enough words to read well.</p><p>Second paragraph of the article with more detail and depth.</p><p>Third paragraph closing the piece for the reader.</p></article>' > /tmp/clickpage/a.html
(cd /tmp/clickpage && python3 -m http.server 8981 >/dev/null 2>&1 &)
sleep 1
DATA_DIR="$(mktemp -d /tmp/search-clicks9.XXXXXX)"
printf '{}' >"$DATA_DIR/prefs.json"
printf '{"tabs":[{"url":"http://127.0.0.1:8981/b.html","title":"Work","space":""}],"active":0,"recently_closed":[],"spaces":[],"active_space":""}' >"$DATA_DIR/session.json"
Xvfb :123 -screen 0 1280x800x24 >/dev/null 2>&1 &
XVFB_PID=$!
trap 'kill $XVFB_PID 2>/dev/null || true; pkill -f search-linux 2>/dev/null || true; pkill -f "http.server 8981" 2>/dev/null || true; echo "DATA_DIR=$DATA_DIR"' EXIT
sleep 1
D=:123
export DISPLAY=$D
env -u WAYLAND_DISPLAY DISPLAY=$D GDK_BACKEND=x11 \
  SEARCH_LINUX_COLOR_SCHEME=light SEARCH_LINUX_DATA_DIR="$DATA_DIR" \
  "$CARGO_TARGET_DIR/debug/search-linux" >"$DATA_DIR/app.log" 2>&1 &
sleep 12
shot() { env -u WAYLAND_DISPLAY DISPLAY=$D import -window root "clicks-$1.png"; }
click() { xdotool mousemove --sync "$1" "$2" click 1; sleep 2; }
click 115 760
shot 50-settings-open
click 115 760
shot 51-settings-closed
xdotool key ctrl+l; sleep 1
xdotool type --delay 30 "http://127.0.0.1:8981/c.html"; sleep 1
xdotool key Return; sleep 4
click 100 30
shot 52-after-back
click 135 30
shot 53-after-forward
xdotool key ctrl+l; sleep 1
xdotool type --delay 30 "http://127.0.0.1:8981/a.html"; sleep 1
xdotool key Return; sleep 4
xdotool key ctrl+l; sleep 1
click 985 82
shot 54-reader
echo done