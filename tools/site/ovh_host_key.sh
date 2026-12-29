#!/usr/bin/env bash
# Copyright (c) 2026 Nassim MOUALEK
# SPDX-License-Identifier: MIT OR Apache-2.0
#
# Makes lftp talk to dovy.cc's host only when it shows the key we expect.
# The workflows that upload run this before lftp:
#
#   OVH_HOST_KEY='ssh-ed25519 AAAA...' tools/site/ovh_host_key.sh
#
# OVH_HOST_KEY is the repository variable of that name (Settings, Secrets
# and variables, Actions, Variables): one or more lines, each a key's type
# and its Base64 text, as `ssh-keyscan` prints them without the host's name.
# Compare it with the fingerprint OVH gives before setting it. Without it
# nothing is uploaded: the password goes to no host that is not checked.
#
# ssh refuses another key before it asks for the password. All of the
# host's names (its cluster's, ftp.dovy.cc) share the one entry, `dovy-ovh`.
set -euo pipefail

known="${DOVY_KNOWN_HOSTS:-$HOME/.ssh/dovy_ovh_known_hosts}"
settings="${DOVY_LFTPRC:-$HOME/.lftprc}"

if [ -z "${OVH_HOST_KEY:-}" ]; then
    echo "Set the repository variable OVH_HOST_KEY to the SSH key of the host of dovy.cc, once OVH has confirmed it. Nothing was uploaded." >&2
    exit 1
fi

mkdir -p "$(dirname "$known")"
: > "$known"
while IFS= read -r line; do
    line="${line%$'\r'}"
    [ -n "$line" ] || continue
    if ! [[ "$line" =~ ^(ssh-ed25519|ssh-rsa|ecdsa-sha2-nistp(256|384|521))\ [A-Za-z0-9+/]+=*$ ]]; then
        echo "OVH_HOST_KEY: a line is not a key's type and its Base64 text" >&2
        exit 1
    fi
    echo "dovy-ovh $line" >> "$known"
done <<< "$OVH_HOST_KEY"
echo "The host must show one of these keys:"
ssh-keygen -lf "$known"

cat > "$settings" <<E2
set sftp:auto-confirm no
set sftp:connect-program "ssh -a -x -oStrictHostKeyChecking=yes -oHostKeyAlias=dovy-ovh -oUserKnownHostsFile=$known -oGlobalKnownHostsFile=/dev/null -oUpdateHostKeys=no"
E2
