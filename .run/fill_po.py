"""Fill empty translations in PO files with the English source text (the fork convention)."""
import json
import re
import sys
from pathlib import Path

KEY = re.compile(r'^(msgid_plural|msgid|msgstr(?:\[\d+\])?)\s+(".*")$')


def fill(path: Path) -> int:
    text = path.read_text(encoding="utf-8")
    blocks = text.split("\n\n")
    changed = 0
    for bi, block in enumerate(blocks):
        lines = block.split("\n")
        vals = {}
        spans = {}
        current = None
        for i, line in enumerate(lines):
            m = KEY.match(line)
            if m:
                current = m.group(1)
                vals[current] = json.loads(m.group(2))
                spans[current] = (i, i, False)
            elif line.startswith('"') and current is not None:
                vals[current] += json.loads(line)
                a, _, _ = spans[current]
                spans[current] = (a, i, True)
            else:
                current = None
        msgid = vals.get("msgid", "")
        if not msgid:
            continue
        plural = vals.get("msgid_plural")
        done = False
        if plural is not None:
            for key in sorted(k for k in vals if k.startswith("msgstr[")):
                if vals[key] == "" and not spans[key][2]:
                    idx = int(key[len("msgstr["):-1])
                    lines[spans[key][0]] = f"{key} {json.dumps(msgid if idx == 0 else plural, ensure_ascii=False)}"
                    done = True
        elif "msgstr" in vals and vals["msgstr"] == "" and not spans["msgstr"][2]:
            lines[spans["msgstr"][0]] = f'msgstr {json.dumps(msgid, ensure_ascii=False)}'
            done = True
        if done:
            blocks[bi] = "\n".join(lines)
            changed += 1
    if changed:
        path.write_text("\n\n".join(blocks), encoding="utf-8")
    return changed


for arg in sys.argv[1:]:
    p = Path(arg)
    n = fill(p)
    print(f"{p.name}: filled {n}")
