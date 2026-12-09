#!/usr/bin/env bash
set -eu
pkill -f "chrome/chrome" 2>/dev/null || true
sleep 2
cp ~/.config/google-chrome/Default/"Login Data" /tmp/LoginData.copy
python3 - <<'PYEOF'
import sqlite3, hashlib
p="/tmp/LoginData.copy"
db=sqlite3.connect(f"file:{p}?mode=ro",uri=True)
rows=list(db.execute("select origin_url,username_value,password_value from logins"))
print("rows:",len(rows))
for origin,user,blob in rows:
    print(origin,user,"prefix:",blob[:3],"len:",len(blob))
try:
    from cryptography.hazmat.primitives.ciphers import Cipher, algorithms, modes
    have=True
except ImportError:
    have=False
    print("no cryptography lib")
if have and rows:
    blob=rows[0][2]
    if blob[:3]==b"v10":
        body=blob[3:]
        for name,pw,iters in [("peanuts/1",b"peanuts",1),("peanutsalt/1",b"peanutsalt",1),("peanutsalt/1003",b"peanutsalt",1003),("peanuts/1003",b"peanuts",1003)]:
            key=hashlib.pbkdf2_hmac("sha1",pw,b"saltysalt",iters,16)
            dec=Cipher(algorithms.AES(key),modes.CBC(b" "*16)).decryptor()
            pt=dec.update(body)+dec.finalize()
            pad=pt[-1]
            cand=pt[:-pad] if 0<pad<=16 else pt
            print(name,"->",cand)
PYEOF
echo "--- bookmarks file:"
python3 -c "import json;d=json.load(open('$HOME/.config/google-chrome/Default/Bookmarks'));print(json.dumps(d)[:400])"
echo done