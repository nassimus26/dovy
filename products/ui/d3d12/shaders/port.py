#!/usr/bin/env python3
# Copyright (c) 2026 Nassim MOUALEK
# SPDX-License-Identifier: MIT OR Apache-2.0
"""Writes ui.hlsl from the Vulkan fragment shader (products/ui/vulkan/shaders/ui.frag),
so the two decide every pixel the same way: run it after changing ui.frag.
The vertex shader and the bindings are this file's own (HEAD below): Wine's
HLSL compiler (vkd3d) reads no buffers and no constant arrays, so the lines
are a float texture and the corners come from the vertex's index."""
import os

HERE = os.path.dirname(os.path.abspath(__file__))
FRAG = os.path.join(HERE, "..", "..", "vulkan", "shaders", "ui.frag")

HEAD = open(os.path.join(HERE, "head.hlsl.in")).read()

TYPES = [("uvec4", "uint4"), ("uvec2", "uint2"), ("ivec2", "int2"), ("vec4", "float4"), ("vec2", "float2"), ("mod(", "fmod(")]


def types(s):
    for a, b in TYPES:
        s = s.replace(a, b)
    return s


def port(frag):
    doc = frag[frag.index("// The coverage of each pixel"):frag.index("#version 450")]
    body = types(frag[frag.index("// The integral of clamp"):frag.index("void main() {")])
    body = body.replace("float4 l = lines[i];", "float4 l = lines.Load(int3(i % 4096, i / 4096, 0));")
    body = body.replace("uint4(floor(texelFetch(pictures, at, 0) * 255.0 + 0.5))", "uint4(floor(pictures.Load(int3(at, 0)) * 255.0 + 0.5))")
    main = types(frag[frag.index("void main() {"):])
    main = main.replace("void main() {", "float4 ps(PIn pin) : SV_Target {\n    float4 vColor = pin.color;\n    float4 vRect = pin.rect;\n    float4 vParams = pin.params;", 1)
    main = main.replace("int2(floor(gl_FragCoord.xy))", "int2(floor(pin.pos.xy))")
    main = main.replace("floor(gl_FragCoord.x), floor(gl_FragCoord.y)", "floor(pin.pos.x), floor(pin.pos.y)")
    main = main.replace("texelFetch(atlas, int2(vRect.zw) + p - int2(vRect.xy), 0).r", "atlas.Load(int3(int2(vRect.zw) + p - int2(vRect.xy), 0))")
    main = main.replace("outColor = float4(c) / 255.0;\n        return;", "return float4(c) / 255.0;")
    main = main.replace("outColor = float4(vColor.rgb, 1.0 - through);\n        return;", "return float4(vColor.rgb, 1.0 - through);")
    main = main.replace("outColor = float4(vColor.rgb, a);", "return float4(vColor.rgb, a);")
    out = HEAD + doc + "\n" + body + main
    for left in ["gl_", "texelFetch", "outColor", "uvec", "ivec"]:
        assert left not in out, f"ui.frag uses {left}, which port.py does not translate yet"
    return out


if __name__ == "__main__":
    open(os.path.join(HERE, "ui.hlsl"), "w").write(port(open(FRAG).read()))
