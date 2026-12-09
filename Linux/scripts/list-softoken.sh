#!/usr/bin/env bash
cd ~/browsers/nss-src
curl -sL "https://hg.mozilla.org/projects/nss/file/default/lib/softoken" | grep -oE '[a-z0-9_]+\.c' | sort -u | head -50