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
    export BENCH_MODELS="${BENCH_MODELS:-mlp,cnn,gru,lm,mlp-large,lm-large}"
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
# First whether the kernels compute the same here as on the CPU: a wrong or
# refused kernel says so before any time is believed.
for check in gpu_tensor ml_device ml_device_layers ml_device_parts; do
    "$dovy" build "$root/tests/conformance/run/$check.dovy" -o "$work/$check" >&2
    if DOVY_TEST_DEVICE=best "$work/$check" >"$work/$check.out" 2>"$work/$check.err" &&
        cmp -s "$work/$check.out" "$root/tests/conformance/run/$check.out"; then
        echo "check $check: the device computes what the CPU does" >&2
    else
        echo "check $check: FAILED on this device:" >&2
        diff "$root/tests/conformance/run/$check.out" "$work/$check.out" >&2 || true
    fi
    cat "$work/$check.err" >&2
done
# A model that does not run says why and leaves the others to.
"$work/train" >"$work/results" || echo "train.dovy stopped early" >&2
if [ -n "${PYTHON:-}" ]; then
    python=$PYTHON
elif [ -x /opt/torchenv/bin/python ]; then
    python=/opt/torchenv/bin/python
else
    python=python3
fi
if "$python" -c 'import torch' 2>/dev/null; then
    "$python" "$root/bench/ai/gpu/train.py" >>"$work/results" || echo "train.py stopped early" >&2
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
