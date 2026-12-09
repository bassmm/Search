#!/usr/bin/env bash
for P in ~/.config/mozilla/firefox/*/; do
  echo "== $P"
  ls "$P" 2>/dev/null | grep -iE "logins|key4" || echo "  (no login files)"
  [ -f "$P/logins.json" ] && python3 -c "import json;d=json.load(open('$P/logins.json'));print('  logins.json rows:',len(d.get('logins',[])))"
  [ -f "$P/logins.db" ] && python3 -c "
import sqlite3
db=sqlite3.connect('file:$P/logins.db?mode=ro',uri=True)
print('  loginsL rows:',db.execute('select count(*) from loginsL').fetchone()[0],' loginsM rows:',db.execute('select count(*) from loginsM').fetchone()[0])
"
done
echo "--- bookmarks (moz_bookmarks joined):"
cp ~/.config/mozilla/firefox/cay4tuny.default-release/places.sqlite /tmp/places2.copy 2>/dev/null || true
python3 - <<'PYEOF'
import sqlite3
db=sqlite3.connect("file:/tmp/places2.copy?mode=ro",uri=True)
try:
    rows=list(db.execute("select p.url,b.title from moz_bookmarks b join moz_places p on b.fk=p.id"))
    print("bookmarks:",rows)
except Exception as e:
    print("err",e)
PYEOF
cat ~/.config/mozilla/firefox/profiles.ini
echo done