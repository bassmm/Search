#!/usr/bin/env bash
set -eu
cd ~/browsers/old-dl
apt-get download libdbus-glib-1-2 2>&1 | tail -1
dpkg-deb -x libdbus-glib-1-2*.deb ~/browsers/firefox-115-libs
export LD_LIBRARY_PATH=$HOME/browsers/firefox-115-libs/usr/lib/x86_64-linux-gnu
$HOME/browsers/firefox-115/firefox --version || true