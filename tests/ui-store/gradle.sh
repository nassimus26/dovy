#!/bin/sh
# Copyright (c) 2026 Nassim MOUALEK
# SPDX-License-Identifier: MIT OR Apache-2.0

# Stands in for Gradle and the Android plugin in ui_store.rs: "builds" the
# bundle kept beside the project's files, signed as store-signing.gradle
# asks through the environment.
set -eu
[ "$1" = -I ] && [ -f "$2" ] && [ "$3" = bundleRelease ]
mkdir -p app/build/outputs/bundle/release
jarsigner -keystore "$DOVY_STORE_KEY" -storepass "$DOVY_ANDROID_STORE_PASS" -keypass "$DOVY_ANDROID_KEY_PASS" \
    -signedjar app/build/outputs/bundle/release/app-release.aab unsigned.aab "${SIGN_AS:-$DOVY_STORE_ALIAS}" > /dev/null
