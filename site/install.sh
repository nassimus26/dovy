#!/bin/sh
# Copyright (c) 2026 Nassim MOUALEK
# SPDX-License-Identifier: MIT OR Apache-2.0
#
# Installs the `dovy` command from a GitHub Release of nassimus26/dovy.
#
#   curl -fsSL https://dovy.cc/install.sh | sh
#   curl -fsSL https://dovy.cc/install.sh | sh -s -- --version v0.3.0
#
# It picks the archive for this machine (macOS or Linux, x86-64 or Arm),
# checks it against the release's SHA256SUMS, and puts `dovy` in
# ~/.dovy/bin (or DOVY_INSTALL_DIR, or --dir). Nothing is written outside
# that folder unless --modify-path is given, which adds the folder to the
# PATH in the shell's profile. Running it again updates `dovy` in place.
#
# Environment: DOVY_VERSION (a tag such as v0.3.0, default: the latest
# release), DOVY_INSTALL_DIR (default: ~/.dovy/bin).

set -eu

repo="nassimus26/dovy"
version="${DOVY_VERSION:-latest}"
dir="${DOVY_INSTALL_DIR:-$HOME/.dovy/bin}"
modify_path=0

say() { printf '%s\n' "$*" >&2; }
fail() { say "dovy install: $*"; exit 1; }

usage() {
    cat >&2 <<'EOF'
Install the dovy command.

Usage: install.sh [--version TAG] [--dir DIR] [--modify-path]

  --version TAG   install this release (for example v0.3.0); default: latest
  --dir DIR       install into DIR; default: ~/.dovy/bin
  --modify-path   add DIR to the PATH in your shell's profile
EOF
}

while [ $# -gt 0 ]; do
    case "$1" in
        --version) [ $# -ge 2 ] || fail "--version needs a tag"; version="$2"; shift 2 ;;
        --version=*) version="${1#*=}"; shift ;;
        --dir) [ $# -ge 2 ] || fail "--dir needs a folder"; dir="$2"; shift 2 ;;
        --dir=*) dir="${1#*=}"; shift ;;
        --modify-path) modify_path=1; shift ;;
        -h|--help) usage; exit 0 ;;
        *) usage; fail "unknown option: $1" ;;
    esac
done

case "$version" in
    latest|v*) ;;
    *) version="v$version" ;;
esac

case "$(uname -s)" in
    Darwin) os=macos ;;
    Linux) os=linux ;;
    *) fail "this script installs on macOS and Linux; on Windows, download dovy-windows-x64.zip from https://github.com/$repo/releases/latest" ;;
esac

case "$(uname -m)" in
    x86_64|amd64) arch=x64 ;;
    arm64|aarch64) arch=arm64 ;;
    *) fail "no prebuilt dovy for $(uname -m); build it from source: https://dovy.cc/docs/01-getting-started.html" ;;
esac

# A shell running under Rosetta reports x86_64 on an Apple silicon Mac:
# the native binary is the better choice there.
if [ "$os" = macos ] && [ "$arch" = x64 ] && [ "$(sysctl -n sysctl.proc_translated 2>/dev/null || echo 0)" = 1 ]; then
    arch=arm64
fi

if [ "$os" = linux ]; then
    # The binaries link against glibc 2.35 or newer; musl systems such as
    # Alpine cannot run them.
    if ldd --version 2>&1 | grep -qi musl; then
        fail "the prebuilt dovy needs glibc; on musl systems such as Alpine, build it from source: https://dovy.cc/docs/01-getting-started.html"
    fi
fi

target="$os-$arch"
asset="dovy-$target.tar.gz"
if [ "$version" = latest ]; then
    base="https://github.com/$repo/releases/latest/download"
else
    base="https://github.com/$repo/releases/download/$version"
fi

if command -v curl >/dev/null 2>&1; then
    fetch() { curl --proto '=https' --tlsv1.2 -fsSL --retry 3 -o "$2" "$1"; }
elif command -v wget >/dev/null 2>&1; then
    fetch() { wget -q --https-only -O "$2" "$1"; }
else
    fail "needs curl or wget"
fi

if command -v sha256sum >/dev/null 2>&1; then
    sha256() { sha256sum "$1" | cut -d ' ' -f 1; }
elif command -v shasum >/dev/null 2>&1; then
    sha256() { shasum -a 256 "$1" | cut -d ' ' -f 1; }
else
    fail "needs sha256sum or shasum to check the download"
fi

tmp="$(mktemp -d 2>/dev/null || mktemp -d -t dovy)"
trap 'rm -rf "$tmp"' EXIT INT TERM

say "Downloading $asset ($version)"
fetch "$base/$asset" "$tmp/$asset" || fail "could not download $base/$asset"
fetch "$base/SHA256SUMS" "$tmp/SHA256SUMS" || fail "could not download $base/SHA256SUMS"

expected="$(awk -v f="$asset" '$2 == f || $2 == "*" f { print $1 }' "$tmp/SHA256SUMS")"
[ -n "$expected" ] || fail "SHA256SUMS of $version does not list $asset"
actual="$(sha256 "$tmp/$asset")"
[ "$expected" = "$actual" ] || fail "checksum mismatch for $asset (expected $expected, got $actual)"

# Count this installation in dovy.cc's download statistics. The request names
# the file and the version; the site keeps counters per day, file, version
# and country, and no address. DOVY_NO_STATS=1 skips it, and a failure here
# never stops the installation.
if [ -z "${DOVY_NO_STATS:-}" ]; then
    count="https://dovy.cc/download.php?count=1&f=$asset&v=$version"
    if command -v curl >/dev/null 2>&1; then
        curl --proto '=https' --tlsv1.2 -fsS --max-time 5 -o /dev/null "$count" 2>/dev/null || true
    else
        wget -q --https-only -T 5 -O /dev/null "$count" 2>/dev/null || true
    fi
fi

tar -xzf "$tmp/$asset" -C "$tmp"
[ -f "$tmp/dovy-$target/dovy" ] || fail "$asset does not contain dovy-$target/dovy"

mkdir -p "$dir"
# Replace by rename, so a running dovy keeps its file and the new one is
# never seen half-written.
cp "$tmp/dovy-$target/dovy" "$dir/.dovy.new"
chmod 755 "$dir/.dovy.new"
mv -f "$dir/.dovy.new" "$dir/dovy"

if [ "$os" = macos ]; then
    xattr -d com.apple.quarantine "$dir/dovy" 2>/dev/null || true
fi

installed="$("$dir/dovy" --version 2>/dev/null)" || fail "installed $dir/dovy but it does not run on this machine"
say "Installed $installed in $dir"

case ":$PATH:" in
    *":$dir:"*) on_path=1 ;;
    *) on_path=0 ;;
esac

if [ "$on_path" = 0 ]; then
    line="export PATH=\"$dir:\$PATH\""
    case "${SHELL:-}" in
        */zsh) profile="$HOME/.zshrc" ;;
        */bash) if [ "$os" = macos ]; then profile="$HOME/.bash_profile"; else profile="$HOME/.bashrc"; fi ;;
        */fish) profile="" ; line="fish_add_path $dir" ;;
        *) profile="$HOME/.profile" ;;
    esac
    if [ "$modify_path" = 1 ] && [ -n "$profile" ]; then
        if ! grep -qsF "$line" "$profile"; then
            printf '\n# Added by the dovy installer\n%s\n' "$line" >> "$profile"
        fi
        say "Added $dir to the PATH in $profile; open a new terminal to use it."
    else
        say ""
        say "$dir is not on your PATH. Add it with:"
        say "  $line"
        [ -n "$profile" ] && say "and put that line in $profile to keep it."
    fi
fi

if ! command -v cc >/dev/null 2>&1 && ! command -v clang >/dev/null 2>&1 && ! command -v gcc >/dev/null 2>&1; then
    say ""
    if [ "$os" = macos ]; then
        say "dovy links programs with a C toolchain: run xcode-select --install"
    else
        say "dovy links programs with a C toolchain: install gcc or clang (for example: sudo apt install build-essential)"
    fi
fi

say ""
say "Next: dovy new hello && cd hello && dovy run"
