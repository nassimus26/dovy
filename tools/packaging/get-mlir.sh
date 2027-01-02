#!/bin/sh
# Copyright (c) 2026 Nassim MOUALEK
# SPDX-License-Identifier: MIT OR Apache-2.0
#
# Gets LLVM 18 with MLIR on one of GitHub's machines and builds the toolchain
# component of TARGET from it (build-mlir.sh), in OUTDIR:
#
#   tools/packaging/get-mlir.sh TARGET OUTDIR
#
# The same version for every system: a program's kernels do not depend on
# where it was built, and any clang since 18 reads what it writes.
set -eu
[ $# -eq 2 ] || { echo "usage: $0 TARGET OUTDIR" >&2; exit 2; }
target="$1" out="$2"
here="$(dirname "$0")"
case "$target" in
linux-*)
    sudo apt-get update -qq
    sudo apt-get install -y -qq mlir-18-tools patchelf >/dev/null
    "$here/build-mlir.sh" /usr/lib/llvm-18 "$target" "$out"
    ;;
macos-*)
    HOMEBREW_NO_AUTO_UPDATE=1 brew install -q llvm@18 >/dev/null
    "$here/build-mlir.sh" "$(brew --prefix llvm@18)" "$target" "$out"
    ;;
windows-x64)
    # LLVM's own archive for Windows has no MLIR, and conda-forge builds it.
    # Each package is a zip of two archives: its files, and what describes it.
    work="$(mktemp -d)"
    mkdir -p "$work/llvm/bin" "$work/llvm/licenses"
    while read -r sum package file; do
        mkdir "$work/$package"
        curl -fsSL --retry 5 -o "$work/$package.zip" "https://conda.anaconda.org/conda-forge/win-64/$file.conda"
        echo "$sum  $work/$package.zip" | sha256sum -c -
        (
            cd "$work/$package"
            7z x -bd "../$package.zip" >/dev/null
            7z x -bd "pkg-$file.tar.zst" >/dev/null
            7z x -bd "info-$file.tar.zst" >/dev/null
            7z x -bd "pkg-$file.tar" Library/bin/mlir-opt.exe Library/bin/mlir-translate.exe Library/bin/zlib.dll Library/bin/zstd.dll info >/dev/null
            7z x -bd -aoa "info-$file.tar" >/dev/null
            # Its licenses are in the one or the other.
            find info/licenses -type f -exec cat {} + >"../llvm/licenses/$package"
            for made in mlir-opt.exe mlir-translate.exe zlib.dll zstd.dll; do
                if [ -f "Library/bin/$made" ]; then cp "Library/bin/$made" ../llvm/bin/; fi
            done
        )
    done <<PACKAGES
c8307eef41364f9a8cf4c22b715ba3563d8fc26b8c9528b32dc5dd175268d1d5 mlir mlir-18.1.8-h402bead_0
ba945c6493449bed0e6e29883c4943817f7c79cbff52b83360f7b341277c6402 zlib libzlib-1.3.1-h2466b09_2
368d8628424966fd8f9c8018326a9c779e06913dd39e646cf331226acc90e5b2 zstd zstd-1.5.7-h534d264_6
PACKAGES
    "$here/build-mlir.sh" "$work/llvm" "$target" "$out"
    ;;
*) echo "no LLVM for $target" >&2; exit 2 ;;
esac
