#!/bin/sh
# Copyright (c) 2026 Nassim MOUALEK
# SPDX-License-Identifier: MIT OR Apache-2.0
#
# Builds the RPM package of the dovy command from a built binary.
#
#   tools/packaging/build-rpm.sh VERSION ARCH BINARY OUTDIR
#
# VERSION is the release version without the v (0.1.1), ARCH is x86_64 or
# aarch64. Writes OUTDIR/dovy-VERSION-1.ARCH.rpm. Needs rpmbuild (the rpm
# package on Ubuntu). The package is unsigned here: nassimus26/dovy-packages
# signs it when it builds the dnf repository.
set -eu
[ $# -eq 4 ] || { echo "usage: $0 VERSION ARCH BINARY OUTDIR" >&2; exit 2; }
version="$1" arch="$2" binary="$3" out="$4"
case "$arch" in x86_64|aarch64) ;; *) echo "arch must be x86_64 or aarch64" >&2; exit 2 ;; esac
here="$(cd "$(dirname "$0")" && pwd)"
root="$(cd "$here/../.." && pwd)"
binary="$(cd "$(dirname "$binary")" && pwd)/$(basename "$binary")"

top="$(mktemp -d)"
trap 'rm -rf "$top"' EXIT
mkdir -p "$top/SOURCES" "$top/SPECS"
cp "$binary" "$top/SOURCES/dovy"
cp "$root/LICENSE-MIT" "$root/LICENSE-APACHE" "$root/NOTICE" "$top/SOURCES/"
# rpm's version field cannot hold '-': a pre-release such as 0.2.0-rc.1
# becomes 0.2.0~rc.1, which sorts before 0.2.0 as it should.
rpmversion="$(printf '%s' "$version" | tr '-' '~')"

cat > "$top/SPECS/dovy.spec" <<SPEC
Name:           dovy
Version:        $rpmversion
Release:        1
Summary:        Dovy programming language: compiler, build tool and language server
License:        MIT OR Apache-2.0
URL:            https://dovy.cc
BuildArch:      $arch
Recommends:     gcc
Suggests:       lldb
AutoReqProv:    no
Requires:       glibc >= 2.35
Requires:       libgcc

%description
Dovy is a statically typed, compiled language that reads like Python or
Kotlin and runs at native speed. The dovy command creates, checks, runs,
tests and builds Dovy projects, and serves editors (dovy lsp, dovy dap).
It carries the standard library and the runtime; building native programs
uses the system C toolchain as the linker.

%install
install -D -m 755 %{_sourcedir}/dovy %{buildroot}%{_bindir}/dovy
install -d %{buildroot}%{_licensedir}/dovy
install -m 644 %{_sourcedir}/LICENSE-MIT %{_sourcedir}/LICENSE-APACHE %{_sourcedir}/NOTICE %{buildroot}%{_licensedir}/dovy/

%files
%{_bindir}/dovy
%license %{_licensedir}/dovy/LICENSE-MIT
%license %{_licensedir}/dovy/LICENSE-APACHE
%license %{_licensedir}/dovy/NOTICE
SPEC

rpmbuild -bb --quiet \
    --define "_topdir $top" \
    --define "__strip /bin/true" \
    --define "debug_package %{nil}" \
    --define "_build_id_links none" \
    --target "$arch" \
    "$top/SPECS/dovy.spec"
mkdir -p "$out"
cp "$top/RPMS/$arch/"dovy-*.rpm "$out/"
ls "$out"/dovy-"$rpmversion"-1."$arch".rpm
