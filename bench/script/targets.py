#!/usr/bin/env python3
# Copyright (c) 2026 Nassim MOUALEK
# SPDX-License-Identifier: MIT OR Apache-2.0
"""Checks the targets of chapter 31.9, as `run.py` finds `dovy` and
`python3.13`:

    python3.13 targets.py

Prints a line for each target, with what was measured, and ends with 1
when one is missed that is not in MISSED below, which says why. The
programs run in Lua too when the package `lupa` is installed (it has
Lua 5.5): `pip install lupa`."""
import os, shutil, subprocess, sys, tempfile, time

import run

# What is known to be missed: a target that is met again is told.
MISSED = {
    "load, full engine": "a goal of 0.7: the compiler reads the prelude's declarations with every script; one checked before loads from the disk cache",
    "load, from the disk cache": "a script whose types read JSON is 120,000 words of code, each checked before it runs",
    "size added to a program": "two interpreters are linked in, and a quarter of the size is the names and lines of stack traces",
    "loop, against Lua": "Lua 5.5's own loop instruction and remainder are a little shorter",
    "calls, against Lua": "a call is checked against the script's limits of depth and time",
    "lists, against Lua": "Lua's tables do not count who holds them",
    "maps, against Lua": "the keys 0, 1, 2 and on are an array in Lua, not a map",
}
# The machines this runs on are shared: a miss is one by more than this.
NOISE = 1.1

DOVY = shutil.which("dovy") or "dovy"
ENV = {**os.environ, "DOVY_SCRIPT_WORKER": DOVY}


def lua_ms(name, n):
    import lupa.lua55 as lua
    vm = lua.LuaRuntime()
    vm.execute(open(f"programs/{name}.lua").read())
    bench, best = vm.globals().bench, 1e18
    for _ in range(5):
        t = time.perf_counter(); r = bench(n); best = min(best, (time.perf_counter() - t) * 1000)
    return best, r


def added_bytes():
    """How much longer a program is for loading and calling a script."""
    host = """import script.{ScriptHost, ScriptValue}

fun main(args: List<String>) {
    match ScriptHost().load(args.first ?? "") {
        Ok(s)  -> print(s.call("f", [ScriptValue.int(1)]))
        Err(e) -> print("$e")
    }
}
"""
    sizes = []
    with tempfile.TemporaryDirectory() as d:
        for name, text in [("with", host), ("without", "fun main(args: List<String>) {\n    print(args)\n}\n")]:
            open(f"{d}/{name}.dovy", "w").write(text)
            subprocess.run([DOVY, "build", "--release", f"{d}/{name}.dovy", "-o", f"{d}/{name}"], check=True, capture_output=True)
            subprocess.run(["strip", f"{d}/{name}"], check=True)
            sizes.append(os.path.getsize(f"{d}/{name}"))
    return sizes[0] - sizes[1]


def main():
    rows = []
    out = {}
    with tempfile.TemporaryDirectory() as d:
        ran = subprocess.run([DOVY, "run", "--release", "--", "targets", d], capture_output=True, text=True, env=ENV)
        if ran.returncode != 0:
            sys.exit(ran.stderr)
        for line in ran.stdout.splitlines():
            name, value = line.split()
            out[name] = int(value)
    ms = lambda v: f"{v / 1e6:.2f} ms"
    ns = lambda v: f"{v} ns"
    rows.append(("load, compact engine", out["load-compact"], 20e6, ms))
    rows.append(("load, full engine", out["load-full"], 20e6, ms))
    rows.append(("load, from the disk cache", out["load-cache"], 1e6, ms))
    rows.append(("a host's call into a script", out["host-to-script"], 1000, ns))
    rows.append(("a script's call into the host", out["script-to-host"], 200, ns))
    rows.append(("size added to a program", added_bytes(), 4 * 1024 * 1024, lambda v: f"{v / 1024 / 1024:.2f} MB"))
    times = lambda v: f"{v:.2f}x its time"
    for name, n in run.SIZES.items():
        _, call, result = run.dovy_ms("fast", name, n)
        others = [("CPython", run.python_ms)]
        try:
            import lupa.lua55
            others.append(("Lua", lua_ms))
        except ImportError:
            pass
        for other, measure in others:
            t, r = measure(name, n)
            if str(r) != str(result):
                sys.exit(f"{name}: {result} in Dovy, {r} in {other}")
            rows.append((f"{name}, against {other}", call / t, 1.0, times))
    failed = 0
    for name, value, most, show in rows:
        met = value <= most * NOISE
        why = "" if met else MISSED.get(name)
        failed += why is None
        verdict = "met" if met else f"missed: {why}" if why else "MISSED"
        print(f"{name:32} {show(value):>16}   at most {show(most):>12}   {verdict}")
    sys.exit(1 if failed else 0)


if __name__ == "__main__":
    main()
