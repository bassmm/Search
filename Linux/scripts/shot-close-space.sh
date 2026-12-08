#!/usr/bin/env bash
set -eu
cd "$(dirname "$0")/.." || exit 1
export PATH="$HOME/.cargo/bin:$PATH"
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$HOME/.cache/search-linux-target}"
pkill -f search-linux 2>/dev/null || true
pkill Xvfb 2>/dev/null || true
sleep 1
DATA_DIR="$(mktemp -d /tmp/search-close2.XXXXXX)"
printf '{"spaces_on":true}' >"$DATA_DIR/prefs.json"
cat >"$DATA_DIR/session.json" <<'JSON'
{"tabs":[
 {"url":"http://127.0.0.1:8980/","title":"T","space":"work"}
],"active":0,"recently_closed":[],
 "spaces":[
  {"id":"00000000-0000-0000-0000-000000000001","name":"Personal"},
  {"id":"work","name":"Work","colour":1}
 ],"active_space":"work"}
JSON
mkdir -p /tmp/closepage
printf '<!doctype html><title>T</title>hello' > /tmp/closepage/index.html
(cd /tmp/closepage && python3 -m http.server 8980 >/dev/null 2>&1 &)
mkdir -p "$DATA_DIR/spaces/work/storage"
echo keepme > "$DATA_DIR/spaces/work/storage/pref"
Xvfb :115 -screen 0 1280x800x24 >/dev/null 2>&1 &
XVFB_PID=$!
trap 'kill $XVFB_PID 2>/dev/null || true; pkill -f search-linux 2>/dev/null || true; pkill -f "http.server 8980" 2>/dev/null || true; echo "kept $DATA_DIR"' EXIT
sleep 1
run_app() {
  local envs="$1"
  env -u WAYLAND_DISPLAY DISPLAY=:115 GDK_BACKEND=x11 \
    SEARCH_LINUX_COLOR_SCHEME=light SEARCH_LINUX_DATA_DIR="$DATA_DIR" $envs \
    "$CARGO_TARGET_DIR/debug/search-linux" >"$DATA_DIR/app.log" 2>&1 &
}
run_app "SEARCH_LINUX_CLOSE_SPACE=work"
sleep 14
pkill -f search-linux || true
sleep 2
echo "after close + quit:"
find "$DATA_DIR/spaces" | head -10
run_app ""
sleep 10
pkill -f search-linux || true
sleep 1
echo "after relaunch sweep:"
find "$DATA_DIR/spaces" 2>/dev/null || echo "(spaces dir gone)"