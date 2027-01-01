#!/usr/bin/env python3
# Copyright (c) 2026 Nassim MOUALEK
# SPDX-License-Identifier: MIT OR Apache-2.0
"""Write src/compiler/src/driver/rtparts.dovy: which component of the runtime
(source file of src/compiler-rs/dovy_runtime/src) defines each exported `dovy_rt_*`
function, as `components` of src/compiler-rs/dovy_cli/build.rs finds them for the
compiler written in Rust, so both compilers list the same parts of the
runtime in a bill of materials (chapter 18.12).

    python3 src/compiler/tools/components.py
"""
import os
import re

ROOT = os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "..", "..")
HEADER = """// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// The component of the runtime that defines each of its exported
// functions: the source file of src/compiler-rs/dovy_runtime/src, `core` for
// `lib.rs`. Written by src/compiler/tools/components.py, as `components` of
// src/compiler-rs/dovy_cli/build.rs writes it for the compiler written in Rust.
// Each entry is a name, a space and its component.

"""


def table():
    src = os.path.join(ROOT, "src/compiler-rs/dovy_runtime/src")
    out = []
    for file in sorted(os.listdir(src)):
        path = os.path.join(src, file)
        if not os.path.isfile(path):
            continue
        stem = file.rsplit(".", 1)[0] if "." in file else file
        component = "core" if stem == "lib" else stem
        with open(path, encoding="utf-8", errors="replace") as f:
            for line in f.read().splitlines():
                at = line.find("fn dovy_rt_")
                if at < 0 or 'extern "C"' not in line:
                    continue
                name = re.match(r"\w+", line[at + 3:]).group(0)
                out.append((name, component))
    return out


def main():
    lines = [HEADER, "internal const RUNTIME_PARTS: List<String> = [\n"]
    for name, component in table():
        lines.append(f'    "{name} {component}",\n')
    lines.append("]\n")
    path = os.path.join(ROOT, "src/compiler/src/driver/rtparts.dovy")
    with open(path, "w", encoding="utf-8", newline="\n") as f:
        f.write("".join(lines))
    print(f"wrote {os.path.relpath(path, ROOT)}")


if __name__ == "__main__":
    main()
