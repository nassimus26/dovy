#!/usr/bin/env python3
# Copyright (c) 2026 Nassim MOUALEK
# SPDX-License-Identifier: MIT OR Apache-2.0
"""The tables of what compare.py timed: report.py FILE.csv.. (README.md).

A file's time is the shortest of its repeats. A speed is all the bytes of the
files that are not compressed, by the sum of their times. A library with
several builds is given by the faster one, for each level. A second table says
for each level of Dovy which other library makes output as small in the least time.
"""
import collections, csv, sys

NAMES = ["dovy", "libdeflate", "isa-l", "zlib-ng", "zlib-rs", "miniz_oxide", "zlib"]


def library(program):
    return max((n for n in NAMES if program.startswith(n)), key=len)


def same_size(chosen):
    """For each level of Dovy, the fastest other whose output is as small."""
    print("\n| Dovy's level | Size | MB/s | Fastest other, as small or smaller | Size | MB/s | Dovy against it |")
    print("|---:|---:|---:|---|---:|---:|---:|")
    for (name, setting), (time, size, coded, _) in sorted(chosen.items()):
        if name != "dovy" or setting == "0":
            continue
        rest = [(o[0], n, s, o[2]) for (n, s), o in chosen.items() if n != "dovy" and s != "0" and o[2] <= coded]
        line = f"| {setting} | {coded / size * 100:.2f}% | {size / time * 1000:.0f} | "
        if not rest:
            print(line + "none | | | |")
            continue
        other, n, s, small = min(rest)
        print(line + f"{n} {s} | {small / size * 100:.2f}% | {size / other * 1000:.0f} | {other / time:.2f}x |")


def main():
    best = {}
    sizes = {}
    for path in sys.argv[1:]:
        for row in csv.DictReader(open(path)):
            folder = row["file"].split("/")[-2]
            key = (folder, row["action"], row["program"], row["setting"], row["file"])
            time = int(row["nanoseconds"])
            best[key] = min(best.get(key, time), time)
            sizes[key] = (int(row["size"]), int(row["coded"]))
    tables = collections.defaultdict(dict)
    for (folder, action, program, setting, file), time in best.items():
        size, coded = sizes[folder, action, program, setting, file]
        rows = tables[folder, action].setdefault((program, setting), {})
        rows[file] = (time, size, coded)
    for (folder, action), rows in sorted(tables.items()):
        chosen = {}
        for (program, setting), files in rows.items():
            time = sum(t for t, _, _ in files.values())
            size = sum(s for _, s, _ in files.values())
            coded = sum(c for _, _, c in files.values())
            key = (library(program), setting)
            if key not in chosen or time < chosen[key][0]:
                chosen[key] = (time, size, coded, files)
        print(f"\n### {folder}, {action}\n")
        if action == "decompress":
            settings = sorted({s for _, s in chosen})
            print("| Library | " + " | ".join(f"written by {s.replace(':', ' at level ')}" for s in settings) + " |")
            print("|---|" + "---:|" * len(settings))
            for name in NAMES:
                got = [chosen.get((name, s)) for s in settings]
                if any(got):
                    print(f"| {name} | " + " | ".join(f"{g[1] / g[0] * 1000:.0f}" if g else "" for g in got) + " |")
            continue
        print("| Library | Level | Size | MB/s |\n|---|---:|---:|---:|")
        for name in NAMES:
            for (_, setting), (time, size, coded, _) in sorted(
                (x for x in chosen.items() if x[0][0] == name), key=lambda x: int(x[0][1])
            ):
                print(f"| {name} | {setting} | {coded / size * 100:.2f}% | {size / time * 1000:.0f} |")
        same_size(chosen)


main()
