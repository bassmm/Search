#!/usr/bin/env bash
python3 - <<'PYEOF'
import sqlite3,glob,json
p=glob.glob('/home/bassam/.config/mozilla/firefox/*.default-release/logins.db')[0]
db=sqlite3.connect(f'file:{p}?mode=ro',uri=True)
db.row_factory=sqlite3.Row
for r in db.execute("select * from loginsL"):
    d=dict(r)
    for k,v in d.items():
        print(k,"=",repr(v)[:300])
PYEOF
echo "--- key4.db tables:"
python3 - <<'PYEOF'
import sqlite3,glob
p=glob.glob('/home/bassam/.config/mozilla/firefox/*.default-release/key4.db')[0]
db=sqlite3.connect(f'file:{p}?mode=ro',uri=True)
print(list(db.execute("select name from sqlite_master where type='table'")))
for (t,) in db.execute("select name from sqlite_master where type='table'"):
    cols=[c[1] for c in db.execute(f"pragma table_info({t})")]
    n=db.execute(f"select count(*) from {t}").fetchone()[0]
    print(t,cols,"rows:",n)
PYEOF
echo done