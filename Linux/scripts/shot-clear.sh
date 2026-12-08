#!/usr/bin/env bash
set -eu
export PATH="$HOME/.cargo/bin:$PATH"
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$HOME/.cache/search-linux-target}"
cd "$(dirname "$0")/.." || exit 1
python3 scripts/shot-clear-server.py &
SERVER_PID=$!
Xvfb :99 -screen 0 1280x800x24 >/dev/null 2>&1 &
XVFB_PID=$!
cleanup() {
    kill $SERVER_PID $XVFB_PID 2>/dev/null || true
}
trap cleanup EXIT
sleep 2
run_app() {
    local url="$1"; local extra="$2"; local secs="$3"
    local data_dir
    data_dir="$(mktemp -d /tmp/search-clear.XXXXXX)"
    env -u WAYLAND_DISPLAY DISPLAY=:99 GDK_BACKEND=x11 \
      SEARCH_LINUX_HOME_URL="$url" $extra \
      SEARCH_LINUX_COLOR_SCHEME=light SEARCH_LINUX_DATA_DIR="$data_dir" \
      "$CARGO_TARGET_DIR/debug/search-linux" >"$data_dir/app.log" 2>&1 &
    local pid=$!
    sleep "$secs"
    kill $pid 2>/dev/null || true
    sleep 1
    echo "kept $data_dir"
}
# Plant the cookie and storage value, then quit so they persist.
run_app "http://127.0.0.1:8777/set" "" 10
# Show them, clear site data after the load (the environment hook
# stands in for the Privacy button), and screenshot the reloaded
# page: both should read back empty.
run_app "http://127.0.0.1:8777/show" "SEARCH_LINUX_CLEAR_DATA=1" 26 &
RUN2=$!
sleep 24
env -u WAYLAND_DISPLAY DISPLAY=:99 import -window root shot-clear.png
wait $RUN2 2>/dev/null || true
echo "Wrote shot-clear.png"
