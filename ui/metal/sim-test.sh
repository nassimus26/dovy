#!/bin/sh
# Copyright (c) 2026 Nassim MOUALEK
# SPDX-License-Identifier: MIT OR Apache-2.0

# Runs this package's tests inside the iOS Simulator, with the Metal API
# validation layer: the renderer offscreen against the reference
# rasterizer, on the Simulator's Metal. Uses the booted simulator, or boots
# one iPhone and shuts it down after. Needs a dovy carrying the
# ios-arm64-sim runtime (HANDOFF.md, "iOS targets").
set -e
cd "$(dirname "$0")"
DOVY=${DOVY:-dovy}
"$DOVY" test --target ios-arm64-sim --no-run 2>&1 | grep -v 'MIR verifier' | tail -1
sim=$(xcrun simctl list devices booted | grep -Eo '[0-9A-F-]{36}' | head -1)
ours=""
if [ -z "$sim" ]; then
    sim=$(xcrun simctl list devices available | grep iPhone | grep -Eo '[0-9A-F-]{36}' | head -1)
    xcrun simctl boot "$sim"
    ours=1
fi
set +e
# The program does not start in this directory there: it is told where the
# golden images are.
SIMCTL_CHILD_DOVY_GOLDENS="$PWD/goldens" SIMCTL_CHILD_MTL_DEBUG_LAYER=1 xcrun simctl spawn "$sim" "$PWD/target/test/ios-arm64-sim/uimetal_test" 2>&1 | tr -d '\001' > target/sim-test.log
status=$?
[ -n "$ours" ] && xcrun simctl shutdown "$sim"
grep -E '^(fail|failure)' target/sim-test.log
fails=$(grep -c '^fail ' target/sim-test.log)
passes=$(grep -c '^pass ' target/sim-test.log)
echo "sim-test.sh: $passes passed, $fails failed in the iOS Simulator (log: ui/metal/target/sim-test.log)"
[ "$status" -eq 0 ] && [ "$fails" -eq 0 ] && [ "$passes" -gt 0 ]
