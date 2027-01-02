#!/bin/bash
# Copyright (c) 2026 Nassim MOUALEK
# SPDX-License-Identifier: MIT OR Apache-2.0

# The tests of kernels through MLIR (chapter 21.8) with each LLVM named, by
# its version, from Ubuntu's packages:
#
#   tools/ci/mlir-kernels.sh 18 20
#
# They fail when MLIR's tools are missing, where the whole suite skips them.
set -u
cd "$(dirname "$0")/../.."
packages=()
for v in "$@"; do packages+=("clang-$v" "lld-$v" "llvm-$v" "mlir-$v-tools"); done
sudo apt-get update -qq
sudo apt-get install -y -qq "${packages[@]}" >/dev/null || exit 1
failed=0
for v in "$@"; do
    bin=/usr/lib/llvm-$v/bin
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
