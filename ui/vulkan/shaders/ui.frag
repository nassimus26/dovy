// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// The coverage of each pixel by its shape, by `params.y`:
//   0  a box on whole pixels: every pixel the triangles reach, fully;
//   3  a shape given by `params.z` lines from line `params.x` of `lines`:
//      the area the shape covers of the pixel, found as the reference
//      rasterizer finds it (`ui/core/src/raster.dovy`): each line adds
//      the signed area it covers left of the pixel's right edge in the
//      pixel's row, and the sum's magnitude, at most 1, is the coverage.
// The coverage is kept in 1/255 and multiplies the colour's alpha in
// 1/255, as the reference rasterizer rounds them; the colour is straight
// and the blend source-over.
#version 450

layout(location = 0) in vec4 vColor;
layout(location = 1) in vec4 vRect;
layout(location = 2) in vec4 vParams;

layout(std430, set = 0, binding = 0) readonly buffer Lines { vec4 lines[]; };

layout(location = 0) out vec4 outColor;

// The integral of clamp(s, 0, 1) from 0 to s.
float ramp(float s) {
    if (s <= 0.0) return 0.0;
    if (s < 1.0) return 0.5 * s * s;
    return s - 0.5;
}

// The coverage of the pixel at column `px`, row `py` by the shape.
float shapeCover(float px, float py, int first, int count) {
    float acc = 0.0;
    float edge = px + 1.0;
    for (int i = first; i < first + count; i++) {
        vec4 l = lines[i];
        if (l.y == l.w) continue;
        float dir = l.y < l.w ? 1.0 : -1.0;
        vec2 a = l.y < l.w ? l.xy : l.zw;
        vec2 b = l.y < l.w ? l.zw : l.xy;
        float ys = max(py, a.y);
        float ye = min(py + 1.0, b.y);
        if (ye <= ys) continue;
        float dxdy = (b.x - a.x) / (b.y - a.y);
        // Left of the image counts as on its left edge.
        float xs = max(a.x + (ys - a.y) * dxdy, 0.0);
        float xe = max(a.x + (ye - a.y) * dxdy, 0.0);
        float lo = min(xs, xe);
        float hi = max(xs, xe);
        // The mean over the line of clamp(edge - x, 0, 1).
        float mean;
        if (hi - lo < 1e-6) {
            mean = clamp(edge - 0.5 * (lo + hi), 0.0, 1.0);
        } else {
            float s0 = lo - (edge - 1.0);
            float s1 = hi - (edge - 1.0);
            mean = 1.0 - (ramp(s1) - ramp(s0)) / (hi - lo);
        }
        acc += (ye - ys) * dir * mean;
    }
    return min(abs(acc), 1.0);
}

void main() {
    float cover = 1.0;
    if (vParams.y > 2.5) {
        cover = shapeCover(floor(gl_FragCoord.x), floor(gl_FragCoord.y), int(vParams.x), int(vParams.z));
    }
    float a = floor(cover * 255.0 + 0.5);
    a = floor((a * floor(vColor.a * 255.0 + 0.5) + 127.0) / 255.0) / 255.0;
    if (a <= 0.0) {
        discard;
    }
    outColor = vec4(vColor.rgb, a);
}
