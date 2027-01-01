#!/usr/bin/env python3
# Copyright (c) 2026 Nassim MOUALEK
# SPDX-License-Identifier: MIT OR Apache-2.0
"""Write damaged copies of Dovy source files, to compare the two front
ends on text that does not parse: `compare.py` is then run on the output
directory.

    python3 src/compiler/tools/mutate.py --out /tmp/mutants --count 4000 --seed 1 tests std
"""
import argparse
import os
import random

PIECES = [
    "{", "}", "(", ")", "[", "]", "<", ">", ">>", ">=", "\"", "\"\"\"", "'", "$", "${", "\\", ",", ".", "..", "..<",
    "...", ":", ";", "!", "?", "?.", "??", "@", "#", "\t", "\n", "\r\n", " ", "->", "=", "==", "/*", "*/", "//",
    "///", "r\"", "0x", "1e", "5s", "1.5", "_", "é", "😀", " ", "​", "é", "λ", "٣", "²", "\x00", "\x7f",
    "if ", "else ", "fun ", "let ", "var ", "match ", "is ", "not ", "in ", "as ", "return ", "for ", "while ",
    "class ", "value ", "enum ", "trait ", "extend ", "import ", "pub ", "get ", "set ", "init ", "select ",
    "comptime ", "lazy ", "use ", "type ", "any ", "some ", "dyn ", "shared ", "test ", "where ", "by ", "then ",
]


def mutate(rng, text):
    for _ in range(rng.randint(1, 4)):
        if not text:
            break
        at = rng.randrange(len(text) + 1)
        how = rng.randrange(6)
        if how == 0:
            text = text[:at] + rng.choice(PIECES) + text[at:]
        elif how == 1:
            text = text[:at] + text[at + rng.randint(1, 12):]
        elif how == 2:
            text = text[:at]
        elif how == 3:
            end = min(len(text), at + rng.randint(1, 40))
            text = text[:at] + text[at:end] + text[at:end] + text[end:]
        elif how == 4:
            other = rng.randrange(len(text) + 1)
            a, b = min(at, other), max(at, other)
            text = text[:a] + text[b:b + 20] + text[a:b] + text[b + 20:]
        else:
            text = text[:at] + rng.choice(PIECES) + text[at + 1:]
    return text


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--out", required=True)
    ap.add_argument("--count", type=int, default=1000)
    ap.add_argument("--seed", type=int, default=1)
    ap.add_argument("--limit", type=int, default=6000, help="skip sources longer than this many bytes")
    ap.add_argument("roots", nargs="+")
    args = ap.parse_args()
    files = []
    for root in args.roots:
        for folder, dirs, names in os.walk(root):
            dirs[:] = [d for d in dirs if d not in ("target", ".git")]
            files += [os.path.join(folder, n) for n in names if n.endswith(".dovy")]
    files = sorted(f for f in files if os.path.getsize(f) <= args.limit)
    rng = random.Random(args.seed)
    os.makedirs(args.out, exist_ok=True)
    for i in range(args.count):
        source = rng.choice(files)
        with open(source, encoding="utf-8") as f:
            text = f.read()
        with open(os.path.join(args.out, f"m{i:05}.dovy"), "w", encoding="utf-8", newline="") as f:
            f.write(mutate(rng, text))


if __name__ == "__main__":
    main()
