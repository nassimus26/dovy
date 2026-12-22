#!/bin/sh
# Compiles the shaders to the SPIR-V the package embeds (glslang-tools).
set -e
cd "$(dirname "$0")"
glslangValidator -V ui.vert -o ui.vert.spv
glslangValidator -V ui.frag -o ui.frag.spv
