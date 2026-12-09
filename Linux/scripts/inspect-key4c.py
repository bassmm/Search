#!/usr/bin/env python3
import sqlite3, glob, hashlib, itertools
from cryptography.hazmat.primitives.ciphers import Cipher, algorithms, modes
p = glob.glob('/home/bassam/.config/mozilla/firefox/*.default-release/key4.db')[0]
db = sqlite3.connect(f'file:{p}?mode=ro', uri=True)
gs, item2 = db.execute("select item1,item2 from metaData where id='password'").fetchone()

def read_len(b, i):
    n = b[i]; i += 1
    if n & 0x80:
        k = n & 0x7f; n = int.from_bytes(b[i:i+k], 'big'); i += k
    return n, i

def read_tlv(b, i=0):
    tag = b[i]; i += 1
    ln, i = read_len(b, i)
    return tag, b[i:i+ln], i+ln

_, body, _ = read_tlv(item2)
_, algo, _ = read_tlv(body, 0)
_, oidb, n2 = read_tlv(algo, 0)
_, params, _ = read_tlv(algo, n2)
_, kdf, n3 = read_tlv(params, 0)
_, koid, kend = read_tlv(kdf, 0)
_, kp, _ = read_tlv(kdf, kend)
_, salt, kend2 = read_tlv(kp, 0)
_, iterb, _ = read_tlv(kp, kend2)
rounds = int.from_bytes(iterb, 'big')
_, enc, _ = read_tlv(params, n3)
_, eoid, eend = read_tlv(enc, 0)
_, iv14, _ = read_tlv(enc, eend)
ct = item2[-16:]

def try_dec(key, iv, label):
    try:
        dec = Cipher(algorithms.AES(key), modes.CBC(iv)).decryptor()
        pt = dec.update(ct) + dec.finalize()
        if pt.startswith(b"password-check") or b"password" in pt:
            print("MATCH", label, pt)
            return True
    except Exception:
        pass
    return False

pws = {
    'sha256(gs+pw)': hashlib.sha256(gs + b"").digest(),
    'sha256(pw+gs)': hashlib.sha256(b"" + gs).digest(),
    'empty': b"",
    'gs': gs,
    'sha256(gs)': hashlib.sha256(gs).digest(),
}
ivs = {
    '040e+iv14': bytes([4, 14]) + iv14,
    'iv14pad00': iv14 + b"\x00\x00",
    '00pad+iv14': b"\x00\x00" + iv14,
}
hits = 0
for pwname, pw in pws.items():
    for r in {rounds, 10000, 10003, 1000, 1}:
        key = hashlib.pbkdf2_hmac('sha256', pw, salt, r, 32)
        for ivname, iv in ivs.items():
            if try_dec(key, iv, f"pw={pwname} rounds={r} iv={ivname}"):
                hits += 1
print("hits:", hits)
