// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! The lexer: source text to a flat list of tokens, losslessly.
//!
//! Ordinary tokens are recognised by a `logos` automaton. Strings are lexed
//! by hand around it, because interpolation nests: inside `"a ${f("b")} c"`
//! the lexer goes from string text to tokens to a nested string and back.
//! The lexer keeps a stack of open brackets, interpolations and strings for
//! this, and never fails: text it cannot make sense of becomes an `ERROR`
//! token with a message, so the parser always gets a complete token list.

use logos::Logos;

use crate::SyntaxKind::{self, *};
use crate::TextRange;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Token {
    pub kind: SyntaxKind,
    pub len: u32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LexError {
    pub range: TextRange,
    pub message: String,
}

#[derive(Debug, Default)]
pub struct Lexed {
    pub tokens: Vec<Token>,
    pub errors: Vec<LexError>,
}

impl Lexed {
    /// The start offset of every token, plus the end of the text.
    pub fn offsets(&self) -> Vec<u32> {
        let mut out = Vec::with_capacity(self.tokens.len() + 1);
        let mut at = 0;
        for t in &self.tokens {
            out.push(at);
            at += t.len;
        }
        out.push(at);
        out
    }
}

/// Tokens recognised by the automaton. Strings, block comments and
/// non-ASCII identifiers are only *started* here and finished by hand.
#[derive(Logos, Debug, Clone, Copy, PartialEq, Eq)]
enum Lexeme {
    #[regex(r"[ \f\r]+")]
    Whitespace,
    #[regex(r"\r?\n")]
    Newline,
    #[token("\t")]
    Tab,
    #[regex(r"//[^\n]*", allow_greedy = true)]
    LineComment,
    #[regex(r"///[^/\n][^\n]*", priority = 10, allow_greedy = true)]
    #[token("///", priority = 10)]
    DocComment,
    #[token("/*")]
    BlockCommentStart,

    #[regex(r"[a-zA-Z_][a-zA-Z0-9_]*")]
    Ident,
    #[regex(r"[0-9][0-9_]*")]
    #[regex(r"0x[0-9a-fA-F_]+")]
    #[regex(r"0b[01_]+")]
    #[regex(r"0o[0-7_]+")]
    Int,
    #[regex(r"[0-9][0-9_]*\.[0-9][0-9_]*([eE][+-]?[0-9][0-9_]*)?")]
    #[regex(r"[0-9][0-9_]*[eE][+-]?[0-9][0-9_]*")]
    Float,
    #[regex(r"[0-9][0-9_]*(ns|us|ms|s|min|h|d)")]
    Duration,
    #[regex(r#"'([^'\\\n\r]|\\[nrt0\\"'$]|\\u\{[0-9a-fA-F]{1,6}\})'"#)]
    Char,

    #[token("\"")]
    Quote,
    #[token("\"\"\"")]
    TripleQuote,
    #[token("r\"")]
    RawQuote,
    #[token("r\"\"\"")]
    RawTripleQuote,

    #[token("(")]
    LParen,
    #[token(")")]
    RParen,
    #[token("[")]
    LBrack,
    #[token("]")]
    RBrack,
    #[token("{")]
    LBrace,
    #[token("}")]
    RBrace,
    #[token(",")]
    Comma,
    #[token(".")]
    Dot,
    #[token("..")]
    Dot2,
    #[token("..<")]
    Dot2Lt,
    #[token("...")]
    Dot3,
    #[token(":")]
    Colon,
    #[token("->")]
    Arrow,
    #[token("@")]
    At,
    #[token("?")]
    Question,
    #[token("$")]
    Dollar,
    #[token("+")]
    Plus,
    #[token("-")]
    Minus,
    #[token("*")]
    Star,
    #[token("**")]
    Star2,
    #[token("/")]
    Slash,
    #[token("%")]
    Percent,
    #[token("&")]
    Amp,
    #[token("|")]
    Pipe,
    #[token("^")]
    Caret,
    #[token("~")]
    Tilde,
    #[token("<")]
    Lt,
    #[token(">")]
    Gt,
    #[token("<=")]
    LtEq,
    #[token("<<")]
    Shl,
    #[token("=")]
    Eq,
    #[token("==")]
    Eq2,
    #[token("===")]
    Eq3,
    #[token("!=")]
    Neq,
    #[token("!==")]
    Neq2,
    #[token("+=")]
    PlusEq,
    #[token("-=")]
    MinusEq,
    #[token("*=")]
    StarEq,
    #[token("**=")]
    Star2Eq,
    #[token("/=")]
    SlashEq,
    #[token("%=")]
    PercentEq,
    #[token("@=")]
    AtEq,
    #[token("&=")]
    AmpEq,
    #[token("|=")]
    PipeEq,
    #[token("^=")]
    CaretEq,
    #[token("<<=")]
    ShlEq,
}

fn simple_kind(raw: Lexeme) -> SyntaxKind {
    match raw {
        Lexeme::Whitespace => WHITESPACE,
        Lexeme::Newline => NEWLINE,
        Lexeme::LineComment => COMMENT,
        Lexeme::DocComment => DOC_COMMENT,
        Lexeme::Int => INT_NUMBER,
        Lexeme::Float => FLOAT_NUMBER,
        Lexeme::Duration => DURATION,
        Lexeme::Char => CHAR,
        Lexeme::LParen => L_PAREN,
        Lexeme::RParen => R_PAREN,
        Lexeme::LBrack => L_BRACK,
        Lexeme::RBrack => R_BRACK,
        Lexeme::LBrace => L_BRACE,
        Lexeme::RBrace => R_BRACE,
        Lexeme::Comma => COMMA,
        Lexeme::Dot => DOT,
        Lexeme::Dot2 => DOT2,
        Lexeme::Dot2Lt => DOT2_LT,
        Lexeme::Dot3 => DOT3,
        Lexeme::Colon => COLON,
        Lexeme::Arrow => ARROW,
        Lexeme::At => AT,
        Lexeme::Question => QUESTION,
        Lexeme::Dollar => DOLLAR,
        Lexeme::Plus => PLUS,
        Lexeme::Minus => MINUS,
        Lexeme::Star => STAR,
        Lexeme::Star2 => STAR2,
        Lexeme::Slash => SLASH,
        Lexeme::Percent => PERCENT,
        Lexeme::Amp => AMP,
        Lexeme::Pipe => PIPE,
        Lexeme::Caret => CARET,
        Lexeme::Tilde => TILDE,
        Lexeme::Lt => LT,
        Lexeme::Gt => GT,
        Lexeme::LtEq => LTEQ,
        Lexeme::Shl => SHL,
        Lexeme::Eq => EQ,
        Lexeme::Eq2 => EQ2,
        Lexeme::Eq3 => EQ3,
        Lexeme::Neq => NEQ,
        Lexeme::Neq2 => NEQ2,
        Lexeme::PlusEq => PLUS_EQ,
        Lexeme::MinusEq => MINUS_EQ,
        Lexeme::StarEq => STAR_EQ,
        Lexeme::Star2Eq => STAR2_EQ,
        Lexeme::SlashEq => SLASH_EQ,
        Lexeme::PercentEq => PERCENT_EQ,
        Lexeme::AtEq => AT_EQ,
        Lexeme::AmpEq => AMP_EQ,
        Lexeme::PipeEq => PIPE_EQ,
        Lexeme::CaretEq => CARET_EQ,
        Lexeme::ShlEq => SHL_EQ,
        Lexeme::Tab
        | Lexeme::BlockCommentStart
        | Lexeme::Ident
        | Lexeme::Quote
        | Lexeme::TripleQuote
        | Lexeme::RawQuote
        | Lexeme::RawTripleQuote => unreachable!("handled by the lexer driver"),
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Frame {
    /// `(`, `[` or `{` in code.
    Bracket,
    /// `${` inside a string: code until the matching `}`.
    Interp,
    /// Inside a string literal.
    Str { triple: bool },
}

pub fn lex(text: &str) -> Lexed {
    let mut lx = Lexer { text, pos: 0, out: Lexed::default(), stack: Vec::new() };
    lx.run();
    lx.out
}

struct Lexer<'a> {
    text: &'a str,
    pos: usize,
    out: Lexed,
    stack: Vec<Frame>,
}

fn is_ident_start(c: char) -> bool {
    c == '_' || c.is_alphabetic()
}

fn is_ident_continue(c: char) -> bool {
    c == '_' || c.is_alphanumeric()
}

impl<'a> Lexer<'a> {
    fn rest(&self) -> &'a str {
        &self.text[self.pos..]
    }

    fn push(&mut self, kind: SyntaxKind, len: usize) {
        debug_assert!(len > 0 || kind == STR_TEXT);
        if len == 0 {
            return;
        }
        self.out.tokens.push(Token { kind, len: len as u32 });
        self.pos += len;
    }

    fn error(&mut self, start: usize, end: usize, message: impl Into<String>) {
        self.out.errors.push(LexError {
            range: TextRange::new((start as u32).into(), (end as u32).into()),
            message: message.into(),
        });
    }

    fn run(&mut self) {
        // `#!/usr/bin/env dovy run`, the first line of a script (chapter
        // 18.7), is a comment.
        if self.text.starts_with("#!") {
            let len = self.text.find('\n').unwrap_or(self.text.len());
            self.push(COMMENT, len);
        }
        while self.pos < self.text.len() {
            match self.stack.last() {
                Some(Frame::Str { triple }) => self.string_part(*triple),
                _ => self.code_token(),
            }
        }
        if let Some(frame) = self.stack.iter().rev().find(|f| matches!(f, Frame::Str { .. })) {
            let triple = matches!(frame, Frame::Str { triple: true });
            let at = self.text.len();
            self.error(at, at, if triple { "unterminated `\"\"\"` string" } else { "unterminated string" });
        }
    }

    fn code_token(&mut self) {
        let start = self.pos;
        let mut raw = Lexeme::lexer(self.rest());
        let Some(result) = raw.next() else { return };
        let len = raw.span().end;
        let Ok(token) = result else {
            self.unknown_char();
            return;
        };
        match token {
            Lexeme::Tab => {
                self.error(start, start + 1, "tab characters are not allowed; indent with four spaces");
                self.push(ERROR, 1);
            }
            Lexeme::BlockCommentStart => self.block_comment(),
            Lexeme::Ident => self.ident(),
            Lexeme::Quote | Lexeme::TripleQuote => {
                let triple = token == Lexeme::TripleQuote;
                self.push(STR_OPEN, len);
                self.stack.push(Frame::Str { triple });
            }
            Lexeme::RawQuote | Lexeme::RawTripleQuote => self.raw_string(token == Lexeme::RawTripleQuote, len),
            Lexeme::Int | Lexeme::Float | Lexeme::Duration => {
                self.push(simple_kind(token), len);
                self.reject_glued_suffix(start);
            }
            Lexeme::LParen | Lexeme::LBrack | Lexeme::LBrace => {
                self.stack.push(Frame::Bracket);
                self.push(simple_kind(token), len);
            }
            Lexeme::RParen | Lexeme::RBrack => {
                if self.stack.last() == Some(&Frame::Bracket) {
                    self.stack.pop();
                }
                self.push(simple_kind(token), len);
            }
            Lexeme::RBrace => match self.stack.last() {
                Some(Frame::Interp) => {
                    self.stack.pop();
                    self.push(INTERP_CLOSE, len);
                }
                Some(Frame::Bracket) => {
                    self.stack.pop();
                    self.push(R_BRACE, len);
                }
                _ => self.push(R_BRACE, len),
            },
            Lexeme::Colon if self.stack.last() == Some(&Frame::Interp) => {
                // `${price:.2}`: a colon outside any bracket of the
                // interpolation starts its format specification.
                self.push(COLON, len);
                let spec = self.rest().find(['}', '"', '\n']).unwrap_or(self.rest().len());
                // `${x:}` and an unfinished `${x:` have no specification.
                if spec > 0 {
                    self.push(FORMAT_SPEC, spec);
                }
            }
            other => self.push(simple_kind(other), len),
        }
    }

    /// `5sec` or `0x1g`: a number glued to letters is one bad token.
    fn reject_glued_suffix(&mut self, start: usize) {
        let extra: usize = self.rest().chars().take_while(|c| is_ident_continue(*c)).map(char::len_utf8).sum();
        if extra > 0 {
            self.out.tokens.pop();
            self.pos = start;
            let len = self.text[start..]
                .chars()
                .take_while(|c| c.is_alphanumeric() || *c == '_')
                .map(char::len_utf8)
                .sum::<usize>();
            let len = len.max(extra);
            self.error(start, start + len, "invalid number literal");
            self.push(ERROR, len);
        }
    }

    fn ident(&mut self) {
        let len: usize = self.rest().chars().take_while(|c| is_ident_continue(*c)).map(char::len_utf8).sum();
        let kind = SyntaxKind::from_keyword(&self.rest()[..len]).unwrap_or(IDENT);
        self.push(kind, len);
    }

    fn unknown_char(&mut self) {
        let c = self.rest().chars().next().unwrap();
        if is_ident_start(c) {
            return self.ident();
        }
        let start = self.pos;
        let message = match c {
            '!' => "there is no `!` operator; write `not`".to_string(),
            ';' => "statements end at the end of the line; remove the `;`".to_string(),
            '`' => "backquotes are not used in Dovy".to_string(),
            '\'' => "invalid character literal".to_string(),
            _ => format!("unexpected character `{}`", c.escape_debug()),
        };
        let len = if c == '\'' {
            // Swallow the whole bad literal when it closes on this line.
            let rest = &self.rest()[1..];
            rest.find(['\'', '\n']).filter(|i| rest.as_bytes()[*i] == b'\'').map_or(1, |i| i + 2)
        } else {
            c.len_utf8()
        };
        self.error(start, start + len, message);
        self.push(ERROR, len);
    }

    fn block_comment(&mut self) {
        let start = self.pos;
        let bytes = self.text.as_bytes();
        let mut i = start + 2;
        let mut depth = 1;
        while i < bytes.len() && depth > 0 {
            if bytes[i..].starts_with(b"/*") {
                depth += 1;
                i += 2;
            } else if bytes[i..].starts_with(b"*/") {
                depth -= 1;
                i += 2;
            } else {
                i += 1;
            }
        }
        if depth > 0 {
            self.error(start, start + 2, "unterminated block comment");
        }
        self.push(COMMENT, i - start);
    }

    fn raw_string(&mut self, triple: bool, open_len: usize) {
        let start = self.pos;
        let body = &self.text[start + open_len..];
        let close = if triple { "\"\"\"" } else { "\"" };
        let end =
            if triple { body.find(close) } else { body.find(['"', '\n']).filter(|i| body.as_bytes()[*i] == b'"') };
        let len = match end {
            Some(i) => open_len + i + close.len(),
            None => {
                let len = if triple { body.len() } else { body.find('\n').unwrap_or(body.len()) };
                self.error(start, start + open_len, "unterminated raw string");
                open_len + len
            }
        };
        self.push(RAW_STRING, len);
    }

    /// Lex string text up to the next interpolation or the closing quote.
    fn string_part(&mut self, triple: bool) {
        let start = self.pos;
        let bytes = self.text.as_bytes();
        let mut i = start;
        while i < bytes.len() {
            match bytes[i] {
                b'"' => {
                    if !triple {
                        self.push(STR_TEXT, i - start);
                        self.push(STR_CLOSE, 1);
                        self.stack.pop();
                        return;
                    }
                    let run = bytes[i..].iter().take_while(|b| **b == b'"').count();
                    if run >= 3 {
                        // `""""`: quotes before the last three are text.
                        let text_end = i + run - 3;
                        self.push(STR_TEXT, text_end - start);
                        self.push(STR_CLOSE, 3);
                        self.stack.pop();
                        return;
                    }
                    i += run;
                }
                b'\\' => i = self.escape(i),
                b'$' => {
                    let next = self.text[i + 1..].chars().next();
                    match next {
                        Some('{') => {
                            self.push(STR_TEXT, i - start);
                            self.push(INTERP_OPEN, 2);
                            self.stack.push(Frame::Interp);
                            return;
                        }
                        Some(c) if is_ident_start(c) => {
                            self.push(STR_TEXT, i - start);
                            self.push(STR_DOLLAR, 1);
                            let len: usize =
                                self.rest().chars().take_while(|c| is_ident_continue(*c)).map(char::len_utf8).sum();
                            // `$self` and other keywords are still names here.
                            self.push(IDENT, len);
                            return;
                        }
                        _ => {
                            self.error(i, i + 1, "a `$` that does not start an interpolation must be written `\\$`");
                            i += 1;
                        }
                    }
                }
                b'\n' if !triple => {
                    self.error(
                        start.saturating_sub(1).max(start),
                        i,
                        "unterminated string; use `\"\"\"` for text over several lines",
                    );
                    self.push(STR_TEXT, i - start);
                    self.stack.pop();
                    return;
                }
                _ => i += 1,
            }
        }
        self.push(STR_TEXT, i - start);
        self.pos = i;
    }

    /// Check the escape at `i` (a backslash) and return the offset after it.
    fn escape(&mut self, i: usize) -> usize {
        let rest = &self.text[i + 1..];
        match rest.chars().next() {
            Some('n' | 'r' | 't' | '\\' | '"' | '\'' | '$' | '0') => i + 2,
            Some('u') => {
                let digits = rest[1..].strip_prefix('{').map(|r| {
                    let n = r.chars().take_while(|c| c.is_ascii_hexdigit()).count();
                    (n, r[n..].starts_with('}'))
                });
                match digits {
                    Some((n @ 1..=6, true)) => {
                        let hex = &rest[2..2 + n];
                        let ok = u32::from_str_radix(hex, 16).ok().and_then(char::from_u32).is_some();
                        if !ok {
                            self.error(i, i + 4 + n, "not a Unicode scalar value");
                        }
                        i + 4 + n
                    }
                    _ => {
                        self.error(i, i + 2, "a Unicode escape is written `\\u{1F600}`, with 1 to 6 hex digits");
                        i + 2
                    }
                }
            }
            Some(c) => {
                self.error(i, i + 1 + c.len_utf8(), format!("unknown escape `\\{c}`"));
                i + 1 + c.len_utf8()
            }
            None => i + 1,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kinds(text: &str) -> Vec<(SyntaxKind, String)> {
        let lexed = lex(text);
        assert!(lexed.errors.is_empty(), "{:?}", lexed.errors);
        let offs = lexed.offsets();
        lexed
            .tokens
            .iter()
            .enumerate()
            .filter(|(_, t)| t.kind != WHITESPACE)
            .map(|(i, t)| (t.kind, text[offs[i] as usize..offs[i + 1] as usize].to_string()))
            .collect()
    }

    #[test]
    fn numbers_and_durations() {
        let k = kinds("42 1_000 0xFF_FF 0b1010 0o755 3.14 1e9 6.022e23 250ms 2min 1..10 pair.0");
        let got: Vec<_> = k.iter().map(|(k, _)| *k).collect();
        assert_eq!(
            got,
            [
                INT_NUMBER,
                INT_NUMBER,
                INT_NUMBER,
                INT_NUMBER,
                INT_NUMBER,
                FLOAT_NUMBER,
                FLOAT_NUMBER,
                FLOAT_NUMBER,
                DURATION,
                DURATION,
                INT_NUMBER,
                DOT2,
                INT_NUMBER,
                IDENT,
                DOT,
                INT_NUMBER
            ]
        );
    }

    #[test]
    fn interpolation() {
        let k = kinds(r#""Hi $name, ${items.count:>4} and ${f("x")}""#);
        let got: Vec<_> = k.iter().map(|(k, s)| format!("{k:?} {s}")).collect();
        assert_eq!(
            got,
            [
                "STR_OPEN \"",
                "STR_TEXT Hi ",
                "STR_DOLLAR $",
                "IDENT name",
                "STR_TEXT , ",
                "INTERP_OPEN ${",
                "IDENT items",
                "DOT .",
                "IDENT count",
                "COLON :",
                "FORMAT_SPEC >4",
                "INTERP_CLOSE }",
                "STR_TEXT  and ",
                "INTERP_OPEN ${",
                "IDENT f",
                "L_PAREN (",
                "STR_OPEN \"",
                "STR_TEXT x",
                "STR_CLOSE \"",
                "R_PAREN )",
                "INTERP_CLOSE }",
                "STR_CLOSE \""
            ]
        );
    }

    #[test]
    fn lambda_inside_interpolation() {
        let k = kinds(r#""${xs.map { it * 2 }}""#);
        assert!(k.iter().any(|(k, _)| *k == R_BRACE));
        assert_eq!(k.last().unwrap().0, STR_CLOSE);
    }

    #[test]
    fn comments_nest() {
        let k = kinds("a /* x /* y */ z */ b // c\n/// doc\n");
        let got: Vec<_> = k.iter().map(|(k, _)| *k).collect();
        assert_eq!(got, [IDENT, COMMENT, IDENT, COMMENT, NEWLINE, DOC_COMMENT, NEWLINE]);
    }

    #[test]
    fn unicode_identifiers_and_keywords() {
        let k = kinds("let θ = α * Δt");
        let got: Vec<_> = k.iter().map(|(k, _)| *k).collect();
        assert_eq!(got, [LET_KW, IDENT, EQ, IDENT, STAR, IDENT]);
    }

    #[test]
    fn errors_are_tokens() {
        let lexed = lex("a\tb ! 5sec \"open\n");
        let kinds: Vec<_> = lexed.tokens.iter().map(|t| t.kind).collect();
        assert!(kinds.contains(&ERROR));
        assert_eq!(lexed.errors.len(), 4, "{:?}", lexed.errors);
        assert_eq!(lexed.tokens.iter().map(|t| t.len).sum::<u32>(), 17);
    }

    #[test]
    fn triple_and_raw_strings() {
        let k = kinds("\"\"\"\n  a \"q\" $x\n  \"\"\" r\"C:\\t$f\" r\"\"\"x\"\"\"");
        let got: Vec<_> = k.iter().map(|(k, _)| *k).collect();
        assert_eq!(got, [STR_OPEN, STR_TEXT, STR_DOLLAR, IDENT, STR_TEXT, STR_CLOSE, RAW_STRING, RAW_STRING]);
    }
}
