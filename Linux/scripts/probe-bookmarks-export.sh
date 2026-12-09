#!/usr/bin/env bash
# Export Bookmarks live probe: under a session bus so the file
# portal answers, export to the seeded downloads folder.
set -u
cd /mnt/c/Users/Bassam/Code/Search/Linux
BIN="$HOME/.cache/search-linux-target/debug/search-linux"
mkdir -p probe-out
pkill -f search-linux 2>/dev/null; pkill Xvfb 2>/dev/null
sleep 1
rm -rf /tmp/bm-data
mkdir -p /tmp/bm-data/Downloads
printf '{"downloads_dir":"/tmp/bm-data/Downloads"}' > /tmp/bm-data/prefs.json
cat > /tmp/bm-data/bookmarks.json <<'JSON'
{"roots":[
 {"Site":{"title":"Example","url":"https://example.com/"}},
 {"Folder":{"title":"Tech","children":[
   {"Site":{"title":"Rust","url":"https://www.rust-lang.org/"}}
 ]}}
]}
JSON
Xvfb :99 -screen 0 1280x800x24 >/dev/null 2>&1 &
sleep 1
env -u WAYLAND_DISPLAY DISPLAY=:99 GDK_BACKEND=x11 \
  SEARCH_LINUX_DATA_DIR=/tmp/bm-data \
  "$BIN" >/tmp/bm-app.log 2>&1 &
sleep 12
export DISPLAY=:99
unset WAYLAND_DISPLAY
xdotool mousemove 21 761 click 1
sleep 1
import -window root probe-out/bm-menu5.png
xdotool mousemove 110 652 click 1
sleep 4
import -window root probe-out/bm-export-dialog.png
echo "--- windows ---"
xdotool search --all --onlyvisible "" getwindowname %@ 2>/dev/null || true
xdotool key Return
sleep 3
import -window root probe-out/bm-exported.png
echo "--- downloads folder ---"
ls -la /tmp/bm-data/Downloads/ 2>/dev/null || true
echo "--- exported head ---"
head -20 "/tmp/bm-data/Downloads/Search Bookmarks.html" 2>/dev/null || true
echo "--- app log tail ---"
tail -8 /tmp/bm-app.log || true
pkill -f search-linux 2>/dev/null; pkill Xvfb 2>/dev/null
true
