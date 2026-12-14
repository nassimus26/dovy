# Copyright (c) 2026 Nassim MOUALEK
# SPDX-License-Identifier: MIT OR Apache-2.0

# pathlib and files: a directory made with its parents, text written,
# appended and read back line by line, a missing file caught, sizes,
# a listing in sorted order, a rename, and the tree removed.

from pathlib import Path

root = Path("files-pair.tmp")
notes = root / "notes"
notes.mkdir(parents=True, exist_ok=True)
todo = notes / "todo.txt"
# `\n` as written on every system, as Dovy writes it (Python's text mode
# would write `\r\n` on Windows).
todo.write_text("buy ink\n", newline="\n")
with todo.open("a", newline="\n") as f:
    f.write("fix pen\n")
    f.write("send mail\n")
for number, line in enumerate(todo.read_text().splitlines(), start=1):
    print(number, line)
(notes / "done.txt").write_text("nothing yet\n")
print(sorted(p.name for p in notes.iterdir()), todo.stat().st_size, todo.exists())
try:
    (notes / "missing.txt").read_text()
except FileNotFoundError:
    print("missing.txt not found")
todo.rename(notes / "later.txt")
print(sorted(p.name for p in notes.iterdir()), todo.exists(), todo.suffix, todo.stem)
for p in notes.iterdir():
    p.unlink()
notes.rmdir()
root.rmdir()
print(root.exists())
