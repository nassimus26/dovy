#!/bin/sh
# Copyright (c) 2026 Nassim MOUALEK
# SPDX-License-Identifier: MIT OR Apache-2.0
#
# Builds the Debian package of the dovy command from a built binary.
#
#   tools/packaging/build-deb.sh VERSION ARCH BINARY OUTDIR
#
# VERSION is the release version without the v (0.1.1), ARCH is amd64 or
# arm64. Writes OUTDIR/dovy_VERSION_ARCH.deb. Needs dpkg-deb. The release
# workflow runs it; nassimus26/dovy-packages turns the packages into the
# signed apt repository.
set -eu
[ $# -eq 4 ] || { echo "usage: $0 VERSION ARCH BINARY OUTDIR" >&2; exit 2; }
version="$1" arch="$2" binary="$3" out="$4"
case "$arch" in amd64|arm64) ;; *) echo "arch must be amd64 or arm64" >&2; exit 2 ;; esac
here="$(cd "$(dirname "$0")" && pwd)"
root="$(cd "$here/../.." && pwd)"

stage="$(mktemp -d)"
trap 'rm -rf "$stage"' EXIT
pkg="$stage/dovy"
install -d "$pkg/DEBIAN" "$pkg/usr/bin" "$pkg/usr/share/doc/dovy"
install -m 755 "$binary" "$pkg/usr/bin/dovy"
install -m 644 "$root/LICENSE-MIT" "$root/LICENSE-APACHE" "$root/NOTICE" "$pkg/usr/share/doc/dovy/"
sed -e "s/@VERSION@/$version/" "$here/copyright.in" > "$pkg/usr/share/doc/dovy/copyright"
chmod 644 "$pkg/usr/share/doc/dovy/copyright"

size="$(du -sk "$pkg/usr" | cut -f 1)"
cat > "$pkg/DEBIAN/control" <<CONTROL
Package: dovy
Version: $version
Architecture: $arch
Maintainer: Nassim MOUALEK <https://github.com/nassimus26>
Installed-Size: $size
Depends: libc6 (>= 2.35), libgcc-s1
Recommends: gcc | clang
Suggests: lldb
Section: devel
Priority: optional
Homepage: https://dovy.cc
Vcs-Browser: https://github.com/nassimus26/dovy
Description: Dovy programming language: compiler, build tool and language server
 Dovy is a statically typed, compiled language that reads like Python or
 Kotlin and runs at native speed. The dovy command creates, checks, runs,
 tests and builds Dovy projects, and serves editors (dovy lsp, dovy dap).
 It carries the standard library and the runtime; building native programs
 uses the system C toolchain as the linker.
CONTROL

mkdir -p "$out"
deb="$out/dovy_${version}_${arch}.deb"
dpkg-deb --root-owner-group -Zxz --build "$pkg" "$deb" >/dev/null
echo "$deb"
