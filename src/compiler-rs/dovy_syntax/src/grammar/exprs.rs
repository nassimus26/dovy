// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Statements and expressions: chapter 22.5 and 22.6, with the precedence
//! of chapter 7.2.

use super::items::{self, Ctx};
use super::*;

pub(crate) const EXPR_FIRST: TokenSet = TokenSet::new(&[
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
    SELF_KW,
    SUPER_KW,
    SELF_TYPE_KW,
    L_PAREN,
    L_BRACK,
    L_BRACE,
    MINUS,
    TILDE,
    NOT_KW,
    DOT2,
    DOT2_LT,
    IF_KW,
    MATCH_KW,
    ASYNC_KW,
    AWAIT_KW,
    RETURN_KW,
    BREAK_KW,
    CONTINUE_KW,
    UNSAFE_KW,
]);

const ASSIGN_OPS: TokenSet = TokenSet::new(&[
    EQ,
    PLUS_EQ,
    MINUS_EQ,
    STAR_EQ,
    SLASH_EQ,
    PERCENT_EQ,
    STAR2_EQ,
    AT_EQ,
    QUESTION2_EQ,
    AMP_EQ,
    PIPE_EQ,
    CARET_EQ,
    SHL_EQ,
    SHR_EQ,
]);

// ---------------------------------------------------------------- statements

pub(crate) fn block(p: &mut Parser<'_>) -> CompletedMarker {
    if let Err(e) = p.nest() {
        return e;
    }
    let b = block_inner(p);
    p.unnest();
    b
}

fn block_inner(p: &mut Parser<'_>) -> CompletedMarker {
    let m = p.start();
    p.bump(L_BRACE);
    let outer = std::mem::replace(&mut p.no_trailing_lambda, false);
    stmts(p);
    p.no_trailing_lambda = outer;
    p.expect(R_BRACE);
    m.complete(p, BLOCK)
}

fn stmts(p: &mut Parser<'_>) {
    while !p.at(R_BRACE) && !p.at_end() {
        let before = p.pos();
        stmt(p);
        end_of_line(p);
        p.progress(before, "expected a statement");
    }
}

pub(crate) fn stmt(p: &mut Parser<'_>) {
    if items::decl(p, Ctx::Local).is_some() {
        return;
    }
    match p.current() {
        LET_KW | VAR_KW => local_decl(p),
        // `lazy let` at the start of a wrap block (chapter 13.6): made once
        // for each function the annotation wraps.
        IDENT if p.at_contextual(LAZY_KW) && p.nth_at(1, LET_KW) => {
            let m = p.start();
            p.bump_remap(LAZY_KW);
            p.bump(LET_KW);
            pattern(p);
            if p.eat(COLON) {
                type_(p);
            }
            if p.eat(EQ) {
                expr(p);
            }
            m.complete(p, LOCAL_DECL);
        }
        FOR_KW => for_stmt(p, None),
        WHILE_KW => while_stmt(p, None),
        ASSERT_KW => {
            let m = p.start();
            p.bump(ASSERT_KW);
            expr(p);
            if p.eat(COMMA) {
                expr(p);
            } else if p.at(ELSE_KW) {
                p.err_and_bump("an `assert` message follows a comma: `assert cond, \"message\"`");
                expr(p);
            }
            m.complete(p, ASSERT_STMT);
        }
        IDENT if p.at_contextual(COMPTIME_KW) && p.nth_at(1, FOR_KW) => {
            let m = p.start();
            p.bump_remap(COMPTIME_KW);
            for_stmt(p, None);
            m.complete(p, COMPTIME_EXPR);
        }
        IDENT if p.at_contextual(USE_KW) && p.nth_at(1, IDENT) && matches!(p.nth(2), EQ | COLON) => {
            let m = p.start();
            p.bump_remap(USE_KW);
            name(p);
            if p.eat(COLON) {
                type_(p);
            }
            p.expect(EQ);
            expr(p);
            m.complete(p, USE_STMT);
        }
        IDENT if p.nth_at(1, COLON) && matches!(p.nth(2), FOR_KW | WHILE_KW) => {
            let label = p.start();
            name(p);
            p.bump(COLON);
            let label = label.complete(p, LABEL);
            if p.at(FOR_KW) {
                for_stmt(p, Some(label));
            } else {
                while_stmt(p, Some(label));
            }
        }
        ELSE_KW => p.err_and_bump("`else` without an `if`"),
        _ => {
            let Some(lhs) = expr(p) else {
                if !p.at(R_BRACE) && !p.at_end() {
                    error_line(p, "expected a statement");
                }
                return;
            };
            if p.at_ts(ASSIGN_OPS) {
                let m = lhs.precede(p);
                p.bump_any();
                expr(p);
                m.complete(p, ASSIGN_STMT);
            } else {
                let m = lhs.precede(p);
                m.complete(p, EXPR_STMT);
            }
        }
    }
}

/// `let pattern: Type = expr` or `var ...` inside a block.
fn local_decl(p: &mut Parser<'_>) {
    let m = p.start();
    p.bump_any();
    pattern(p);
    if p.eat(COLON) {
        type_(p);
    }
    if p.eat(EQ) {
        expr(p);
    }
    m.complete(p, LOCAL_DECL);
}

pub(super) fn head_expr(p: &mut Parser<'_>) {
    let outer = std::mem::replace(&mut p.no_trailing_lambda, true);
    expr(p);
    p.no_trailing_lambda = outer;
}

fn for_stmt(p: &mut Parser<'_>, label: Option<CompletedMarker>) {
    let m = match label {
        Some(l) => l.precede(p),
        None => p.start(),
    };
    p.bump(FOR_KW);
    pattern(p);
    p.expect(IN_KW);
    head_expr(p);
    body_block(p);
    m.complete(p, FOR_STMT);
}

fn while_stmt(p: &mut Parser<'_>, label: Option<CompletedMarker>) {
    let m = match label {
        Some(l) => l.precede(p),
        None => p.start(),
    };
    p.bump(WHILE_KW);
    head_expr(p);
    body_block(p);
    m.complete(p, WHILE_STMT);
}

fn body_block(p: &mut Parser<'_>) {
    if p.at(L_BRACE) {
        block(p);
    } else {
        p.error("expected `{` and the body");
    }
}

// --------------------------------------------------------------- expressions

pub(crate) fn expr(p: &mut Parser<'_>) -> Option<CompletedMarker> {
    if let Err(e) = p.nest() {
        return Some(e);
    }
    let e = or_expr(p);
    p.unnest();
    e
}

fn binary_loop(
    p: &mut Parser<'_>,
    ops: TokenSet,
    next: fn(&mut Parser<'_>) -> Option<CompletedMarker>,
) -> Option<CompletedMarker> {
    let mut lhs = next(p)?;
    let mut links = 0;
    // In type arguments `>>` closes two lists: `List<Array<Int, 2>>`.
    while p.at_ts(ops) && !p.at_line_break() && !(p.in_type_args && p.at_ts(TokenSet::new(&[SHR, SHR_EQ]))) {
        if p.chain_full(links) {
            let m = p.start();
            while p.at_ts(ops) && !p.at_line_break() {
                p.bump_any();
                next(p);
            }
            m.complete(p, ERROR);
            break;
        }
        links += 1;
        let m = lhs.precede(p);
        p.bump_any();
        next(p);
        lhs = m.complete(p, BIN_EXPR);
    }
    Some(lhs)
}

fn or_expr(p: &mut Parser<'_>) -> Option<CompletedMarker> {
    binary_loop(p, TokenSet::new(&[OR_KW]), and_expr)
}

fn and_expr(p: &mut Parser<'_>) -> Option<CompletedMarker> {
    binary_loop(p, TokenSet::new(&[AND_KW]), not_expr)
}

fn not_expr(p: &mut Parser<'_>) -> Option<CompletedMarker> {
    if p.at(NOT_KW) {
        let m = p.start();
        p.bump(NOT_KW);
        not_expr(p);
        return Some(m.complete(p, PREFIX_EXPR));
    }
    equality(p)
}

/// Equality and comparison do not associate: `a < b < c` is an error.
fn non_assoc(
    p: &mut Parser<'_>,
    at_op: fn(&Parser<'_>) -> bool,
    next: fn(&mut Parser<'_>) -> Option<CompletedMarker>,
    op: fn(&mut Parser<'_>, CompletedMarker) -> CompletedMarker,
) -> Option<CompletedMarker> {
    let lhs = next(p)?;
    if !at_op(p) || p.at_line_break() {
        return Some(lhs);
    }
    let done = op(p, lhs);
    if at_op(p) && !p.at_line_break() {
        p.error("comparisons do not chain; combine them with `and`");
        let m = done.precede(p);
        op(p, done);
        return Some(m.complete(p, ERROR));
    }
    Some(done)
}

fn equality(p: &mut Parser<'_>) -> Option<CompletedMarker> {
    non_assoc(
        p,
        |p| matches!(p.current(), EQ2 | EQ3 | NEQ | NEQ2),
        comparison,
        |p, lhs| {
            let m = lhs.precede(p);
            p.bump_any();
            comparison(p);
            m.complete(p, BIN_EXPR)
        },
    )
}

fn at_comparison(p: &Parser<'_>) -> bool {
    match p.current() {
        LT | LTEQ | GT | GTEQ | IN_KW | IS_KW => true,
        NOT_KW => p.nth_at(1, IN_KW),
        _ => false,
    }
}

/// `NonEmpty<Int>` after `is`: comparisons do not chain, so a `<` there
/// opens type arguments.
fn at_generic_type(p: &Parser<'_>) -> bool {
    let mut n = 0;
    while p.nth_at(n, IDENT) && p.nth_at(n + 1, DOT) {
        n += 2;
    }
    p.nth_at(n, IDENT) && p.nth_at(n + 1, LT)
}

fn comparison(p: &mut Parser<'_>) -> Option<CompletedMarker> {
    non_assoc(p, at_comparison, range, |p, lhs| {
        let m = lhs.precede(p);
        if p.at(IS_KW) {
            p.bump(IS_KW);
            p.eat(NOT_KW);
            if at_generic_type(p) {
                let t = p.start();
                type_(p);
                t.complete(p, TYPE_PAT);
            } else {
                pattern(p);
            }
            return m.complete(p, IS_EXPR);
        }
        if p.at(NOT_KW) {
            p.bump(NOT_KW);
        }
        p.bump_any();
        range(p);
        m.complete(p, BIN_EXPR)
    })
}

fn at_range_end(p: &Parser<'_>) -> bool {
    !p.at_line_break() && p.at_ts(EXPR_FIRST) && !p.at(L_BRACE) && !p.at(DOT2) && !p.at(DOT2_LT)
}

fn range(p: &mut Parser<'_>) -> Option<CompletedMarker> {
    if p.at(DOT2) || p.at(DOT2_LT) {
        let m = p.start();
        p.bump_any();
        if at_range_end(p) {
            additive(p);
        }
        return Some(m.complete(p, RANGE_EXPR));
    }
    let lhs = additive(p)?;
    if (p.at(DOT2) || p.at(DOT2_LT)) && !p.at_line_break() {
        let m = lhs.precede(p);
        p.bump_any();
        if at_range_end(p) {
            additive(p);
        }
        return Some(m.complete(p, RANGE_EXPR));
    }
    Some(lhs)
}

pub(crate) fn additive(p: &mut Parser<'_>) -> Option<CompletedMarker> {
    binary_loop(p, TokenSet::new(&[PLUS, MINUS, PIPE, CARET]), multiplicative)
}

fn multiplicative(p: &mut Parser<'_>) -> Option<CompletedMarker> {
    binary_loop(p, TokenSet::new(&[STAR, SLASH, PERCENT, AT, SHL, SHR, AMP]), cast)
}

fn cast(p: &mut Parser<'_>) -> Option<CompletedMarker> {
    let mut lhs = unary(p)?;
    let mut links = 0;
    while p.at(AS_KW) && !p.at_line_break() {
        if p.chain_full(links) {
            let m = p.start();
            p.skip_construct();
            m.complete(p, ERROR);
            break;
        }
        links += 1;
        let m = lhs.precede(p);
        p.bump(AS_KW);
        if p.at(QUESTION) {
            p.bump(QUESTION);
        }
        let outer = std::mem::replace(&mut p.tested_type, true);
        type_(p);
        p.tested_type = outer;
        lhs = m.complete(p, CAST_EXPR);
    }
    Some(lhs)
}

fn unary(p: &mut Parser<'_>) -> Option<CompletedMarker> {
    if p.at(MINUS) || p.at(TILDE) {
        if let Err(e) = p.nest() {
            return Some(e);
        }
        let m = p.start();
        p.bump_any();
        unary(p);
        p.unnest();
        return Some(m.complete(p, PREFIX_EXPR));
    }
    power(p)
}

fn power(p: &mut Parser<'_>) -> Option<CompletedMarker> {
    let lhs = coalesce(p)?;
    if p.at(STAR2) && !p.at_line_break() {
        let m = lhs.precede(p);
        p.bump(STAR2);
        unary(p);
        return Some(m.complete(p, BIN_EXPR));
    }
    Some(lhs)
}

fn coalesce(p: &mut Parser<'_>) -> Option<CompletedMarker> {
    let lhs = postfix(p)?;
    if p.at(QUESTION2) && !p.at_line_break() {
        let m = lhs.precede(p);
        p.bump(QUESTION2);
        coalesce_rhs(p);
        return Some(m.complete(p, BIN_EXPR));
    }
    Some(lhs)
}

/// The right of `??`, which may start with a sign: `a ?? -1`.
fn coalesce_rhs(p: &mut Parser<'_>) {
    if p.at(MINUS) || p.at(TILDE) {
        if p.nest().is_err() {
            return;
        }
        let m = p.start();
        p.bump_any();
        coalesce_rhs(p);
        p.unnest();
        m.complete(p, PREFIX_EXPR);
    } else {
        coalesce(p);
    }
}

fn postfix(p: &mut Parser<'_>) -> Option<CompletedMarker> {
    let mut lhs = primary(p)?;
    let mut links = 0;
    loop {
        if matches!(p.current(), DOT | QUESTION_DOT | L_PAREN | L_BRACE | L_BRACK | QUESTION_BRACK | QUESTION | LT)
            && !(p.at_line_break() && !matches!(p.current(), DOT | QUESTION_DOT))
            && p.chain_full(links)
        {
            let m = p.start();
            p.skip_construct();
            m.complete(p, ERROR);
            break;
        }
        links += 1;
        lhs = match p.current() {
            DOT | QUESTION_DOT => {
                let m = lhs.precede(p);
                p.bump_any();
                match p.current() {
                    IDENT => {
                        name_ref(p);
                    }
                    // `pair.0` and, from the lexer, `pair.0.1`.
                    INT_NUMBER | FLOAT_NUMBER => p.bump_any(),
                    _ => p.error("expected a member name after `.`"),
                }
                m.complete(p, FIELD_EXPR)
            }
            _ if p.at_line_break() => break,
            L_PAREN => {
                let m = lhs.precede(p);
                call_tail(p);
                m.complete(p, CALL_EXPR)
            }
            L_BRACE if !p.no_trailing_lambda => {
                let m = lhs.precede(p);
                lambda(p);
                m.complete(p, CALL_EXPR)
            }
            L_BRACK | QUESTION_BRACK => {
                let m = lhs.precede(p);
                let close = R_BRACK;
                p.bump_any();
                let outer = std::mem::replace(&mut p.no_trailing_lambda, false);
                while !p.at(close) && !p.at_end() {
                    arg(p);
                    if !p.eat(COMMA) {
                        break;
                    }
                }
                p.no_trailing_lambda = outer;
                p.expect(close);
                m.complete(p, INDEX_EXPR)
            }
            QUESTION => {
                let m = lhs.precede(p);
                p.bump(QUESTION);
                m.complete(p, TRY_EXPR)
            }
            LT if generic_call_ahead(p) => {
                let m = lhs.precede(p);
                types::type_args(p);
                if p.at(L_PAREN) || (p.at(L_BRACE) && !p.no_trailing_lambda) {
                    call_tail(p);
                    m.complete(p, CALL_EXPR)
                } else {
                    m.complete(p, GENERIC_EXPR)
                }
            }
            _ => break,
        };
    }
    Some(lhs)
}

/// `<` after an expression starts type arguments when the matching `>` is
/// followed by `(`, `.`, `{`, `)` or `,` (chapter 22.8). The last two pass
/// a generic function as an argument: `pipe(json.decodeEach<Event>)`.
fn generic_call_ahead(p: &Parser<'_>) -> bool {
    match types::matching_angle(p) {
        Some(after) => match p.raw_kind(after) {
            L_PAREN | DOT | L_BRACE => !p.line_break_at(after),
            R_PAREN | COMMA => true,
            _ => false,
        },
        None => false,
    }
}

/// `(args) [lambda]` or just a trailing lambda.
fn call_tail(p: &mut Parser<'_>) {
    if p.at(L_PAREN) {
        arg_list(p);
    }
    if p.at(L_BRACE) && !p.no_trailing_lambda && !p.at_line_break() {
        lambda(p);
    }
}

pub(crate) fn arg_list(p: &mut Parser<'_>) {
    let m = p.start();
    delimited(p, L_PAREN, R_PAREN, "an argument", EXPR_FIRST.union(TokenSet::new(&[DOT3, AMP, WHERE_KW])), arg);
    m.complete(p, ARG_LIST);
}

/// `name = expr`, `...spread`, `&inoutArg`, or a plain expression.
fn arg(p: &mut Parser<'_>) {
    let m = p.start();
    if p.at(IDENT) && p.nth_at(1, EQ) {
        name(p);
        p.bump(EQ);
    } else if p.at(WHERE_KW) && p.nth_at(1, EQ) {
        // `where = { ... }` limits a stub to some calls (19.7): the one
        // keyword that names an argument.
        let n = p.start();
        p.bump_remap(IDENT);
        n.complete(p, NAME);
        p.bump(EQ);
    }
    if !p.eat(DOT3) {
        p.eat(AMP);
    }
    expr(p);
    m.complete(p, ARG);
}

// ---------------------------------------------------------------- primaries

const LITERALS: TokenSet =
    TokenSet::new(&[INT_NUMBER, FLOAT_NUMBER, DURATION, CHAR, RAW_STRING, TRUE_KW, FALSE_KW, NULL_KW]);

fn primary(p: &mut Parser<'_>) -> Option<CompletedMarker> {
    let k = p.current();
    if LITERALS.contains(k) || k == STR_OPEN {
        return Some(literal(p));
    }
    let word = |kw| p.at_contextual(kw) && p.nth_at(1, L_BRACE) && !p.nth_line_break(1);
    if k == IDENT && word(SEQ_KW) {
        return Some(keyword_block(p, SEQ_KW, SEQ_EXPR));
    }
    if k == IDENT && word(BLOCKING_KW) {
        return Some(keyword_block(p, BLOCKING_KW, BLOCKING_EXPR));
    }
    if k == IDENT && word(COMPTIME_KW) {
        return Some(keyword_block(p, COMPTIME_KW, COMPTIME_EXPR));
    }
    if k == IDENT && p.at_contextual(COMPTIME_KW) && p.nth_at(1, IF_KW) {
        let m = p.start();
        p.bump_remap(COMPTIME_KW);
        let inner = p.start();
        let kind = if_expr(p);
        inner.complete(p, kind);
        return Some(m.complete(p, COMPTIME_EXPR));
    }
    if k == IDENT && word(SELECT_KW) {
        return Some(select_expr(p));
    }
    if k == IDENT
        && p.current_text() == "quote"
        && p.nth_at(1, L_BRACE)
        && !p.nth_line_break(1)
        && !p.no_trailing_lambda
    {
        return Some(quote_expr(p));
    }
    let m = p.start();
    let kind = match k {
        IDENT | SELF_TYPE_KW => {
            name_ref(p);
            PATH_EXPR
        }
        SELF_KW => {
            p.bump(SELF_KW);
            SELF_EXPR
        }
        SUPER_KW => {
            p.bump(SUPER_KW);
            if p.at(LT) && types::at_type_args(p) {
                types::type_args(p);
            }
            SUPER_EXPR
        }
        L_PAREN => paren_or_tuple(p),
        L_BRACK => list_or_map(p),
        L_BRACE => {
            m.abandon(p);
            return Some(if lambda_has_params(p) { lambda(p) } else { block(p) });
        }
        IF_KW => if_expr(p),
        MATCH_KW => match_expr(p),
        ASYNC_KW => {
            p.bump(ASYNC_KW);
            body_block(p);
            ASYNC_EXPR
        }
        AWAIT_KW => {
            p.bump(AWAIT_KW);
            unary(p);
            AWAIT_EXPR
        }
        UNSAFE_KW => {
            p.bump(UNSAFE_KW);
            body_block(p);
            UNSAFE_EXPR
        }
        RETURN_KW => {
            p.bump(RETURN_KW);
            if at_operand_on_same_line(p) {
                expr(p);
            }
            RETURN_EXPR
        }
        BREAK_KW | CONTINUE_KW => {
            p.bump_any();
            if p.at(IDENT) && !p.at_line_break() {
                name_ref(p);
            }
            if k == BREAK_KW { BREAK_EXPR } else { CONTINUE_EXPR }
        }
        _ => {
            m.abandon(p);
            p.err_recover(
                "expected an expression",
                TokenSet::new(&[R_PAREN, R_BRACK, COMMA, ARROW, EQ, INTERP_CLOSE, STR_CLOSE]),
            );
            return None;
        }
    };
    Some(m.complete(p, kind))
}

/// An optional operand of `return` must start on the same line.
fn at_operand_on_same_line(p: &Parser<'_>) -> bool {
    !p.at_line_break() && p.at_ts(EXPR_FIRST) && !(p.at(L_BRACE) && p.no_trailing_lambda)
}

/// `quote { ... }` (13.9): the code between the braces is kept as tokens,
/// not parsed, since it is a template with `$name`, `${expr}` and
/// `$(list)` splices that an annotation fills in.
fn quote_expr(p: &mut Parser<'_>) -> CompletedMarker {
    let m = p.start();
    p.bump(IDENT);
    p.bump(L_BRACE);
    let mut depth = 1;
    while !p.at_end() {
        match p.current() {
            L_BRACE => depth += 1,
            R_BRACE => {
                depth -= 1;
                if depth == 0 {
                    break;
                }
            }
            _ => {}
        }
        p.bump_any();
    }
    p.expect(R_BRACE);
    m.complete(p, QUOTE_EXPR)
}

fn keyword_block(p: &mut Parser<'_>, kw: SyntaxKind, kind: SyntaxKind) -> CompletedMarker {
    let m = p.start();
    p.bump_remap(kw);
    block(p);
    m.complete(p, kind)
}

pub(crate) fn literal(p: &mut Parser<'_>) -> CompletedMarker {
    if !p.at(STR_OPEN) {
        let m = p.start();
        if LITERALS.contains(p.current()) {
            p.bump_any();
        } else {
            p.error("expected a literal");
        }
        return m.complete(p, LITERAL);
    }
    let m = p.start();
    p.bump(STR_OPEN);
    loop {
        match p.current() {
            STR_TEXT => p.bump(STR_TEXT),
            STR_DOLLAR => {
                let i = p.start();
                p.bump(STR_DOLLAR);
                let e = p.start();
                name_ref(p);
                e.complete(p, PATH_EXPR);
                i.complete(p, INTERP);
            }
            INTERP_OPEN => {
                let i = p.start();
                p.bump(INTERP_OPEN);
                let outer = std::mem::replace(&mut p.no_trailing_lambda, false);
                expr(p);
                p.no_trailing_lambda = outer;
                if p.at(COLON) {
                    let f = p.start();
                    p.bump(COLON);
                    p.eat(FORMAT_SPEC);
                    f.complete(p, FORMAT);
                }
                while !p.at(INTERP_CLOSE) && !p.at(STR_CLOSE) && !p.at_end() {
                    p.err_and_bump("expected `}` to end the interpolation");
                }
                p.eat(INTERP_CLOSE);
                i.complete(p, INTERP);
            }
            STR_CLOSE => {
                p.bump(STR_CLOSE);
                break;
            }
            // Unterminated: the lexer has reported it.
            _ => break,
        }
    }
    m.complete(p, STRING_LIT)
}

fn paren_or_tuple(p: &mut Parser<'_>) -> SyntaxKind {
    p.bump(L_PAREN);
    let outer = std::mem::replace(&mut p.no_trailing_lambda, false);
    let mut count = 0;
    let mut trailing_comma = false;
    while !p.at(R_PAREN) && !p.at_end() {
        if expr(p).is_none() {
            break;
        }
        count += 1;
        trailing_comma = p.eat(COMMA);
        if !trailing_comma {
            break;
        }
    }
    p.no_trailing_lambda = outer;
    p.expect(R_PAREN);
    if count == 1 && !trailing_comma { PAREN_EXPR } else { TUPLE_EXPR }
}

/// `[a, b]`, `[k: v]`, `[]`, `[:]`.
fn list_or_map(p: &mut Parser<'_>) -> SyntaxKind {
    p.bump(L_BRACK);
    let outer = std::mem::replace(&mut p.no_trailing_lambda, false);
    let mut kind = LIST_EXPR;
    if p.at(COLON) && p.nth_at(1, R_BRACK) {
        p.bump(COLON);
        kind = MAP_EXPR;
    }
    let mut first = true;
    while !p.at(R_BRACK) && !p.at_end() {
        let entry = p.start();
        if expr(p).is_none() {
            entry.abandon(p);
            break;
        }
        if first && p.at(COLON) {
            kind = MAP_EXPR;
        }
        first = false;
        if kind == MAP_EXPR {
            p.expect(COLON);
            expr(p);
            entry.complete(p, MAP_ENTRY);
        } else {
            entry.abandon(p);
        }
        if !p.eat(COMMA) {
            break;
        }
    }
    p.no_trailing_lambda = outer;
    p.expect(R_BRACK);
    kind
}

/// Does the `{` at the current position start a lambda with parameters,
/// `{ a, (b, c): Pair -> ... }`? A `->` must come before the end of the
/// first line, with only pattern and type tokens before it.
fn lambda_has_params(p: &Parser<'_>) -> bool {
    let start = p.pos();
    let mut pos = start + 1;
    let mut depth = 0i32;
    loop {
        let k = p.raw_kind(pos);
        if depth == 0 && pos > start + 1 && p.line_break_at(pos) {
            return false;
        }
        match k {
            // `{ -> body }` is a lambda without parameters.
            ARROW if depth == 0 => return true,
            L_PAREN | L_BRACK | LT => depth += 1,
            R_PAREN | R_BRACK | GT => depth -= 1,
            IDENT | COMMA | COLON | QUESTION | DOT | DOT3 | MINUS | IS_KW | INT_NUMBER | FLOAT_NUMBER | CHAR
            | TRUE_KW | FALSE_KW | NULL_KW | SELF_TYPE_KW | ARROW => {}
            _ => return false,
        }
        if depth < 0 {
            return false;
        }
        pos += 1;
    }
}

/// A block, or a lambda when it starts with parameters.
pub(crate) fn block_or_lambda(p: &mut Parser<'_>) {
    if lambda_has_params(p) {
        lambda(p);
    } else {
        block(p);
    }
}

fn lambda(p: &mut Parser<'_>) -> CompletedMarker {
    let m = p.start();
    let has_params = lambda_has_params(p);
    p.bump(L_BRACE);
    if has_params {
        let params = p.start();
        while !p.at(ARROW) && !p.at_end() {
            let param = p.start();
            pattern(p);
            if p.eat(COLON) {
                type_(p);
            }
            param.complete(p, LAMBDA_PARAM);
            if !p.eat(COMMA) {
                break;
            }
        }
        p.expect(ARROW);
        params.complete(p, LAMBDA_PARAMS);
    }
    let outer = std::mem::replace(&mut p.no_trailing_lambda, false);
    stmts(p);
    p.no_trailing_lambda = outer;
    p.expect(R_BRACE);
    m.complete(p, LAMBDA)
}

/// `if c { } else if d { } else { }` and `if c then a else b`.
fn if_expr(p: &mut Parser<'_>) -> SyntaxKind {
    p.bump(IF_KW);
    head_expr(p);
    if p.eat(THEN_KW) {
        expr(p);
        if p.at(ELSE_KW) {
            let e = p.start();
            p.bump(ELSE_KW);
            expr(p);
            e.complete(p, ELSE_BRANCH);
        }
        return IF_EXPR;
    }
    body_block(p);
    if p.at(ELSE_KW) {
        let e = p.start();
        p.bump(ELSE_KW);
        if p.at(IF_KW) {
            let nested = p.start();
            if_expr(p);
            nested.complete(p, IF_EXPR);
        } else {
            body_block(p);
        }
        e.complete(p, ELSE_BRANCH);
    }
    IF_EXPR
}

/// `match subject { pattern | pattern if guard -> expr  else -> expr }`.
/// Without a subject, each arm is a condition.
fn match_expr(p: &mut Parser<'_>) -> SyntaxKind {
    p.bump(MATCH_KW);
    let has_subject = !p.at(L_BRACE);
    if has_subject {
        head_expr(p);
    }
    if !p.at(L_BRACE) {
        p.error("expected `{` and the arms");
        return MATCH_EXPR;
    }
    let list = p.start();
    p.bump(L_BRACE);
    let outer = std::mem::replace(&mut p.no_trailing_lambda, false);
    while !p.at(R_BRACE) && !p.at_end() {
        let before = p.pos();
        let arm = p.start();
        if p.at(ELSE_KW) {
            p.bump(ELSE_KW);
        } else if has_subject {
            let first = p.start();
            pattern(p);
            if p.at(PIPE) {
                while p.eat(PIPE) {
                    pattern(p);
                }
                first.complete(p, OR_PAT);
            } else {
                first.abandon(p);
            }
            if p.at(IF_KW) {
                let g = p.start();
                p.bump(IF_KW);
                expr(p);
                g.complete(p, MATCH_GUARD);
            }
        } else {
            let cond = p.start();
            expr(p);
            cond.complete(p, EXPR_PAT);
        }
        if p.expect(ARROW) {
            expr(p);
        }
        arm.complete(p, MATCH_ARM);
        if !p.eat(COMMA) && !p.at(R_BRACE) && !p.at_line_break() {
            error_line(p, "expected a line break after the arm");
        }
        p.progress(before, "expected an arm: `pattern -> value`");
    }
    p.no_trailing_lambda = outer;
    p.expect(R_BRACE);
    list.complete(p, MATCH_ARM_LIST);
    MATCH_EXPR
}

/// `select { msg from inbox -> ...  after 5s -> ... }`
fn select_expr(p: &mut Parser<'_>) -> CompletedMarker {
    let m = p.start();
    p.bump_remap(SELECT_KW);
    p.bump(L_BRACE);
    while !p.at(R_BRACE) && !p.at_end() {
        let before = p.pos();
        let arm = p.start();
        if p.at_contextual(AFTER_KW) {
            p.bump_remap(AFTER_KW);
            expr(p);
        } else {
            pattern(p);
            if p.at_contextual(FROM_KW) {
                p.bump_remap(FROM_KW);
            } else {
                p.error("expected `from` and a channel");
            }
            expr(p);
        }
        if p.expect(ARROW) {
            expr(p);
        }
        arm.complete(p, SELECT_ARM);
        if !p.eat(COMMA) && !p.at(R_BRACE) && !p.at_line_break() {
            error_line(p, "expected a line break after the arm");
        }
        p.progress(before, "expected an arm: `message from channel -> ...`");
    }
    p.expect(R_BRACE);
    m.complete(p, SELECT_EXPR)
}
