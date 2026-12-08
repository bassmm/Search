#!/usr/bin/env bash
# Prove the bookmarks bar and the history and downloads panels.
# Seeds a throwaway data folder, visits a page so history exists,
# then screenshots each panel over the restored session.
set -eu
export PATH="$HOME/.cargo/bin:$PATH"
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$HOME/.cache/search-linux-target}"
cd "$(dirname "$0")/.." || exit 1
DATA_DIR="$(mktemp -d /tmp/search-panels.XXXXXX)"

cat > "$DATA_DIR/prefs.json" <<'JSON'
{"look":"system","engine":"google","custom_engine":"","blocker_enabled":true,"blocker_paused":[],"bookmarks_bar":true}
JSON
cat > "$DATA_DIR/bookmarks.json" <<'JSON'
{"roots":[{"Site":{"title":"Example","url":"https://example.com/"}},{"Folder":{"title":"Reading","children":[{"Site":{"title":"Rust","url":"https://www.rust-lang.org/"}}]}},{"Site":{"title":"DuckDuckGo","url":"https://duckduckgo.com/"}}]}
JSON
cat > "$DATA_DIR/downloads.json" <<'JSON'
{"records":[{"id":1,"url":"https://example.com/file.zip","filename":"file.zip","path":"/tmp/file.zip","state":"done","error":"","started":1700000000}],"next_id":1}
JSON

Xvfb :99 -screen 0 1280x800x24 >/dev/null 2>&1 &
XVFB_PID=$!
trap 'kill $XVFB_PID 2>/dev/null || true; rm -rf "$DATA_DIR"' EXIT
sleep 1

run_shot() {
  local panel="$1" out="$2"
  env -u WAYLAND_DISPLAY DISPLAY=:99 GDK_BACKEND=x11 SEARCH_LINUX_DATA_DIR="$DATA_DIR" \
    SEARCH_LINUX_HOME_URL="https://example.com" SEARCH_LINUX_OPEN_PANEL="$panel" \
    "$CARGO_TARGET_DIR/debug/search-linux" >/dev/null 2>&1 &
  local pid=$!
  sleep 12
  env -u WAYLAND_DISPLAY DISPLAY=:99 import -window root "$OUT_DIR/$out"
  kill $pid 2>/dev/null || true
  wait $pid 2>/dev/null || true
}

OUT_DIR="$DATA_DIR"
run_shot "" shot-bar.png
run_shot "history" shot-history-panel.png
run_shot "downloads" shot-downloads-panel.png
cp "$DATA_DIR"/shot-*.png ./
echo "Wrote shot-bar.png, shot-history-panel.png, shot-downloads-panel.png"
