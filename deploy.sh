#!/usr/bin/env bash
# Copyright (c) 2026 Nassim MOUALEK
# SPDX-License-Identifier: MIT OR Apache-2.0
#
# Publish the website in site/ to the web host over SFTP.
# The newsletter needs PHP 8.1+, PDO SQLite, sessions and outgoing PHP mail.
# PHP must be able to create .dovy-newsletter beside the published directory.
# The list lives outside the mirror. Sign in at /newsletter.php?admin with
# the link emailed to the site contact. Include /newsletter.php?unsubscribe
# in campaigns. Test with python3 tools/test_newsletter.py (local outbox).
# Downloads are counted by /download.php into .dovy-newsletter/downloads.sqlite
# (counters only, no address) and shown at /DvAdmin/?downloads; the country
# list is loaded from that page (needs PHP curl and zlib).
#
#     ./deploy.sh            stage the site and upload it
#     ./deploy.sh --dry-run  only stage it into target/site (open it with
#                            `python3 -m http.server -d target/site`)
#     ./deploy.sh --local    the same (kept so the old habit still works)
#
# It always publishes the latest main from GitHub, whatever this folder has
# checked out: it fetches origin/main into a temporary worktree and runs from
# there, so an old checkout never uploads old pages over new ones. Every
# change under site/ that this folder has not committed goes on top of the
# latest main, and the script names each such file: a file main has not
# touched since this folder's commit is copied, and one that main changed too
# is merged. When the two edits collide the deploy still goes on, and says
# at its end which version it took: main's for a text, the newer of the two
# for a file that cannot be merged (a video, an image). The folder itself is
# never changed. So an edit made here is published by a plain ./deploy.sh,
# before it is committed. The script that runs is main's too, so a folder
# that is behind has its latest repairs (DOVY_DEPLOY_SELF=1 runs this one).
#
# The host, the account and the password are never stored in this
# repository. Put the host and account in `.deploy.env` at the root of the
# checkout (ignored by git, see .deploy.env.example) or in the environment:
#
#     DOVY_DEPLOY_HOST   SFTP host
#     DOVY_DEPLOY_USER   SFTP account
#     DOVY_DEPLOY_DIR    remote folder served as the site (default: www)
#     DOVY_DEPLOY_PORT   SFTP port (default: 22)
#
# The password comes from DOVY_DEPLOY_PASSWORD in the environment (never
# from a file in the repository), or is typed when asked. With lftp
# installed, remote files the site no longer has are also removed.
set -euo pipefail

root="${DOVY_DEPLOY_ROOT:-$(cd "$(dirname "$0")" && pwd)}"
unset DOVY_DEPLOY_ROOT
cd "$root"

local_only=""
dry=""
args=()
for a in "$@"; do
    if [ "$a" = "--local" ]; then local_only=1; else args+=("$a"); fi
    # A dry run stages this folder's work too, to look at before committing.
    [ "$a" = "--dry-run" ] && local_only=1 && dry=1
done
set -- "${args[@]+"${args[@]}"}"

from_main=""
if [ -z "${DOVY_DEPLOY_FROM_MAIN:-}" ] && git rev-parse --git-dir >/dev/null 2>&1; then
    git fetch --quiet origin +refs/heads/main:refs/remotes/origin/main
    if [ -z "${DOVY_DEPLOY_SELF:-}" ] && ! git show origin/main:deploy.sh | cmp -s - "$0"; then
        latest_script="$(mktemp "${TMPDIR:-/tmp}/dovy-deploy-script.XXXXXX")"
        git show origin/main:deploy.sh > "$latest_script"
        set +e
        DOVY_DEPLOY_SELF=1 DOVY_DEPLOY_ROOT="$root" bash "$latest_script" "$@"
        status=$?
        rm -f "$latest_script"
        exit $status
    fi
    from_main=1
    # A folder that already holds the latest main is published as it is.
    if [ -n "$local_only" ] && git merge-base --is-ancestor origin/main HEAD; then from_main=""; fi
fi

if [ -n "$from_main" ]; then
    holder="$(mktemp -d "${TMPDIR:-/tmp}/dovy-deploy.XXXXXX")"
    tree="$holder/main"
    git worktree add --quiet --detach "$tree" origin/main
    cleanup() { git -C "$root" worktree remove --force "$tree" >/dev/null 2>&1; rm -rf "$holder"; git -C "$root" worktree prune; }
    trap cleanup EXIT
    [ -f .deploy.env ] && cp .deploy.env "$tree/"
    # What this folder changed under site/ and has not committed goes up too.
    : > "$holder/notes"
    git status --porcelain -z --no-renames --untracked-files=all -- site > "$holder/changed"
    while read -r -d '' _ path; do
        # Whether main changed this file since this folder's commit.
        moved=""
        git diff --quiet HEAD origin/main -- "$path" || moved=1
        if [ ! -f "$path" ]; then            # deleted here
            if [ -n "$moved" ] && [ -f "$tree/$path" ]; then
                echo "$path: deleted here, but main has a newer one, which is published" >> "$holder/notes"
            else
                rm -f "$tree/$path"
            fi
            continue
        fi
        mkdir -p "$tree/$(dirname "$path")"
        if [ -z "$moved" ] || cmp -s "$path" "$tree/$path"; then
            cp -p "$path" "$tree/$path"      # main has not touched it
        elif [ ! -f "$tree/$path" ]; then
            echo "$path: edited here, but deleted on main, so it is not published" >> "$holder/notes"
            continue
        else
            base="$holder/base"
            git show "HEAD:$path" > "$base" 2>/dev/null || : > "$base"
            if git merge-file -p "$path" "$base" "$tree/$path" > "$holder/merged" 2>/dev/null; then
                cp "$holder/merged" "$tree/$path"
            elif [ "$(git diff --no-index --numstat -- /dev/null "$path" | cut -c1)" = "-" ]; then
                # Not a text: the newer of the two.
                here="$(stat -c %Y "$path" 2>/dev/null || stat -f %m "$path")"
                there="$(git log -1 --format=%ct origin/main -- "$path")"
                if [ "$here" -gt "$there" ]; then
                    cp -p "$path" "$tree/$path"
                    echo "$path: changed here and on main; this folder's is newer and is published" >> "$holder/notes"
                else
                    echo "$path: changed here and on main; main's is newer and is published" >> "$holder/notes"
                    continue
                fi
            else
                echo "$path: the edit here collides with a newer one on main; main's is published" >> "$holder/notes"
                continue
            fi
        fi
        echo "  with this folder's uncommitted $path"
    done < "$holder/changed"
    echo "Publishing origin/main $(git rev-parse --short origin/main)"
    # A dry run leaves its staged copy in this folder, not in the temporary one.
    [ -n "$dry" ] && export DOVY_DEPLOY_STAGE="$root/target/site"
    set +e
    DOVY_DEPLOY_FROM_MAIN=1 "$tree/deploy.sh" "$@"
    status=$?
    set -e
    if [ -s "$holder/notes" ]; then
        echo "Changed both here and on main (nothing in this folder was changed):"
        sed 's/^/  /' "$holder/notes"
    fi
    exit $status
fi

if [ -f .deploy.env ]; then
    # shellcheck disable=SC1091
    . ./.deploy.env
fi

stage="${DOVY_DEPLOY_STAGE:-$root/target/site}"
rm -rf "$stage"
mkdir -p "$stage/img" "$stage/data"
cp -R site/. "$stage/"
python3 tools/site/search_index.py "$stage" >/dev/null || echo "warning: search index not written" >&2
for f in dovy-logo-light.svg dovy-logo-dark.svg dovy-app-icon.svg dovy-favicon.svg \
         dovy-favicon-32.png dovy-app-icon-gradient-512.png; do
    cp "assets/logo/$f" "$stage/img/"
done
latest=""
for f in bench/results/*-languages-*.json; do
    [ -e "$f" ] && latest="$f"   # the glob is sorted: the last is the newest
done
if [ -z "$latest" ]; then
    echo "error: no bench/results/*-languages-*.json; run bench/compare.py --json first" >&2
    exit 1
fi
# The newest run of each machine (the name's end: linux-x64, macos-arm64,
# ...) for the site's machine switch; the Linux cloud runs stay the default.
newest_of() {
    local last=""
    for f in bench/results/*-languages-"$1".json; do
        [ -e "$f" ] && last="$f"
    done
    echo "$last"
}
linux="$(newest_of linux-x64)"
[ -n "$linux" ] && latest="$linux"
cp "$latest" "$stage/data/bench.json"
list=""
for m in $(ls bench/results/*-languages-*.json | sed -E 's/.*-languages-(.*)\.json/\1/' | sort -u); do
    f="$(newest_of "$m")"
    cp "$f" "$stage/data/bench-$m.json"
    case "$m" in
        linux-x64) label="Linux x86-64 (cloud, 4 cores)" ;;
        macos-arm64) label="macOS Apple silicon" ;;
        *) label="$m" ;;
    esac
    entry="{\"id\": \"$m\", \"file\": \"bench-$m.json\", \"label\": \"$label\"}"
    if [ "$m" = linux-x64 ]; then list="$entry${list:+, $list}"; else list="${list:+$list, }$entry"; fi
done
echo "[$list]" > "$stage/data/machines.json"
# The Markdown of every page beside its HTML, the specification and the
# agent skill, for language models and other tools (llms.txt lists them).
for d in docs tutorials spec; do
    mkdir -p "$stage/$d"
    cp "$d"/*.md "$stage/$d/"
done
# The decision log and the work roadmap are for the people who build Dovy:
# they stay in the repository.
rm -f "$stage/spec/decisions.md" "$stage/spec/roadmap.md"
# Each Ecosystem product's documentation, beside its pages.
for pair in db:dovy-db cache:dovy-cache stream:dovy-stream ai:dovy-ai ui:dovy-ui; do
    src="${pair%%:*}/docs"
    dst="$stage/${pair#*:}"
    if [ -d "$src" ]; then
        mkdir -p "$dst"
        cp "$src"/*.md "$dst/"
        rm -f "$dst/README.md"
    fi
done
mkdir -p "$stage/docs/ai" "$stage/skills/dovy"
cp docs/ai/*.md "$stage/docs/ai/"
cp SPEC.md LICENSE-DOCS COMMERCIAL-LICENSE.md "$stage/"
cp .claude/skills/dovy/SKILL.md "$stage/skills/dovy/"
# The releases for the editor plugins and `dovy toolchain`, for networks
# that block GitHub: releases/index.json, which points at GitHub's downloads
# (DOVY_MIRROR_RELEASES=1 also copies the newest release's archives, more than
# the web host has room for).
# Without the network the site still goes up, without the index.
python3 tools/site/release_index.py "$stage" || echo "warning: releases/index.json not written" >&2
# The web server must be able to read every file: files kept private in
# the checkout (mode 600) would be uploaded unreadable.
chmod -R u=rwX,go=rX "$stage"
echo "Staged the site in $stage (results: $latest)"

if [ "${1:-}" = "--dry-run" ]; then
    exit 0
fi

: "${DOVY_DEPLOY_HOST:?set DOVY_DEPLOY_HOST in .deploy.env or the environment}"
: "${DOVY_DEPLOY_USER:?set DOVY_DEPLOY_USER in .deploy.env or the environment}"
dir="${DOVY_DEPLOY_DIR:-www}"
port="${DOVY_DEPLOY_PORT:-22}"

# With DOVY_DEPLOY_PASSWORD set, ssh (run by lftp or sftp) takes the
# password from a throwaway askpass helper that reads it from the
# environment (OpenSSH 8.4 or later), so nothing asks for it on the
# terminal and it is never written to a file.
if [ -n "${DOVY_DEPLOY_PASSWORD:-}" ]; then
    askpass="$(mktemp "${TMPDIR:-/tmp}/dovy-askpass.XXXXXX")"
    trap 'rm -f "$askpass"' EXIT
    printf '#!/bin/sh\nprintf "%%s\\n" "$DOVY_DEPLOY_PASSWORD"\n' > "$askpass"
    chmod 700 "$askpass"
    export DOVY_DEPLOY_PASSWORD SSH_ASKPASS="$askpass" SSH_ASKPASS_REQUIRE=force
    export DISPLAY="${DISPLAY:-:0}"
fi

# On macOS the password can also live in the login Keychain, stored once
# with (it is typed at the prompt, never on the command line):
#
#     security add-generic-password -s dovy-deploy -a "$DOVY_DEPLOY_USER" -w
#
# so that deploys need no prompt.
if [ -z "${DOVY_DEPLOY_PASSWORD:-}" ] && command -v security >/dev/null 2>&1; then
    DOVY_DEPLOY_PASSWORD="$(security find-generic-password -s dovy-deploy \
        -a "$DOVY_DEPLOY_USER" -w 2>/dev/null || true)"
fi
if [ -z "${DOVY_DEPLOY_PASSWORD:-}" ] && [ ! -t 0 ]; then
    echo "error: no password in DOVY_DEPLOY_PASSWORD or the Keychain, and no terminal to ask on" >&2
    exit 1
fi

if command -v lftp >/dev/null 2>&1; then
    auth=(-u "$DOVY_DEPLOY_USER")
    if [ -n "${DOVY_DEPLOY_PASSWORD:-}" ]; then
        export LFTP_PASSWORD="$DOVY_DEPLOY_PASSWORD"
        auth=(--env-password -u "$DOVY_DEPLOY_USER")
    fi
    lftp "${auth[@]}" -p "$port" "sftp://$DOVY_DEPLOY_HOST" -e "
        set sftp:auto-confirm yes;
        set xfer:use-temp-file yes; set xfer:temp-file-name .in.*;
        mirror --reverse --overwrite --verbose --transfer-all --exclude-glob .DS_Store --exclude-glob videos/ --exclude-glob releases/ '$stage' '$dir';
        set xfer:use-temp-file no;
        mirror --reverse --overwrite --ignore-time --verbose --exclude-glob .DS_Store '$stage/videos' '$dir/videos';
        mirror --reverse --overwrite --verbose --transfer-all --include-glob '*.vtt' --include-glob '*.srt' '$stage/videos' '$dir/videos';
        mirror --reverse --verbose --transfer-all --exclude-glob .DS_Store --exclude-glob v*/ '$stage/releases' '$dir/releases';
        mirror --reverse --verbose --exclude-glob .DS_Store '$stage/releases' '$dir/releases';
        bye"
else
    # OpenSSH sftp uploads and overwrites, but does not remove files the
    # site no longer has.
    sftp -P "$port" -o StrictHostKeyChecking=accept-new "$DOVY_DEPLOY_USER@$DOVY_DEPLOY_HOST" <<SFTP
-mkdir $dir
put -r $stage/* $dir/
bye
SFTP
fi
echo "Deployed to $dir on the host."
