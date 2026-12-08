#!/usr/bin/env bash
# Run the search-core unit tests. Safe to run anywhere the Rust
# toolchain and this checkout are visible.
set -u
export PATH="$HOME/.cargo/bin:$PATH"
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$HOME/.cache/search-linux-target}"
cd "$(dirname "$0")/.." || exit 1
cargo test -p search-core
