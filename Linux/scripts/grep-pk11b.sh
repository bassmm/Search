#!/usr/bin/env bash
cd ~/browsers/nss-src
grep -n "CheckPassword\|SetPassword\|UpdatePassword\|sftkdb_Login\|PWCached" pkcs11.c | head -30