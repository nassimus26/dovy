# Copyright (c) 2026 Nassim MOUALEK
# SPDX-License-Identifier: MIT OR Apache-2.0

# json in Python: a document of SIZE records built as a tree of values,
# written out as JSON text by hand, parsed back into a tree by a hand-made
# recursive-descent parser, summed, and written again. Every language
# writes the same writer and parser, so the library's JSON module (C code
# in several of them) is not what is measured.

import sys

# A value is a tagged list: ("null",), ("bool", b), ("int", n),
# ("str", s), ("arr", [values]), ("obj", [(key, value), ...]).


def record(i, x):
    tags = [("str", "t" + str(x % 7)), ("str", "t" + str(x // 7 % 11))]
    if x % 3 == 0:
        tags.append(("str", "t" + str(x // 77 % 13)))
    fields = [
        ("id", ("int", i)),
        ("name", ("str", "user-" + str(x % 10000))),
        ("active", ("bool", x % 2 == 0)),
        ("score", ("int", x % 1000 - 500)),
        ("tags", ("arr", tags)),
        ("pos", ("obj", [("x", ("int", x % 640)), ("y", ("int", x // 640 % 480))])),
    ]
    if x % 5 == 0:
        fields.append(("note", ("str", 'said "hi"\\\n\tbye')))
    if x % 11 == 0:
        fields.append(("parent", ("null",)))
    return ("obj", fields)


def write_str(s, out):
    out.append('"')
    for c in s:
        if c == '"':
            out.append('\\"')
        elif c == "\\":
            out.append("\\\\")
        elif c == "\n":
            out.append("\\n")
        elif c == "\t":
            out.append("\\t")
        else:
            out.append(c)
    out.append('"')


def write(v, out):
    tag = v[0]
    if tag == "null":
        out.append("null")
    elif tag == "bool":
        out.append("true" if v[1] else "false")
    elif tag == "int":
        out.append(str(v[1]))
    elif tag == "str":
        write_str(v[1], out)
    elif tag == "arr":
        out.append("[")
        for i, item in enumerate(v[1]):
            if i > 0:
                out.append(",")
            write(item, out)
        out.append("]")
    else:
        out.append("{")
        for i, (k, item) in enumerate(v[1]):
            if i > 0:
                out.append(",")
            write_str(k, out)
            out.append(":")
            write(item, out)
        out.append("}")


class Parser:
    def __init__(self, text):
        self.s = text
        self.i = 0

    def skip(self):
        s = self.s
        while self.i < len(s) and s[self.i] in " \n\t\r":
            self.i += 1

    def string(self):
        s = self.s
        self.i += 1  # the opening quote
        out = []
        start = self.i
        while True:
            c = s[self.i]
            if c == '"':
                out.append(s[start:self.i])
                self.i += 1
                return "".join(out)
            if c == "\\":
                out.append(s[start:self.i])
                e = s[self.i + 1]
                out.append({"n": "\n", "t": "\t"}.get(e, e))
                self.i += 2
                start = self.i
            else:
                self.i += 1

    def value(self):
        self.skip()
        s = self.s
        c = s[self.i]
        if c == "{":
            self.i += 1
            fields = []
            self.skip()
            if s[self.i] == "}":
                self.i += 1
                return ("obj", fields)
            while True:
                self.skip()
                key = self.string()
                self.skip()
                self.i += 1  # the colon
                fields.append((key, self.value()))
                self.skip()
                c = s[self.i]
                self.i += 1
                if c == "}":
                    return ("obj", fields)
        if c == "[":
            self.i += 1
            items = []
            self.skip()
            if s[self.i] == "]":
                self.i += 1
                return ("arr", items)
            while True:
                items.append(self.value())
                self.skip()
                c = s[self.i]
                self.i += 1
                if c == "]":
                    return ("arr", items)
        if c == '"':
            return ("str", self.string())
        if c == "t":
            self.i += 4
            return ("bool", True)
        if c == "f":
            self.i += 5
            return ("bool", False)
        if c == "n":
            self.i += 4
            return ("null",)
        start = self.i
        self.i += 1
        while self.i < len(s) and "0" <= s[self.i] <= "9":
            self.i += 1
        return ("int", int(s[start:self.i]))


def field(obj, key):
    for k, v in obj[1]:
        if k == key:
            return v
    return None


def main():
    size = int(sys.argv[1]) if len(sys.argv) > 1 else 1000
    x = 1
    records = []
    for i in range(size):
        x = x * 48271 % 2147483647
        records.append(record(i, x))
    out = []
    write(("arr", records), out)
    text = "".join(out)
    doc = Parser(text).value()
    active = score = tags = names = notes = 0
    for r in doc[1]:
        if field(r, "active")[1]:
            active += 1
            score += field(r, "score")[1]
        tags += len(field(r, "tags")[1])
        names += len(field(r, "name")[1])
        pos = field(r, "pos")
        score += field(pos, "x")[1] * field(pos, "y")[1] % 7
        note = field(r, "note")
        if note is not None:
            notes += len(note[1])
    again = []
    write(doc, again)
    print(len(text), len("".join(again)), len(doc[1]), active, score, tags, names, notes)


main()
