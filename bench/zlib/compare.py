#!/usr/bin/env python3
# Copyright (c) 2026 Nassim MOUALEK
# SPDX-License-Identifier: MIT OR Apache-2.0
"""Times Dovy's `compress` beside other DEFLATE libraries (README.md).

compare.py --others DIR --dovy PROGRAM.. --streams DIR --out FILE.csv FOLDER..

One process at a time, on one core, in an order that changes with each
repeat. Every output is checked: what is compressed is read back by the zlib
of Python, and what is decompressed is compared with the file.
"""
import argparse, csv, os, random, subprocess, sys, tempfile, time, zlib

# The levels each library has. Two builds of the same library both run, and
# the report takes the faster one.
LEVELS = {
    "dovy": range(0, 10), "libdeflate": range(1, 13), "isa-l": range(0, 4), "zlib-ng": range(1, 10),
    "zlib-rs": range(1, 10), "miniz_oxide": range(1, 11), "zlib": range(1, 10),
}
# What is decompressed: written by these libraries at these levels.
STREAMS = [("isa-l-gcc", 1), ("zlib-gcc", 6), ("libdeflate-gcc", 12)]
MOST = 60 << 20


def library(program):
    return max((n for n in LEVELS if os.path.basename(program).startswith(n)), key=len)


def run(program, task, level, files, core, scratch):
    """Nanoseconds and output of each (size, path) of `files`."""
    args = [str(x) for pair in files for x in pair]
    pin = ["taskset", "-c", str(core)]
    if library(program) == "dovy":
        done = subprocess.run([*pin, program, task, str(level), scratch, *args], capture_output=True)
        lines = done.stdout
    else:
        with open(scratch, "wb") as out:
            done = subprocess.run([*pin, program, task, str(level), *args], stdout=out, stderr=subprocess.PIPE)
        lines = done.stderr
    if done.returncode != 0:
        sys.exit(f"{program} {task} {level} failed: {done.stderr[-500:]}")
    given = []
    with open(scratch, "rb") as out:
        for line in lines.split(b"\n"):
            if line:
                time, count = map(int, line.split())
                given.append((time, out.read(count)))
    assert len(given) == len(files)
    return given


def main():
    p = argparse.ArgumentParser()
    p.add_argument("--others", required=True)
    p.add_argument("--dovy", required=True, action="append", help="a build of dovy/; several may be given")
    p.add_argument("--streams", required=True, help="a folder for the compressed files")
    p.add_argument("--out", required=True)
    p.add_argument("--repeats", type=int, default=3)
    p.add_argument("--core", type=int, default=1)
    p.add_argument("--format", default="zlib", choices=["zlib", "raw"])
    p.add_argument("--only", default="", help="libraries, with commas")
    p.add_argument("--levels", default="", help="levels, with commas")
    p.add_argument("--actions", default="compress,decompress")
    p.add_argument("folders", nargs="+")
    a = p.parse_args()

    programs = a.dovy + sorted(os.path.join(a.others, n) for n in os.listdir(a.others))
    if a.only:
        programs = [x for x in programs if library(x) in a.only.split(",")]
    files = []
    for folder in a.folders:
        files += sorted(os.path.join(folder, n) for n in os.listdir(folder))
    files = [f for f in files if 0 < os.path.getsize(f) <= MOST]
    scratch = tempfile.NamedTemporaryFile(dir=a.streams).name
    originals = {f: open(f, "rb").read() for f in files}
    window = 15 if a.format == "zlib" else -15

    packed = {}
    for program, level in STREAMS if "decompress" in a.actions.split(",") else []:
        name = f"{library(program)}:{level}"
        folder = os.path.join(a.streams, a.format, name)
        os.makedirs(folder, exist_ok=True)
        todo = [f for f in files if not os.path.exists(os.path.join(folder, f.replace("/", "_")))]
        if todo:
            given = run(os.path.join(a.others, program), f"compress-{a.format}", level,
                        [(len(originals[f]), f) for f in todo], a.core, scratch)
            for f, (_, data) in zip(todo, given):
                open(os.path.join(folder, f.replace("/", "_")), "wb").write(data)
        packed[name] = {f: os.path.join(folder, f.replace("/", "_")) for f in files}

    tasks = []
    chosen = {int(x) for x in a.levels.split(",") if x}
    for program in programs:
        if "compress" in a.actions.split(","):
            tasks += [(program, "compress", n) for n in LEVELS[library(program)] if not chosen or n in chosen]
        tasks += [(program, "decompress", s) for s in packed]
    # Files that are not counted come first, so that the program is warm.
    warm = sorted(files, key=lambda f: abs(len(originals[f]) - (1 << 20)))[:2]
    seen = {}
    with open(a.out, "w", newline="") as out:
        rows = csv.writer(out)
        rows.writerow("repeat format action program setting file size coded nanoseconds".split())
        for repeat in range(a.repeats):
            random.Random(repeat).shuffle(tasks)
            for at, (program, action, setting) in enumerate(tasks):
                order = files[:]
                random.Random(f"{repeat} {program} {setting}").shuffle(order)
                paths = packed[setting] if action == "decompress" else {f: f for f in files}
                level = setting if action == "compress" else 0
                given = run(program, f"{action}-{a.format}", level,
                            [(len(originals[f]), paths[f]) for f in warm + order], a.core, scratch)[len(warm):]
                for f, (time_, data) in zip(order, given):
                    if action == "decompress":
                        good = data == originals[f]
                    else:
                        # The same bytes were checked before, or they are now.
                        key = (program, setting, f)
                        good = seen.get(key) == hash(data) or zlib.decompress(data, window) == originals[f]
                        seen[key] = hash(data)
                    if not good:
                        sys.exit(f"wrong output: {program} {action} {setting} {f}")
                    coded = len(data) if action == "compress" else os.path.getsize(paths[f])
                    rows.writerow([repeat, a.format, action, os.path.basename(program), setting, f,
                                   len(originals[f]), coded, time_])
                out.flush()
                print(repeat, at + 1, len(tasks), os.path.basename(program), action, setting,
                      time.strftime("%H:%M:%S"), file=sys.stderr, flush=True)
    os.path.exists(scratch) and os.remove(scratch)


main()
