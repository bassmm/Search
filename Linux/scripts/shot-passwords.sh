#!/usr/bin/env bash
# Screenshot the password fill and the Passwords window, against
# the fake Secret Service (scripts/fake-secrets.py) and a local
# sign-in page. Usage: shot-passwords.sh [fill|panel] [light|dark]
set -eu
export PATH="$HOME/.cargo/bin:$PATH"
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$HOME/.cache/search-linux-target}"
MODE="${1:-fill}"
SCHEME="${2:-light}"
OUT="shot-passwords-$MODE.png"
cd "$(dirname "$0")/.." || exit 1
DATA_DIR="$(mktemp -d /tmp/search-pass.XXXXXX)"
SITE_DIR="$(mktemp -d /tmp/search-pass-site.XXXXXX)"
cat > "$SITE_DIR/login.html" <<'HTML'
<!doctype html>
<title>Sign in</title>
<h1>Sign in to Example</h1>
<form method="get" action="/login.html">
  <label>Username <input type="text" name="user" autocomplete="username"></label><br>
  <label>Password <input type="password" name="password" autocomplete="current-password"></label><br>
  <button type="submit">Sign in</button>
</form>
<p>A stand-in sign-in page for the password store test.</p>
HTML

eval "$(dbus-launch --sh-syntax)"
export DBUS_SESSION_BUS_ADDRESS

Xvfb :99 -screen 0 1280x800x24 >/dev/null 2>&1 &
XVFB_PID=$!
python3 scripts/fake-secrets.py >"$DATA_DIR/fake-secrets.log" 2>&1 &
FAKE_PID=$!
python3 -m http.server 8911 --directory "$SITE_DIR" >/dev/null 2>&1 &
SITE_PID=$!
trap 'kill $XVFB_PID $FAKE_PID $SITE_PID $DBUS_SESSION_BUS_PID 2>/dev/null || true; rm -rf "$SITE_DIR"; echo "logs kept in $DATA_DIR"' EXIT
sleep 2

run_app() {
  env -u WAYLAND_DISPLAY DISPLAY=:99 GDK_BACKEND=x11 \
    DBUS_SESSION_BUS_ADDRESS="$DBUS_SESSION_BUS_ADDRESS" \
    SEARCH_LINUX_HOME_URL="http://127.0.0.1:8911/login.html" \
    SEARCH_LINUX_COLOR_SCHEME="$SCHEME" SEARCH_LINUX_DATA_DIR="$DATA_DIR" \
    "$@" "$CARGO_TARGET_DIR/debug/search-linux" >"$DATA_DIR/app-$MODE.log" 2>&1 &
  echo $!
}

if [ "$MODE" = "panel" ]; then
  APP_PID=$(run_app env SEARCH_LINUX_TEST_PASSWORD="alice@example.com:correct-horse-battery-staple")
  sleep 10
  kill $APP_PID 2>/dev/null || true
  sleep 1
  APP_PID=$(run_app env SEARCH_LINUX_SHOW_PASSWORDS=1)
  sleep 10
else
  APP_PID=$(run_app env SEARCH_LINUX_TEST_PASSWORD="alice@example.com:correct-horse-battery-staple")
  sleep 13
fi

env -u WAYLAND_DISPLAY DISPLAY=:99 import -window root "$OUT"
kill $APP_PID 2>/dev/null || true
echo "--- fake service log ---"
cat "$DATA_DIR/fake-secrets.log" 2>/dev/null || true
echo "--- app log (passwords lines) ---"
grep -i password "$DATA_DIR/app-$MODE.log" 2>/dev/null || true
echo "--- app log (tail) ---"
tail -5 "$DATA_DIR/app-$MODE.log" 2>/dev/null || true
echo "Wrote $OUT"
