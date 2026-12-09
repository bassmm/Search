#!/usr/bin/env bash
set -eu
cd "$(dirname "$0")/.." || exit 1
export PATH="$HOME/.cargo/bin:$PATH"
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$HOME/.cache/search-linux-target}"
pkill -f search-linux 2>/dev/null || true
pkill Xvfb 2>/dev/null || true
sleep 1
mkdir -p /tmp/clickpage
LONG="The committee met on Tuesday to discuss the harbour accounts in detail, going through every invoice and grant application before taking a vote on the harbour fees for the coming year, which several members argued should rise in line with inflation while others warned that higher fees would drive the smaller boats away to the neighbouring port entirely."
printf '<!doctype html><title>Article</title><article><h1>An Article</h1><p>%s</p><p>%s</p><p>%s</p></article>' "$LONG" "$LONG" "$LONG" > /tmp/clickpage/a.html
(cd /tmp/clickpage && python3 -m http.server 8981 >/dev/null 2>&1 &)
sleep 1
DATA_DIR="$PWD/.click11-data"
rm -rf "$DATA_DIR"; mkdir -p "$DATA_DIR"
printf '{"spaces_on":true}' >"$DATA_DIR/prefs.json"
printf '{"tabs":[{"url":"http://127.0.0.1:8981/a.html","title":"Article","space":"w1"}],"active":0,"recently_closed":[],"spaces":[{"id":"w1","name":"Work"}],"active_space":"w1"}' >"$DATA_DIR/session.json"
Xvfb :125 -screen 0 1280x800x24 >/dev/null 2>&1 &
XVFB_PID=$!
trap 'kill $XVFB_PID 2>/dev/null || true; pkill -f search-linux 2>/dev/null || true; pkill -f "http.server 8981" 2>/dev/null || true' EXIT
sleep 1
D=:125
export DISPLAY=$D
env -u WAYLAND_DISPLAY DISPLAY=$D GDK_BACKEND=x11 \
  SEARCH_LINUX_COLOR_SCHEME=light SEARCH_LINUX_DATA_DIR="$DATA_DIR" \
  "$CARGO_TARGET_DIR/debug/search-linux" >"$DATA_DIR/app.log" 2>&1 &
sleep 12
shot() { env -u WAYLAND_DISPLAY DISPLAY=$D import -window root "clicks-$1.png"; }
click() { xdotool mousemove --sync "$1" "$2" click 1; sleep 2; }
xdotool key ctrl+l; sleep 1
click 985 82
sleep 3
shot 58-reader-long
xdotool key Escape; sleep 1
click 24 696
shot 59-spacepopover
echo "--- reader log lines:"
grep -i reader "$DATA_DIR/app.log" || echo "(none)"
echo done