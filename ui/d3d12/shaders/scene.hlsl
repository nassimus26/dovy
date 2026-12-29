// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// A 3D scene (`Op.Scene`) on Direct3D 12: the Vulkan shaders
// (`ui/vulkan/shaders/scene.vert` and `scene.frag`) in HLSL. Written by
// `ui/vulkan/shaders/port_scene.py` from scene.frag (the pixels) and
// scene.hlsl.in (this part): change those and run it, never this file.

// Which records a draw reads.
cbuffer Push : register(b0) { int pcScene; int pcMesh; };

// The frame's records (`ui.SceneRecords`), 4096 floats to a row, and the
// pictures' texture, which holds the meshes' textures.
Texture2D<float> records : register(t0);
Texture2D<float4> pictures : register(t1);

float rec(int i) { return records.Load(int3(i % 4096, i / 4096, 0)); }

struct VIn {
    float3 pos : POSITION;
    float3 normal : NORMAL;   // a line's other end
    float2 uv : TEXCOORD;     // a line's side and end
    float4 color : COLOR;
};

struct PIn {
    float4 at : SV_Position;
    float3 pos : POSITION;
    float3 normal : NORMAL;
    float2 uv : TEXCOORD;
    float4 color : COLOR;
};

static const float LINE_BIAS = 0.0006;

// The matrix of the records at `o`, by columns, times `v`.
float4 times(int o, float4 v) {
    return float4(rec(o), rec(o + 1), rec(o + 2), rec(o + 3)) * v.x
        + float4(rec(o + 4), rec(o + 5), rec(o + 6), rec(o + 7)) * v.y
        + float4(rec(o + 8), rec(o + 9), rec(o + 10), rec(o + 11)) * v.z
        + float4(rec(o + 12), rec(o + 13), rec(o + 14), rec(o + 15)) * v.w;
}

// scene.vert; Direct3D's depth range is applied last.
PIn vs(VIn i) {
    PIn o;
    int s = pcScene;
    int m = pcMesh;
    if (rec(m + 48) > 0.5) {
        o.pos = rec(s + 83) > 0.5 ? float3(0.0, 0.0, -1.0)
            : float3((i.pos.x + rec(s + 8)) / rec(s), (i.pos.y + rec(s + 9)) / rec(s + 5), -1.0);
        o.normal = float3(0.0, 0.0, 1.0);
        o.uv = float2(0.0, 0.0);
        o.color = float4(1.0, 1.0, 1.0, 1.0);
        o.at = float4(i.pos.x, i.pos.y, 1.0, 1.0);
        return o;
    }
    float4 view = times(m, float4(i.pos, 1.0));
    float4 clip = times(s, float4(view.xyz, 1.0));
    o.pos = view.xyz;
    o.color = i.color;
    if (rec(m + 39) < 0.5) {
        o.normal = times(m + 16, float4(i.normal, 0.0)).xyz;
        o.uv = i.uv;
    } else {
        o.normal = float3(0.0, 0.0, 1.0);
        o.uv = float2(0.0, 0.0);
        float4 ov = times(m, float4(i.normal, 1.0));
        float4 q = times(s, float4(ov.xyz, 1.0));
        float4 p = clip;
        float d0 = p.z + p.w;
        float d1 = q.z + q.w;
        if (d0 < 0.0 && d1 < 0.0) {
            clip = float4(0.0, 0.0, 2.0, 1.0);
        } else {
            if (d0 < 0.0) {
                p = lerp(p, q, d0 / (d0 - d1));
            }
            if (d1 < 0.0) {
                q = lerp(q, p, d1 / (d1 - d0));
            }
            float hw = rec(s + 84) / 2.0;
            float hh = rec(s + 85) / 2.0;
            float2 sd = (q.xy / q.w - p.xy / p.w) * float2(hw, hh);
            float len = length(sd);
            float2 n = len > 0.0 ? float2(-sd.y, sd.x) / len : float2(0.0, 1.0);
            float across = rec(m + 43) * rec(s + 86) / 2.0 * i.uv.x;
            clip = float4(p.x + n.x * across / hw * p.w, p.y + n.y * across / hh * p.w, p.z - LINE_BIAS * p.w, p.w);
        }
    }
    o.at = float4(clip.x, clip.y, (clip.z + clip.w) * 0.5, clip.w);
    return o;
}

// The drawn scene into the frame: each pixel the mean of its samples. The
// constants are the scene's corner in the frame and its samples per side.
cbuffer Box : register(b1) { int boxX; int boxY; int perSide; };
Texture2D<float4> drawn : register(t2);

float4 resolveVs(uint v : SV_VertexID) : SV_Position {
    return float4(v == 1u ? 3.0 : -1.0, v == 2u ? 3.0 : -1.0, 0.0, 1.0);
}

float4 resolvePs(float4 at : SV_Position) : SV_Target {
    int2 p = (int2(floor(at.xy)) - int2(boxX, boxY)) * perSide;
    if (perSide == 1) {
        return drawn.Load(int3(p, 0));
    }
    return (drawn.Load(int3(p, 0)) + drawn.Load(int3(p + int2(1, 0), 0))
        + drawn.Load(int3(p + int2(0, 1), 0)) + drawn.Load(int3(p + int2(1, 1), 0))) * 0.25;
}

static const float PI = 3.14159265358979;

float toLinear(float c) { return c <= 0.04045 ? c / 12.92 : pow((c + 0.055) / 1.055, 2.4); }
float toSrgb(float c) { return c <= 0.0031308 ? c * 12.92 : 1.055 * pow(c, 1.0 / 2.4) - 0.055; }

// The texel of the mesh's texture at uv, bilinear, repeated.
float4 texel(float2 uv, int m) {
    float at = rec(m + 44);
    int w = int(rec(m + 45));
    int h = int(rec(m + 46));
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
    float4 a = pictures.Load(int3(tx + x0, ty + y0, 0));
    float4 b = pictures.Load(int3(tx + x1, ty + y0, 0));
    float4 c = pictures.Load(int3(tx + x0, ty + y1, 0));
    float4 e = pictures.Load(int3(tx + x1, ty + y1, 0));
    float4 t = a * (1.0 - fx) * (1.0 - fy) + b * fx * (1.0 - fy) + c * (1.0 - fx) * fy + e * fx * fy;
    return float4(toLinear(t.r), toLinear(t.g), toLinear(t.b), t.a);
}

// The direction from `p` towards light `l` (its record), and how much of
// its light gets there.
float4 lightAt(int l, float3 p) {
    if (rec(l + 3) < 0.5) {
        return float4(rec(l), rec(l + 1), rec(l + 2), 1.0);
    }
    float3 dv = float3(rec(l), rec(l + 1), rec(l + 2)) - p;
    float dist2 = dot(dv, dv);
    float att = 1.0 / max(dist2, 1e-4);
    float range = rec(l + 7);
    if (range > 0.0) {
        float q = dist2 / (range * range);
        float w = clamp(1.0 - q * q, 0.0, 1.0);
        att *= w * w;
    }
    return float4(normalize(dv), att);
}

float3 rotated(int s, float3 v) {
    int r = s + 96;
    return normalize(float3(
        rec(r) * v.x + rec(r + 3) * v.y + rec(r + 6) * v.z,
        rec(r + 1) * v.x + rec(r + 4) * v.y + rec(r + 7) * v.z,
        rec(r + 2) * v.x + rec(r + 5) * v.y + rec(r + 8) * v.z));
}

float3 envDiffuse(int s, float3 n) {
    float basis[9] = {
        0.282095, 0.488603 * n.y, 0.488603 * n.z, 0.488603 * n.x,
        1.092548 * n.x * n.y, 1.092548 * n.y * n.z, 0.315392 * (3.0 * n.z * n.z - 1.0), 1.092548 * n.x * n.z, 0.546274 * (n.x * n.x - n.y * n.y)};
    float3 e = ((float3)0.0);
    for (int i = 0; i < 9; i++) {
        e += float3(rec(s + 112 + i * 3), rec(s + 113 + i * 3), rec(s + 114 + i * 3)) * basis[i];
    }
    return max(e, ((float3)0.0)) * (rec(s + 93) / PI);
}

float3 envLevel(int s, int level, float u, float v) {
    float at = rec(s + 89);
    int w = int(rec(s + 90));
    int count = max(int(rec(s + 92)), 1);
    int h = int(rec(s + 91)) / count;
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
    float3 a = pictures.Load(int3(tx + x0, ty + y0, 0)).rgb;
    float3 b = pictures.Load(int3(tx + x1, ty + y0, 0)).rgb;
    float3 c = pictures.Load(int3(tx + x0, ty + y1, 0)).rgb;
    float3 e = pictures.Load(int3(tx + x1, ty + y1, 0)).rgb;
    float3 t = a * (1.0 - fx) * (1.0 - fy) + b * fx * (1.0 - fy) + c * (1.0 - fx) * fy + e * fx * fy;
    return float3(toLinear(t.r), toLinear(t.g), toLinear(t.b));
}

float3 envSpecular(int s, float3 dir, float rough) {
    int n = max(int(rec(s + 92)), 1);
    float lod = clamp(rough, 0.0, 1.0) * float(n - 1);
    int l0 = min(int(floor(lod)), n - 1);
    int l1 = min(l0 + 1, n - 1);
    float t = lod - float(l0);
    float u = 0.5 + atan2(dir.x, -dir.z) / (2.0 * PI);
    float v = acos(clamp(dir.y, -1.0, 1.0)) / PI;
    return lerp(envLevel(s, l0, u, v), envLevel(s, l1, u, v), t) * rec(s + 93);
}

float2 envBrdf(float rough, float ndv) {
    float4 r = rough * float4(-1.0, -0.0275, -0.572, 0.022) + float4(1.0, 0.0425, 1.04, -0.04);
    float a004 = min(r.x * r.x, exp2(-9.28 * ndv)) * r.x + r.y;
    return float2(-1.04, 1.04) * a004 + r.zw;
}

float3 shade(int s, int m, float3 base, float3 n, float3 v, float3 p) {
    float3 emit = float3(rec(m + 40), rec(m + 41), rec(m + 42));
    float shading = rec(s + 81);
    if (rec(m + 39) > 0.5 || shading < 0.5) {
        return base + emit;
    }
    float ambient = rec(s + 80);
    bool env = rec(s + 88) > 0.5;
    int count = min(int(rec(s + 82)), 8);
    if (shading < 1.5) {
        float3 acc = env ? base * envDiffuse(s, rotated(s, n)) : base * ambient;
        for (int i = 0; i < count; i++) {
            int l = s + 16 + i * 8;
            float4 la = lightAt(l, p);
            float dd = dot(n, la.xyz);
            if (dd > 0.0) {
                acc += base * float3(rec(l + 4), rec(l + 5), rec(l + 6)) * (dd * la.w);
            }
        }
        return acc + emit;
    }
    float metallic = clamp(rec(m + 36), 0.0, 1.0);
    float rough = clamp(rec(m + 37), 0.04, 1.0);
    float3 f0 = ((float3)0.04) * (1.0 - metallic) + base * metallic;
    float a = rough * rough;
    float a2 = a * a;
    float k = (rough + 1.0) * (rough + 1.0) / 8.0;
    float ndv = max(dot(n, v), 1e-4);
    float3 acc = base * ((1.0 - metallic) * ambient) + f0 * (ambient * (0.3 + 0.7 * metallic));
    if (env) {
        float3 r = n * (2.0 * dot(n, v)) - v;
        float2 ab = envBrdf(rough, ndv);
        float3 spec = envSpecular(s, rotated(s, r), rough) * (f0 * ab.x + ((float3)ab.y));
        acc = base * (1.0 - metallic) * envDiffuse(s, rotated(s, n)) + spec;
    }
    for (int i = 0; i < count; i++) {
        int l = s + 16 + i * 8;
        float4 la = lightAt(l, p);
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
        float3 f = f0 + (((float3)1.0) - f0) * fw;
        float3 spec = f * (dist * g / (4.0 * ndv * ndl + 1e-4));
        float3 kd = (((float3)1.0) - f) * (1.0 - metallic);
        acc += (kd * base + spec * PI) * float3(rec(l + 4), rec(l + 5), rec(l + 6)) * (ndl * la.w);
    }
    return acc + emit;
}

float4 ps(PIn in_, bool front : SV_IsFrontFace) : SV_Target {
    int s = pcScene;
    int m = pcMesh;
    if (rec(m + 48) > 0.5) {
        float3 e = clamp(envSpecular(s, rotated(s, normalize(in_.pos)), 0.0), 0.0, 1.0);
        return float4(toSrgb(e.r), toSrgb(e.g), toSrgb(e.b), 1.0);
    }
    bool lines = rec(m + 39) > 0.5;
    if (rec(s + 87) > 0.5 && !front && !lines) {
        discard;
    }
    float3 base = in_.color.rgb;
    float alpha = in_.color.a;
    if (rec(m + 47) > 0.5 && !lines) {
        float4 t = texel(in_.uv, m);
        base *= t.rgb;
        alpha *= t.a;
    }
    float3 view = rec(s + 83) > 0.5 ? float3(0.0, 0.0, 1.0) : normalize(-in_.pos);
    float3 n = float3(0.0, 0.0, 1.0);
    if (!lines) {
        if (rec(m + 38) < 0.5) {
            float3 f = normalize(cross(ddx(in_.pos), ddy(in_.pos)));
            n = dot(f, view) < 0.0 ? -f : f;
        } else {
            float3 sm = normalize(in_.normal);
            n = front ? sm : -sm;
        }
    }
    float3 seen = clamp(shade(s, m, base, n, view, in_.pos), 0.0, 1.0);
    float a = alpha > 0.999999 ? 1.0 : clamp(alpha, 0.0, 1.0);
    return float4(toSrgb(seen.r), toSrgb(seen.g), toSrgb(seen.b), a);
}
