#!/usr/bin/env bash
python3 - <<'PYEOF'
import sqlite3, glob
p = glob.glob('/home/bassam/.config/mozilla/firefox/*/key4.db')[0]
db = sqlite3.connect(f'file:{p}?mode=ro', uri=True)
cols = [c[1] for c in db.execute("pragma table_info(nssPrivate)")]
print("has a11/a102:", 'a11' in cols, 'a102' in cols)
for r in db.execute("select a11, a102 from nssPrivate"):
    a11, a102 = r
    print("a11 len:", len(a11) if a11 else None, "a102:", a102.hex() if a102 else None)
PYEOF
echo done