#!/usr/bin/env bash
cd ~/browsers/nss-src
cat sdb.c
curl -sL -o sdb2.c "https://hg.mozilla.org/projects/nss/raw-file/default/lib/softoken/sdb.c"
ls -la sdb2.c
grep -n "sig_key\|SDBSIG\|sigkey" sdb2.c | head -30