#!/usr/bin/env bash
set -eu
cd "$(dirname "$0")/.." || exit 1
pkill -f "firefox/firefox" 2>/dev/null || true
pkill Xvfb 2>/dev/null || true
sleep 1
python3 scripts/login-server.py >/dev/null 2>&1 &
SRV=$!
Xvfb :157 -screen 0 1280x800x24 >/dev/null 2>&1 &
XVFB_PID=$!
trap 'kill $XVFB_PID $SRV 2>/dev/null || true; pkill -f "firefox/firefox" 2>/dev/null || true' EXIT
sleep 1
D=:157
export DISPLAY=$D
unset WAYLAND_DISPLAY
export MOZ_X11_EGL=0 LIBGL_ALWAYS_SOFTWARE=1 GDK_BACKEND=x11
$HOME/browsers/firefox/firefox --no-remote --new-window http://127.0.0.1:8982/login.html >$HOME/firefox-drive.log 2>&1 &
sleep 15
shot() { env -u WAYLAND_DISPLAY DISPLAY=$D import -window root "ff-$1.png"; }
click() { xdotool mousemove --sync "$1" "$2" click 1; sleep 1; }
touch /tmp/ff-marker
click 190 175
xdotool type --delay 40 "alice"; sleep 1
xdotool key Tab; sleep 1
xdotool type --delay 40 "wonderland42"; sleep 1
click 35 222
sleep 5
shot 6-prompt-again
click 622 267
sleep 3
shot 7-after-save-click
xdotool key ctrl+q; sleep 8
echo "--- changed profile files:"
find ~/.config/mozilla/firefox/cay4tuny.default-release -newer /tmp/ff-marker -type f | head -20
echo "--- loginsL rows:"
python3 -c "
import sqlite3,glob
p=glob.glob('$HOME/.config/mozilla/firefox/*.default-release/logins.db')[0]
db=sqlite3.connect(f'file:{p}?mode=ro',uri=True)
print('loginsL:',db.execute('select count(*) from loginsL').fetchone()[0])
print('loginsM:',db.execute('select count(*) from loginsM').fetchone()[0])
for r in db.execute('select origin,substr(secFields,1,40) from loginsL'):
    print(r)
"
echo done