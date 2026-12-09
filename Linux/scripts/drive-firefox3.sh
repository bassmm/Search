#!/usr/bin/env bash
set -eu
cd "$(dirname "$0")/.." || exit 1
pkill -f "firefox/firefox" 2>/dev/null || true
pkill Xvfb 2>/dev/null || true
sleep 1
python3 scripts/login-server.py >/dev/null 2>&1 &
SRV=$!
Xvfb :151 -screen 0 1280x800x24 >/dev/null 2>&1 &
XVFB_PID=$!
trap 'kill $XVFB_PID $SRV 2>/dev/null || true; pkill -f "firefox/firefox" 2>/dev/null || true' EXIT
sleep 1
D=:151
export DISPLAY=$D
export MOZ_X11_EGL=0 LIBGL_ALWAYS_SOFTWARE=1 MOZ_DISABLE_GPU=1
dbus-run-session -- $HOME/browsers/firefox/firefox --no-remote --new-window about:blank >$HOME/firefox-drive.log 2>&1 &
sleep 18
shot() { env -u WAYLAND_DISPLAY DISPLAY=$D import -window root "ff-$1.png"; }
echo "--- windows:"
xdotool search --onlyvisible --name '.*' getwindowname %@ 2>/dev/null || true
shot 1-xvfb-start
xdotool key ctrl+l; sleep 1
xdotool type --delay 30 "http://127.0.0.1:8982/login.html"; sleep 1
xdotool key Return; sleep 6
shot 2-xvfb-login
echo done