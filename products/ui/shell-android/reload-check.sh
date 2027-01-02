#!/bin/sh
# Copyright (c) 2026 Nassim MOUALEK
# SPDX-License-Identifier: MIT OR Apache-2.0
#
# Live reload on a running emulator or a connected device (30.8): runs a
# copy of hello-android under `dovy run --watch`, changes a text, adds a
# state between two others, a type and a component, and checks that each
# change was loaded into the same process; then adds a field to the type,
# which starts the application again.
#
#   products/ui/shell-android/reload-check.sh [android-x64]
#
# Needs what apk.sh needs, and dovy (DOVY, default dovy). An emulator
# without the processor's help needs DOVY_UI_RENDERER=cpu.
set -eu
here=$(cd "$(dirname "$0")" && pwd)
dovy=${DOVY:-dovy}
adb=${ADB:-adb}
target=${1:-android-x64}
app=cc.dovy.reloadcheck
work=$(mktemp -d)
pid=
end() {
    [ -n "$pid" ] && kill "$pid" 2>/dev/null && wait "$pid" 2>/dev/null
    "$adb" uninstall "$app" >/dev/null 2>&1
    rm -rf "$work"
}
trap end EXIT
trap 'exit 1' INT TERM
cp -r "$here/../examples/hello-android/src" "$work/"
sed "s|path = \"../../|path = \"$here/../|" "$here/../examples/hello-android/dovy.toml" > "$work/dovy.toml"
log=$work/log
(cd "$work" && DOVY_ANDROID_APP=$app exec "$dovy" run --watch --target "$target") > "$log" 2>&1 &
pid=$!

# Waits until the log has $2 lines like $1.
wait_for() {
    for _ in $(seq 1 180); do
        [ "$(grep -c "$1" "$log" || true)" -ge "$2" ] && return 0
        kill -0 "$pid" 2>/dev/null || break
        sleep 1
    done
    echo "reload-check.sh: failed: no \"$1\" ($2)"
    grep -E '^(\[|error)' "$log" || tail -20 "$log"
    exit 1
}
# Changes the program with the sed script $1.
change() {
    sed "$1" "$work/src/lib.dovy" > "$work/new"
    if cmp -s "$work/new" "$work/src/lib.dovy"; then
        echo "reload-check.sh: the example changed: nothing to do for $1"
        exit 1
    fi
    cat "$work/new" > "$work/src/lib.dovy"
}
wait_for '\] started' 1
for _ in $(seq 1 60); do
    "$adb" shell run-as "$app" cat files/main.ui-hot-done >/dev/null 2>&1 && break
    sleep 1
done
first=$("$adb" shell pidof "$app")
change 's/Clicked \${/Pressed ${/'
wait_for '\] reloaded: ' 1
change 's/^    let name = state("")$/    let extra = state(7)\
&/'
wait_for '\] reloaded: ' 2
change 's/^fun Hello() {$/fun Extra(b: Badge) {\
    Text("${b.label} ${b.n}")\
}\
\
value Badge(label: String, n: Int)\
\
@View\
&/; s/^        \/\/ Pinch, pan or hold here.$/        Extra(Badge("Badge", extra.value))\
&/'
wait_for '\] reloaded: ' 3
# What a patch brought, changed by the next.
change 's/"${b.label} ${b.n}"/"${b.label}: ${b.n}"/'
wait_for '\] reloaded: ' 4
[ "$("$adb" shell pidof "$app")" = "$first" ] || { echo "reload-check.sh: failed: the application started again"; exit 1; }
change 's/^value Badge(label: String, n: Int)$/value Badge(label: String, n: Int, size: Int = 3)/'
wait_for '\] restarted' 1
grep -E '^(\[|error)' "$log"
echo "reload-check.sh: ok"
