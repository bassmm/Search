#!/usr/bin/env bash
python3 - <<'PYEOF'
import sqlite3, glob
p = glob.glob('/home/bassam/.config/mozilla/firefox/*/key4.db')[0]
db = sqlite3.connect(f'file:{p}?mode=ro', uri=True)
gs, item2 = db.execute("select item1,item2 from metaData where id='password'").fetchone()
print("GS =", gs.hex())
print("ITEM2 =", item2.hex())
prof = p.rsplit('/',1)[0]
db2 = sqlite3.connect(f'file:{prof}/logins.db?mode=ro', uri=True)
sec = db2.execute("select secFields from loginsL").fetchone()[0]
print("SEC =", sec)
PYEOF
echo done