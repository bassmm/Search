#!/usr/bin/env bash
set -eu
cd ~/browsers/old-dl
curl -sL -o ff115.tar.bz2 "https://ftp.mozilla.org/pub/firefox/releases/115.9.1esr/linux-x86_64/en-US/firefox-115.9.1esr.tar.bz2"
cd ~/browsers
rm -rf firefox-115
mkdir firefox-115
tar -xjf old-dl/ff115.tar.bz2 -C firefox-115 --strip-components=1
./firefox-115/firefox --version || true