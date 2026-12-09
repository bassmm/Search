#!/usr/bin/env bash
cd ~/browsers/nss-src
grep -n "CheckPassword\|SetPassword\|sftkdb_PWCached" sftkdb.c | head -20