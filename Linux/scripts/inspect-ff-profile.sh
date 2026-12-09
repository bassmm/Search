#!/usr/bin/env bash
P=$(echo ~/.config/mozilla/firefox/*.default-release)
echo "profile=$P"
ls "$P" | grep -i login
python3 - "$P" <<'PYEOF'
import sqlite3,sys,os
p=os.path.join(sys.argv[1],"logins.db")
db=sqlite3.connect(f"file:{p}?mode=ro",uri=True)
print("tables:",list(db.execute("select name from sqlite_master where type='table'")))
for (t,) in db.execute("select name from sqlite_master where type='table'"):
    cols=list(db.execute(f"pragma table_info({t})"))
    print(t,[c[1] for c in cols])
    n=db.execute(f"select count(*) from {t}").fetchone()[0]
    print(" rows:",n)
PYEOF
echo "--- bookmarks in places:"
python3 - "$P" <<'PYEOF'
import sqlite3,sys,os,shutil
src=os.path.join(sys.argv[1],"places.sqlite")
shutil.copy(src,"/tmp/places.copy")
db=sqlite3.connect("file:/tmp/places.copy?mode=ro",uri=True)
for r in db.execute("select url,title from moz_places where url like '%8982%'"):
    print(r)
PYEOF
echo done