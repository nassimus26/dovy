# Copyright (c) 2026 Nassim MOUALEK
# SPDX-License-Identifier: MIT OR Apache-2.0
"""Writes the stub (`.pyi`) of a Python module from its source, for `import py`
(chapter 15.3). Both compilers run it with the project's interpreter:

    python -I pystubs_gen.py OUT SITE dovy.toml MODULE...

The source is parsed and never run. A package with `py.typed` is trusted
whole. In another one the types come from annotations, from defaults that are
a `bool` or a `str`, and from docstrings, and its classes stay `dyn`: what
the source does not show could be missing from them. A name brought from
another module of the same package is followed to its definition, also when
the package has stubs, whose names come from the files beside them. When that
is a compiled module, its file is read, not loaded, for the signature that C,
Rust (PyO3) and Cython leave in it as text. A module
that is not all in sight (compiled, `import *` from elsewhere, a
`__getattr__`) gets no stub, and stays `dyn` whole, as do those of the
packages with `generate-stubs = false` in `[python-dependencies]`.
"""
import ast
import os
import re
import sys
import tomllib

SCALARS = {
    "int": "int", "integer": "int", "float": "float", "bool": "bool", "boolean": "bool",
    "str": "str", "string": "str", "bytes": "bytes",
}


# What Cython writes before a parameter's name, as the values it takes.
C_TYPES = {
    "double": "float", "float": "float", "bint": "bool", "bool": "bool", "str": "str", "unicode": "str",
    "bytes": "bytes", "int": "int", "long": "int", "short": "int", "size_t": "int", "Py_ssize_t": "int",
}


class Hidden(Exception):
    """Part of the module cannot be read."""


class Package:
    def __init__(self, site, top):
        self.site = site
        self.top = top
        stubs = os.path.join(site, top + "-stubs")
        self.typed = os.path.isdir(stubs) or any(
            os.path.isfile(os.path.join(site, top, f)) for f in ("py.typed", "__init__.pyi")
        )
        self.modules = {}
        self.texts = {}

    def compiled(self, module, name):
        """The function `name` of a compiled module, from its signature in
        the module's file, or None when it says none, or more than one."""
        *up, base = module.split(".")
        if module not in self.texts:
            self.texts[module] = {}
            where = os.path.join(self.site, *up)
            for f in sorted(os.listdir(where)) if os.path.isdir(where) else []:
                if f.split(".")[0] == base and f.endswith((".so", ".pyd")):
                    with open(os.path.join(where, f), "rb") as b:
                        for m in re.finditer(rb"\0([a-z]\w*)\(([^\0]*)", b.read()):
                            self.texts[module].setdefault(m[1].decode(), []).append(m[2])
                    break
        found = {}
        # A class says its constructor's the same way: no name like one's.
        for text in self.texts[module].get(name, []):
            node = signature(name, text.decode("utf-8", "replace"))
            if node is not None:
                found[ast.dump(node)] = node
        return next(iter(found.values())) if len(found) == 1 else None

    def path(self, name):
        first, *rest = name.split(".")
        for root, end in ((first + "-stubs", ".pyi"), (first, ".pyi"), (first, ".py")):
            base = os.path.join(self.site, root, *rest)
            init = os.path.join(base, "__init__" + end)
            if os.path.isfile(init):
                return init, True
            if os.path.isfile(base + end):
                return base + end, False
        return None, False

    def module(self, name):
        if name not in self.modules:
            path, package = self.path(name)
            if path is None:
                raise Hidden(name)
            with open(path, "rb") as f:
                tree = ast.parse(f.read(), path)
            self.modules[name] = Module(name, package, tree, path.endswith(".pyi"))
        return self.modules[name]


class Module:
    def __init__(self, name, package, tree, stub=False):
        self.name = name
        self.stub = stub
        # What a stub takes for itself: `import a`, not `import a as a`.
        self.private = set()
        self.package = package
        # Each public name: ("def", node), ("from", module, name), ("module", name)
        self.names = {}
        self.stars = []
        self.all = None
        self.hidden = False
        self.read(tree.body)

    def absolute(self, node):
        if not node.level:
            return node.module or ""
        parts = self.name.split(".")
        keep = len(parts) - node.level + (1 if self.package else 0)
        base = parts[:keep]
        return ".".join(base + ([node.module] if node.module else []))

    def read(self, body):
        for s in body:
            if isinstance(s, (ast.FunctionDef, ast.AsyncFunctionDef)):
                if s.name == "__getattr__":
                    self.hidden = True
                old = self.names.get(s.name)
                over = any(last(d) == "overload" for d in s.decorator_list)
                if old and old[0] == "def" and getattr(old[1], "overloaded", False):
                    continue
                s.overloaded = over
                self.names[s.name] = ("def", s)
            elif isinstance(s, ast.ClassDef):
                self.names[s.name] = ("def", s)
            elif isinstance(s, ast.AnnAssign) and isinstance(s.target, ast.Name):
                self.names[s.target.id] = ("def", s)
            elif isinstance(s, (ast.Assign, ast.AugAssign)):
                targets = s.targets if isinstance(s, ast.Assign) else [s.target]
                for t in targets:
                    for n in ast.walk(t):
                        if isinstance(n, ast.Name) and isinstance(n.ctx, ast.Store):
                            self.assign(n.id, s)
            elif isinstance(s, ast.ImportFrom):
                source = self.absolute(s)
                for a in s.names:
                    if a.name == "*":
                        self.stars.append(source)
                    else:
                        self.names[a.asname or a.name] = ("from", source, a.name)
                        if self.stub and a.asname != a.name:
                            self.private.add(a.asname or a.name)
            elif isinstance(s, ast.Import):
                for a in s.names:
                    self.names[a.asname or a.name.split(".")[0]] = ("module", a.name)
                    if self.stub and a.asname != a.name:
                        self.private.add(a.asname or a.name.split(".")[0])
            elif isinstance(s, ast.If):
                self.read(s.body)
                self.read(s.orelse)
            elif isinstance(s, ast.Try):
                self.read(s.body)
                self.read(s.orelse)
                for h in s.handlers:
                    # What a failed import falls back to never replaces it.
                    kept = dict(self.names)
                    self.read(h.body)
                    self.names.update(kept)
            elif isinstance(s, (ast.With, ast.For, ast.While)):
                self.read(s.body)

    def assign(self, name, s):
        if name == "__all__":
            value = s.value
            if isinstance(value, (ast.List, ast.Tuple)) and all(isinstance(e, ast.Constant) for e in value.elts):
                self.all = (self.all or []) + [e.value for e in value.elts]
            else:
                self.all = None
                self.hidden = self.hidden or isinstance(s, ast.AugAssign)
        else:
            self.names[name] = ("def", s)


def last(node):
    if isinstance(node, ast.Call):
        node = node.func
    return node.attr if isinstance(node, ast.Attribute) else getattr(node, "id", "")


class Writer:
    def __init__(self, package, module):
        self.package = package
        self.module = module
        self.out = []
        self.done = set()

    def everything(self, m, seen):
        """The names of `m` and of the modules it takes whole."""
        if m.name in seen:
            return {}
        seen.add(m.name)
        if m.hidden:
            raise Hidden(m.name)
        names = {}
        for star in m.stars:
            if star.split(".")[0] != self.package.top:
                raise Hidden(star)
            other = self.package.module(star)
            for n, d in self.everything(other, seen).items():
                if (n in other.all) if other.all is not None else not (n.startswith("_") or n in other.private):
                    names[n] = d
        names.update({n: (m, d) for n, d in m.names.items()})
        return names

    def find(self, m, d, depth=0):
        """Where a name is defined: its module and its node, or None."""
        if d[0] == "def":
            return m, d[1]
        if d[0] == "module" or depth > 20 or d[1].split(".")[0] != self.package.top:
            return None
        try:
            source = self.package.module(d[1])
            found = self.everything(source, set()).get(d[2])
        except (Hidden, SyntaxError):
            node = self.package.compiled(d[1], d[2]) if self.package.path(d[1])[0] is None else None
            return (m, node) if node else None
        return self.find(found[0], found[1], depth + 1) if found else None

    def write(self):
        names = self.everything(self.module, set())
        public = self.module.all
        for name, (m, d) in sorted(names.items()):
            if name.startswith("_") or (public is not None and name not in public and d[0] != "def"):
                continue
            if public is None and m is self.module and name in m.private:
                continue
            # A plain `import os` is not part of what a module offers.
            if public is None and d[0] == "module" and not self.package.typed:
                self.out.append(f"{name}: Any")
                continue
            found = self.find(m, d)
            if found is None:
                self.out.append(f"{name}: Any")
            else:
                self.member(name, found[0], found[1])
        return "\n".join(self.out) + "\n"

    def member(self, name, m, node, indent=""):
        if isinstance(node, (ast.FunctionDef, ast.AsyncFunctionDef)):
            self.function(name, node, indent)
        elif isinstance(node, ast.ClassDef):
            self.klass(name, m, node, indent)
        elif isinstance(node, ast.AnnAssign):
            self.out.append(f"{indent}{name}: {ast.unparse(node.annotation)}")
        else:
            value = getattr(node, "value", None)
            kind = "Any"
            if isinstance(value, ast.Constant) and type(value.value) in (bool, int, float, str, bytes):
                kind = type(value.value).__name__
            # A variable may be given another value: only constants tell.
            self.out.append(f"{indent}{name}: {kind if name.isupper() or name == '__version__' else 'Any'}")

    def klass(self, name, m, node, indent):
        known = self.bases(m, node, 0) if self.package.typed and not indent else None
        if known is None and m.stub:
            # A stub's own members are right without those it extends.
            known = [node]
        if known is None:
            self.out.append(f"{indent}{name}: Any")
            return
        self.out.append(f"{indent}class {name}:")
        members = {}
        for c in reversed(known):
            for s in c.body:
                if isinstance(s, (ast.FunctionDef, ast.AsyncFunctionDef)):
                    if s.name in members and getattr(members[s.name], "over", False):
                        continue
                    if any(last(d) in ("setter", "deleter") for d in s.decorator_list):
                        continue
                    s.over = any(last(d) == "overload" for d in s.decorator_list)
                    members[s.name] = s
                    if s.name == "__init__":
                        for a in ast.walk(s):
                            if isinstance(a, ast.AnnAssign) and isinstance(a.target, ast.Attribute):
                                members.setdefault(a.target.attr, a)
                            elif isinstance(a, ast.Assign):
                                for t in a.targets:
                                    if isinstance(t, ast.Attribute) and getattr(t.value, "id", "") == "self":
                                        members.setdefault(t.attr, None)
                elif isinstance(s, ast.AnnAssign) and isinstance(s.target, ast.Name):
                    members[s.target.id] = s
                elif isinstance(s, ast.ClassDef):
                    members[s.name] = None
                elif isinstance(s, ast.Assign):
                    for t in s.targets:
                        if isinstance(t, ast.Name):
                            members[t.id] = None
        # A dataclass or a named tuple is constructed with its fields.
        made = any(last(d) == "dataclass" for d in node.decorator_list) or any(last(b) == "NamedTuple" for b in node.bases)
        if made and "__init__" not in members:
            self.out.append(f"{indent}    def __init__(self, *args: Any): ...")
        for n, s in members.items():
            if n.startswith("_") and n != "__init__":
                continue
            if s is None:
                self.out.append(f"{indent}    {n}: Any")
            elif isinstance(s, ast.AnnAssign):
                self.out.append(f"{indent}    {n}: {ast.unparse(s.annotation)}")
            else:
                self.function(n, s, indent + "    ")
        if self.out[-1] == f"{indent}class {name}:":
            self.out.append(f"{indent}    pass")

    def bases(self, m, node, depth):
        """The class and those it extends, or None when one is out of sight."""
        out = [node]
        if depth > 10 or node.keywords:
            return None
        for b in node.bases:
            n = last(b.value) if isinstance(b, ast.Subscript) else last(b)
            if n in ("object", "Generic", "Protocol", "ABC", "NamedTuple"):
                continue
            if not isinstance(b, ast.Name):
                return None
            found = self.find(m, m.names[n]) if n in m.names else None
            if not found or not isinstance(found[1], ast.ClassDef):
                return None
            up = self.bases(found[0], found[1], depth + 1)
            if up is None:
                return None
            out += up
        return out

    def function(self, name, node, indent):
        trusted = self.package.typed and not hasattr(node, "compiled")
        for d in node.decorator_list:
            n = last(d)
            if n in ("staticmethod", "classmethod", "property", "cached_property", "overload"):
                self.out.append(f"{indent}@{n}")
            elif not self.package.typed or n not in ("abstractmethod", "final", "wraps", "lru_cache", "cache", "deprecated"):
                # What a decorator returns is not told: any call.
                self.out.append(f"{indent}{name}: Any")
                return
        a = node.args
        docs = {} if trusted else docstring(ast.get_docstring(node) or "")
        params = []
        positional = a.posonlyargs + a.args
        told = [node.returns, docs.get("return")] + [p.annotation or docs.get(p.arg) for p in positional + a.kwonlyargs]
        if not trusted and not any(told):
            # Nothing tells its types: it is called as it was, untyped.
            self.out.append(f"{indent}{name}: Any")
            return
        without = len(positional) - len(a.defaults)
        for i, p in enumerate(positional):
            params.append(self.param(p, a.defaults[i - without] if i >= without else None, docs))
            if a.posonlyargs and i == len(a.posonlyargs) - 1:
                params.append("/")
        if a.kwonlyargs:
            params.append("*")
        for p, d in zip(a.kwonlyargs, a.kw_defaults):
            params.append(self.param(p, d, docs))
        if a.vararg or (a.kwarg and not trusted):
            # What the signature does not name could be given too.
            self.out.append(f"{indent}{name}: Any")
            return
        if a.kwarg:
            params.append("**" + a.kwarg.arg)
        ret = ast.unparse(node.returns) if node.returns else docs.get("return", "Any")
        word = "async def" if isinstance(node, ast.AsyncFunctionDef) else "def"
        self.out.append(f"{indent}{word} {name}({', '.join(params)}) -> {ret}: ...")

    def param(self, p, default, docs):
        kind = ast.unparse(p.annotation) if p.annotation else docs.get(p.arg)
        if kind is None and not self.package.typed and isinstance(default, ast.Constant):
            if type(default.value) in (bool, str):
                kind = type(default.value).__name__
        if kind and isinstance(default, ast.Constant) and default.value is None and "None" not in kind and "Optional" not in kind:
            kind += " | None"
        text = f"{p.arg}: {kind}" if kind else p.arg
        return text + (" = ..." if default is not None else "")


def signature(name, text):
    """`(w, h=1.0)\\n--\\n\\n...` after the name of a compiled function, the
    form of CPython's own, or Cython's `(double w, h=1.0)` on a line: the
    function, without what it returns."""
    params, clinic, doc = text.partition(")\n--\n\n")
    if not clinic:
        line, _, doc = text.partition("\n")
        params, end, rest = line.rpartition(")")
        if not end or rest.strip():
            return None
        out = []
        for p in params.split(","):
            m = re.fullmatch(r"\s*(?:unsigned )?(\w+) (\w+)\s*(=.*)?", p)
            out.append(f"{m[2]}: {C_TYPES[m[1]]}{m[3] or ''}" if m and m[1] in C_TYPES else p)
        params = ",".join(out)
    else:
        params = re.sub(r"^\$module(, /)?(, )?", "", params)
    try:
        # A method's `$self` is no parameter's name, so it is not taken.
        node = ast.parse(f"def {name}({params}): ...").body[0]
    except (SyntaxError, ValueError):
        return None
    if [a.arg for a in node.args.posonlyargs + node.args.args][:1] in (["self"], ["cls"]):
        return None
    node.body = [ast.Expr(ast.Constant(doc))]
    node.compiled = True
    return node


def docstring(text):
    """The simple types a docstring gives, in the styles of NumPy, Google
    and Sphinx. A number is left out: `int` often means any number."""
    out = {}

    def note(name, kind):
        kind = re.sub(r",?\s*(optional|default.*)$", "", kind.strip().strip("`")).strip()
        none = re.fullmatch(r"(\w+)\s*(?:\||or)\s*None", kind)
        found = SCALARS.get(none.group(1) if none else kind)
        if found in ("bool", "str", "bytes") and name != "return":
            out.setdefault(name, found + (" | None" if none else ""))

    for m in re.finditer(r"^\s*:type\s+(\w+):\s*(.+)$", text, re.M):
        note(m.group(1), m.group(2))
    for m in re.finditer(r"^\s*:param\s+(\w+)\s+(\w+):", text, re.M):
        note(m.group(2), m.group(1))
    section = None
    lines = text.splitlines()
    for i, line in enumerate(lines):
        bare = line.strip()
        if i + 1 < len(lines) and re.fullmatch(r"\s*-{3,}\s*", lines[i + 1]):
            section = "numpy" if bare in ("Parameters", "Other Parameters") else None
        elif bare in ("Args:", "Arguments:", "Parameters:"):
            section = "google"
        elif bare.endswith(":") and " " not in bare and not line.startswith(" "):
            section = None
        elif section == "numpy" and (m := re.match(r"^(\w+)\s*:\s*(.+)$", line)):
            note(m.group(1), m.group(2))
        elif section == "google" and (m := re.match(r"^\s+(\w+)\s*\(([^)]*)\):", line)):
            note(m.group(1), m.group(2))
    return out


def refused(site, manifest):
    """The modules of the packages with `generate-stubs = false`."""
    plain = lambda n: re.sub(r"[-_.]+", "_", n).lower()
    try:
        with open(manifest, "rb") as f:
            asked = tomllib.load(f).get("python-dependencies", {})
    except (OSError, tomllib.TOMLDecodeError):
        return set()
    off = {plain(n) for n, d in asked.items() if isinstance(d, dict) and d.get("generate-stubs") is False}
    out = set()
    for entry in os.listdir(site) if off else []:
        if entry.endswith(".dist-info") and plain(entry[: -len(".dist-info")].rsplit("-", 1)[0]) in off:
            with open(os.path.join(site, entry, "RECORD"), encoding="utf-8") as f:
                out |= {re.split(r"[/.]", line, maxsplit=1)[0] for line in f}
    return out


def files(name):
    from importlib.metadata import PackageNotFoundError, distribution

    try:
        return [str(f).replace("\\", "/") for f in distribution(name).files or []]
    except PackageNotFoundError:
        return []


def typed(name):
    """Whether a package of the environment has types of its own."""
    return any(f.endswith((".pyi", "/py.typed")) for f in files(name))


def only_stubs(name):
    """Whether a package holds stubs and nothing that could run (anyone may
    publish under a name such as `types-requests`), written for the major
    version of the package that is installed."""
    from importlib.metadata import PackageNotFoundError, version

    try:
        if version(name).split(".")[0] != version(name.removeprefix("types-")).split(".")[0]:
            return False
    except PackageNotFoundError:
        return False
    found = files(name)
    about = lambda f: ".dist-info/" in f and not f.endswith("/entry_points.txt")
    data = (".pyi", "/py.typed", "/METADATA.toml", "/partial.pyi")
    return bool(found) and all(about(f) or ("-stubs/" in f and f.endswith(data)) for f in found)


def main():
    # `dovy add` asks these two of the project's environment.
    if sys.argv[1] in ("--typed", "--only-stubs"):
        print("yes" if (typed if sys.argv[1] == "--typed" else only_stubs)(sys.argv[2]) else "no")
        return
    out, site, manifest = sys.argv[1:4]
    packages = {}
    off = refused(site, manifest)
    for name in sys.argv[4:]:
        top = name.split(".")[0]
        if top in off:
            continue
        package = packages.setdefault(top, Package(site, top))
        try:
            text = Writer(package, package.module(name)).write()
        except (Hidden, SyntaxError, RecursionError):
            continue
        path = os.path.join(out, *name.split("."), "__init__.pyi")
        os.makedirs(os.path.dirname(path), exist_ok=True)
        with open(path, "w", encoding="utf-8", newline="\n") as f:
            f.write(text)


main()
