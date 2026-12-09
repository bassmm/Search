#!/usr/bin/env python3
import sqlite3, glob, hashlib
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
_, enc, _ = read_tlv(params, n3)
_, eoid, eend = read_tlv(enc, 0)
_, iv14, _ = read_tlv(enc, eend)
ct = item2[-16:]
iv = bytes([4, 14]) + iv14

def try_dec(key, label):
    dec = Cipher(algorithms.AES(key), modes.CBC(iv)).decryptor()
    pt = dec.update(ct) + dec.finalize()
    if pt.startswith(b"password-check"):
        print("MATCH", label, pt)
        return True
    return False

pws = {
    'sha256(gs)': hashlib.sha256(gs).digest(),
    'empty': b"",
    'gs': gs,
    'sha256(gs+sha256empty)': hashlib.sha256(gs + hashlib.sha256(b"").digest()).digest(),
}
salts = {
    'entry': salt,
    'gs+entry': gs + salt,
    'entry+gs': salt + gs,
}
hits = 0
for pn, pw in pws.items():
    for sn, s in salts.items():
        for r in (1, 10000, 10003):
            key = hashlib.pbkdf2_hmac('sha256', pw, s, r, 32)
            if try_dec(key, f"pw={pn} salt={sn} rounds={r}"):
                hits += 1
# NSS legacy KDF (hp/chp/pes) but SHA256
def hmac256(k, m):
    import hmac as hm
    return hm.new(k, m, hashlib.sha256).digest()
hp = hashlib.sha256(gs + b"").digest()
pes = (salt + b"\x00" * 20)[:20]
chp = hmac256(hp, salt)
k1 = hmac256(chp, pes + salt)
tk = hmac256(chp, pes)
k2 = hmac256(chp, tk + salt)
if try_dec((k1 + k2)[:32], "nss-legacy-sha256"):
    hits += 1
print("hits:", hits)
