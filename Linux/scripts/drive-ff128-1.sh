#!/usr/bin/env bash
set -eu
cd "$(dirname "$0")/.." || exit 1
pkill -f "firefox/firefox" 2>/dev/null || true
pkill Xvfb 2>/dev/null || true
sleep 1
python3 scripts/login-server.py >/dev/null 2>&1 &
SRV=$!
Xvfb :181 -screen 0 1280x800x24 >/dev/null 2>&1 &
XVFB_PID=$!
trap 'kill $XVFB_PID $SRV 2>/dev/null || true; pkill -f "firefox/firefox" 2>/dev/null || true' EXIT
sleep 1
D=:181
export DISPLAY=$D
unset WAYLAND_DISPLAY
export MOZ_X11_EGL=0 LIBGL_ALWAYS_SOFTWARE=1 GDK_BACKEND=x11 MOZ_LEGACY_PROFILES=1
$HOME/browsers/firefox-128/firefox --no-remote --new-window http://127.0.0.1:8982/login.html >$HOME/ff128-drive.log 2>&1 &
sleep 15
shot() { env -u WAYLAND_DISPLAY DISPLAY=$D import -window root "ff128-$1.png"; }
click() { xdotool mousemove --sync "$1" "$2" click 1; sleep 1; }
shot 1-start
click 190 175
xdotool type --delay 40 "alice"; sleep 1
xdotool key Tab; sleep 1
xdomentooltmp=1
xdotool type --delay 40 "wonderland42"; sleep 1
xdotool key Return
sleep 4
shot 2-after-submit
xdotool key ctrl+q; sleep 5
echo "--- login files:"
find ~/.mozilla -name "logins.*" -o -name "key4.db" 2>/dev/null | head
echo done