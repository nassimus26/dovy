#!/bin/sh
# Copyright (c) 2026 Nassim MOUALEK
# SPDX-License-Identifier: MIT OR Apache-2.0

# The macOS shell in real windows, run on a Mac, from anywhere. (`dovy
# test` cannot: tests run off the main thread, where AppKit refuses
# windows.) First the hello-mac window with the Metal renderer and the
# Metal API validation layer for two seconds: it fails unless Metal drew it
# within one level of the reference rasterizer. Then `check/`, once on the
# CPU and once on Metal: input, clipboard, input methods, menus, dialogs,
# drag and drop, accessibility, the safe area, embedding, and the window on
# each screen, drawn and shown at its density. The windows stay under the
# others and take no focus, the clipboard is one of the checks' own, the dialogs open
# in a temporary folder and close by themselves, and no privacy permission
# is needed. DOVY_CHECK_ONLY=menus,drag runs some of them. One runs only by
# name, since it takes the screen for some seconds: full screen beside a
# camera housing (DOVY_UI_ACTIVATE=1 DOVY_CHECK_ONLY=fullscreen, in check/).
set -e
cd "$(dirname "$0")/../examples/hello-mac"
DOVY=${DOVY:-dovy}
DOVY_UI_ACTIVATE=0
export DOVY_UI_ACTIVATE
out=$(env -u DOVY_UI_RENDERER MTL_DEBUG_LAYER=1 DOVY_UI_EXIT_AFTER=2 "$DOVY" run 2>&1 | grep -v 'MIR verifier')
echo "$out" | tail -3
echo "$out" | grep -q '^renderer metal, [1-9]' || { echo "check.sh: the window was not drawn by Metal"; exit 1; }
echo "$out" | grep -Eq 'by at most [01]$' || { echo "check.sh: Metal's frame is more than one level off"; exit 1; }
cd "../../shell-macos/check"
DOVY_CHECK_DIR=$(mktemp -d)
DOVY_UI_PASTEBOARD="dovy.check.$$"
export DOVY_CHECK_DIR DOVY_UI_PASTEBOARD
trap 'rmdir "$DOVY_CHECK_DIR"' EXIT
bad=
for renderer in cpu metal; do
    DOVY_UI_RENDERER=$renderer MTL_DEBUG_LAYER=1 "$DOVY" run || bad="$bad $renderer"
done
[ -z "$bad" ] || { echo "check.sh: failed with$bad"; exit 1; }
echo "check.sh: ok"
