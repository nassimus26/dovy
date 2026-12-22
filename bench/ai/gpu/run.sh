#!/bin/sh
# Copyright (c) 2026 Nassim MOUALEK
# SPDX-License-Identifier: MIT OR Apache-2.0
#
# Training steps on this machine's GPU, Dovy beside PyTorch: one table, in
# milliseconds. From anywhere, on a Mac with Apple silicon or a machine with
# an NVIDIA or AMD GPU:
#
#     sh bench/ai/gpu/run.sh              # the models of the AI suite
#     sh bench/ai/gpu/run.sh --large      # and the larger ones
#
# DOVY names the `dovy` command (built with cargo when it is not set and
# not there), PYTHON the Python with torch (its lines are left out without
# one). train.dovy says what else can be chosen.
set -eu
root=$(cd "$(dirname "$0")/../../.." && pwd)
if [ "${1:-}" = "--large" ]; then
    export BENCH_MODELS="${BENCH_MODELS:-mlp,cnn,lm,mlp-large,lm-large}"
    # The CPU takes seconds for a step of the larger models.
    export BENCH_DEVICES="${BENCH_DEVICES:-best}"
fi
dovy=${DOVY:-$root/target/release/dovy}
if [ ! -x "$dovy" ]; then
    (cd "$root" && cargo build --release -p dovy_cli)
fi
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
"$dovy" build --release --cpu native "$root/bench/ai/gpu/train.dovy" -o "$work/train" >&2
"$work/train" >"$work/results"
if [ -n "${PYTHON:-}" ]; then
    python=$PYTHON
elif [ -x /opt/torchenv/bin/python ]; then
    python=/opt/torchenv/bin/python
else
    python=python3
fi
if "$python" -c 'import torch' 2>/dev/null; then
    "$python" "$root/bench/ai/gpu/train.py" >>"$work/results"
else
    echo "no torch for $python: PyTorch's lines are left out (set PYTHON)" >&2
fi
uname -srm
# The lines of a model together, in the order the models came.
awk -F'\t' '
    NR == 1 { printf "%-10s %-44s %14s %10s %9s\n", $1, $2, $3, $4, $5; next }
    !($1 in seen) { seen[$1] = 1; order[++n] = $1 }
    { lines[$1] = lines[$1] sprintf("%-10s %-44s %14.2f %10.3f %9.4f\n", $1, $2, $3, $4, $5) }
    END { for (i = 1; i <= n; i++) printf "%s", lines[order[i]] }
' "$work/results"
