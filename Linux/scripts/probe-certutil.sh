#!/usr/bin/env bash
set -eu
mkdir -p ~/browsers/nsstools
cd ~/browsers/nsstools
apt-get download libnss3-tools 2>&1 | tail -1
dpkg-deb -x libnss3-tools*.deb root
export LD_LIBRARY_PATH=$HOME/browsers/nsstools/root/usr/lib/x86_64-linux-gnu:$HOME/browsers/chrome-root/usr/lib/x86_64-linux-gnu
./root/usr/bin/certutil -d sql:$HOME/.config/mozilla/firefox/cay4tuny.default-release -K -P "" 2>&1 | head -20