#!/usr/bin/env bash
python3 - <<'PYEOF'
import sqlite3, glob
p = glob.glob('/home/bassam/.mozilla/firefox/*/logins.db')[0]
db = sqlite3.connect(f'file:{p}?mode=ro', uri=True)
print('loginsL rows:', db.execute('select count(*) from loginsL').fetchone()[0])
for r in db.execute('select origin, substr(secFields,1,50) from loginsL'):
    print(r)
k = glob.glob('/home/bassam/.mozilla/firefox/*/key4.db')[0]
db2 = sqlite3.connect(f'file:{k}?mode=ro', uri=True)
gs, item2 = db2.execute("select item1,item2 from metaData where id='password'").fetchone()
print('gs len', len(gs), 'item2 len', len(item2))
PYEOF
echo done