#!/usr/bin/env bash
# Screenshot a page with a veiled element: the example heading is
# hidden by a seeded hidden.json, so it must not appear.
set -eu
export PATH="$HOME/.cargo/bin:$PATH"
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$HOME/.cache/search-linux-target}"
OUT="${1:-shot-hide.png}"
cd "$(dirname "$0")/.." || exit 1
DATA_DIR="$(mktemp -d /tmp/search-hide.XXXXXX)"
cat > "$DATA_DIR/hidden.json" <<'JSON'
{"by_host":{"example.com":[{"selector":"h1","label":"Heading","note":"","date":1700000000}]}}
JSON

Xvfb :99 -screen 0 1280x800x24 >/dev/null 2>&1 &
XVFB_PID=$!
trap 'kill $XVFB_PID 2>/dev/null || true; rm -rf "$DATA_DIR"' EXIT
sleep 1

env -u WAYLAND_DISPLAY DISPLAY=:99 GDK_BACKEND=x11 SEARCH_LINUX_HOME_URL="https://example.com" \
  SEARCH_LINUX_COLOR_SCHEME="light" SEARCH_LINUX_DATA_DIR="$DATA_DIR" \
  "$CARGO_TARGET_DIR/debug/search-linux" >/dev/null 2>&1 &
APP_PID=$!
sleep 12

env -u WAYLAND_DISPLAY DISPLAY=:99 import -window root "$OUT"
kill $APP_PID 2>/dev/null || true
echo "Wrote $OUT"
