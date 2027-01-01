#!/bin/sh
# Copyright (c) 2026 Nassim MOUALEK
# SPDX-License-Identifier: MIT OR Apache-2.0
#
# Runs the hello-android app's own check on a running emulator or a
# connected device: installs the APK apk.sh made, starts it with
# DOVY_UI_TEST=1, sends it to the background and back when it asks, and
# waits for "dovy-ui-test: passed" in the log. DOVY_UI_RENDERER=cpu checks
# the CPU fallback instead of Vulkan. DOVY_UI_INSTRUMENT=1 runs the same
# check through the instrumentation the application carries
# (cc.dovy.ui.DovyInstrumentation, `am instrument -w`) instead of the log.
#
#   products/ui/shell-android/emulator-check.sh [app.apk] [cc.dovy.hello]
set -eu
here=$(cd "$(dirname "$0")" && pwd)
apk=${1:-$here/../examples/hello-android/target/main.apk}
app=${2:-cc.dovy.hello}
adb=${ADB:-adb}
envs="DOVY_UI_TEST=1"
[ -n "${DOVY_UI_RENDERER:-}" ] && envs="$envs;DOVY_UI_RENDERER=$DOVY_UI_RENDERER"
"$adb" wait-for-device
"$adb" install -r "$apk" >/dev/null
"$adb" shell am force-stop "$app"
if [ -n "${DOVY_UI_INSTRUMENT:-}" ]; then
    # An empty argument would be lost on the way to the device's shell.
    out=$("$adb" shell am instrument -w -r ${DOVY_UI_RENDERER:+-e renderer "$DOVY_UI_RENDERER"} "$app/cc.dovy.ui.DovyInstrumentation")
    echo "$out"
    echo "$out" | grep -q "dovy-ui-test=passed"
    exit $?
fi
"$adb" logcat -c
"$adb" shell am start -n "$app/cc.dovy.ui.DovyActivity" --es dovy.env "'$envs'" >/dev/null
sent=
for _ in $(seq 1 120); do
    sleep 1
    log=$("$adb" logcat -d -s dovy:* 2>/dev/null | grep "dovy-ui" || true)
    if [ -z "$sent" ] && echo "$log" | grep -q "waiting for the background"; then
        "$adb" shell input keyevent KEYCODE_HOME
        # Back only once the activity is stopped: on a slow device the
        # home screen's animation still runs seconds later, and an
        # activity called back before it stopped was never paused.
        for _ in $(seq 1 30); do
            sleep 1
            "$adb" shell dumpsys activity activities | grep -A12 "Hist .*$app/" | grep -q "state=STOPPED" && break
        done
        "$adb" shell am start -n "$app/cc.dovy.ui.DovyActivity" >/dev/null
        sent=1
    fi
    if echo "$log" | grep -q "dovy-ui-test: passed"; then
        echo "$log"
        exit 0
    fi
    if echo "$log" | grep -q "dovy-ui-test: failed"; then
        echo "$log"
        exit 1
    fi
done
echo "emulator-check.sh: no result after 120 s"
"$adb" logcat -d | tail -50
exit 1
