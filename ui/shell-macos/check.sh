#!/bin/sh
# Copyright (c) 2026 Nassim MOUALEK
# SPDX-License-Identifier: MIT OR Apache-2.0

# Opens the hello-mac window with the Metal renderer and the Metal API
# validation layer for two seconds, and fails unless Metal drew it within
# one level of the reference rasterizer. Run on a Mac, from anywhere.
# (`dovy test` cannot: tests run off the main thread, where AppKit
# refuses windows.)
set -e
cd "$(dirname "$0")/../examples/hello-mac"
DOVY=${DOVY:-dovy}
DOVY_UI_ACTIVATE=0
export DOVY_UI_ACTIVATE
out=$(DOVY_UI_RENDERER=metal MTL_DEBUG_LAYER=1 DOVY_UI_EXIT_AFTER=2 "$DOVY" run 2>&1 | grep -v 'MIR verifier')
echo "$out" | tail -3
echo "$out" | grep -q '^renderer metal, [1-9]' || { echo "check.sh: the window was not drawn by Metal"; exit 1; }
echo "$out" | grep -Eq 'by at most [01]$' || { echo "check.sh: Metal's frame is more than one level off"; exit 1; }
echo "check.sh: ok"
