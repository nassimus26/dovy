#!/usr/bin/env python3
# Copyright (c) 2026 Nassim MOUALEK
# SPDX-License-Identifier: MIT OR Apache-2.0
"""Writes site/demo.html and site/demo-examples.json: the examples of the Dovy
books that run as scripts, each with a Run button.

An example is kept only when the playground runs it and prints exactly what the
book prints, so the page never shows an example that fails.

    python3 tools/site/book_demo.py BOOKS_CODE_DIR RUNNER_URL

BOOKS_CODE_DIR is the `code` folder of the books (one folder per book, then one
per chapter, with `examples/` and `solutions/`). RUNNER_URL is a playground
address that answers a POST of the source with JSON, such as
http://127.0.0.1:8096/demo/play/run for a local `dovy serve` of the site.
"""
import html
import json
import os
import re
import sys
import time
import urllib.error
import urllib.request

ROOT = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
SITE = os.path.join(ROOT, "site")
BOOKS = [("dovy-from-zero", "Dovy from Zero"), ("fluent-in-dovy", "Fluent in Dovy")]
SMALL = {"a", "an", "and", "the", "of", "to", "in", "with", "for", "on", "or", "by", "at", "as", "is", "it"}


def run(url, source):
    req = urllib.request.Request(url, data=source.encode(), headers={"Content-Type": "text/plain; charset=utf-8"})
    for attempt in range(8):
        try:
            with urllib.request.urlopen(req, timeout=30) as r:
                return json.load(r)
        except urllib.error.HTTPError as e:
            if e.code != 429:  # a refused example is simply left out
                return {"ok": False, "output": "", "error": str(e)}
            time.sleep(15)  # the playground's limit of runs in a minute: wait for the next one
        except Exception as e:
            return {"ok": False, "output": "", "error": str(e)}
    sys.exit(f"{url} keeps answering 429: raise runs_per_minute in its site.toml, or run this again later")


def words(slug):
    parts = slug.split("-")
    out = [w if (i and w in SMALL) else w[:1].upper() + w[1:] for i, w in enumerate(parts)]
    return " ".join(out)


def chapter_title(folder):
    m = re.match(r"ch(\d+)-(.*)", folder)
    if m:
        n = int(m.group(1))
        return n, f"{n}. {words(m.group(2))}" if n else words(m.group(2))
    m = re.match(r"appendix-([a-z])-(.*)", folder)
    if m:
        return 900 + ord(m.group(1)), f"Appendix {m.group(1).upper()}. {words(m.group(2))}"
    return 999, words(folder)


def example_title(kind, name):
    m = re.match(r"(\d+)\.(\d+)-(.*)", name)
    if kind == "solutions" and m:
        return f"Exercise {int(m.group(1))}.{int(m.group(2))}: {words(m.group(3))}"
    m = re.match(r"\d+-(.*)", name)
    return words(m.group(1) if m else name)


def collect(code_dir, url):
    books, tested = [], 0
    for slug, title in BOOKS:
        base = os.path.join(code_dir, slug)
        chapters = []
        for folder in sorted(os.listdir(base)):
            if not os.path.isdir(os.path.join(base, folder)):
                continue
            order, ch_title = chapter_title(folder)
            items = []
            for kind in ("examples", "solutions"):
                d = os.path.join(base, folder, kind)
                if not os.path.isdir(d):
                    continue
                for f in sorted(os.listdir(d)):
                    expected = os.path.join(d, f[:-5] + ".expected.txt")
                    if not f.endswith(".dovy") or not os.path.exists(expected):
                        continue
                    source = open(os.path.join(d, f), encoding="utf-8").read()
                    want = open(expected, encoding="utf-8").read()
                    tested += 1
                    got = run(url, source)
                    if got.get("ok") and got.get("output", "").strip() == want.strip():
                        items.append({"name": example_title(kind, f[:-5]), "code": source.rstrip() + "\n"})
            if items:
                chapters.append((order, {"title": ch_title, "examples": items}))
        chapters.sort(key=lambda c: c[0])
        books.append({"title": title, "chapters": [c for _, c in chapters]})
    return books, tested


def page(template, books, count):
    title = "Dovy book examples you can run"
    desc = f"{count} examples from the Dovy books, each running on dovy.cc in Dovy's script sandbox. Edit them and run them again."
    t = template
    t = t.replace("Dovy playground: run Dovy in your browser", title)
    t = t.replace("Write Dovy and run it on dovy.cc's own shared hosting, in Dovy's script sandbox.", desc)
    t = t.replace("https://dovy.cc/playground.html", "https://dovy.cc/demo.html")
    t = t.replace('"name": "Playground"', '"name": "Book examples"')
    a, b = t.index("<main"), t.index("</main>") + len("</main>")
    main = f"""<main id="top" class="section-page">
  <section class="band play">
    <div class="wrap">
      <h1 class="as-h2">Book examples you can run</h1>
      <p class="section-lead">{count} examples from <em>Dovy from Zero</em> and <em>Fluent in Dovy</em>, exactly as printed. Choose one, run it, change it and run it again. The code runs on dovy.cc's own shared hosting, in Dovy's script sandbox.</p>
      <div class="play-bar">
        <label>Book <select id="demo-book"></select></label>
        <label>Chapter <select id="demo-chapter"></select></label>
        <label>Example <select id="demo-example"></select></label>
      </div>
      <div class="play-bar demo-run-bar">
        <button id="play-run" class="btn primary" type="button">&#9654; Run</button>
        <button id="demo-next" class="btn" type="button">Next example</button>
        <button id="demo-reset" class="btn" type="button">Reset the code</button>
        <span class="play-note" id="play-note">Ctrl+Enter runs too</span>
      </div>
      <div class="code-card play-card">
        <div class="code-head"><span></span><span></span><span></span><em id="demo-file">example.dovy</em></div>
        <textarea id="play-code" spellcheck="false" aria-label="Dovy code"></textarea>
      </div>
      <pre class="run-out play-out" id="play-out" aria-live="polite" hidden></pre>
      <p class="play-fine">Every example here was run in this sandbox and printed what the book prints. Each run has no files, network or environment, 300&nbsp;ms, 8&nbsp;MB and 64&nbsp;KB of output, and keeps nothing. Scripts are the part of Dovy that runs without compiling, so the examples that need classes, traits, files or tasks are in the books and in the <a href="get-started.html">compiler</a>, not on this page. To write your own from an empty page, use the <a href="playground.html">playground</a>.</p>
    </div>
  </section>
</main>"""
    t = t[:a] + main + t[b:]
    a = t.rindex("<script>\n{")
    b = t.index("</script>", a) + len("</script>")
    script = """<script>
{
  const $ = (id) => document.getElementById(id);
  const book = $("demo-book"), chapter = $("demo-chapter"), example = $("demo-example");
  const code = $("play-code"), out = $("play-out"), run = $("play-run"), note = $("play-note"), file = $("demo-file");
  let BOOKS = [];
  const fill = (select, items) => { select.length = 0; items.forEach((x, i) => select.add(new Option(x.title || x.name, i))); };
  const current = () => BOOKS[book.value].chapters[chapter.value].examples[example.value];
  const show = () => {
    const e = current();
    code.value = e.code; out.hidden = true; note.textContent = "Ctrl+Enter runs too";
    file.textContent = BOOKS[book.value].title + " · " + BOOKS[book.value].chapters[chapter.value].title;
    history.replaceState(null, "", "#" + [book.value, chapter.value, example.value].join("-"));
  };
  const pickChapter = () => { fill(example, BOOKS[book.value].chapters[chapter.value].examples); show(); };
  const pickBook = () => { fill(chapter, BOOKS[book.value].chapters); pickChapter(); };
  book.addEventListener("change", pickBook);
  chapter.addEventListener("change", pickChapter);
  example.addEventListener("change", show);
  $("demo-reset").addEventListener("click", show);
  $("demo-next").addEventListener("click", () => {
    if (Number(example.value) + 1 < example.length) { example.value = Number(example.value) + 1; show(); }
    else if (Number(chapter.value) + 1 < chapter.length) { chapter.value = Number(chapter.value) + 1; pickChapter(); }
    else if (Number(book.value) + 1 < book.length) { book.value = Number(book.value) + 1; pickBook(); }
    else { book.value = 0; pickBook(); }
  });
  async function go() {
    run.disabled = true; out.hidden = false; out.className = "run-out play-out"; out.textContent = "Running…";
    try {
      const r = await fetch("/demo/play/run", { method: "POST", headers: { "Content-Type": "text/plain; charset=utf-8" }, body: code.value });
      if (r.status === 429) throw new Error("too many runs in a minute, try again shortly");
      const j = await r.json();
      out.textContent = (j.output || "") + (j.error ? (j.output ? "\\n" : "") + j.error : "") || "(no output)";
      if (!j.ok) out.classList.add("run-err");
      note.textContent = j.ok ? "Ran in " + j.ms + " ms on dovy.cc" : "Ctrl+Enter runs too";
    } catch (e) { out.classList.add("run-err"); out.textContent = "Could not run it: " + e.message; }
    run.disabled = false;
  }
  run.addEventListener("click", go);
  code.addEventListener("keydown", (e) => {
    if (e.key === "Enter" && (e.ctrlKey || e.metaKey)) { e.preventDefault(); go(); }
    if (e.key === "Tab" && !e.shiftKey) { e.preventDefault(); code.setRangeText("    ", code.selectionStart, code.selectionEnd, "end"); }
  });
  fetch("demo-examples.json?v=__VERSION__").then((r) => r.json()).then((data) => {
    BOOKS = data.books;
    fill(book, BOOKS);
    const want = (location.hash.match(/^#(\\d+)-(\\d+)-(\\d+)$/) || []).slice(1).map(Number);
    if (want.length === 3 && BOOKS[want[0]] && BOOKS[want[0]].chapters[want[1]] && BOOKS[want[0]].chapters[want[1]].examples[want[2]]) {
      book.value = want[0]; fill(chapter, BOOKS[want[0]].chapters); chapter.value = want[1];
      fill(example, BOOKS[want[0]].chapters[want[1]].examples); example.value = want[2]; show();
    } else pickBook();
  }).catch((e) => { out.hidden = false; out.classList.add("run-err"); out.textContent = "Could not load the examples: " + e.message; });
}
</script>"""
    return t[:a] + script + t[b:]


def main():
    if len(sys.argv) != 3:
        sys.exit(__doc__)
    code_dir, url = sys.argv[1], sys.argv[2]
    books, tested = collect(code_dir, url)
    books = [b for b in books if b["chapters"]]
    count = sum(len(c["examples"]) for b in books for c in b["chapters"])
    if count == 0:
        sys.exit(f"no example ran at {url}: is the playground up?")
    data = json.dumps({"books": books}, ensure_ascii=False, separators=(",", ":"))
    with open(os.path.join(SITE, "demo-examples.json"), "w", encoding="utf-8") as f:
        f.write(data + "\n")
    template = open(os.path.join(SITE, "playground.html"), encoding="utf-8").read()
    version = str(abs(hash(data)) % 10**8)
    with open(os.path.join(SITE, "demo.html"), "w", encoding="utf-8") as f:
        f.write(page(template, books, count).replace("__VERSION__", version))
    print(f"{count} of {tested} examples run as scripts and print what the book prints")
    for b in books:
        print(f"  {b['title']}: {sum(len(c['examples']) for c in b['chapters'])} in {len(b['chapters'])} chapters")


if __name__ == "__main__":
    main()
