#!/usr/bin/env bash
echo "== import variant A:"
DISPLAY=:0 import -window root /tmp/a.png 2>&1 | head -2; ls -la /tmp/a.png 2>/dev/null
echo "== import variant B (explicit display):"
import -display :0 -window root /tmp/b.png 2>&1 | head -2; ls -la /tmp/b.png 2>/dev/null
echo "== xwd verbose:"
~/browsers/x11apps/root/usr/bin/xwd -root -display :0 -out /tmp/c.xwd 2>&1 | head -3; ls -la /tmp/c.xwd 2>/dev/null
echo "== windows on :0:"
xdotool search --onlyvisible --name '.*' getwindowname %@ 2>/dev/null | head