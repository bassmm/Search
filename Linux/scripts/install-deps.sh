#!/usr/bin/env bash
# Install the Linux build dependencies in Ubuntu or Debian.
# Usage: install-deps.sh [sudo-password-file]
# With no argument it runs plain sudo and prompts as usual.
set -eu
export DEBIAN_FRONTEND=noninteractive

if [ "${1:-}" != "" ]; then
  PW="$(cat "$1")"
  printf '%s\n' "$PW" | sudo -S -v >/dev/null 2>&1
  unset PW
fi

sudo apt-get update
sudo apt-get install -y \
  pkg-config build-essential \
  libgtk-4-dev libwebkitgtk-6.0-dev libadwaita-1-dev \
  xvfb imagemagick

echo "--- versions ---"
pkg-config --modversion gtk4 webkitgtk-6.0 libadwaita-1
