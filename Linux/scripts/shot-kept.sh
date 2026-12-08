#!/usr/bin/env bash
set -eu
cd "$(dirname "$0")/.." || exit 1
export PATH="$HOME/.cargo/bin:$PATH"
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$HOME/.cache/search-linux-target}"
pkill -f search-linux 2>/dev/null || true
pkill -f "http.server 8978" 2>/dev/null || true
mkdir -p /tmp/keptpage
cat > /tmp/keptpage/index.html <<'HTML'
<!doctype html><html><head><title>Kept</title></head>
<body><h1 id="out">waiting</h1>
<script>
var v = sessionStorage.getItem('marker');
if (!v) { sessionStorage.setItem('marker', 'here'); document.getElementById('out').textContent = 'FIRST VISIT'; }
else document.getElementById('out').textContent = 'KEPT: ' + v;
</script></body></html>
HTML
(cd /tmp/keptpage && python3 -m http.server 8978 >/dev/null 2>&1 &)
sleep 1
DATA_DIR="$(mktemp -d /tmp/search-kept.XXXXXX)"
printf '{}' >"$DATA_DIR/prefs.json"
printf '{"tabs":[{"url":"http://127.0.0.1:8978/","title":"Kept","space":""}],"active":0,"recently_closed":[],"spaces":[],"active_space":""}' >"$DATA_DIR/session.json"
Xvfb :111 -screen 0 1280x800x24 >/dev/null 2>&1 &
XVFB_PID=$!
trap 'kill $XVFB_PID 2>/dev/null || true; pkill -f search-linux 2>/dev/null || true; pkill -f "http.server 8978" 2>/dev/null || true; echo "kept $DATA_DIR"' EXIT
sleep 1
env -u WAYLAND_DISPLAY DISPLAY=:111 GDK_BACKEND=x11 \
  SEARCH_LINUX_COLOR_SCHEME=light SEARCH_LINUX_DATA_DIR="$DATA_DIR" \
  SEARCH_LINUX_SLEEP_NOW=1 SEARCH_LINUX_WAKE_AFTER=1 \
  "$CARGO_TARGET_DIR/debug/search-linux" >"$DATA_DIR/app.log" 2>&1 &
sleep 14
env -u WAYLAND_DISPLAY DISPLAY=:111 import -window root shot-kept.png
echo done