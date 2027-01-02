#!/usr/bin/env python3
# Copyright (c) 2026 Nassim MOUALEK
# SPDX-License-Identifier: MIT OR Apache-2.0
"""Writes site/books-web-window.zip: the window that runs the books' drawing
programs, for a reader who wants it on their own machine.

    python3 tools/site/books_window.py BOOKS_DIR

BOOKS_DIR is the `books` folder of the books' repository. Its
`window-examples/local` holds the page with a text box and a Run button, and
its README. The window itself is site/ui-demo/sketch, built by
tools/site/ui_demo.sh: run that first when the example changed. The zip is
served at dovy.cc/books-web-window.zip and attached to each release.
"""
import os
import sys
import zipfile

ROOT = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
SITE = os.path.join(ROOT, "site")
NAME = "books-web-window"


def main():
    if len(sys.argv) != 2:
        sys.exit(__doc__)
    local = os.path.join(sys.argv[1], "window-examples", "local")
    sketch = os.path.join(SITE, "ui-demo", "sketch")
    files = [(f"{NAME}/{f}", os.path.join(local, f)) for f in ("index.html", "README.txt")]
    files += [(f"{NAME}/sketch/{f}", os.path.join(sketch, f)) for f in ("index.html", "sketch.js", "sketch.wasm")]
    out = os.path.join(SITE, NAME + ".zip")
    with zipfile.ZipFile(out, "w", zipfile.ZIP_DEFLATED, compresslevel=9) as z:
        for name, path in files:
            # One date for every file, so that the same files give the same zip.
            info = zipfile.ZipInfo(name, date_time=(2027, 1, 1, 0, 0, 0))
            info.compress_type = zipfile.ZIP_DEFLATED
            info.external_attr = 0o644 << 16
            z.writestr(info, open(path, "rb").read())
    print(f"{out}: {len(files)} files, {os.path.getsize(out)} bytes")


if __name__ == "__main__":
    main()
