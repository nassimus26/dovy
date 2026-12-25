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
        // `@Convention(C) (A) -> R`: an annotated function type (13.1).
        AT => {
            items::annotation(p);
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

/// `<` after a type name starts its arguments when a matching `>` closes
/// them with only type-like tokens in between. This keeps `x as Int < y`
/// a comparison.
pub(crate) fn at_type_args(p: &Parser<'_>) -> bool {
    matching_angle(p).is_some()
}

/// The lookahead index just after the `>` matching the `<` at the current
/// position, if the tokens between can form type arguments.
pub(crate) fn matching_angle(p: &Parser<'_>) -> Option<usize> {
    let mut depth = 0i32;
    let mut pos = p.pos();
    loop {
        match p.raw_kind(pos) {
            LT => depth += 1,
            GT => {
                depth -= 1;
                if depth == 0 {
                    return Some(pos + 1);
                }
            }
            IDENT | COMMA | DOT | QUESTION | L_PAREN | R_PAREN | ARROW | INT_NUMBER | L_BRACK | R_BRACK
            | SELF_TYPE_KW | MINUS | COLON | STR_OPEN | STR_TEXT | STR_CLOSE => {}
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
        while p.at(AT) {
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
