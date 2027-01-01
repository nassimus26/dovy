#!/usr/bin/env python3
# Copyright (c) 2026 Nassim MOUALEK
# SPDX-License-Identifier: MIT OR Apache-2.0
"""Publish Dovy-UI and its desktop windows as packages of the registry.

In this repository the packages of `products/ui/` depend on each other by `path`,
which a published package cannot do. This script makes one release commit,
beside `main` and never merged, in which those dependencies are versions,
tags every package on it (`products/ui/shell-macos/v0.2.0`), and writes the entries
into a clone of the index.

    python3 tools/release/ui_packages.py --clone DIR --index DIR --version 0.2.0 [--from v0.5.2] [--push]

DIR of `--clone` is a clean clone of this repository made for the purpose.
`--push` pushes the tags, which the entries need: a tag that was pushed is
never moved. Then run `tools/index.py check` in the index, commit and push it.
"""
import argparse
import re
import subprocess
from pathlib import Path

# In the order they are published: a package after those it depends on.
PACKAGES = [("products/ui/core", "ui"), ("products/ui/metal", "uimetal"), ("products/ui/d3d12", "uid3d12"), ("products/ui/vulkan", "uivulkan"),
            ("products/ui/shell-macos", "uishellmac"), ("products/ui/shell-windows", "uishellwindows"), ("products/ui/shell-linux", "uishelllinux")]
ABOUT = {
    "uimetal": "Dovy-UI's Metal renderer, for macOS",
    "uid3d12": "Dovy-UI's Direct3D 12 renderer, for Windows",
    "uivulkan": "Dovy-UI's Vulkan renderer, for Linux",
    "uishellmac": "Dovy-UI's window for macOS",
    "uishellwindows": "Dovy-UI's window for Windows",
    "uishelllinux": "Dovy-UI's window for Linux",
}


def manifest(text, folder, name, version):
    """The manifest as published: the name, the version, and versions for paths."""
    by_folder = {Path(d).name: n for d, n in PACKAGES}
    requirement = version.rsplit(".", 1)[0]

    def dependency(m):
        package = by_folder[m[2]]
        extra = m[3] if package == m[1] else f', package = "{package}"{m[3]}'
        return f'{m[1]} = {{ version = "{requirement}"{extra} }}'

    text = re.sub(r'(?m)^(\w+) = \{ path = "\.\./([\w-]+)"(.*?) \}$', dependency, text)
    text = re.sub(r'(?m)^name = ".*"$', f'name = "{name}"', text, count=1)
    text = re.sub(r'(?m)^version = ".*"$', f'version = "{version}"', text, count=1)
    if "description" not in text:
        text = text.replace("\nlicense =", f'\ndescription = "{ABOUT[name]}"\nkeywords = ["ui", "gui", "desktop"]\nlicense =', 1)
    if "path = " in text:
        raise SystemExit(f"{folder}/dovy.toml still has a `path` dependency")
    return text


def main():
    p = argparse.ArgumentParser(description="Publish Dovy-UI's packages")
    p.add_argument("--clone", type=Path, required=True)
    p.add_argument("--index", type=Path, required=True)
    p.add_argument("--version", required=True)
    p.add_argument("--from", dest="start", default="v0.5.2")
    p.add_argument("--dovy", default="dovy")
    p.add_argument("--push", action="store_true")
    a = p.parse_args()

    def git(*args):
        return subprocess.run(["git", *args], cwd=a.clone, check=True, capture_output=True, text=True).stdout.strip()

    if git("status", "--porcelain"):
        raise SystemExit(f"{a.clone} has changes: use a clean clone")
    tags = [f"{folder}/v{a.version}" for folder, _ in PACKAGES]
    git("checkout", "--detach", a.start)
    for folder, name in PACKAGES:
        path = a.clone / folder / "dovy.toml"
        path.write_text(manifest(path.read_text(encoding="utf-8"), folder, name, a.version), encoding="utf-8")
    git("commit", "-am", f"Dovy-UI packages {a.version}, from {a.start} [skip ci]")   # a tag starts the full suite
    for tag in tags:
        git("tag", tag)
    if not a.push:
        print("tagged, not pushed:", *tags, sep="\n  ")
        return
    git("push", "origin", *(f"refs/tags/{t}" for t in tags))
    for folder, _ in PACKAGES:
        subprocess.run([a.dovy, "publish", "--index", str(a.index.resolve())], cwd=a.clone / folder, check=True)


if __name__ == "__main__":
    main()
