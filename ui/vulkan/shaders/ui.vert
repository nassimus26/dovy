// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// Every shape of the display list as triangles in pixels; the fragment
// shader decides each pixel's coverage. Compile with `./build.sh`.
#version 450

layout(push_constant) uniform Frame { vec2 size; } frame;

layout(location = 0) in vec2 pos;
layout(location = 1) in vec4 color;
layout(location = 2) in vec4 rect;
layout(location = 3) in vec4 params;

layout(location = 0) out vec4 vColor;
layout(location = 1) out vec4 vRect;
layout(location = 2) out vec4 vParams;

void main() {
    vColor = color;
    vRect = rect;
    vParams = params;
    gl_Position = vec4(pos / frame.size * 2.0 - 1.0, 0.0, 1.0);
}
