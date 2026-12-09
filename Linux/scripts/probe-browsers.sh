#!/usr/bin/env bash
sudo -n true 2>/dev/null && echo "sudo: passwordless" || echo "sudo: needs password"
which google-chrome firefox chromium 2>/dev/null || echo "none installed"
curl -sI https://dl.google.com/linux/direct/google-chrome-stable_current_amd64.deb | head -3