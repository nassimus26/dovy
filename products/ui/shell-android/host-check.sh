#!/bin/sh
# Copyright (c) 2026 Nassim MOUALEK
# SPDX-License-Identifier: MIT OR Apache-2.0
#
# The Android shell's JNI path on a Linux host, without Android: the example
# app (products/ui/examples/hello-android) built for the host, the shell's JNI glue
# (jni/dovyjni.c) built for the host, a stand-in libandroid and liblog
# (hostcheck/fakeandroid.c), and the shell's own Java class DovyNative driven by hostcheck/HostCheck.java in a real JVM, in the order
# the activity calls it: start, the app's thread, size, insets, surface,
# beats, touches, the input method, accessibility, keys, the surface lost
# and given again. Vulkan, when the host has it, has no Android surface:
# the shell says so once and draws on the CPU into the stand-in window,
# which is the fallback rule checked too.
#
# Then the example's own check (DOVY_UI_TEST=1) runs the same way, as
# emulator-check.sh runs it on a device.
#
#   products/ui/shell-android/host-check.sh [dovy]
set -eu
here=$(cd "$(dirname "$0")" && pwd)
dovy=${1:-dovy}
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
(cd "$here/../examples/hello-android" && "$dovy" build >/dev/null)
lib="$here/../examples/hello-android/target/dev/libmain.so"
mkdir -p "$work/lib" "$work/classes" "$work/home"
cc -shared -fPIC -O1 -o "$work/lib/libandroid.so" "$here/hostcheck/fakeandroid.c"
cp "$work/lib/libandroid.so" "$work/lib/liblog.so"
java_home=$(dirname "$(dirname "$(readlink -f "$(command -v javac)")")")
cc -shared -fPIC -O1 -I"$java_home/include" -I"$java_home/include/linux" -o "$work/lib/libdovyjni.so" \
    "$here/jni/dovyjni.c" -L"$work/lib" -landroid -ldl
javac -d "$work/classes" "$here/java/cc/dovy/ui/DovyNative.java" "$here/hostcheck/cc/dovy/ui/HostCheck.java"
status=0
LD_LIBRARY_PATH="$work/lib" FAKE_ANDROID_REPORT="$work/window.txt" \
    java -cp "$work/classes" cc.dovy.ui.HostCheck "$work/report.txt" "$lib" "$work/home" "$work/lib/libdovyjni.so" 2>"$work/stderr.txt" || status=$?
cat "$work/report.txt"
echo "--- window"
cat "$work/window.txt" 2>/dev/null || true
# Frames reached the window on the CPU, before the surface went and after
# it came back; the first window's reference was let go, the second kept.
posted=$(sed -n 's/^posted //p' "$work/window.txt" 2>/dev/null || echo 0)
released=$(sed -n 's/^released //p' "$work/window.txt" 2>/dev/null || echo 0)
refs=$(sed -n 's/^refs //p' "$work/window.txt" 2>/dev/null || echo 0)
if [ "${posted:-0}" -lt 2 ] || [ "${released:-0}" != 1 ] || [ "${refs:-0}" != 1 ]; then
    echo "FAIL the window: $posted frames posted, $released released, $refs held (2+, 1, 1 expected)"
    status=1
fi
if [ "$status" != 0 ]; then
    echo "--- stderr"
    cat "$work/stderr.txt"
    exit "$status"
fi
echo "--- the application's own check"
LD_LIBRARY_PATH="$work/lib" FAKE_ANDROID_REPORT="$work/window2.txt" \
    java -cp "$work/classes" cc.dovy.ui.HostCheck "$work/self.txt" "$lib" "$work/home" "$work/lib/libdovyjni.so" selftest \
    2>"$work/stderr.txt" || status=$?
cat "$work/self.txt"
grep -q "dovy-ui-test: passed" "$work/self.txt" || status=1
if [ "$status" != 0 ]; then
    echo "--- stderr"
    cat "$work/stderr.txt"
fi
exit "$status"
