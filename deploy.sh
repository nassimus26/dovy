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
# change made under site/ in this folder goes on top of the latest main, and
# the script names each such file. It never stops because main moved on:
#
#   - a file main has not touched since is copied as it is here;
#   - a page that main changed too is merged, and where both changed the
#     same lines, the lines of this folder are published;
#   - another file that main changed too (an image, a video) is published as
#     it is here, unless it is only an older version of main's own file:
#     then nobody edited it, and the newer one is published.
#
# A change counts before it is committed, and on the branch `main` also once
# it is committed and not pushed yet. The folder itself is never changed. The
# script that runs is main's too, so a folder that is behind has its latest
# repairs (DOVY_DEPLOY_SELF=1 runs this folder's).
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
#
# One video can also go to another host, which has the room the site's host
# lacks. The settings are in `.deploy.env` too (without them nothing is sent):
#
#     DOVY_VIDEO_FILE      the video, from the root of this folder
#     DOVY_VIDEO_HOST, DOVY_VIDEO_USER, DOVY_VIDEO_PASSWORD
#     DOVY_VIDEO_DIR       the remote folder it goes into
#     DOVY_VIDEO_PORT      SFTP port (default: 22)
#
# With these settings the videos named in `elsewhere` below go there as well.
#
# When this folder has no such file, or only an older one than main's,
# main's is sent. It goes only when its size is not that of the copy there or
# it is newer, after the site and whatever became of it. Nothing else on that
# host is read, changed or removed, a host whose key ssh does not know is
# refused, and a failure is only a warning: the site's own deployment keeps
# its result.
set -euo pipefail

root="${DOVY_DEPLOY_ROOT:-$(cd "$(dirname "$0")" && pwd)}"
unset DOVY_DEPLOY_ROOT
cd "$root"

# Videos that are served from the video host too: they are sent there, and the
# site is published without them (its host has no room).
elsewhere="site/videos/presentation-mobile.mp4 videos/Dovy-Broker.mp4 videos/Dovy-Flow.mp4"

# Videos whose new version waits for a step by hand on the hosts, which have no
# room for two of them: until then neither host gets them, and the site keeps
# the versions it plays. Empty when nothing waits.
held=""

# Sends the video to its host (see above), from the folder deployed from: the
# one of the settings, or the one named, when there are settings.
send_video() (
    set +eu
    [ -f "$root/.deploy.env" ] && . "$root/.deploy.env"
    [ -n "$DOVY_VIDEO_FILE" ] || exit 0
    [ -z "$1" ] || DOVY_VIDEO_FILE="$1"
    not_sent() { echo "warning: $DOVY_VIDEO_FILE was not sent to its host: $1" >&2; exit 0; }
    at="$root/$(dirname "$DOVY_VIDEO_FILE")"
    same_date=""
    # A video put into this folder before main got its latest one is an older one, also when main never had it.
    main_is_newer() {
        local here main
        here="$(stat -c %Y "$root/$DOVY_VIDEO_FILE" 2>/dev/null || stat -f %m "$root/$DOVY_VIDEO_FILE")"
        main="$(git -C "$root" log -1 --format=%ct origin/main -- "$DOVY_VIDEO_FILE")"
        [ "${main:-0}" -gt "${here:-0}" ]
    }
    # main's copy has the date of its writing here, which says nothing: its size decides.
    if [ -f "$tree/$DOVY_VIDEO_FILE" ] && { [ ! -f "$root/$DOVY_VIDEO_FILE" ] || older_copy "$DOVY_VIDEO_FILE" || main_is_newer; }; then
        [ ! -f "$root/$DOVY_VIDEO_FILE" ] || echo "$DOVY_VIDEO_FILE: main's is newer than the one in this folder, and is the one sent"
        at="$holder/video"
        mkdir -p "$at" && git -C "$root" show "origin/main:$DOVY_VIDEO_FILE" > "$at/$(basename "$DOVY_VIDEO_FILE")" ||
            not_sent "main's copy cannot be read"
        same_date="--ignore-time"
    fi
    [ -f "$at/$(basename "$DOVY_VIDEO_FILE")" ] || not_sent "it is not in this folder, nor on main"
    for v in DOVY_VIDEO_HOST DOVY_VIDEO_USER DOVY_VIDEO_PASSWORD DOVY_VIDEO_DIR; do
        [ -n "${!v}" ] || not_sent "$v has no value (.deploy.env)"
    done
    command -v lftp >/dev/null 2>&1 || not_sent "lftp is not installed"
    cd "$at" || not_sent "its folder cannot be read"
    LFTP_PASSWORD="$DOVY_VIDEO_PASSWORD" lftp --env-password -u "$DOVY_VIDEO_USER" \
        -p "${DOVY_VIDEO_PORT:-22}" "sftp://$DOVY_VIDEO_HOST" -e "
        set cmd:fail-exit yes; set net:timeout 30; set net:max-retries 3;
        set sftp:auto-confirm no;
        set sftp:connect-program 'ssh -a -x -oStrictHostKeyChecking=yes';
        set xfer:use-temp-file yes; set xfer:temp-file-name .in.*;
        mirror --reverse --overwrite --verbose $same_date --file='$(basename "$DOVY_VIDEO_FILE")' --target-directory='$DOVY_VIDEO_DIR';
        bye" </dev/null || not_sent "the upload failed"
    echo "$DOVY_VIDEO_FILE is up to date on its host."
)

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
    if [ -z "${DOVY_DEPLOY_SELF:-}" ] && ! git show origin/main:deploy.sh | cmp -s - "$root/deploy.sh"; then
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
    # What this folder changed under site/ goes up too. `base` is the version
    # of main it was changed from.
    base=HEAD
    if [ "$(git symbolic-ref --quiet --short HEAD || true)" = main ]; then
        base="$(git merge-base HEAD origin/main || echo HEAD)"
    fi
    {
        git diff --name-only --no-renames -z "$base" -- site
        git ls-files --others --exclude-standard -z -- site
    } > "$holder/changed"
    # Whether the file here is a version main had before: a copy left behind,
    # not an edit.
    older_copy() {
        git log --format= --raw --no-abbrev --no-renames origin/main -- "$1" > "$holder/versions"
        grep -q " $(git hash-object "$1") " "$holder/versions"
    }
    while IFS= read -r -d '' path; do
        if [ ! -f "$path" ]; then
            rm -f "$tree/$path"              # deleted here: not published
            echo "  without $path, deleted in this folder"
            continue
        fi
        mkdir -p "$tree/$(dirname "$path")"
        if cmp -s "$path" "$tree/$path"; then
            continue                         # main has the same file already
        elif git diff --quiet "$base" origin/main -- "$path"; then
            cp -p "$path" "$tree/$path"      # main has not touched it
        elif older_copy "$path"; then
            echo "  main's newer $path (the one in this folder is an older version of it)"
            continue
        elif [ -f "$tree/$path" ] && git cat-file -e "$base:$path" 2>/dev/null \
            && git show "$base:$path" > "$holder/base" \
            && git merge-file -p --ours "$path" "$holder/base" "$tree/$path" > "$holder/merged" 2>/dev/null; then
            cp "$holder/merged" "$tree/$path"
            echo "  with this folder's $path, merged with main's newer one"
            continue
        else
            cp -p "$path" "$tree/$path"
            echo "  with this folder's $path, in place of main's change of $(git log -1 --format='%cd (%s)' --date=short origin/main -- "$path")"
            continue
        fi
        echo "  with this folder's $path"
    done < "$holder/changed"
    echo "Publishing origin/main $(git rev-parse --short origin/main)"
    # A dry run leaves its staged copy in this folder, not in the temporary one.
    [ -n "$dry" ] && export DOVY_DEPLOY_STAGE="$root/target/site"
    set +e
    DOVY_DEPLOY_FROM_MAIN=1 "$tree/deploy.sh" "$@"
    status=$?
    set -e
    if [ -z "$local_only" ]; then
        send_video
        for f in $elsewhere; do
            case " $held " in *" $f "*) echo "$f waits, and is not sent (see \`held\` in deploy.sh)" ;; *) send_video "$f" ;; esac
        done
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
for f in $elsewhere $held; do rm -f "$stage/${f#site/}"; done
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
for pair in products/db:dovy-db products/cache:dovy-cache products/broker:dovy-broker ai:dovy-ai products/ui:dovy-ui products/flow/flow:dovy-flow; do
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
cp docs/ai/skill/SKILL.md "$stage/skills/dovy/"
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
    # First, what an upload that failed left behind (.in.*) goes: half a
    # video there keeps the disk full and every later write refused.
    lftp "${auth[@]}" -p "$port" "sftp://$DOVY_DEPLOY_HOST" -e "
        set sftp:auto-confirm yes;
        set xfer:use-temp-file yes; set xfer:temp-file-name .in.*;
        glob --exist '$dir'/videos/.in.* && glob rm -f '$dir'/videos/.in.*;
        glob --exist '$dir'/.in.* && glob rm -f '$dir'/.in.*;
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
