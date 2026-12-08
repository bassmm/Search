#!/usr/bin/env python3
"""Extract the page scripts from the Swift sources into core/js/.

Reader.swift and Curtain.swift carry their JavaScript as Swift string
literals. This turns those literals into plain .js assets the Rust
core includes with include_str!, so the Linux browser runs the Mac
app's own script text instead of a retyped copy. Re-run after editing
the Swift originals:

    python3 scripts/extract-js.py
"""

import pathlib
import re

ROOT = pathlib.Path(__file__).resolve().parents[2]
OUT = ROOT / "Linux" / "core" / "js"
OUT.mkdir(parents=True, exist_ok=True)


def unescape(text: str) -> str:
    out = []
    i = 0
    while i < len(text):
        ch = text[i]
        if ch == "\\" and i + 1 < len(text):
            nxt = text[i + 1]
            if nxt == "n":
                out.append("\n")
            elif nxt == "t":
                out.append("\t")
            elif nxt == "r":
                out.append("\r")
            elif nxt == "u" and i + 2 < len(text) and text[i + 2] == "{":
                end = text.index("}", i + 2)
                out.append(chr(int(text[i + 3 : end], 16)))
                i = end + 1
                continue
            else:
                out.append(nxt)
            i += 2
            continue
        out.append(ch)
        i += 1
    return "".join(out)


def triple_quoted(source: str, marker: str) -> str:
    start = source.index(marker)
    start = source.index('"""', start) + 3
    end = source.index('"""', start)
    return unescape(source[start:end])


def write(name: str, text: str) -> None:
    path = OUT / name
    path.write_text(text, encoding="utf-8")
    print(f"wrote {path.relative_to(ROOT)} ({len(text)} chars)")


reader = (ROOT / "Sources" / "Search" / "Reader.swift").read_text(encoding="utf-8")
curtain = (ROOT / "Sources" / "Search" / "Curtain.swift").read_text(encoding="utf-8")

# The reader sheet: the joined parts of Reader.sheet, with the
# shared `dark` variables const substituted where Swift splices it in.
dark_start = reader.index("private static let dark =")
# The declaration runs to the sheet array; semicolons inside its own
# string literals are not its end.
dark_end = reader.index("static let sheet = [", dark_start)
dark_text = "".join(
    unescape(match.group(1)) for match in re.finditer(r'"((?:[^"\\]|\\.)*)"', reader[dark_start:dark_end])
)
sheet_start = reader.index("static let sheet = [")
sheet_end = reader.index("].joined()", sheet_start)
region = reader[sheet_start:sheet_end]
parts = []
i = 0
while i < len(region):
    ch = region[i]
    if ch == '"':
        j = i + 1
        buf = []
        while j < len(region):
            if region[j] == "\\" and j + 1 < len(region):
                buf.append(region[j : j + 2])
                j += 2
                continue
            if region[j] == '"':
                break
            buf.append(region[j])
            j += 1
        parts.append(unescape("".join(buf)))
        i = j + 1
        continue
    if region.startswith("dark", i) and not (region[i - 1].isalnum() or region[i - 1] == "_"):
        parts.append(dark_text)
        i += 4
        continue
    i += 1
sheet = "".join(parts)
write("reader-sheet.js", sheet)

# The present() helper and the guess body that follows it.
present = triple_quoted(reader, "static let present")
write("reader-present.js", present)
body = triple_quoted(reader, "static let script = present +")
write("reader-script.js", body)

# The veil sheets helper and the picker, with sheets inlined where
# Swift interpolates it.
sheets = triple_quoted(curtain, "static let sheets")
write("veil-sheets.js", sheets)
picker = triple_quoted(curtain, "static let picker").replace("\\(sheets)", sheets)
write("veil-picker.js", picker)

# The forms script: sign-in detection and filling, as Forms.swift
# holds it. It posts to the "officeForms" script message handler and
# answers fill/hasPassword calls from the browser, like the Mac.
forms = (ROOT / "Sources" / "Search" / "Forms.swift").read_text(encoding="utf-8")
write("forms-script.js", triple_quoted(forms, "static let script"))


def raw_string(source: str, marker: str) -> str:
    # A Swift raw string (#\"\"\"...\"\"\"#): its text is taken
    # verbatim — backslashes in the JavaScript are literal, and
    # the script holds no interpolation of its own.
    start = source.index(marker)
    start = source.index('#"""', start) + 4
    end = source.index('"""#', start)
    return source[start:end]


# Dusk's page script and its colour engine, as Dusk.swift and
# DuskColours.swift hold them. The engine goes where the page
# script's /*COLOURS*/ slot sits, as Dusk.page does.
dusk = (ROOT / "Sources" / "Search" / "Dusk.swift").read_text(encoding="utf-8")
write("dusk-script.js", raw_string(dusk, "static let script"))
colours = (ROOT / "Sources" / "Search" / "DuskColours.swift").read_text(encoding="utf-8")
write("dusk-colours.js", raw_string(colours, "static let engine"))
