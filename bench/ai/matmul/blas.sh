#!/bin/sh
# Copyright (c) 2026 Nassim MOUALEK
# SPDX-License-Identifier: MIT OR Apache-2.0
#
# Dovy's kernels, the system's CBLAS library and PyTorch on the products of
# a transformer's step (blas.dovy), side by side:
#
#   sh bench/ai/matmul/blas.sh [the dovy command] [a Python that has torch]
#
# DOVY_BLAS names the library (`accelerate` unless set). On a Mac the
# kernels also run on the performance cores' number of threads, and on one:
# whether the efficiency cores slow the others down.
set -e
here=$(cd "$(dirname "$0")" && pwd)
dovy=${1:-dovy}
python=$2
out=$(mktemp -d)
"$dovy" build --release --cpu native "$here/blas.dovy" -o "$out/blas" >/dev/null
library=${DOVY_BLAS:-accelerate}
cores=$(sysctl -n hw.ncpu 2>/dev/null || nproc)
fast=$(sysctl -n hw.perflevel0.physicalcpu 2>/dev/null || echo "$cores")
echo "processor: $(sysctl -n machdep.cpu.brand_string 2>/dev/null || uname -m), $cores cores, $fast of them performance cores"
runs="kernels-$cores"
DOVY_BLAS=off "$out/blas" >"$out/kernels-$cores"
if [ "$fast" != "$cores" ]; then
    DOVY_BLAS=off DOVY_THREADS=$fast "$out/blas" >"$out/kernels-$fast"
    runs="$runs kernels-$fast"
fi
DOVY_BLAS=off DOVY_THREADS=1 "$out/blas" >"$out/kernels-1"
DOVY_BLAS=$library "$out/blas" >"$out/library"
runs="$runs kernels-1 library"
if [ -n "$python" ]; then
    "$python" "$here/blas.py" >"$out/torch"
    runs="$runs torch"
fi
grep -q "^# library" "$out/library" || echo "the library was NOT used: its column shows Dovy's kernels"
echo "Each cell: best GMAC/s / median GMAC/s / cores busy"
cd "$out"
awk 'BEGIN { for (i = 1; i < ARGC; i++) { n = split(ARGV[i], p, "/"); head = head sprintf(" %21s", p[n]) } printf "%-24s%s\n", "product", head }
     /^#/ { next }
     { key = $1 " " $2; if (!(key in seen)) { seen[key] = 1; order[++count] = key }; row[key] = row[key] sprintf(" %21s", $3 " / " $4 " / " $5) }
     END { for (i = 1; i <= count; i++) printf "%-24s%s\n", order[i], row[order[i]] }' $runs
