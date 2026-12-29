// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// A 3D scene (`Op.Scene`) on Metal: the Vulkan shaders
// (`ui/vulkan/shaders/scene.vert` and `scene.frag`) in Metal's language.
// Written by `ui/vulkan/shaders/port_scene.py` from scene.frag (the
// pixels) and scene.metal.in (this part): change those and run it, never
// this file.

#include <metal_stdlib>
using namespace metal;

// A vertex as `SceneMesh.gpuVertices` writes it: twelve floats.
struct SceneVertex {
    packed_float3 pos;
    packed_float3 normal;   // a line's other end
    packed_float2 uv;       // a line's side and end
    packed_float4 color;
};

struct SceneOut {
    float4 at [[position]];
    float3 pos;
    float3 normal;
    float2 uv;
    float4 color;
};

constant float LINE_BIAS = 0.0006;

static float4x4 matrixAt(const device float* d, int o) {
    return float4x4(float4(d[o], d[o + 1], d[o + 2], d[o + 3]), float4(d[o + 4], d[o + 5], d[o + 6], d[o + 7]),
                    float4(d[o + 8], d[o + 9], d[o + 10], d[o + 11]), float4(d[o + 12], d[o + 13], d[o + 14], d[o + 15]));
}

// scene.vert, over the frame's records (`ui.SceneRecords`); `pc` says
// which records the draw reads. Metal's depth range is applied last.
vertex SceneOut scene_vertex(uint vid [[vertex_id]],
                             const device float* d [[buffer(0)]],
                             constant int2& pc [[buffer(1)]],
                             const device SceneVertex* vertices [[buffer(2)]]) {
    SceneVertex in = vertices[vid];
    float3 inPos = float3(in.pos);
    float3 inNormal = float3(in.normal);
    float2 inUv = float2(in.uv);
    SceneOut o;
    int s = pc.x;
    int m = pc.y;
    float4x4 proj = matrixAt(d, s);
    if (d[m + 48] > 0.5) {
        o.pos = d[s + 83] > 0.5 ? float3(0.0, 0.0, -1.0)
            : float3((inPos.x + proj[2][0]) / proj[0][0], (inPos.y + proj[2][1]) / proj[1][1], -1.0);
        o.normal = float3(0.0, 0.0, 1.0);
        o.uv = float2(0.0);
        o.color = float4(1.0);
        o.at = float4(inPos.x, inPos.y, 1.0, 1.0);
        return o;
    }
    float4x4 mv = matrixAt(d, m);
    float4 view = mv * float4(inPos, 1.0);
    float4 clip = proj * float4(view.xyz, 1.0);
    o.pos = view.xyz;
    o.color = float4(in.color);
    if (d[m + 39] < 0.5) {
        o.normal = (matrixAt(d, m + 16) * float4(inNormal, 0.0)).xyz;
        o.uv = inUv;
    } else {
        o.normal = float3(0.0, 0.0, 1.0);
        o.uv = float2(0.0);
        float4 ov = mv * float4(inNormal, 1.0);
        float4 q = proj * float4(ov.xyz, 1.0);
        float4 p = clip;
        float d0 = p.z + p.w;
        float d1 = q.z + q.w;
        if (d0 < 0.0 && d1 < 0.0) {
            clip = float4(0.0, 0.0, 2.0, 1.0);
        } else {
            if (d0 < 0.0) {
                p = mix(p, q, d0 / (d0 - d1));
            }
            if (d1 < 0.0) {
                q = mix(q, p, d1 / (d1 - d0));
            }
            float hw = d[s + 84] / 2.0;
            float hh = d[s + 85] / 2.0;
            float2 sd = (q.xy / q.w - p.xy / p.w) * float2(hw, hh);
            float len = length(sd);
            float2 n = len > 0.0 ? float2(-sd.y, sd.x) / len : float2(0.0, 1.0);
            float across = d[m + 43] * d[s + 86] / 2.0 * inUv.x;
            clip = float4(p.x + n.x * across / hw * p.w, p.y + n.y * across / hh * p.w, p.z - LINE_BIAS * p.w, p.w);
        }
    }
    o.at = float4(clip.x, clip.y, (clip.z + clip.w) * 0.5, clip.w);
    return o;
}

// The drawn scene into the frame: each pixel the mean of its samples.
// `box` is the scene's corner in the frame and its samples per side.
struct ResolveOut {
    float4 at [[position]];
};

vertex ResolveOut resolve_vertex(uint vid [[vertex_id]]) {
    ResolveOut o;
    o.at = float4(vid == 1 ? 3.0 : -1.0, vid == 2 ? 3.0 : -1.0, 0.0, 1.0);
    return o;
}

fragment float4 resolve_fragment(ResolveOut in [[stage_in]],
                                 constant int4& box [[buffer(0)]],
                                 texture2d<float, access::read> drawn [[texture(0)]]) {
    int2 p = (int2(floor(in.at.xy)) - box.xy) * box.z;
    if (box.z == 1) {
        return drawn.read(uint2(p));
    }
    return (drawn.read(uint2(p)) + drawn.read(uint2(p + int2(1, 0)))
        + drawn.read(uint2(p + int2(0, 1))) + drawn.read(uint2(p + int2(1, 1)))) * 0.25;
}

constant float PI = 3.14159265358979;

static float toLinear(float c) { return c <= 0.04045 ? c / 12.92 : pow((c + 0.055) / 1.055, 2.4); }
static float toSrgb(float c) { return c <= 0.0031308 ? c * 12.92 : 1.055 * pow(c, 1.0 / 2.4) - 0.055; }

// The texel of the mesh's texture at uv, bilinear, repeated.
static float4 texel(const device float* d, texture2d<float, access::read> pictures, float2 uv, int m) {
    float at = d[m + 44];
    int w = int(d[m + 45]);
    int h = int(d[m + 46]);
    int ty = int(floor(at / 4096.0));
    int tx = int(at) - ty * 4096;
    float x = uv.x * float(w) - 0.5;
    float y = uv.y * float(h) - 0.5;
    float fx0 = floor(x);
    float fy0 = floor(y);
    float fx = x - fx0;
    float fy = y - fy0;
    int x0 = ((int(fx0) % w) + w) % w;
    int y0 = ((int(fy0) % h) + h) % h;
    int x1 = (x0 + 1) % w;
    int y1 = (y0 + 1) % h;
    float4 a = pictures.read(uint2(tx + x0, ty + y0));
    float4 b = pictures.read(uint2(tx + x1, ty + y0));
    float4 c = pictures.read(uint2(tx + x0, ty + y1));
    float4 e = pictures.read(uint2(tx + x1, ty + y1));
    float4 t = a * (1.0 - fx) * (1.0 - fy) + b * fx * (1.0 - fy) + c * (1.0 - fx) * fy + e * fx * fy;
    return float4(toLinear(t.r), toLinear(t.g), toLinear(t.b), t.a);
}

// The direction from `p` towards light `l` (its record), and how much of
// its light gets there.
static float4 lightAt(const device float* d, texture2d<float, access::read> pictures, int l, float3 p) {
    if (d[l + 3] < 0.5) {
        return float4(d[l], d[l + 1], d[l + 2], 1.0);
    }
    float3 dv = float3(d[l], d[l + 1], d[l + 2]) - p;
    float dist2 = dot(dv, dv);
    float att = 1.0 / max(dist2, 1e-4);
    float range = d[l + 7];
    if (range > 0.0) {
        float q = dist2 / (range * range);
        float w = clamp(1.0 - q * q, 0.0, 1.0);
        att *= w * w;
    }
    return float4(normalize(dv), att);
}

static float3 rotated(const device float* d, texture2d<float, access::read> pictures, int s, float3 v) {
    int r = s + 96;
    return normalize(float3(
        d[r] * v.x + d[r + 3] * v.y + d[r + 6] * v.z,
        d[r + 1] * v.x + d[r + 4] * v.y + d[r + 7] * v.z,
        d[r + 2] * v.x + d[r + 5] * v.y + d[r + 8] * v.z));
}

static float3 envDiffuse(const device float* d, texture2d<float, access::read> pictures, int s, float3 n) {
    float basis[9] = {
        0.282095, 0.488603 * n.y, 0.488603 * n.z, 0.488603 * n.x,
        1.092548 * n.x * n.y, 1.092548 * n.y * n.z, 0.315392 * (3.0 * n.z * n.z - 1.0), 1.092548 * n.x * n.z, 0.546274 * (n.x * n.x - n.y * n.y)};
    float3 e = float3(0.0);
    for (int i = 0; i < 9; i++) {
        e += float3(d[s + 112 + i * 3], d[s + 113 + i * 3], d[s + 114 + i * 3]) * basis[i];
    }
    return max(e, float3(0.0)) * (d[s + 93] / PI);
}

static float3 envLevel(const device float* d, texture2d<float, access::read> pictures, int s, int level, float u, float v) {
    float at = d[s + 89];
    int w = int(d[s + 90]);
    int count = max(int(d[s + 92]), 1);
    int h = int(d[s + 91]) / count;
    int ty = int(floor(at / 4096.0));
    int tx = int(at) - ty * 4096;
    float x = u * float(w) - 0.5;
    float y = v * float(h) - 0.5;
    float fx0 = floor(x);
    float fy0 = floor(y);
    float fx = x - fx0;
    float fy = y - fy0;
    int x0 = ((int(fx0) % w) + w) % w;
    int x1 = (x0 + 1) % w;
    int y0 = clamp(int(fy0), 0, h - 1) + level * h;
    int y1 = clamp(int(fy0) + 1, 0, h - 1) + level * h;
    float3 a = pictures.read(uint2(tx + x0, ty + y0)).rgb;
    float3 b = pictures.read(uint2(tx + x1, ty + y0)).rgb;
    float3 c = pictures.read(uint2(tx + x0, ty + y1)).rgb;
    float3 e = pictures.read(uint2(tx + x1, ty + y1)).rgb;
    float3 t = a * (1.0 - fx) * (1.0 - fy) + b * fx * (1.0 - fy) + c * (1.0 - fx) * fy + e * fx * fy;
    return float3(toLinear(t.r), toLinear(t.g), toLinear(t.b));
}

static float3 envSpecular(const device float* d, texture2d<float, access::read> pictures, int s, float3 dir, float rough) {
    int n = max(int(d[s + 92]), 1);
    float lod = clamp(rough, 0.0, 1.0) * float(n - 1);
    int l0 = min(int(floor(lod)), n - 1);
    int l1 = min(l0 + 1, n - 1);
    float t = lod - float(l0);
    float u = 0.5 + atan2(dir.x, -dir.z) / (2.0 * PI);
    float v = acos(clamp(dir.y, -1.0, 1.0)) / PI;
    return mix(envLevel(d, pictures, s, l0, u, v), envLevel(d, pictures, s, l1, u, v), t) * d[s + 93];
}

static float2 envBrdf(float rough, float ndv) {
    float4 r = rough * float4(-1.0, -0.0275, -0.572, 0.022) + float4(1.0, 0.0425, 1.04, -0.04);
    float a004 = min(r.x * r.x, exp2(-9.28 * ndv)) * r.x + r.y;
    return float2(-1.04, 1.04) * a004 + r.zw;
}

static float3 shade(const device float* d, texture2d<float, access::read> pictures, int s, int m, float3 base, float3 n, float3 v, float3 p) {
    float3 emit = float3(d[m + 40], d[m + 41], d[m + 42]);
    float shading = d[s + 81];
    if (d[m + 39] > 0.5 || shading < 0.5) {
        return base + emit;
    }
    float ambient = d[s + 80];
    bool env = d[s + 88] > 0.5;
    int count = min(int(d[s + 82]), 8);
    if (shading < 1.5) {
        float3 acc = env ? base * envDiffuse(d, pictures, s, rotated(d, pictures, s, n)) : base * ambient;
        for (int i = 0; i < count; i++) {
            int l = s + 16 + i * 8;
            float4 la = lightAt(d, pictures, l, p);
            float dd = dot(n, la.xyz);
            if (dd > 0.0) {
                acc += base * float3(d[l + 4], d[l + 5], d[l + 6]) * (dd * la.w);
            }
        }
        return acc + emit;
    }
    float metallic = clamp(d[m + 36], 0.0, 1.0);
    float rough = clamp(d[m + 37], 0.04, 1.0);
    float3 f0 = float3(0.04) * (1.0 - metallic) + base * metallic;
    float a = rough * rough;
    float a2 = a * a;
    float k = (rough + 1.0) * (rough + 1.0) / 8.0;
    float ndv = max(dot(n, v), 1e-4);
    float3 acc = base * ((1.0 - metallic) * ambient) + f0 * (ambient * (0.3 + 0.7 * metallic));
    if (env) {
        float3 r = n * (2.0 * dot(n, v)) - v;
        float2 ab = envBrdf(rough, ndv);
        float3 spec = envSpecular(d, pictures, s, rotated(d, pictures, s, r), rough) * (f0 * ab.x + float3(ab.y));
        acc = base * (1.0 - metallic) * envDiffuse(d, pictures, s, rotated(d, pictures, s, n)) + spec;
    }
    for (int i = 0; i < count; i++) {
        int l = s + 16 + i * 8;
        float4 la = lightAt(d, pictures, l, p);
        float3 ld = la.xyz;
        float ndl = dot(n, ld);
        if (ndl <= 0.0) {
            continue;
        }
        float3 h = normalize(ld + v);
        float ndh = max(dot(n, h), 0.0);
        float vdh = max(dot(v, h), 0.0);
        float dd = ndh * ndh * (a2 - 1.0) + 1.0;
        float dist = a2 / (PI * dd * dd);
        float g = (ndv / (ndv * (1.0 - k) + k)) * (ndl / (ndl * (1.0 - k) + k));
        float fw = pow(1.0 - vdh, 5.0);
        float3 f = f0 + (float3(1.0) - f0) * fw;
        float3 spec = f * (dist * g / (4.0 * ndv * ndl + 1e-4));
        float3 kd = (float3(1.0) - f) * (1.0 - metallic);
        acc += (kd * base + spec * PI) * float3(d[l + 4], d[l + 5], d[l + 6]) * (ndl * la.w);
    }
    return acc + emit;
}

fragment float4 scene_fragment(SceneOut in_ [[stage_in]],
                               bool front [[front_facing]],
                               const device float* d [[buffer(0)]],
                               constant int2& pc [[buffer(1)]],
                               texture2d<float, access::read> pictures [[texture(0)]]) {
    int s = pc.x;
    int m = pc.y;
    if (d[m + 48] > 0.5) {
        float3 e = clamp(envSpecular(d, pictures, s, rotated(d, pictures, s, normalize(in_.pos)), 0.0), 0.0, 1.0);
        return float4(toSrgb(e.r), toSrgb(e.g), toSrgb(e.b), 1.0);
    }
    bool lines = d[m + 39] > 0.5;
    if (d[s + 87] > 0.5 && !front && !lines) {
        discard_fragment();
    }
    float3 base = in_.color.rgb;
    float alpha = in_.color.a;
    if (d[m + 47] > 0.5 && !lines) {
        float4 t = texel(d, pictures, in_.uv, m);
        base *= t.rgb;
        alpha *= t.a;
    }
    float3 view = d[s + 83] > 0.5 ? float3(0.0, 0.0, 1.0) : normalize(-in_.pos);
    float3 n = float3(0.0, 0.0, 1.0);
    if (!lines) {
        if (d[m + 38] < 0.5) {
            float3 f = normalize(cross(dfdx(in_.pos), dfdy(in_.pos)));
            n = dot(f, view) < 0.0 ? -f : f;
        } else {
            float3 sm = normalize(in_.normal);
            n = front ? sm : -sm;
        }
    }
    float3 seen = clamp(shade(d, pictures, s, m, base, n, view, in_.pos), 0.0, 1.0);
    float a = alpha > 0.999999 ? 1.0 : clamp(alpha, 0.0, 1.0);
    return float4(toSrgb(seen.r), toSrgb(seen.g), toSrgb(seen.b), a);
}
