#!/bin/sh
# Copyright (c) 2026 Nassim MOUALEK
# SPDX-License-Identifier: MIT OR Apache-2.0
#
# Build Dovy: the compiler with Cargo (`core`), then the groups of the
# workspace in dovy.toml (chapter 12.6).
#
#   ./build.sh                  the compiler
#   ./build.sh core             the same
#   ./build.sh drivers kafka    the compiler, then those groups
#   ./build.sh all              the compiler and every member
#   ./build.sh --test kafka     the compiler, then test those groups
#
# Each group is built by the compiler just built, with
# `dovy build --group <names>` (or `dovy test --group`).
set -eu
cd "$(dirname "$0")"

action=build
groups=""
for arg in "$@"; do
    case "$arg" in
        --test) action=test ;;
        core) ;;
        -h|--help)
            sed -n '5,15p' "$0" | sed 's/^# \{0,1\}//'
            exit 0
            ;;
        -*)
            echo "build.sh: unknown option $arg" >&2
            exit 2
            ;;
        *) groups="${groups:+$groups,}$arg" ;;
    esac
done

cargo build --release -p dovy_cli
if [ -n "$groups" ]; then
    ./target/release/dovy "$action" --group "$groups"
fi
