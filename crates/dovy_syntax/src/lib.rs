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
    /// Parsed as a snippet, whose top level holds statements too.
    snippet: bool,
}

impl Parse {
    /// The text this was parsed from.
    pub fn text(&self) -> &str {
        &self.text
    }

    /// `text`, this file changed, parsed as this one was: as a file, or as
    /// a snippet.
    pub fn again(&self, text: &str) -> Parse {
        if self.snippet { parse_snippet(text) } else { parse(text) }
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

    /// This file with `edits` made (ranges of its text in order of their
    /// starts, and what takes their place; one inside another gives way to
    /// it) and `extra` written
    /// after it: what [`parse`] gives for that text or, when that has
    /// errors, [`parse_snippet`]. Only the declarations edited and
    /// `extra` are parsed; the others keep their trees.
    pub fn edited(&self, edits: &[(TextRange, String)], extra: &str) -> Parse {
        let at = |t: TextSize| usize::from(t);
        let mut end = TextSize::from(0);
        let outer: Vec<(TextRange, &str)> = edits
            .iter()
            .filter(|(r, _)| {
                let apart = r.start() >= end;
                end = end.max(r.end());
                apart
            })
            .map(|(r, with)| (*r, with.as_str()))
            .collect();
        let edits = &outer[..];
        let mut text = String::with_capacity(self.text.len() + extra.len() + 64);
        let mut from = 0;
        for (range, with) in edits {
            text.push_str(&self.text[from..at(range.start())]);
            text.push_str(with);
            from = at(range.end());
        }
        text.push_str(&self.text[from..]);
        text.push_str(extra);
        let whole = |text: &str| {
            let full = parse(text);
            if full.errors.is_empty() { full } else { parse_snippet(text) }
        };
        match self.spliced(edits, extra) {
            Some(green) => {
                let out = Parse { green, errors: Vec::new(), text: text.into(), snippet: false };
                debug_assert_eq!(out.debug_tree(), whole(&out.text).debug_tree(), "a spliced tree is the parsed one");
                out
            }
            None => whole(&text),
        }
    }

    /// The tree of [`Parse::edited`] from those of its parts; `None` when
    /// a part does not stand alone, and the whole has to be parsed.
    fn spliced(&self, edits: &[(TextRange, &str)], extra: &str) -> Option<GreenNode> {
        // After a line break a declaration starts anew, whatever is
        // before it; imports are only right before the declarations.
        if self.snippet || !self.errors.is_empty() || !(extra.is_empty() || extra.starts_with('\n')) {
            return None;
        }
        type Child = NodeOrToken<GreenNode, rowan::GreenToken>;
        let children = |p: &Parse| -> Vec<Child> {
            p.green
                .children()
                .map(|c| match c {
                    NodeOrToken::Node(n) => NodeOrToken::Node(n.to_owned()),
                    NodeOrToken::Token(t) => NodeOrToken::Token(t.to_owned()),
                })
                .collect()
        };
        // Declarations that stand alone, none of them an import.
        let alone = |text: &str| -> Option<Vec<Child>> {
            let p = parse(text);
            let import = SyntaxKind::IMPORT.into();
            let fits = p.errors.is_empty() && !p.green.children().any(|c| c.kind() == import);
            fits.then(|| children(&p))
        };
        // Two runs of blanks side by side are one token.
        let join = |out: &mut Vec<Child>, more: Vec<Child>| -> Option<()> {
            if let (Some(NodeOrToken::Token(a)), Some(NodeOrToken::Token(b))) = (out.last(), more.first()) {
                let both = lexer::lex(&format!("{}{}", a.text(), b.text()));
                let kinds: Vec<rowan::SyntaxKind> = both.tokens.iter().map(|t| t.kind.into()).collect();
                if kinds != [a.kind(), b.kind()] || both.tokens[0].len as usize != a.text().len() {
                    return None;
                }
            }
            out.extend(more);
            Some(())
        };
        let mut out: Vec<Child> = Vec::new();
        let mut edits = edits.iter().peekable();
        let mut start = TextSize::from(0);
        for child in children(self) {
            let len = match &child {
                NodeOrToken::Node(n) => n.text_len(),
                NodeOrToken::Token(t) => t.text_len(),
            };
            let range = TextRange::at(start, len);
            start += len;
            let mut with = String::new();
            let mut from = range.start();
            while let Some((r, w)) = edits.next_if(|(r, _)| range.contains_range(*r)) {
                with.push_str(&self.text[usize::from(from)..usize::from(r.start())]);
                with.push_str(w);
                from = r.end();
            }
            if from == range.start() {
                join(&mut out, vec![child])?;
                continue;
            }
            with.push_str(&self.text[usize::from(from)..usize::from(range.end())]);
            let parts = alone(&with)?;
            // One declaration, as before, starting where it did.
            let nodes = parts.iter().filter(|c| matches!(c, NodeOrToken::Node(_))).count();
            if nodes != 1 || parts.first().map(|c| c.kind()) != Some(child.kind()) {
                return None;
            }
            join(&mut out, parts)?;
        }
        if edits.next().is_some() {
            return None;
        }
        join(&mut out, alone(extra)?)?;
        Some(GreenNode::new(SyntaxKind::SOURCE_FILE.into(), out))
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
    Parse { snippet: true, ..parse_with(text, grammar::snippet) }
}

/// Parse several files, each as [`parse`] or, where its flag is set,
/// [`parse_snippet`]: the same trees in the same order, worked out on as
/// many threads as the machine runs at once.
pub fn parse_all(files: &[(&str, bool)]) -> Vec<Parse> {
    let one = |&(text, snippet): &(&str, bool)| if snippet { parse_snippet(text) } else { parse(text) };
    // Below this many bytes, starting a thread costs more than it saves.
    const WORTH_A_THREAD: usize = 16 * 1024;
    let bytes: usize = files.iter().map(|(t, _)| t.len()).sum();
    let threads =
        std::thread::available_parallelism().map_or(1, |n| n.get()).min(files.len()).min(bytes / WORTH_A_THREAD);
    if threads < 2 {
        return files.iter().map(one).collect();
    }
    // The longest files first, so that none is left to end alone.
    let mut order: Vec<usize> = (0..files.len()).collect();
    order.sort_by_key(|&i| std::cmp::Reverse(files[i].0.len()));
    let next = std::sync::atomic::AtomicUsize::new(0);
    let work = || {
        let mut done = Vec::new();
        while let Some(&i) = order.get(next.fetch_add(1, std::sync::atomic::Ordering::Relaxed)) {
            done.push((i, one(&files[i])));
        }
        done
    };
    let mut out: Vec<Option<Parse>> = vec![None; files.len()];
    std::thread::scope(|scope| {
        // A thread that cannot start leaves its share to the others. The
        // parser recurses as deep as `MAX_NESTING` lets it: the threads
        // get a stack as large as a main thread's.
        let helpers: Vec<_> = (1..threads)
            .filter_map(|_| std::thread::Builder::new().stack_size(8 << 20).spawn_scoped(scope, work).ok())
            .collect();
        let mut done = work();
        for h in helpers {
            done.extend(h.join().unwrap_or_else(|panic| std::panic::resume_unwind(panic)));
        }
        for (i, p) in done {
            out[i] = Some(p);
        }
    });
    out.into_iter().map(|p| p.expect("every file is parsed")).collect()
}

/// `text`, a long source file, in up to `n` pieces to parse apart, on as
/// many threads, for [`joined`] to put together: each begins a declaration
/// after the closed brace and the empty line that end the one before.
pub fn pieces(text: &str, n: usize) -> Vec<&str> {
    const END: &str = "\n}\n\n";
    let mut out = Vec::new();
    let mut rest = text;
    for left in (2..=n).rev() {
        let mut at = rest.len() / left;
        while !rest.is_char_boundary(at) {
            at += 1;
        }
        let Some(end) = rest[at..]
            .match_indices(END)
            .map(|(i, _)| at + i + END.len())
            .find(|i| !rest[*i..].starts_with(char::is_whitespace))
        else {
            break;
        };
        let (piece, after) = rest.split_at(end);
        out.push(piece);
        rest = after;
    }
    out.push(rest);
    out
}

/// What [`parse`] gives for `text` from its [`pieces`], parsed.
pub fn joined(text: &str, pieces: &[Parse]) -> Parse {
    // An error may be of the place where a piece was cut.
    if pieces.iter().any(|p| !p.errors.is_empty()) {
        return parse(text);
    }
    let children: Vec<_> = pieces
        .iter()
        .flat_map(|p| p.green.children())
        .map(|c| match c {
            NodeOrToken::Node(n) => NodeOrToken::Node(n.to_owned()),
            NodeOrToken::Token(t) => NodeOrToken::Token(t.to_owned()),
        })
        .collect();
    let green = GreenNode::new(SyntaxKind::SOURCE_FILE.into(), children);
    Parse { green, errors: Vec::new(), text: text.into(), snippet: false }
}

/// Goes through the nodes (without a text) and the tokens of `node`, in
/// the order of the text, much faster than by [`SyntaxNode`]s, which know
/// their place in the file and what is around them.
pub fn walk(node: &SyntaxNode, see: &mut dyn FnMut(SyntaxKind, Option<&str>)) {
    fn go(node: &rowan::GreenNodeData, see: &mut dyn FnMut(SyntaxKind, Option<&str>)) {
        let kind = <syntax_kind::DovyLanguage as rowan::Language>::kind_from_raw;
        see(kind(node.kind()), None);
        for c in node.children() {
            match c {
                NodeOrToken::Node(n) => go(n, see),
                NodeOrToken::Token(t) => see(kind(t.kind()), Some(t.text())),
            }
        }
    }
    go(node.green(), see);
}

fn parse_with(text: &str, entry: fn(&mut Parser<'_>)) -> Parse {
    let lexed = lexer::lex(text);
    let input = Input::new(text, &lexed);
    let mut p = Parser::new(&input);
    entry(&mut p);
    let events = p.finish();
    build_tree(text, &lexed, &input, events)
}

fn build_tree(text: &str, lexed: &lexer::Lexed, input: &Input<'_>, mut events: Vec<Event>) -> Parse {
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
    Parse { green: builder.finish(), errors, text: text.into(), snippet: false }
}

/// A file reports at most this many syntax errors: past the first ones,
/// the rest are usually consequences of them.
pub const MAX_ERRORS: usize = 100;

#[cfg(test)]
mod tests;
