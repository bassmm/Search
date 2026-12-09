#!/usr/bin/env bash
python3 - <<'PYEOF'
import sqlite3
p='/home/bassam/.mozilla/firefox/idowqr1f.default-esr/logins.db'
db=sqlite3.connect(f'file:{p}?mode=ro',uri=True)
try:
    print('loginsL rows:', db.execute('select count(*) from loginsL').fetchone()[0])
except Exception as e:
    print('err', e)
PYEOF
python3 Linux/scripts/inspect-key4f.py "/home/bassam/.mozilla/firefox/idowqr1f.default-esr/key4.db"
echo done