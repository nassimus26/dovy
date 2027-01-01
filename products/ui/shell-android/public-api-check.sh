#!/bin/sh
# Copyright (c) 2026 Nassim MOUALEK
# SPDX-License-Identifier: MIT OR Apache-2.0
#
# Checks that the shell uses Android's public API only (PublicApiCheck.java):
# compiles its classes against Robolectric's android-all jar of Android 16
# and resolves every framework class, field and method they use against the
# public API stubs of Android 4.1 (API 16), com.google.android:android:4.1.1.4,
# or against api-since-17.txt for what later levels added. Both jars come
# from Maven Central, fetched once into ~/.cache/dovy and checked against
# their SHA-1.
#
#   products/ui/shell-android/public-api-check.sh [CLASSES_DIR]
#
# With CLASSES_DIR, checks those classes instead of the shell's.
set -eu
here=$(cd "$(dirname "$0")" && pwd)
cache=${XDG_CACHE_HOME:-$HOME/.cache}/dovy
mkdir -p "$cache"
fetch() { # url file sha1
    if [ ! -f "$2" ]; then
        curl -fsSL -o "$2.part" "$1"
        mv "$2.part" "$2"
    fi
    if [ "$(sha1sum "$2" | cut -d' ' -f1)" != "$3" ]; then
        echo "public-api-check.sh: $2 is not the jar it should be (SHA-1)" >&2
        rm -f "$2"
        exit 1
    fi
}
all_version=16-robolectric-13921718-2
all=$cache/android-all-$all_version.jar
fetch "https://repo1.maven.org/maven2/org/robolectric/android-all/$all_version/android-all-$all_version.jar" "$all" 3dfbe85d3b4f62d5304efb59dfb740efc8bb07f9
stubs=$cache/android-4.1.1.4.jar
fetch "https://repo1.maven.org/maven2/com/google/android/android/4.1.1.4/android-4.1.1.4.jar" "$stubs" 3fb039385e71e9aa2ba547ea9ea8caa34a4ffac7
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
classes=${1:-}
if [ -z "$classes" ]; then
    classes=$work/classes
    javac -nowarn -source 11 -target 11 -Xlint:-options -cp "$all" -d "$classes" "$here"/java/cc/dovy/ui/*.java
    java "$here/PublicApiCheck.java" "$classes" "$stubs" "$all" "$here/api-since-17.txt"
else
    java "$here/PublicApiCheck.java" "$classes" "$stubs" "$all" "$here/api-since-17.txt" --other
fi
