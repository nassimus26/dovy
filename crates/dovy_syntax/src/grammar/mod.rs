// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! The grammar of chapter 22, as a hand-written recursive-descent parser.
//!
//! Each function parses one rule and leaves a node in the event list. The
//! parser accepts a little more than the grammar where that gives a better
//! message later (a missing initializer, a modifier in the wrong place);
//! those are rejected by the checks after parsing, with a precise error.

mod exprs;
mod items;
mod patterns;
mod types;

use crate::SyntaxKind::{self, *};
use crate::parser::{CompletedMarker, Parser, TokenSet};

pub(crate) use exprs::{block, expr};
pub(crate) use patterns::pattern;
pub(crate) use types::type_;

pub(crate) fn source_file(p: &mut Parser<'_>) {
    let m = p.start();
    let mut seen_decl = false;
    while !p.at_end() {
        let start = p.pos();
        match items::decl(p, items::Ctx::Top) {
            Some(kind) => {
                if kind == IMPORT && seen_decl {
                    // Reported, but kept in the tree.
                    p.error("imports go at the top of the file, before any declaration");
                }
                seen_decl |= kind != IMPORT;
            }
            None => {
                if p.at(R_BRACE) {
                    p.err_and_bump("unmatched `}`");
                } else {
                    error_line(
                        p,
                        "expected a declaration: `fun`, `value`, `class`, `trait`, `enum`, `let`, `const`, ...",
                    );
                }
                continue;
            }
        }
        end_of_line(p);
        debug_assert!(p.pos() > start);
    }
    m.complete(p, SOURCE_FILE);
}

/// Declarations and statements mixed, as in the REPL.
pub(crate) fn snippet(p: &mut Parser<'_>) {
    let m = p.start();
    while !p.at_end() {
        // `let` and `var` are statements here, as inside a function.
        let binding = p.at(LET_KW) || p.at(VAR_KW);
        if binding || items::decl(p, items::Ctx::Top).is_none() {
            if p.at(R_BRACE) {
                p.err_and_bump("unmatched `}`");
                continue;
            }
            exprs::stmt(p);
        }
        end_of_line(p);
    }
    m.complete(p, SOURCE_FILE);
}

/// After a statement or declaration: the line must end here.
pub(crate) fn end_of_line(p: &mut Parser<'_>) {
    if p.at_end() || p.at(R_BRACE) || p.at_line_break() {
        return;
    }
    error_line(p, "expected the end of the line; write one statement per line");
}

/// Report an error and skip the rest of the line, as one error node.
pub(crate) fn error_line(p: &mut Parser<'_>, message: &str) {
    let m = p.start();
    p.error(message);
    let mut depth = 0i32;
    loop {
        match p.current() {
            EOF => break,
            R_BRACE if depth == 0 => break,
            L_BRACE | L_PAREN | L_BRACK => depth += 1,
            R_BRACE | R_PAREN | R_BRACK => depth -= 1,
            _ => {}
        }
        p.bump_any();
        if depth <= 0 && p.at_line_break() {
            break;
        }
    }
    m.complete(p, ERROR);
}

pub(crate) fn name(p: &mut Parser<'_>) -> bool {
    if p.at(IDENT) {
        let m = p.start();
        p.bump(IDENT);
        m.complete(p, NAME);
        true
    } else {
        p.err_recover("expected a name", TokenSet::new(&[]));
        false
    }
}

pub(crate) fn name_ref(p: &mut Parser<'_>) -> CompletedMarker {
    let m = p.start();
    if p.at(SELF_TYPE_KW) {
        p.bump(SELF_TYPE_KW);
    } else {
        p.bump(IDENT);
    }
    m.complete(p, NAME_REF)
}

/// `a.b.c`: a dotted path of names.
pub(crate) fn path(p: &mut Parser<'_>) {
    let m = p.start();
    if p.at(IDENT) {
        name_ref(p);
    } else {
        p.error("expected a name");
    }
    while p.at(DOT) && p.nth_at(1, IDENT) {
        p.bump(DOT);
        name_ref(p);
    }
    m.complete(p, PATH);
}

/// A comma-separated list between `open` and `close`, with an optional
/// trailing comma.
pub(crate) fn delimited(
    p: &mut Parser<'_>,
    open: SyntaxKind,
    close: SyntaxKind,
    what: &str,
    first: TokenSet,
    mut item: impl FnMut(&mut Parser<'_>),
) {
    p.bump(open);
    let outer = std::mem::replace(&mut p.no_trailing_lambda, false);
    while !p.at(close) && !p.at_end() {
        if !p.at_ts(first) {
            p.err_recover(format!("expected {what}"), TokenSet::new(&[close, COMMA, R_PAREN, R_BRACK, R_BRACE]));
            if !p.eat(COMMA) {
                break;
            }
            continue;
        }
        item(p);
        // A missing separator is reported once, as a missing `close`.
        if !p.at(close) && !p.eat(COMMA) {
            break;
        }
    }
    p.no_trailing_lambda = outer;
    p.expect(close);
}
