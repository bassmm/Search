#!/usr/bin/env bash
head -20 $HOME/firefox-drive.log
echo "=== headless test:"
timeout 30 $HOME/browsers/firefox/firefox --headless --dump-dom about:blank 2>&1 | head -8
echo "exit=$?"
ls ~/.mozilla/firefox/ 2>/dev/null || echo "still no profile dir"