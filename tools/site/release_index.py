#!/usr/bin/env python3
# Copyright (c) 2026 Nassim MOUALEK
# SPDX-License-Identifier: MIT OR Apache-2.0
"""Write the dovy.cc mirror of the Dovy releases: STAGE/releases/index.json.

The editor plugins and `dovy toolchain` list the releases from GitHub and
from this index, so that a network that blocks GitHub can still see and
download them. For each release (newest first) it lists the date, the
channel (stable, prerelease, nightly), the SHA256SUMS and every archive of
the dovy command with its size and SHA-256:

    {"schema": 1, "generated": "...", "releases": [
      {"version": "0.4.0", "date": "2026-12-20", "channel": "stable",
       "sums": "v0.4.0/SHA256SUMS",
       "assets": [{"name": "dovy-linux-x64.tar.gz", "size": 1234,
                   "sha256": "...", "url": "v0.4.0/dovy-linux-x64.tar.gz",
                   "mirrors": ["https://github.com/.../dovy-linux-x64.tar.gz"]}]}]}

The archives of the newest releases (DOVY_MIRROR_RELEASES, default 1: the
latest stable one, plus the newest nightly if there is one) are copied
beside the index (STAGE/releases/vVERSION/), checked against SHA256SUMS,
and their "url" points there with GitHub's URL as a mirror. Older releases
point to GitHub only. Relative URLs are read against the index's URL.

    tools/site/release_index.py STAGE             (deploy.sh calls it)
    DOVY_MIRROR_RELEASES=0 tools/site/release_index.py STAGE   (index only)

GITHUB_TOKEN, when set, is sent to the API (more requests per hour).
"""

import hashlib
import json
import os
import sys
import time
import urllib.request

REPO = "nassimus26/dovy"
API = f"https://api.github.com/repos/{REPO}/releases?per_page=100"
LATEST = f"https://api.github.com/repos/{REPO}/releases/latest"
# The dovy command's archives, as site/install.sh and install.ps1 name them.
ARCHIVES = {
    "dovy-linux-x64.tar.gz", "dovy-linux-arm64.tar.gz",
    "dovy-macos-x64.tar.gz", "dovy-macos-arm64.tar.gz",
    "dovy-windows-x64.zip", "dovy-windows-arm64.zip",
}


def get(url, accept=None):
    req = urllib.request.Request(url, headers={"User-Agent": "dovy-release-index"})
    if accept:
        req.add_header("Accept", accept)
    token = os.environ.get("GITHUB_TOKEN")
    if token and url.startswith("https://api.github.com/"):
        req.add_header("Authorization", f"Bearer {token}")
    with urllib.request.urlopen(req, timeout=120) as r:
        return r.read()


def version_of(tag):
    t = tag[1:] if tag.startswith("v") else tag
    core = t.split("-", 1)[0].split(".")
    if len(core) != 3 or not all(p.isdigit() for p in core):
        return None
    return t


def sort_key(v):
    core, _, pre = v.partition("-")
    nums = tuple(int(p) for p in core.split("."))
    # A release sorts after its pre-releases.
    parts = tuple((0, int(p), "") if p.isdigit() else (1, 0, p) for p in pre.split(".")) if pre else ()
    return (nums, 1 if not pre else 0, parts)


def channel_of(version, prerelease, tag):
    if "nightly" in tag.lower():
        return "nightly"
    if prerelease or "-" in version:
        return "prerelease"
    return "stable"


def sums_of(text):
    out = {}
    for line in text.splitlines():
        parts = line.split()
        if len(parts) == 2:
            out[parts[1].lstrip("*")] = parts[0].lower()
    return out


def without_unfinished(releases_json, latest):
    """Leaves out the stable versions above GitHub's latest one: a release is published before all its files are
    there, and only becomes the latest one when it is complete."""
    top = sort_key(version_of(latest))
    def ready(r):
        v = version_of(r.get("tag_name", ""))
        return v is None or channel_of(v, r.get("prerelease", False), r["tag_name"]) != "stable" or sort_key(v) <= top
    return [r for r in releases_json if ready(r)]


def build(releases_json, mirror_count, stage, fetch=get):
    """The index's dict; copies the mirrored archives under STAGE/releases."""
    out = []
    for r in releases_json:
        if r.get("draft"):
            continue
        tag = r.get("tag_name", "")
        version = version_of(tag)
        if version is None:
            continue
        assets = {a["name"]: a for a in r.get("assets", []) if "name" in a}
        if not ARCHIVES & assets.keys():
            continue
        entry = {
            "version": version,
            "date": (r.get("published_at") or r.get("created_at") or "")[:10],
            "channel": channel_of(version, r.get("prerelease", False), tag),
            "assets": [],
        }
        sums = {}
        if "SHA256SUMS" in assets:
            entry["sums"] = assets["SHA256SUMS"]["browser_download_url"]
            try:
                sums = sums_of(fetch(entry["sums"]).decode())
            except Exception as e:  # The digests GitHub gives still serve.
                print(f"warning: SHA256SUMS of {tag}: {e}", file=sys.stderr)
        for name in sorted(ARCHIVES & assets.keys()):
            a = assets[name]
            digest = a.get("digest") or ""
            sha = digest[7:] if digest.startswith("sha256:") else sums.get(name)
            item = {"name": name, "size": a.get("size", 0), "url": a["browser_download_url"]}
            if sha:
                item["sha256"] = sha
            entry["assets"].append(item)
        out.append(entry)
    out.sort(key=lambda e: sort_key(e["version"]), reverse=True)

    mirrored = [e for e in out if e["channel"] == "stable"][:mirror_count]
    mirrored += [e for e in out if e["channel"] == "nightly"][:1 if mirror_count else 0]
    for e in mirrored:
        folder = os.path.join(stage, "releases", f"v{e['version']}")
        os.makedirs(folder, exist_ok=True)
        if "sums" in e:
            with open(os.path.join(folder, "SHA256SUMS"), "wb") as f:
                f.write(fetch(e["sums"]))
            e["sums"] = f"v{e['version']}/SHA256SUMS"
        for item in e["assets"]:
            if not item.get("sha256"):
                continue  # Never serve what cannot be checked.
            path = os.path.join(folder, item["name"])
            have = os.path.exists(path) and hashlib.sha256(open(path, "rb").read()).hexdigest() == item["sha256"]
            if not have:
                data = fetch(item["url"])
                if hashlib.sha256(data).hexdigest() != item["sha256"]:
                    raise SystemExit(f"error: {item['name']} of {e['version']} does not match its SHA-256")
                with open(path, "wb") as f:
                    f.write(data)
            item["mirrors"] = [item["url"]]
            item["url"] = f"v{e['version']}/{item['name']}"
    return {
        "schema": 1,
        "generated": time.strftime("%Y-%m-%dT%H:%M:%SZ", time.gmtime()),
        "source": f"https://github.com/{REPO}/releases",
        "releases": out,
    }


def main():
    if len(sys.argv) != 2:
        raise SystemExit("usage: release_index.py STAGE")
    stage = sys.argv[1]
    # 0 by default: dovy.cc's hosting plan holds about 100 MB, and one release's archives (about 110 MB) filled it on
    # 2026-12-22, which made the host refuse every upload. The index then points at GitHub's downloads.
    count = int(os.environ.get("DOVY_MIRROR_RELEASES", "0") or "0")
    releases = json.loads(get(API, "application/vnd.github+json"))
    latest = json.loads(get(LATEST, "application/vnd.github+json"))["tag_name"]
    index = build(without_unfinished(releases, latest), count, stage)
    os.makedirs(os.path.join(stage, "releases"), exist_ok=True)
    with open(os.path.join(stage, "releases", "index.json"), "w") as f:
        json.dump(index, f, indent=1)
        f.write("\n")
    mirrored = sum(1 for e in index["releases"] for a in e["assets"] if not a["url"].startswith("http"))
    print(f"releases/index.json: {len(index['releases'])} releases, {mirrored} archives mirrored")


if __name__ == "__main__":
    main()
