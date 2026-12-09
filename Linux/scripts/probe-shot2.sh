#!/usr/bin/env bash
env -u WAYLAND_DISPLAY DISPLAY=:0 import -window root /tmp/t.png && echo OK || echo FAIL
ls -la /tmp/t.png 2>/dev/null