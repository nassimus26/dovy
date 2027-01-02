#!/bin/sh
# Copyright (c) 2026 Nassim MOUALEK
# SPDX-License-Identifier: MIT OR Apache-2.0

# The App Bundle Google Play takes, made by Gradle from an Android Studio
# project that uses the plugin dev.dovy.android, with the Dovy code built
# with --release for each ABI, signed with the upload key and checked:
#
#   store.sh -k upload.jks [-a ALIAS] [-b "arm64-v8a x86_64"] [project-dir]
#
#   -k  the keystore with the upload key (Play Console > App integrity).
#       A new one:
#       keytool -genkeypair -keystore upload.jks -alias upload \
#           -keyalg RSA -keysize 4096 -validity 10000
#   -a  the key's alias (default upload)
#   -b  the ABIs the bundle must hold (default: "arm64-v8a x86_64")
#
# The passwords come from DOVY_ANDROID_STORE_PASS and DOVY_ANDROID_KEY_PASS
# (default: the store's). The project is products/ui/examples/hello-android/android
# unless named. Needs a JDK, Gradle (the project's own gradlew, or GRADLE,
# default gradle), an Android SDK (ANDROID_HOME) and an NDK, as apk.sh does.
# Prints the bundle's path; apk.sh -b makes one without Gradle.
set -eu
fail() { echo "store.sh: $*" >&2; exit 1; }
here=$(cd "$(dirname "$0")" && pwd)
key=
alias=upload
abis="arm64-v8a x86_64"
while getopts k:a:b: opt; do
    case $opt in
        k) key=$OPTARG ;;
        a) alias=$OPTARG ;;
        b) abis=$OPTARG ;;
        *) sed -n '5,25p' "$0" | sed 's/^# \{0,1\}//' >&2; exit 2 ;;
    esac
done
shift $((OPTIND - 1))
[ -n "$key" ] || fail "no upload key: give -k upload.jks (this script's first lines say how to make one)"
[ -f "$key" ] || fail "no keystore at $key"
key=$(cd "$(dirname "$key")" && pwd)/$(basename "$key")
[ -n "${DOVY_ANDROID_STORE_PASS:-}" ] || fail "set DOVY_ANDROID_STORE_PASS to the password of $key"
storepass=$DOVY_ANDROID_STORE_PASS
keypass=${DOVY_ANDROID_KEY_PASS:-$storepass}
command -v keytool > /dev/null || fail "no JDK: keytool is not on the PATH"
keytool -list -keystore "$key" -storepass "$storepass" -alias "$alias" > /dev/null 2>&1 ||
    fail "$key does not open with that password, or has no key named $alias"
project=$(cd "${1:-$here/../examples/hello-android/android}" && pwd)
sdk=${ANDROID_HOME:-${ANDROID_SDK_ROOT:-$HOME/Android/Sdk}}
[ -d "$sdk/platforms" ] || fail "no Android SDK at $sdk (set ANDROID_HOME)"
export ANDROID_HOME="$sdk"
gradle=${GRADLE:-gradle}
[ ! -x "$project/gradlew" ] || gradle="$project/gradlew"

# The key reaches the build through store-signing.gradle and the
# environment, not the command line, which other users of the machine can
# read.
export DOVY_STORE_KEY="$key" DOVY_STORE_ALIAS="$alias" DOVY_ANDROID_KEY_PASS="$keypass"
(cd "$project" && "$gradle" -I "$here/store-signing.gradle" bundleRelease) || fail "Gradle did not make the bundle"
bundle=$(find "$project" -path '*outputs/bundle/release/*.aab' -print | head -1)
[ -n "$bundle" ] || fail "Gradle made no bundle under $project"
python3 "$here/aab-check.py" "$bundle" $abis || fail "the bundle is not what Google Play takes"
print_of() { sed -n 's/.*SHA256: *//p' | head -1; }
mine=$(keytool -list -v -keystore "$key" -storepass "$storepass" -alias "$alias" 2> /dev/null | print_of)
its=$(keytool -printcert -jarfile "$bundle" 2> /dev/null | print_of)
[ "$mine" = "$its" ] || fail "the bundle is signed with another key than $alias: does the project set its own?"
echo "store.sh: $bundle, signed with $alias of $key"
