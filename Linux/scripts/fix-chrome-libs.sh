#!/usr/bin/env bash
set -eu
cd ~/browsers/dl
apt-get download libnss3 libnspr4 2>&1 | tail -2
for d in libnss3*.deb libnspr4*.deb; do dpkg-deb -x "$d" ~/browsers/chrome-root; done
export LD_LIBRARY_PATH=~/browsers/chrome-root/usr/lib/x86_64-linux-gnu
~/browsers/chrome-root/opt/google/chrome/chrome --no-sandbox --headless=new --disable-gpu --dump-dom about:blank 2>&1 | head -3
echo done