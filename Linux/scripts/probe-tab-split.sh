#!/usr/bin/env bash
# Split-on-drop probe: drag Bravo onto the front page's right
# (SPLIT_SIDE=right) or left side; screenshot + session check.
set -u
cd /mnt/c/Users/Bassam/Code/Search/Linux
BIN="$HOME/.cache/search-linux-target/debug/search-linux"
mkdir -p probe-out
pkill -f search-linux 2>/dev/null; pkill Xvfb 2>/dev/null
sleep 1
rm -rf /tmp/split-data
mkdir -p /tmp/split-data
cat > /tmp/split-data/session.json <<'JSON'
{"tabs":[
 {"url":"https://example.com/alpha","title":"Alpha","space":"00000000-0000-0000-0000-000000000001"},
 {"url":"https://www.rust-lang.org/","title":"Bravo","space":"00000000-0000-0000-0000-000000000001"}
],"active":0,"recently_closed":[],
 "spaces":[{"id":"00000000-0000-0000-0000-000000000001","name":"Personal","colour":2}],
 "active_space":"00000000-0000-0000-0000-000000000001"}
JSON
Xvfb :99 -screen 0 1280x800x24 >/dev/null 2>&1 &
sleep 1
env -u WAYLAND_DISPLAY DISPLAY=:99 GDK_BACKEND=x11 SEARCH_LINUX_DATA_DIR=/tmp/split-data \
  "$BIN" >/tmp/split-app.log 2>&1 &
sleep 12
export DISPLAY=:99
unset WAYLAND_DISPLAY
SIDE="${SPLIT_SIDE:-right}"
if [ "$SIDE" = "right" ]; then DX=950; else DX=350; fi
xdotool mousemove 120 112 mousedown 1
sleep 1
xdotool mousemove 300 200
sleep 1
xdotool mousemove 600 320
sleep 1
xdotool mousemove $DX 400
sleep 1
xdotool mouseup 1
sleep 4
import -window root probe-out/tabsplit-$SIDE.png
echo "--- session ---"
python3 -c "
import json
d=json.load(open('/tmp/split-data/session.json'))
for t in d['tabs']: print(t['title'], '| split:', t.get('split_url',''))
print('recent:', [t['title'] for t in d.get('recently_closed',[])])
" 2>/dev/null || cat /tmp/split-data/session.json
pkill -f search-linux 2>/dev/null; pkill Xvfb 2>/dev/null
true
