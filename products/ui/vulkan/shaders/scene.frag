#version 450
// A 3D scene's pixels (`Op.Scene`): the same steps as `SceneFrame.triangle`
// and `sceneShade` in products/ui/core/src/scene.dovy. Shading in linear light,
// written encoded to sRGB.

layout(location = 0) in vec3 vPos;
layout(location = 1) in vec3 vNormal;
layout(location = 2) in vec2 vUv;
layout(location = 3) in vec4 vColor;

layout(std430, set = 0, binding = 0) readonly buffer Data { float d[]; };
// The pictures' texture, which holds the meshes' textures, read texel by
// texel.
layout(set = 0, binding = 1) uniform sampler2D pictures;
layout(push_constant) uniform Push { int scene; int mesh; } pc;

layout(location = 0) out vec4 outColor;

const float PI = 3.14159265358979;

float toLinear(float c) { return c <= 0.04045 ? c / 12.92 : pow((c + 0.055) / 1.055, 2.4); }
float toSrgb(float c) { return c <= 0.0031308 ? c * 12.92 : 1.055 * pow(c, 1.0 / 2.4) - 0.055; }

// The texel of the mesh's texture at uv, bilinear, repeated.
vec4 texel(vec2 uv, int m) {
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
    vec4 a = texelFetch(pictures, ivec2(tx + x0, ty + y0), 0);
    vec4 b = texelFetch(pictures, ivec2(tx + x1, ty + y0), 0);
    vec4 c = texelFetch(pictures, ivec2(tx + x0, ty + y1), 0);
    vec4 e = texelFetch(pictures, ivec2(tx + x1, ty + y1), 0);
    vec4 t = a * (1.0 - fx) * (1.0 - fy) + b * fx * (1.0 - fy) + c * (1.0 - fx) * fy + e * fx * fy;
    return vec4(toLinear(t.r), toLinear(t.g), toLinear(t.b), t.a);
}

// The direction from `p` towards light `l` (its record), and how much of
// its light gets there.
vec4 lightAt(int l, vec3 p) {
    if (d[l + 3] < 0.5) {
        return vec4(d[l], d[l + 1], d[l + 2], 1.0);
    }
    vec3 dv = vec3(d[l], d[l + 1], d[l + 2]) - p;
    float dist2 = dot(dv, dv);
    float att = 1.0 / max(dist2, 1e-4);
    float range = d[l + 7];
    if (range > 0.0) {
        float q = dist2 / (range * range);
        float w = clamp(1.0 - q * q, 0.0, 1.0);
        att *= w * w;
    }
    return vec4(normalize(dv), att);
}

vec3 rotated(int s, vec3 v) {
    int r = s + 96;
    return normalize(vec3(
        d[r] * v.x + d[r + 3] * v.y + d[r + 6] * v.z,
        d[r + 1] * v.x + d[r + 4] * v.y + d[r + 7] * v.z,
        d[r + 2] * v.x + d[r + 5] * v.y + d[r + 8] * v.z));
}

vec3 envDiffuse(int s, vec3 n) {
    float basis[9] = float[9](
        0.282095, 0.488603 * n.y, 0.488603 * n.z, 0.488603 * n.x,
        1.092548 * n.x * n.y, 1.092548 * n.y * n.z, 0.315392 * (3.0 * n.z * n.z - 1.0), 1.092548 * n.x * n.z, 0.546274 * (n.x * n.x - n.y * n.y));
    vec3 e = vec3(0.0);
    for (int i = 0; i < 9; i++) {
        e += vec3(d[s + 112 + i * 3], d[s + 113 + i * 3], d[s + 114 + i * 3]) * basis[i];
    }
    return max(e, vec3(0.0)) * (d[s + 93] / PI);
}

vec3 envLevel(int s, int level, float u, float v) {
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
    vec3 a = texelFetch(pictures, ivec2(tx + x0, ty + y0), 0).rgb;
    vec3 b = texelFetch(pictures, ivec2(tx + x1, ty + y0), 0).rgb;
    vec3 c = texelFetch(pictures, ivec2(tx + x0, ty + y1), 0).rgb;
    vec3 e = texelFetch(pictures, ivec2(tx + x1, ty + y1), 0).rgb;
    vec3 t = a * (1.0 - fx) * (1.0 - fy) + b * fx * (1.0 - fy) + c * (1.0 - fx) * fy + e * fx * fy;
    return vec3(toLinear(t.r), toLinear(t.g), toLinear(t.b));
}

vec3 envSpecular(int s, vec3 dir, float rough) {
    int n = max(int(d[s + 92]), 1);
    float lod = clamp(rough, 0.0, 1.0) * float(n - 1);
    int l0 = min(int(floor(lod)), n - 1);
    int l1 = min(l0 + 1, n - 1);
    float t = lod - float(l0);
    float u = 0.5 + atan(dir.x, -dir.z) / (2.0 * PI);
    float v = acos(clamp(dir.y, -1.0, 1.0)) / PI;
    return mix(envLevel(s, l0, u, v), envLevel(s, l1, u, v), t) * d[s + 93];
}

vec2 envBrdf(float rough, float ndv) {
    vec4 r = rough * vec4(-1.0, -0.0275, -0.572, 0.022) + vec4(1.0, 0.0425, 1.04, -0.04);
    float a004 = min(r.x * r.x, exp2(-9.28 * ndv)) * r.x + r.y;
    return vec2(-1.04, 1.04) * a004 + r.zw;
}

vec3 shade(int s, int m, vec3 base, vec3 n, vec3 v, vec3 p) {
    vec3 emit = vec3(d[m + 40], d[m + 41], d[m + 42]);
    float shading = d[s + 81];
    if (d[m + 39] > 0.5 || shading < 0.5) {
        return base + emit;
    }
    float ambient = d[s + 80];
    bool env = d[s + 88] > 0.5;
    int count = min(int(d[s + 82]), 8);
    if (shading < 1.5) {
        vec3 acc = env ? base * envDiffuse(s, rotated(s, n)) : base * ambient;
        for (int i = 0; i < count; i++) {
            int l = s + 16 + i * 8;
            vec4 la = lightAt(l, p);
            float dd = dot(n, la.xyz);
            if (dd > 0.0) {
                acc += base * vec3(d[l + 4], d[l + 5], d[l + 6]) * (dd * la.w);
            }
        }
        return acc + emit;
    }
    float metal = clamp(d[m + 36], 0.0, 1.0);
    float rough = clamp(d[m + 37], 0.04, 1.0);
    vec3 f0 = vec3(0.04) * (1.0 - metal) + base * metal;
    float a = rough * rough;
    float a2 = a * a;
    float k = (rough + 1.0) * (rough + 1.0) / 8.0;
    float ndv = max(dot(n, v), 1e-4);
    vec3 acc = base * ((1.0 - metal) * ambient) + f0 * (ambient * (0.3 + 0.7 * metal));
    if (env) {
        vec3 r = n * (2.0 * dot(n, v)) - v;
        vec2 ab = envBrdf(rough, ndv);
        vec3 spec = envSpecular(s, rotated(s, r), rough) * (f0 * ab.x + vec3(ab.y));
        acc = base * (1.0 - metal) * envDiffuse(s, rotated(s, n)) + spec;
    }
    for (int i = 0; i < count; i++) {
        int l = s + 16 + i * 8;
        vec4 la = lightAt(l, p);
        vec3 ld = la.xyz;
        float ndl = dot(n, ld);
        if (ndl <= 0.0) {
            continue;
        }
        vec3 h = normalize(ld + v);
        float ndh = max(dot(n, h), 0.0);
        float vdh = max(dot(v, h), 0.0);
        float dd = ndh * ndh * (a2 - 1.0) + 1.0;
        float dist = a2 / (PI * dd * dd);
        float g = (ndv / (ndv * (1.0 - k) + k)) * (ndl / (ndl * (1.0 - k) + k));
        float fw = pow(1.0 - vdh, 5.0);
        vec3 f = f0 + (vec3(1.0) - f0) * fw;
        vec3 spec = f * (dist * g / (4.0 * ndv * ndl + 1e-4));
        vec3 kd = (vec3(1.0) - f) * (1.0 - metal);
        acc += (kd * base + spec * PI) * vec3(d[l + 4], d[l + 5], d[l + 6]) * (ndl * la.w);
    }
    return acc + emit;
}

void main() {
    int s = pc.scene;
    int m = pc.mesh;
    if (d[m + 48] > 0.5) {
        vec3 e = clamp(envSpecular(s, rotated(s, normalize(vPos)), 0.0), 0.0, 1.0);
        outColor = vec4(toSrgb(e.r), toSrgb(e.g), toSrgb(e.b), 1.0);
        return;
    }
    bool lines = d[m + 39] > 0.5;
    if (d[s + 87] > 0.5 && !gl_FrontFacing && !lines) {
        discard;
    }
    vec3 base = vColor.rgb;
    float alpha = vColor.a;
    if (d[m + 47] > 0.5 && !lines) {
        vec4 t = texel(vUv, m);
        base *= t.rgb;
        alpha *= t.a;
    }
    vec3 view = d[s + 83] > 0.5 ? vec3(0.0, 0.0, 1.0) : normalize(-vPos);
    vec3 n = vec3(0.0, 0.0, 1.0);
    if (!lines) {
        if (d[m + 38] < 0.5) {
            vec3 f = normalize(cross(dFdx(vPos), dFdy(vPos)));
            n = dot(f, view) < 0.0 ? -f : f;
        } else {
            vec3 sm = normalize(vNormal);
            n = gl_FrontFacing ? sm : -sm;
        }
    }
    vec3 lit = clamp(shade(s, m, base, n, view, vPos), 0.0, 1.0);
    float a = alpha > 0.999999 ? 1.0 : clamp(alpha, 0.0, 1.0);
    outColor = vec4(toSrgb(lit.r), toSrgb(lit.g), toSrgb(lit.b), a);
}
