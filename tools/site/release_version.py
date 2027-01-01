#!/usr/bin/env python3
# Copyright (c) 2026 Nassim MOUALEK
# SPDX-License-Identifier: MIT OR Apache-2.0
"""The latest release where the site and the documentation name it.

    python3 tools/site/release_version.py 0.5.7    # once the release is out
    python3 tools/site/release_version.py --check  # exit 1 where they differ

Then write the pages again: `DOVY_BLESS=1 cargo test -p dovy_cli --test
tutorials`. Only the places below change: what a page says of an older
release ("from 0.3.0") stays. `--check` reads the version in site/index.html.
"""
import pathlib, re, sys

ROOT = pathlib.Path(__file__).resolve().parents[2]
V = r"\d+\.\d+\.\d+"
# A file and what stands around the version there; each must be found.
PLACES = [
    ("site/index.html", [r"releases/tag/v(%s)", r">Dovy (%s)</a>; each way"]),
    ("site/get-started.html", [r"releases/tag/v(%s)", r">Dovy (%s)</a>; each way"]),
    ("docs/01-getting-started.md", [r"The current release is \[(%s)\]"]),
    ("docs/24-tools-and-plugins.md", [
        r"The latest release is \[(%s)\]", r"--version v(%s)", r"dovy_(%s)_amd64\.deb",
        r"DOVY_VERSION=v(%s)", r'toolchain = "(%s)"']),
    ("docs/25-container-images.md", [r"`(%s)(?:-alpine)?`", r"/dovy(?:-db)?:(%s)`", r"`:(%s)`"]),
    ("site/install.sh", [r"--version v(%s)", r"such as v(%s)", r"for example v(%s)"]),
    ("site/install.ps1", [r"such as v(%s)"]),
]


def main():
    if len(sys.argv) != 2:
        sys.exit(__doc__)
    check = sys.argv[1] == "--check"
    if check:
        want = re.search(r"releases/tag/v(%s)" % V, (ROOT / "site/index.html").read_text()).group(1)
    else:
        want = sys.argv[1].removeprefix("v")
        if not re.fullmatch(V, want):
            sys.exit(f"not a version: {want}")
    wrong = []
    for name, patterns in PLACES:
        path = ROOT / name
        text = path.read_text()
        for pattern in patterns:
            found = list(re.finditer(pattern % V, text))
            if not found:
                wrong.append(f"{name}: nothing like {pattern % 'VERSION'}")
            wrong += [f"{name}: {m.group(0)}" for m in found if check and m.group(1) != want]
            for m in reversed(found):
                text = text[: m.start(1)] + want + text[m.end(1):]
        if not check:
            path.write_text(text)
    if wrong:
        sys.exit("\n".join(wrong))
    print(f"every place names {want}" if check else f"now {want}")


main()
