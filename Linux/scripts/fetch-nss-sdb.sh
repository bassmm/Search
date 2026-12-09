#!/usr/bin/env bash
mkdir -p ~/browsers/nss-src
cd ~/browsers/nss-src
curl -sL -o sdb.c "https://raw.githubusercontent.com/nss-dev/nss/master/lib/softoken/sdb.c"
ls -la sdb.c
grep -n "sig_key" sdb.c | head -20