#!/usr/bin/env python3
# Copyright (c) 2026 Nassim MOUALEK
# SPDX-License-Identifier: MIT OR Apache-2.0
"""Publish the packages of this repository in the registry, as a release has them.

Here the packages depend on each other by `path`, which a published package
cannot do. This script makes one commit beside `main`, never merged, in which
those dependencies are versions, tags every package on it, and writes the
entries into a clone of the index.

Every package takes the version of the release. Up to 0.5.7, `dovy` kept one
list of versions for a whole repository, so two packages of this one with
different versions could not be used in one project.

The registry ties a name to the folder its first version came from, so that
commit holds such a package there too: `postgres` is published from
`db-drivers/postgres`, wherever `main` keeps it today.

    python3 tools/release/packages.py --clone DIR --index DIR --from v0.5.7 [--push]

DIR of `--clone` is a clean clone of this repository made for the purpose.
Without `--push` nothing leaves the machine: the commit and its tags are made,
and the plan is printed. `--push` pushes the tags, which the entries need: a
tag that was pushed is never moved. Then run `tools/index.py check` in the
index, commit and push it.
"""
import argparse
import os
import re
import shutil
import subprocess
import tomllib
from pathlib import Path

ROOTS = ("src/packages/", "products/")
# Programs, checks and examples are no packages to depend on.
SKIPPED = re.compile(r"/(examples?|check|[\w-]+-check|bench|demo|tools)(/|$)")
# The name in the registry, where it is not the one of `dovy.toml`.
NAMES = {
    "products/db/core": "dovydb",
    "products/ui/shell-linux": "uishelllinux",
    "products/ui/shell-windows": "uishellwindows",
}
ABOUT = {
    "dovydb": "Dovy-DB, the database: storage, transactions, backups and change feeds, inside your program",
    "dovydb_cluster": "Dovy-DB on several machines: replicated data that survives the loss of a node",
    "dovydb_documents": "Documents in Dovy-DB, with indexes and queries",
    "dovydb_flow": "Dovy-Flow's jobs and flows kept in Dovy-DB",
    "dovydb_geo": "Places in Dovy-DB: what is near a point or inside an area",
    "dovydb_graph": "Graphs in Dovy-DB: links between things, and the paths along them",
    "dovydb_hybrid": "Search by words and by meaning together, in Dovy-DB",
    "dovydb_jobs": "The former name of dovydb_flow, for programs that import dovydb_jobs",
    "dovydb_keyspaces": "Keys and values in Dovy-DB, with expiry",
    "dovydb_migrate": "Move data into Dovy-DB from other databases",
    "dovydb_replica": "Read-only copies of a Dovy-DB database",
    "dovydb_replicate": "Keep Dovy-DB in step with PostgreSQL, in both directions",
    "dovydb_replicate_stream": "Send Dovy-DB's changes to Kafka or Dovy-Broker, and read them back",
    "dovydb_s3": "Backups of Dovy-DB in S3 storage",
    "dovydb_search": "Full-text search in Dovy-DB",
    "dovydb_server": "Dovy-DB as a server, for PostgreSQL's clients",
    "dovydb_sql": "SQL over Dovy-DB",
    "dovydb_timeseries": "Measures over time in Dovy-DB",
    "dovydb_vectors": "Vector search in Dovy-DB",
    "dovycache": "Dovy-Cache: a cache inside your program, or a server for Redis clients",
    "dovycache_flow": "Dovy-Flow's jobs kept in Dovy-Cache, or in Redis",
    "dovycache_jobs": "The former name of dovycache_flow, for programs that import dovycache_jobs",
    "dovylua": "The Lua interpreter of Dovy-Cache's scripts",
    "dovystream": "Dovy-Broker, a message broker for Kafka's clients, inside your program or as a server",
    "uimetal": "Dovy-UI's Metal renderer, for macOS and iOS",
    "uid3d12": "Dovy-UI's Direct3D 12 renderer, for Windows",
    "uivulkan": "Dovy-UI's Vulkan renderer, for Linux and Android",
    "uishellmac": "Dovy-UI's window for macOS",
    "uishellwindows": "Dovy-UI's window for Windows",
    "uishelllinux": "Dovy-UI's window for Linux",
    "uishellandroid": "Dovy-UI's screen for Android",
    "uishellios": "Dovy-UI's screen for iPhone and iPad",
    "uiweb": "Dovy-UI in a browser",
}
DEPENDENCY = re.compile(r'(?m)^([\w-]+)\s*=\s*\{\s*path\s*=\s*"([^"]+)"(.*?)\s*\}[ \t]*$')


def key(version):
    return tuple(int(x) for x in version.split("."))


def without_dev(text):
    """A published package is built for others, who never run its tests."""
    return re.sub(r"(?ms)^\[dev-dependencies\]\n.*?(?=^\[|\Z)", "", text)


def manifest(text, folder, name, version, packages, toolchain):
    """The manifest as published: the name, the version, and versions for paths."""

    def dependency(m):
        target = os.path.normpath(f"{folder}/{m[2]}")
        if target not in packages:
            raise SystemExit(f"{folder}/dovy.toml depends on {target}, which is not published")
        package, its = packages[target]
        renamed = "" if package == m[1] else f', package = "{package}"'
        return f'{m[1]} = {{ version = "{its}"{renamed}{m[3]} }}'

    text = DEPENDENCY.sub(dependency, without_dev(text))
    text = re.sub(r'(?m)^name = ".*"$', f'name = "{name}"', text, count=1)
    text = re.sub(r'(?m)^version = ".*"$', f'version = "{version}"', text, count=1)
    text = re.sub(r'(?m)^dovy = ".*"\n', "", text, count=1)
    text = re.sub(r'(?m)^(version = ".*")$', rf'\1\ndovy = ">={toolchain}"', text, count=1)
    if not tomllib.loads(text)["package"].get("description"):
        text = text.replace("\nlicense =", f'\ndescription = "{ABOUT[name]}"\nlicense =', 1)
    if re.search(r"(?m)^[^#\n]*\bpath = ", text):
        raise SystemExit(f"{folder}/dovy.toml still has a `path` dependency")
    return text


def main():
    p = argparse.ArgumentParser(description="Publish the packages of this repository")
    p.add_argument("--clone", type=Path, required=True)
    p.add_argument("--index", type=Path, required=True)
    p.add_argument("--from", dest="start", required=True, help="the release's tag or commit")
    p.add_argument("--toolchain", help="the version of Dovy the packages need; the release's by default")
    p.add_argument("--dovy", default="dovy")
    p.add_argument("--push", action="store_true")
    a = p.parse_args()
    toolchain = a.toolchain or a.start.removeprefix("v")
    if not re.fullmatch(r"\d+\.\d+\.\d+", toolchain):
        raise SystemExit("name the version of Dovy with --toolchain")

    def git(*args, check=True):
        return subprocess.run(["git", *args], cwd=a.clone, check=check, capture_output=True, text=True).stdout.strip()

    if git("status", "--porcelain"):
        raise SystemExit(f"{a.clone} has changes: use a clean clone")
    git("checkout", "--detach", a.start)

    newest = {}
    for f in (a.index / "packages").glob("*/*/*.toml"):
        e = tomllib.loads(f.read_text(encoding="utf-8"))
        if e["name"] not in newest or key(e["version"]) > key(newest[e["name"]]["version"]):
            newest[e["name"]] = e

    packages, publish = {}, []
    for path in git("ls-files", "*/dovy.toml").splitlines():
        folder = os.path.dirname(path)
        if not path.startswith(ROOTS) or SKIPPED.search("/" + folder):
            continue
        source = a.clone / folder / "src"
        if (source / "main.dovy").exists() and not (source / "lib.dovy").exists():
            continue
        package = tomllib.loads((a.clone / path).read_text(encoding="utf-8")).get("package", {})
        if "name" not in package:
            continue
        name, last = NAMES.get(folder, package["name"]), newest.get(NAMES.get(folder, package["name"]))
        if last and key(last["version"]) >= key(toolchain):
            raise SystemExit(f"{name} {last['version']} is published already")
        packages[folder] = (name, toolchain)
        publish.append((folder, last.get("dir", folder) if last else folder, name, toolchain, last["version"] if last else "new"))

    names = [n for n, _ in packages.values()]
    if len(names) != len(set(names)):
        raise SystemExit("two packages have one name: " + ", ".join(sorted({n for n in names if names.count(n) > 1})))
    for folder, home, name, version, _ in publish:
        if home != folder:
            if (a.clone / home).exists():
                raise SystemExit(f"{home} exists already, and {name} is published from it")
            shutil.copytree(a.clone / folder, a.clone / home)
        text = (a.clone / folder / "dovy.toml").read_text(encoding="utf-8")
        path = a.clone / home / "dovy.toml"
        path.write_text(manifest(text, folder, name, version, packages, toolchain), encoding="utf-8")
    git("add", "--sparse", "--force", *(home for _, home, *_ in publish))
    git("commit", "-m", f"Packages of Dovy {toolchain} for the registry [skip ci]")   # a tag starts the full suite
    for _, home, name, version, was in publish:
        git("tag", f"{home}/v{version}")
        print(f"{name:26} {was:>6} -> {version}   {home}")
    print(f"{len(publish)} packages on {git('rev-parse', 'HEAD')}")
    if not a.push:
        print("tagged, not pushed")
        return
    git("push", "origin", *(f"refs/tags/{home}/v{version}" for _, home, _, version, _ in publish))
    for _, home, *_ in publish:
        subprocess.run([a.dovy, "publish", "--index", str(a.index.resolve())], cwd=a.clone / home, check=True)


if __name__ == "__main__":
    main()
