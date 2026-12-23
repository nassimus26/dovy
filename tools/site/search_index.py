#!/usr/bin/env python3
# Copyright (c) 2026 Nassim MOUALEK
# SPDX-License-Identifier: MIT OR Apache-2.0
"""Write search-index.json for dovy.cc's search box (site/search.js).

Usage: search_index.py <site folder>. One entry per page and per heading
with an id: the page title, the heading, its link and the start of its text.
deploy.sh runs it on the staged site, so the index always matches what is
published and is never committed.
"""
import html, json, os, re, sys
from html.parser import HTMLParser

SKIP_DIRS = {"DovyAdmin", "DvAdmin", "videos", "img", "data"}
SKIP_FILES = {"newsletter-admin.php"}

class Page(HTMLParser):
    def __init__(self):
        super().__init__(convert_charrefs=True)
        self.title = ""; self.desc = ""; self.sections = []
        self._in = None; self._skip = 0; self._cur = None; self._buf = []
    def handle_starttag(self, tag, attrs):
        a = dict(attrs)
        if tag in ("script", "style", "nav", "header", "footer", "svg"): self._skip += 1; return
        if tag == "title": self._in = "title"
        if tag == "meta" and a.get("name") == "description": self.desc = a.get("content", "")
        if tag in ("h1", "h2", "h3") and not self._skip:
            self._flush(); self._cur = {"id": a.get("id", ""), "h": "", "t": ""}; self._in = "h"
    def handle_endtag(self, tag):
        if tag in ("script", "style", "nav", "header", "footer", "svg"): self._skip = max(0, self._skip - 1); return
        if tag == "title" and self._in == "title": self._in = None
        if tag in ("h1", "h2", "h3") and self._in == "h": self._in = None
    def handle_data(self, d):
        if self._in == "title": self.title += d; return
        if self._skip: return
        if self._in == "h" and self._cur is not None: self._cur["h"] += d; return
        if self._cur is not None and len(self._cur["t"]) < 1200: self._cur["t"] += d
    def _flush(self):
        if self._cur and self._cur["h"].strip(): self.sections.append(self._cur)
    def close(self):
        super().close(); self._flush()

def clean(s, n):
    s = re.sub(r"\s+", " ", html.unescape(s)).strip()
    return s if len(s) <= n else s[:n].rsplit(" ", 1)[0] + "…"

def main(root):
    out = []
    for d, dirs, files in os.walk(root):
        dirs[:] = sorted(x for x in dirs if x not in SKIP_DIRS and not x.startswith("."))
        for f in sorted(files):
            if not f.endswith(".html") or f in SKIP_FILES: continue
            path = os.path.join(d, f); rel = os.path.relpath(path, root).replace(os.sep, "/")
            p = Page()
            try: p.feed(open(path, encoding="utf-8", errors="replace").read()); p.close()
            except Exception: continue
            title = clean(p.title.split("|")[0].split(" — ")[0], 90) or rel
            out.append({"u": rel, "p": title, "h": "", "t": clean(p.desc, 180)})
            for s in p.sections:
                h = clean(s["h"], 100)
                if not h or h == title: continue
                out.append({"u": rel + ("#" + s["id"] if s["id"] else ""), "p": title, "h": h, "t": clean(s["t"], 700)})
    with open(os.path.join(root, "search-index.json"), "w", encoding="utf-8") as fh:
        json.dump(out, fh, ensure_ascii=False, separators=(",", ":"))
    print(f"search-index.json: {len(out)} entries")

if __name__ == "__main__":
    main(sys.argv[1] if len(sys.argv) > 1 else "site")
