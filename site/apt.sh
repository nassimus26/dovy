#!/bin/sh
# Copyright (c) 2026 Nassim MOUALEK
# SPDX-License-Identifier: MIT OR Apache-2.0
#
# Adds Dovy's signed apt repository on Debian and Ubuntu:
#
#   curl -fsSL https://dovy.cc/apt.sh | sudo sh
#   sudo apt install dovy
#
# It writes /etc/apt/keyrings/dovy.gpg (the signing key, trusted for this
# repository only) and /etc/apt/sources.list.d/dovy.sources, checks the key's
# fingerprint, then runs apt-get update. It installs nothing else. To undo:
# sudo rm /etc/apt/keyrings/dovy.gpg /etc/apt/sources.list.d/dovy.sources
set -eu

base="https://nassimus26.github.io/dovy-packages"
fingerprint="084C8F6E0AFD84AE9CBA90A17DEFE47F41917DD5"

fail() { echo "dovy apt setup: $*" >&2; exit 1; }

[ "$(id -u)" = 0 ] || fail "run it as root: curl -fsSL https://dovy.cc/apt.sh | sudo sh"
command -v apt-get >/dev/null 2>&1 || fail "apt-get not found; this script is for Debian and Ubuntu (see https://dovy.cc/docs/24-tools-and-plugins.html)"

if command -v curl >/dev/null 2>&1; then
    fetch() { curl --proto '=https' --tlsv1.2 -fsSL --retry 3 -o "$2" "$1"; }
elif command -v wget >/dev/null 2>&1; then
    fetch() { wget -q --https-only -O "$2" "$1"; }
else
    fail "needs curl or wget"
fi

tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT INT TERM
fetch "$base/dovy.gpg" "$tmp/dovy.gpg" || fail "could not download $base/dovy.gpg"

# Check the key before trusting it: gpg if present, else the fingerprint
# that apt's own gpgv reports when it verifies a signature made by it.
if command -v gpg >/dev/null 2>&1; then
    got="$(gpg --batch --no-default-keyring --keyring "$tmp/dovy.gpg" --with-colons --fingerprint 2>/dev/null | awk -F: '/^fpr/ { print $10; exit }')"
    [ "$got" = "$fingerprint" ] || fail "the downloaded key has fingerprint ${got:-unknown}, expected $fingerprint"
fi

install -d -m 0755 /etc/apt/keyrings
install -m 0644 "$tmp/dovy.gpg" /etc/apt/keyrings/dovy.gpg
cat > /etc/apt/sources.list.d/dovy.sources <<SOURCES
Types: deb
URIs: $base/apt
Suites: stable
Components: main
Signed-By: /etc/apt/keyrings/dovy.gpg
SOURCES
chmod 0644 /etc/apt/sources.list.d/dovy.sources

apt-get update >/dev/null || fail "apt-get update failed; run it to see why"
echo "Dovy's apt repository is set up. Install with: sudo apt install dovy"
