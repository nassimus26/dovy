#!/usr/bin/env python3
# Copyright (c) 2026 Nassim MOUALEK
# SPDX-License-Identifier: MIT OR Apache-2.0
"""Write src/compiler/src/syntax/kinds.dovy from the kinds of the compiler
written in Rust (src/compiler-rs/dovy_syntax/src/syntax_kind.rs), so that both
compilers name and number the kinds of tokens and nodes alike.

    python3 src/compiler/tools/kinds.py
"""
import os
import re

ROOT = os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "..", "..")
HEADER = "// Copyright (c) 2026 Nassim MOUALEK\n// SPDX-License-Identifier: MIT OR Apache-2.0\n\n"
INTRO = """// Every kind of token and node in a Dovy syntax tree: tokens first, then
// reserved words, contextual words and nodes. Written by
// src/compiler/tools/kinds.py from src/compiler-rs/dovy_syntax/src/syntax_kind.rs, so
// both compilers number the kinds alike.
//
// A few punctuation tokens (`>=`, `>>`, `>>=`, `?.`, `?[`, `??`, `??=`) are
// never produced by the lexer: the parser glues them from adjacent
// single-character tokens, because their meaning depends on context.

"""


def main():
    with open(os.path.join(ROOT, "src/compiler-rs/dovy_syntax/src/syntax_kind.rs"), encoding="utf-8") as f:
        text = f.read()
    body = text[text.index("syntax_kinds! {\n    tokens"):]

    def section(name):
        start = body.index(name + " {") + len(name) + 2
        return re.sub(r"//[^\n]*", "", body[start:body.index("    }", start)])

    tokens = [x.strip() for x in section("tokens").split(",") if x.strip()]
    keywords = re.findall(r'(\w+) = "(\w+)"', section("keywords"))
    words = re.findall(r'(\w+) = "(\w+)"', section("contextual"))
    nodes = [x.strip() for x in section("nodes").split(",") if x.strip()]
    kinds = tokens + [k for k, _ in keywords] + [k for k, _ in words] + nodes

    out = HEADER + INTRO + "pub enum Kind: Int {\n"
    for i, kind in enumerate(kinds):
        out += f"    {kind} = {i}\n"
    out += "}\n\n"
    out += f"internal const FIRST_KEYWORD: Int = {len(tokens)}\n"
    out += f"internal const FIRST_CONTEXTUAL: Int = {len(tokens) + len(keywords)}\n"
    out += f"internal const FIRST_NODE: Int = {len(tokens) + len(keywords) + len(words)}\n\n"
    out += "// The reserved word spelled `text`, or `IDENT` when it is not one.\n"
    out += "internal fun keywordKind(text: String): Kind = match text {\n"
    for kind, word in keywords:
        out += f'    "{word}" -> Kind.{kind}\n'
    out += "    else -> Kind.IDENT\n}\n\n"
    out += "// The contextual word spelled `text`, or `IDENT` when it is not one. The\n"
    out += "// lexer gives `IDENT` for these; the parser renames the token where the\n"
    out += "// word acts as a keyword.\n"
    out += "internal fun contextualKind(text: String): Kind = match text {\n"
    for kind, word in words:
        out += f'    "{word}" -> Kind.{kind}\n'
    out += "    else -> Kind.IDENT\n}\n"
    with open(os.path.join(ROOT, "src/compiler/src/syntax/kinds.dovy"), "w", encoding="utf-8") as f:
        f.write(out)


if __name__ == "__main__":
    main()
