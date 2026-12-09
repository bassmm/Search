#!/usr/bin/env bash
cd ~/browsers/nss-src
grep -n "sig_\|SIG_\|sdb_GetSignedData\|signKey\|SignKey" sftkdb.c sdb2.c | head -30
echo ---
sed -n '290,470p' sftkdb.c