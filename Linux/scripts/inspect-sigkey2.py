#!/usr/bin/env python3
import sqlite3, glob, hashlib, hmac as hm, sys
from cryptography.hazmat.primitives.ciphers import Cipher, algorithms, modes
pat = sys.argv[1] if len(sys.argv) > 1 else '/home/bassam/.config/mozilla/firefox/*/key4.db'
p = glob.glob(pat)[0]
db = sqlite3.connect(f'file:{p}?mode=ro', uri=True)
gs, pw_item2 = db.execute("select item1,item2 from metaData where id='password'").fetchone()
sig_item1 = db.execute("select item1 from metaData where id like 'sig_key%'").fetchone()[0]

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

# sig_key: SEQ{ algo SEQ{OID, params SEQ{kdf SEQ{oid,kdfparams}, mac}}, OCTET sig }
_, sig_body, _ = read_tlv(sig_item1)
sig_parts = items(sig_body)
sig_octet = sig_parts[1][1]
sig_algo = items(sig_parts[0][1])
sig_params = items(sig_algo[1][1])
sig_kdf_params = items(items(sig_params[0][1])[1][1])
sig_salt = sig_kdf_params[0][1]
sig_iters = int.from_bytes(sig_kdf_params[1][1], 'big')
print("sig salt len", len(sig_salt), "iters", sig_iters, "sig octet", sig_octet.hex()[:32])

# password item2
_, body, _ = read_tlv(pw_item2)
top = items(body)
algo = items(top[0][1])
params = items(algo[1][1])
kdfp = items(items(params[0][1])[1][1])
pw_salt = kdfp[0][1]
pw_iters = int.from_bytes(kdfp[1][1], 'big')
enc = items(params[1][1])
iv14 = enc[1][1]
ct = top[1][1]
print("pw salt len", len(pw_salt), "iters", pw_iters, "ct len", len(ct))

def dec(key, iv, label):
    try:
        d = Cipher(algorithms.AES(key), modes.CBC(iv)).decryptor()
        pt = d.update(ct) + d.finalize()
        if pt.startswith(b"password-check"):
            print("ITEM2 MATCH:", label, pt)
            return True
    except Exception:
        pass
    return False

pw_inputs = {
    'empty': b"",
    'gs': gs,
    'sha256(gs)': hashlib.sha256(gs).digest(),
    'sha256(gs+empty)': hashlib.sha256(gs + b"").digest(),
    'sha256(empty)': hashlib.sha256(b"").digest(),
}
msgs = {
    'empty': b"",
    'gs': gs,
    'sig_key': b"sig_key",
    'pw_salt': pw_salt,
    'password-check': b"password-check",
    'sig_salt': sig_salt,
}
iv = bytes([4, 14]) + iv14
found = []
for pn, pw in pw_inputs.items():
    for it in {sig_iters, 10000, 10003, 32, 1}:
        K = hashlib.pbkdf2_hmac('sha256', pw, sig_salt, it, 32)
        if K == sig_octet:
            print(f"SIG MATCH direct: pw={pn} iters={it}")
            found.append((pn, it, K))
        for mn, msg in msgs.items():
            if hm.new(K, msg, hashlib.sha256).digest() == sig_octet:
                print(f"SIG MATCH hmac: pw={pn} iters={it} msg={mn}")
                found.append((pn, it, K))
print("sig found:", [(f[0], f[1]) for f in found])
# try item2 with classic + sig-derived keys
for pn, pw in pw_inputs.items():
    for it in {pw_iters, 10000, 10003, 32, 1}:
        key = hashlib.pbkdf2_hmac('sha256', pw, pw_salt, it, 32)
        dec(key, iv, f"classic pw={pn} iters={it}")
for pn, it, K in found:
    dec(K, iv, f"sigkey-direct pw={pn} iters={it}")
    for it2 in {pw_iters, 10000, 1, 32}:
        key2 = hashlib.pbkdf2_hmac('sha256', K, pw_salt, it2, 32)
        dec(key2, iv, f"sigkey->pw pw={pn} sigiters={it} iters2={it2}")
    dec(hm.new(K, pw_salt, hashlib.sha256).digest(), iv, f"hmac(K,pwsalt) pw={pn}")
print("done")
