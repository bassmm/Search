#!/usr/bin/env bash
set -eu
cd "$(dirname "$0")/.." || exit 1
pkill -f "firefox/firefox" 2>/dev/null || true
pkill Xvfb 2>/dev/null || true
sleep 1
python3 scripts/login-server.py >/dev/null 2>&1 &
SRV=$!
Xvfb :150 -screen 0 1280x800x24 >/dev/null 2>&1 &
XVFB_PID=$!
trap 'kill $XVFB_PID $SRV 2>/dev/null || true; pkill -f "firefox/firefox" 2>/dev/null || true' EXIT
sleep 1
D=:150
export DISPLAY=$D
dbus-run-session -- $HOME/browsers/firefox/firefox --no-remote about:blank >$HOME/firefox-drive.log 2>&1 &
sleep 12
shot() { env -u WAYLAND_DISPLAY DISPLAY=$D import -window root "ff-$1.png"; }
shot 1-start
xdotool key ctrl+l; sleep 1
xdotool type --delay 30 "http://127.0.0.1:8982/login.html"; sleep 1
xdotool key Return; sleep 5
shot 2-loginpage
echo done