#!/usr/bin/env bash
cd ~/browsers/nss-src
curl -sL -o sftkpwd.c "https://hg.mozilla.org/projects/nss/raw-file/default/lib/softoken/sftkpwd.c"
wc -c sftkpwd.c
grep -n "sig_key\|PBMAC1\|passwordKey\|CheckPassword\|password-check" sftkpwd.c | head -40