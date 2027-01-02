#!/bin/bash
# Copyright (c) 2026 Nassim MOUALEK
# SPDX-License-Identifier: MIT OR Apache-2.0

# The tests of kernels through MLIR (chapter 21.8) with each LLVM named, by
# its version, from Ubuntu's packages:
#
#   tools/ci/mlir-kernels.sh 18 20 22
#
# They fail when MLIR's tools are missing, where the whole suite skips them.
set -u
cd "$(dirname "$0")/../.."
sudo apt-get update -qq
failed=0
for v in "$@"; do
    # One version at a time: Ubuntu has one MLIR library installed at most.
    sudo apt-get install -y -qq "clang-$v" "lld-$v" "llvm-$v" "mlir-$v-tools" "libmlir-$v" >/dev/null || exit 1
    bin=/usr/lib/llvm-$v/bin
    # Ubuntu's tools of version 20 do not look for their library there.
    export LD_LIBRARY_PATH=/usr/lib/llvm-$v/lib
    "$bin/mlir-opt" --version | grep -i "llvm version" || exit 1
    for run in "gpu mlir" "gpu the_kernel_dialect" "selfhost_gpu through_mlir"; do
        set -- $run
        out=$(PATH="$bin:$PATH" DOVY_MLIR=$bin DOVY_GPU_REQUIRED=mlir \
            cargo test -p dovy_cli --test "$1" "$2" 2>&1) || failed=1
        echo "$out" | tail -40
        # A name that matches no test must not pass for one that ran.
        echo "$out" | grep -q "test result: ok. 0 passed" && failed=1
    done
done
exit $failed
