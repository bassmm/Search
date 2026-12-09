#!/usr/bin/env bash
cd ~/browsers/nss-src
grep -n "passwordKey" pkcs11.c | head -20
echo ---
grep -n "PKCS5\|pbe\|PBE" pkcs11.c | head -30