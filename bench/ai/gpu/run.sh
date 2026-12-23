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
#     sh bench/ai/gpu/run.sh --products   # single matrix products only, a
#                                         # minute or two after the build:
#                                         # what each ran on, and why
#
#     sh bench/ai/gpu/run.sh --profile    # on Metal, what each kernel of a
#                                         # step costs, a minute or so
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
if [ -n "${PYTHON:-}" ]; then
    python=$PYTHON
elif [ -x /opt/torchenv/bin/python ]; then
    python=/opt/torchenv/bin/python
else
    python=python3
fi
# Products of matrices alone, with everything on, then on Metal with every
# product on MPS, then with each of the faster ways turned off.
if [ "${1:-}" = "--products" ]; then
    "$dovy" build --release --cpu native "$root/bench/ai/gpu/products.dovy" -o "$work/products" >&2
    uname -srm
    if [ "$(uname -s)" = Darwin ]; then
        echo "macOS $(sw_vers -productVersion), $(sysctl -n machdep.cpu.brand_string)"
    fi
    one() {
        said=$1
        shift
        env "$@" "$work/products" 2>"$work/said" | sed "s/$/@$said/" >>"$work/results" || true
        echo "$said: $(cat "$work/said")"
    }
    one "as shipped" BENCH_CPU=1
    if [ "$(uname -s)" = Darwin ] || [ -n "${DOVY_METAL_LIBRARY:-}" ]; then
        one "MPS always" DOVY_METAL_MPS_WORK=1
        one "no MPS" DOVY_METAL_MPS=0
        one "no MPS, no matrix units" DOVY_METAL_MPS=0 DOVY_METAL_SIMD=0
    fi
    if "$python" -c 'import torch' 2>/dev/null; then
        "$python" -c 'import torch; print("torch", torch.__version__)'
        "$python" "$root/bench/ai/gpu/products.py" | sed 's/$/@/' >>"$work/results" || echo "products.py stopped early" >&2
    else
        echo "no torch for $python: PyTorch's lines are left out (set PYTHON)"
    fi
    echo "GMAC/s"
    tr '@' '\t' <"$work/results" | awk -F'\t' '
        function f(x) { return x == "" || x + 0 == 0 ? "-" : sprintf("%.1f", x) }
        BEGIN { printf "%-16s %-26s %-13s %9s %9s %9s  %s\n", "m x k x n", "on", "path", "kernel", "waited", "moved", "with" }
        !($1 in seen) { seen[$1] = 1; order[++n] = $1 }
        # The CPU has one figure, waited for.
        NF == 5 { $7 = $5; $5 = $4; $4 = ""; $6 = "" }
        { lines[$1] = lines[$1] sprintf("%-16s %-26s %-13s %9s %9s %9s  %s\n", $1, $2, $3, f($4), f($5), f($6), $7) }
        END { for (i = 1; i <= n; i++) printf "%s", lines[order[i]] }
    '
    exit 0
fi
"$dovy" build --release --cpu native "$root/bench/ai/gpu/train.dovy" -o "$work/train" >&2
# Each launch timed alone, then the steps as they are, whose launches go to
# the GPU together.
if [ "${1:-}" = "--profile" ]; then
    export BENCH_DEVICES="${BENCH_DEVICES:-best}" BENCH_RUNS="${BENCH_RUNS:-2}" BENCH_STEPS="${BENCH_STEPS:-10}"
    for how in 1 batches; do
        echo "DOVY_METAL_PROFILE=$how"
        DOVY_METAL_PROFILE=$how "$work/train" 2>&1
    done
    echo "without a profile"
    "$work/train" 2>&1
    exit 0
fi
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
