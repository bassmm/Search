#!/usr/bin/env bash
cd ~/browsers/nss-src
grep -n "passwordKey =" sftkdb.c pkcs11.c | head
echo ---
grep -n "sftkdb_Generate\|GeneratePassword\|GetPasswordKey\|password.*[Dd]eriv\|Derive.*[Pp]assword" sftkdb.c pkcs11.c lowpbe.c | head -30