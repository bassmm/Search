#!/usr/bin/env bash
set -eu
rm -rf ~/.config/mozilla/firefox/nbadaj6f.default-esr
mkdir -p ~/browsers/old-dl
cd ~/browsers/old-dl
curl -sL -o ff128.tar.bz2 "https://ftp.mozilla.org/pub/firefox/releases/128.0esr/linux-x86_64/en-US/firefox-128.0esr.tar.bz2"
ls -la ff128.tar.bz2
cd ~/browsers
rm -rf firefox-128
mkdir firefox-128
tar -xjf old-dl/ff128.tar.bz2 -C firefox-128 --strip-components=1
./firefox-128/firefox --version || true