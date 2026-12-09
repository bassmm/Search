#!/usr/bin/env bash
tail -20 $HOME/firefox-drive.log
echo "--- profile dirs:"
ls ~/.mozilla/firefox/ 2>/dev/null || echo "no firefox profile dir"