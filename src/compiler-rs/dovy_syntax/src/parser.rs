// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! The parser machinery: input, events, markers.
//!
//! The parser sees only significant tokens. Each one carries two facts
//! computed from the trivia around it:
//!
//! - `joint`: no trivia separates it from the next token, which is how
//!   `>` `>` becomes `>>` and `?` `.` becomes `?.`;
//! - `line_break`: a significant line break comes before it, by the rules of
//!   chapter 1.7. A break is not significant inside `()`, `[]` or `${}`,
//!   or before a token that continues the previous line.
//!
//! The grammar consults `line_break` only where a statement could end, so
//! after a binary operator, a comma or `=` the next line simply continues.
//!
//! Parsing produces a flat list of events which `build_tree` turns into a
//! rowan tree, putting the trivia back.

use std::cell::Cell;

use crate::SyntaxKind::{self, *};
use crate::lexer::Lexed;

pub(crate) struct Input<'t> {
    kinds: Vec<SyntaxKind>,
    joint: Vec<bool>,
    line_break: Vec<bool>,
    /// For each significant token, the index of its raw token.
    raw: Vec<u32>,
    /// For each significant token, the text (needed for contextual words).
    texts: Vec<&'t str>,
}

impl<'t> Input<'t> {
    pub(crate) fn new(text: &'t str, lexed: &Lexed) -> Input<'t> {
        #[derive(PartialEq)]
        enum Open {
            Paren,
            Brace,
        }
        let offsets = lexed.offsets();
        let n = lexed.tokens.len();
        let mut input = Input {
            kinds: Vec::with_capacity(n),
            joint: Vec::with_capacity(n),
            line_break: Vec::with_capacity(n),
            raw: Vec::with_capacity(n),
            texts: Vec::with_capacity(n),
        };
        let mut stack: Vec<Open> = Vec::new();
        let mut saw_newline = false;
        let mut prev_was_trivia = true;
        for (i, tok) in lexed.tokens.iter().enumerate() {
            if tok.kind.is_trivia() {
                // Line breaks inside strings are text, not trivia, so only
                // real line ends and multi-line block comments count here.
                saw_newline |= tok.kind == NEWLINE
                    || (tok.kind == COMMENT && text[offsets[i] as usize..offsets[i + 1] as usize].contains('\n'));
                prev_was_trivia = true;
                continue;
            }
            if let Some(last) = input.joint.last_mut() {
                *last = !prev_was_trivia;
            }
            let in_parens = stack.last() == Some(&Open::Paren);
            let line_break = saw_newline && !in_parens && !tok.kind.continues_previous_line();
            match tok.kind {
                L_PAREN | L_BRACK | INTERP_OPEN => stack.push(Open::Paren),
                L_BRACE => stack.push(Open::Brace),
                R_PAREN | R_BRACK | R_BRACE | INTERP_CLOSE => {
                    stack.pop();
                }
                _ => {}
            }
            input.kinds.push(tok.kind);
            input.joint.push(false);
            input.line_break.push(line_break);
            input.raw.push(i as u32);
            input.texts.push(&text[offsets[i] as usize..offsets[i + 1] as usize]);
            saw_newline = false;
            prev_was_trivia = false;
        }
        input
    }

    pub(crate) fn raw_index(&self, pos: usize) -> Option<u32> {
        self.raw.get(pos).copied()
    }

    pub(crate) fn len(&self) -> usize {
        self.raw.len()
    }
}

#[derive(Debug)]
pub(crate) enum Event {
    Start {
        kind: SyntaxKind,
        forward_parent: Option<u32>,
    },
    Finish,
    /// `n_raw` significant tokens become one token of `kind`.
    Token {
        kind: SyntaxKind,
        n_raw: u8,
    },
    Error {
        message: String,
        pos: u32,
    },
    Tombstone,
}

/// Token sets, as a 128-bit mask over the token kinds.
#[derive(Clone, Copy)]
pub(crate) struct TokenSet(u128, u128);

impl TokenSet {
    pub(crate) const fn new(kinds: &[SyntaxKind]) -> TokenSet {
        let mut lo = 0u128;
        let mut hi = 0u128;
        let mut i = 0;
        while i < kinds.len() {
            let k = kinds[i] as u16;
            if k < 128 {
                lo |= 1 << k;
            } else {
                hi |= 1 << (k - 128);
            }
            i += 1;
        }
        TokenSet(lo, hi)
    }

    pub(crate) const fn union(self, other: TokenSet) -> TokenSet {
        TokenSet(self.0 | other.0, self.1 | other.1)
    }

    pub(crate) fn contains(self, kind: SyntaxKind) -> bool {
        let k = kind as u16;
        if k < 128 {
            self.0 & (1 << k) != 0
        } else if k < 256 {
            self.1 & (1 << (k - 128)) != 0
        } else {
            false
        }
    }
}

pub(crate) struct Parser<'i> {
    input: &'i Input<'i>,
    pos: usize,
    events: Vec<Event>,
    steps: Cell<u64>,
    /// Inside the head of `if`, `while`, `for`, `match` or after `by`, a `{`
    /// starts the body, not a trailing lambda.
    pub(crate) no_trailing_lambda: bool,
    /// Parsing a compile-time argument inside `<...>`.
    pub(crate) in_type_args: bool,
    /// When parsing a function receiver type, the position of the
    /// function's name: path types stop before it.
    pub(crate) type_stop: Option<usize>,
    /// The type after `as` or `is` is parsed: a `[` after it reads an
    /// element, and does not begin its facts.
    pub(crate) tested_type: bool,
    /// How deeply the constructs being parsed nest, and whether the limit
    /// was reported (once per file).
    nesting: u32,
    too_deep: bool,
    /// Whether an operator chain past `MAX_CHAIN` was reported.
    too_long: bool,
    /// How many steps the parser may take: proportional to the input, so
    /// that a parser bug shows as a panic rather than a hang.
    max_steps: u64,
}

/// Constructs nest at most this deep: parentheses, brackets, blocks,
/// lambdas, types, patterns and prefix operators. Deeper input is
/// reported and skipped, so no later pass recurses without bound.
pub const MAX_NESTING: u32 = 256;

/// One chain of binary operators, calls, member accesses or casts has
/// at most this many links: each makes the tree a level deeper.
pub const MAX_CHAIN: u32 = 10_000;

impl<'i> Parser<'i> {
    pub(crate) fn new(input: &'i Input<'i>) -> Parser<'i> {
        let max_steps = 10_000_000 + 1_000 * input.len() as u64;
        Parser {
            input,
            pos: 0,
            events: vec![],
            steps: Cell::new(0),
            no_trailing_lambda: false,
            in_type_args: false,
            type_stop: None,
            tested_type: false,
            nesting: 0,
            too_deep: false,
            too_long: false,
            max_steps,
        }
    }

    pub(crate) fn finish(self) -> Vec<Event> {
        self.events
    }

    pub(crate) fn pos(&self) -> usize {
        self.pos
    }

    /// The kind of the token `n` ahead, after gluing compound punctuation.
    pub(crate) fn nth(&self, n: usize) -> SyntaxKind {
        let mut pos = self.pos;
        for _ in 0..n {
            pos += self.glued_at(pos).1 as usize;
        }
        self.glued_at(pos).0
    }

    /// The absolute position of the token `n` ahead.
    pub(crate) fn nth_pos(&self, n: usize) -> usize {
        let mut pos = self.pos;
        for _ in 0..n {
            pos += self.glued_at(pos).1 as usize;
        }
        pos
    }

    /// Consume only the first character token of a glued token: the `>` of
    /// `>>` closing a type argument list, the `?` of `?.` after a type.
    pub(crate) fn bump_split(&mut self, kind: SyntaxKind) {
        assert_eq!(self.raw_kind(self.pos), kind);
        self.do_bump(kind, 1);
    }

    pub(crate) fn current(&self) -> SyntaxKind {
        let steps = self.steps.get();
        assert!(steps < self.max_steps, "the parser is stuck");
        self.steps.set(steps + 1);
        self.nth(0)
    }

    pub(crate) fn at(&self, kind: SyntaxKind) -> bool {
        self.current() == kind
    }

    pub(crate) fn nth_at(&self, n: usize, kind: SyntaxKind) -> bool {
        self.nth(n) == kind
    }

    pub(crate) fn at_ts(&self, set: TokenSet) -> bool {
        set.contains(self.current())
    }

    pub(crate) fn at_end(&self) -> bool {
        self.at(EOF)
    }

    /// The raw (unglued) kind at an absolute position.
    pub(crate) fn raw_kind(&self, pos: usize) -> SyntaxKind {
        self.input.kinds.get(pos).copied().unwrap_or(EOF)
    }

    pub(crate) fn raw_text(&self, pos: usize) -> &str {
        self.input.texts.get(pos).copied().unwrap_or("")
    }

    fn joint(&self, pos: usize) -> bool {
        self.input.joint.get(pos).copied().unwrap_or(false)
    }

    /// The kind and raw length of the (possibly glued) token at `pos`.
    fn glued_at(&self, pos: usize) -> (SyntaxKind, u8) {
        let k = self.raw_kind(pos);
        let next = |n: usize| if (0..n).all(|i| self.joint(pos + i)) { self.raw_kind(pos + n) } else { EOF };
        match k {
            GT => match (next(1), next(2)) {
                (GT, EQ) => (SHR_EQ, 3),
                (GT, _) => (SHR, 2),
                (EQ, _) => (GTEQ, 2),
                _ => (GT, 1),
            },
            QUESTION => match (next(1), next(2)) {
                (QUESTION, EQ) => (QUESTION2_EQ, 3),
                (QUESTION, _) => (QUESTION2, 2),
                (DOT, _) => (QUESTION_DOT, 2),
                (L_BRACK, _) => (QUESTION_BRACK, 2),
                _ => (QUESTION, 1),
            },
            _ => (k, 1),
        }
    }

    /// The text of the current token, for contextual keywords.
    pub(crate) fn current_text(&self) -> &str {
        self.raw_text(self.pos)
    }

    pub(crate) fn nth_text(&self, n: usize) -> &str {
        let mut pos = self.pos;
        for _ in 0..n {
            pos += self.glued_at(pos).1 as usize;
        }
        self.raw_text(pos)
    }

    /// Is the current token the contextual word `kw`?
    pub(crate) fn at_contextual(&self, kw: SyntaxKind) -> bool {
        self.nth_at_contextual(0, kw)
    }

    pub(crate) fn nth_at_contextual(&self, n: usize, kw: SyntaxKind) -> bool {
        self.nth(n) == IDENT && SyntaxKind::from_contextual_keyword(self.nth_text(n)) == Some(kw)
    }

    /// Does a significant line break come before the current token?
    pub(crate) fn at_line_break(&self) -> bool {
        self.input.line_break.get(self.pos).copied().unwrap_or(true)
    }

    pub(crate) fn nth_line_break(&self, n: usize) -> bool {
        let mut pos = self.pos;
        for _ in 0..n {
            pos += self.glued_at(pos).1 as usize;
        }
        self.input.line_break.get(pos).copied().unwrap_or(true)
    }

    /// Is the raw token at `pos` the start of a new line (any break)?
    pub(crate) fn line_break_at(&self, pos: usize) -> bool {
        self.input.line_break.get(pos).copied().unwrap_or(true)
    }

    pub(crate) fn start(&mut self) -> Marker {
        let pos = self.events.len() as u32;
        self.events.push(Event::Tombstone);
        Marker::new(pos)
    }

    pub(crate) fn bump(&mut self, kind: SyntaxKind) {
        assert!(self.eat(kind), "expected {kind:?}, found {:?}", self.current());
    }

    pub(crate) fn bump_any(&mut self) {
        let (kind, n) = self.glued_at(self.pos);
        if kind == EOF {
            return;
        }
        self.do_bump(kind, n);
    }

    /// Consume the current token, giving it a new kind (contextual words).
    pub(crate) fn bump_remap(&mut self, kind: SyntaxKind) {
        let (_, n) = self.glued_at(self.pos);
        self.do_bump(kind, n);
    }

    pub(crate) fn eat(&mut self, kind: SyntaxKind) -> bool {
        let (k, n) = self.glued_at(self.pos);
        if k != kind {
            return false;
        }
        self.do_bump(kind, n);
        true
    }

    fn do_bump(&mut self, kind: SyntaxKind, n: u8) {
        self.pos += n as usize;
        self.events.push(Event::Token { kind, n_raw: n });
    }

    pub(crate) fn error(&mut self, message: impl Into<String>) {
        self.events.push(Event::Error { message: message.into(), pos: self.pos as u32 });
    }

    pub(crate) fn expect(&mut self, kind: SyntaxKind) -> bool {
        if self.eat(kind) {
            return true;
        }
        self.error(format!("expected {}", describe(kind)));
        false
    }

    /// Report an error and wrap the current token in an error node, unless
    /// it is one of `recovery` (or a closing brace), which is left for an
    /// enclosing rule.
    pub(crate) fn err_recover(&mut self, message: impl Into<String>, recovery: TokenSet) {
        if self.at_ts(recovery) || self.at(R_BRACE) || self.at_end() {
            self.error(message);
            return;
        }
        self.err_and_bump(message);
    }

    /// Enter one more level of nesting. Past `MAX_NESTING`, report it
    /// once, skip the rest of the construct and give the error node.
    pub(crate) fn nest(&mut self) -> Result<(), CompletedMarker> {
        if self.nesting < MAX_NESTING {
            self.nesting += 1;
            return Ok(());
        }
        let m = self.start();
        if !self.too_deep {
            self.too_deep = true;
            self.error(format!(
                "this is nested too deeply: more than {MAX_NESTING} levels; move the inner parts into functions or variables"
            ));
        }
        self.skip_construct();
        Err(m.complete(self, ERROR))
    }

    /// Skip the rest of a construct: up to the bracket that closes the
    /// enclosing one, or the end of the line, always one token at least
    /// so that parsing goes on.
    pub(crate) fn skip_construct(&mut self) {
        let mut balance = 0u32;
        let mut first = true;
        loop {
            let k = self.current();
            if k == EOF {
                break;
            }
            if !first && balance == 0 && (self.at_line_break() || matches!(k, R_PAREN | R_BRACK | R_BRACE)) {
                break;
            }
            match k {
                L_PAREN | L_BRACK | L_BRACE | QUESTION_BRACK => balance += 1,
                R_PAREN | R_BRACK | R_BRACE => balance = balance.saturating_sub(1),
                _ => {}
            }
            first = false;
            self.bump_any();
        }
    }

    pub(crate) fn unnest(&mut self) {
        self.nesting -= 1;
    }

    /// Whether a chain may take one more link after `links`. Past
    /// `MAX_CHAIN`, report it once: the caller puts the rest of the chain
    /// beside it in an error node.
    pub(crate) fn chain_full(&mut self, links: u32) -> bool {
        if links < MAX_CHAIN {
            return false;
        }
        if !self.too_long {
            self.too_long = true;
            self.error(format!(
                "this expression is too long: more than {MAX_CHAIN} operators or calls in a row; split it with `let`"
            ));
        }
        true
    }

    /// In a loop over items: when one turn consumed nothing since
    /// `before`, report and skip a token, so the loop always ends.
    pub(crate) fn progress(&mut self, before: usize, message: &str) {
        if self.pos == before && !self.at_end() {
            self.err_and_bump(message);
        }
    }

    pub(crate) fn err_and_bump(&mut self, message: impl Into<String>) {
        let m = self.start();
        self.error(message);
        self.bump_any();
        m.complete(self, ERROR);
    }
}

pub(crate) fn describe(kind: SyntaxKind) -> String {
    let text = match kind {
        IDENT => "a name",
        L_PAREN => "`(`",
        R_PAREN => "`)`",
        L_BRACK => "`[`",
        R_BRACK => "`]`",
        L_BRACE => "`{`",
        R_BRACE => "`}`",
        COMMA => "`,`",
        DOT => "`.`",
        COLON => "`:`",
        ARROW => "`->`",
        EQ => "`=`",
        GT => "`>`",
        LT => "`<`",
        IN_KW => "`in`",
        STR_CLOSE => "the end of the string",
        INTERP_CLOSE => "`}` to end the interpolation",
        STR_OPEN => "a string",
        EOF => "the end of the file",
        k if k.is_keyword() || k.is_contextual_keyword() => {
            return format!("`{}`", format!("{k:?}").trim_end_matches("_KW").to_lowercase());
        }
        k => return format!("{k:?}"),
    };
    text.to_string()
}

pub(crate) struct Marker {
    pos: u32,
    completed: bool,
}

impl Marker {
    fn new(pos: u32) -> Marker {
        Marker { pos, completed: false }
    }

    pub(crate) fn complete(mut self, p: &mut Parser<'_>, kind: SyntaxKind) -> CompletedMarker {
        self.completed = true;
        match &mut p.events[self.pos as usize] {
            ev @ Event::Tombstone => *ev = Event::Start { kind, forward_parent: None },
            _ => unreachable!(),
        }
        p.events.push(Event::Finish);
        CompletedMarker { pos: self.pos, kind }
    }

    pub(crate) fn abandon(mut self, p: &mut Parser<'_>) {
        self.completed = true;
        if self.pos as usize == p.events.len() - 1 {
            p.events.pop();
        }
    }
}

impl Drop for Marker {
    fn drop(&mut self) {
        if !self.completed && !std::thread::panicking() {
            panic!("a marker was neither completed nor abandoned");
        }
    }
}

#[derive(Clone, Copy)]
pub(crate) struct CompletedMarker {
    pos: u32,
    kind: SyntaxKind,
}

impl CompletedMarker {
    /// Start a new node that will contain this one.
    pub(crate) fn precede(self, p: &mut Parser<'_>) -> Marker {
        let m = p.start();
        match &mut p.events[self.pos as usize] {
            Event::Start { forward_parent, .. } => *forward_parent = Some(m.pos - self.pos),
            _ => unreachable!(),
        }
        m
    }

    pub(crate) fn kind(&self) -> SyntaxKind {
        self.kind
    }
}
