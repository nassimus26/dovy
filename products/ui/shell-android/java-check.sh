#!/bin/sh
# Copyright (c) 2026 Nassim MOUALEK
# SPDX-License-Identifier: MIT OR Apache-2.0
#
# Compiles every Java class of the shell (java/cc/dovy/ui, the
# instrumentation included) against Android's framework classes, where
# host-check.sh compiles only DovyNative: against the SDK's android.jar
# when one is named, else against Robolectric's android-all jar of
# Android 16 from Maven Central (about 200 MB, fetched once into
# ~/.cache/dovy and checked against its SHA-1). android-all holds the
# hidden classes too, so it shows that the shell agrees with the
# framework, not that it uses public API only; android.jar shows both.
#
#   products/ui/shell-android/java-check.sh [android.jar]
set -eu
here=$(cd "$(dirname "$0")" && pwd)
jar=${1:-}
if [ -z "$jar" ]; then
    version=16-robolectric-13921718-2
    sha1=3dfbe85d3b4f62d5304efb59dfb740efc8bb07f9
    cache=${XDG_CACHE_HOME:-$HOME/.cache}/dovy
    jar=$cache/android-all-$version.jar
    if [ ! -f "$jar" ]; then
        mkdir -p "$cache"
        curl -fsSL -o "$jar.part" "https://repo1.maven.org/maven2/org/robolectric/android-all/$version/android-all-$version.jar"
        mv "$jar.part" "$jar"
    fi
    if [ "$(sha1sum "$jar" | cut -d' ' -f1)" != "$sha1" ]; then
        echo "java-check.sh: $jar is not the android-all jar it should be (SHA-1)" >&2
        rm -f "$jar"
        exit 1
    fi
fi
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
javac -nowarn -source 11 -target 11 -Xlint:-options -cp "$jar" -d "$work" "$here"/java/cc/dovy/ui/*.java
count=$(find "$work" -name '*.class' | wc -l)
echo "java-check.sh: the shell's classes compile against $(basename "$jar") ($count classes)"
