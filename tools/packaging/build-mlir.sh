#!/bin/sh
# Copyright (c) 2026 Nassim MOUALEK
# SPDX-License-Identifier: MIT OR Apache-2.0
#
# Builds the toolchain component with MLIR's tools, which `dovy toolchain
# mlir` downloads (chapter 21.8), from an installed LLVM on Linux.
#
#   tools/packaging/build-mlir.sh LLVMDIR TARGET OUTDIR
#
# LLVMDIR is an LLVM with MLIR (/usr/lib/llvm-18, from Ubuntu's
# mlir-18-tools), TARGET is linux-x64 or linux-arm64. Writes
# OUTDIR/dovy-mlir-TARGET.tar.gz: `mlir-opt` and `mlir-translate` in `bin`,
# the libraries they load in `lib`, except the C library's own, and the
# license of each in `licenses`. Needs dpkg, to find those, and patchelf.
set -eu
[ $# -eq 3 ] || { echo "usage: $0 LLVMDIR TARGET OUTDIR" >&2; exit 2; }
llvm="$1" target="$2" out="$3"
case "$target" in linux-x64|linux-arm64) ;; *) echo "TARGET must be linux-x64 or linux-arm64" >&2; exit 2 ;; esac

stage="$(mktemp -d)"
trap 'rm -rf "$stage"' EXIT
name="dovy-mlir-$target"
mkdir -p "$stage/$name/bin" "$stage/$name/lib" "$stage/$name/licenses" "$out"

license() {
    file="$(readlink -f "$1")"
    # dpkg may know the file under /lib or under /usr/lib. Lines of
    # diversions, which have spaces, are left out.
    package="$({ dpkg -S "$file" || dpkg -S "${file#/usr}"; } 2>/dev/null | grep -m 1 '^[^ ]*: /')" || {
        echo "no package owns $file, so its license is not known" >&2
        exit 1
    }
    package="${package%%: *}"
    package="${package%%:*}"
    cp -L "/usr/share/doc/$package/copyright" "$stage/$name/licenses/$package"
}

for tool in mlir-opt mlir-translate; do
    install -m 755 "$llvm/bin/$tool" "$stage/$name/bin/$tool"
    strip "$stage/$name/bin/$tool"
    license "$llvm/bin/$tool"
done
# The tools look for their libraries in `../lib`, and those beside them.
ldd "$llvm/bin/mlir-opt" "$llvm/bin/mlir-translate" | awk '$2 == "=>" { print $1, $3 }' | sort -u > "$stage/libraries"
while read -r soname path; do
    case "$soname" in
        libc.so.*|libm.so.*|libdl.so.*|librt.so.*|libpthread.so.*) continue ;;
    esac
    [ -f "$stage/$name/lib/$soname" ] && continue
    install -m 644 "$(readlink -f "$path")" "$stage/$name/lib/$soname"
    # Each finds the others beside it.
    patchelf --set-rpath '$ORIGIN' "$stage/$name/lib/$soname"
    license "$path"
done < "$stage/libraries"

# The tools run, with the component's libraries and the C library's.
"$stage/$name/bin/mlir-opt" --version
if ldd "$stage/$name/bin/mlir-opt" | grep '=>' | grep -v "$stage/\|/lib[cm]\.so\.6"; then
    echo "mlir-opt loads a library from outside the component" >&2
    exit 1
fi
tar -C "$stage" -czf "$out/$name.tar.gz" "$name"
ls -l "$out/$name.tar.gz"
