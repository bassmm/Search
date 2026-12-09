#!/usr/bin/env bash
set -eu
cd "$(dirname "$0")/.." || exit 1
pkill -f "firefox/firefox" 2>/dev/null || true
pkill Xvfb 2>/dev/null || true
sleep 1
python3 scripts/login-server.py >/dev/null 2>&1 &
SRV=$!
Xvfb :185 -screen 0 1280x800x24 >/dev/null 2>&1 &
XVFB_PID=$!
trap 'kill $XVFB_PID $SRV 2>/dev/null || true; pkill -f "firefox/firefox" 2>/dev/null || true' EXIT
sleep 1
D=:185
export DISPLAY=$D
unset WAYLAND_DISPLAY
export MOZ_X11_EGL=0 LIBGL_ALWAYS_SOFTWARE=1 GDK_BACKEND=x11 MOZ_LEGACY_PROFILES=1
export LD_LIBRARY_PATH=$HOME/browsers/firefox-115-libs/usr/lib/x86_64-linux-gnu
$HOME/browsers/firefox-115/firefox --no-remote --new-window http://127.0.0.1:8982/login.html >$HOME/ff115-drive.log 2>&1 &
sleep 12
shot() { env -u WAYLAND_DISPLAY DISPLAY=$D import -window root "ff115-$1.png"; }
click() { xdotool mousemove --sync "$1" "$2" click 1; sleep 1; }
click 695 437
sleep 8
shot 2-after-create
click 190 175
xdotool type --delay 40 "alice"; sleep 1
xdotool key Tab; sleep 1
xdotool type --delay 40 "wonderland42"; sleep 1
xdotool key Return
sleep 4
shot 3-after-submit
xdotool key ctrl+q; sleep 5
echo "--- login files:"
find ~/.mozilla -name "logins.*" -o -name "key4.db" 2>/dev/null
echo done