#!/usr/bin/env python3
# Copyright (c) 2026 Nassim MOUALEK
# SPDX-License-Identifier: MIT OR Apache-2.0
"""Writes math.ll, the LLVM IR of math.c that the PTX writer puts in a
kernel calling a mathematical function, and that its host form runs in
the tests. Run it after a change to math.c:

    python3 src/compiler-rs/dovy_codegen_gpu/math/generate.py

The IR is made neutral: no target, attributes or metadata, the
functions internal (LLVM drops those a kernel does not call), and the
intrinsics it declares left to the kernel's own declarations."""
import os
import re
import subprocess
import sys

here = os.path.dirname(os.path.abspath(__file__))
clang = os.environ.get("CLANG", "clang")
ir = subprocess.run(
    [clang, "--target=nvptx64-nvidia-cuda", "-Os", "-fno-builtin", "-ffp-contract=off", "-fno-math-errno",
     "-S", "-emit-llvm", "-o", "-", os.path.join(here, "math.c")],
    check=True, capture_output=True, text=True).stdout
out = []
for line in ir.splitlines():
    if re.match(r"^(source_filename|target |attributes |declare |!|; ModuleID|; Function Attrs)", line):
        continue
    line = re.sub(r",\s*!\w[\w.]* !\d+", "", line)
    line = re.sub(r"\s#\d+(?=\s|$)", "", line)
    line = line.replace("define dso_local ", "define internal ")
    line = line.replace(" local_unnamed_addr", "")
    out.append(line.rstrip())
text = "\n".join(out).strip() + "\n"
text = re.sub(r"\n{3,}", "\n\n", text)
header = ("; Generated from math.c by generate.py, with " + subprocess.run(
    [clang, "--version"], capture_output=True, text=True).stdout.splitlines()[0] + ". Do not edit.\n\n")
with open(os.path.join(here, "math.ll"), "w") as f:
    f.write(header + text)
print("math.ll:", text.count("\ndefine "), "functions", file=sys.stderr)
