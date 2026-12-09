#!/usr/bin/env bash
# Downloads pause/resume live probe: trigger the download, open
# the panel, Pause (file must stop growing), Resume (server must
# see a Range request from where it stopped), then completion
# must land byte-identical.
set -u
cd /mnt/c/Users/Bassam/Code/Search/Linux
BIN="$HOME/.cache/search-linux-target/debug/search-linux"
mkdir -p probe-out
pkill -f search-linux 2>/dev/null; pkill -f serve_range_probe 2>/dev/null; pkill Xvfb 2>/dev/null
sleep 1
rm -rf /tmp/range-root /tmp/dl-data
mkdir -p /tmp/range-root /tmp/dl-data/Downloads
printf '{"downloads_dir":"/tmp/dl-data/Downloads"}' > /tmp/dl-data/prefs.json
python3 scripts/serve_range_probe.py 8791 /tmp/range-root 2>/tmp/range-server.log &
sleep 1
Xvfb :99 -screen 0 1280x800x24 >/dev/null 2>&1 &
sleep 1
env -u WAYLAND_DISPLAY DISPLAY=:99 GDK_BACKEND=x11 SEARCH_LINUX_DATA_DIR=/tmp/dl-data \
  "$BIN" >/tmp/dl-app.log 2>&1 &
sleep 10
export DISPLAY=:99
unset WAYLAND_DISPLAY
size() { stat -c%s /tmp/dl-data/Downloads/big.bin 2>/dev/null || echo 0; }
xdotool key ctrl+l
sleep 1
xdotool type --delay 40 "http://127.0.0.1:8791/big.bin"
sleep 1
xdotool key Return
sleep 2
xdotool mousemove 21 761 click 1
sleep 1
xdotool mousemove 85 652 click 1
sleep 2
import -window root probe-out/dl-flying.png
echo "size flying: $(size)"
# Pause; the panel rebuilds under live progress, so retry the
# click while the file is still growing.
for try in 1 2 3; do
  xdotool mousemove 42 481 click 1
  sleep 1
  A=$(size); sleep 1; B=$(size)
  echo "pause try $try: $A $B"
  [ "$A" = "$B" ] && break
done
echo "size paused: $A"
import -window root probe-out/dl-paused.png
for try in 1 2 3; do
  xdotool mousemove 42 481 click 1
  sleep 2
  C=$(size)
  echo "resume try $try: $C"
  [ "$C" -gt "$B" ] && break
  B=$C
done
sleep 1
echo "size after resume: $(size)"
import -window root probe-out/dl-resuming.png
for i in $(seq 1 20); do
  [ "$(size)" = "20971520" ] && break
  sleep 1
done
echo "size final: $(size)"
import -window root probe-out/dl-finished.png
echo "--- downloads.json ---"
cat /tmp/dl-data/downloads.json 2>/dev/null || true
echo "--- md5 ---"
md5sum /tmp/dl-data/Downloads/big.bin /tmp/range-root/big.bin 2>/dev/null || true
echo "--- server log ---"
cat /tmp/range-server.log
echo "--- app log (DLDBG) ---"
grep DLDBG /tmp/dl-app.log || true
pkill -f search-linux 2>/dev/null; pkill -f serve_range_probe 2>/dev/null; pkill Xvfb 2>/dev/null
true
