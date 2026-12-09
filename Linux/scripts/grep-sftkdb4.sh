#!/usr/bin/env bash
cd ~/browsers/nss-src
grep -n "sftkdb_PWCached\|sftkdb_SetPW\|PWCache\|cachedPW\|sftkdb_Login\|sftkdb_Double" sftkdb.c | head -20
echo ---
grep -n "SECStatus sftkdb_\|CK_RV sftkdb_" sftkdb.c | head -50