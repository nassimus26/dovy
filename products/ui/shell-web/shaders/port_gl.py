#!/usr/bin/env python3
# Copyright (c) 2026 Nassim MOUALEK
# SPDX-License-Identifier: MIT OR Apache-2.0

# Writes src/gl.frag, the WebGL 2 (GLSL ES 3.0) fragment shader, from the
# Vulkan one, products/ui/vulkan/shaders/ui.frag: the lines come from a float
# texture 4096 wide instead of a storage buffer (WebGL has none), and the
# inputs are flat. Run it after changing ui.frag:
#     python3 products/ui/shell-web/shaders/port_gl.py
import pathlib
import re

here = pathlib.Path(__file__).resolve().parent
src = (here / "../../vulkan/shaders/ui.frag").read_text()

head = """#version 300 es
// Written by products/ui/shell-web/shaders/port_gl.py from products/ui/vulkan/shaders/ui.frag:
// change that file and run the script.
precision highp float;
precision highp int;
precision highp sampler2D;
"""

body = src.split("#version 450\n", 1)[1]
body = re.sub(r"layout\(location = \d\) in vec4 (\w+);", r"flat in vec4 \1;", body)
body = body.replace(
    "layout(std430, set = 0, binding = 0) readonly buffer Lines { vec4 lines[]; };",
    "uniform sampler2D linesTex;\n\n"
    "// Line `i`, from the lines' texture, 4096 to a row.\n"
    "vec4 lineAt(int i) { return texelFetch(linesTex, ivec2(i % 4096, i / 4096), 0); }",
)
body = re.sub(r"layout\(set = 0, binding = \d\) uniform sampler2D (\w+);", r"uniform sampler2D \1;", body)
body = re.sub(r"\blines\[([^\]]+)\]", r"lineAt(\1)", body)
assert "layout(set" not in body and "lines[" not in body, "ui.frag changed: update port_gl.py"
(here / "../src/gl.frag").write_text(head + body)
