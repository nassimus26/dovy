#version 450
// A 3D scene's vertices (`Op.Scene`): the same steps as `sceneVertex` in
// products/ui/core/src/scene.dovy, whose reference rasterizer this pipeline
// mirrors. Matrices by columns, OpenGL's clip space; Vulkan's depth range
// and y direction are applied last.

layout(location = 0) in vec3 inPos;
layout(location = 1) in vec3 inNormal;   // a line's other end
layout(location = 2) in vec2 inUv;       // a line's side and end
layout(location = 3) in vec4 inColor;

// The frame's scene records (160 floats a scene, then 64 a mesh).
layout(std430, set = 0, binding = 0) readonly buffer Data { float d[]; };
layout(push_constant) uniform Push { int scene; int mesh; } pc;

layout(location = 0) out vec3 vPos;
layout(location = 1) out vec3 vNormal;
layout(location = 2) out vec2 vUv;
layout(location = 3) out vec4 vColor;

const float LINE_BIAS = 0.0006;

mat4 mat(int o) {
    return mat4(d[o], d[o + 1], d[o + 2], d[o + 3], d[o + 4], d[o + 5], d[o + 6], d[o + 7],
                d[o + 8], d[o + 9], d[o + 10], d[o + 11], d[o + 12], d[o + 13], d[o + 14], d[o + 15]);
}

void main() {
    int s = pc.scene;
    int m = pc.mesh;
    if (d[m + 48] > 0.5) {
        // The environment behind everything: a triangle over the whole
        // target at the far plane, carrying each point's view direction
        // (straight ahead when orthographic, else through the frustum).
        mat4 p0 = mat(s);
        vPos = d[s + 83] > 0.5 ? vec3(0.0, 0.0, -1.0)
            : vec3((inPos.x + p0[2][0]) / p0[0][0], (inPos.y + p0[2][1]) / p0[1][1], -1.0);
        vNormal = vec3(0.0, 0.0, 1.0);
        vUv = vec2(0.0);
        vColor = vec4(1.0);
        gl_Position = vec4(inPos.x, -inPos.y, 1.0, 1.0);
        return;
    }
    mat4 proj = mat(s);
    mat4 mv = mat(m);
    bool lines = d[m + 39] > 0.5;
    vec4 view = mv * vec4(inPos, 1.0);
    vec4 clip = proj * vec4(view.xyz, 1.0);
    vPos = view.xyz;
    vColor = inColor;
    if (!lines) {
        vNormal = (mat(m + 16) * vec4(inNormal, 0.0)).xyz;
        vUv = inUv;
    } else {
        vNormal = vec3(0.0, 0.0, 1.0);
        vUv = vec2(0.0);
        vec4 ov = mv * vec4(inNormal, 1.0);
        vec4 q = proj * vec4(ov.xyz, 1.0);
        vec4 p = clip;
        float d0 = p.z + p.w;
        float d1 = q.z + q.w;
        if (d0 < 0.0 && d1 < 0.0) {
            clip = vec4(0.0, 0.0, 2.0, 1.0);
        } else {
            if (d0 < 0.0) {
                p = mix(p, q, d0 / (d0 - d1));
            }
            if (d1 < 0.0) {
                q = mix(q, p, d1 / (d1 - d0));
            }
            float hw = d[s + 84] / 2.0;
            float hh = d[s + 85] / 2.0;
            vec2 sd = (q.xy / q.w - p.xy / p.w) * vec2(hw, hh);
            float len = length(sd);
            vec2 n = len > 0.0 ? vec2(-sd.y, sd.x) / len : vec2(0.0, 1.0);
            float half_ = d[m + 43] * d[s + 86] / 2.0 * inUv.x;
            clip = vec4(p.x + n.x * half_ / hw * p.w, p.y + n.y * half_ / hh * p.w, p.z - LINE_BIAS * p.w, p.w);
        }
    }
    gl_Position = vec4(clip.x, -clip.y, (clip.z + clip.w) * 0.5, clip.w);
}
