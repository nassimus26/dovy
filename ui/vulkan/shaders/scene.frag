#version 450
// A 3D scene's pixels (`Op.Scene`): the same steps as `SceneFrame.triangle`
// and `sceneShade` in ui/core/src/scene.dovy. Shading in linear light,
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

vec3 shade(int s, int m, vec3 base, vec3 n, vec3 v) {
    vec3 emit = vec3(d[m + 40], d[m + 41], d[m + 42]);
    float shading = d[s + 81];
    if (d[m + 39] > 0.5 || shading < 0.5) {
        return base + emit;
    }
    float ambient = d[s + 80];
    int count = min(int(d[s + 82]), 8);
    if (shading < 1.5) {
        vec3 acc = base * ambient;
        for (int i = 0; i < count; i++) {
            int l = s + 16 + i * 8;
            vec3 ld = vec3(d[l], d[l + 1], d[l + 2]);
            float dd = dot(n, ld);
            if (dd > 0.0) {
                acc += base * vec3(d[l + 4], d[l + 5], d[l + 6]) * dd;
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
    for (int i = 0; i < count; i++) {
        int l = s + 16 + i * 8;
        vec3 ld = vec3(d[l], d[l + 1], d[l + 2]);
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
        acc += (kd * base + spec * PI) * vec3(d[l + 4], d[l + 5], d[l + 6]) * ndl;
    }
    return acc + emit;
}

void main() {
    int s = pc.scene;
    int m = pc.mesh;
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
    vec3 lit = clamp(shade(s, m, base, n, view), 0.0, 1.0);
    float a = alpha > 0.999999 ? 1.0 : clamp(alpha, 0.0, 1.0);
    outColor = vec4(toSrgb(lit.r), toSrgb(lit.g), toSrgb(lit.b), a);
}
