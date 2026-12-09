#!/usr/bin/env bash
cd ~/browsers/nss-src
grep -n "CopyItem.*passwordKey\|passwordKey.*Copy\|->passwordKey\|sftkdb_SetPassword\|sftkdb_UpdatePassword\|sftkdb_DoublePassword" sftkdb.c | head -30
echo ---
grep -n "^sftkdb_\|^[A-Za-z].*sftkdb_.*(.*)$" sftkdb.c | grep -i "pass\|key" | head -30