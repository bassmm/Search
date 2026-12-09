#!/usr/bin/env bash
python3 - <<'PYEOF'
import sqlite3
for name in ['idowqr1f.default-esr','mkjzq6vn.default']:
    p=f'/home/bassam/.mozilla/firefox/{name}/key4.db'
    db=sqlite3.connect(f'file:{p}?mode=ro',uri=True)
    rows=db.execute("select a11, a102 from nssPrivate").fetchall()
    print(name, "nssPrivate rows:", len(rows), [(len(a) if a else 0, a2.hex() if a2 else None) for a,a2 in rows])
PYEOF
echo done