#!/usr/bin/env bash
nm -D $HOME/browsers/chrome-root/usr/lib/x86_64-linux-gnu/libnss3.so 2>/dev/null | grep -E "PK11_(Find|GetKey|List|SDR)" | head -30