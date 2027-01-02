#!/usr/bin/env python3
# Copyright (c) 2026 Nassim MOUALEK
# SPDX-License-Identifier: MIT OR Apache-2.0
"""Writes site/demo.html, its copy site/books-demo.html and site/demo-book-N.json: the programs of the four
Dovy books, with the solutions of the exercises.

Every single-file program is listed with the output the book prints. A program
that the playground runs, printing exactly that output, gets a Run button; the
others are shown with the book's output and are run with the `dovy` command.

    python3 tools/site/book_demo.py BOOKS_DIR RUNNER_URL

BOOKS_DIR is the `books` folder of the books' repository: `code/` holds the
programs of the first two books, `3-book/listings/` those of the third, and
the fourth is read from its chapters. RUNNER_URL is a playground address that
answers a POST of the source with JSON, such as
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


def item(url, name, source, want, stats):
    source = source.rstrip() + "\n"
    stats[0] += 1
    got = run(url, source)
    runs = bool(got.get("ok")) and got.get("output", "").strip() == want.strip()
    stats[1] += runs
    return {"name": name, "code": source, "out": want.strip("\n"), "run": runs}


def heading(path):
    for line in open(path, encoding="utf-8"):
        if line.startswith("# "):
            return line[2:].strip()
    return os.path.basename(path)


def chapter_files(books_dir, book):
    d = os.path.join(books_dir, book, "chapters")
    out = []
    for f in sorted(os.listdir(d)):
        m = re.match(r"(\d+)-.*\.md$", f)
        if m and int(m.group(1)):
            out.append((int(m.group(1)), os.path.join(d, f)))
    return out


def from_package(base, url, stats):
    """Books whose programs are files: chapter/examples and chapter/solutions."""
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
                items.append(item(url, example_title(kind, f[:-5]), open(os.path.join(d, f), encoding="utf-8").read(),
                                  open(expected, encoding="utf-8").read(), stats))
        if items:
            chapters.append((order, {"title": ch_title, "examples": items}))
    chapters.sort(key=lambda c: c[0])
    return [c for _, c in chapters]


def from_listings(books_dir, book, url, stats):
    """A book whose programs are listings/chNN/name.dovy beside name.out."""
    chapters = []
    for n, path in chapter_files(books_dir, book):
        d = os.path.join(books_dir, book, "listings", "ch%02d" % n)
        if not os.path.isdir(d):
            continue
        items = []
        for f in sorted(os.listdir(d)):
            out = os.path.join(d, f[:-5] + ".out")
            if f.endswith(".dovy") and os.path.exists(out):
                # A recorded run: the command, what it printed, the exit status.
                want = re.sub(r"\A\$ [^\n]*\n|\n?\[exit \d+\]\s*\Z", "", open(out, encoding="utf-8").read())
                items.append(item(url, f, open(os.path.join(d, f), encoding="utf-8").read(), want, stats))
        if items:
            chapters.append({"title": f"{n}. {heading(path)}", "examples": items})
    return chapters


# Stop at the next fence even if this listing has no output of its own.
FENCE = re.compile(r'^```dovy([^\n]*)\n((?:(?!^```).)*?)^```\n\s*^```output\n((?:(?!^```).)*?)^```', re.S | re.M)


def from_chapters(books_dir, book, url, stats):
    """A book whose programs are read from its chapters: a Dovy listing with a
    `main`, followed by the output it prints."""
    chapters = []
    for n, path in chapter_files(books_dir, book):
        text = open(path, encoding="utf-8").read()
        items, seen = [], {}
        for m in FENCE.finditer(text):
            if "fun main(" not in m.group(2):
                continue
            title = re.search(r'title="([^"]+)"', m.group(1))
            above = re.findall(r"^#{2,4} (.+)$", text[:m.start()], re.M)
            name = title.group(1) if title else (above[-1] if above else "Program")
            name = re.sub(r"[`*]", "", name)
            seen[name] = seen.get(name, 0) + 1
            if seen[name] > 1:
                name = f"{name} ({seen[name]})"
            items.append(item(url, name, m.group(2), m.group(3), stats))
        if items:
            chapters.append({"title": f"{n}. {heading(path)}", "examples": items})
    return chapters


def collect(books_dir, url):
    stats = [0, 0]
    code = os.path.join(books_dir, "code")
    books = [
        {"title": "Dovy from Zero", "chapters": from_package(os.path.join(code, "dovy-from-zero"), url, stats)},
        {"title": "Fluent in Dovy", "chapters": from_package(os.path.join(code, "fluent-in-dovy"), url, stats)},
        {"title": "Advanced Dovy", "chapters": from_listings(books_dir, "3-book", url, stats)},
        {"title": "The Dovy Way", "chapters": from_chapters(books_dir, "4-book", url, stats)},
    ]
    return books, stats


def window():
    """The section with a Dovy-UI window that runs in the page: the drawing of
    products/ui/examples/drawing, built by tools/site/ui_demo.sh."""
    path = os.path.join(ROOT, "products", "ui", "examples", "drawing", "src")
    read = lambda name: open(os.path.join(path, name), encoding="utf-8").read().split("\n\n", 1)[1].strip()
    code = html.escape(read("main.dovy"), quote=False), html.escape(read("drawing.dovy"), quote=False)
    return f"""  <section class="band" id="window">
    <div class="wrap">
      <h2>A window with graphics</h2>
      <p class="section-lead">This is a Dovy-UI program running in your browser. Choose a colour and move the slider. The same code opens a window on Linux, Windows and macOS.</p>
      <div class="code-card demo-window">
        <div class="code-head"><span></span><span></span><span></span><em>Draw in a window</em></div>
        <div class="demo-screen"><img src="img/dovy-ui-drawing.png" alt="A window with a flower of eight petals, a bar chart, a list of colours and a slider" width="640" height="400" loading="lazy"><button id="demo-open" class="btn primary" type="button">&#9654; Run it here</button></div>
      </div>
      <p class="play-fine">It loads 0.8 to 3&nbsp;MB when you start it. Learn how it works in the <a href="tutorials/14-user-interfaces.html#graphics-in-a-window">tutorial on user interfaces</a>.</p>
      <details class="demo-source"><summary>The code of this window</summary>
      <div class="code-card"><div class="code-head"><span></span><span></span><span></span><em>main.dovy</em></div><pre><code class="dovy">{code[0]}</code></pre></div>
      <div class="code-card"><div class="code-head"><span></span><span></span><span></span><em>drawing.dovy</em></div><pre><code class="dovy">{code[1]}</code></pre></div>
      </details>
    </div>
    <style>
      .demo-window {{ max-width: 640px; margin: 18px auto; }}
      .demo-screen {{ position: relative; overflow-x: auto; background: #fff; }}
      .demo-screen img, .demo-screen iframe {{ display: block; width: 640px; height: 400px; border: 0; max-width: none; }}
      .demo-screen .btn {{ position: absolute; left: 50%; top: 50%; transform: translate(-50%, -50%); }}
      .demo-source {{ margin-top: 14px; }} .demo-source summary {{ cursor: pointer; font-weight: 600; }} .demo-source .code-card {{ margin: 14px 0; }}
      @media (max-width: 700px) {{ .demo-screen .btn {{ left: 160px; }} }}
    </style>
    <script>
      document.getElementById("demo-open").addEventListener("click", () => {{
        const frame = document.createElement("iframe");
        frame.src = "ui-demo/index.html";
        frame.title = "Draw in a window";
        document.querySelector(".demo-screen").replaceChildren(frame);
      }});
    </script>
  </section>
"""


def page(template, books, count, runnable):
    title = "Dovy book examples you can run"
    desc = f"{count} examples and exercise solutions from the four Dovy books, with the output each prints. {runnable} of them run on dovy.cc in Dovy's script sandbox."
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
      <p class="section-lead">{count} examples from the four Dovy books, with the solutions of the exercises and the output each one prints. {runnable} of them run right here: change them and run them again.</p>
      <div class="play-bar">
        <label>Book <select id="demo-book"></select></label>
        <label>Chapter <select id="demo-chapter"></select></label>
        <label>Example <select id="demo-example"></select></label>
      </div>
      <div class="play-bar demo-run-bar">
        <button id="play-run" class="btn primary" type="button" title="Ctrl+N runs too">&#9654; Run</button>
        <button id="demo-prev" class="btn" type="button">Previous example</button>
        <button id="demo-next" class="btn" type="button">Next example</button>
        <button id="demo-reset" class="btn" type="button">Reset the code</button>
        <span class="play-note" id="play-note"></span>
      </div>
      <div class="code-card play-card">
        <div class="code-head"><span></span><span></span><span></span><em id="demo-file">example.dovy</em></div>
        <textarea id="play-code" spellcheck="false" aria-label="Dovy code"></textarea>
      </div>
      <pre class="run-out play-out" id="play-out" aria-live="polite" hidden></pre>
      <p class="play-fine">A program with a Run button was run in this sandbox and printed what the book prints. Each run has no files, network or environment, 300&nbsp;ms and 8&nbsp;MB. The other programs use classes, files, tasks or packages the sandbox leaves out: they are shown with the book's output and run with the <code>dovy</code> command. Projects of several files are in the <a href="books-code.html">code of the books</a>.</p>
    </div>
  </section>
""" + window() + "</main>"
    t = t[:a] + main + t[b:]
    a = t.rindex("<script>\n{")
    b = t.index("</script>", a) + len("</script>")
    script = """<script>
{
  const $ = (id) => document.getElementById(id);
  const book = $("demo-book"), chapter = $("demo-chapter"), example = $("demo-example");
  const code = $("play-code"), out = $("play-out"), run = $("play-run"), note = $("play-note"), file = $("demo-file");
  let BOOKS = [];
  const fill = (select, items) => { select.length = 0; items.forEach((x, i) => select.add(new Option(x.title || label(x), i))); };
  const current = () => BOOKS[book.value].chapters[chapter.value].examples[example.value];
  const show = () => {
    const e = current();
    code.value = e.code; out.className = "run-out play-out";
    run.disabled = !e.run; out.hidden = e.run; out.textContent = e.run ? "" : e.out || "(no output)";
    note.textContent = e.run ? "" : "The book’s output is below. Use the Dovy command locally and include any earlier definitions or files the chapter specifies.";
    file.textContent = BOOKS[book.value].title + " · " + BOOKS[book.value].chapters[chapter.value].title;
    history.replaceState(null, "", "#" + [book.value, chapter.value, example.value].join("-"));
  };
  const pickChapter = () => { fill(example, BOOKS[book.value].chapters[chapter.value].examples); show(); };
  const load = async (i) => {
    if (!BOOKS[i].chapters) BOOKS[i].chapters = (await (await fetch("demo-book-" + (Number(i) + 1) + ".json?v=__VERSION__")).json()).chapters;
  };
  const pickBook = async () => { await load(book.value); fill(chapter, BOOKS[book.value].chapters); pickChapter(); };
  const label = (e) => (e.run ? "\u25B6 " : "") + e.name;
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
  $("demo-prev").addEventListener("click", async () => {
    const lastOf = (select) => { select.value = select.length - 1; };
    if (Number(example.value) > 0) { example.value = Number(example.value) - 1; show(); return; }
    if (Number(chapter.value) > 0) chapter.value = Number(chapter.value) - 1;
    else {
      book.value = Number(book.value) > 0 ? Number(book.value) - 1 : book.length - 1;
      await load(book.value); fill(chapter, BOOKS[book.value].chapters); lastOf(chapter);
    }
    fill(example, BOOKS[book.value].chapters[chapter.value].examples); lastOf(example); show();
  });
  async function go() {
    if (!current().run) return;
    run.disabled = true; out.hidden = false; out.className = "run-out play-out"; out.textContent = "Running…";
    try {
      const r = await fetch("/demo/play/run", { method: "POST", headers: { "Content-Type": "text/plain; charset=utf-8" }, body: code.value });
      if (r.status === 429) throw new Error("too many runs in a minute, try again shortly");
      const j = await r.json();
      out.textContent = (j.output || "") + (j.error ? (j.output ? "\\n" : "") + j.error : "") || "(no output)";
      if (!j.ok) out.classList.add("run-err");
      note.textContent = j.ok ? "Ran in " + j.ms + " ms on dovy.cc" : "";
    } catch (e) { out.classList.add("run-err"); out.textContent = "Could not run it: " + e.message; }
    run.disabled = false;
  }
  run.addEventListener("click", go);
  code.addEventListener("keydown", (e) => {
    if (e.ctrlKey && !e.metaKey && !e.altKey && (e.key === "n" || e.key === "N" || e.key === "Enter")) { e.preventDefault(); go(); }
    if (e.key === "Tab" && !e.shiftKey) { e.preventDefault(); code.setRangeText("    ", code.selectionStart, code.selectionEnd, "end"); }
  });
  BOOKS = __BOOKS__.map((title) => ({ title }));
  fill(book, BOOKS);
  (async () => {
    const want = (location.hash.match(/^#(\\d+)-(\\d+)-(\\d+)$/) || []).slice(1).map(Number);
    if (want.length === 3 && BOOKS[want[0]]) {
      await load(want[0]);
      const b = BOOKS[want[0]];
      if (b.chapters[want[1]] && b.chapters[want[1]].examples[want[2]]) {
        book.value = want[0]; fill(chapter, b.chapters); chapter.value = want[1];
        fill(example, b.chapters[want[1]].examples); example.value = want[2]; show(); return;
      }
    }
    await pickBook();
  })().catch((e) => { out.hidden = false; out.classList.add("run-err"); out.textContent = "Could not load the examples: " + e.message; });
}
</script>"""
    return t[:a] + script + t[b:]


def main():
    if len(sys.argv) != 3:
        sys.exit(__doc__)
    books_dir, url = sys.argv[1], sys.argv[2]
    books, (count, runnable) = collect(books_dir, url)
    if runnable == 0:
        sys.exit(f"no example ran at {url}: is the playground up?")
    version = 0
    for i, b in enumerate(books):
        data = json.dumps({"chapters": b["chapters"]}, ensure_ascii=False, separators=(",", ":"))
        version = (version * 31 + sum(data.encode())) % 10**8
        with open(os.path.join(SITE, f"demo-book-{i + 1}.json"), "w", encoding="utf-8") as f:
            f.write(data + "\n")
    old = os.path.join(SITE, "demo-examples.json")
    if os.path.exists(old):
        os.remove(old)
    template = open(os.path.join(SITE, "playground.html"), encoding="utf-8").read()
    html_page = page(template, books, count, runnable)
    html_page = html_page.replace("__VERSION__", str(version)).replace("__BOOKS__", json.dumps([b["title"] for b in books]))
    with open(os.path.join(SITE, "demo.html"), "w", encoding="utf-8") as f:
        f.write(html_page)
    # The same page under the address the books print, so that demo.html
    # can change later without breaking them.
    with open(os.path.join(SITE, "books-demo.html"), "w", encoding="utf-8") as f:
        f.write(html_page.replace("https://dovy.cc/demo.html", "https://dovy.cc/books-demo.html"))
    print(f"{count} programs, {runnable} run as scripts and print what the book prints")
    for b in books:
        n = sum(len(c["examples"]) for c in b["chapters"])
        r = sum(e["run"] for c in b["chapters"] for e in c["examples"])
        print(f"  {b['title']}: {n} in {len(b['chapters'])} chapters, {r} run here")


if __name__ == "__main__":
    main()
