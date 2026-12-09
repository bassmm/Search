#!/usr/bin/env bash
echo "HOME=$HOME"
find ~ -maxdepth 4 \( -name "profiles.ini" -o -name "installs.ini" -o -name "prefs.js" \) 2>/dev/null | head
ls -a ~ | head -30