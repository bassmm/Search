#!/usr/bin/env bash
set -eu
cd "$(dirname "$0")/.." || exit 1
export PATH="$HOME/.cargo/bin:$PATH"
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$HOME/.cache/search-linux-target}"
pkill -f search-linux 2>/dev/null || true
pkill Xvfb 2>/dev/null || true
sleep 1
run_case() {
  local name="$1" grain="$2"
  local DATA_DIR
  DATA_DIR="$(mktemp -d /tmp/search-grain.XXXXXX)"
  printf '{"spaces_on":true}' >"$DATA_DIR/prefs.json"
  printf '{"tabs":[{"url":"http://127.0.0.1:8981/","title":"T","space":"work"}],"active":0,"recently_closed":[],"spaces":[{"id":"00000000-0000-0000-0000-000000000001","name":"Personal"},{"id":"work","name":"Work","colour":1,"gradient":{"colours":["#4285F5","#F59E33"],"grain":%s}}],"active_space":"work"}' "$grain" >"$DATA_DIR/session.json"
  Xvfb :116 -screen 0 1280x800x24 >/dev/null 2>&1 &
  local XVFB_PID=$!
  sleep 1
  env -u WAYLAND_DISPLAY DISPLAY=:116 GDK_BACKEND=x11 \
    SEARCH_LINUX_COLOR_SCHEME=light SEARCH_LINUX_DATA_DIR="$DATA_DIR" \
    "$CARGO_TARGET_DIR/debug/search-linux" >"$DATA_DIR/app.log" 2>&1 &
  local APP_PID=$!
  sleep 12
  env -u WAYLAND_DISPLAY DISPLAY=:116 import -window root "shot-grain-$name.png"
  kill $APP_PID 2>/dev/null || true
  kill $XVFB_PID 2>/dev/null || true
  sleep 1
  echo "$name sidebar stddev:"
  convert "shot-grain-$name.png" -crop 150x300+10+250 +repage -colorspace Gray -format "%[fx:standard_deviation]\n" info: 2>/dev/null || true
  echo "$name grain png: $(ls $DATA_DIR/grain-*.png 2>/dev/null)"
}
mkdir -p /tmp/grainpage
printf '<!doctype html><title>T</title>hello' > /tmp/grainpage/index.html
(cd /tmp/grainpage && python3 -m http.server 8981 >/dev/null 2>&1 &)
sleep 1
run_case on true
run_case off false
pkill -f "http.server 8981" 2>/dev/null || true