// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Type expressions: chapter 22.4.

use super::*;

pub(crate) const TYPE_FIRST: TokenSet = TokenSet::new(&[IDENT, L_PAREN, SELF_TYPE_KW, AT]);

pub(crate) fn type_(p: &mut Parser<'_>) {
    if p.nest().is_err() {
        return;
    }
    type_inner(p);
    p.unnest();
}

fn type_inner(p: &mut Parser<'_>) {
    let Some(mut ty) = type_atom(p) else { return };
    loop {
        let split_question = p.at(QUESTION_DOT) && p.type_stop.is_some();
        if p.at(QUESTION) && !p.at_line_break() || split_question {
            let m = ty.precede(p);
            p.bump_split(QUESTION);
            ty = m.complete(p, NULLABLE_TYPE);
        } else {
            break;
        }
    }
}

fn type_atom(p: &mut Parser<'_>) -> Option<CompletedMarker> {
    let m = p.start();
    let kind = match p.current() {
        // `@Convention(C) (A) -> R`, `@NoSuspend @NoFail (A) -> R`: an
        // annotated function type (13.1, 34.2).
        AT => {
            while p.at(AT) {
                type_annotation(p);
            }
            if p.at_contextual(SHARED_KW) && p.nth_at(1, L_PAREN) {
                p.bump_remap(SHARED_KW);
            }
            if !p.at(L_PAREN) {
                p.error("expected a function type after the annotation: `(A) -> R`");
                return Some(m.complete(p, FUN_TYPE));
            }
            delimited(p, L_PAREN, R_PAREN, "a type", TYPE_FIRST, type_);
            if p.eat(ARROW) {
                type_(p);
            } else {
                p.error("expected `->` and the result: an annotation applies to a function type");
            }
            FUN_TYPE
        }
        // `shared (A) -> R`: a function whose captures can be shared
        // between fibers (11.5).
        IDENT if p.at_contextual(SHARED_KW) && p.nth_at(1, L_PAREN) => {
            p.bump_remap(SHARED_KW);
            delimited(p, L_PAREN, R_PAREN, "a type", TYPE_FIRST, type_);
            if p.eat(ARROW) {
                type_(p);
            } else {
                p.error("expected `->` and the result: `shared` applies to a function type");
            }
            FUN_TYPE
        }
        L_PAREN => {
            delimited(p, L_PAREN, R_PAREN, "a type", TYPE_FIRST, type_);
            if p.eat(ARROW) {
                type_(p);
                FUN_TYPE
            } else {
                TUPLE_TYPE
            }
        }
        SELF_TYPE_KW => {
            p.bump(SELF_TYPE_KW);
            SELF_TYPE
        }
        // `any Shape`, `some Shape`: a word before a type name (22.4).
        IDENT if (p.at_contextual(ANY_KW) || p.at_contextual(SOME_KW)) && p.nth_at(1, IDENT) => {
            let kind = if p.at_contextual(ANY_KW) { ANY_KW } else { SOME_KW };
            p.bump_remap(kind);
            let inner = p.start();
            let path = p.start();
            name_ref(p);
            while p.at(DOT) && p.nth_at(1, IDENT) && Some(p.nth_pos(1)) != p.type_stop {
                p.bump(DOT);
                name_ref(p);
            }
            path.complete(p, PATH);
            if p.at(LT) && at_type_args(p) {
                type_args(p);
            }
            inner.complete(p, PATH_TYPE);
            if kind == ANY_KW { ANY_TYPE } else { SOME_TYPE }
        }
        IDENT if p.at_contextual(DYN_KW) && !p.nth_at(1, DOT) && !p.nth_at(1, LT) => {
            p.bump_remap(DYN_KW);
            DYN_TYPE
        }
        IDENT => {
            let path = p.start();
            name_ref(p);
            while p.at(DOT) && p.nth_at(1, IDENT) && Some(p.nth_pos(1)) != p.type_stop {
                p.bump(DOT);
                name_ref(p);
            }
            path.complete(p, PATH);
            if p.at(LT) && at_type_args(p) {
                type_args(p);
            }
            if at_facts(p) {
                fact_list(p);
            }
            PATH_TYPE
        }
        _ => {
            m.abandon(p);
            p.err_recover("expected a type", TokenSet::new(&[EQ, COMMA, R_PAREN, GT, L_BRACE]));
            return None;
        }
    };
    Some(m.complete(p, kind))
}

/// `[Loaded("orders")]` after the name of a type: the facts of its values
/// (13.6). After `as` and `is` a bracket reads an element, as in
/// `x as Table[0]`, so a name must follow it, then what a fact can hold.
fn at_facts(p: &Parser<'_>) -> bool {
    p.at(L_BRACK) && !p.at_line_break() && !p.tested_type && p.nth_at(1, IDENT)
}

fn fact_list(p: &mut Parser<'_>) {
    let m = p.start();
    p.bump(L_BRACK);
    while p.at(IDENT) {
        let f = p.start();
        path(p);
        if p.at(L_PAREN) {
            exprs::arg_list(p);
        }
        f.complete(p, FACT_USE);
        if !p.eat(COMMA) {
            break;
        }
    }
    p.expect(R_BRACK);
    m.complete(p, FACT_LIST);
}

/// The lookahead index after the group in parentheses that starts at `n`.
fn after_group(p: &Parser<'_>, mut n: usize) -> usize {
    let mut depth = 0;
    loop {
        match p.nth(n) {
            L_PAREN => depth += 1,
            R_PAREN => depth -= 1,
            EOF => return n,
            _ => {}
        }
        n += 1;
        if depth <= 0 {
            return n;
        }
    }
}

/// The lookahead index after the annotation at `n`, and whether it has
/// arguments. The parentheses after its name are its arguments, as in
/// `@Convention(C) (A) -> R`, unless an arrow follows them: in
/// `@NoSuspend (A) -> R` they are the parameters of the function type.
fn after_type_annotation(p: &Parser<'_>, n: usize) -> (usize, bool) {
    let mut n = n + 2;
    while p.nth(n) == DOT {
        n += 2;
    }
    if p.nth(n) != L_PAREN {
        return (n, false);
    }
    let end = after_group(p, n);
    if p.nth(end) == ARROW { (n, false) } else { (end, true) }
}

/// Whether the annotations here stand before a function type, rather than
/// being constraints of a type argument or of a result:
/// `List<@NoSuspend () -> Unit>`.
pub(super) fn at_marked_function_type(p: &Parser<'_>) -> bool {
    let mut n = 0;
    while p.nth(n) == AT {
        n = after_type_annotation(p, n).0;
    }
    if p.nth_at_contextual(n, SHARED_KW) {
        n += 1;
    }
    p.nth(n) == L_PAREN && p.nth(after_group(p, n)) == ARROW
}

/// An annotation before a function type.
fn type_annotation(p: &mut Parser<'_>) {
    if after_type_annotation(p, 0).1 {
        return items::annotation(p);
    }
    let m = p.start();
    p.bump(AT);
    path(p);
    m.complete(p, ANNOTATION);
}

/// `<` after a type name starts its arguments when a matching `>` closes
/// them with only type-like tokens in between. This keeps `x as Int < y`
/// a comparison.
pub(crate) fn at_type_args(p: &Parser<'_>) -> bool {
    matching_angle(p).is_some()
}

/// The lookahead index just after the `>` matching the `<` at the current
/// position, if the tokens between can form type arguments. A bracket that
/// closes one opened before the `<` ends the search, and so does a `>`
/// inside a bracket opened after it.
pub(crate) fn matching_angle(p: &Parser<'_>) -> Option<usize> {
    let mut open = Vec::new();
    let mut pos = p.pos();
    loop {
        match p.raw_kind(pos) {
            k @ (LT | L_PAREN | L_BRACK) => open.push(k),
            k @ (GT | R_PAREN | R_BRACK) => {
                let start = match k {
                    GT => LT,
                    R_PAREN => L_PAREN,
                    _ => L_BRACK,
                };
                if open.pop() != Some(start) {
                    return None;
                }
                if open.is_empty() {
                    return Some(pos + 1);
                }
            }
            IDENT | COMMA | DOT | QUESTION | ARROW | INT_NUMBER | SELF_TYPE_KW | MINUS | COLON | STR_OPEN
            | STR_TEXT | STR_CLOSE => {}
            AT => {
                pos = after_annotation(p, pos)?;
                continue;
            }
            _ => return None,
        }
        pos += 1;
    }
}

/// The lookahead index just after the annotation at `pos`, whose arguments
/// may hold any expression: `@Range(0..9)`.
fn after_annotation(p: &Parser<'_>, mut pos: usize) -> Option<usize> {
    pos += 1;
    while matches!(p.raw_kind(pos), IDENT | DOT) {
        // The type that follows: `@Email String`.
        if p.raw_kind(pos) == IDENT && p.raw_kind(pos - 1) == IDENT {
            return Some(pos);
        }
        pos += 1;
    }
    if p.raw_kind(pos) != L_PAREN {
        return Some(pos);
    }
    let mut depth = 0i32;
    loop {
        match p.raw_kind(pos) {
            L_PAREN => depth += 1,
            R_PAREN => {
                depth -= 1;
                if depth == 0 {
                    return Some(pos + 1);
                }
            }
            EOF => return None,
            _ => {}
        }
        pos += 1;
    }
}

pub(crate) fn type_args(p: &mut Parser<'_>) {
    let m = p.start();
    p.bump(LT);
    let outer = std::mem::replace(&mut p.no_trailing_lambda, false);
    while p.raw_kind(p.pos()) != GT && !p.at_end() {
        // `List<@Email String>`: constraints of the elements (24.1).
        while p.at(AT) && !at_marked_function_type(p) {
            super::items::annotation(p);
        }
        type_arg(p);
        if !p.eat(COMMA) {
            break;
        }
    }
    p.no_trailing_lambda = outer;
    close_angle(p);
    m.complete(p, TYPE_ARGS);
}

/// A type, or a compile-time expression such as a size or shape.
fn type_arg(p: &mut Parser<'_>) {
    if matches!(p.current(), INT_NUMBER | MINUS | L_BRACK | STR_OPEN) {
        let m = p.start();
        let outer = std::mem::replace(&mut p.in_type_args, true);
        exprs::additive(p);
        p.in_type_args = outer;
        m.complete(p, CONST_ARG);
    } else {
        type_(p);
    }
}

/// The `>` closing type parameters or arguments, splitting `>>` and `>=`.
pub(crate) fn close_angle(p: &mut Parser<'_>) {
    if p.raw_kind(p.pos()) == GT {
        p.bump_split(GT);
    } else {
        p.error("expected `>`");
    }
}
