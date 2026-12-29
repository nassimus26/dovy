#!/usr/bin/env python3
# Copyright (c) 2026 Nassim MOUALEK
# SPDX-License-Identifier: MIT OR Apache-2.0
"""Writes the scene shaders of the other back ends from scene.frag, so all
decide every pixel the same way: ui/metal/shaders/scene.metal and
ui/d3d12/shaders/scene.hlsl. Run it after changing scene.frag. Each begins
with a part of its own (`scene.metal.in`, `scene.hlsl.in`): the bindings,
scene.vert and the copy into the frame, written by hand; change those with
scene.vert."""
import os
import re

HERE = os.path.dirname(os.path.abspath(__file__))
UI = os.path.join(HERE, "..", "..")
FUNCTIONS = ["texel", "lightAt", "rotated", "envDiffuse", "envLevel", "envSpecular", "shade"]


def common(frag):
    """The functions and the main body, in words both languages share."""
    s = frag[frag.index("const float PI"):]
    for n in "234":
        s = re.sub(rf"\bivec{n}\b", f"int{n}", s)
        s = re.sub(rf"\bvec{n}\b", f"float{n}", s)
    s = re.sub(r"\batan\(", "atan2(", s)
    s = re.sub(r"\blit\b", "seen", s)
    s = re.sub(r"\bmetal\b", "metallic", s)
    s = s.replace("float[9](", "{", 1).replace("(n.x * n.x - n.y * n.y));", "(n.x * n.x - n.y * n.y)};", 1)
    functions, main = s.split("void main() {", 1)
    main = re.sub(r"outColor = ([^;]+);\n(\s*)return;", r"return \1;", main)
    main = re.sub(r"outColor = ([^;]+);", r"return \1;", main)
    main = main.replace("pc.scene", "SCENE").replace("pc.mesh", "MESH").replace("!gl_FrontFacing", "!front").replace("gl_FrontFacing", "front")
    main = re.sub(r"\bvPos\b", "in_.pos", main)
    main = re.sub(r"\bvNormal\b", "in_.normal", main)
    main = re.sub(r"\bvUv\b", "in_.uv", main)
    main = re.sub(r"\bvColor\b", "in_.color", main)
    return functions, main


def checked(s, what):
    for left in ["gl_", "texelFetch", "outColor", "vec2", "vec3", "vec4", "dFd", "uniform"]:
        assert left not in s, f"scene.frag uses {left}, which port_scene.py does not translate for {what}"
    return s


def hlsl(frag):
    functions, main = common(frag)
    s = functions + "float4 ps(PIn in_, bool front : SV_IsFrontFace) : SV_Target {" + main
    s = s.replace("const float PI", "static const float PI")
    s = re.sub(r"\bd\[([^\]]+)\]", r"rec(\1)", s)
    s = re.sub(r"texelFetch\(pictures, int2\((.+?)\), 0\)", r"pictures.Load(int3(\1, 0))", s)
    s = re.sub(r"\bfloat([234])\(([\w.]+)\)", r"((float\1)\2)", s)
    s = re.sub(r"\bmix\(", "lerp(", s)
    s = s.replace("dFdx(", "ddx(").replace("dFdy(", "ddy(").replace("SCENE", "pcScene").replace("MESH", "pcMesh")
    return checked(s, "HLSL")


def msl(frag):
    functions, main = common(frag)
    # A function reads the records and the pictures through its arguments.
    for f in FUNCTIONS:
        functions = re.sub(rf"\n(float\d) {f}\(", rf"\nstatic \1 {f}(RECORDS, ", functions)
        functions = re.sub(rf"(?<!\dD )(?<![\w]){f}\((?!RECORDS)", f"{f}(d, pictures, ", functions)
        main = re.sub(rf"\b{f}\(", f"{f}(d, pictures, ", main)
    functions = functions.replace("RECORDS", "const device float* d, texture2d<float, access::read> pictures")
    functions = functions.replace("\nfloat", "\nstatic float").replace("const float PI", "constant float PI")
    s = (
        functions
        + "fragment float4 scene_fragment(SceneOut in_ [[stage_in]],\n"
        + "                               bool front [[front_facing]],\n"
        + "                               const device float* d [[buffer(0)]],\n"
        + "                               constant int2& pc [[buffer(1)]],\n"
        + "                               texture2d<float, access::read> pictures [[texture(0)]]) {"
        + main
    )
    s = re.sub(r"texelFetch\(pictures, int2\((.+?)\), 0\)", r"pictures.read(uint2(\1))", s)
    s = s.replace("dFdx(", "dfdx(").replace("dFdy(", "dfdy(").replace("discard;", "discard_fragment();")
    s = s.replace("SCENE", "pc.x").replace("MESH", "pc.y")
    return checked(s, "Metal")


def written():
    frag = open(os.path.join(HERE, "scene.frag")).read()
    out = {}
    for at, name, port in [("metal", "scene.metal", msl), ("d3d12", "scene.hlsl", hlsl)]:
        folder = os.path.join(UI, at, "shaders")
        out[os.path.join(folder, name)] = open(os.path.join(folder, name + ".in")).read() + port(frag)
    return out


if __name__ == "__main__":
    for path, text in written().items():
        open(path, "w").write(text)
