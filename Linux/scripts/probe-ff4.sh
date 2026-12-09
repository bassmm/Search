#!/usr/bin/env bash
cat ~/.config/mozilla/firefox/profiles.ini
echo ---
find ~/.mozilla ~/.local/share/mozilla ~/.config/mozilla -maxdepth 4 -name "places.sqlite" 2>/dev/null
find ~/.mozilla ~/.local/share/mozilla -maxdepth 3 -type d 2>/dev/null | head -20