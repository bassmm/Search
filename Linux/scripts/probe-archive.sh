#!/usr/bin/env bash
# Closing + archive exploratory probe: seed tabs last looked at
# 13 hours ago with tab_life 12h; launch closes the unkept ones
# into the archive; capture sidebar, menu, and panel.
set -u
cd /mnt/c/Users/Bassam/Code/Search/Linux
BIN="$HOME/.cache/search-linux-target/debug/search-linux"
mkdir -p probe-out
pkill -f search-linux 2>/dev/null; pkill Xvfb 2>/dev/null
sleep 1
rm -rf /tmp/arch-data
mkdir -p /tmp/arch-data
NOW=$(date +%s)
OLD=$((NOW - 13*3600))
TODAY=$((NOW - 3600))
printf '{"tab_life":"12h"}' > /tmp/arch-data/prefs.json
cat > /tmp/arch-data/session.json <<JSON
{"tabs":[
 {"url":"https://example.com/front","title":"Front","space":"00000000-0000-0000-0000-000000000001","touched":$NOW},
 {"url":"https://www.rust-lang.org/","title":"Rust","space":"00000000-0000-0000-0000-000000000001","touched":$OLD},
 {"url":"https://example.com/pinned","title":"Pinned","pinned":true,"space":"00000000-0000-0000-0000-000000000001","touched":$OLD},
 {"url":"https://example.com/named","title":"Named Page","name":"Keep me","space":"00000000-0000-0000-0000-000000000001","touched":$OLD},
 {"url":"https://example.com/yesterday","title":"Yesterday Page","space":"00000000-0000-0000-0000-000000000001","touched":$TODAY,"let_go":$((NOW - 26*3600))}
],"active":0,"recently_closed":[],
 "spaces":[{"id":"00000000-0000-0000-0000-000000000001","name":"Personal","colour":2}],
 "active_space":"00000000-0000-0000-0000-000000000001"}
JSON
Xvfb :99 -screen 0 1280x800x24 >/dev/null 2>&1 &
sleep 1
env -u WAYLAND_DISPLAY DISPLAY=:99 GDK_BACKEND=x11 SEARCH_LINUX_DATA_DIR=/tmp/arch-data \
  "$BIN" >/tmp/arch-app.log 2>&1 &
sleep 14
export DISPLAY=:99
unset WAYLAND_DISPLAY
import -window root probe-out/arch-after-launch.png
echo "--- archive.json ---"
cat /tmp/arch-data/archive.json 2>/dev/null || echo "(none)"
echo "--- session urls ---"
grep -o '"url": "[^"]*"' /tmp/arch-data/session.json 2>/dev/null || true
xdotool mousemove 21 761 click 1
sleep 1
import -window root probe-out/arch-menu.png
xdotool mousemove 110 564 click 1
sleep 2
import -window root probe-out/arch-panel.png
xdotool mousemove 120 462 click 1
sleep 4
import -window root probe-out/arch-reopened.png
echo "--- archive after reopen ---"
cat /tmp/arch-data/archive.json 2>/dev/null || echo "(none)"
echo "--- app log tail ---"
tail -5 /tmp/arch-app.log || true
pkill -f search-linux 2>/dev/null; pkill Xvfb 2>/dev/null
true
