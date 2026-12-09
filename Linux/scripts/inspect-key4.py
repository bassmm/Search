#!/usr/bin/env python3
import sqlite3, glob
p = glob.glob('/home/bassam/.config/mozilla/firefox/*.default-release/key4.db')[0]
db = sqlite3.connect(f'file:{p}?mode=ro', uri=True)
item1, item2 = db.execute("select item1,item2 from metaData where id='password'").fetchone()
print("global_salt len", len(item1))
print("item2 len", len(item2))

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

tag, body, _ = read_tlv(item2)
print("outer tag", hex(tag), "len", len(body))
t, algo, nxt = read_tlv(body, 0)
print("algo seq len", len(algo))
t, oidb, n2 = read_tlv(algo, 0)
print("algo oid:", oid_str(oidb))
t, params, n2 = read_tlv(algo, n2)
print("params tag", hex(t), "len", len(params))
t, kdf, n3 = read_tlv(params, 0)
t, koid, kend = read_tlv(kdf, 0)
print("kdf oid:", oid_str(koid))
t, kp, kend2 = read_tlv(kdf, kend)
print("kdf params hex:", kp.hex())
kk = 0
while kk < len(kp):
    t, v, kk = read_tlv(kp, kk)
    if t == 0x04:
        desc = v.hex()[:40]
    elif t == 0x06:
        desc = oid_str(v)
    elif t == 0x02:
        desc = str(int.from_bytes(v, 'big'))
    elif t == 0x30:
        desc = "seq(" + str(len(v)) + ")"
    else:
        desc = v.hex()[:40]
    print("  child tag", hex(t), "len", len(v), desc)
t, enc, n3 = read_tlv(params, n3)
t, eoid, eend = read_tlv(enc, 0)
print("enc oid:", oid_str(eoid))
t, ep, eend2 = read_tlv(enc, eend)
print("enc params:", ep.hex())
