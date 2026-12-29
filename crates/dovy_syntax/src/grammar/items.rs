// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Declarations: chapter 22.1 to 22.3.

use super::*;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Ctx {
    /// The top level of a file.
    Top,
    /// Inside a `value`, `class`, `trait`, `enum` or `extend` body.
    Member,
    /// Inside a block: only local functions are declarations.
    Local,
}

/// What a declaration turns out to be once its modifiers are skipped.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Head {
    Import,
    Fun,
    Value,
    Class,
    Trait,
    Enum,
    Extend,
    TypeAlias,
    AnnotationDecl,
    Fact,
    Const,
    Let,
    Test,
    Bench,
    Getter,
    Setter,
    Init,
}

const MODIFIER_KWS: TokenSet = TokenSet::new(&[STATIC_KW, OVERRIDE_KW, MUT_KW, UNSAFE_KW, WEAK_KW]);
const MODIFIER_WORDS: [SyntaxKind; 4] = [OPEN_KW, COMPTIME_KW, LAZY_KW, SHARED_KW];

fn is_modifier(p: &Parser<'_>, n: usize) -> bool {
    MODIFIER_KWS.contains(p.nth(n)) || MODIFIER_WORDS.iter().any(|kw| p.nth_at_contextual(n, *kw))
}

/// Look past annotations' absence, visibility and modifiers to find what
/// kind of declaration starts at `n`.
fn head_at(p: &Parser<'_>, mut n: usize, ctx: Ctx) -> Option<Head> {
    while is_modifier(p, n) {
        n += 1;
    }
    let word = |kw| p.nth_at_contextual(n, kw);
    let head = match p.nth(n) {
        IMPORT_KW => Head::Import,
        FUN_KW => Head::Fun,
        CLASS_KW => Head::Class,
        TRAIT_KW => Head::Trait,
        ENUM_KW => Head::Enum,
        EXTEND_KW => Head::Extend,
        CONST_KW => Head::Const,
        LET_KW | VAR_KW if ctx != Ctx::Local => Head::Let,
        IDENT if word(VALUE_KW) && p.nth_at(n + 1, IDENT) => Head::Value,
        IDENT if word(TYPE_KW) && p.nth_at(n + 1, IDENT) && !p.nth_line_break(n + 1) => Head::TypeAlias,
        IDENT if word(ANNOTATION_KW) && p.nth_at(n + 1, IDENT) => Head::AnnotationDecl,
        IDENT if ctx == Ctx::Top && word(FACT_KW) && p.nth_at(n + 1, IDENT) && !p.nth_line_break(n + 1) => Head::Fact,
        IDENT if ctx == Ctx::Top && word(TEST_KW) && p.nth_at(n + 1, STR_OPEN) => Head::Test,
        IDENT if ctx == Ctx::Top && word(BENCH_KW) && p.nth_at(n + 1, STR_OPEN) => Head::Bench,
        // At the top level, a property is an extension property: `get String.isBlank = ...`.
        IDENT if ctx != Ctx::Local && word(GET_KW) && p.nth_at(n + 1, IDENT) => Head::Getter,
        IDENT if ctx == Ctx::Member && word(SET_KW) && p.nth_at(n + 1, IDENT) => Head::Setter,
        IDENT if ctx == Ctx::Member && word(INIT_KW) && p.nth_at(n + 1, L_BRACE) => Head::Init,
        _ => return None,
    };
    // In a block, only local functions are declarations; `unsafe { }` and
    // `comptime { }` there are expressions.
    if ctx == Ctx::Local && head != Head::Fun {
        return None;
    }
    Some(head)
}

fn at_visibility(p: &Parser<'_>, n: usize) -> bool {
    matches!(p.nth(n), PUB_KW | INTERNAL_KW | PROTECTED_KW)
}

/// Parse one declaration, if one starts here. Returns its node kind.
pub(crate) fn decl(p: &mut Parser<'_>, ctx: Ctx) -> Option<SyntaxKind> {
    // Find the head without consuming anything, so that an expression
    // statement starting with a name is left alone.
    let mut n = 0;
    while p.nth_at(n, AT) {
        n = skip_annotation(p, n);
    }
    let has_vis = at_visibility(p, n);
    if has_vis {
        n += 1;
        if p.nth_at(n, L_PAREN) && p.nth_at_contextual(n + 1, READ_KW) {
            n += 3;
        }
    }
    let head = head_at(p, n, ctx);
    if head.is_none() && n == 0 {
        return None;
    }

    let m = p.start();
    while p.at(AT) {
        annotation(p);
    }
    if at_visibility(p, 0) {
        visibility(p);
    }
    // The annotations' arguments may hold errors that the lookahead
    // skipped differently: find the head again where parsing stands.
    let Some(head) = head.and_then(|_| head_at(p, 0, ctx)) else {
        p.error("expected a declaration after the annotations or the visibility");
        return Some(m.complete(p, ERROR).kind());
    };
    modifiers(p);
    let kind = match head {
        Head::Import => import(p),
        Head::Fun => fun_decl(p),
        Head::Value => value_decl(p),
        Head::Class => class_decl(p),
        Head::Trait => trait_decl(p),
        Head::Enum => enum_decl(p),
        Head::Extend => extend_decl(p),
        Head::TypeAlias => type_alias(p),
        Head::AnnotationDecl => annotation_decl(p),
        Head::Fact => fact_decl(p),
        Head::Const => const_decl(p),
        Head::Let if ctx == Ctx::Member => body_field(p),
        Head::Let => let_decl(p),
        Head::Test => test_decl(p, TEST_KW, TEST_DECL),
        Head::Bench => test_decl(p, BENCH_KW, BENCH_DECL),
        Head::Getter => property(p, ctx),
        Head::Setter => setter(p),
        Head::Init => {
            p.bump_remap(INIT_KW);
            block(p);
            INIT_BLOCK
        }
    };
    Some(m.complete(p, kind).kind())
}

/// The lookahead position after the annotation starting at `n`.
fn skip_annotation(p: &Parser<'_>, mut n: usize) -> usize {
    n += 1; // `@`
    while p.nth_at(n, IDENT) {
        n += 1;
        if p.nth_at(n, DOT) {
            n += 1;
        } else {
            break;
        }
    }
    if p.nth_at(n, L_PAREN) && !p.nth_line_break(n) {
        let mut depth = 0;
        loop {
            match p.nth(n) {
                L_PAREN => depth += 1,
                R_PAREN => {
                    depth -= 1;
                    if depth == 0 {
                        return n + 1;
                    }
                }
                EOF => return n,
                _ => {}
            }
            n += 1;
        }
    }
    n
}

/// `@Name`, `@pkg.Name(args)`.
pub(crate) fn annotation(p: &mut Parser<'_>) {
    let m = p.start();
    p.bump(AT);
    path(p);
    if p.at(L_PAREN) && !p.at_line_break() {
        exprs::arg_list(p);
    }
    m.complete(p, ANNOTATION);
}

/// `pub`, `pub(read)`, `internal`, `protected`.
pub(crate) fn visibility(p: &mut Parser<'_>) {
    let m = p.start();
    if p.eat(PUB_KW) {
        if p.at(L_PAREN) && p.nth_at_contextual(1, READ_KW) && p.nth_at(2, R_PAREN) {
            p.bump(L_PAREN);
            p.bump_remap(READ_KW);
            p.bump(R_PAREN);
        }
    } else {
        p.bump_any();
    }
    m.complete(p, VISIBILITY);
}

fn modifiers(p: &mut Parser<'_>) {
    if !is_modifier(p, 0) {
        return;
    }
    let m = p.start();
    while is_modifier(p, 0) {
        match MODIFIER_WORDS.iter().find(|kw| p.at_contextual(**kw)) {
            Some(kw) => p.bump_remap(*kw),
            None => p.bump_any(),
        }
    }
    m.complete(p, MODIFIERS);
}

/// `import a.b`, `import a.{B, c}`, `import a.*`, `import c "x.h" as x`.
fn import(p: &mut Parser<'_>) -> SyntaxKind {
    p.bump(IMPORT_KW);
    if p.at(IDENT) && p.nth_at(1, RAW_STRING) || p.at(IDENT) && p.nth_at(1, STR_OPEN) {
        // A foreign import: `c`, `py`, `java`, `js`, `wit`.
        p.bump(IDENT);
        exprs::literal(p);
    } else {
        let m = p.start();
        if p.at(IDENT) {
            name_ref(p);
        } else {
            p.error("expected a package name");
        }
        while p.at(DOT) {
            if p.nth_at(1, IDENT) {
                p.bump(DOT);
                name_ref(p);
            } else {
                break;
            }
        }
        m.complete(p, PATH);
        if p.at(DOT) {
            p.bump(DOT);
            if p.at(STAR) {
                p.bump(STAR);
            } else if p.at(L_BRACE) {
                let names = p.start();
                delimited(p, L_BRACE, R_BRACE, "a name", TokenSet::new(&[IDENT]), |p| {
                    name_ref(p);
                });
                names.complete(p, IMPORT_NAMES);
            } else {
                p.error("expected a name, `{` or `*` after `.`");
            }
        }
    }
    if p.at(AS_KW) {
        let m = p.start();
        p.bump(AS_KW);
        name(p);
        m.complete(p, IMPORT_ALIAS);
    }
    IMPORT
}

/// Find the name of a function or property whose receiver may come first:
/// in `fun Map<K, V>.Entry.show()` the name is `show`. Returns the
/// lookahead index of the name and whether there is a receiver.
fn receiver_and_name(p: &Parser<'_>) -> (usize, bool) {
    let mut n = 0;
    let mut name = 0;
    let mut dots = 0;
    loop {
        if !p.nth_at(n, IDENT) && !p.nth_at(n, SELF_TYPE_KW) {
            break;
        }
        name = n;
        n += 1;
        if p.nth_at(n, LT) {
            let mut depth = 0;
            loop {
                match p.nth(n) {
                    LT => depth += 1,
                    GT => depth -= 1,
                    SHR => depth -= 2,
                    EOF | L_BRACE | R_BRACE | EQ => break,
                    _ => {}
                }
                n += 1;
                if depth <= 0 {
                    break;
                }
            }
        }
        // `fun Order[Paid].ship()`: the facts of the receiver (13.6).
        if p.nth_at(n, L_BRACK) {
            while !matches!(p.nth(n), R_BRACK | EOF | L_BRACE | R_BRACE | EQ) {
                n += 1;
            }
            n += 1;
        }
        while matches!(p.nth(n), QUESTION) {
            n += 1;
        }
        if p.nth_at(n, QUESTION_DOT) {
            n += 1;
            dots += 1;
            continue;
        }
        if p.nth_at(n, DOT) {
            n += 1;
            dots += 1;
            continue;
        }
        break;
    }
    (name, dots > 0)
}

/// Parse an optional receiver (`Type .`) and then the declared name.
fn receiver_then_name(p: &mut Parser<'_>) {
    let (name_at, has_receiver) = receiver_and_name(p);
    if has_receiver {
        let stop = p.nth_pos(name_at);
        let m = p.start();
        let outer = p.type_stop.replace(stop);
        type_(p);
        p.type_stop = outer;
        m.complete(p, RECEIVER);
        p.expect(DOT);
    }
    name(p);
}

fn fun_decl(p: &mut Parser<'_>) -> SyntaxKind {
    p.bump(FUN_KW);
    if p.at(LT) {
        // Parsed for recovery: type parameters follow the name (22.3).
        p.error("type parameters follow the function's name: `fun List<T>.second<T>()`");
        type_params(p);
    }
    receiver_then_name(p);
    if p.at(LT) {
        type_params(p);
    }
    if p.at(L_PAREN) {
        param_list(p);
    } else {
        p.error("expected `(` and the parameters");
    }
    if p.at(COLON) {
        let m = p.start();
        p.bump(COLON);
        // `): @NotEmpty List<Receipt>`: constraints of the result (24.1).
        // Before a function type, `): @NoFail (Int) -> Int`, they are its
        // marks (34.2).
        while p.at(AT) && !types::at_marked_function_type(p) {
            annotation(p);
        }
        type_(p);
        m.complete(p, RET_TYPE);
    }
    if p.at(WHERE_KW) {
        where_clause(p);
    }
    contracts(p);
    fun_body(p);
    FUN_DECL
}

/// `requires 0 <= from and from <= to`, `ensures result >= 0` (32.6): each
/// on the line of the signature or on one of its own.
fn contracts(p: &mut Parser<'_>) {
    loop {
        let word = if p.at_contextual(REQUIRES_KW) {
            REQUIRES_KW
        } else if p.at_contextual(ENSURES_KW) {
            ENSURES_KW
        } else {
            return;
        };
        let m = p.start();
        p.bump_remap(word);
        exprs::head_expr(p);
        m.complete(p, CONTRACT);
    }
}

/// `= expr`, a block, or nothing (a required method in a trait).
fn fun_body(p: &mut Parser<'_>) {
    if p.at(EQ) {
        let m = p.start();
        p.bump(EQ);
        expr(p);
        m.complete(p, FUN_BODY);
    } else if p.at(L_BRACE) {
        let m = p.start();
        block(p);
        m.complete(p, FUN_BODY);
    }
}

fn param_list(p: &mut Parser<'_>) {
    let m = p.start();
    delimited(p, L_PAREN, R_PAREN, "a parameter", TokenSet::new(&[IDENT, AT]), param);
    m.complete(p, PARAM_LIST);
}

/// `@A name: inout Type... = default`, `name: lazy Type`
fn param(p: &mut Parser<'_>) {
    let m = p.start();
    while p.at(AT) {
        annotation(p);
    }
    name(p);
    if p.expect(COLON) {
        if !p.eat(INOUT_KW) && p.at_contextual(LAZY_KW) && p.nth_at(1, IDENT) {
            p.bump_remap(LAZY_KW);
        }
        type_(p);
        p.eat(DOT3);
    }
    if p.eat(EQ) {
        expr(p);
    }
    m.complete(p, PARAM);
}

pub(crate) fn type_params(p: &mut Parser<'_>) {
    let m = p.start();
    p.bump(LT);
    while !p.at(GT) && !p.at(SHR) && !p.at(GTEQ) && !p.at_end() {
        let tp = p.start();
        if p.at(IN_KW) || (p.at(IDENT) && p.current_text() == "out" && p.nth_at(1, IDENT)) {
            p.bump_any();
        }
        name(p);
        if p.at(COLON) {
            p.bump(COLON);
            bound(p);
        }
        if p.eat(EQ) {
            type_(p);
        }
        tp.complete(p, TYPE_PARAM);
        if !p.eat(COMMA) {
            break;
        }
    }
    types::close_angle(p);
    m.complete(p, TYPE_PARAMS);
}

/// `Ord + Show`
fn bound(p: &mut Parser<'_>) {
    let m = p.start();
    type_(p);
    while p.eat(PLUS) {
        type_(p);
    }
    m.complete(p, BOUND);
}

fn where_clause(p: &mut Parser<'_>) {
    let m = p.start();
    p.bump(WHERE_KW);
    loop {
        let pred = p.start();
        name(p);
        p.expect(COLON);
        bound(p);
        pred.complete(p, WHERE_PRED);
        if !p.eat(COMMA) {
            break;
        }
    }
    m.complete(p, WHERE_CLAUSE);
}

/// `value Point(x: f64, y: f64) : Show { ... }`
fn value_decl(p: &mut Parser<'_>) -> SyntaxKind {
    p.bump_remap(VALUE_KW);
    name(p);
    if p.at(LT) {
        type_params(p);
    }
    if p.at(L_PAREN) {
        header(p);
    } else {
        p.error("a value is declared with its fields: `value Name(field: Type, ...)`");
    }
    type_tail(p);
    VALUE_DECL
}

/// `[shared] [open] class Name<T>(fields) : Parent { ... }`
fn class_decl(p: &mut Parser<'_>) -> SyntaxKind {
    p.bump(CLASS_KW);
    name(p);
    if p.at(LT) {
        type_params(p);
    }
    if p.at(L_PAREN) {
        header(p);
    }
    type_tail(p);
    CLASS_DECL
}

fn trait_decl(p: &mut Parser<'_>) -> SyntaxKind {
    p.bump(TRAIT_KW);
    name(p);
    if p.at(LT) {
        type_params(p);
    }
    if p.at(L_PAREN) {
        header(p);
    }
    type_tail(p);
    TRAIT_DECL
}

/// `[Parents] [Where] [Body]`, shared by values, classes and traits.
fn type_tail(p: &mut Parser<'_>) {
    if p.at(COLON) {
        parents(p);
    }
    if p.at(WHERE_KW) {
        where_clause(p);
    }
    if p.at(L_BRACE) {
        body(p);
    }
}

fn header(p: &mut Parser<'_>) {
    let m = p.start();
    delimited(
        p,
        L_PAREN,
        R_PAREN,
        "a field",
        TokenSet::new(&[IDENT, AT, VAR_KW, LET_KW, PUB_KW, INTERNAL_KW, PROTECTED_KW]),
        field,
    );
    m.complete(p, HEADER);
}

/// `@A pub(read) var name: Type = default`
fn field(p: &mut Parser<'_>) {
    let m = p.start();
    while p.at(AT) {
        annotation(p);
    }
    if at_visibility(p, 0) {
        visibility(p);
    }
    if !p.eat(VAR_KW) {
        p.eat(LET_KW);
    }
    name(p);
    if p.expect(COLON) {
        type_(p);
    }
    if p.eat(EQ) {
        expr(p);
    }
    m.complete(p, FIELD);
}

/// `: Parent(args) by delegate, Other`
fn parents(p: &mut Parser<'_>) {
    let m = p.start();
    p.bump(COLON);
    loop {
        let parent = p.start();
        type_(p);
        if p.at(L_PAREN) && !p.at_line_break() {
            exprs::arg_list(p);
        }
        if p.at_contextual(BY_KW) {
            let d = p.start();
            p.bump_remap(BY_KW);
            let outer = std::mem::replace(&mut p.no_trailing_lambda, true);
            expr(p);
            p.no_trailing_lambda = outer;
            d.complete(p, DELEGATE);
        }
        parent.complete(p, PARENT);
        if !p.eat(COMMA) {
            break;
        }
    }
    m.complete(p, PARENTS);
}

fn body(p: &mut Parser<'_>) {
    let m = p.start();
    p.bump(L_BRACE);
    members(p);
    p.expect(R_BRACE);
    m.complete(p, BODY);
}

fn members(p: &mut Parser<'_>) {
    while !p.at(R_BRACE) && !p.at_end() {
        let before = p.pos();
        if decl(p, Ctx::Member).is_none() {
            error_line(p, "expected a member: `fun`, `let`, `var`, `get`, `init`, a nested type, ...");
        } else {
            end_of_line(p);
        }
        p.progress(before, "expected a member");
    }
}

/// `enum Name<T> : Parent { Variant(fields) = value  ...  members }`
fn enum_decl(p: &mut Parser<'_>) -> SyntaxKind {
    p.bump(ENUM_KW);
    name(p);
    if p.at(LT) {
        type_params(p);
    }
    if p.at(COLON) {
        parents(p);
    }
    if !p.at(L_BRACE) {
        p.error("expected `{` and the variants");
        return ENUM_DECL;
    }
    let b = p.start();
    p.bump(L_BRACE);
    let list = p.start();
    while at_variant(p) {
        variant(p);
        if !p.eat(COMMA) && !p.at(R_BRACE) && !p.at_line_break() {
            p.error("expected `,` or a line break between variants");
            break;
        }
    }
    list.complete(p, VARIANT_LIST);
    members(p);
    p.expect(R_BRACE);
    b.complete(p, BODY);
    ENUM_DECL
}

fn at_variant(p: &Parser<'_>) -> bool {
    let mut n = 0;
    while p.nth_at(n, AT) {
        n = skip_annotation(p, n);
    }
    p.nth_at(n, IDENT) && head_at(p, n, Ctx::Member).is_none()
}

fn variant(p: &mut Parser<'_>) {
    let m = p.start();
    while p.at(AT) {
        annotation(p);
    }
    name(p);
    if p.at(L_PAREN) {
        delimited(p, L_PAREN, R_PAREN, "a field type", types::TYPE_FIRST, |p| {
            let f = p.start();
            if p.at(IDENT) && p.nth_at(1, COLON) {
                name(p);
                p.bump(COLON);
            }
            type_(p);
            f.complete(p, VARIANT_FIELD);
        });
    }
    if p.eat(EQ) {
        expr(p);
    }
    m.complete(p, VARIANT);
}

/// `extend<T> List<T> : Show where T: Show { ... }`
fn extend_decl(p: &mut Parser<'_>) -> SyntaxKind {
    p.bump(EXTEND_KW);
    if p.at(LT) {
        type_params(p);
    }
    type_(p);
    type_tail(p);
    EXTEND_DECL
}

fn type_alias(p: &mut Parser<'_>) -> SyntaxKind {
    p.bump_remap(TYPE_KW);
    name(p);
    if p.at(LT) {
        type_params(p);
    }
    if p.expect(EQ) {
        type_(p);
    }
    // `where 1 <= it and it <= 65535`: the condition its values meet (32.2).
    if p.at(WHERE_KW) {
        let m = p.start();
        p.bump(WHERE_KW);
        super::exprs::expr(p);
        m.complete(p, WHERE_CLAUSE);
    }
    TYPE_ALIAS
}

/// `annotation Route(path: String) on fun, class { ... }`
fn annotation_decl(p: &mut Parser<'_>) -> SyntaxKind {
    p.bump_remap(ANNOTATION_KW);
    name(p);
    if p.at(L_PAREN) {
        header(p);
    }
    if p.at_contextual(ON_KW) {
        let m = p.start();
        p.bump_remap(ON_KW);
        loop {
            // Targets are words such as `fun`, `class`, `field`.
            if p.at(IDENT) || p.current().is_keyword() {
                p.bump_any();
            } else {
                p.error("expected a declaration kind");
            }
            if !p.eat(COMMA) {
                break;
            }
        }
        m.complete(p, ANNOTATION_TARGETS);
    }
    // `annotation Even on Field : Constraint<Int> { ... }` (24.1).
    if p.at(COLON) {
        parents(p);
    }
    // `annotation Username = [Length(3..30), Email]`, a composed one (13.6).
    if p.at(EQ) {
        p.bump(EQ);
        let m = p.start();
        p.expect(L_BRACK);
        while p.at(IDENT) {
            let a = p.start();
            path(p);
            if p.at(L_PAREN) && !p.at_line_break() {
                exprs::arg_list(p);
            }
            a.complete(p, ANNOTATION);
            if !p.eat(COMMA) {
                break;
            }
        }
        p.expect(R_BRACK);
        m.complete(p, LIST_EXPR);
    }
    if p.at(L_BRACE) {
        body(p);
    }
    ANNOTATION_DECL
}

/// `fact Loaded(path: String) on Row depends path` (13.6).
fn fact_decl(p: &mut Parser<'_>) -> SyntaxKind {
    p.bump_remap(FACT_KW);
    name(p);
    if p.at(L_PAREN) {
        header(p);
    }
    if p.at_contextual(ON_KW) {
        p.bump_remap(ON_KW);
        types::type_(p);
    }
    if p.at_contextual(DEPENDS_KW) {
        let m = p.start();
        p.bump_remap(DEPENDS_KW);
        loop {
            if p.at(IDENT) {
                name_ref(p);
            } else {
                p.error("expected the name of a field, or of a parameter that holds one");
                break;
            }
            if !p.eat(COMMA) {
                break;
            }
        }
        m.complete(p, FACT_DEPENDS);
    }
    FACT_DECL
}

fn const_decl(p: &mut Parser<'_>) -> SyntaxKind {
    p.bump(CONST_KW);
    name(p);
    if p.eat(COLON) {
        type_(p);
    }
    if p.expect(EQ) {
        expr(p);
    }
    CONST_DECL
}

/// A top-level `let pattern: Type = expr`.
fn let_decl(p: &mut Parser<'_>) -> SyntaxKind {
    if !p.eat(LET_KW) {
        p.error("a top-level binding is declared with `let`; use `var` only inside functions and types");
        p.bump(VAR_KW);
    }
    pattern(p);
    if p.eat(COLON) {
        type_(p);
    }
    if p.expect(EQ) {
        expr(p);
    }
    LET_DECL
}

/// `[lazy | weak] (let | var) name: Type = expr` in a type body.
fn body_field(p: &mut Parser<'_>) -> SyntaxKind {
    if !p.eat(LET_KW) {
        p.bump(VAR_KW);
    }
    name(p);
    if p.eat(COLON) {
        type_(p);
    }
    if p.eat(EQ) {
        expr(p);
    }
    BODY_FIELD
}

/// `get name: Type = expr`, `get String.isBlank: Bool { ... }`
fn property(p: &mut Parser<'_>, ctx: Ctx) -> SyntaxKind {
    p.bump_remap(GET_KW);
    if ctx == Ctx::Top && !receiver_and_name(p).1 {
        p.error("a top-level property extends a type: `get String.isBlank = ...`");
    }
    receiver_then_name(p);
    if p.eat(COLON) {
        type_(p);
    }
    fun_body(p);
    PROPERTY
}

/// `set name(newValue) { ... }`
fn setter(p: &mut Parser<'_>) -> SyntaxKind {
    p.bump_remap(SET_KW);
    name(p);
    if p.at(L_PAREN) {
        let m = p.start();
        p.bump(L_PAREN);
        let param = p.start();
        name(p);
        param.complete(p, PARAM);
        p.expect(R_PAREN);
        m.complete(p, PARAM_LIST);
    } else {
        p.error("expected `(` and the name of the new value");
    }
    if p.at(L_BRACE) {
        block(p);
    } else {
        p.error("expected the setter's block");
    }
    SETTER
}

/// `test "name" [for pattern in expr] { ... }` and `bench "name" { [params ->] ... }`.
fn test_decl(p: &mut Parser<'_>, kw: SyntaxKind, kind: SyntaxKind) -> SyntaxKind {
    p.bump_remap(kw);
    exprs::literal(p);
    if kind == TEST_DECL && p.at(FOR_KW) {
        p.bump(FOR_KW);
        pattern(p);
        p.expect(IN_KW);
        let outer = std::mem::replace(&mut p.no_trailing_lambda, true);
        expr(p);
        p.no_trailing_lambda = outer;
    }
    if p.at(L_BRACE) && kind == BENCH_DECL {
        exprs::bench_block(p);
    } else if p.at(L_BRACE) {
        block(p);
    } else {
        p.error("expected the test's block");
    }
    kind
}
