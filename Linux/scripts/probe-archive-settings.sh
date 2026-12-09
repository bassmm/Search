#!/usr/bin/env bash
# Settings tab-life row probe: open Settings at launch, scroll
# to the Tabs section, capture the Close tabs dropdown.
set -u
cd /mnt/c/Users/Bassam/Code/Search/Linux
BIN="$HOME/.cache/search-linux-target/debug/search-linux"
mkdir -p probe-out
pkill -f search-linux 2>/dev/null; pkill Xvfb 2>/dev/null
sleep 1
rm -rf /tmp/arch-data
mkdir -p /tmp/arch-data
printf '{"tab_life":"week"}' > /tmp/arch-data/prefs.json
Xvfb :99 -screen 0 1280x800x24 >/dev/null 2>&1 &
sleep 1
env -u WAYLAND_DISPLAY DISPLAY=:99 GDK_BACKEND=x11 SEARCH_LINUX_DATA_DIR=/tmp/arch-data \
  SEARCH_LINUX_OPEN_SETTINGS=1 "$BIN" >/tmp/arch-app.log 2>&1 &
sleep 12
export DISPLAY=:99
unset WAYLAND_DISPLAY
import -window root probe-out/arch-settings1.png
xdotool mousemove 33 47 click 1
sleep 1
import -window root probe-out/arch-settings1b.png
# Scroll the settings page down in steps, capturing.
xdotool mousemove 450 400 click --repeat 12 --delay 60 5
sleep 1
import -window root probe-out/arch-settings2.png
xdotool mousemove 450 400 click --repeat 12 --delay 60 5
sleep 1
import -window root probe-out/arch-settings3.png
pkill -f search-linux 2>/dev/null; pkill Xvfb 2>/dev/null
true
