#!/usr/bin/env bash
cd ~/browsers/nss-src
head -12 sdb2.c
file sdb2.c
grep -c "" sdb2.c
grep -n "password" sdb2.c | head -15