#!/usr/bin/env python3
# Copyright (c) 2026 Nassim MOUALEK
# SPDX-License-Identifier: MIT OR Apache-2.0
"""Compare the Dovy-written front end with the Rust one.

Runs `dovy parse` (the compiler written in Rust) and `dovyc parse` (the
one written in Dovy) on every `.dovy` file under the given directories
and reports the files whose syntax trees or errors differ.

    python3 src/compiler/tools/compare.py --dovy target/release/dovy --dovyc /tmp/dovyc tests std db
"""
import argparse
import concurrent.futures
import os
import subprocess
import sys


def tree(tool, path):
    done = subprocess.run([tool, "parse", path], capture_output=True, timeout=300)
    return done.returncode, done.stdout


def compare(args, path):
    try:
        ours = tree(args.dovyc, path)
        theirs = tree(args.dovy, path)
    except subprocess.TimeoutExpired:
        return path, "timeout"
    if ours == theirs:
        return path, None
    if ours[1] == theirs[1]:
        return path, f"exit status {ours[0]} against {theirs[0]}"
    a = theirs[1].split(b"\n")
    b = ours[1].split(b"\n")
    for i, (x, y) in enumerate(zip(a, b)):
        if x != y:
            return path, f"line {i + 1}: rust {x[:150]!r} dovy {y[:150]!r}"
    return path, f"length: rust {len(a)} lines, dovy {len(b)} lines"


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--dovy", required=True)
    ap.add_argument("--dovyc", required=True)
    ap.add_argument("roots", nargs="+")
    args = ap.parse_args()
    files = []
    for root in args.roots:
        if os.path.isfile(root):
            files.append(root)
            continue
        for folder, dirs, names in os.walk(root):
            dirs[:] = [d for d in dirs if d not in ("target", ".git", "node_modules")]
            files += [os.path.join(folder, n) for n in names if n.endswith(".dovy")]
    files.sort()
    bad = 0
    with concurrent.futures.ThreadPoolExecutor(max_workers=os.cpu_count()) as pool:
        for path, problem in pool.map(lambda f: compare(args, f), files):
            if problem:
                bad += 1
                print(f"{path}: {problem}")
    print(f"{len(files) - bad} of {len(files)} files give the same tree")
    return 1 if bad else 0


if __name__ == "__main__":
    sys.exit(main())
