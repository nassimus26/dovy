#!/usr/bin/env python3
# Copyright (c) 2026 Nassim MOUALEK
# SPDX-License-Identifier: MIT OR Apache-2.0
"""Scripts against CPython (chapter 31.9). Run from bench/script with the
`dovy` to measure first on the PATH (std is embedded in it: rebuild it with
cargo after a change to std/script) and `python3.13` installed:

    python3 run.py [--full]

`fast` is the full engine with its in-process interpreter (31.10), which
runs scripts in the host's process; `--full` adds
the full engine with every call in its worker.

Prints, per program, CPython's time for `bench(n)` and each engine's, and
how many times slower the engine is (best of three; load time apart)."""
import subprocess, sys, time, importlib.util, os, shutil

SIZES = {"loop": 3_000_000, "while": 3_000_000, "calls": 30, "lists": 300_000, "maps": 200_000}
# The full engine is the strict reference interpreter: smaller sizes,
# scaled back to the same work for the ratio.
FULL_SCALE = {"loop": 10, "while": 10, "calls": None, "lists": 10, "maps": 10}

def python_ms(name, n):
    spec = importlib.util.spec_from_file_location(name, f"programs/{name}.py")
    mod = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(mod)
    best = 1e18
    for _ in range(3):
        t = time.perf_counter(); r = mod.bench(n); best = min(best, (time.perf_counter() - t) * 1000)
    return best, r

def dovy_ms(engine, name, n):
    out = subprocess.run([shutil.which("dovy") or "dovy", "run", "--release", "--", engine, name, str(n)],
                         capture_output=True, text=True, env={**os.environ, "DOVY_SCRIPT_WORKER": shutil.which("dovy") or "dovy"})
    if out.returncode != 0:
        return None, None, out.stderr.strip().splitlines()[-1:] 
    load, call, result = out.stdout.split()[:3]
    return float(load), float(call), result

def main():
    py = sys.version.split()[0]
    engines = ["compact", "fast"] + (["full"] if "--full" in sys.argv else [])
    print(f"| Program | n | CPython {py} | " + " | ".join(f"{e} (load, call, x CPython)" for e in engines) + " |")
    print("|---|---|---|" + "---|" * len(engines))
    for name, n in SIZES.items():
        pms, pr = python_ms(name, n)
        cells = []
        for e in engines:
            m = n
            scale = FULL_SCALE[name] if e == "full" else None
            if e == "full" and name == "calls":
                m = 22
            elif scale:
                m = n // scale
            load, call, r = dovy_ms(e, name, m)
            if call is None:
                cells.append(f"failed: {r}")
                continue
            work = call
            if e == "full" and name == "calls":
                work = call * (1.618 ** (n - m))
            elif scale:
                work = call * scale
            cells.append(f"{load:.1f} ms, {call:.1f} ms, {work / pms:.1f}x")
        print(f"| {name} | {n} | {pms:.1f} ms | " + " | ".join(cells) + " |")

if __name__ == "__main__":
    main()
