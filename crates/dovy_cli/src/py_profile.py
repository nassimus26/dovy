# Copyright (c) 2026 Nassim MOUALEK
# SPDX-License-Identifier: MIT OR Apache-2.0

# The type profiler of `dovy migrate profile --from python` (spec 16.2,
# step 2). Run as `python -I py_profile.py OUT.json ROOT SCRIPT [ARGS...]`:
# it runs SCRIPT as `__main__` and records, for every function whose file
# is under ROOT, the types its parameters, results and yields had, and
# for every class defined there the types its instances' attributes had.
# Containers are described by a sample of their elements. The result is
# JSON that `dovy` turns into Dovy signatures.

import dataclasses
import json
import os
import runpy
import sys

SAMPLE = 8
DEPTH = 4


def describe(v, depth=0):
    if v is None:
        return {"t": "none"}
    if isinstance(v, bool):
        return {"t": "bool"}
    if isinstance(v, int):
        return {"t": "int", "big": not (-(2**63) <= v < 2**63)}
    if isinstance(v, float):
        return {"t": "float"}
    if isinstance(v, str):
        return {"t": "str"}
    if isinstance(v, (bytes, bytearray)):
        return {"t": "bytes"}
    if depth >= DEPTH:
        return {"t": "other", "name": type(v).__qualname__}
    if isinstance(v, list):
        return {"t": "list", "of": union(v[:SAMPLE], depth)}
    if isinstance(v, (set, frozenset)):
        return {"t": "set", "of": union(list(v)[:SAMPLE], depth)}
    if isinstance(v, dict):
        items = list(v.items())[:SAMPLE]
        return {"t": "dict", "k": union([k for k, _ in items], depth), "v": union([x for _, x in items], depth)}
    if isinstance(v, tuple):
        if len(v) > SAMPLE:
            return {"t": "list", "of": union(v[:SAMPLE], depth)}
        return {"t": "tuple", "items": [union([x], depth) for x in v]}
    if callable(v) and not isinstance(v, type):
        return {"t": "func"}
    return {"t": "class", "name": type(v).__qualname__, "module": type(v).__module__}


def key(node):
    t = node["t"]
    if t in ("class", "other"):
        return t + ":" + node["name"]
    if t == "tuple":
        return "tuple:" + str(len(node["items"]))
    return t


def merge_into(u, node):
    """Adds `node` to the union `u` (a dict by key), merging containers."""
    k = key(node)
    old = u.get(k)
    if old is None:
        u[k] = node
        return
    t = node["t"]
    if t == "int":
        old["big"] = old["big"] or node["big"]
    elif t in ("list", "set"):
        for n in node["of"].values():
            merge_into(old["of"], n)
    elif t == "dict":
        for n in node["k"].values():
            merge_into(old["k"], n)
        for n in node["v"].values():
            merge_into(old["v"], n)
    elif t == "tuple":
        for mine, theirs in zip(old["items"], node["items"]):
            for n in theirs.values():
                merge_into(mine, n)


def union(values, depth):
    u = {}
    for v in values:
        merge_into(u, describe(v, depth + 1))
    return u


def as_json(u):
    """A union as a sorted list of nodes, with nested unions converted."""
    out = []
    for k in sorted(u):
        n = dict(u[k])
        for field in ("of", "k", "v"):
            if field in n:
                n[field] = as_json(n[field])
        if "items" in n:
            n["items"] = [as_json(i) for i in n["items"]]
        out.append(n)
    return out


class NoLiteral(Exception):
    pass


# Whether a class is the program's own, set by main.
OURS = lambda cls: False


def record_fields(v):
    """The constructor fields of one of the program's dataclasses or
    named tuples, in order, or None for other values."""
    cls = type(v)
    if isinstance(v, type) or "." in cls.__qualname__ or not OURS(cls):
        return None
    if dataclasses.is_dataclass(v):
        fs = dataclasses.fields(v)
        if any(not f.init for f in fs):
            raise NoLiteral()
        return [(f.name, getattr(v, f.name)) for f in fs]
    if isinstance(v, tuple) and hasattr(cls, "_fields"):
        return list(zip(cls._fields, v))
    attrs = getattr(v, "__dict__", None)
    if isinstance(attrs, dict) and id(v) in CONSTRUCTED:
        return list(attrs.items())
    return None


# Objects of the program's other classes, by id: the object, its
# constructor call as Dovy source, and its attributes as literals when
# `__init__` returned. Such an object is written as that constructor
# call while its attributes are unchanged since.
CONSTRUCTED = {}


def plain_literal(v):
    entry = CONSTRUCTED.get(id(v))
    if entry is None or entry[0] is not v:
        raise NoLiteral()
    now = [(n, literal(x)) for n, x in vars(v).items()]
    if now != entry[2]:
        raise NoLiteral()
    return entry[1]


def literal(v, depth=0, result=False):
    """A value as Dovy source text, for the recorded examples; values
    with no literal form (objects, sets, NaN) raise NoLiteral. The
    program's dataclasses and named tuples are written as constructor
    calls; in a result only frozen ones, which become values and so
    compare by contents."""
    if depth > DEPTH:
        raise NoLiteral()
    fields = record_fields(v)
    if fields is not None and not dataclasses.is_dataclass(v) and not isinstance(v, tuple):
        # A plain class compares by identity: never in a result.
        if result:
            raise NoLiteral()
        return plain_literal(v)
    if fields is not None:
        params = getattr(type(v), "__dataclass_params__", None)
        if result and params is not None and not params.frozen:
            raise NoLiteral()
        return type(v).__qualname__ + "(" + ", ".join(literal(x, depth + 1, result) for _, x in fields) + ")"
    if v is None:
        return "null"
    if isinstance(v, bool):
        return "true" if v else "false"
    if isinstance(v, int):
        if not (-(2**63) < v < 2**63):
            raise NoLiteral()
        return str(v)
    if isinstance(v, float):
        if v != v or v in (float("inf"), float("-inf")):
            raise NoLiteral()
        text = repr(v)
        return text if any(c in text for c in ".en") else text + ".0"
    if isinstance(v, str):
        out = []
        for c in v:
            if c in '"\\$':
                out.append("\\" + c)
            elif c == "\n":
                out.append("\\n")
            elif c == "\t":
                out.append("\\t")
            elif c == "\r":
                out.append("\\r")
            elif ord(c) < 32:
                raise NoLiteral()
            else:
                out.append(c)
        return '"' + "".join(out) + '"'
    if isinstance(v, list):
        if len(v) > 32:
            raise NoLiteral()
        return "[" + ", ".join(literal(x, depth + 1, result) for x in v) + "]"
    if isinstance(v, tuple):
        if len(v) < 2 or len(v) > 8:
            raise NoLiteral()
        return "(" + ", ".join(literal(x, depth + 1, result) for x in v) + ")"
    if isinstance(v, dict):
        if len(v) > 32:
            raise NoLiteral()
        if not v:
            return "[:]"
        return "[" + ", ".join(literal(k, depth + 1) + ": " + literal(x, depth + 1, result) for k, x in v.items()) + "]"
    raise NoLiteral()


EXAMPLES = 3


def nested_dict(v, inside=False):
    if isinstance(v, dict):
        return inside or any(nested_dict(x, True) for x in v.values())
    if isinstance(v, (list, tuple)):
        return any(nested_dict(x, True) for x in v)
    return False


def main():
    out_path, root, script = sys.argv[1], os.path.realpath(sys.argv[2]), sys.argv[3]
    sys.argv = sys.argv[3:]
    sys.path.insert(0, os.path.dirname(os.path.realpath(script)))
    functions = {}
    classes = {}
    mine = {}

    def ours(code):
        r = mine.get(code)
        if r is None:
            # Functions only (CO_OPTIMIZED), not module or class bodies,
            # and files on disk under ROOT, not `<frozen ...>` modules, nor
            # the `__annotate__` functions Python 3.14 makes of annotations.
            name = code.co_filename
            r = (
                bool(code.co_flags & 0x1)
                and not name.startswith("<")
                and os.path.realpath(name).startswith(root + os.sep)
                and code.co_name
                not in ("<genexpr>", "<listcomp>", "<dictcomp>", "<setcomp>", "<lambda>", "__annotate__")
            )
            mine[code] = r
        return r

    def entry(code):
        e = functions.get(code)
        if e is None:
            names = code.co_varnames[: code.co_argcount + code.co_kwonlyargcount]
            e = {
                "file": os.path.relpath(os.path.realpath(code.co_filename), root).replace(os.sep, "/"),
                "line": code.co_firstlineno,
                "name": code.co_qualname,
                "params": [(n, {}) for n in names],
                "returns": {},
                "yields": {},
                "generator": bool(code.co_flags & 0x20),
                "calls": 0,
                "examples": [],
            }
            functions[code] = e
        return e

    def fields(obj):
        cls = type(obj)
        if cls.__module__ != "__main__" and not ours_module(cls):
            return
        attrs = getattr(obj, "__dict__", None)
        if not isinstance(attrs, dict):
            return
        c = classes.setdefault(cls.__qualname__, {})
        for name, value in list(attrs.items())[:64]:
            merge_into(c.setdefault(name, {}), describe(value))

    def ours_module(cls):
        m = sys.modules.get(cls.__module__)
        f = getattr(m, "__file__", None)
        return f is not None and os.path.realpath(f).startswith(root + os.sep)

    global OURS
    OURS = lambda cls: cls.__module__ == "__main__" or ours_module(cls)
    mon = sys.monitoring
    tool = mon.PROFILER_ID
    # The arguments of the calls in progress, as literals, so a return can
    # be paired with them; None where they have no literal form.
    pending = []

    def wants_examples(code, e):
        # Module-level functions, and methods of module-level classes
        # called on an instance (`self` first), but not `__dunder__` ones.
        parts = code.co_qualname.split(".")
        method = (
            len(parts) == 2
            and not parts[1].startswith("__")
            and code.co_argcount > 0
            and code.co_varnames[0] == "self"
        )
        return len(e["examples"]) < EXAMPLES and (len(parts) == 1 or method) and not e["generator"]

    # Constructions in progress: the code of `__init__`, the object and
    # its arguments as literals, or None.
    inits = []

    def is_init(code):
        parts = code.co_qualname.split(".")
        return len(parts) == 2 and parts[1] == "__init__" and code.co_argcount > 0 and code.co_varnames[0] == "self"

    def on_start(code, offset):
        if not ours(code):
            return mon.DISABLE
        frame = sys._getframe(1)
        e = entry(code)
        e["calls"] += 1
        if e["calls"] > 1000:
            return None
        local = frame.f_locals
        if is_init(code) and len(CONSTRUCTED) < 1000:
            try:
                names = code.co_varnames[1 : code.co_argcount]
                inits.append((code, local["self"], [literal(local[n]) for n in names]))
            except (NoLiteral, KeyError, RecursionError):
                inits.append((code, local.get("self"), None))
        for name, u in e["params"]:
            if name in local and name not in ("self", "cls"):
                merge_into(u, describe(local[name]))
        if wants_examples(code, e):
            try:
                # The argument objects themselves too: what the caller sees
                # of them after the call, even if the parameter is rebound.
                objs = [local[name] for name, _ in e["params"]]
                args = [literal(o) for o in objs]
                # A method's receiver also by field, to see what it changes.
                before = record_fields(local["self"]) if "." in code.co_qualname else None
                before = None if before is None else [(n, literal(x)) for n, x in before]
            except (NoLiteral, KeyError, RecursionError):
                args, before, objs = None, None, None
            pending.append((code, args, before, objs))
        return None

    def on_return(code, offset, value):
        if not ours(code):
            return mon.DISABLE
        e = entry(code)
        if e["calls"] > 1000:
            return None
        if not e["generator"]:
            merge_into(e["returns"], describe(value))
        if pending and pending[-1][0] is code:
            _, args, before, objs = pending.pop()
            if args is not None and wants_examples(code, e):
                try:
                    # `==` compares maps, but not yet maps inside lists,
                    # tuples or other maps: such a result is compared by
                    # its text.
                    example = {"args": args, "result": literal(value, result=True), "text": nested_dict(value)}
                    if before is not None:
                        obj = sys._getframe(1).f_locals.get("self")
                        after = [(n, literal(x)) for n, x in record_fields(obj) or []]
                        example["changed"] = [[n, x] for (n, x), (_, old) in zip(after, before) if x != old]
                    # Arguments the call changed in place (not the receiver),
                    # by position: the translation takes them `inout`.
                    first = 1 if before is not None else 0
                    changed = [[i, literal(o)] for i, o in enumerate(objs) if i >= first and literal(o) != args[i]]
                    if changed:
                        example["inout"] = changed
                    if example not in e["examples"]:
                        e["examples"].append(example)
                except (NoLiteral, RecursionError):
                    pass
        if code.co_argcount > 0 and code.co_varnames[0] == "self":
            obj = sys._getframe(1).f_locals.get("self")
            if obj is not None:
                fields(obj)
        if inits and inits[-1][0] is code:
            _, obj, args = inits.pop()
            cls = type(obj)
            if args is not None and "." not in cls.__qualname__ and not dataclasses.is_dataclass(obj) and OURS(cls):
                try:
                    CONSTRUCTED[id(obj)] = (obj, cls.__qualname__ + "(" + ", ".join(args) + ")", [])
                    CONSTRUCTED[id(obj)] = (obj, CONSTRUCTED[id(obj)][1], [(n, literal(x)) for n, x in vars(obj).items()])
                except (NoLiteral, RecursionError, TypeError):
                    CONSTRUCTED.pop(id(obj), None)
        return None

    def on_unwind(code, offset, exception):
        if pending and pending[-1][0] is code:
            pending.pop()
        if inits and inits[-1][0] is code:
            inits.pop()
        return None

    # The lines of the program's own files that ran, for the report's
    # lines executed; each location reports once, then is disabled.
    lines = {}
    files = {}

    def on_line(code, line):
        f = files.get(code.co_filename)
        if f is None:
            name = code.co_filename
            real = os.path.realpath(name)
            f = "" if name.startswith("<") or not real.startswith(root + os.sep) else os.path.relpath(real, root).replace(os.sep, "/")
            files[code.co_filename] = f
        if not f:
            return mon.DISABLE
        lines.setdefault(f, set()).add(line)
        return mon.DISABLE

    def on_yield(code, offset, value):
        if not ours(code):
            return mon.DISABLE
        e = entry(code)
        if e["calls"] <= 1000:
            merge_into(e["yields"], describe(value))
        return None

    mon.use_tool_id(tool, "dovy-migrate-profile")
    mon.register_callback(tool, mon.events.PY_START, on_start)
    mon.register_callback(tool, mon.events.PY_RETURN, on_return)
    mon.register_callback(tool, mon.events.PY_YIELD, on_yield)
    mon.register_callback(tool, mon.events.PY_UNWIND, on_unwind)
    mon.register_callback(tool, mon.events.LINE, on_line)
    mon.set_events(
        tool, mon.events.PY_START | mon.events.PY_RETURN | mon.events.PY_YIELD | mon.events.PY_UNWIND | mon.events.LINE
    )
    status = 0
    try:
        runpy.run_path(script, run_name="__main__")
    except SystemExit as e:
        status = e.code if isinstance(e.code, int) else (0 if e.code is None else 1)
    finally:
        mon.set_events(tool, 0)
        mon.free_tool_id(tool)
        result = {
            "functions": [
                {
                    "file": e["file"],
                    "line": e["line"],
                    "name": e["name"],
                    "calls": e["calls"],
                    "generator": e["generator"],
                    "params": [{"name": n, "seen": as_json(u)} for n, u in e["params"]],
                    "returns": as_json(e["returns"]),
                    "yields": as_json(e["yields"]),
                    "examples": e["examples"],
                }
                for e in sorted(functions.values(), key=lambda e: (e["file"], e["line"]))
            ],
            "lines": {f: sorted(ls) for f, ls in sorted(lines.items())},
            "classes": [
                {"name": c, "fields": [{"name": f, "seen": as_json(u)} for f, u in sorted(fs.items())]}
                for c, fs in sorted(classes.items())
            ],
        }
        with open(out_path, "w", encoding="utf-8") as f:
            json.dump(result, f, indent=1)
    sys.exit(status)


if sys.version_info < (3, 12):
    sys.exit("dovy migrate profile needs Python 3.12 or newer (sys.monitoring)")
main()
