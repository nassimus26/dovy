#!/usr/bin/env python3
# Copyright (c) 2026 Nassim MOUALEK
# SPDX-License-Identifier: MIT OR Apache-2.0
"""What the standard library's BigInt, Zstandard, YAML and XML take, beside
well-known libraries doing the same work.

    bench/library/run.py --dovy ./target/release/dovy bigint zstd yaml xml
    bench/library/run.py --dovy NEW --before OLD bigint     the two in turns

Every program prints `operation size nanoseconds check`. The programs take
turns, the figure is the median of the rounds, and a `check` that differs
from Dovy's stops the run. Needs Go, clang and the headers of libzstd,
libyaml and libxml2.
"""
import argparse, os, statistics, subprocess, sys, tempfile

HERE = os.path.dirname(os.path.abspath(__file__))
CPU = "x86-64-v3"

ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
ap.add_argument("subjects", nargs="*", default=["bigint", "zstd", "yaml", "xml"])
ap.add_argument("--dovy", required=True)
ap.add_argument("--before")
ap.add_argument("--rounds", type=int, default=9)
ap.add_argument("--only-dovy", action="store_true")
args = ap.parse_args()

work = tempfile.mkdtemp()


def run(cmd, **more):
    return subprocess.run(cmd, check=True, capture_output=True, text=True, **more).stdout


def flags(package):
    if package == "libxml-2.0":
        return run(["xml2-config", "--cflags", "--libs"]).split()
    return {"zstd": ["-lzstd"], "yaml": ["-lyaml", "-lm"]}[package]


def programs(subject):
    src = os.path.join(HERE, subject)
    out = []
    for label, dovy in [("before", args.before), ("Dovy", args.dovy)]:
        if dovy:
            exe = os.path.join(work, f"{subject}_{label}")
            run([os.path.abspath(dovy), "build", "--release", "--cpu", CPU, f"{src}/main.dovy", "-o", exe])
            out.append((label, [exe]))
    if args.only_dovy:
        return out
    if os.path.exists(f"{src}/main.go"):
        exe = os.path.join(work, f"{subject}_go")
        what = "." if os.path.exists(f"{src}/go.mod") else "main.go"
        run(["go", "build", "-o", exe, what], cwd=src, env={**os.environ, "GOAMD64": "v3"})
        out.append(("Go", [exe]))
    if os.path.exists(f"{src}/reference.c"):
        exe = os.path.join(work, f"{subject}_c")
        libs = flags("libxml-2.0" if subject == "xml" else subject)
        run(["clang", "-O3", f"-march={CPU}", f"{src}/reference.c", "-o", exe, *libs])
        if subject == "zstd":
            out += [("C level 1", [exe, "1"]), ("C level 3", [exe, "3"])]
        else:
            out.append(("C", [exe]))
    return out


for subject in args.subjects:
    todo = programs(subject)
    times, checks = {}, {}
    for turn in range(args.rounds + 1):
        for label, cmd in todo:
            for line in run(cmd).splitlines():
                name, size, ns, check = line.split()
                key = (name, int(size))
                if checks.setdefault((key[0].replace("_kept", ""), key[1]), check) != check:
                    sys.exit(f"{subject}: {label} gives {check} for {key}, not {checks[key]}")
                if turn:  # the first round only warms up
                    times.setdefault(key, {}).setdefault(label, []).append(float(ns))
    labels = [label for label, _ in todo]
    print(f"\n## {subject}: nanoseconds, median of {args.rounds}\n")
    print("| Operation | Size | " + " | ".join(labels) + " |")
    print("|---|---:|" + "---:|" * len(labels))
    for (name, size), by in times.items():
        cells = [f"{statistics.median(by[l]):,.0f}" if l in by else "" for l in labels]
        print(f"| {name} | {size} | " + " | ".join(cells) + " |")
    sys.stdout.flush()
