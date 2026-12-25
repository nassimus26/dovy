#!/usr/bin/env python3
# Copyright (c) 2026 Nassim MOUALEK
# SPDX-License-Identifier: MIT OR Apache-2.0
"""Writes site/books-code.html, the page the Dovy books print for their code files, and its download.

    python3 tools/site/book_code.py PATH/TO/Dovy-companion.zip

The page offers the archive and shows how each program was checked (the CHECKED.md of each book), so a reader
can look at it on a phone without unpacking anything. The head and foot come from site/books-demo.html.
"""
import html
import os
import re
import shutil
import sys
import zipfile

ROOT = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
SITE = os.path.join(ROOT, "site")
BOOKS = [("dovy-from-zero", "Dovy from Zero"), ("fluent-in-dovy", "Fluent in Dovy")]
TITLE = "The code of the Dovy books"
ABOUT = "Download the programs and exercise solutions of Dovy from Zero and Fluent in Dovy, and see how each one was checked."


def inline(text):
    text = html.escape(text, quote=False)
    text = re.sub(r"`([^`]+)`", r"<code>\1</code>", text)
    text = re.sub(r"\*\*([^*]+)\*\*", r"<b>\1</b>", text)
    return re.sub(r"\*([^*]+)\*", r"<em>\1</em>", text)


def table(rows):
    cells = [[c.strip() for c in row.strip().strip("|").split("|")] for row in rows]
    head = "".join(f"<th>{inline(c)}</th>" for c in cells[0])
    body = "".join("<tr>" + "".join(f"<td>{inline(c)}</td>" for c in row) + "</tr>" for row in cells[2:])
    return f'<div class="table-wrap"><table class="checks"><thead><tr>{head}</tr></thead><tbody>{body}</tbody></table></div>'


def blocks(text):
    """The tables, lists and paragraphs of one section of CHECKED.md."""
    out = []
    for block in re.split(r"\n\s*\n", text.strip()):
        lines = block.splitlines()
        if lines[0].startswith("|"):
            out.append(table(lines))
        elif lines[0].startswith("- "):
            out.append("<ul>" + "".join(f"<li>{inline(line[2:])}</li>" for line in lines) + "</ul>")
        elif lines[0]:
            out.append(f"<p>{inline(' '.join(lines))}</p>")
    return "".join(out)


def checks(folder, title, text):
    sections = re.split(r"^## ", text, flags=re.M)[1:]
    out = []
    for section in sections:
        name, body = section.split("\n", 1)
        if name.startswith("Totals"):
            out.insert(0, blocks(body))
        elif name.startswith("Remarks"):
            out.append(f"<details class=\"deep\"><summary>Remarks</summary>{blocks(body)}</details>")
        elif body.strip().startswith("| Program"):
            label = re.sub(r"^ch0*(\d+)-", r"Chapter \1: ", name.strip())
            label = label.replace("Chapter 0: ", "Before chapter 1: ").replace("-", " ")
            out.append(f"<details class=\"deep\"><summary>{html.escape(label)}</summary>{blocks(body)}</details>")
    return f'<h2 id="{folder}">{html.escape(title)}</h2>{"".join(out)}'


def main():
    archive = sys.argv[1]
    with zipfile.ZipFile(archive) as z:
        parts = [checks(folder, title, z.read(f"{folder}/CHECKED.md").decode("utf-8")) for folder, title in BOOKS]
    shutil.copyfile(archive, os.path.join(SITE, "Dovy-companion.zip"))
    size = round(os.path.getsize(archive) / 1024)
    page = open(os.path.join(SITE, "books-demo.html"), encoding="utf-8").read()
    old_title = re.search(r"<title>(.*?)</title>", page).group(1)
    old_about = re.search(r'<meta name="description" content="(.*?)">', page).group(1)
    page = page.replace(old_about, ABOUT).replace(old_title, TITLE)
    page = page.replace("books-demo.html", "books-code.html").replace('"name": "Book examples"', '"name": "Book code"')
    page = page.replace("</head>", "<style>\n"
                        "table.checks { width: 100%; border-collapse: collapse; font-size: .9rem; margin: 8px 0 14px; }\n"
                        "table.checks th, table.checks td { padding: 7px 8px; border-bottom: 1px solid var(--line); text-align: left; vertical-align: baseline; }\n"
                        "table.checks code { overflow-wrap: anywhere; }\n"
                        ".code-page h2 { margin-top: 40px; }\n"
                        ".code-page .btn { margin: 0 6px 8px 0; }\n"
                        "</style>\n</head>", 1)
    main_part = f"""<main id="top" class="section-page">
  <section class="band">
    <div class="wrap code-page">
      <h1 class="as-h2">{TITLE}</h1>
      <p class="section-lead">These files are an extra. The books print the code you need, so you can read them, and do the exercises, without downloading anything.</p>
      <p>The download holds the programs of <em>Dovy from Zero</em> and <em>Fluent in Dovy</em>, their projects and the solutions of the exercises, ready to run with the <code>dovy</code> command.</p>
      <p><a class="btn primary" href="Dovy-companion.zip" download>Download the code (ZIP, {size} KB)</a> <a class="btn" href="books-demo.html">See the examples online</a></p>
      <p>Unpack it, open the folder of your book and start with its <code>README.md</code>. Free to use in your own programs; the licence is in the download.</p>
      <h2 id="checked">How the programs were checked</h2>
      <p>If your output differs from the book, look your program up here. This is the file <code>CHECKED.md</code> of the download. It says whether a program was run and printed what the book shows, whether it fails on purpose, or what else it needs.</p>
      {"".join(parts)}
    </div>
  </section>
</main>
"""
    page = re.sub(r'<main id="top".*?</main>\n', lambda _: main_part, page, count=1, flags=re.S)
    page = re.sub(r"<script>\n\{\n  const \$ .*?</script>\n", "", page, count=1, flags=re.S)
    with open(os.path.join(SITE, "books-code.html"), "w", encoding="utf-8") as f:
        f.write(page)
    print(f"site/books-code.html, {len(page) // 1024} KB; site/Dovy-companion.zip, {size} KB")


if __name__ == "__main__":
    main()
