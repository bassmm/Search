#!/usr/bin/env bash
echo "DISPLAY=$DISPLAY"
echo "WAYLAND_DISPLAY=$WAYLAND_DISPLAY"
echo "XDG_RUNTIME_DIR=$XDG_RUNTIME_DIR"
ls /mnt/wslg 2>/dev/null | head -3 || echo "no /mnt/wslg"