#!/bin/sh
# Copyright (c) 2026 Nassim MOUALEK
# SPDX-License-Identifier: MIT OR Apache-2.0
# Matrix products, Dovy against PyTorch, on one thread and on every core.
#   bench/ai/matmul/run.sh [/opt/torchenv/bin/python]
set -e
here=$(dirname "$0")
py=${1:-/opt/torchenv/bin/python}
out=${TMPDIR:-/tmp}/dovy-matmul
mkdir -p "$out"
target/release/dovy build --release --cpu native "$here/matmul.dovy" -o "$out/matmul" >/dev/null
DOVY_THREADS=1 "$out/matmul" > "$out/d1"
"$out/matmul" > "$out/dn"
AI_THREADS=1 "$py" "$here/matmul.py" > "$out/t1"
AI_THREADS=$(nproc) "$py" "$here/matmul.py" > "$out/tn"
echo "| Shape (m x k x n) | Product | Dovy, 1 thread | PyTorch, 1 thread | Dovy, all cores | PyTorch, all cores |"
echo "|---|---|---|---|---|---|"
paste "$out/d1" "$out/t1" "$out/dn" "$out/tn" | awk '{printf "| %s | %s | %.1f | %.1f | %.1f | %.1f |\n", $1, $2, $3, $9, $15, $21}'
