#!/bin/sh
# Copyright (c) 2026 Nassim MOUALEK
# SPDX-License-Identifier: MIT OR Apache-2.0
#
# Build Dovy by module (docs/03-building-by-module.md): `core`, the
# compiler and the standard library, with Cargo, then the modules named,
# which are the groups of the workspace in dovy.toml (chapter 12.6).
#
#   ./build.sh                  core only
#   ./build.sh core             the same
#   ./build.sh db ui            core, then the database and the UI
#   ./build.sh all              core and every module
#   ./build.sh --test db        core, then test the database
#   ./build.sh --list           the modules and their directories
#
# Each module is built by the compiler just built, with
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
            sed -n '5,17p' "$0" | sed 's/^# \{0,1\}//'
            exit 0
            ;;
        --list)
            echo "core       src/compiler-rs/ src/std/ (built by Cargo)"
            sed -n '/^\[workspace.groups\]/,/^\[/p' dovy.toml | grep '=' | grep -v '^default' |
                sed 's/ *= */ /; s/[]["",]//g' | awk '{ printf "%-10s", $1; for (i = 2; i <= NF; i++) printf " %s", $i; print "" }'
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
