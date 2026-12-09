#!/usr/bin/env bash
cd ~/browsers/nss-src
grep -n "PBMAC1\|PBES2\|nsspkcs5\|PKCS5" sftkdb.c | head -30
echo ---
grep -n "assword" sftkdb.c | head -40