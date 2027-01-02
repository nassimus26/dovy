#!/bin/sh
# Copyright (c) 2026 Nassim MOUALEK
# SPDX-License-Identifier: MIT OR Apache-2.0
#
# Builds the windows that run in the site's pages, as WebAssembly, from the
# examples of products/ui/examples, unchanged. Only `main` differs, which
# opens the page's window instead of the system's.
#
#   tools/site/ui_demo.sh            # both
#   tools/site/ui_demo.sh sketch     # one of them
#
#   drawing   site/ui-demo/          the demo page
#   sketch    site/ui-demo/sketch/   the home page's example: it runs the
#                                    code the visitor edited (4 minutes)
#
# Needs dovy (DOVY, default dovy) with the wasm32-web runtime, and wasm-ld.
set -eu
root=$(cd "$(dirname "$0")/../.." && pwd)
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT

# build NAME OUT: the example NAME with the `main` read from the input.
build() {
    mkdir -p "$work/$1/src" "$2"
    cp "$root/products/ui/examples/$1/src/$1.dovy" "$work/$1/src/"
    cat > "$work/$1/src/main.dovy"
    cat > "$work/$1/dovy.toml" <<END
[package]
name = "$1"
version = "0.1.0"

[dependencies]
ui = { path = "$root/products/ui/core" }
uiweb = { path = "$root/products/ui/shell-web" }
END
    (cd "$work/$1" && "${DOVY:-dovy}" build --target wasm32-web --release -o "$1.wasm")
    cp "$work/$1/$1.wasm" "$work/$1/$1.js" "$2/"
    cp "$work/$1/$1.html" "$2/index.html"
    chmod 644 "$2/$1.wasm" "$2/$1.js" "$2/index.html"
    ls -l "$2"
}

case "${1:-all}" in all | drawing)
    build drawing "$root/site/ui-demo" <<'END'
import dovy.ui.web as uiweb

fun main(): Result<Unit> {
    uiweb.run("Draw in a window") { Drawing() }?
    return Ok(())
}
END
    ;;
esac

case "${1:-all}" in all | sketch)
    build sketch "$root/site/ui-demo/sketch" <<'END'
import browser
import dovy.ui.web as uiweb

fun main(): Result<Unit> {
    let code = browser.window().get("dovyCode").text()
    uiweb.run("Your program") { Sketch(code) }?
    return Ok(())
}
END
    # The page that holds the frame gives the code. The program's address
    # has its checksum, so that a browser never keeps the one before.
    v=$(cksum < "$root/site/ui-demo/sketch/sketch.wasm" | cut -d' ' -f1)
    sed -i.bak -e 's/^import { start }/globalThis.dovyCode = String(parent.dovyCode ?? "");\n&/' \
        -e "s/sketch\.js/&?v=$v/" \
        -e "s/await start()/await start({ source: new URL(\"sketch.wasm?v=$v\", location.href) })/" "$root/site/ui-demo/sketch/index.html"
    rm "$root/site/ui-demo/sketch/index.html.bak"
    ;;
esac
