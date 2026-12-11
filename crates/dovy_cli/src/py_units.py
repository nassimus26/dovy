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


def decorator_name(d):
    d = d.func if isinstance(d, ast.Call) else d
    return d.attr if isinstance(d, ast.Attribute) else getattr(d, "id", "")


def caught_names(tree):
    """The exception names some `except` of the module catches."""
    out = set()
    for n in ast.walk(tree):
        if isinstance(n, ast.ExceptHandler) and n.type is not None:
            for t in n.type.elts if isinstance(n.type, ast.Tuple) else [n.type]:
                name = t.attr if isinstance(t, ast.Attribute) else getattr(t, "id", None)
                if name:
                    out.add(name)
    return out


def class_facts(node, tree):
    """Value or class, and shared between threads (16.3)."""
    facts = []
    frozen = any(
        decorator_name(d) == "dataclass"
        and isinstance(d, ast.Call)
        and any(k.arg == "frozen" and getattr(k.value, "value", False) is True for k in d.keywords)
        for d in node.decorator_list
    )
    named_tuple = any(getattr(b, "id", getattr(b, "attr", "")) == "NamedTuple" for b in node.bases)
    dataclass = any(decorator_name(d) == "dataclass" for d in node.decorator_list)
    locks = [
        n.lineno
        for n in ast.walk(node)
        if isinstance(n, ast.Call) and getattr(n.func, "attr", getattr(n.func, "id", "")) in ("Lock", "RLock", "Condition")
    ]
    mutated = None
    for m in node.body:
        if isinstance(m, (ast.FunctionDef, ast.AsyncFunctionDef)) and m.name not in ("__init__", "__post_init__"):
            for n in ast.walk(m):
                targets = n.targets if isinstance(n, ast.Assign) else [n.target] if isinstance(n, ast.AugAssign) else []
                for t in targets:
                    if isinstance(t, ast.Attribute) and getattr(t.value, "id", "") == "self":
                        mutated = mutated or n.lineno
    facts += kept_and_changed(node)
    if locks:
        facts.append({"check": "shared", "text": f"`{node.name}` takes a lock (line {locks[0]}): it is a `shared class`, whose methods lock."})
    elif frozen or named_tuple:
        why = "a frozen dataclass" if frozen else "a NamedTuple"
        facts.append({"check": "value", "text": f"`{node.name}` is {why}: it is a `value`, compared by contents."})
    elif dataclass and mutated is None:
        facts.append({"check": "value", "text": f"`{node.name}` is a dataclass whose fields no method changes: it is a `value`."})
    else:
        why = f"its attributes change after construction (line {mutated})" if mutated else "Python compares its instances by identity"
        facts.append({"check": "class", "text": f"`{node.name}` keeps its identity, since {why}: it is a `class`."})
    return facts


def kept_and_changed(node):
    """Lists and dicts a class keeps as it was given them and changes in
    place (16.3, aliasing): Python's caller sees the change, which a Dovy
    value collection does not give."""
    init = next((m for m in node.body if isinstance(m, ast.FunctionDef) and m.name == "__init__"), None)
    if init is None:
        return []
    params = {a.arg for a in init.args.args[1:] + init.args.kwonlyargs}
    kept = {}
    for n in ast.walk(init):
        if isinstance(n, ast.Assign) and isinstance(n.value, ast.Name) and n.value.id in params:
            for t in n.targets:
                if isinstance(t, ast.Attribute) and getattr(t.value, "id", "") == "self":
                    kept.setdefault(t.attr, (n.value.id, n.lineno))
    facts = []
    for attr, (param, line) in kept.items():
        changed = None
        for m in node.body:
            if not isinstance(m, (ast.FunctionDef, ast.AsyncFunctionDef)) or m.name == "__init__":
                continue
            for n in ast.walk(m):
                def is_attr(x):
                    return isinstance(x, ast.Attribute) and x.attr == attr and getattr(x.value, "id", "") == "self"
                if isinstance(n, ast.Call) and isinstance(n.func, ast.Attribute) and is_attr(n.func.value) and n.func.attr in MUTATORS:
                    changed = changed or n.lineno
                targets = n.targets if isinstance(n, (ast.Assign, ast.Delete)) else []
                if any(isinstance(t, ast.Subscript) and is_attr(t.value) for t in targets):
                    changed = changed or n.lineno
        if changed:
            facts.append({
                "check": "aliased",
                "name": attr,
                "text": f"`{node.name}` keeps the `{param}` it is given (line {line}) and changes it in place (line {changed}), so in Python the caller's object changes too: if the caller reads it afterwards, use `py.PyList<T>` for a list, shared by both, rather than a `List`.",
            })
    return facts


def function_facts(node, caught):
    """Nullable parameters and result, and exceptions (16.3)."""
    facts = []
    args = node.args.args + node.args.kwonlyargs
    defaults = [None] * (len(node.args.args) - len(node.args.defaults)) + node.args.defaults + node.args.kw_defaults
    for a, d in zip(args, defaults):
        if a.arg in ("self", "cls"):
            continue
        tested = any(
            isinstance(n, ast.Compare)
            and getattr(n.left, "id", None) == a.arg
            and any(isinstance(o, (ast.Is, ast.IsNot)) for o in n.ops)
            and any(isinstance(c, ast.Constant) and c.value is None for c in n.comparators)
            for n in ast.walk(node)
        )
        if (isinstance(d, ast.Constant) and d.value is None) or tested:
            why = "defaults to None" if isinstance(d, ast.Constant) and d.value is None else "is tested against None"
            facts.append({"check": "nullable", "name": a.arg, "text": f"`{a.arg}` {why}: its type is nullable (`T?`)."})
    for a in args:
        if a.arg in ("self", "cls"):
            continue
        line = changed_in_place(node, a.arg)
        if line:
            facts.append({
                "check": "inout",
                "name": a.arg,
                "text": f"`{a.arg}` is changed in place (line {line}) and the caller sees the change: make it an `inout` parameter, passed with `&`.",
            })
    growing = grows(node)
    if growing:
        name, line = growing
        facts.append({
            "check": "grows",
            "name": name,
            "text": f"If `{name}` holds integers, it can grow without bound (line {line}), and Python's integers never overflow: use `BigInt` for it unless its range is known to fit 64 bits (`Int` fails on overflow).",
        })
    returns = [n for n in ast.walk(node) if isinstance(n, ast.Return)]
    gives_none = any(r.value is None or (isinstance(r.value, ast.Constant) and r.value.value is None) for r in returns)
    gives_value = any(r.value is not None and not (isinstance(r.value, ast.Constant) and r.value.value is None) for r in returns)
    if gives_none and gives_value:
        facts.append({"check": "nullable_result", "text": f"`{node.name}` returns None on some paths: its result is nullable (`T?`)."})
    for n in ast.walk(node):
        if isinstance(n, ast.Raise) and n.exc is not None:
            e = n.exc.func if isinstance(n.exc, ast.Call) else n.exc
            name = e.attr if isinstance(e, ast.Attribute) else getattr(e, "id", None)
            if not name:
                continue
            if name in caught:
                text = f"It raises `{name}` (line {n.lineno}), which the program catches: return `Result<T, PyError>` with `PyError(\"{name}\", ...)`."
            else:
                text = f"It raises `{name}` (line {n.lineno}), which nothing catches: that is a failure, `fail(\"{name}: ...\")`."
            facts.append({"check": "raises", "name": name, "text": text})
    return facts


MUTATORS = {
    "append", "extend", "insert", "pop", "remove", "clear", "sort", "reverse",
    "update", "setdefault", "popitem", "add", "discard", "difference_update",
    "intersection_update", "symmetric_difference_update",
}


def changed_in_place(node, name):
    """The first line where a function changes the object its parameter
    `name` holds (a mutating method, an item assigned or deleted, `+=`),
    or None; a parameter the function rebinds first is its own."""
    def is_name(n):
        return isinstance(n, ast.Name) and n.id == name

    for n in ast.walk(node):
        if isinstance(n, (ast.Assign, ast.AnnAssign)) and any(is_name(t) for t in (n.targets if isinstance(n, ast.Assign) else [n.target])):
            return None
    lines = []
    for n in ast.walk(node):
        if isinstance(n, ast.Call) and isinstance(n.func, ast.Attribute) and is_name(n.func.value) and n.func.attr in MUTATORS:
            lines.append(n.lineno)
        targets = n.targets if isinstance(n, (ast.Assign, ast.Delete)) else [n.target] if isinstance(n, ast.AugAssign) else []
        for t in targets:
            if isinstance(t, ast.Subscript) and is_name(t.value):
                lines.append(n.lineno)
            elif isinstance(n, ast.AugAssign) and is_name(t) and isinstance(n.value, (ast.List, ast.ListComp, ast.Dict, ast.Set)):
                lines.append(n.lineno)
    return min(lines) if lines else None


def grows(node):
    """An integer that can pass 64 bits (16.3, range analysis): a power
    whose exponent is not a small constant, or a name multiplied or
    shifted left by itself or another variable inside a loop. Returns
    the name (or the expression's text) and the line, or None."""
    for n in ast.walk(node):
        if isinstance(n, ast.BinOp) and isinstance(n.op, ast.Pow):
            e = n.right
            small = isinstance(e, ast.Constant) and isinstance(e.value, int) and e.value < 32
            base_float = isinstance(n.left, ast.Constant) and isinstance(n.left.value, float)
            if not small and not base_float:
                return ast.unparse(n), n.lineno
    for loop in ast.walk(node):
        if not isinstance(loop, (ast.For, ast.While)):
            continue
        for n in ast.walk(loop):
            if (
                isinstance(n, ast.AugAssign)
                and isinstance(n.op, (ast.Mult, ast.LShift, ast.Pow))
                and isinstance(n.target, ast.Name)
                and not (isinstance(n.value, ast.Constant) and isinstance(n.value.value, float))
            ):
                return n.target.id, n.lineno
    return None


def default_text(d):
    """A parameter's default as Dovy source, for the bridge's stubs: a
    constant, or None when there is no default; anything else is `?`."""
    if d is None:
        return None
    if isinstance(d, ast.Constant):
        v = d.value
        if v is None:
            return "null"
        if isinstance(v, bool):
            return "true" if v else "false"
        if isinstance(v, (int, float)):
            return repr(v)
        if isinstance(v, str):
            return '"' + v.replace("\\", "\\\\").replace('"', '\\"').replace("$", "\\$").replace("\n", "\\n") + '"'
    if isinstance(d, ast.UnaryOp) and isinstance(d.op, ast.USub) and isinstance(d.operand, ast.Constant):
        return "-" + repr(d.operand.value)
    return "?"


def imports_of(path):
    """The module's top-level imports, as source."""
    with open(path, encoding="utf-8") as f:
        text = f.read()
    tree = ast.parse(text, filename=path)
    return "".join(ast.get_source_segment(text, n) + "\n" for n in tree.body if isinstance(n, (ast.Import, ast.ImportFrom)))


def units_of(path):
    with open(path, encoding="utf-8") as f:
        text = f.read()
    tree = ast.parse(text, filename=path)
    caught = caught_names(tree)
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
            facts = class_facts(node, tree) if kind == "class" else function_facts(node, caught)
            if kind == "class":
                for m in node.body:
                    if isinstance(m, (ast.FunctionDef, ast.AsyncFunctionDef)):
                        facts += [dict(f, text=f"In `{m.name}`: " + f["text"]) for f in function_facts(m, caught) if f["check"] != "nullable_result"]
            params = []
            if kind == "function":
                a = node.args
                defaults = [None] * (len(a.args) - len(a.defaults)) + a.defaults
                for arg, d in zip(a.args, defaults):
                    params.append({"name": arg.arg, "default": default_text(d)})
            units.append({
                "name": node.name,
                "kind": kind,
                "params": params,
                "start": start,
                "end": end,
                "source": source,
                "uses": names_used(node),
                "facts": facts,
            })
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
            "facts": [],
        })
    return units


def statements(path):
    """The lines where a statement with code starts, the denominator of the
    report's lines executed (docstrings, `pass`, `global` and `nonlocal`
    have no code of their own)."""
    with open(path, encoding="utf-8") as f:
        tree = ast.parse(f.read(), filename=path)
    lines = set()
    for n in ast.walk(tree):
        if not isinstance(n, ast.stmt) or isinstance(n, (ast.Pass, ast.Global, ast.Nonlocal)):
            continue
        if isinstance(n, ast.Expr) and isinstance(n.value, ast.Constant) and isinstance(n.value.value, str):
            continue
        if isinstance(n, (ast.FunctionDef, ast.AsyncFunctionDef, ast.ClassDef)) and n.decorator_list:
            # The definition runs at its first decorator's line.
            lines.add(n.decorator_list[0].lineno)
            continue
        lines.add(n.lineno)
    return sorted(lines)


def main():
    out = [
        {"file": path, "units": units_of(path), "statements": statements(path), "imports": imports_of(path)}
        for path in sys.argv[1:]
    ]
    # Uses are kept only for names some unit of these files defines.
    defined = {u["name"] for f in out for u in f["units"]}
    for f in out:
        for u in f["units"]:
            u["uses"] = sorted(n for n in u["uses"] if n in defined and n != u["name"])
    json.dump({"files": out}, sys.stdout, indent=1)


main()
