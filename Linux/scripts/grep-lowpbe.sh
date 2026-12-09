#!/usr/bin/env bash
cd ~/browsers/nss-src
grep -n "nsspkcs5_ComputeKeyAndIV" lowpbe.c | head -3