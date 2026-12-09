#!/usr/bin/env bash
set -eu
cd "$(dirname "$0")/.." || exit 1
export PATH="$HOME/.cargo/bin:$PATH"
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$HOME/.cache/search-linux-target}"
pkill -f "chrome/chrome" 2>/dev/null || true
pkill -f "firefox/firefox" 2>/dev/null || true
sleep 1
cargo run --quiet -p search-core --example import_probe 2>&1