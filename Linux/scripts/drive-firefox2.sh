#!/usr/bin/env bash
set -eu
cd "$(dirname "$0")/.." || exit 1
pkill -f "firefox/firefox" 2>/dev/null || true
sleep 1
python3 scripts/login-server.py >/dev/null 2>&1 &
SRV=$!
trap 'kill $SRV 2>/dev/null || true; pkill -f "firefox/firefox" 2>/dev/null || true' EXIT
$HOME/browsers/firefox/firefox --no-remote --new-window about:blank >$HOME/firefox-drive.log 2>&1 &
sleep 12
shot() { DISPLAY=:0 import -window root "ff-$1.png"; }
shot 1-wslg-start
xdotool key ctrl+l; sleep 1
xdotool type --delay 30 "http://127.0.0.1:8982/login.html"; sleep 1
xdotool key Return; sleep 5
shot 2-wslg-login
echo done