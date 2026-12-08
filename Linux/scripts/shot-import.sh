#!/usr/bin/env bash
# Screenshot the import window against fabricated Chromium and
# Firefox profiles in a throwaway HOME, and run the import.
set -eu
export PATH="$HOME/.cargo/bin:$PATH"
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$HOME/.cache/search-linux-target}"
cd "$(dirname "$0")/.." || exit 1
FAKE_HOME="$(mktemp -d /tmp/search-import-home.XXXXXX)"
DATA_DIR="$(mktemp -d /tmp/search-import-data.XXXXXX)"
mkdir -p "$FAKE_HOME/.config/chromium/Default" \
         "$FAKE_HOME/.mozilla/firefox/abc.default-release"

cat > "$FAKE_HOME/.config/chromium/Local State" <<'JSON'
{"os_crypt":{"encrypted_key":""}}
JSON
cat > "$FAKE_HOME/.config/chromium/Default/Bookmarks" <<'JSON'
{"roots":{"bookmark_bar":{"children":[
  {"type":"url","name":"Example","url":"https://example.com/"},
  {"type":"folder","name":"Dev","children":[
    {"type":"url","name":"Docs","url":"https://docs.example/"}]}]},
  "other":{"children":[{"type":"url","name":"Other","url":"https://other.example/"}]},
  "synced":{"children":[]}}}
JSON
cat > "$FAKE_HOME/.mozilla/firefox/profiles.ini" <<'INI'
[Profile0]
Name=default-release
Path=abc.default-release
INI

python3 - "$FAKE_HOME" <<'PY'
import sqlite3, sys
home = sys.argv[1]
db = sqlite3.connect(f"{home}/.config/chromium/Default/History")
db.execute("CREATE TABLE urls (id INTEGER PRIMARY KEY, url TEXT, title TEXT, visit_count INTEGER, last_visit_time INTEGER)")
db.execute("INSERT INTO urls VALUES (1, 'https://chromium.example/', 'Chromium Example', 3, 13350000000000000)")
db.commit(); db.close()

db = sqlite3.connect(f"{home}/.config/chromium/Default/Login Data")
db.execute("CREATE TABLE logins (origin_url TEXT, username_value TEXT, password_value BLOB, blacklisted_by_user INTEGER, date_last_used INTEGER)")
db.commit(); db.close()

db = sqlite3.connect(f"{home}/.mozilla/firefox/abc.default-release/places.sqlite")
db.execute("CREATE TABLE moz_places (id INTEGER PRIMARY KEY, url TEXT, title TEXT, visit_count INTEGER, hidden INTEGER, last_visit_date INTEGER)")
db.execute("CREATE TABLE moz_bookmarks (id INTEGER PRIMARY KEY, type INTEGER, fk INTEGER, parent INTEGER, position INTEGER, title TEXT, guid TEXT)")
db.execute("INSERT INTO moz_places VALUES (1, 'https://example.com/', 'Example', 5, 0, 1700000000000000)")
db.execute("INSERT INTO moz_places VALUES (2, 'https://mozilla.example/', 'Mozilla Example', 2, 0, 1690000000000000)")
db.execute("INSERT INTO moz_bookmarks VALUES (3, 2, NULL, 0, 0, '', 'toolbar_____')")
db.execute("INSERT INTO moz_bookmarks VALUES (4, 2, NULL, 0, 0, '', 'menu________')")
db.execute("INSERT INTO moz_bookmarks VALUES (10, 1, 1, 3, 0, 'Example', 'site________a')")
db.execute("INSERT INTO moz_bookmarks VALUES (11, 1, 2, 4, 0, 'Mozilla Example', 'site________b')")
db.commit(); db.close()
PY

Xvfb :99 -screen 0 1280x800x24 >/dev/null 2>&1 &
XVFB_PID=$!
trap 'kill $XVFB_PID 2>/dev/null || true; rm -rf "$FAKE_HOME" "$DATA_DIR"' EXIT
sleep 1

env -u WAYLAND_DISPLAY DISPLAY=:99 GDK_BACKEND=x11 HOME="$FAKE_HOME" \
  SEARCH_LINUX_COLOR_SCHEME=light SEARCH_LINUX_DATA_DIR="$DATA_DIR" \
  SEARCH_LINUX_SHOW_IMPORT=1 SEARCH_LINUX_IMPORT_TEST=1 \
  "$CARGO_TARGET_DIR/debug/search-linux" >"$DATA_DIR/app.log" 2>&1 &
APP_PID=$!
sleep 12

env -u WAYLAND_DISPLAY DISPLAY=:99 import -window root shot-import.png
kill $APP_PID 2>/dev/null || true
echo "--- import log lines ---"
grep -i import "$DATA_DIR/app.log" || true
echo "--- merged files ---"
ls "$DATA_DIR"
grep -o '"url": "[^"]*"' "$DATA_DIR/bookmarks.json" 2>/dev/null | head -6 || true
echo "Wrote shot-import.png"
