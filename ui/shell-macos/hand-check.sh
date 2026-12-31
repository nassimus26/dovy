#!/bin/sh
# Copyright (c) 2026 Nassim MOUALEK
# SPDX-License-Identifier: MIT OR Apache-2.0

# What check.sh cannot do, since it needs a permission and takes the pointer
# for a minute: the macOS shell used from other processes, as a person, a
# screen reader and another program use it. On a Mac, hands off meanwhile:
#
#   ui/shell-macos/hand-check.sh                 all of it
#   ui/shell-macos/hand-check.sh input drag      some of it
#
#   input      real events: a click presses the button, typed keys reach the
#              field, accents included
#   voiceover  the elements as VoiceOver reads them, and their action; then
#              VoiceOver itself says the button's name (this last part needs
#              "Allow VoiceOver to be controlled with AppleScript", in
#              VoiceOver Utility, and is left out without it)
#   drag       an element's text and its file dropped in another program's
#              window
#   notch      in full screen on a screen with a notch, the content starts
#              under it (left out, and said so, on a screen without one)
#
# The terminal needs System Settings > Privacy & Security > Accessibility.
# Each part prints `NAME: ok`, or what came instead; the last line is
# `hand-check.sh: ok` when every part asked for passed.
set -u
fail() { echo "hand-check.sh: $*" >&2; exit 1; }
parts=${*:-input voiceover drag notch}
for p in $parts; do
    case $p in
        input | voiceover | drag | notch) ;;
        *) fail "no part named $p (input, voiceover, drag, notch)" ;;
    esac
done
[ "$(uname)" = Darwin ] || fail "it runs on a Mac: this is $(uname)"
command -v swiftc > /dev/null || fail "no swiftc: install Xcode or its command line tools (xcode-select --install)"
here=$(cd "$(dirname "$0")" && pwd)
DOVY=${DOVY:-dovy}
tmp=$(mktemp -d)
app=
other=
finish() {
    [ -z "$app" ] || kill "$app" 2> /dev/null
    [ -z "$other" ] || kill "$other" 2> /dev/null
    rm -f "$tmp/hand" "$tmp/window" "$tmp/log" "$tmp/drops"
    rmdir "$tmp" 2> /dev/null
}
trap finish EXIT
swiftc -O -o "$tmp/hand" "$here/hand/hand.swift" || fail "hand.swift does not compile"
hand() { "$tmp/hand" "$@"; }
hand trusted || fail "allow this terminal under System Settings > Privacy & Security > Accessibility, then run it again"
"$DOVY" build -o "$tmp/window" "$here/hand" > /dev/null || fail "the window does not build"
"$tmp/window" > "$tmp/log" 2>&1 &
app=$!

# Waits up to five seconds for a line of the window's.
said() {
    n=0
    while [ $n -lt 50 ]; do
        grep -qF "$1" "$tmp/log" && return 0
        sleep 0.1
        n=$((n + 1))
    done
    echo "  expected: $1" >&2
    echo "  the window said:" >&2
    tail -5 "$tmp/log" | sed 's/^/    /' >&2
    return 1
}
said ready || fail "the window did not open"
sleep 0.5

input() {
    hand click $(hand find $app "Press me") && said "pressed 1" || return 1
    hand click $(hand find $app "Name") && hand type "Zoé 日本" && said "text Zoé 日本"
}

voiceover() {
    hand tree $app > "$tmp/drops"
    for want in "AXButton | Press me" "AXTextField | Name" "AXButton | Drag text"; do
        grep -qF "$want" "$tmp/drops" || { echo "  no \"$want\" among:" >&2; sed 's/^/    /' "$tmp/drops" >&2; return 1; }
    done
    rm -f "$tmp/drops"
    before=$(grep -c '^pressed' "$tmp/log")
    hand press $app "Press me" && said "pressed $((before + 1))" || return 1
    /System/Library/CoreServices/VoiceOver.app/Contents/MacOS/VoiceOver > /dev/null 2>&1 &
    vo=$!
    sleep 4
    if ! osascript -e 'tell application "VoiceOver" to get content of last phrase' > /dev/null 2>&1; then
        kill $vo 2> /dev/null
        echo "  VoiceOver itself: left out, AppleScript may not control it (VoiceOver Utility > General)"
        return 0
    fi
    hand click $(hand find $app "Name")
    heard=
    n=0
    while [ $n -lt 12 ]; do
        heard="$heard
$(osascript -e 'tell application "VoiceOver"
            tell vo cursor to move left
            delay 0.7
            return content of last phrase
        end tell' 2> /dev/null)"
        case $heard in *"Press me"*button*) break ;; esac
        n=$((n + 1))
    done
    osascript -e 'tell application "VoiceOver" to quit' > /dev/null 2>&1 || kill $vo 2> /dev/null
    case $heard in
        *"Press me"*button*) echo "  VoiceOver said: Press me, button" ;;
        *) echo "  VoiceOver did not say \"Press me ... button\", but:$heard" >&2; return 1 ;;
    esac
}

drag() {
    : > "$tmp/drops"
    hand target 900 200 260 260 "$tmp/drops" &
    other=$!
    sleep 1.5
    hand drag $(hand find $app "Drag text") 1030 330
    sleep 1
    hand drag $(hand find $app "Drag files") 1030 330
    sleep 1
    kill $other
    other=
    got=$(cat "$tmp/drops")
    want="text a book, « un livre »
file /tmp/dovy hand.txt"
    [ "$(echo "$got" | head -2)" = "$want" ] || { echo "  expected:
$want
  the other program got:
$got" >&2; return 1; }
    ! grep -q '^clicked' "$tmp/log" || { echo "  the drags also clicked" >&2; return 1; }
}

notch() {
    high=$(hand notch)
    if [ "$high" -eq 0 ]; then
        echo "  this screen has no notch: not checked"
        return 0
    fi
    hand full $app on || return 1
    sleep 3
    ok=0
    line=$(grep '^safe area' "$tmp/log" | tail -1)
    echo "  the notch takes $high; the window says: $line"
    safe=$(echo "$line" | sed 's/^safe area \([0-9]*\).*/\1/')
    top=$(echo "$line" | sed 's/.*content at \([0-9]*\).*/\1/')
    [ "$safe" = "$high" ] && [ "$top" -ge "$high" ] || { echo "  the content is not under the notch" >&2; ok=1; }
    hand full $app off
    sleep 3
    grep '^safe area' "$tmp/log" | tail -1 | grep -q '^safe area 0' || { echo "  the safe area stayed after full screen" >&2; ok=1; }
    return $ok
}

bad=0
for p in $parts; do
    if $p; then echo "$p: ok"; else echo "$p: FAILED"; bad=1; fi
done
[ $bad -eq 0 ] || exit 1
echo "hand-check.sh: ok"
