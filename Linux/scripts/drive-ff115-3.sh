#!/usr/bin/env bash
set -eu
cd "$(dirname "$0")/.." || exit 1
pkill -f "firefox/firefox" 2>/dev/null || true
pkill Xvfb 2>/dev/null || true
sleep 1
python3 scripts/login-server.py >/dev/null 2>&1 &
SRV=$!
Xvfb :186 -screen 0 1280x800x24 >/dev/null 2>&1 &
XVFB_PID=$!
trap 'kill $XVFB_PID $SRV 2>/dev/null || true; pkill -f "firefox/firefox" 2>/dev/null || true' EXIT
sleep 1
D=:186
export DISPLAY=$D
unset WAYLAND_DISPLAY
export MOZ_X11_EGL=0 LIBGL_ALWAYS_SOFTWARE=1 GDK_BACKEND=x11 MOZ_LEGACY_PROFILES=1
export LD_LIBRARY_PATH=$HOME/browsers/firefox-115-libs/usr/lib/x86_64-linux-gnu
$HOME/browsers/firefox-115/firefox --no-remote --new-window http://127.0.0.1:8982/login.html >$HOME/ff115-drive.log 2>&1 &
sleep 15
shot() { env -u WAYLAND_DISPLAY DISPLAY=$D import -window root "ff115-$1.png"; }
click() { xdotool mousemove --sync "$1" "$2" click 1; sleep 1; }
click 190 175
xdotool type --delay 40 "alice"; sleep 1
xdotool key Tab; sleep 1
xdotool type --delay 40 "wonderland42"; sleep 1
xdotool key Return
sleep 3
click 622 330
sleep 3
shot 4-after-save
xdotool key ctrl+d; sleep 3
shot 5-bookmark-dialog
xdotool key Return; sleep 2
xdotool key ctrl+q; sleep 5
echo "--- login files:"
find ~/.mozilla/firefox/idowqr1f.default-esr -name "logins.*" -o -name "key4.db" 2>/dev/null
python3 -c "
import json
d=json.load(open('/home/bassam/.mozilla/firefox/idowqr1f.default-esr/logins.json'))
print('logins.json rows:',len(d.get('logins',[])))
" 2>&1 | head -3
echo done