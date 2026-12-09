#!/usr/bin/env bash
which grim import; import -version 2>&1 | head -1
mkdir -p ~/browsers/x11apps && cd ~/browsers/x11apps
apt-get download x11-apps 2>&1 | tail -1
dpkg-deb -x x11-apps*.deb root
./root/usr/bin/xwd -root -display :0 -silent 2>/dev/null | convert xwd:- /tmp/wslg-test.png && echo XWD-OK
ls -la /tmp/wslg-test.png 2>/dev/null