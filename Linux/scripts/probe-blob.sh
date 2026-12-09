#!/usr/bin/env bash
python3 - <<'PYEOF'
import sqlite3
db=sqlite3.connect("file:/tmp/LoginData.copy?mode=ro",uri=True)
blob=db.execute("select password_value from logins").fetchone()[0]
print(blob.hex())
PYEOF