#!/usr/bin/env bash
# Copyright (c) 2026 Nassim MOUALEK
# SPDX-License-Identifier: MIT OR Apache-2.0
#
# Build the IntelliJ plugin and attach it to a GitHub Release as
# dovy-intellij.zip (the name the download page on dovy.cc links to).
#
#     editors/release-intellij.sh v0.1.0
#
# Needs the Android Studio of editors/intellij/gradle.properties, a JDK 21+
# and the GitHub CLI signed in (`gh auth login`). The release workflow
# (.github/workflows/release.yml) builds everything else; runners cannot
# download Android Studio by version, so this part runs here.
#
# When the signing variables are set (CERTIFICATE_CHAIN, PRIVATE_KEY,
# PRIVATE_KEY_PASSWORD, as the IntelliJ Platform Gradle plugin reads them),
# the signed zip is attached instead. When PUBLISH_TOKEN is set too (a
# JetBrains Marketplace token of the vendor that owns `dev.dovy`), the plugin
# is also published to the Marketplace, where Android Studio and IntelliJ IDEA
# find it under Settings > Plugins and offer its updates.
set -euo pipefail

tag="${1:?usage: editors/release-intellij.sh TAG}"
root="$(cd "$(dirname "$0")/.." && pwd)"
cd "$root/editors/intellij"

if [ -n "${CERTIFICATE_CHAIN:-}" ] && [ -n "${PRIVATE_KEY:-}" ]; then
    ./gradlew --no-configuration-cache signPlugin
    zip="$(ls build/distributions/*-signed.zip | head -n 1)"
else
    ./gradlew --no-configuration-cache buildPlugin
    zip="$(ls build/distributions/*.zip | grep -v -- '-signed.zip$' | head -n 1)"
fi

out="$(mktemp -d)/dovy-intellij.zip"
cp "$zip" "$out"
gh release upload "$tag" "$out" --clobber --repo nassimus26/dovy
echo "Attached $(basename "$zip") to $tag as dovy-intellij.zip"

# The Marketplace token: PUBLISH_TOKEN, or the macOS Keychain item
# `dovy-jetbrains` (security add-generic-password -s dovy-jetbrains -a dovy -w).
if [ -z "${PUBLISH_TOKEN:-}" ] && command -v security >/dev/null 2>&1; then
    PUBLISH_TOKEN="$(security find-generic-password -s dovy-jetbrains -w 2>/dev/null || true)"
    export PUBLISH_TOKEN
fi
if [ -n "${PUBLISH_TOKEN:-}" ]; then
    ./gradlew --no-configuration-cache publishPlugin
    echo "Published $(basename "$zip") to the JetBrains Marketplace"
else
    echo "No PUBLISH_TOKEN: the JetBrains Marketplace is skipped"
fi
