// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// The Direct3D 12 shaders: the Vulkan ones (`products/ui/vulkan/shaders`) in HLSL,
// so every pixel is decided the same way. Written by `port.py` from
// ui.frag (the part from "The coverage of each pixel" on) and
// head.hlsl.in (this part): change those and run it, never this file.
// Compiled when the renderer opens (`D3DCompile`, vs_5_0 and ps_5_0, IEEE
// strictness).

cbuffer Frame : register(b0) { float2 size; };

// The shapes' lines, 4096 to a row of a float texture (the HLSL compiler
// of Wine's vkd3d reads no buffers).
Texture2D<float4> lines : register(t0);
Texture2D<float> atlas : register(t1);
Texture2D<float4> pictures : register(t2);

struct VIn {
    float4 box : BOX;
    float4 color : COLOR;
    float4 rect : RECT;
    float4 params : PARAMS;
    uint v : SV_VertexID;
};

struct PIn {
    float4 pos : SV_Position;
    nointerpolation float4 color : COLOR;
    nointerpolation float4 rect : RECT;
    nointerpolation float4 params : PARAMS;
};

// Every shape an instance of a quad in pixels, its six corners made here
// from the instance's box: (x0, y0), (x1, y0), (x1, y1), (x0, y0),
// (x1, y1), (x0, y1). Pixel rows go down, as in Vulkan.
PIn vs(VIn i) {
    uint v = i.v;
    bool right = v == 1u || v == 2u || v == 4u;
    bool down = v == 2u || v == 4u || v == 5u;
    float2 at = float2(right ? i.box.z : i.box.x, down ? i.box.w : i.box.y);
    PIn o;
    float2 n = at / size * 2.0 - 1.0;
    o.pos = float4(n.x, -n.y, 0.0, 1.0);
    o.color = i.color;
    o.rect = i.rect;
    o.params = i.params;
    return o;
}

// The coverage of each pixel by its shape, by `params.y`:
//   0  a box on whole pixels: every pixel the triangles reach, fully;
//   3  a shape given by `params.z` lines from line `params.x` of `lines`:
//      the area the shape covers of the pixel, found as the reference
//      rasterizer finds it (`products/ui/core/src/raster.dovy`): each line adds
//      the signed area it covers left of the pixel's right edge in the
//      pixel's row, and the sum's magnitude, at most 1, is the coverage;
//   4  a glyph: its coverage copied from the glyph atlas, the quad's
//      top-left pixel at `rect.xy` taking texel `rect.zw`;
//   5  a picture scaled into the box `rect` (x, y, width, height in whole
//      pixels) from the `params.zw` texels of the pictures' texture at
//      x = `params.x` mod 4096, y = `params.x` / 4096, each pixel the bilinear mix of the four nearest
//      in the reference rasterizer's integer arithmetic;
//   6  a rounded rectangle: `rect` its box in pixels (x, y, width,
//      height), `params.x` its radius, `params.z` the width of its outline
//      (0: filled); along its straight edges the pixel's overlap with the
//      box, at its corners the reference rasterizer's own lines, made
//      here (`roundCover`);
//   7  a soft shadow, the reference rasterizer's `params.w` rounded
//      rectangles growing by up to `params.z` pixels around `rect` with
//      radius `params.x`, each of the colour's alpha, blended in one.
// The coverage is kept in 1/255 and multiplies the colour's alpha in
// 1/255, as the reference rasterizer rounds them; the colour is straight
// and the blend source-over.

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
        float4 l = lines.Load(int3(i % 4096, i / 4096, 0));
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

uint4 texel(int2 at) {
    return uint4(floor(pictures.Load(int3(at, 0)) * 255.0 + 0.5));
}

// The reference rasterizer's `bilerp`, in 1/256.
uint4 bilerp(uint4 a, uint4 b, uint4 c, uint4 d, uint fx, uint fy) {
    uint4 top = a * (256u - fx) + b * fx;
    uint4 bottom = c * (256u - fx) + d * fx;
    return (top * (256u - fy) + bottom * fy + 32768u) / 65536u;
}

// A source position in 1/256 of a texel, from the centre of pixel `i`
// of `n` covering `size` texels: its texel and its fraction.
uint2 source(int i, int n, uint size) {
    uint v = (uint(i) * 2u + 1u) * size * 128u / uint(n);
    uint s = v >= 128u ? v - 128u : 0u;
    uint at = min(size - 1u, s / 256u);
    return uint2(at, at == size - 1u ? 0u : s % 256u);
}

// What line `a`-`b` adds to the coverage of the pixel at column `px`, row
// `py`: the signed area it covers left of the pixel's right edge in the
// pixel's row (the reference rasterizer's sum, as in `shapeCover`).
float lineCover(float2 p0, float2 p1, float px, float py) {
    if (p0.y == p1.y) return 0.0;
    float dir = p0.y < p1.y ? 1.0 : -1.0;
    float2 a = p0.y < p1.y ? p0 : p1;
    float2 b = p0.y < p1.y ? p1 : p0;
    float ys = max(py, a.y);
    float ye = min(py + 1.0, b.y);
    if (ye <= ys) return 0.0;
    float edge = px + 1.0;
    float dxdy = (b.x - a.x) / (b.y - a.y);
    float xs = max(a.x + (ys - a.y) * dxdy, 0.0);
    float xe = max(a.x + (ye - a.y) * dxdy, 0.0);
    float lo = min(xs, xe);
    float hi = max(xs, xe);
    float mean;
    if (hi - lo < 1e-6) {
        mean = clamp(edge - 0.5 * (lo + hi), 0.0, 1.0);
    } else {
        mean = 1.0 - (ramp(hi - (edge - 1.0)) - ramp(lo - (edge - 1.0))) / (hi - lo);
    }
    return (ye - ys) * dir * mean;
}

// What the quadratic curve from `a` by `c` to `e`, cut into `n` lines as
// the reference rasterizer cuts it (`Path.quadTo`), adds to the pixel.
float quadCover(float2 a, float2 c, float2 e, float n, float px, float py) {
    // Only a curve that reaches the pixel's row adds anything.
    float lo = min(a.y, min(c.y, e.y));
    float hi = max(a.y, max(c.y, e.y));
    if (hi <= py || lo >= py + 1.0) return 0.0;
    float acc = 0.0;
    float2 prev = a;
    for (float i = 1.0; i <= n; i += 1.0) {
        float t = i / n;
        float u = 1.0 - t;
        float2 pt = u * u * a + 2.0 * u * t * c + t * t * e;
        acc += lineCover(prev, pt, px, py);
        prev = pt;
    }
    return acc;
}

// The share of the pixel at `p` (its top-left corner) inside the rounded
// rectangle at `o` of size `s` and radius `r`, as the reference rasterizer
// draws it (`Path.roundRect`: each quarter circle two quadratic curves cut
// into lines). Away from the corners the area is the pixel's overlap with
// the box; a pixel reaching into a corner's square takes the sum over the
// contour, the very lines the reference rasterizer fills.
float roundCover(float2 p, float2 o, float2 s, float r) {
    if (s.x <= 0.0 || s.y <= 0.0) return 0.0;
    r = max(0.0, min(r, min(s.x, s.y) * 0.5));
    float2 lo = max(p, o);
    float2 hi = min(p + 1.0, o + s);
    float box = max(hi.x - lo.x, 0.0) * max(hi.y - lo.y, 0.0);
    if (r <= 0.0 || box <= 0.0) return box;
    bool nearX = (p.x < o.x + r && p.x + 1.0 > o.x) || (p.x < o.x + s.x && p.x + 1.0 > o.x + s.x - r);
    bool nearY = (p.y < o.y + r && p.y + 1.0 > o.y) || (p.y < o.y + s.y && p.y + 1.0 > o.y + s.y - r);
    if (!(nearX && nearY)) return box;
    float k = r * 0.41421356237309515;
    float m = r * 0.7071067811865476;
    // The lines per curve, as `Path.quadTo` counts them.
    float dev = (m - 2.0 * k) * (m - 2.0 * k) + (r - m) * (r - m);
    float n = 1.0;
    while (n * n * n * n < dev * 0.8 && n < 64.0) n += 1.0;
    float x = o.x;
    float y = o.y;
    float w = s.x;
    float h = s.y;
    float acc = 0.0;
    acc += lineCover(float2(x + r, y), float2(x + w - r, y), p.x, p.y);
    acc += quadCover(float2(x + w - r, y), float2(x + w - r + k, y), float2(x + w - r + m, y + r - m), n, p.x, p.y);
    acc += quadCover(float2(x + w - r + m, y + r - m), float2(x + w, y + r - k), float2(x + w, y + r), n, p.x, p.y);
    acc += lineCover(float2(x + w, y + r), float2(x + w, y + h - r), p.x, p.y);
    acc += quadCover(float2(x + w, y + h - r), float2(x + w, y + h - r + k), float2(x + w - r + m, y + h - r + m), n, p.x, p.y);
    acc += quadCover(float2(x + w - r + m, y + h - r + m), float2(x + w - r + k, y + h), float2(x + w - r, y + h), n, p.x, p.y);
    acc += lineCover(float2(x + w - r, y + h), float2(x + r, y + h), p.x, p.y);
    acc += quadCover(float2(x + r, y + h), float2(x + r - k, y + h), float2(x + r - m, y + h - r + m), n, p.x, p.y);
    acc += quadCover(float2(x + r - m, y + h - r + m), float2(x, y + h - r + k), float2(x, y + h - r), n, p.x, p.y);
    acc += lineCover(float2(x, y + h - r), float2(x, y + r), p.x, p.y);
    acc += quadCover(float2(x, y + r), float2(x, y + r - k), float2(x + r - m, y + r - m), n, p.x, p.y);
    acc += quadCover(float2(x + r - m, y + r - m), float2(x + r - k, y), float2(x + r, y), n, p.x, p.y);
    return min(abs(acc), 1.0);
}

float4 ps(PIn pin) : SV_Target {
    float4 vColor = pin.color;
    float4 vRect = pin.rect;
    float4 vParams = pin.params;
    float cover = 1.0;
    int2 p = int2(floor(pin.pos.xy));
    if (vParams.y > 4.5 && vParams.y < 5.5) {
        uint w = uint(vParams.z);
        uint h = uint(vParams.w);
        uint2 sx = source(p.x - int(vRect.x), int(vRect.z), w);
        uint2 sy = source(p.y - int(vRect.y), int(vRect.w), h);
        int2 o = int2(int(fmod(vParams.x, 4096.0)), int(floor(vParams.x / 4096.0)));
        int x0 = int(sx.x);
        int y0 = int(sy.x);
        int x1 = int(min(w - 1u, sx.x + 1u));
        int y1 = int(min(h - 1u, sy.x + 1u));
        uint4 c = bilerp(texel(o + int2(x0, y0)), texel(o + int2(x1, y0)), texel(o + int2(x0, y1)), texel(o + int2(x1, y1)), sx.y, sy.y);
        if (c.a == 0u) {
            discard;
        }
        return float4(c) / 255.0;
    }
    if (vParams.y > 6.5) {
        // The layers composed: each blended source-over in the same colour,
        // so the result is one colour with 1 - the product of what each
        // lets through.
        float through = 1.0;
        float steps = vParams.w;
        float each = floor(vColor.a * 255.0 + 0.5);
        for (float i = 0.0; i < steps; i += 1.0) {
            float g = (steps - i) * vParams.z / steps;
            float2 o = vRect.xy - float2(g * 0.5, g * 0.25);
            float c = roundCover(float2(p), o, vRect.zw + g, vParams.x + g * 0.5);
            float a = floor((floor(c * 255.0 + 0.5) * each + 127.0) / 255.0) / 255.0;
            through *= 1.0 - a;
        }
        if (through >= 1.0) {
            discard;
        }
        return float4(vColor.rgb, 1.0 - through);
    }
    if (vParams.y > 5.5) {
        cover = roundCover(float2(p), vRect.xy, vRect.zw, vParams.x);
        float t = vParams.z;
        if (t > 0.0) {
            cover = max(0.0, cover - roundCover(float2(p), vRect.xy + t, vRect.zw - 2.0 * t, max(0.0, vParams.x - t)));
        }
    } else if (vParams.y > 3.5) {
        cover = atlas.Load(int3(int2(vRect.zw) + p - int2(vRect.xy), 0));
    } else if (vParams.y > 2.5) {
        cover = shapeCover(floor(pin.pos.x), floor(pin.pos.y), int(vParams.x), int(vParams.z));
    }
    float a = floor(cover * 255.0 + 0.5);
    a = floor((a * floor(vColor.a * 255.0 + 0.5) + 127.0) / 255.0) / 255.0;
    if (a <= 0.0) {
        discard;
    }
    return float4(vColor.rgb, a);
}
