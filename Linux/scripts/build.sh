#!/usr/bin/env bash
# Build the Linux app and the core crate tests' binary.
set -eu
export PATH="$HOME/.cargo/bin:$PATH"
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$HOME/.cache/search-linux-target}"
cd "$(dirname "$0")/.." || exit 1
cargo build -p search-linux
echo "Binary: $CARGO_TARGET_DIR/debug/search-linux"
