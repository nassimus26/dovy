#!/bin/bash
# Copyright (c) 2026 Nassim MOUALEK
# SPDX-License-Identifier: MIT OR Apache-2.0

# Dovy-UI's example on an Android emulator, with Vulkan and with the CPU,
# and its bundle for the store, signed with a key made for this run alone.
# On Linux with KVM, an Android SDK with an NDK, and a JDK, or on one of
# GitHub's machines, which have them:
#
#   gh workflow run ci.yml --ref BRANCH -f target=linux-x64 \
#       -f probe='products/ui/tools/android-checks.sh'
#
# ANDROID_IMAGE names the system image, installed when it is missing; its
# licence has to be accepted already. Names as arguments run only those:
# vulkan, cpu, store.
set -u
root=$(cd "$(dirname "$0")/../../.." && pwd)
cd "$root"
want=${*:-vulkan cpu store}
sdk=${ANDROID_HOME:?set ANDROID_HOME}
image=${ANDROID_IMAGE:-system-images;android-35;google_apis;x86_64}
PATH="$sdk/cmdline-tools/latest/bin:$sdk/platform-tools:$sdk/emulator:$root/target/release:$PATH"
export PATH
rustup target add x86_64-linux-android aarch64-linux-android || exit 1
DOVY_RUNTIME_TARGETS=x86_64-linux-android,aarch64-linux-android cargo build --release -p dovy_cli || exit 1

results=""
failed=0
part() {
    local name=$1 limit=$2 end start
    shift 2
    case " $want " in *" $name "*) ;; *) return ;; esac
    echo "::group::$name"
    start=$(date +%s)
    if timeout "$limit" "$@"; then end=ok; else end=FAILED; failed=1; fi
    echo "::endgroup::"
    results="$results$name: $end, $(($(date +%s) - start)) s
"
}

work=$(mktemp -d)
emulator=""
stop() {
    [ -z "$emulator" ] || kill "$emulator" 2>/dev/null
    rm -rf "${work:?}"
}
trap stop EXIT

case " $want " in *" vulkan "* | *" cpu "*)
    products/ui/shell-android/apk.sh -a x86_64 || exit 1
    [ -w /dev/kvm ] || sudo chmod 666 /dev/kvm || { echo "no KVM: the emulator would be too slow"; exit 1; }
    [ -d "$sdk/emulator" ] && [ -d "$sdk/$(echo "$image" | tr ';' /)" ] || sdkmanager --install emulator "$image" </dev/null >"$work/sdk.log" 2>&1 || { tail -20 "$work/sdk.log"; exit 1; }
    ANDROID_AVD_HOME="$work/avd"
    export ANDROID_AVD_HOME
    mkdir -p "$ANDROID_AVD_HOME"
    echo no | avdmanager create avd -n dovy -k "$image" -d pixel_6 >/dev/null || exit 1
    emulator -avd dovy -no-window -no-audio -no-boot-anim -no-snapshot -gpu swiftshader_indirect -memory 4096 >"$work/emulator.log" 2>&1 &
    emulator=$!
    timeout 420 adb wait-for-device shell 'while [ "$(getprop sys.boot_completed)" != 1 ]; do sleep 2; done' || { echo "the emulator did not start"; tail -30 "$work/emulator.log"; exit 1; }
    adb shell 'getprop ro.build.version.release; getprop ro.product.model'
    ;;
esac
part vulkan 400 products/ui/shell-android/emulator-check.sh
part cpu 400 env DOVY_UI_RENDERER=cpu products/ui/shell-android/emulator-check.sh

store() {
    local pass
    pass=$(head -c 24 /dev/urandom | base64 | tr -dc 'a-zA-Z0-9')
    keytool -genkeypair -keystore "$work/upload.jks" -alias upload -keyalg RSA -keysize 2048 -validity 2 \
        -dname "CN=Dovy check" -storepass "$pass" -keypass "$pass" >/dev/null 2>&1 || return 1
    # The Android plugin the example names refuses Gradle 9.6 and later: one
    # it takes, through a wrapper of this run's own.
    mkdir -p "$work/gradle" && (cd "$work/gradle" && touch settings.gradle.kts && gradle -q wrapper --gradle-version 8.14.3) || return 1
    # And a Java that Gradle runs on: GitHub's machines have several, and
    # name each.
    local jdk=${JAVA_HOME_21_X64:-${JAVA_HOME_17_X64:-${JAVA_HOME:-}}}
    if [ -n "$jdk" ]; then
        export JAVA_HOME=$jdk PATH="$jdk/bin:$PATH"
    fi
    java -version
    GRADLE="$work/gradle/gradlew" DOVY_ANDROID_STORE_PASS=$pass products/ui/shell-android/store.sh -k "$work/upload.jks"
}
export -f store
export work
part store 1500 bash -c store
echo "android-checks.sh:"
printf '%s' "$results"
exit $failed
