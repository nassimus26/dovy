#!/usr/bin/env python3
# Copyright (c) 2026 Nassim MOUALEK
# SPDX-License-Identifier: MIT OR Apache-2.0
"""Writes site/demo.html, its copy site/books-demo.html and site/demo-book-N.json: the programs of the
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

Each book also has a program that draws in a window: BOOKS_DIR/window-examples/index.json
lists them with their book and chapter. They are added to the chooser, and their Run button
opens the window of site/ui-demo/sketch in the page.

    python3 tools/site/book_demo.py BOOKS_DIR --keep

does not run the programs again: it keeps the examples of site/demo-book-N.json as they
are, and writes the window examples and the pages.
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


def example_title(kind, name, folder=""):
    """`7.3 Lists` for ch07-.../examples/03-lists.dovy: the number is the one of the
    file in the books' code, so a reader finds the same program in both places."""
    m = re.match(r"(\d+|[A-Z])\.(\d+)-(.*)", name)
    if kind == "solutions" and m:
        return f"Exercise {m.group(1).lstrip('0') or '0'}.{int(m.group(2))}: {words(m.group(3))}"
    m = re.match(r"(\d+)-(.*)", name)
    if not m:
        return words(name)
    ch = re.match(r"ch(\d+)-", folder)
    ap = re.match(r"appendix-([a-z])-", folder)
    part = (str(int(ch.group(1))) if int(ch.group(1)) else "P") if ch else ap.group(1).upper() if ap else ""
    return f"{part}.{int(m.group(1))} {words(m.group(2))}" if part else words(m.group(2))


def package_files(base):
    """The programs of a book of files, as from_package lists them: (chapter title, kind, folder, file)."""
    out = []
    for folder in sorted(os.listdir(base)):
        if not os.path.isdir(os.path.join(base, folder)):
            continue
        order, ch_title = chapter_title(folder)
        for kind in ("examples", "solutions"):
            d = os.path.join(base, folder, kind)
            if not os.path.isdir(d):
                continue
            for f in sorted(os.listdir(d)):
                if f.endswith(".dovy") and os.path.exists(os.path.join(d, f[:-5] + ".expected.txt")):
                    out.append((ch_title, kind, folder, f))
    return out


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
                items.append(item(url, example_title(kind, f[:-5], folder), open(os.path.join(d, f), encoding="utf-8").read(),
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
        {"title": TITLES[0], "chapters": from_package(os.path.join(code, "dovy-from-zero"), url, stats)},
        {"title": TITLES[1], "chapters": from_package(os.path.join(code, "fluent-in-dovy"), url, stats)},
        {"title": TITLES[2], "chapters": from_listings(books_dir, "3-book", url, stats)},
        {"title": TITLES[3], "chapters": from_chapters(books_dir, "4-book", url, stats)},
    ]
    return books, stats


TITLES = ["Dovy from Zero", "Fluent in Dovy", "Advanced Dovy", "The Dovy Way"]


def kept(books_dir):
    """The examples as the last run wrote them, without the window examples. The
    books of files get their names again, from the files as they are now."""
    books, stats = [], [0, 0]
    for i, title in enumerate(TITLES):
        chapters = json.load(open(os.path.join(SITE, f"demo-book-{i + 1}.json"), encoding="utf-8"))["chapters"]
        for c in chapters:
            c["examples"] = [e for e in c["examples"] if not e.get("window")]
        chapters = [c for c in chapters if c["examples"]]
        if i < len(BOOKS):
            files = package_files(os.path.join(books_dir, "code", BOOKS[i][0]))
            base, lost = os.path.join(books_dir, "code", BOOKS[i][0]), 0
            for c in chapters:
                mine = [(kind, folder, f) for ch_title, kind, folder, f in files if ch_title == c["title"]]
                title_of = lambda x: example_title(x[0], x[2][:-5], x[1])
                plain = lambda x: example_title(x[0], x[2][:-5])
                # A kept example is the file that holds the same code; or, when the
                # code changed since, the file at the same place under the same heading.
                by_code = {}
                for x in mine:
                    code = open(os.path.join(base, x[1], x[0], x[2]), encoding="utf-8").read().rstrip() + "\n"
                    by_code.setdefault(code, x)
                for n, e in enumerate(c["examples"]):
                    bare = lambda name: re.sub(r"^(\d+|[A-Z])\.\d+ | \(\d+\)$", "", name)
                    old = bare(e["name"])
                    same = [x for x in mine if plain(x) == old]
                    kept_same = [k for k in c["examples"] if bare(k["name"]) == old]
                    if e["code"] in by_code:
                        e["new"] = title_of(by_code[e["code"]])
                    elif len(mine) == len(c["examples"]):
                        e["new"] = title_of(mine[n])
                    elif len(same) == len(kept_same):
                        e["new"] = title_of(same[[id(k) for k in kept_same].index(id(e))])
                    else:
                        lost += 1
                for e in c["examples"]:
                    e["name"] = e.pop("new", e["name"])
            if lost:
                print(f"  {title}: {lost} examples could not be matched to a file of the books' code: run without --keep")
        stats[0] += sum(len(c["examples"]) for c in chapters)
        stats[1] += sum(e["run"] for c in chapters for e in c["examples"])
        books.append({"title": title, "chapters": chapters})
    return books, stats


def add_windows(books_dir, books, stats):
    """One program that draws for each book, at the end of its chapter. A book or
    a chapter that is not in the chooser yet is added."""
    folder = os.path.join(books_dir, "window-examples")
    number = lambda title: int(re.match(r"(\d+)\.", title).group(1)) if re.match(r"\d+\.", title) else 0
    for w in json.load(open(os.path.join(folder, "index.json"), encoding="utf-8")):
        book = next((b for b in books if b["title"] == w["book"]), None)
        if book is None:
            book = {"title": w["book"], "chapters": []}
            books.append(book)
        chapter = next((c for c in book["chapters"] if number(c["title"]) == number(w["chapter"])), None)
        if chapter is None:
            chapter = {"title": w["chapter"], "examples": []}
            at = sum(1 for c in book["chapters"] if number(c["title"]) < number(w["chapter"]))
            book["chapters"].insert(at, chapter)
        code = open(os.path.join(folder, w["file"]), encoding="utf-8").read().rstrip() + "\n"
        chapter["examples"].append({"name": w["title"], "code": code, "out": "", "run": True, "window": True})
        stats[0] += 1
        stats[1] += 1


def ranked(book):
    """A book read from its chapters has no files to name its programs after: each
    gets its chapter and its rank there, `11.5 Naive version`."""
    for c in book["chapters"]:
        n = re.match(r"(\d+)\.", c["title"])
        for k, e in enumerate(c["examples"], 1):
            base = re.sub(r"^\d+\.\d+ | \(\d+\)$", "", e["name"])
            e["name"] = f"{n.group(1)}.{k} {base}" if n else base


def distinct(books):
    """Several programs of one section share its name: the second one on gets its rank."""
    for b in books:
        for c in b["chapters"]:
            seen = {}
            for e in c["examples"]:
                base = re.sub(r" \(\d+\)$", "", e["name"])
                seen[base] = seen.get(base, 0) + 1
                e["name"] = base if seen[base] == 1 else f"{base} ({seen[base]})"


def page(template, books, count, runnable):
    title = "Dovy book examples you can run"
    desc = f"{count} examples and exercise solutions from the Dovy books, with the output each prints. {runnable} of them run on dovy.cc in Dovy's script sandbox."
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
      <p class="section-lead">{count} examples from the Dovy books, with the solutions of the exercises and the output each one prints. {runnable} of them run right here: change them and run them again.</p>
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
        <div class="play-edit"><pre class="play-paint" aria-hidden="true"><code class="dovy frag" id="play-paint"></code></pre><textarea id="play-code" wrap="off" spellcheck="false" aria-label="Dovy code"></textarea></div>
      </div>
      <style>
        /* The colours of the code: the text box is see-through, and a copy of its text, coloured, lies under it. */
        .play-edit {{ position: relative; }}
        .play-edit .play-paint {{ position: absolute; inset: 0; margin: 0; padding: 18px 20px; overflow: hidden; pointer-events: none; font: 13.5px/1.6 var(--mono); tab-size: 4; white-space: pre; color: var(--code-ink); }}
        .play-edit .play-paint code {{ display: block; font: inherit; white-space: pre; }}
        .play-edit textarea {{ position: relative; white-space: pre; overflow: auto; color: transparent; caret-color: var(--code-ink); }}
      </style>
      <pre class="run-out play-out" id="play-out" aria-live="polite" hidden></pre>
      <p class="play-fine">A program with a Run button was run in this sandbox and printed what the book prints. Each run has no files, network or environment, 300&nbsp;ms and 8&nbsp;MB. The other programs use classes, files, tasks or packages the sandbox leaves out: they are shown with the book's output and run with the <code>dovy</code> command. Projects of several files are in the <a href="books-code.html">code of the books</a>. An example that draws opens a window: it runs in your browser, with no files or network, and is stopped after one second.</p>
    </div>
  </section>
</main>
<dialog class="ui-dialog" id="ui-dialog" aria-label="Your program's window">
  <div class="code-head"><span></span><span></span><span></span><em>Your program</em><button type="button" class="ui-close" aria-label="Close the window">&times;</button></div>
  <div class="ui-screen"></div>
</dialog>"""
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
  // The coloured copy under the text box; common.js has the colours.
  const paint = () => {
    const under = $("play-paint");
    under.textContent = code.value + "\\n";
    if (typeof highlight === "function") highlight(under);
    under.parentElement.scrollTop = code.scrollTop; under.parentElement.scrollLeft = code.scrollLeft;
  };
  code.addEventListener("input", paint);
  code.addEventListener("scroll", () => { const under = $("play-paint").parentElement; under.scrollTop = code.scrollTop; under.scrollLeft = code.scrollLeft; });
  window.addEventListener("load", paint);
  const show = () => {
    const e = current();
    code.value = e.code; paint(); out.className = "run-out play-out";
    run.disabled = !e.run; out.hidden = e.run; out.textContent = e.run ? "" : e.out || "(no output)";
    note.textContent = e.window ? "This program draws: Run opens its window." : e.run ? "" : "The book’s output is below. Use the Dovy command locally and include any earlier definitions or files the chapter specifies.";
    file.textContent = BOOKS[book.value].title + " · " + BOOKS[book.value].chapters[chapter.value].title + " · " + e.name;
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
  // An example that draws: the window of ui-demo/sketch reads the code from `dovyCode`.
  // common.js closes the dialog and empties it.
  const draw = () => {
    const dialog = $("ui-dialog"), frame = document.createElement("iframe");
    window.dovyCode = code.value;
    frame.src = "ui-demo/sketch/index.html";
    frame.title = "Your program's window";
    dialog.querySelector(".ui-screen").replaceChildren(frame);
    if (!dialog.open) dialog.showModal();
  };
  async function go() {
    if (!current().run) return;
    if (current().window) { draw(); return; }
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
    if (e.key === "Tab" && !e.shiftKey) { e.preventDefault(); code.setRangeText("    ", code.selectionStart, code.selectionEnd, "end"); paint(); }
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
    books, stats = kept(books_dir) if url == "--keep" else collect(books_dir, url)
    if stats[1] == 0:
        sys.exit(f"no example ran at {url}: is the playground up?")
    ranked(books[3])
    distinct(books)
    add_windows(books_dir, books, stats)
    count, runnable = stats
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
