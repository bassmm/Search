#!/usr/bin/env bash
# Tab drag reorder probe: drag the first tab down past the
# third and check the saved session order.
set -u
cd /mnt/c/Users/Bassam/Code/Search/Linux
BIN="$HOME/.cache/search-linux-target/debug/search-linux"
mkdir -p probe-out
pkill -f search-linux 2>/dev/null; pkill Xvfb 2>/dev/null
sleep 1
rm -rf /tmp/drag-data
mkdir -p /tmp/drag-data
cat > /tmp/drag-data/session.json <<'JSON'
{"tabs":[
 {"url":"https://example.com/alpha","title":"Alpha","space":"00000000-0000-0000-0000-000000000001"},
 {"url":"https://example.com/bravo","title":"Bravo","space":"00000000-0000-0000-0000-000000000001"},
 {"url":"https://example.com/charlie","title":"Charlie","space":"00000000-0000-0000-0000-000000000001"},
 {"url":"https://example.com/delta","title":"Delta","space":"00000000-0000-0000-0000-000000000001"}
],"active":0,"recently_closed":[],
 "spaces":[{"id":"00000000-0000-0000-0000-000000000001","name":"Personal","colour":2}],
 "active_space":"00000000-0000-0000-0000-000000000001"}
JSON
Xvfb :99 -screen 0 1280x800x24 >/dev/null 2>&1 &
sleep 1
env -u WAYLAND_DISPLAY DISPLAY=:99 GDK_BACKEND=x11 SEARCH_LINUX_DATA_DIR=/tmp/drag-data \
  "$BIN" >/tmp/drag-app.log 2>&1 &
sleep 12
export DISPLAY=:99
unset WAYLAND_DISPLAY
import -window root probe-out/tabdrag-before.png
xdotool mousemove 120 86 mousedown 1
sleep 1
xdotool mousemove 120 110
sleep 1
xdotool mousemove 120 140
sleep 1
xdotool mousemove 120 152
sleep 1
xdotool mouseup 1
sleep 2
import -window root probe-out/tabdrag-after.png
echo "--- session order ---"
python3 -c "import json; d=json.load(open('/tmp/drag-data/session.json')); print([t['title'] for t in d['tabs']])" 2>/dev/null || cat /tmp/drag-data/session.json
pkill -f search-linux 2>/dev/null; pkill Xvfb 2>/dev/null
true
