// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! The IntelliJ plugin's lexer tables are generated from the grammar: the
//! quoted terminals of chapter 22, with the words of chapter 1.4 that the
//! grammar reaches only through `Literal`. This test regenerates
//! `DovyGrammar.kt` and fails when the checked-in file differs; run it with
//! `DOVY_BLESS=1` to write the new file. It also holds the spec and the
//! parser to the same list of reserved and contextual words.

use std::collections::BTreeSet;
use std::path::PathBuf;

use dovy_syntax::SyntaxKind;

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../..")
}

fn read(path: &str) -> String {
    std::fs::read_to_string(root().join(path)).unwrap_or_else(|e| panic!("{path}: {e}"))
}

/// The contents of every fenced block in `text` whose info string is `info`.
fn fenced(text: &str, info: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut current: Option<String> = None;
    for line in text.lines() {
        match &mut current {
            None if line.trim_end() == format!("```{info}") => current = Some(String::new()),
            None => {}
            Some(block) if line.trim_end() == "```" => {
                out.push(std::mem::take(block));
                current = None;
            }
            Some(block) => {
                block.push_str(line);
                block.push('\n');
            }
        }
    }
    out
}

/// Removes the `(* ... *)` comments of an EBNF block.
fn strip_comments(ebnf: &str) -> String {
    let mut out = String::new();
    let mut rest = ebnf;
    while let Some(i) = rest.find("(*") {
        out.push_str(&rest[..i]);
        rest = match rest[i..].find("*)") {
            Some(j) => &rest[i + j + 2..],
            None => "",
        };
    }
    out.push_str(rest);
    out
}

/// The quoted terminals of chapter 22.
fn terminals() -> BTreeSet<String> {
    let grammar = read("spec/22-grammar.md");
    let mut out = BTreeSet::new();
    for block in fenced(&grammar, "ebnf") {
        let text = strip_comments(&block);
        let mut chars = text.char_indices().peekable();
        while let Some((i, c)) = chars.next() {
            if c != '"' {
                continue;
            }
            let mut end = None;
            for (j, d) in chars.by_ref() {
                if d == '"' {
                    end = Some(j);
                    break;
                }
            }
            if let Some(j) = end
                && j > i + 1
            {
                out.insert(text[i + 1..j].to_string());
            }
        }
    }
    out
}

fn is_word(s: &str) -> bool {
    s.chars().next().is_some_and(|c| c.is_alphabetic() || c == '_')
        && s.chars().all(|c| c.is_alphanumeric() || c == '_')
}

/// The reserved and the contextual words of chapter 1.4.
fn lexical_words() -> (BTreeSet<String>, BTreeSet<String>) {
    let lexical = read("spec/01-lexical.md");
    let start = lexical.find("## 1.4").expect("chapter 1.4");
    let end = lexical[start..].find("## 1.5").map_or(lexical.len(), |e| start + e);
    let blocks = fenced(&lexical[start..end], "");
    assert!(blocks.len() >= 2, "chapter 1.4 lists reserved and contextual words");
    let words = |b: &str| b.split_whitespace().map(str::to_string).collect();
    (words(&blocks[0]), words(&blocks[1]))
}

struct Tables {
    keywords: Vec<String>,
    contextual: Vec<String>,
    operators: Vec<String>,
}

fn tables() -> Tables {
    let terminals = terminals();
    let (reserved, contextual_words) = lexical_words();
    let mut keywords = BTreeSet::new();
    let mut contextual = BTreeSet::new();
    let mut operators = BTreeSet::new();
    for t in terminals.iter().chain(&reserved).chain(&contextual_words) {
        if t == "_" {
            // The wildcard is an identifier to the lexer.
        } else if is_word(t) {
            if SyntaxKind::from_keyword(t).is_some() {
                keywords.insert(t.clone());
            } else {
                contextual.insert(t.clone());
            }
        } else if !t.starts_with(|c: char| c.is_alphabetic()) {
            // `as?` is the word `as` and `?` to the lexer.
            operators.insert(t.clone());
        }
    }
    let mut operators: Vec<String> = operators.into_iter().collect();
    // Longest first, so the lexer takes the longest match.
    operators.sort_by(|a, b| b.chars().count().cmp(&a.chars().count()).then(a.cmp(b)));
    Tables { keywords: keywords.into_iter().collect(), contextual: contextual.into_iter().collect(), operators }
}

fn kotlin_string(s: &str) -> String {
    let mut out = String::from("\"");
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '$' => out.push_str("\\$"),
            _ => out.push(c),
        }
    }
    out.push('"');
    out
}

fn kotlin_list(name: &str, doc: &str, items: &[String], set: bool) -> String {
    let mut out = format!("    /** {doc} */\n");
    let ctor = if set { "setOf" } else { "listOf" };
    let ty = if set { "Set" } else { "List" };
    out.push_str(&format!("    val {name}: {ty}<String> = {ctor}(\n"));
    let mut line = String::from("       ");
    for item in items {
        let piece = format!(" {},", kotlin_string(item));
        if line.len() + piece.len() > 110 {
            out.push_str(line.trim_end());
            out.push('\n');
            line = String::from("       ");
        }
        line.push_str(&piece);
    }
    out.push_str(line.trim_end());
    out.push_str("\n    )\n");
    out
}

fn generate() -> String {
    let t = tables();
    let mut out = String::from(
        "// Copyright (c) 2026 Nassim MOUALEK\n\
         // SPDX-License-Identifier: MIT OR Apache-2.0\n\
         \n\
         // Generated by src/compiler-rs/dovy_cli/tests/editors.rs from spec/22-grammar.md and\n\
         // spec/01-lexical.md. Do not edit: run `DOVY_BLESS=1 cargo test -p dovy_cli --test editors`.\n\
         \n\
         package dev.dovy.intellij\n\
         \n\
         /** The words and operators of the Dovy grammar, for the lexer. */\n\
         object DovyGrammar {\n",
    );
    out.push_str(&kotlin_list("KEYWORDS", "Reserved words: never identifiers.", &t.keywords, true));
    out.push('\n');
    out.push_str(&kotlin_list(
        "CONTEXTUAL",
        "Words that are keywords only where the grammar expects them; the lexer gives them as identifiers.",
        &t.contextual,
        true,
    ));
    out.push('\n');
    out.push_str(&kotlin_list("OPERATORS", "Operators and punctuation, longest first.", &t.operators, false));
    out.push_str("}\n");
    out
}

const GENERATED: &str = "editors/intellij/src/main/kotlin/dev/dovy/intellij/DovyGrammar.kt";

#[test]
fn the_intellij_lexer_tables_match_the_grammar() {
    let generated = generate();
    let path = root().join(GENERATED);
    if std::env::var_os("DOVY_BLESS").is_some() {
        std::fs::write(&path, &generated).unwrap();
        return;
    }
    let current = std::fs::read_to_string(&path).unwrap_or_default();
    assert!(
        current == generated,
        "{GENERATED} is out of date with the grammar; run `DOVY_BLESS=1 cargo test -p dovy_cli --test editors`"
    );
}

#[test]
fn the_spec_and_the_parser_reserve_the_same_words() {
    let (reserved, contextual) = lexical_words();
    for word in &reserved {
        assert!(SyntaxKind::from_keyword(word).is_some(), "chapter 1.4 reserves `{word}` but the parser does not");
    }
    for word in &contextual {
        assert!(
            SyntaxKind::from_keyword(word).is_none(),
            "chapter 1.4 says `{word}` is contextual but the parser reserves it"
        );
    }
    for word in terminals().iter().filter(|t| is_word(t)) {
        if SyntaxKind::from_keyword(word).is_some() {
            assert!(reserved.contains(word), "the parser reserves `{word}` but chapter 1.4 does not list it");
        }
    }
}
