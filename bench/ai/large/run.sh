#!/bin/sh
# Copyright (c) 2026 Nassim MOUALEK
# SPDX-License-Identifier: MIT OR Apache-2.0
#
# Builds large.dovy and runs it and large.py (PyTorch with 1 and 4
# threads), printing the step time, peak resident memory and CPU use of
# each. Environment: DOVY (the compiler, default target/release/dovy),
# PYTHON (default /opt/torchenv/bin/python), OUT (where the program is
# built), and what the programs read: AI_DATA, AI_STEPS, AI_BATCH,
# LARGE_NORM. Run from the repository's root.
set -e
DOVY=${DOVY:-target/release/dovy}
PYTHON=${PYTHON:-/opt/torchenv/bin/python}
OUT=${OUT:-target/bench-large}
HERE=bench/ai/large
mkdir -p "$OUT"
# The release build takes a long time (see README.md): it is skipped
# while the program is newer than its source.
[ "$OUT/large" -nt "$HERE/large.dovy" ] || "$DOVY" build --release --cpu native "$HERE/large.dovy" -o "$OUT/large"

run() {
    echo "== $1"
    shift
    "$PYTHON" "$HERE/measure.py" "$@" | grep -E 'first_step_ms|step_ms|loss|wall_s|user_s|sys_s|cores_busy|peak_rss_mb'
}

run "dovy" "$OUT/large"
DOVY_THREADS=1 run "dovy, 1 thread" "$OUT/large"
AI_THREADS=1 run "pytorch, 1 thread" "$PYTHON" "$HERE/large.py"
AI_THREADS=4 run "pytorch, 4 threads" "$PYTHON" "$HERE/large.py"
