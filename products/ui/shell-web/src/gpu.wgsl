// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// The WebGPU shaders of the page (host.js): the Vulkan ones
// (products/ui/vulkan/shaders/ui.vert and ui.frag) in WGSL, function for function,
// so every pixel is decided as there; see ui.frag for what each kind of
// quad (params.y) draws. Change both together.

struct Frame { size: vec2f }

@group(0) @binding(0) var<uniform> frame: Frame;
@group(0) @binding(1) var<storage, read> lines: array<vec4f>;
@group(0) @binding(2) var atlas: texture_2d<f32>;
@group(0) @binding(3) var pictures: texture_2d<f32>;

struct VIn {
    @location(0) box: vec4f,
    @location(1) color: vec4f,
    @location(2) rect: vec4f,
    @location(3) params: vec4f,
    @builtin(vertex_index) v: u32,
}

struct PIn {
    @builtin(position) pos: vec4f,
    @location(0) @interpolate(flat) color: vec4f,
    @location(1) @interpolate(flat) rect: vec4f,
    @location(2) @interpolate(flat) params: vec4f,
}

// The corners of the two triangles: (x0, y0), (x1, y0), (x1, y1), (x0,
// y0), (x1, y1), (x0, y1); pixel rows go down.
@vertex
fn vs(i: VIn) -> PIn {
    let right = i.v == 1u || i.v == 2u || i.v == 4u;
    let down = i.v == 2u || i.v == 4u || i.v == 5u;
    let at = vec2f(select(i.box.x, i.box.z, right), select(i.box.y, i.box.w, down));
    let n = at / frame.size * 2.0 - 1.0;
    var o: PIn;
    o.pos = vec4f(n.x, -n.y, 0.0, 1.0);
    o.color = i.color;
    o.rect = i.rect;
    o.params = i.params;
    return o;
}

// The integral of clamp(s, 0, 1) from 0 to s.
fn ramp(s: f32) -> f32 {
    if (s <= 0.0) { return 0.0; }
    if (s < 1.0) { return 0.5 * s * s; }
    return s - 0.5;
}

// What line `p0`-`p1` adds to the coverage of the pixel at column `px`,
// row `py`: the signed area it covers left of the pixel's right edge in
// the pixel's row.
fn lineCover(p0: vec2f, p1: vec2f, px: f32, py: f32) -> f32 {
    if (p0.y == p1.y) { return 0.0; }
    let dir = select(-1.0, 1.0, p0.y < p1.y);
    let a = select(p1, p0, p0.y < p1.y);
    let b = select(p0, p1, p0.y < p1.y);
    let ys = max(py, a.y);
    let ye = min(py + 1.0, b.y);
    if (ye <= ys) { return 0.0; }
    let edge = px + 1.0;
    let dxdy = (b.x - a.x) / (b.y - a.y);
    // Left of the image counts as on its left edge.
    let xs = max(a.x + (ys - a.y) * dxdy, 0.0);
    let xe = max(a.x + (ye - a.y) * dxdy, 0.0);
    let lo = min(xs, xe);
    let hi = max(xs, xe);
    var mean: f32;
    if (hi - lo < 1e-6) {
        mean = clamp(edge - 0.5 * (lo + hi), 0.0, 1.0);
    } else {
        mean = 1.0 - (ramp(hi - (edge - 1.0)) - ramp(lo - (edge - 1.0))) / (hi - lo);
    }
    return (ye - ys) * dir * mean;
}

// The coverage of the pixel at column `px`, row `py` by the shape of
// `count` lines from line `first`.
fn shapeCover(px: f32, py: f32, first: i32, count: i32) -> f32 {
    var acc = 0.0;
    for (var i = first; i < first + count; i++) {
        let l = lines[i];
        acc += lineCover(l.xy, l.zw, px, py);
    }
    return min(abs(acc), 1.0);
}

fn texel(at: vec2i) -> vec4u {
    return vec4u(floor(textureLoad(pictures, at, 0) * 255.0 + 0.5));
}

// The reference rasterizer's `bilerp`, in 1/256.
fn bilerp(a: vec4u, b: vec4u, c: vec4u, d: vec4u, fx: u32, fy: u32) -> vec4u {
    let top = a * (256u - fx) + b * fx;
    let bottom = c * (256u - fx) + d * fx;
    return (top * (256u - fy) + bottom * fy + 32768u) / 65536u;
}

// A source position in 1/256 of a texel, from the centre of pixel `i`
// of `n` covering `size` texels: its texel and its fraction.
fn source(i: i32, n: i32, size: u32) -> vec2u {
    let v = (u32(i) * 2u + 1u) * size * 128u / u32(n);
    let s = select(0u, v - 128u, v >= 128u);
    let at = min(size - 1u, s / 256u);
    return vec2u(at, select(s % 256u, 0u, at == size - 1u));
}

// What the quadratic curve from `a` by `c` to `e`, cut into `n` lines as
// the reference rasterizer cuts it, adds to the pixel.
fn quadCover(a: vec2f, c: vec2f, e: vec2f, n: f32, px: f32, py: f32) -> f32 {
    let lo = min(a.y, min(c.y, e.y));
    let hi = max(a.y, max(c.y, e.y));
    if (hi <= py || lo >= py + 1.0) { return 0.0; }
    var acc = 0.0;
    var prev = a;
    for (var i = 1.0; i <= n; i += 1.0) {
        let t = i / n;
        let u = 1.0 - t;
        let pt = u * u * a + 2.0 * u * t * c + t * t * e;
        acc += lineCover(prev, pt, px, py);
        prev = pt;
    }
    return acc;
}

// The share of the pixel at `p` inside the rounded rectangle at `o` of
// size `s` and radius `radius`, as the reference rasterizer draws it.
fn roundCover(p: vec2f, o: vec2f, s: vec2f, radius: f32) -> f32 {
    if (s.x <= 0.0 || s.y <= 0.0) { return 0.0; }
    let r = max(0.0, min(radius, min(s.x, s.y) * 0.5));
    let lo = max(p, o);
    let hi = min(p + 1.0, o + s);
    let box = max(hi.x - lo.x, 0.0) * max(hi.y - lo.y, 0.0);
    if (r <= 0.0 || box <= 0.0) { return box; }
    let nearX = (p.x < o.x + r && p.x + 1.0 > o.x) || (p.x < o.x + s.x && p.x + 1.0 > o.x + s.x - r);
    let nearY = (p.y < o.y + r && p.y + 1.0 > o.y) || (p.y < o.y + s.y && p.y + 1.0 > o.y + s.y - r);
    if (!(nearX && nearY)) { return box; }
    let k = r * 0.41421356237309515;
    let m = r * 0.7071067811865476;
    let dev = (m - 2.0 * k) * (m - 2.0 * k) + (r - m) * (r - m);
    var n = 1.0;
    while (n * n * n * n < dev * 0.8 && n < 64.0) { n += 1.0; }
    let x = o.x;
    let y = o.y;
    let w = s.x;
    let h = s.y;
    var acc = 0.0;
    acc += lineCover(vec2f(x + r, y), vec2f(x + w - r, y), p.x, p.y);
    acc += quadCover(vec2f(x + w - r, y), vec2f(x + w - r + k, y), vec2f(x + w - r + m, y + r - m), n, p.x, p.y);
    acc += quadCover(vec2f(x + w - r + m, y + r - m), vec2f(x + w, y + r - k), vec2f(x + w, y + r), n, p.x, p.y);
    acc += lineCover(vec2f(x + w, y + r), vec2f(x + w, y + h - r), p.x, p.y);
    acc += quadCover(vec2f(x + w, y + h - r), vec2f(x + w, y + h - r + k), vec2f(x + w - r + m, y + h - r + m), n, p.x, p.y);
    acc += quadCover(vec2f(x + w - r + m, y + h - r + m), vec2f(x + w - r + k, y + h), vec2f(x + w - r, y + h), n, p.x, p.y);
    acc += lineCover(vec2f(x + w - r, y + h), vec2f(x + r, y + h), p.x, p.y);
    acc += quadCover(vec2f(x + r, y + h), vec2f(x + r - k, y + h), vec2f(x + r - m, y + h - r + m), n, p.x, p.y);
    acc += quadCover(vec2f(x + r - m, y + h - r + m), vec2f(x, y + h - r + k), vec2f(x, y + h - r), n, p.x, p.y);
    acc += lineCover(vec2f(x, y + h - r), vec2f(x, y + r), p.x, p.y);
    acc += quadCover(vec2f(x, y + r), vec2f(x, y + r - k), vec2f(x + r - m, y + r - m), n, p.x, p.y);
    acc += quadCover(vec2f(x + r - m, y + r - m), vec2f(x + r - k, y), vec2f(x + r, y), n, p.x, p.y);
    return min(abs(acc), 1.0);
}

@fragment
fn ps(pin: PIn) -> @location(0) vec4f {
    let vColor = pin.color;
    let vRect = pin.rect;
    let vParams = pin.params;
    var cover = 1.0;
    let p = vec2i(floor(pin.pos.xy));
    if (vParams.y > 4.5 && vParams.y < 5.5) {
        let w = u32(vParams.z);
        let h = u32(vParams.w);
        let sx = source(p.x - i32(vRect.x), i32(vRect.z), w);
        let sy = source(p.y - i32(vRect.y), i32(vRect.w), h);
        let o = vec2i(i32(vParams.x % 4096.0), i32(floor(vParams.x / 4096.0)));
        let x0 = i32(sx.x);
        let y0 = i32(sy.x);
        let x1 = i32(min(w - 1u, sx.x + 1u));
        let y1 = i32(min(h - 1u, sy.x + 1u));
        let c = bilerp(texel(o + vec2i(x0, y0)), texel(o + vec2i(x1, y0)), texel(o + vec2i(x0, y1)), texel(o + vec2i(x1, y1)), sx.y, sy.y);
        if (c.a == 0u) { discard; }
        return vec4f(c) / 255.0;
    }
    if (vParams.y > 6.5) {
        // The layers composed: 1 - the product of what each lets through.
        var through = 1.0;
        let steps = vParams.w;
        let each = floor(vColor.a * 255.0 + 0.5);
        for (var i = 0.0; i < steps; i += 1.0) {
            let g = (steps - i) * vParams.z / steps;
            let o = vRect.xy - vec2f(g * 0.5, g * 0.25);
            let c = roundCover(vec2f(p), o, vRect.zw + g, vParams.x + g * 0.5);
            let a = floor((floor(c * 255.0 + 0.5) * each + 127.0) / 255.0) / 255.0;
            through *= 1.0 - a;
        }
        if (through >= 1.0) { discard; }
        return vec4f(vColor.rgb, 1.0 - through);
    }
    if (vParams.y > 5.5) {
        cover = roundCover(vec2f(p), vRect.xy, vRect.zw, vParams.x);
        let t = vParams.z;
        if (t > 0.0) {
            cover = max(0.0, cover - roundCover(vec2f(p), vRect.xy + t, vRect.zw - 2.0 * t, max(0.0, vParams.x - t)));
        }
    } else if (vParams.y > 3.5) {
        cover = textureLoad(atlas, vec2i(vRect.zw) + p - vec2i(vRect.xy), 0).r;
    } else if (vParams.y > 2.5) {
        cover = shapeCover(floor(pin.pos.x), floor(pin.pos.y), i32(vParams.x), i32(vParams.z));
    }
    var a = floor(cover * 255.0 + 0.5);
    a = floor((a * floor(vColor.a * 255.0 + 0.5) + 127.0) / 255.0) / 255.0;
    if (a <= 0.0) { discard; }
    return vec4f(vColor.rgb, a);
}
