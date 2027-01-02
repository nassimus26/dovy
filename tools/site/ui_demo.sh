#!/bin/sh
# Copyright (c) 2026 Nassim MOUALEK
# SPDX-License-Identifier: MIT OR Apache-2.0
#
# Builds the window of the demo page, site/ui-demo/: the drawing of
# products/ui/examples/drawing, unchanged, as a page's WebAssembly. Only
# `main` differs, which opens the page's window instead of the system's.
#
#   tools/site/ui_demo.sh
#
# Needs dovy (DOVY, default dovy) with the wasm32-web runtime, and wasm-ld.
set -eu
root=$(cd "$(dirname "$0")/../.." && pwd)
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
mkdir -p "$work/src" "$root/site/ui-demo"
cp "$root/products/ui/examples/drawing/src/drawing.dovy" "$work/src/"
cat > "$work/src/main.dovy" <<'END'
import dovy.ui.web as uiweb

fun main(): Result<Unit> {
    uiweb.run("Draw in a window") { Drawing() }?
    return Ok(())
}
END
cat > "$work/dovy.toml" <<END
[package]
name = "drawing"
version = "0.1.0"

[dependencies]
ui = { path = "$root/products/ui/core" }
uiweb = { path = "$root/products/ui/shell-web" }
END
(cd "$work" && "${DOVY:-dovy}" build --target wasm32-web --release -o drawing.wasm)
cp "$work/drawing.wasm" "$work/drawing.js" "$root/site/ui-demo/"
cp "$work/drawing.html" "$root/site/ui-demo/index.html"
chmod 644 "$root"/site/ui-demo/*
ls -l "$root/site/ui-demo"
