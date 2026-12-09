#!/usr/bin/env bash
cd ~/browsers/nss-src
grep -n "sftkdb_passwordToKey" sftkpwd.c
sed -n '760,840p' sftkpwd.c