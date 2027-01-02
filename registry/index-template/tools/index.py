#!/usr/bin/env python3
# Copyright (c) 2026 Nassim MOUALEK
# SPDX-License-Identifier: MIT OR Apache-2.0
"""The checks and the search site of a Dovy registry index.

    python3 tools/index.py check [--base <ref>] [--no-fetch]
    python3 tools/index.py site <out-dir>

`check` validates every entry, and for the entries a pull request adds or
changes against `--base`, also that:

- a merged entry is never changed, except to set `yanked = true`, and
  never removed;
- a package's versions all point to the same repository and directory,
  so a name belongs to the repository that first published it;
- the tag exists in the repository and points to the recorded commit,
  the commit's `dovy.toml` has the entry's name and version, and the
  checksum of its files is the recorded one (the same checksum `dovy`
  computes and writes into `dovy.lock`).

It needs only Python 3.11 and git. `site` writes `packages.json`, the
newest version of each package with its versions, for the search page.
"""

import argparse
import hashlib
import json
import os
import re
import shutil
import subprocess
import sys
import tempfile
import tomllib

NAME = re.compile(r"^[a-z_][a-z0-9_]{0,63}$")
VERSION = re.compile(r"^(0|[1-9]\d*)\.(0|[1-9]\d*)\.(0|[1-9]\d*)(-[0-9A-Za-z]+(\.[0-9A-Za-z]+)*)?$")
COMMIT = re.compile(r"^[0-9a-f]{40}$")
CHECKSUM = re.compile(r"^sha256:[0-9a-fA-F]{64}$")
KEYS = {"name", "version", "repository", "dir", "tag", "commit", "checksum",
        "description", "keywords", "license", "yanked"}
REQUIRED = ["name", "version", "repository", "tag", "commit", "checksum"]


def git(*args, cwd=None, check=True):
    out = subprocess.run(["git", *args], cwd=cwd, capture_output=True)
    if check and out.returncode != 0:
        raise RuntimeError(f"git {' '.join(args)}: {out.stderr.decode(errors='replace').strip()}")
    return out.stdout


def package_dir(name):
    ab = (name + "__")[:2]
    return f"packages/{ab}/{name}"


def version_key(v):
    m = VERSION.match(v)
    core = tuple(int(m.group(i)) for i in (1, 2, 3))
    pre = m.group(4)
    if not pre:
        return core + (1, ())
    ids = tuple((0, int(p), "") if p.isdigit() else (1, 0, p) for p in pre[1:].split("."))
    return core + (0, ids)


def fetch_url(repo):
    """The URL `dovy` fetches a repository from."""
    repo = repo.strip().rstrip("/")
    if repo.endswith(".git"):
        repo = repo[:-4]
    if repo.startswith(("https://", "ssh://", "file://")):
        return repo
    if repo.startswith(("http://", "git://")):
        raise ValueError("plain http:// and git:// repositories are refused")
    if "@" in repo.split("/")[0] and ":" in repo:
        raise ValueError("a registry package's repository is public: write it like github.com/owner/repo")
    if "/" in repo and "." in repo.split("/")[0]:
        return "https://" + repo
    raise ValueError(f"`{repo}` is not a repository URL; write it like github.com/owner/repo")


def identity(repo, d):
    url = fetch_url(repo)
    host_path = url.split("://", 1)[1]
    host, _, path = host_path.partition("/")
    host = host.lower()
    if host == "github.com":
        path = path.lower()
    ident = f"{host}/{path}"
    return f"{ident}#{d}" if d else ident


def parse(path, text):
    """An entry, checked; raises ValueError naming the problem."""
    try:
        e = tomllib.loads(text)
    except tomllib.TOMLDecodeError as err:
        raise ValueError(f"not valid TOML: {err}")
    unknown = set(e) - KEYS
    if unknown:
        raise ValueError(f"unknown key `{sorted(unknown)[0]}`")
    for k in REQUIRED:
        if not isinstance(e.get(k), str):
            raise ValueError(f"`{k}` is missing or not a string")
    if not NAME.match(e["name"]):
        raise ValueError(f"`{e['name']}` is not a package name: a lowercase identifier of at most 64 characters")
    if not VERSION.match(e["version"]):
        raise ValueError(f"`{e['version']}` is not a version like 1.4.2")
    if not COMMIT.match(e["commit"]):
        raise ValueError("`commit` is a full commit hash: 40 lowercase hex digits")
    if not CHECKSUM.match(e["checksum"]):
        raise ValueError("`checksum` is `sha256:` and 64 hex digits")
    fetch_url(e["repository"])
    for k in ("dir", "description", "license"):
        if k in e and not isinstance(e[k], str):
            raise ValueError(f"`{k}` must be a string")
    if "keywords" in e and not (isinstance(e["keywords"], list) and all(isinstance(k, str) for k in e["keywords"])):
        raise ValueError("`keywords` lists strings")
    if "yanked" in e and not isinstance(e["yanked"], bool):
        raise ValueError("`yanked` is true or false")
    e["dir"] = e.get("dir", "").strip("/")
    want = f"{package_dir(e['name'])}/{e['version']}.toml"
    if path != want:
        raise ValueError(f"an entry for {e['name']} {e['version']} belongs at {want}")
    d = e["dir"]
    tag_version = e["tag"][len(d) + 1:] if d and e["tag"].startswith(d + "/") else (None if d else e["tag"])
    if tag_version is None or tag_version.removeprefix("v") != e["version"]:
        raise ValueError(f"the tag `{e['tag']}` is not version {e['version']}" + (f" under {d}/" if d else ""))
    return e


def entries_at(ref):
    """Every entry in the commit `ref` (or the working tree for None), by path."""
    out = {}
    if ref is None:
        for root, _, files in os.walk("packages"):
            for f in files:
                p = os.path.join(root, f).replace(os.sep, "/")
                with open(p, encoding="utf-8") as fh:
                    out[p] = fh.read()
        return out
    listing = git("ls-tree", "-r", "--name-only", ref, "--", "packages").decode().split("\n")
    for p in filter(None, listing):
        out[p] = git("show", f"{ref}:{p}").decode()
    return out


def checksum(files):
    """`dovy`'s checksum: SHA-256 over each path and its bytes, CRLF as LF,
    in path order (by components)."""
    h = hashlib.sha256()
    for path, data in sorted(files, key=lambda f: f[0].split("/")):
        h.update(path.encode() + b"\0")
        h.update(data.replace(b"\r\n", b"\n") + b"\0")
    return "sha256:" + h.hexdigest()


def verify_source(e, listed, fetched):
    """The tag, commit, manifest and checksum of an entry, fetched.

    `listed` and `fetched` keep each repository's tags and each commit: a
    release that publishes many packages of one repository fetches it once.
    """
    url = fetch_url(e["repository"])
    if url not in listed:
        listed[url] = git("ls-remote", "--tags", url).decode().split("\n")
    refs = listed[url]
    tag_ref = f"refs/tags/{e['tag']}"
    found = {}
    for line in filter(None, refs):
        sha, ref = line.split("\t")
        found[ref] = sha
    commit = found.get(tag_ref + "^{}", found.get(tag_ref))
    if commit is None:
        raise ValueError(f"{url} has no tag {e['tag']}")
    if commit != e["commit"]:
        raise ValueError(f"the tag {e['tag']} of {url} points to {commit}, not {e['commit']}")
    if (url, commit) not in fetched:
        tmp = tempfile.TemporaryDirectory()
        git("init", "-q", "--bare", tmp.name)
        git("fetch", "-q", "--depth", "1", url, tag_ref, cwd=tmp.name)
        fetched[url, commit] = tmp
    at = fetched[url, commit].name
    prefix = f"{e['dir']}/" if e["dir"] else ""
    listing = git("ls-tree", "-r", "-z", commit, "--", prefix or ".", cwd=at).decode().split("\0")
    files = []
    for item in filter(None, listing):
        meta, path = item.split("\t", 1)
        mode, kind, sha = meta.split()
        if kind != "blob" or mode not in ("100644", "100755"):
            continue
        files.append((path[len(prefix):], git("cat-file", "blob", sha, cwd=at)))
    manifest = dict(files).get("dovy.toml")
    if manifest is None:
        raise ValueError(f"the tag {e['tag']} has no dovy.toml" + (f" in {e['dir']}" if e["dir"] else ""))
    pkg = tomllib.loads(manifest.decode()).get("package", {})
    if pkg.get("name") != e["name"] or pkg.get("version") != e["version"]:
        raise ValueError(f"the tag {e['tag']} holds {pkg.get('name')} {pkg.get('version')}, not {e['name']} {e['version']}")
    sum_ = checksum(files)
    if sum_.lower() != e["checksum"].lower():
        raise ValueError(f"the files of {e['tag']} have checksum {sum_}, not {e['checksum']}")


def check(args):
    problems = []
    now = entries_at(None)
    parsed = {}
    for path, text in sorted(now.items()):
        try:
            parsed[path] = parse(path, text)
        except ValueError as err:
            problems.append(f"{path}: {err}")
    # One repository per name.
    by_name = {}
    for path, e in parsed.items():
        by_name.setdefault(e["name"], []).append((path, e))
    for name, items in by_name.items():
        ids = {identity(e["repository"], e["dir"]) for _, e in items}
        if len(ids) > 1:
            problems.append(f"{package_dir(name)}: the versions of `{name}` name different repositories: {', '.join(sorted(ids))}")

    changed = sorted(parsed)
    if args.base:
        before = entries_at(args.base)
        changed = []
        for path, text in before.items():
            if path not in now:
                problems.append(f"{path}: a published version is never removed; set `yanked = true` instead")
                continue
            if now[path] == text:
                continue
            try:
                old = parse(path, text)
                new = parsed.get(path)
            except ValueError:
                continue
            if new is None:
                continue
            same = {k: v for k, v in old.items() if k != "yanked"} == {k: v for k, v in new.items() if k != "yanked"}
            if not same or (old.get("yanked") and not new.get("yanked")):
                problems.append(f"{path}: a published version is never changed, except to set `yanked = true`")
        for path in now:
            if path not in before:
                changed.append(path)
        # A new name may not take one that differs only by case or `_`.
        old_names = {parsed[p]["name"] for p in before if p in parsed}
        for path in changed:
            e = parsed.get(path)
            if e and e["name"] not in old_names:
                squashed = e["name"].replace("_", "")
                clash = [n for n in old_names if n.replace("_", "") == squashed]
                if clash:
                    problems.append(f"{path}: `{e['name']}` is too close to the published `{clash[0]}`")
    if not args.no_fetch:
        listed, fetched = {}, {}
        for path in changed:
            e = parsed.get(path)
            if e is None:
                continue
            try:
                verify_source(e, listed, fetched)
                print(f"ok  {e['name']} {e['version']}  {e['repository']} {e['tag']}")
            except (ValueError, RuntimeError) as err:
                problems.append(f"{path}: {err}")
    for p in problems:
        print(f"error: {p}", file=sys.stderr)
    print(f"{len(parsed)} entries, {len(changed)} checked against their repositories, {len(problems)} problems")
    return 1 if problems else 0


def site(args):
    by_name = {}
    for path, text in entries_at(None).items():
        try:
            e = parse(path, text)
        except ValueError:
            continue
        by_name.setdefault(e["name"], []).append(e)
    packages = []
    for name, versions in sorted(by_name.items()):
        versions.sort(key=lambda e: version_key(e["version"]), reverse=True)
        live = [e for e in versions if not e.get("yanked")]
        stable = [e for e in live if "-" not in e["version"]]
        top = (stable or live or versions)[0]
        packages.append({
            "name": name,
            "version": top["version"],
            "description": top.get("description", ""),
            "keywords": top.get("keywords", []),
            "license": top.get("license"),
            "repository": top["repository"],
            "dir": top["dir"],
            "versions": [{"version": e["version"], "tag": e["tag"], "commit": e["commit"],
                          "yanked": bool(e.get("yanked"))} for e in versions],
        })
    os.makedirs(args.out, exist_ok=True)
    with open(os.path.join(args.out, "packages.json"), "w", encoding="utf-8") as fh:
        json.dump({"packages": packages}, fh, separators=(",", ":"))
    here = os.path.dirname(os.path.abspath(__file__))
    page = os.path.join(here, "..", "site")
    for f in os.listdir(page):
        shutil.copy(os.path.join(page, f), args.out)
    print(f"{len(packages)} packages written to {args.out}")
    return 0


def main():
    ap = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    sub = ap.add_subparsers(dest="cmd", required=True)
    c = sub.add_parser("check")
    c.add_argument("--base", help="the commit a pull request is compared with, such as origin/main")
    c.add_argument("--no-fetch", action="store_true", help="skip the checks against the repositories")
    s = sub.add_parser("site")
    s.add_argument("out")
    args = ap.parse_args()
    return check(args) if args.cmd == "check" else site(args)


if __name__ == "__main__":
    sys.exit(main())
