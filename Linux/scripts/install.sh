#!/usr/bin/env bash
# Build release, then install Search for this user: the binary,
# its desktop entry (so it can be the default browser and take
# links), and its icon. PREFIX overrides ~/.local.
set -eu
export PATH="$HOME/.cargo/bin:$PATH"
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$HOME/.cache/search-linux-target}"
cd "$(dirname "$0")/.." || exit 1
PREFIX="${PREFIX:-$HOME/.local}"
cargo build --release -p search-linux
install -Dm755 "$CARGO_TARGET_DIR/release/search-linux" "$PREFIX/bin/search-linux"
install -Dm644 app/app.search.Linux.desktop "$PREFIX/share/applications/app.search.Linux.desktop"
install -Dm644 app/app.search.Linux.svg "$PREFIX/share/icons/hicolor/scalable/apps/app.search.Linux.svg"
if command -v update-desktop-database >/dev/null 2>&1; then
    update-desktop-database "$PREFIX/share/applications" >/dev/null 2>&1 || true
fi
if command -v gtk-update-icon-cache >/dev/null 2>&1; then
    gtk-update-icon-cache -f -t "$PREFIX/share/icons/hicolor" >/dev/null 2>&1 || true
fi
echo "Installed to $PREFIX/bin/search-linux"
echo "To make it the default browser: xdg-settings set default-web-browser app.search.Linux.desktop"
