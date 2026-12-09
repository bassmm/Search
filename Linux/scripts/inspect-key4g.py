#!/usr/bin/env python3
import sqlite3, glob, hashlib, sys, base64, json
from cryptography.hazmat.primitives.ciphers import Cipher, algorithms, modes
from cryptography.hazmat.primitives.ciphers.aead import AESGCM
pat = sys.argv[1]
p = glob.glob(pat)[0]
profile = p.rsplit('/', 1)[0]
db = sqlite3.connect(f'file:{p}?mode=ro', uri=True)
gs, item2 = db.execute("select item1,item2 from metaData where id='password'").fetchone()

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

def items(b):
    out = []
    i = 0
    while i < len(b):
        t, v, i = read_tlv(b, i)
        out.append((t, v))
    return out

def pbes2_params(der):
    _, body, _ = read_tlv(der)
    top = items(body)
    algo = items(top[0][1])
    params = items(algo[1][1])
    kdfp = items(items(params[0][1])[1][1])
    salt = kdfp[0][1]
    rounds = int.from_bytes(kdfp[1][1], 'big')
    enc = items(params[1][1])
    iv14 = enc[1][1]
    return salt, rounds, iv14, top[1][1]

def nss_unwrap(blob, gs, pw=b""):
    # passwordToKey: SHA384 if salt len 48 else SHA1, over gs+pw
    h = hashlib.sha384 if len(gs) == 48 else hashlib.sha1
    passkey = h(gs + pw).digest()
    salt, rounds, iv14, ct = pbes2_params(blob)
    key = hashlib.pbkdf2_hmac('sha256', passkey, salt, rounds, 32)
    iv = bytes([4, 14]) + iv14
    dec = Cipher(algorithms.AES(key), modes.CBC(iv)).decryptor()
    pt = dec.update(ct) + dec.finalize()
    return pt[:-pt[-1]] if 0 < pt[-1] <= 16 else pt

check = nss_unwrap(item2, gs)
print("password-check ->", check)

# SDR key candidates: unwrap every nssPrivate a11
rows = db.execute("select a11, a102 from nssPrivate").fetchall()
sdr = None
for a11, a102 in rows:
    if a11:
        try:
            cand = nss_unwrap(a11, gs)
            print("a11 unwrapped len:", len(cand), cand.hex()[:64])
            if len(cand) == 32:
                sdr = cand
        except Exception as e:
            print("a11 unwrap fail:", e)
if sdr:
    db2 = sqlite3.connect(f'file:{profile}/logins.db?mode=ro', uri=True)
    for origin, sec in db2.execute("select origin, secFields from loginsL"):
        parts = sec.split('.')
        def b64u(s):
            return base64.urlsafe_b64decode(s + "=" * (-len(s) % 4))
        iv = b64u(parts[2]); ct = b64u(parts[3]); tag = b64u(parts[4])
        for aad_name, aad in [("header", parts[0].encode()), ("none", None)]:
            try:
                pt = AESGCM(sdr).decrypt(iv, ct + tag, aad)
                print(f"JWE DECRYPTED aad={aad_name}: {pt!r}")
            except Exception as e:
                print(f"JWE aad={aad_name}: fail")
print("done")
