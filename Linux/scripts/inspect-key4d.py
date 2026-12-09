#!/usr/bin/env python3
import sqlite3, glob
p = glob.glob('/home/bassam/.config/mozilla/firefox/*.default-release/key4.db')[0]
db = sqlite3.connect(f'file:{p}?mode=ro', uri=True)
for row in db.execute("select id, item1, item2 from metaData"):
    print(row[0], "item1 len", len(row[1]), row[1].hex()[:60])
    print("   item2 len", len(row[2]) if row[2] else None)
