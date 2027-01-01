// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// Every shape of the display list as an instance of a quad in pixels, its
// six corners made here from the instance's box; the fragment shader
// decides each pixel's coverage. Compile with `./build.sh`.
#version 450

layout(push_constant) uniform Frame { vec2 size; } frame;

layout(location = 0) in vec4 box;
layout(location = 1) in vec4 color;
layout(location = 2) in vec4 rect;
layout(location = 3) in vec4 params;

layout(location = 0) out vec4 vColor;
layout(location = 1) out vec4 vRect;
layout(location = 2) out vec4 vParams;

// The corners of the two triangles: (x0, y0), (x1, y0), (x1, y1), (x0,
// y0), (x1, y1), (x0, y1).
const int CX[6] = int[6](0, 1, 1, 0, 1, 0);
const int CY[6] = int[6](0, 0, 1, 0, 1, 1);

void main() {
    int v = gl_VertexIndex;
    vec2 pos = vec2(CX[v] == 0 ? box.x : box.z, CY[v] == 0 ? box.y : box.w);
    vColor = color;
    vRect = rect;
    vParams = params;
    gl_Position = vec4(pos / frame.size * 2.0 - 1.0, 0.0, 1.0);
}
