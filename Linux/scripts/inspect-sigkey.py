#!/usr/bin/env python3
import sqlite3, glob, sys
pat = sys.argv[1] if len(sys.argv) > 1 else '/home/bassam/.config/mozilla/firefox/*/key4.db'
p = glob.glob(pat)[0]
db = sqlite3.connect(f'file:{p}?mode=ro', uri=True)
print("profile:", p)
for rowid, item1, item2 in db.execute("select id, item1, item2 from metaData"):
    print(f"== {rowid} item1={len(item1)} item2={len(item2) if item2 else None}")

def read_len(b, i):
    n = b[i]; i += 1
    if n & 0x80:
        k = n & 0x7f; n = int.from_bytes(b[i:i+k], 'big'); i += k
    return n, i

def read_tlv(b, i=0):
    tag = b[i]; i += 1
    if tag & 0x1f == 0x1f:
        while b[i] & 0x80:
            i += 1
        i += 1
    ln, i = read_len(b, i)
    return tag, b[i:i+ln], i+ln

def oid_str(content):
    first = content[0]
    parts = [first // 40, first % 40]
    v = 0
    for c in content[1:]:
        v = (v << 7) | (c & 0x7f)
        if not c & 0x80:
            parts.append(v); v = 0
    return ".".join(map(str, parts))

def dump(b, indent=0, path=""):
    i = 0
    n = 0
    while i < len(b):
        tag, val, nxt = read_tlv(b, i)
        here = f"{path}.{n}"
        if tag == 0x06:
            print(" " * indent + f"{here} OID {oid_str(val)}")
        elif tag == 0x02:
            print(" " * indent + f"{here} INT {int.from_bytes(val,'big')} (len {len(val)})")
        elif tag == 0x04:
            print(" " * indent + f"{here} OCTET[{len(val)}] {val.hex()[:48]}")
        elif tag == 0x05:
            print(" " * indent + f"{here} NULL")
        elif tag == 0x30:
            print(" " * indent + f"{here} SEQ[{len(val)}]")
            dump(val, indent + 2, here)
        else:
            print(" " * indent + f"{here} tag={hex(tag)} len={len(val)} {val.hex()[:32]}")
        i = nxt
        n += 1

for rowid, item1, item2 in db.execute("select id, item1, item2 from metaData"):
    if rowid.startswith("sig_key"):
        print(f"--- {rowid} item1 structure:")
        dump(item1)
    if rowid == "password":
        print("--- password item2 structure:")
        dump(item2)
