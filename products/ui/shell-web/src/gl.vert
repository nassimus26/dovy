#version 300 es
// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// The WebGL 2 vertex shader: products/ui/vulkan/shaders/ui.vert, each shape a quad
// instance whose six corners are made here. The clip space is Vulkan's,
// so the first row of pixels is the first row of the target texture and
// gl_FragCoord counts from the top, as in ui.frag.
precision highp float;
precision highp int;

uniform vec2 size;

layout(location = 0) in vec4 box;
layout(location = 1) in vec4 color;
layout(location = 2) in vec4 rect;
layout(location = 3) in vec4 params;

flat out vec4 vColor;
flat out vec4 vRect;
flat out vec4 vParams;

void main() {
    // The corners (x0, y0), (x1, y0), (x1, y1), (x0, y0), (x1, y1), (x0, y1).
    int v = gl_VertexID;
    bool right = v == 1 || v == 2 || v == 4;
    bool down = v == 2 || v == 4 || v == 5;
    vec2 pos = vec2(right ? box.z : box.x, down ? box.w : box.y);
    vColor = color;
    vRect = rect;
    vParams = params;
    gl_Position = vec4(pos / size * 2.0 - 1.0, 0.0, 1.0);
}
