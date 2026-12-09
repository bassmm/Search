#!/usr/bin/env bash
cd ~/browsers/nss-src
for f in lowpbe.c keydb.c pkcs11.c; do
  curl -sL -o $f "https://hg.mozilla.org/projects/nss/raw-file/default/lib/softoken/$f"
  echo "$f: $(wc -c < $f) bytes"
done
grep -n "sig_key\|password-check\|PBMAC1" lowpbe.c keydb.c pkcs11.c sdb2.c 2>/dev/null | head -30