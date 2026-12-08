// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Patterns: chapter 22.7.

use super::*;

pub(crate) const PATTERN_FIRST: TokenSet = TokenSet::new(&[
    IDENT,
    INT_NUMBER,
    FLOAT_NUMBER,
    DURATION,
    CHAR,
    STR_OPEN,
    RAW_STRING,
    TRUE_KW,
    FALSE_KW,
    NULL_KW,
    MINUS,
    IS_KW,
    L_PAREN,
    L_BRACK,
    SELF_TYPE_KW,
]);

const LITERAL_FIRST: TokenSet =
    TokenSet::new(&[INT_NUMBER, FLOAT_NUMBER, DURATION, CHAR, STR_OPEN, RAW_STRING, TRUE_KW, FALSE_KW, NULL_KW]);

pub(crate) fn pattern(p: &mut Parser<'_>) {
    if p.nest().is_err() {
        return;
    }
    pattern_inner(p);
    p.unnest();
}

fn pattern_inner(p: &mut Parser<'_>) {
    let m = p.start();
    let kind = match p.current() {
        IDENT if p.current_text() == "_" => {
            p.bump(IDENT);
            WILDCARD_PAT
        }
        k if LITERAL_FIRST.contains(k) || (k == MINUS && matches!(p.nth(1), INT_NUMBER | FLOAT_NUMBER)) => {
            literal_pattern(p);
            if p.at(DOT2) || p.at(DOT2_LT) {
                p.bump_any();
                literal_pattern(p);
                RANGE_PAT
            } else {
                LITERAL_PAT
            }
        }
        IS_KW => {
            p.bump(IS_KW);
            type_(p);
            TYPE_PAT
        }
        L_PAREN => {
            delimited(p, L_PAREN, R_PAREN, "a pattern", PATTERN_FIRST, pattern);
            TUPLE_PAT
        }
        L_BRACK => {
            delimited(p, L_BRACK, R_BRACK, "a pattern", PATTERN_FIRST.union(TokenSet::new(&[DOT3])), |p| {
                if p.at(DOT3) {
                    let r = p.start();
                    p.bump(DOT3);
                    if p.at(IDENT) {
                        name(p);
                    }
                    r.complete(p, REST_PAT);
                } else {
                    pattern(p);
                }
            });
            LIST_PAT
        }
        IDENT | SELF_TYPE_KW => {
            if p.at(IDENT) && !p.nth_at(1, DOT) && !p.nth_at(1, L_PAREN) {
                name(p);
                if p.eat(IS_KW) {
                    type_(p);
                }
                BIND_PAT
            } else {
                path(p);
                if p.at(L_PAREN) && !p.at_line_break() {
                    delimited(p, L_PAREN, R_PAREN, "a pattern", PATTERN_FIRST, |p| {
                        let f = p.start();
                        if p.at(IDENT) && p.nth_at(1, EQ) {
                            name(p);
                            p.bump(EQ);
                        }
                        pattern(p);
                        f.complete(p, FIELD_PAT);
                    });
                    CTOR_PAT
                } else {
                    PATH_PAT
                }
            }
        }
        _ => {
            m.abandon(p);
            p.err_recover("expected a pattern", TokenSet::new(&[ARROW, EQ, COMMA, R_PAREN, IN_KW, IF_KW]));
            return;
        }
    };
    m.complete(p, kind);
}

fn literal_pattern(p: &mut Parser<'_>) {
    if p.at(MINUS) {
        let m = p.start();
        p.bump(MINUS);
        exprs::literal(p);
        m.complete(p, PREFIX_EXPR);
    } else if LITERAL_FIRST.contains(p.current()) {
        exprs::literal(p);
    } else {
        p.error("expected a literal");
    }
}
