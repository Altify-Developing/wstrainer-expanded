"""Merge translation TOML files: union of keys, one line per key, sorted the way the mod bakes them.

    python tools/merge_translations.py OUT BASE [OTHER ...]

BASE gives the header (everything up to and including [strings]) and wins on a clash; each OTHER
only adds keys BASE lacks (or has empty). Any file may be a git object spec such as
origin/main:translations/ru.toml. Comment lines inside [strings] are dropped, duplicates collapse.
"""

import subprocess
import sys
import tomllib


def read(spec):
    if ":" in spec and not spec[1:3] == ":\\" and not spec[1:3] == ":/":
        return subprocess.run(["git", "show", spec], capture_output=True, check=True).stdout.decode("utf-8")
    with open(spec, encoding="utf-8") as f:
        return f.read()


def q(s):
    return '"' + s.replace("\\", "\\\\").replace('"', '\\"').replace("\n", "\\n").replace("\t", "\\t") + '"'


def merge(out, base, others):
    text = read(base).replace("\r\n", "\n")
    head = text[: text.index("[strings]\n") + len("[strings]\n")]
    strings = dict(tomllib.loads(text).get("strings", {}))
    for o in others:
        for k, v in tomllib.loads(read(o).replace("\r\n", "\n")).get("strings", {}).items():
            if v and not strings.get(k):
                strings[k] = v
    keys = sorted(strings, key=lambda k: k.encode("utf-8"))
    body = "".join(f"{q(k)} = {q(strings[k])}\n" for k in keys)
    with open(out, "w", encoding="utf-8", newline="\n") as f:
        f.write(head + body)
    return len(keys)


if __name__ == "__main__":
    if len(sys.argv) < 3:
        sys.exit(__doc__)
    print(sys.argv[1], merge(sys.argv[1], sys.argv[2], sys.argv[3:]), "strings")
