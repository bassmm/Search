#!/usr/bin/env bash
which xwd scrot gnome-screenshot convert magick 2>/dev/null
DISPLAY=:0 xwininfo -root 2>&1 | head -3