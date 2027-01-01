#!/bin/sh
# Copyright (c) 2026 Nassim MOUALEK
# SPDX-License-Identifier: MIT OR Apache-2.0

# The iOS shell's test in the Simulator: bundles hello-ios, installs it on
# the booted simulator (or boots an iPhone, and shuts it down after), and
# launches it with DOVY_UI_TEST=1 and the Metal validation layer. The app
# draws through Metal on its CAMetalLayer, compares its frame with the
# reference rasterizer's, taps the button, taps the field and types into it
# through UIKit's insertText:, composes and commits through
# setMarkedText:selectedRange: and unmarkText, puts dictation's result in
# with replaceRange:withText:, asks caretRectForPosition:, reads the
# elements VoiceOver reads and activates the button through them, checks
# the pinch, pan and long-press recognisers and sends their actions, then is sent to the background (Settings is
# launched) and brought back, and exits 0 only when the frame is within two
# levels, the tap reached the button, the keyboard came up for the field,
# the text reached it and the renderer was suspended and resumed.
set -e
here=$(cd "$(dirname "$0")" && pwd)
app=$("$here/bundle.sh" "$here/../examples/hello-ios" ios-arm64-sim)
booted=$(xcrun simctl list devices booted | sed -n 's/.*(\([0-9A-F-]\{36\}\)) (Booted).*/\1/p' | head -1)
started=""
if [ -z "$booted" ]; then
    booted=$(xcrun simctl list devices available | grep -m1 'iPhone' | sed -n 's/.*(\([0-9A-F-]\{36\}\)).*/\1/p')
    [ -n "$booted" ] || { echo "sim-check.sh: no iPhone simulator"; exit 1; }
    xcrun simctl boot "$booted"
    started=1
fi
id=$(/usr/libexec/PlistBuddy -c 'Print CFBundleIdentifier' "$app/Info.plist")
xcrun simctl install "$booted" "$app"
log="$here/target/sim-check.log"
mkdir -p "$here/target"
SIMCTL_CHILD_DOVY_UI_TEST=1 SIMCTL_CHILD_MTL_DEBUG_LAYER=1 \
    xcrun simctl launch --console-pty --terminate-running-process "$booted" "$id" 2>&1 | tr -d '\r' > "$log" &
pid=$!
wait_for() {
    n=0
    while kill -0 $pid 2>/dev/null && ! grep -q "$1" "$log" && [ $n -lt 60 ]; do
        sleep 1
        n=$((n + 1))
    done
}
wait_for 'dovy-ui-test: waiting for the background'
# The lifecycle: Settings in front sends the app to the background, and
# launching it again brings it back.
xcrun simctl launch "$booted" com.apple.Preferences > /dev/null
sleep 2
xcrun simctl launch "$booted" "$id" > /dev/null
wait_for 'dovy-ui-test: \(passed\|failed\)'
xcrun simctl terminate "$booted" com.apple.Preferences 2>/dev/null || true
kill $pid 2>/dev/null || true
xcrun simctl terminate "$booted" "$id" 2>/dev/null || true
[ -n "$started" ] && xcrun simctl shutdown "$booted"
grep 'dovy-ui\|error\|assert' "$log" || true
grep -q 'dovy-ui-test: renderer metal' "$log" || { echo "sim-check.sh: the frame was not drawn by Metal"; exit 1; }
grep -Eq 'by at most [012]$' "$log" || { echo "sim-check.sh: Metal's frame is more than two levels off"; exit 1; }
grep -q 'dovy-ui-test: tap reached the button' "$log" || { echo "sim-check.sh: the tap did not reach the button"; exit 1; }
grep -q 'dovy-ui-test: keyboard up, typed text reached' "$log" || { echo "sim-check.sh: the keyboard or typed text failed"; exit 1; }
grep -q 'dovy-ui-test: composition shown, committed; dictation inserted; caret in the field' "$log" || { echo "sim-check.sh: text input with composition failed"; exit 1; }
grep -q 'dovy-ui-test: the spinner turned while the program was busy' "$log" || { echo "sim-check.sh: the spinner stopped while the program was busy"; exit 1; }
grep -q 'dovy-ui-test: VoiceOver reads .* as expected; activate clicked' "$log" || { echo "sim-check.sh: VoiceOver's elements failed"; exit 1; }
grep -q 'dovy-ui-test: gestures recognisers attached; pinch, pan and long press reached the element' "$log" || { echo "sim-check.sh: gestures failed"; exit 1; }
grep -q 'dovy-ui-test: passed' "$log" || { echo "sim-check.sh: the lifecycle check failed"; exit 1; }
echo "sim-check.sh: ok"
