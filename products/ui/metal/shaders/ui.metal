// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// Dovy-UI's display list on Metal: one instance per operation, a quad of
// four vertices made from the instance's box, and the coverage of each
// pixel decided as `products/ui/vulkan/shaders/ui.frag` and the reference
// rasterizer (`products/ui/core/src/raster.dovy`) decide it. `params.y` is the kind:
//   0  a box on whole pixels: every pixel the quad reaches, fully;
//   3  a shape given by `params.z` lines from line `params.x` of `lines`:
//      each line adds the signed area it covers left of the pixel's right
//      edge in the pixel's row; the sum's magnitude, at most 1, is the
//      coverage;
//   4  a glyph: its coverage copied from the glyph atlas, the quad's
//      top-left pixel at `rect.xy` taking texel `rect.zw`;
//   5  a picture scaled into the box `rect` (x, y, width, height in whole
//      pixels) from the `params.zw` texels of the pictures' texture at
//      x = `params.x` mod 4096, y = `params.x` / 4096, each pixel the
//      bilinear mix of the four nearest in the reference rasterizer's
//      integer arithmetic.
// The coverage is kept in 1/255 and multiplies the colour's alpha in 1/255,
// as the reference rasterizer rounds them; the colour is straight and the
// blend source-over. Compiled from source when a renderer opens; the
// pipeline is kept in a binary archive so later runs compile nothing.

#include <metal_stdlib>
using namespace metal;

struct Instance {
    float4 box;     // x0, y0, x1, y1 in pixels
    float4 color;   // straight, 0..1
    float4 rect;
    float4 params;
};

struct Frame {
    float2 size;
};

struct Out {
    float4 position [[position]];
    float4 color [[flat]];
    float4 rect [[flat]];
    float4 params [[flat]];
};

vertex Out ui_vertex(uint vid [[vertex_id]],
                     uint iid [[instance_id]],
                     const device Instance* instances [[buffer(0)]],
                     constant Frame& frame [[buffer(1)]]) {
    Instance inst = instances[iid];
    float2 corner = float2((vid & 1u) ? inst.box.z : inst.box.x, (vid & 2u) ? inst.box.w : inst.box.y);
    float2 ndc = corner / frame.size * 2.0 - 1.0;
    Out o;
    o.position = float4(ndc.x, -ndc.y, 0.0, 1.0);
    o.color = inst.color;
    o.rect = inst.rect;
    o.params = inst.params;
    return o;
}

// The integral of clamp(s, 0, 1) from 0 to s.
static float ramp(float s) {
    if (s <= 0.0) return 0.0;
    if (s < 1.0) return 0.5 * s * s;
    return s - 0.5;
}

// The coverage of the pixel at column `px`, row `py` by the shape.
static float shapeCover(float px, float py, int first, int count, const device float4* lines) {
    float acc = 0.0;
    float edge = px + 1.0;
    for (int i = first; i < first + count; i++) {
        float4 l = lines[i];
        if (l.y == l.w) continue;
        float dir = l.y < l.w ? 1.0 : -1.0;
        float2 a = l.y < l.w ? l.xy : l.zw;
        float2 b = l.y < l.w ? l.zw : l.xy;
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

static uint4 texel(texture2d<float, access::read> t, int2 at) {
    return uint4(floor(t.read(uint2(at)) * 255.0 + 0.5));
}

// The reference rasterizer's `bilerp`, in 1/256.
static uint4 bilerp(uint4 a, uint4 b, uint4 c, uint4 d, uint fx, uint fy) {
    uint4 top = a * (256u - fx) + b * fx;
    uint4 bottom = c * (256u - fx) + d * fx;
    return (top * (256u - fy) + bottom * fy + 32768u) / 65536u;
}

// A source position in 1/256 of a texel, from the centre of pixel `i` of
// `n` covering `size` texels: its texel and its fraction.
static uint2 source(int i, int n, uint size) {
    uint v = (uint(i) * 2u + 1u) * size * 128u / uint(n);
    uint s = v >= 128u ? v - 128u : 0u;
    uint at = min(size - 1u, s / 256u);
    return uint2(at, at == size - 1u ? 0u : s % 256u);
}

fragment float4 ui_fragment(Out in [[stage_in]],
                            const device float4* lines [[buffer(0)]],
                            texture2d<float, access::read> atlas [[texture(0)]],
                            texture2d<float, access::read> pictures [[texture(1)]]) {
    float cover = 1.0;
    int2 p = int2(floor(in.position.xy));
    float kind = in.params.y;
    if (kind > 4.5) {
        uint w = uint(in.params.z);
        uint h = uint(in.params.w);
        uint2 sx = source(p.x - int(in.rect.x), int(in.rect.z), w);
        uint2 sy = source(p.y - int(in.rect.y), int(in.rect.w), h);
        int2 o = int2(int(fmod(in.params.x, 4096.0)), int(floor(in.params.x / 4096.0)));
        int x0 = int(sx.x);
        int y0 = int(sy.x);
        int x1 = int(min(w - 1u, sx.x + 1u));
        int y1 = int(min(h - 1u, sy.x + 1u));
        uint4 c = bilerp(texel(pictures, o + int2(x0, y0)), texel(pictures, o + int2(x1, y0)),
                         texel(pictures, o + int2(x0, y1)), texel(pictures, o + int2(x1, y1)), sx.y, sy.y);
        if (c.a == 0u) {
            discard_fragment();
        }
        return float4(c) / 255.0;
    }
    if (kind > 3.5) {
        cover = atlas.read(uint2(int2(in.rect.zw) + p - int2(in.rect.xy))).r;
    } else if (kind > 2.5) {
        cover = shapeCover(floor(in.position.x), floor(in.position.y), int(in.params.x), int(in.params.z), lines);
    }
    float a = floor(cover * 255.0 + 0.5);
    a = floor((a * floor(in.color.a * 255.0 + 0.5) + 127.0) / 255.0) / 255.0;
    if (a <= 0.0) {
        discard_fragment();
    }
    return float4(in.color.rgb, a);
}
