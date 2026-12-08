#!/usr/bin/env bash
set -eu
cd "$(dirname "$0")/.." || exit 1
export PATH="$HOME/.cargo/bin:$PATH"
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$HOME/.cache/search-linux-target}"
pkill -f search-linux 2>/dev/null || true
pkill -f "http.server 8979" 2>/dev/null || true
mkdir -p /tmp/typedpage
cat > /tmp/typedpage/partner.html <<'HTML'
<!doctype html><html><head><title>Partner</title></head>
<body><h1>Partner pane</h1><input id="i" type="text">
<script>setInterval(function(){ document.getElementById('i').value = 'typed-in-partner'; }, 400);</script>
</body></html>
HTML
cat > /tmp/typedpage/primary.html <<'HTML'
<!doctype html><html><head><title>Primary</title></head>
<body><h1>Primary pane</h1>
<script>var t = Date.now(); while (Date.now() - t < 3000) {}</script>
</body></html>
HTML
(cd /tmp/typedpage && python3 -m http.server 8979 >/dev/null 2>&1 &)
sleep 1
DATA_DIR="$(mktemp -d /tmp/search-typed2.XXXXXX)"
printf '{}' >"$DATA_DIR/prefs.json"
printf '{"tabs":[{"url":"http://127.0.0.1:8979/primary.html","title":"Primary","space":"","split_url":"http://127.0.0.1:8979/partner.html"}],"active":0,"recently_closed":[],"spaces":[],"active_space":""}' >"$DATA_DIR/session.json"
Xvfb :113 -screen 0 1280x800x24 >/dev/null 2>&1 &
XVFB_PID=$!
trap 'kill $XVFB_PID 2>/dev/null || true; pkill -f search-linux 2>/dev/null || true; pkill -f "http.server 8979" 2>/dev/null || true; echo "kept $DATA_DIR"' EXIT
sleep 1
env -u WAYLAND_DISPLAY DISPLAY=:113 GDK_BACKEND=x11 \
  SEARCH_LINUX_COLOR_SCHEME=light SEARCH_LINUX_DATA_DIR="$DATA_DIR" \
  SEARCH_LINUX_SLEEP_NOW=1 \
  "$CARGO_TARGET_DIR/debug/search-linux" >"$DATA_DIR/app.log" 2>&1 &
sleep 13
env -u WAYLAND_DISPLAY DISPLAY=:113 import -window root shot-split-typed.png
echo done