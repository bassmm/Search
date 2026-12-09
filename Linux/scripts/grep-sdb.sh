#!/usr/bin/env bash
cd ~/browsers/nss-src
grep -n -i "pbmac\|signaturekey\|sdb_sig\|password.*sign\|sign.*password" sdb2.c | head -20
echo "---"
grep -n "sdb_SetPassword\|sdb_CheckPassword\|NewPass\|passwordCheck" sdb2.c | head -20