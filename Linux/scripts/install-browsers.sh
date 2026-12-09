#!/usr/bin/env bash
set -eu
mkdir -p ~/browsers/dl
cd ~/browsers/dl
echo "downloading firefox..."
curl -sL -o firefox.tar.xz "https://download.mozilla.org/?product=firefox-latest-ssl&os=linux64&lang=en-US"
echo "downloading chrome..."
curl -sL -o chrome.deb "https://dl.google.com/linux/direct/google-chrome-stable_current_amd64.deb"
ls -la
cd ~/browsers
tar -xJf dl/firefox.tar.xz
mkdir -p chrome-root
dpkg-deb -x dl/chrome.deb chrome-root
echo "--- firefox:"
./firefox/firefox --version || true
echo "--- chrome missing libs:"
ldd chrome-root/opt/google/chrome/chrome 2>/dev/null | grep "not found" || echo "(none missing)"
echo done