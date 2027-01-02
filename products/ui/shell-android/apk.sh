#!/bin/sh
# Copyright (c) 2026 Nassim MOUALEK
# SPDX-License-Identifier: MIT OR Apache-2.0
#
# Builds a Dovy-UI application for Android into an APK, or with -b an
# Android App Bundle for Google Play, without Gradle: the Dovy package (a [lib] type = "c" whose dovy_android_main calls
# uishellandroid.run) with dovy build for each ABI, the shell's JNI glue
# (jni/dovyjni.c) with the NDK's clang, the shell's Java classes with javac
# and d8, the manifest (AndroidManifest.xml here) with aapt2, then zipalign
# (16 KiB pages) and apksigner; for a bundle, aapt2's proto format,
# bundletool (BUNDLETOOL, its jar) and jarsigner. Without -k, an APK is
# signed with a debug key (~/.dovy/android-debug.keystore, made once); with
# -k, the APK or the bundle is signed with that keystore, the upload key of
# Play App Signing for a bundle: its alias DOVY_ANDROID_KEY_ALIAS (default
# upload), its passwords DOVY_ANDROID_STORE_PASS and DOVY_ANDROID_KEY_PASS
# (default the store's). aab-check.py checks a bundle's layout. Android
# Studio projects use the Gradle plugin instead (editors/gradle-android).
#
# -L takes the application's library, built already, for the one ABI -a
# names, and -d makes an APK that may be debugged: `dovy run --target
# android-x64` uses both (30.8).
#
#   products/ui/shell-android/apk.sh [-d] [-L lib.so] [-p cc.dovy.hello] [-a x86_64] [-a arm64-v8a] [-r] [-b] [-k upload.jks] [-o app.apk] [package-dir]
#
# Needs an Android SDK (ANDROID_HOME or ANDROID_SDK_ROOT, with a platform
# and build-tools), an NDK (DOVY_ANDROID_NDK, ANDROID_NDK_HOME or the SDK's
# ndk directory, as dovy finds it), a JDK and dovy (DOVY, default dovy).
set -eu
here=$(cd "$(dirname "$0")" && pwd)
dovy=${DOVY:-dovy}
app=cc.dovy.hello
abis=
profile=dev
release=
out=
bundle=
keystore=
library=
debuggable=
while getopts p:a:rbk:o:L:d opt; do
    case $opt in
        p) app=$OPTARG ;;
        a) abis="$abis $OPTARG" ;;
        r) profile=release; release=--release ;;
        b) bundle=1 ;;
        k) keystore=$OPTARG ;;
        o) out=$OPTARG ;;
        L) library=$(cd "$(dirname "$OPTARG")" && pwd)/$(basename "$OPTARG") ;;
        d) debuggable=--debug-mode ;;
        *) sed -n '5,27p' "$0"; exit 2 ;;
    esac
done
shift $((OPTIND - 1))
pkg=$(cd "${1:-$here/../examples/hello-android}" && pwd)
abis=${abis:-x86_64 arm64-v8a}
name=$(sed -n '/^\[package\]/,/^\[/s/^name *= *"\(.*\)"/\1/p' "$pkg/dovy.toml" | head -1 | tr - _)
if [ -n "$bundle" ]; then
    out=${out:-$pkg/target/$name.aab}
    [ -f "${BUNDLETOOL:-}" ] || { echo "apk.sh: a bundle needs bundletool: set BUNDLETOOL to its jar" >&2; exit 1; }
    [ -n "$keystore" ] || { echo "apk.sh: a bundle for Google Play is signed with its upload key: give -k keystore" >&2; exit 1; }
else
    out=${out:-$pkg/target/$name.apk}
fi
alias=${DOVY_ANDROID_KEY_ALIAS:-upload}
storepass=${DOVY_ANDROID_STORE_PASS:-}
keypass=${DOVY_ANDROID_KEY_PASS:-$storepass}
if [ -n "$keystore" ] && [ -z "$storepass" ]; then
    echo "apk.sh: set DOVY_ANDROID_STORE_PASS for $keystore" >&2
    exit 1
fi

sdk=${ANDROID_HOME:-${ANDROID_SDK_ROOT:-$HOME/Android/Sdk}}
[ -d "$sdk/platforms" ] || { echo "apk.sh: no Android SDK at $sdk (set ANDROID_HOME)" >&2; exit 1; }
platform=$(ls -d "$sdk"/platforms/android-* | sort -V | tail -1)
tools=$(ls -d "$sdk"/build-tools/* | sort -V | tail -1)
api=${platform##*android-}
# A platform is named android-37.0 since API 37; the manifest takes 37.
api=${api%%.*}
ndk=${DOVY_ANDROID_NDK:-${ANDROID_NDK_HOME:-}}
if [ -z "$ndk" ] && [ -d "$sdk/ndk" ]; then
    ndk=$(ls -d "$sdk"/ndk/* | sort -V | tail -1)
fi
[ -n "$ndk" ] || { echo "apk.sh: no NDK (set DOVY_ANDROID_NDK or install one in $sdk/ndk)" >&2; exit 1; }
clang=$(ls "$ndk"/toolchains/llvm/prebuilt/*/bin/clang | head -1)

work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
mkdir -p "$work/apk" "$work/classes" "$work/dex"

for abi in $abis; do
    case $abi in
        arm64-v8a) target=android-arm64; triple=aarch64-linux-android26 ;;
        x86_64) target=android-x64; triple=x86_64-linux-android26 ;;
        *) echo "apk.sh: no Dovy target for the ABI $abi" >&2; exit 1 ;;
    esac
    mkdir -p "$work/apk/lib/$abi"
    if [ -n "$library" ]; then
        cp "$library" "$work/apk/lib/$abi/lib$name.so"
    else
        (cd "$pkg" && DOVY_ANDROID_NDK="$ndk" "$dovy" build --target "$target" $release)
        cp "$pkg/target/$target/$profile/lib$name.so" "$work/apk/lib/$abi/"
    fi
    "$clang" --target="$triple" -shared -fPIC -O2 -Wl,-z,max-page-size=16384 \
        -o "$work/apk/lib/$abi/libdovyjni.so" "$here/jni/dovyjni.c" -landroid -ldl -llog
done

javac -nowarn -source 11 -target 11 -Xlint:-options -cp "$platform/android.jar" -d "$work/classes" "$here"/java/cc/dovy/ui/*.java
"$tools/d8" --min-api 26 --lib "$platform/android.jar" --output "$work/dex" $(find "$work/classes" -name '*.class')
cp "$work/dex/classes.dex" "$work/apk/"

sed -e "s|<manifest |<manifest package=\"$app\" |" -e "s|android:targetPackage=\"[^\"]*\"|android:targetPackage=\"$app\"|" -e "s|android:value=\"main\"|android:value=\"$name\"|" \
    "$here/AndroidManifest.xml" > "$work/AndroidManifest.xml"
manifest_flags="--manifest $work/AndroidManifest.xml -I $platform/android.jar --min-sdk-version 26 --target-sdk-version $api --version-code 1 --version-name 0.1.0 $debuggable"
mkdir -p "$(dirname "$out")"
if [ -n "$bundle" ]; then
    # The base module: the manifest and resources in proto format, the dex and
    # the libraries in their folders; bundletool makes the bundle of it.
    "$tools/aapt2" link --proto-format -o "$work/proto.zip" $manifest_flags
    mkdir -p "$work/base/manifest" "$work/base/dex"
    (cd "$work/base" && unzip -q "$work/proto.zip" && mv AndroidManifest.xml manifest/)
    cp "$work/apk/classes.dex" "$work/base/dex/"
    cp -r "$work/apk/lib" "$work/base/lib"
    (cd "$work/base" && zip -qr "$work/base.zip" .)
    java -jar "$BUNDLETOOL" build-bundle --modules="$work/base.zip" --output="$work/app.aab"
    jarsigner -keystore "$keystore" -storepass "$storepass" -keypass "$keypass" -sigalg SHA256withRSA -digestalg SHA-256 \
        -signedjar "$out" "$work/app.aab" "$alias" >/dev/null
    python3 "$here/aab-check.py" "$out" $abis
    echo "Built $out ($abis), signed with $alias of $keystore"
    exit 0
fi
"$tools/aapt2" link -o "$work/base.apk" $manifest_flags
(cd "$work/apk" && zip -qr "$work/base.apk" .)
"$tools/zipalign" -P 16 -f 4 "$work/base.apk" "$work/aligned.apk"

if [ -n "$keystore" ]; then
    "$tools/apksigner" sign --ks "$keystore" --ks-key-alias "$alias" --ks-pass "pass:$storepass" --key-pass "pass:$keypass" \
        --out "$out" "$work/aligned.apk"
    echo "Built $out ($abis), signed with $alias of $keystore"
    exit 0
fi
debug=$HOME/.dovy/android-debug.keystore
if [ ! -f "$debug" ]; then
    mkdir -p "$(dirname "$debug")"
    keytool -genkeypair -keystore "$debug" -storepass android -keypass android -alias androiddebugkey \
        -keyalg RSA -keysize 2048 -validity 10000 -dname "CN=Android Debug,O=Android,C=US" >/dev/null 2>&1
fi
"$tools/apksigner" sign --ks "$debug" --ks-pass pass:android --out "$out" "$work/aligned.apk"
echo "Built $out ($abis)"
