#!/usr/bin/env python3
# Copyright (c) 2026 Nassim MOUALEK
# SPDX-License-Identifier: MIT OR Apache-2.0
"""Write src/compiler/src/mir/runtime.dovy from the runtime functions of the
compiler written in Rust (`RuntimeFn` in src/compiler-rs/dovy_mir/src/lib.rs), so
that both compilers know the same functions, with the same symbols,
parameters and results.

    python3 src/compiler/tools/runtime.py
"""
import os
import re

ROOT = os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "..", "..")
HEADER = """// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// The functions the runtime library provides, with their symbols, their
// parameters and their results. Written by src/compiler/tools/runtime.py from
// `RuntimeFn` in src/compiler-rs/dovy_mir/src/lib.rs, so both compilers know the
// same ones. A call names its function by its symbol (`Callee.Runtime`).

"""


def body(text, start, end):
    a = text.index(start)
    return text[a:text.index(end, a)]


def main():
    with open(os.path.join(ROOT, "src/compiler-rs/dovy_mir/src/lib.rs"), encoding="utf-8") as f:
        text = f.read()
    symbols = re.findall(r'RuntimeFn::(\w+) => "(\w+)",', body(text, "pub fn symbol(self)", "pub fn signature(self)"))
    names = [n for n, _ in symbols]
    declared = re.findall(r"^    (\w+),$", body(text, "pub enum RuntimeFn {", "\n}\n"), re.M)
    assert sorted(declared) == sorted(names), sorted(set(declared) ^ set(names))
    by_name = dict(symbols)
    names = declared
    symbols = [(n, by_name[n]) for n in names]
    signatures = {}
    arms = re.sub(r"\s+", " ", body(text, "pub fn signature(self)", "pub fn raises(self)"))
    for who, params, ret, some in re.findall(
        r"((?:\|? ?RuntimeFn::\w+ )+)=> \{? ?\(&\[([^\]]*)\], (None|Some\((\w+)\))\)", arms
    ):
        for name in re.findall(r"RuntimeFn::(\w+)", who):
            assert name not in signatures, name
            signatures[name] = ([p.strip() for p in params.split(",") if p.strip()], some or None)
    assert set(signatures) == set(names), sorted(set(names) ^ set(signatures))
    raising = re.findall(r"RuntimeFn::(\w+)", body(text, "pub fn raises(self)", "\n    }\n"))
    assert raising and set(raising) <= set(names)

    out = [HEADER, "pub enum RuntimeFn {\n"]
    out += [f"    {n}\n" for n in names]
    out.append("}\n\n// The parameter types and the result type of a runtime function.\n")
    out.append("pub value Signature(pub params: List<MTy>, pub ret: MTy?)\n\n")
    out.append("pub fun runtimeSymbol(rt: RuntimeFn): String = match rt {\n")
    out += [f'    RuntimeFn.{n} -> "{s}"\n' for n, s in symbols]
    out.append("}\n\nfun symbolTable(): Map<String, RuntimeFn> {\n    var out: Map<String, RuntimeFn> = [:]\n")
    out += [f'    out["{s}"] = RuntimeFn.{n}\n' for n, s in symbols]
    out.append("    return out\n}\n\nlazy let SYMBOLS: Map<String, RuntimeFn> = symbolTable()\n\n")
    out.append("// The runtime function with this symbol, if there is one.\n")
    out.append("pub fun runtimeNamed(symbol: String): RuntimeFn? = SYMBOLS[symbol]\n\n")
    out.append("fun signature(params: List<MTy>, ret: MTy?): Signature = Signature(params, ret)\n\n")
    out.append("fun signatureTable(): Map<String, Signature> {\n    var out: Map<String, Signature> = [:]\n    let none: List<MTy> = []\n")
    for n, s in symbols:
        params, ret = signatures[n]
        ps = "[" + ", ".join(f"MTy.{p}" for p in params) + "]" if params else "none"
        r = f"MTy.{ret}" if ret else "null"
        out.append(f'    out["{s}"] = signature({ps}, {r})\n')
    out.append("    return out\n}\n\nlazy let SIGNATURES: Map<String, Signature> = signatureTable()\n\n")
    out.append("// The signature of the runtime function with this symbol.\n")
    out.append("pub fun runtimeSignature(symbol: String): Signature? = SIGNATURES[symbol]\n\n")
    out.append("// Whether a runtime function may raise a failure: `Rethrow`, and the\n")
    out.append("// functions that park, which fail when the fiber is cancelled (11.4).\n")
    tests = " or ".join(f'symbol == "{dict(symbols)[n]}"' for n in raising)
    out.append(f"pub fun runtimeRaises(symbol: String): Bool = {tests}\n")
    path = os.path.join(ROOT, "src/compiler/src/mir/runtime.dovy")
    with open(path, "w", encoding="utf-8") as f:
        f.write("".join(out))
    print(f"{len(names)} runtime functions written to {os.path.relpath(path, ROOT)}")


if __name__ == "__main__":
    main()
