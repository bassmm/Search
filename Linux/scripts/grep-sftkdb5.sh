#!/usr/bin/env bash
cd ~/browsers/nss-src
grep -n "passwordKey" sftkdb.c | head -60