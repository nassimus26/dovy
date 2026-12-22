// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Dovy's lexer, parser and lossless syntax tree.
//!
//! [`parse`] never fails: it always returns a complete tree that reproduces
//! the source text byte for byte, plus the errors it found. The editor works
//! on incomplete code through the same tree the compiler uses.

pub mod ast;
pub mod format;
mod grammar;
pub mod lexer;
mod parser;
mod syntax_kind;

use rowan::{GreenNode, GreenNodeBuilder};
pub use rowan::{NodeOrToken, TextRange, TextSize, WalkEvent};
pub use syntax_kind::{DovyLanguage, SyntaxElement, SyntaxKind, SyntaxNode, SyntaxToken};

use parser::{Event, Input, Parser};
pub use parser::{MAX_CHAIN, MAX_NESTING};

/// A syntax error, with the range it applies to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SyntaxError {
    pub range: TextRange,
    pub message: String,
}

/// The result of parsing: the tree and the errors found on the way.
#[derive(Debug, Clone)]
pub struct Parse {
    green: GreenNode,
    errors: Vec<SyntaxError>,
    /// The text parsed. The tree holds it too, token by token: a pass
    /// that only asks whether a file mentions a word reads this instead
    /// of walking the tree to write the text again.
    text: std::sync::Arc<str>,
}

impl Parse {
    /// The text this was parsed from.
    pub fn text(&self) -> &str {
        &self.text
    }


    pub fn syntax(&self) -> SyntaxNode {
        SyntaxNode::new_root(self.green.clone())
    }

    pub fn tree(&self) -> ast::SourceFile {
        ast::AstNode::cast(self.syntax()).expect("the root is a source file")
    }

    pub fn errors(&self) -> &[SyntaxError] {
        &self.errors
    }

    /// The tree as indented text, for tests and `dovy` debugging output.
    pub fn debug_tree(&self) -> String {
        let mut out = String::new();
        debug_node(&self.syntax(), 0, &mut out);
        for e in &self.errors {
            out.push_str(&format!("error {:?}: {}\n", e.range, e.message));
        }
        out
    }
}

fn debug_node(node: &SyntaxNode, depth: usize, out: &mut String) {
    use std::fmt::Write;
    let _ = writeln!(out, "{:indent$}{:?}@{:?}", "", node.kind(), node.text_range(), indent = depth * 2);
    for child in node.children_with_tokens() {
        match child {
            rowan::NodeOrToken::Node(n) => debug_node(&n, depth + 1, out),
            rowan::NodeOrToken::Token(t) => {
                if t.kind() != SyntaxKind::WHITESPACE {
                    let _ = writeln!(
                        out,
                        "{:indent$}{:?}@{:?} {:?}",
                        "",
                        t.kind(),
                        t.text_range(),
                        t.text(),
                        indent = (depth + 1) * 2
                    );
                }
            }
        }
    }
}

/// Parse a source file.
pub fn parse(text: &str) -> Parse {
    parse_with(text, grammar::source_file)
}

/// Parse a snippet that may mix declarations and statements at the top
/// level, as the REPL and documentation examples do.
pub fn parse_snippet(text: &str) -> Parse {
    parse_with(text, grammar::snippet)
}

fn parse_with(text: &str, entry: fn(&mut Parser<'_>)) -> Parse {
    let lexed = lexer::lex(text);
    let input = Input::new(text, &lexed);
    let mut p = Parser::new(&input);
    entry(&mut p);
    let events = p.finish();
    build_tree(text, &lexed, &input, events)
}

fn build_tree(text: &str, lexed: &lexer::Lexed, input: &Input, mut events: Vec<Event>) -> Parse {
    let offsets = lexed.offsets();
    let mut builder = GreenNodeBuilder::new();
    let mut errors: Vec<SyntaxError> =
        lexed.errors.iter().map(|e| SyntaxError { range: e.range, message: e.message.clone() }).collect();
    let mut raw = 0usize; // next raw token to emit
    let mut sig = 0usize; // next significant token
    let mut depth = 0usize;

    let token_text = |i: usize| &text[offsets[i] as usize..offsets[i + 1] as usize];
    let flush_trivia = |builder: &mut GreenNodeBuilder<'_>, raw: &mut usize, upto: usize| {
        while *raw < upto {
            let t = lexed.tokens[*raw];
            builder.token(t.kind.into(), token_text(*raw));
            *raw += 1;
        }
    };

    let mut forward = Vec::new();
    for i in 0..events.len() {
        match std::mem::replace(&mut events[i], Event::Tombstone) {
            Event::Start { kind, forward_parent } => {
                // Collect the chain of parents that `precede` recorded.
                forward.push(kind);
                let mut idx = i;
                let mut fp = forward_parent;
                while let Some(delta) = fp {
                    idx += delta as usize;
                    fp = match std::mem::replace(&mut events[idx], Event::Tombstone) {
                        Event::Start { kind, forward_parent } => {
                            forward.push(kind);
                            forward_parent
                        }
                        _ => unreachable!(),
                    };
                }
                for kind in forward.drain(..).rev() {
                    if depth > 0 {
                        let upto = input.raw_index(sig).map_or(lexed.tokens.len(), |r| r as usize);
                        flush_trivia(&mut builder, &mut raw, upto);
                    }
                    builder.start_node(kind.into());
                    depth += 1;
                }
            }
            Event::Finish => {
                depth -= 1;
                if depth == 0 {
                    flush_trivia(&mut builder, &mut raw, lexed.tokens.len());
                }
                builder.finish_node();
            }
            Event::Token { kind, n_raw } => {
                let first = input.raw_index(sig).expect("token event past the end") as usize;
                flush_trivia(&mut builder, &mut raw, first);
                let last = input.raw_index(sig + n_raw as usize - 1).unwrap() as usize;
                let joined = &text[offsets[first] as usize..offsets[last + 1] as usize];
                builder.token(kind.into(), joined);
                raw = last + 1;
                sig += n_raw as usize;
            }
            Event::Error { message, pos } => {
                // An error before a token on a later line belongs at the
                // end of the line where something is missing.
                let pos = pos as usize;
                let mut at = input.raw_index(pos).map_or(text.len() as u32, |r| offsets[r as usize]);
                if let Some(prev) = pos.checked_sub(1).and_then(|p| input.raw_index(p)) {
                    let prev_end = offsets[prev as usize + 1];
                    if text[prev_end as usize..at as usize].contains('\n') || pos >= input.len() {
                        at = prev_end;
                    }
                }
                let at = TextSize::from(at);
                errors.push(SyntaxError { range: TextRange::empty(at), message });
            }
            Event::Tombstone => {}
        }
    }
    errors.sort_by_key(|e| e.range.start());
    if errors.len() > MAX_ERRORS {
        let at = errors[MAX_ERRORS].range;
        errors.truncate(MAX_ERRORS);
        errors.push(SyntaxError {
            range: at,
            message: format!("more syntax errors follow; these are the first {MAX_ERRORS}"),
        });
    }
    Parse { green: builder.finish(), errors, text: text.into() }
}

/// A file reports at most this many syntax errors: past the first ones,
/// the rest are usually consequences of them.
pub const MAX_ERRORS: usize = 100;

#[cfg(test)]
mod tests;
