#!/bin/sh
# Copyright (c) 2026 Nassim MOUALEK
# SPDX-License-Identifier: MIT OR Apache-2.0
#
# Builds the toolchain component with MLIR's tools, which `dovy toolchain
# mlir` downloads (chapter 21.8), from an LLVM for that system.
#
#   tools/packaging/build-mlir.sh LLVMDIR TARGET OUTDIR
#
# LLVMDIR is an LLVM with MLIR, and TARGET its system: linux-x64 or
# linux-arm64 (/usr/lib/llvm-18, from Ubuntu's mlir-18-tools), macos-arm64 or
# macos-x64 (Homebrew's llvm@18), or windows-x64 (what get-mlir.sh makes of
# conda-forge's packages, with their licenses in `licenses`). Writes
# OUTDIR/dovy-mlir-TARGET.tar.gz, .zip for Windows: `mlir-opt` and
# `mlir-translate` in `bin`, the libraries they load in `lib`, except the
# system's own, and the license of each in `licenses`. On Linux it needs
# dpkg, to find those, and patchelf; on Windows, 7z.
set -eu
[ $# -eq 3 ] || { echo "usage: $0 LLVMDIR TARGET OUTDIR" >&2; exit 2; }
llvm="$1" target="$2" out="$3"
case "$target" in
    linux-x64|linux-arm64|macos-arm64|macos-x64|windows-x64) ;;
    *) echo "TARGET must be linux-x64, linux-arm64, macos-arm64, macos-x64 or windows-x64" >&2; exit 2 ;;
esac

stage="$(mktemp -d)"
trap 'rm -rf "$stage"' EXIT
name="dovy-mlir-$target"
mkdir -p "$stage/$name/bin" "$stage/$name/licenses" "$out"
# Windows looks for a tool's libraries beside it.
case "$target" in windows-*) ;; *) mkdir -p "$stage/$name/lib" ;; esac

# The tools run from the component, by themselves, and read a module.
works() {
    "$stage/$name/bin/mlir-opt$1" --version
    printf 'module { func.func @f(%%x: f32) -> f32 { return %%x : f32 } }\n' >"$stage/f.mlir"
    "$stage/$name/bin/mlir-opt$1" --convert-func-to-llvm "$stage/f.mlir" -o "$stage/f.out"
    "$stage/$name/bin/mlir-translate$1" --mlir-to-llvmir "$stage/f.out" | grep 'define float @f'
}

case "$target" in
macos-*)
    for tool in mlir-opt mlir-translate; do
        install -m 755 "$llvm/bin/$tool" "$stage/$name/bin/$tool"
    done
    cp "$llvm/LICENSE.TXT" "$stage/$name/licenses/llvm"
    # What is loaded from outside the system, and what that loads in turn.
    # Each finds the others in `lib`.
    again=1
    while [ "$again" = 1 ]; do
        again=0
        for file in "$stage/$name"/bin/* "$stage/$name"/lib/*; do
            [ -f "$file" ] || continue
            otool -L "$file" | awk 'NR > 1 { print $1 }' >"$stage/loads"
            while read -r load; do
                case "$load" in /usr/lib/*|/System/*|@loader_path/*) continue ;; esac
                base="${load##*/}"
                [ "$base" = "${file##*/}" ] && continue
                if [ ! -f "$stage/$name/lib/$base" ]; then
                    case "$load" in @rpath/*) from="$llvm/lib/$base" ;; *) from="$load" ;; esac
                    install -m 644 "$from" "$stage/$name/lib/$base"
                    case "$from" in
                        "$llvm"/*) ;;
                        *)
                            # Homebrew keeps a package's license at its root.
                            real="$(cd "$(dirname "$from")/.." && pwd -P)"
                            cp "$real/LICENSE" "$stage/$name/licenses/$(basename "$(dirname "$real")")"
                            ;;
                    esac
                    again=1
                fi
                case "$file" in */bin/*) at=@loader_path/../lib ;; *) at=@loader_path ;; esac
                install_name_tool -change "$load" "$at/$base" "$file" 2>/dev/null
            done <"$stage/loads"
        done
    done
    for file in "$stage/$name"/lib/* "$stage/$name"/bin/*; do
        case "$file" in */lib/*) install_name_tool -id "@loader_path/${file##*/}" "$file" 2>/dev/null ;; esac
        # A file changed is signed again: Apple's processors run no other.
        codesign --force --sign - "$file" 2>/dev/null
        if otool -L "$file" | awk 'NR > 1 { print $1 }' | grep -v '^/usr/lib/\|^/System/\|^@loader_path/'; then
            echo "$file loads a library from outside the component" >&2
            exit 1
        fi
    done
    works ""
    tar -C "$stage" -czf "$out/$name.tar.gz" "$name"
    ls -l "$out/$name.tar.gz"
    exit 0
    ;;
windows-*)
    for tool in mlir-opt mlir-translate; do
        cp "$llvm/bin/$tool.exe" "$stage/$name/bin/"
    done
    # The other libraries they load are Microsoft's, which come with the
    # Visual C++ tools a build for Windows needs anyway.
    cp "$llvm/bin/zlib.dll" "$llvm/bin/zstd.dll" "$stage/$name/bin/"
    cp "$llvm"/licenses/* "$stage/$name/licenses/"
    works .exe
    (cd "$stage" && 7z a -bd "$name.zip" "$name" >/dev/null)
    mv -f "$stage/$name.zip" "$out/"
    ls -l "$out/$name.zip"
    exit 0
    ;;
esac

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
works ""
if ldd "$stage/$name/bin/mlir-opt" | grep '=>' | grep -v "$stage/\|/lib[cm]\.so\.6"; then
    echo "mlir-opt loads a library from outside the component" >&2
    exit 1
fi
tar -C "$stage" -czf "$out/$name.tar.gz" "$name"
ls -l "$out/$name.tar.gz"
