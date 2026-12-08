#!/usr/bin/env bash
# Build, then run the app on the WSLg display so its window appears
# on the Windows desktop.
set -eu
export PATH="$HOME/.cargo/bin:$PATH"
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$HOME/.cache/search-linux-target}"
cd "$(dirname "$0")/.." || exit 1
cargo build -p search-linux
exec "$CARGO_TARGET_DIR/debug/search-linux"
