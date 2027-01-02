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
    name=clang+llvm-18.1.8-x86_64-pc-windows-msvc
    sum=@SUM@
    work="$(mktemp -d)"
    curl -fsSL --retry 5 -o "$work/llvm.tar.xz" "https://github.com/llvm/llvm-project/releases/download/llvmorg-18.1.8/$name.tar.xz"
    echo "$sum  $work/llvm.tar.xz" | sha256sum -c -
    (cd "$work" && 7z x -bd llvm.tar.xz >/dev/null && 7z x -bd llvm.tar "$name/bin/mlir-opt.exe" "$name/bin/mlir-translate.exe" "$name/include/llvm/Support/LICENSE.TXT" >/dev/null)
    "$here/build-mlir.sh" "$work/$name" "$target" "$out"
    ;;
*) echo "no LLVM for $target" >&2; exit 2 ;;
esac
