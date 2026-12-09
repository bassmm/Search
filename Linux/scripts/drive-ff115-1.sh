#!/usr/bin/env bash
set -eu
cd "$(dirname "$0")/.." || exit 1
pkill -f "firefox/firefox" 2>/dev/null || true
pkill Xvfb 2>/dev/null || true
sleep 1
python3 scripts/login-server.py >/dev/null 2>&1 &
SRV=$!
Xvfb :184 -screen 0 1280x800x24 >/dev/null 2>&1 &
XVFB_PID=$!
trap 'kill $XVFB_PID $SRV 2>/dev/null || true; pkill -f "firefox/firefox" 2>/dev/null || true' EXIT
sleep 1
D=:184
export DISPLAY=$D
unset WAYLAND_DISPLAY
export MOZ_X11_EGL=0 LIBGL_ALWAYS_SOFTWARE=1 GDK_BACKEND=x11 MOZ_LEGACY_PROFILES=1
export LD_LIBRARY_PATH=$HOME/browsers/firefox-115-libs/usr/lib/x86_64-linux-gnu
$HOME/browsers/firefox-115/firefox --no-remote --new-window http://127.0.0.1:8982/login.html >$HOME/ff115-drive.log 2>&1 &
sleep 15
env -u WAYLAND_DISPLAY DISPLAY=$D import -window root "ff115-1-start.png"
xdotool key ctrl+q; sleep 4
echo done