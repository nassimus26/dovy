#!/bin/sh
# Copyright (c) 2026 Nassim MOUALEK
# SPDX-License-Identifier: MIT OR Apache-2.0

# Live reload (30.8) in a window of the macOS shell: `dovy run --watch` on
# a program of its own in a temporary folder, one function body changed
# twice, and the running window must show each change in the same process.
# Run on a Mac, from anywhere; the window does not take the focus.
set -e
ui=$(cd "$(dirname "$0")/.." && pwd)
DOVY=${DOVY:-dovy}
dir=$(mktemp -d)
mkdir "$dir/src"
cat > "$dir/dovy.toml" <<EOF
[package]
name = "reloadmac"
version = "0.1.0"

[dependencies]
ui = { path = "$ui/core" }
uishellmac = { path = "$ui/shell-macos" }
EOF
cat > "$dir/src/main.dovy" <<'EOF'
import ui.*
import uishellmac

@Foreign("getpid")
unsafe fun getpid(): c.Int

fun label(): String = "first"

@View
fun Shown() {
    print("shown ${label()} in ${unsafe { getpid() }}")
    Column(modifier = Modifier.padding(20.dp)) {
        Text(label())
    }
}

fun main(): Result<Unit> {
    let app = uishellmac.openWindow("Reload", width = 240, height = 120) {
        Shown()
    }?
    app.run()
    return Ok(())
}
EOF
cd "$dir"
DOVY_UI_ACTIVATE=0 "$DOVY" run --watch > out.txt 2>&1 &
watch=$!
finish() {
    pkill -P $watch 2>/dev/null || true
    kill $watch 2>/dev/null || true
    sleep 0.5
    rm -rf "$dir"
}
trap finish EXIT
until_line() {
    n=0
    while ! grep -q "$1" out.txt; do
        n=$((n + 1))
        if [ $n -gt 240 ]; then
            cat out.txt
            echo "reload-check.sh: no \"$1\""
            exit 1
        fi
        sleep 0.5
    done
}
until_line '^shown first in'
sleep 1
sed -i '' 's/"first"/"second"/' src/main.dovy
until_line '^shown second in'
until_line 'reloaded: 1 function'
sleep 1
sed -i '' 's/"second"/"third"/' src/main.dovy
until_line '^shown third in'
if [ "$(sed -n 's/^shown .* in //p' out.txt | sort -u | wc -l | tr -d ' ')" != 1 ]; then
    cat out.txt
    echo "reload-check.sh: the program was restarted"
    exit 1
fi
echo "reload-check.sh: ok"
