#!/usr/bin/env bash
set -eu
cd "$(dirname "$0")/.." || exit 1
export PATH="$HOME/.cargo/bin:$PATH"
pkill -f "chrome/chrome" 2>/dev/null || true
pkill Xvfb 2>/dev/null || true
sleep 1
python3 scripts/login-server.py >/dev/null 2>&1 &
SRV=$!
Xvfb :140 -screen 0 1280x800x24 >/dev/null 2>&1 &
XVFB_PID=$!
trap 'kill $XVFB_PID $SRV 2>/dev/null || true; pkill -f "chrome/chrome" 2>/dev/null || true' EXIT
sleep 1
D=:140
export DISPLAY=$D
export LD_LIBRARY_PATH=$HOME/browsers/chrome-root/usr/lib/x86_64-linux-gnu
dbus-run-session -- $HOME/browsers/chrome-root/opt/google/chrome/chrome \
  --no-sandbox --no-first-run --password-store=basic --disable-gpu \
  --window-size=1280,800 about:blank >$HOME/chrome-drive.log 2>&1 &
sleep 10
shot() { env -u WAYLAND_DISPLAY DISPLAY=$D import -window root "chrome-$1.png"; }
shot 1-start
xdotool key ctrl+l; sleep 1
xdotool type --delay 30 "http://127.0.0.1:8982/login.html"; sleep 1
xdotool key Return; sleep 5
shot 2-loginpage
echo done