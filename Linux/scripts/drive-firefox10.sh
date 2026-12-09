#!/usr/bin/env bash
set -eu
cd "$(dirname "$0")/.." || exit 1
pkill -f "firefox/firefox" 2>/dev/null || true
pkill Xvfb 2>/dev/null || true
sleep 1
python3 scripts/login-server.py >/dev/null 2>&1 &
SRV=$!
Xvfb :158 -screen 0 1280x800x24 >/dev/null 2>&1 &
XVFB_PID=$!
trap 'kill $XVFB_PID $SRV 2>/dev/null || true; pkill -f "firefox/firefox" 2>/dev/null || true' EXIT
sleep 1
D=:158
export DISPLAY=$D
unset WAYLAND_DISPLAY
export MOZ_X11_EGL=0 LIBGL_ALWAYS_SOFTWARE=1 GDK_BACKEND=x11
$HOME/browsers/firefox/firefox --no-remote --new-window http://127.0.0.1:8982/login.html >$HOME/firefox-drive.log 2>&1 &
sleep 15
shot() { env -u WAYLAND_DISPLAY DISPLAY=$D import -window root "ff-$1.png"; }
click() { xdotool mousemove --sync "$1" "$2" click 1; sleep 1; }
touch /tmp/ff-marker2
click 190 175
xdotool type --delay 40 "alice"; sleep 1
xdotool key Tab; sleep 1
xdotool type --delay 40 "wonderland42"; sleep 1
click 35 222
sleep 5
xdotool key Return; sleep 3
shot 8-after-enter
xdotool key ctrl+q; sleep 8
echo "--- any login-ish files changed:"
find ~/.config/mozilla -newer /tmp/ff-marker2 -type f \( -iname "*login*" -o -iname "*key4*" \) 2>/dev/null
echo "--- logins.json anywhere:"
find ~/.config/mozilla -name "logins.json" 2>/dev/null
echo "--- logins.db rows:"
python3 -c "
import sqlite3,glob
for p in glob.glob('$HOME/.config/mozilla/firefox/*/logins.db'):
    db=sqlite3.connect(f'file:{p}?mode=ro',uri=True)
    print(p.split('/')[-2],'L:',db.execute('select count(*) from loginsL').fetchone()[0],'M:',db.execute('select count(*) from loginsM').fetchone()[0])
"
echo done