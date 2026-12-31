#!/usr/bin/env bash
# Copyright (c) 2026 Nassim MOUALEK
# SPDX-License-Identifier: MIT OR Apache-2.0
#
# Install the latest release of every language bench/compare.py measures,
# on a Linux x86-64 machine, and write the environment that points
# compare.py at them:
#
#     bench/toolchains/setup.sh [PREFIX]     # default /opt
#     . PREFIX/bench-env.sh
#     python3 bench/compare.py --runs 5 --out ... --json ...
#
# The cloud machines reach conda-forge, nodejs.org, GitHub and the Go and
# Rust mirrors, but not ziglang.org, go.dev or builds.dotnet.microsoft.com:
# clang, LLVM (for Mk), Zig, Java, .NET, PHP, Python and Go come from
# conda-forge (the newest build the solver finds), Node.js from its own
# tarballs, Rust from rustup, and Mk is built from its newest tag. Each
# step is skipped when its prefix exists: delete one to update it.
set -euo pipefail

PREFIX=${1:-/opt}
HERE=$(cd "$(dirname "$0")" && pwd)
VENV=${BENCH_VENV:-/tmp/bench-rattler}

if [ ! -x "$VENV/bin/python" ]; then
    python3 -m venv "$VENV"
    "$VENV/bin/pip" install -q py-rattler
fi

conda() { # conda PREFIX-NAME SPEC...
    local dir="$PREFIX/bench-$1"
    shift
    if [ ! -d "$dir" ]; then
        "$VENV/bin/python" "$HERE/mkenv.py" "$dir" "$@"
    fi
}

conda clang clang lld
conda llvm21 "llvmdev 21.*" "clang 21.*" "lld 21.*"
conda zig zig
conda java openjdk
conda dotnet dotnet
conda php php
conda python python
conda go go

# Node.js: the newest release that is not a pre-release.
if [ ! -d "$PREFIX/bench-node" ]; then
    v=$(curl -fsS https://nodejs.org/dist/index.json |
        python3 -c "import json,sys; print(next(r['version'] for r in json.load(sys.stdin) if '-' not in r['version']))")
    mkdir -p "$PREFIX/bench-node"
    curl -fsS "https://nodejs.org/dist/$v/node-$v-linux-x64.tar.xz" | tar -xJ -C "$PREFIX/bench-node" --strip-components=1
fi

# Rust: the newest stable.
if command -v rustup >/dev/null; then
    rustup update stable --no-self-update >/dev/null
fi

# Mk: its newest tag, built with the Go above, on LLVM 21.
if [ ! -x "$PREFIX/bench-mk/mk" ]; then
    tag=$(git ls-remote --tags https://github.com/zerodayokay/Mk-Lang | grep -v '\^{}' |
        sed 's|.*refs/tags/||' | grep -E '^v[0-9]+\.[0-9]+\.[0-9]+$' | sort -V | tail -1)
    rm -rf "$PREFIX/bench-mk"
    git -c advice.detachedHead=false clone -q --depth 1 --branch "$tag" https://github.com/zerodayokay/Mk-Lang "$PREFIX/bench-mk"
    (cd "$PREFIX/bench-mk" && CGO_ENABLED=0 GOTOOLCHAIN=local "$PREFIX/bench-go/bin/go" build -o mk ./cmd/mk)
fi

# Blood: its newest release, checked against the sums published with it.
if [ ! -x "$PREFIX/bench-blood/blood" ]; then
    tag=$(git ls-remote --tags https://github.com/anomalyco/blood | sed 's|.*refs/tags/||' |
        grep -E '^v[0-9]+\.[0-9]+\.[0-9]+$' | sort -V | tail -1)
    base="https://github.com/anomalyco/blood/releases/download/$tag"
    archive="blood-${tag#v}-linux-x86_64.tar.gz"
    tmp=$(mktemp -d)
    curl -fsSL "$base/$archive" -o "$tmp/$archive"
    curl -fsSL "$base/SHA256SUMS.txt" -o "$tmp/SHA256SUMS.txt"
    (cd "$tmp" && grep "  $archive\$" SHA256SUMS.txt | sha256sum -c - >/dev/null)
    mkdir -p "$PREFIX/bench-blood"
    tar -xzf "$tmp/$archive" -C "$PREFIX/bench-blood"
    rm -rf "$tmp"
fi

# Blood compiles through clang: the same one as the C references, with the
# machine's own C library instead of conda's, which its linker needs.
mkdir -p "$PREFIX/bench-blood-cc"
cat >"$PREFIX/bench-blood-cc/clang" <<EOF
#!/bin/sh
exec "$PREFIX/bench-clang/bin/clang" --no-default-config --target=x86_64-linux-gnu --sysroot=/ "\$@"
EOF
chmod +x "$PREFIX/bench-blood-cc/clang"

cat >"$PREFIX/bench-env.sh" <<EOF
# Written by bench/toolchains/setup.sh: the toolchains of a benchmark run.
export PATH="$PREFIX/bench-clang/bin:\$PATH"
export DOTNET_ROOT="$PREFIX/bench-dotnet/lib/dotnet"
export MK_LLVM="$PREFIX/bench-llvm21/bin"
export GOTOOLCHAIN=local
export BENCH_CLANG="$PREFIX/bench-clang/bin/clang"
export BENCH_RUSTC="$(command -v rustc || echo rustc)"
export BENCH_GO="$PREFIX/bench-go/bin/go"
export BENCH_ZIG="$PREFIX/bench-zig/bin/zig"
export BENCH_MK="$PREFIX/bench-mk/mk"
export BENCH_BLOOD="$PREFIX/bench-blood/blood"
export BLOOD_CC="$PREFIX/bench-blood-cc/clang"
export BENCH_JAVAC="$PREFIX/bench-java/bin/javac"
export BENCH_JAVA="$PREFIX/bench-java/bin/java"
export BENCH_DOTNET="$PREFIX/bench-dotnet/lib/dotnet/dotnet"
export BENCH_NODE="$PREFIX/bench-node/bin/node"
export BENCH_PHP="$PREFIX/bench-php/bin/php"
export BENCH_PYTHON="$PREFIX/bench-python/bin/python3"
EOF

. "$PREFIX/bench-env.sh"
"$BENCH_CLANG" --version | head -1
"$BENCH_RUSTC" --version
"$BENCH_GO" version
echo "zig $("$BENCH_ZIG" version)"
"$BENCH_MK" version 2>&1 | head -1
"$BENCH_BLOOD" --version
"$BENCH_JAVA" -version 2>&1 | head -1
echo ".NET $("$BENCH_DOTNET" --version)"
echo "node $("$BENCH_NODE" --version)"
"$BENCH_PHP" -v | head -1
"$BENCH_PYTHON" -V
