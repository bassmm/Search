#!/usr/bin/env bash
set -eu
cd "$(dirname "$0")/.." || exit 1
pkill -f "chrome/chrome" 2>/dev/null || true
pkill Xvfb 2>/dev/null || true
sleep 1
python3 scripts/login-server.py >/dev/null 2>&1 &
SRV=$!
Xvfb :141 -screen 0 1280x800x24 >/dev/null 2>&1 &
XVFB_PID=$!
trap 'kill $XVFB_PID $SRV 2>/dev/null || true; pkill -f "chrome/chrome" 2>/dev/null || true' EXIT
sleep 1
D=:141
export DISPLAY=$D
export LD_LIBRARY_PATH=$HOME/browsers/chrome-root/usr/lib/x86_64-linux-gnu
dbus-run-session -- $HOME/browsers/chrome-root/opt/google/chrome/chrome \
  --no-sandbox --no-first-run --password-store=basic --disable-gpu \
  --window-size=1280,800 http://127.0.0.1:8982/login.html >$HOME/chrome-drive.log 2>&1 &
sleep 10
shot() { env -u WAYLAND_DISPLAY DISPLAY=$D import -window root "chrome-$1.png"; }
click() { xdotool mousemove --sync "$1" "$2" click 1; sleep 1; }
click 195 243
xdotool type --delay 40 "alice"; sleep 1
xdotool key Tab; sleep 1
xdotool type --delay 40 "wonderland42"; sleep 1
click 48 285
sleep 4
shot 3-after-submit
echo done