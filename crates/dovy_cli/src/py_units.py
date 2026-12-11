# Copyright (c) 2026 Nassim MOUALEK
# SPDX-License-Identifier: MIT OR Apache-2.0

# The units of `dovy migrate --from python` (spec 16.2, step 4). Run as
# `python -I py_units.py FILE...`: prints JSON with, for each file, its
# top-level functions and classes as units (name, kind, lines, source, and
# the names of the other units it uses), and what is left of the
# module (imports and statements) as one unit named `<module>`. Uses
# name units of any of the files.

import ast
import json
import sys


def names_used(node):
    used = set()
    for n in ast.walk(node):
        if isinstance(n, ast.Name):
            used.add(n.id)
        elif isinstance(n, ast.Attribute):
            used.add(n.attr)
    return used


def units_of(path):
    with open(path, encoding="utf-8") as f:
        text = f.read()
    tree = ast.parse(text, filename=path)
    lines = text.splitlines(keepends=True)
    units = []
    rest = []
    for node in tree.body:
        start = node.lineno
        if getattr(node, "decorator_list", None):
            start = min(d.lineno for d in node.decorator_list)
        end = node.end_lineno
        source = "".join(lines[start - 1 : end])
        if isinstance(node, (ast.FunctionDef, ast.AsyncFunctionDef, ast.ClassDef)):
            kind = "class" if isinstance(node, ast.ClassDef) else "function"
            units.append({"name": node.name, "kind": kind, "start": start, "end": end, "source": source, "uses": names_used(node)})
        else:
            rest.append((start, end, source, names_used(node)))
    if rest:
        used = set()
        for r in rest:
            used |= r[3]
        units.append({
            "name": "<module>",
            "kind": "module",
            "start": rest[0][0],
            "end": rest[-1][1],
            "source": "".join(r[2] for r in rest),
            "uses": used,
        })
    return units


def main():
    out = [{"file": path, "units": units_of(path)} for path in sys.argv[1:]]
    # Uses are kept only for names some unit of these files defines.
    defined = {u["name"] for f in out for u in f["units"]}
    for f in out:
        for u in f["units"]:
            u["uses"] = sorted(n for n in u["uses"] if n in defined and n != u["name"])
    json.dump({"files": out}, sys.stdout, indent=1)


main()
