#!/usr/bin/env bash
cd ~/browsers/nss-src
grep -n "sftkdb_pbehash\|sftkdb_PasswordToKey\|PasswordToKey\|sftkdb_GetKey\|GetPassKey\|passKey =" sftkpwd.c | head -30