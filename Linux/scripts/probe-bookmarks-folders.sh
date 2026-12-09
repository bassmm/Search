#!/usr/bin/env bash
# Bookmarks folders live probe stage A: seed tree, open panel,
# make a folder via the footer question, collapse Tech, open
# the remove confirmation for Tech.
set -u
cd /mnt/c/Users/Bassam/Code/Search/Linux
BIN="$HOME/.cache/search-linux-target/debug/search-linux"
mkdir -p probe-out
pkill -f search-linux 2>/dev/null; pkill Xvfb 2>/dev/null
sleep 1
rm -rf /tmp/bm-data
mkdir -p /tmp/bm-data
cat > /tmp/bm-data/bookmarks.json <<'JSON'
{"roots":[
 {"Site":{"title":"Example","url":"https://example.com/"}},
 {"Folder":{"title":"Tech","children":[
   {"Site":{"title":"Rust","url":"https://www.rust-lang.org/"}},
   {"Folder":{"title":"Empty","children":[]}}
 ]}}
]}
JSON
Xvfb :99 -screen 0 1280x800x24 >/dev/null 2>&1 &
sleep 1
env -u WAYLAND_DISPLAY DISPLAY=:99 GDK_BACKEND=x11 SEARCH_LINUX_DATA_DIR=/tmp/bm-data \
  "$BIN" >/tmp/bm-app.log 2>&1 &
sleep 10
export DISPLAY=:99
unset WAYLAND_DISPLAY
xdotool mousemove 21 761 click 1
sleep 1
xdotool mousemove 85 520 click 1
sleep 2
xdotool mousemove 62 696 click 1
sleep 1
import -window root probe-out/bm-ask.png
xdotool type --delay 40 "Travel"
sleep 1
xdotool key Return
sleep 1
import -window root probe-out/bm-made.png
echo "--- json after make ---"
cat /tmp/bm-data/bookmarks.json
xdotool mousemove 32 485 click 1
sleep 1
import -window root probe-out/bm-collapsed.png
xdotool mousemove 32 485 click 1
sleep 1
xdotool mousemove 366 485 click 1
sleep 2
import -window root probe-out/bm-confirm.png
xdotool mousemove 185 77 click 1
sleep 1
import -window root probe-out/bm-removed.png
echo "--- json after remove ---"
cat /tmp/bm-data/bookmarks.json
echo "--- app log tail ---"
tail -5 /tmp/bm-app.log || true
pkill -f search-linux 2>/dev/null; pkill Xvfb 2>/dev/null
true
