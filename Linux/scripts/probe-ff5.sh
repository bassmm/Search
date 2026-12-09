#!/usr/bin/env bash
grep -i -E "error|crash|failed|exception|illegal|segfault" $HOME/firefox-drive.log | grep -v "portal\|PipeWire\|RealtimeKit" | head -15
echo "--- last lines:"
tail -5 $HOME/firefox-drive.log