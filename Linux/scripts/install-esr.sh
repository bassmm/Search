#!/usr/bin/env bash
set -eu
mkdir -p ~/browsers/esr-dl
cd ~/browsers/esr-dl
curl -sL -o esr.tar.xz "https://download.mozilla.org/?product=firefox-esr-latest-ssl&os=linux64&lang=en-US"
ls -la esr.tar.xz
cd ~/browsers
rm -rf firefox-esr
mkdir firefox-esr
tar -xJf esr-dl/esr.tar.xz -C firefox-esr --strip-components=1
./firefox-esr/firefox --version || true