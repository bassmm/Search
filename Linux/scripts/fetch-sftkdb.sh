#!/usr/bin/env bash
cd ~/browsers/nss-src
curl -sL -o sftkdb.c "https://hg.mozilla.org/projects/nss/raw-file/default/lib/softoken/sftkdb.c"
wc -c sftkdb.c
grep -n "sig_key\|password-check\|PBMAC1\|SFTKDB_PASSWORD\|sftkdb_SetPassword\|sftkdb_CheckPassword" sftkdb.c | head -40