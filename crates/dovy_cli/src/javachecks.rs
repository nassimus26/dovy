// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! `dovy migrate checks` (chapters 16.5 and 19.13): the checks of a Java test
//! class, in JUnit, AssertJ, Hamcrest or Truth, written in Dovy call for call.
//! Each test method becomes a `test` block. Its variables, calls, `if` and
//! `for` over a collection are written in Dovy too; its other statements stay as
//! comments, with their lines, for the model or the person who translates
//! them. What a check becomes is said by a table, `java_checks.txt`; what has
//! no form in Dovy is left as a comment too, and counted.
//!
//! `javachecks.dovy` of `compiler/src` is the same in Dovy.

use std::fmt::Write;

const RULES: &str = include_str!("java_checks.txt");

/// The unchecked exceptions of Java's own library, which in Dovy are failures
/// rather than errors of a type.
const EXCEPTIONS: [&str; 16] = [
    "Throwable",
    "Exception",
    "RuntimeException",
    "Error",
    "AssertionError",
    "IllegalArgumentException",
    "IllegalStateException",
    "IndexOutOfBoundsException",
    "ArrayIndexOutOfBoundsException",
    "StringIndexOutOfBoundsException",
    "NullPointerException",
    "ArithmeticException",
    "ClassCastException",
    "NumberFormatException",
    "UnsupportedOperationException",
    "NoSuchElementException",
];

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Word,
    Number,
    Text,
    Block,
    Char,
    Mark,
}

#[derive(Clone, Copy)]
struct Token<'a> {
    kind: Kind,
    text: &'a str,
    /// Where it is in the source, in bytes, and its line.
    at: usize,
    line: usize,
    /// Whether a space or a line break stands before it.
    apart: bool,
}

/// The marks of more than one character that a check can hold.
const MARKS: [&str; 16] =
    ["->", "::", "&&", "||", "==", "!=", "<=", ">=", "++", "--", "+=", "-=", "*=", "/=", "...", "%="];

fn tokens(source: &str) -> Vec<Token<'_>> {
    let b = source.as_bytes();
    let word = |c: u8| c.is_ascii_alphanumeric() || c == b'_' || c == b'$' || c >= 128;
    let mut out = Vec::new();
    let (mut i, mut line, mut apart) = (0, 1, false);
    while i < b.len() {
        let c = b[i];
        let rest = &source[i..];
        let mut end = i + 1;
        if c.is_ascii_whitespace() {
            line += usize::from(c == b'\n');
            apart = true;
            i += 1;
            continue;
        }
        if rest.starts_with("//") || rest.starts_with("/*") {
            let stop = if b[i + 1] == b'/' { "\n" } else { "*/" };
            let len = rest[2..].find(stop).map_or(rest.len(), |n| n + 2 + if stop == "\n" { 0 } else { 2 });
            line += rest[..len].matches('\n').count();
            apart = true;
            i += len;
            continue;
        }
        let kind = if let Some(block) = rest.strip_prefix("\"\"\"") {
            end = block.find("\"\"\"").map_or(b.len(), |n| i + n + 6);
            Kind::Block
        } else if c == b'"' || c == b'\'' {
            while end < b.len() && b[end] != c {
                end += if b[end] == b'\\' { 2 } else { 1 };
            }
            end = (end + 1).min(b.len());
            if c == b'"' { Kind::Text } else { Kind::Char }
        } else if c.is_ascii_digit() || (c == b'.' && b.get(i + 1).is_some_and(u8::is_ascii_digit)) {
            // `1.5`, and the sign of `1e-3`.
            let more = |at: usize| match b[at] {
                b'.' => b.get(at + 1).is_some_and(u8::is_ascii_digit),
                b'-' | b'+' => matches!(b[at - 1], b'e' | b'E') && !rest.starts_with("0x"),
                c => word(c),
            };
            while end < b.len() && more(end) {
                end += 1;
            }
            Kind::Number
        } else if word(c) {
            while end < b.len() && word(b[end]) {
                end += 1;
            }
            Kind::Word
        } else {
            end = i + MARKS.iter().find(|m| rest.starts_with(**m)).map_or(1, |m| m.len());
            Kind::Mark
        };
        out.push(Token { kind, text: &source[i..end], at: i, line, apart });
        line += source[i..end].matches('\n').count();
        apart = false;
        i = end;
    }
    out
}

/// The place after the bracket that closes the one at `at`.
fn closed(t: &[Token<'_>], at: usize) -> usize {
    let mut depth = 0;
    for (i, x) in t.iter().enumerate().skip(at) {
        if x.kind == Kind::Mark {
            match x.text {
                "(" | "[" | "{" => depth += 1,
                ")" | "]" | "}" => depth -= 1,
                _ => {}
            }
        }
        if depth == 0 {
            return i + 1;
        }
    }
    t.len()
}

/// The place after the `>` that closes the `<` at `at`, or `at` when it is not
/// a list of types.
fn types_end(t: &[Token<'_>], at: usize) -> usize {
    if t.get(at).is_none_or(|x| x.text != "<") {
        return at;
    }
    let mut depth = 0;
    for (i, x) in t.iter().enumerate().skip(at) {
        match x.text {
            "<" => depth += 1,
            ">" => depth -= 1,
            "," | "." | "?" | "[" | "]" | "&" => {}
            _ if x.kind == Kind::Word => {}
            _ => return at,
        }
        if depth == 0 {
            return i + 1;
        }
    }
    at
}

/// The parts of `t` between the marks `by` outside any bracket.
fn split<'a, 'b>(t: &'b [Token<'a>], by: &str) -> Vec<&'b [Token<'a>]> {
    let mut out = Vec::new();
    let (mut i, mut start) = (0, 0);
    while i < t.len() {
        if t[i].kind == Kind::Mark && matches!(t[i].text, "(" | "[" | "{") {
            i = closed(t, i);
            continue;
        }
        // `new Box<A, B>()`: the comma is not between two arguments.
        if t[i].text == "<" && i > 0 && t[i - 1].kind == Kind::Word {
            let end = types_end(t, i);
            if end > i {
                i = end;
                continue;
            }
        }
        if t[i].kind == Kind::Mark && t[i].text == by {
            out.push(&t[start..i]);
            start = i + 1;
        }
        i += 1;
    }
    if start < t.len() || !out.is_empty() {
        out.push(&t[start..]);
    }
    out
}

/// Where `mark` is in `t` outside any bracket.
fn find(t: &[Token<'_>], mark: &str) -> Option<usize> {
    let mut i = 0;
    while i < t.len() {
        if t[i].kind == Kind::Mark && t[i].text == mark {
            return Some(i);
        }
        i = if t[i].kind == Kind::Mark && matches!(t[i].text, "(" | "[" | "{") { closed(t, i) } else { i + 1 };
    }
    None
}

fn is(t: &[Token<'_>], at: usize, text: &str) -> bool {
    t.get(at).is_some_and(|x| x.text == text)
}

/// The text of a string literal of Java as Dovy writes it.
fn string(text: &str) -> Result<String, String> {
    let mut out = String::new();
    let mut chars = text.chars();
    while let Some(c) = chars.next() {
        match c {
            '$' => out.push_str("\\$"),
            '\\' => match chars.next() {
                Some('\'') => out.push('\''),
                Some('u') => {
                    let hex: String = chars.by_ref().take(4).collect();
                    write!(out, "\\u{{{hex}}}").unwrap();
                }
                Some(e @ ('n' | 't' | 'r' | '\\' | '"')) => out.extend(['\\', e]),
                Some('0') => out.push_str("\\u{0}"),
                Some(e) => return Err(format!("the escape `\\{e}`")),
                None => {}
            },
            c => out.push(c),
        }
    }
    Ok(out)
}

/// `getTotal` as the property it reads, `total`.
fn property(name: &str) -> Option<String> {
    let rest = name.strip_prefix("get")?;
    let first = rest.chars().next().filter(char::is_ascii_uppercase)?;
    Some(format!("{}{}", first.to_ascii_lowercase(), &rest[1..]))
}

/// A call: its name, and its arguments.
type Call<'a, 'b> = (&'a str, Vec<&'b [Token<'a>]>);

struct Checks {
    truth: bool,
    junit4: bool,
    /// The name under which the test gathers checks: `softly.assertThat`.
    soft: Option<String>,
    translated: usize,
    left: usize,
    others: usize,
}

type Translated = Result<String, String>;

impl Checks {
    /// An expression of Java in Dovy, or what in it has no plain form.
    fn expr(&mut self, t: &[Token<'_>]) -> Translated {
        if let Some(arrow) = find(t, "->") {
            let (params, body) = self.function(t, arrow)?;
            let head = if params.is_empty() { String::new() } else { format!(" {params} ->") };
            return Ok(match body.contains('\n') {
                true => format!("{{{head}\n{}}}", indented(&body)),
                false => format!("{{{head}{}{body} }}", if body.is_empty() { "" } else { " " }),
            });
        }
        if let Some(at) = find(t, "?") {
            let colon = find(&t[at..], ":").ok_or("a `?`")? + at;
            let (a, b, c) = (self.expr(&t[..at])?, self.expr(&t[at + 1..colon])?, self.expr(&t[colon + 1..])?);
            return Ok(format!("if {a} then {b} else {c}"));
        }
        if let Some(at) = find(t, "::") {
            return Ok(format!("{{ {} }}", self.reference(&t[..at], &t[at + 1..])?));
        }
        let mut out = String::new();
        let mut i = 0;
        while i < t.len() {
            let x = &t[i];
            if x.apart && !out.is_empty() && !out.ends_with(['(', '[', ' ']) {
                out.push(' ');
            }
            let after_dot = i > 0 && t[i - 1].text == ".";
            match x.kind {
                Kind::Number => {
                    let hex = x.text.starts_with("0x") || x.text.starts_with("0b");
                    let ends: &[char] = if hex { &['L', 'l'] } else { &['L', 'l', 'f', 'F', 'd', 'D'] };
                    let n = x.text.trim_end_matches(ends);
                    let real = !hex && n.len() < x.text.len() && !x.text.ends_with(['L', 'l']);
                    out.push_str(n);
                    if real && !n.contains(['.', 'e']) {
                        out.push_str(".0");
                    }
                }
                Kind::Text | Kind::Block => {
                    let q = if x.kind == Kind::Text { 1 } else { 3 };
                    let quote = &x.text[..q];
                    write!(out, "{quote}{}{quote}", string(&x.text[q..x.text.len() - q])?).unwrap();
                }
                Kind::Char => out.push_str(x.text),
                Kind::Word if x.text == "new" => {
                    i = self.made(t, i, &mut out)?;
                    continue;
                }
                Kind::Word if x.text == "instanceof" => out.push_str("is"),
                Kind::Word if x.text == "this" && is(t, i + 1, ".") => {
                    i += 2;
                    continue;
                }
                Kind::Word if !after_dot && is(t, i + 1, "(") => {
                    let end = closed(t, i + 1);
                    let args = split(&t[i + 2..end - 1], ",");
                    match x.text {
                        "tuple" => write!(out, "({})", self.list(&args)?).unwrap(),
                        "asList" => write!(out, "[{}]", self.list(&args)?).unwrap(),
                        _ => write!(out, "{}({})", x.text, self.list(&args)?).unwrap(),
                    }
                    i = end;
                    continue;
                }
                Kind::Word if !after_dot && is(t, i + 1, ".") && is(t, i + 3, "(") => {
                    let end = closed(t, i + 3);
                    let args = split(&t[i + 4..end - 1], ",");
                    if let Some(known) = self.known(x.text, t[i + 2].text, &args)? {
                        out.push_str(&known);
                        i = end;
                        continue;
                    }
                    out.push_str(x.text);
                }
                Kind::Word if after_dot && is(t, i + 1, "(") => {
                    let end = closed(t, i + 1);
                    let args = split(&t[i + 2..end - 1], ",");
                    match (x.text, args.len()) {
                        ("size", 0) => out.push_str("count"),
                        ("length", 0) => out.push_str("charCount()"),
                        (name, 0) if property(name).is_some() => out.push_str(&property(name).unwrap_or_default()),
                        (name, _) => write!(out, "{name}({})", self.list(&args)?).unwrap(),
                    }
                    i = end;
                    continue;
                }
                Kind::Word if x.text == "class" && after_dot => {
                    out.pop();
                }
                Kind::Word => out.push_str(x.text),
                Kind::Mark => match x.text {
                    "&&" => out.push_str("and"),
                    "||" => out.push_str("or"),
                    "!" => out.push_str("not "),
                    "(" => {
                        let end = closed(t, i);
                        let inner = &t[i + 1..end - 1];
                        // `(int) x`: a type in parentheses before a value.
                        let named = inner.iter().all(|w| w.kind == Kind::Word || matches!(w.text, "." | "<" | ">"));
                        let value = t.get(end).is_some_and(|n| n.kind != Kind::Mark || n.text == "(")
                            && !is(t, end, "instanceof");
                        if named && value {
                            return Err("a cast".into());
                        }
                        write!(out, "({})", self.expr(inner)?).unwrap();
                        i = end;
                        continue;
                    }
                    "[" => {
                        let end = closed(t, i);
                        write!(out, "[{}]", self.expr(&t[i + 1..end - 1])?).unwrap();
                        i = end;
                        continue;
                    }
                    "." | "+" | "-" | "*" | "/" | "%" | "<" | ">" | "<=" | ">=" | "==" | "!=" | "," => {
                        out.push_str(x.text)
                    }
                    other => return Err(format!("`{other}`")),
                },
            }
            i += 1;
        }
        Ok(out)
    }

    fn list(&mut self, args: &[&[Token<'_>]]) -> Translated {
        Ok(args.iter().map(|a| self.expr(a)).collect::<Result<Vec<_>, _>>()?.join(", "))
    }

    /// `new X(...)` at `i`: the place after it.
    fn made(&mut self, t: &[Token<'_>], i: usize, out: &mut String) -> Result<usize, String> {
        let mut at = i + 1;
        while at < t.len() && (t[at].kind == Kind::Word || t[at].text == ".") {
            at += 1;
        }
        let name: String = t[i + 1..at].iter().map(|x| x.text).collect();
        at = types_end(t, at);
        if is(t, at, "[") {
            let mut open = at;
            while is(t, open, "[") {
                open = closed(t, open);
            }
            if !is(t, open, "{") {
                return Err("an array made by its length".into());
            }
            let end = closed(t, open);
            write!(out, "[{}]", self.list(&split(&t[open + 1..end - 1], ","))?).unwrap();
            return Ok(end);
        }
        let end = closed(t, at);
        if is(t, end, "{") {
            return Err("an anonymous class".into());
        }
        let args = self.list(&split(&t[at + 1..end - 1], ","))?;
        match (name.as_str(), args.is_empty()) {
            ("ArrayList" | "LinkedList", true) => out.push_str("[]"),
            ("HashMap" | "LinkedHashMap" | "TreeMap", true) => out.push_str("[:]"),
            ("HashSet" | "LinkedHashSet" | "TreeSet", true) => out.push_str("Set()"),
            _ => write!(out, "{name}({args})").unwrap(),
        }
        Ok(end)
    }

    /// The static methods of Java's library that a check's values are made with.
    fn known(&mut self, class: &str, name: &str, args: &[&[Token<'_>]]) -> Result<Option<String>, String> {
        let unit = match name {
            "ofNanos" => "ns",
            "ofMillis" => "ms",
            "ofSeconds" => "s",
            "ofMinutes" => "min",
            "ofHours" => "h",
            _ => "",
        };
        Ok(Some(match (class, name) {
            ("List", "of") | ("Arrays", "asList") | ("Collections", "emptyList" | "singletonList") => {
                format!("[{}]", self.list(args)?)
            }
            ("Set", "of") | ("Collections", "emptySet") => match args {
                [] => "Set()".into(),
                _ => format!("Set([{}])", self.list(args)?),
            },
            ("Map", "of") | ("Collections", "emptyMap") => match args {
                [] => "[:]".into(),
                _ => {
                    let mut pairs = Vec::new();
                    for p in args.chunks(2) {
                        let value = p.get(1).ok_or("a `Map.of` with a key alone")?;
                        pairs.push(format!("{}: {}", self.expr(p[0])?, self.expr(value)?));
                    }
                    format!("[{}]", pairs.join(", "))
                }
            },
            ("Optional", "of" | "ofNullable") => self.list(args)?,
            ("Optional", "empty") => "null".into(),
            ("Pattern", "compile") if args.len() == 1 => format!("Regex({})", self.list(args)?),
            ("Tuple", "tuple") => format!("({})", self.list(args)?),
            ("Duration", _) if !unit.is_empty() => match args {
                [[n]] if n.kind == Kind::Number => format!("{}{unit}", n.text.trim_end_matches(['L', 'l'])),
                _ => return Err(format!("`Duration.{name}` of a value")),
            },
            _ => return Ok(None),
        }))
    }

    /// The parameters and the body of the function whose arrow is at `arrow`.
    fn function(&mut self, t: &[Token<'_>], arrow: usize) -> Result<(String, String), String> {
        let mut params = &t[..arrow];
        if is(params, 0, "(") {
            params = &params[1..params.len() - 1];
        }
        let names: Vec<&str> = split(params, ",").iter().filter_map(|p| p.last()).map(|w| w.text).collect();
        let body = &t[arrow + 1..];
        let body = if is(body, 0, "{") { self.block(&body[1..body.len() - 1])?.join("\n") } else { self.value(body)? };
        Ok((names.join(", "), body))
    }

    /// `X::name`, as what it does to `it`.
    fn reference(&mut self, of: &[Token<'_>], name: &[Token<'_>]) -> Translated {
        let [name] = name else { return Err("`::`".into()) };
        let class = of.last().filter(|x| x.text.starts_with(|c: char| c.is_ascii_uppercase()));
        match (class, name.text) {
            (Some(c), "new") => Ok(format!("{}(it)", c.text)),
            (Some(_), n) => Ok(format!("it.{}", property(n).unwrap_or_else(|| n.to_string()))),
            (None, n) => Ok(format!("{}.{n}(it)", self.expr(of)?)),
        }
    }

    /// What a function of one value gives of `it`.
    fn body(&mut self, t: &[Token<'_>]) -> Translated {
        if let [name] = t
            && name.kind == Kind::Text
        {
            return Ok(format!("it.{}", &name.text[1..name.text.len() - 1]));
        }
        if let Some(at) = find(t, "::") {
            return self.reference(&t[..at], &t[at + 1..]);
        }
        let arrow = find(t, "->").ok_or("a function kept in a variable")?;
        let (param, body) = self.function(t, arrow)?;
        // The parameter is `it` there.
        let mut out = String::new();
        let mut word = String::new();
        let mut quoted = false;
        for c in body.chars().chain([' ']) {
            if c.is_alphanumeric() || c == '_' {
                word.push(c);
                continue;
            }
            out.push_str(if word == param && !quoted && !out.ends_with('.') { "it" } else { &word });
            word.clear();
            quoted ^= c == '"';
            out.push(c);
        }
        out.pop();
        Ok(out)
    }

    /// An expression, or a check, as the body of a function.
    fn value(&mut self, t: &[Token<'_>]) -> Translated {
        match self.check(t) {
            Some(done) => done,
            None => self.expr(t),
        }
    }

    /// The statements of a block, which must all have a form in Dovy.
    fn block(&mut self, t: &[Token<'_>]) -> Result<Vec<String>, String> {
        let mut out = Vec::new();
        for s in split(t, ";") {
            if s.is_empty() {
                continue;
            }
            if matches!(s[0].text, "if" | "for" | "while" | "try" | "switch" | "do" | "throw" | "synchronized") {
                return Err(format!("`{}` inside a function", s[0].text));
            }
            let s = if s[0].text == "return" { &s[1..] } else { s };
            if declared(s).is_some() {
                return Err("a variable inside a function".into());
            }
            out.push(self.value(s)?);
        }
        Ok(out)
    }

    /// The head of a block: `for (T x : xs)` as `for x in xs`, `if (a)` as
    /// `if a`, and what follows one, `else`.
    fn head(&mut self, t: &[Token<'_>], after_if: bool) -> Option<String> {
        if after_if && is(t, 0, "else") {
            return if t.len() == 1 {
                Some("else".into())
            } else {
                Some(format!("else {}", self.head(&t[1..], false)?))
            };
        }
        if t.len() < 4 || !is(t, 1, "(") || closed(t, 1) != t.len() {
            return None;
        }
        let inside = &t[2..t.len() - 1];
        match t[0].text {
            "if" => Some(format!("if {}", self.expr(inside).ok()?)),
            "for" => {
                let colon = find(inside, ":").filter(|c| *c >= 2)?;
                Some(format!("for {} in {}", inside[colon - 1].text, self.expr(&inside[colon + 1..]).ok()?))
            }
            _ => None,
        }
    }

    /// Another statement that is the same in Dovy: a variable, or a call.
    /// `rest` is what follows it, where the variable may be given a value.
    fn plain(&mut self, t: &[Token<'_>], rest: &[Token<'_>]) -> Option<String> {
        if let Some((name, value)) = declared(t) {
            const GIVEN: [&str; 7] = ["=", "+=", "-=", "*=", "/=", "++", "--"];
            let given = rest.windows(2).any(|w| w[0].text == name && GIVEN.contains(&w[1].text));
            return Some(format!("{} {name} = {}", if given { "var" } else { "let" }, self.expr(value).ok()?));
        }
        const HEADS: [&str; 7] = ["if", "for", "while", "switch", "synchronized", "return", "throw"];
        let call = t.len() > 2
            && t[0].kind == Kind::Word
            && !HEADS.contains(&t[0].text)
            && t[t.len() - 1].text == ")"
            && find(t, "=").is_none();
        if !call || t[1].kind == Kind::Word {
            return None;
        }
        self.expr(t).ok()
    }

    /// The statement `t` when it is a check: its form in Dovy, or why it has
    /// none; `None` for any other statement.
    fn check(&mut self, t: &[Token<'_>]) -> Option<Translated> {
        if let Some((name, value)) = declared(t) {
            let calls = calls(self.unqualified(value))?;
            let known = calls.len() == 1 && rules().any(|r| r.state == "let" && r.name == calls[0].0);
            return known.then(|| Ok(format!("let {name} = {}", self.rule("let", &calls)?.0)));
        }
        let calls = calls(self.unqualified(t))?;
        if !rules().any(|r| r.state == "start" && r.name.split('+').next() == Some(calls[0].0)) {
            return None;
        }
        Some(self.chain(&calls))
    }

    /// Without the class or the variable a check is called on.
    fn unqualified<'a, 'b>(&self, t: &'b [Token<'a>]) -> &'b [Token<'a>] {
        const CLASSES: [&str; 8] = [
            "Assertions",
            "Assert",
            "MatcherAssert",
            "Truth",
            "SoftAssertions",
            "BDDAssertions",
            "AssertionsForClassTypes",
            "AssertionsForInterfaceTypes",
        ];
        let on = t.first().is_some_and(|x| CLASSES.contains(&x.text) || self.soft.as_deref() == Some(x.text));
        if on && is(t, 1, ".") { &t[2..] } else { t }
    }

    fn chain(&mut self, calls: &[Call<'_, '_>]) -> Translated {
        let mut out = String::new();
        let mut state = "start".to_string();
        let mut i = 0;
        while i < calls.len() {
            let (text, used, next) = self.rule_at(&state, &calls[i..])?;
            out.push_str(&text);
            i += used;
            if !next.is_empty() {
                state = next.to_string();
            } else if state == "start" && i < calls.len() {
                return Err(format!("`{}`", calls[i].0));
            }
        }
        Ok(out)
    }

    fn rule(&mut self, state: &str, calls: &[Call<'_, '_>]) -> Result<(String, usize), String> {
        self.rule_at(state, calls).map(|(text, used, _)| (text, used))
    }

    /// The first call of `calls`, or its first two, in the form its rule gives:
    /// the text, how many calls it took, and the state after it.
    fn rule_at(&mut self, state: &str, calls: &[Call<'_, '_>]) -> Result<(String, usize, &'static str), String> {
        for r in rules() {
            let here = r.state == state
                || (r.state == "junit4" && state == "start" && self.junit4)
                || (r.state == "truth" && state == "value" && self.truth);
            let names: Vec<&str> = r.name.split('+').collect();
            if !here || calls.len() < names.len() || names.iter().zip(calls).any(|(n, c)| *n != c.0) {
                continue;
            }
            let args: Vec<&[Token<'_>]> = calls[..names.len()].iter().flat_map(|c| c.1.iter().copied()).collect();
            let fits = r.count == "*" || r.count.parse() == Ok(args.len());
            if !fits || !r.kinds.chars().zip(&args).all(|(k, a)| of_kind(k, a)) {
                continue;
            }
            if r.template == "!" {
                break;
            }
            let text = match r.template {
                "=" => format!(".{}({})", calls[0].0, self.list(&args)?),
                template => self.filled(template, &args)?,
            };
            return Ok((text, names.len(), r.next));
        }
        Err(format!("`{}`", calls[0].0))
    }

    /// `template` with its arguments.
    fn filled(&mut self, template: &str, args: &[&[Token<'_>]]) -> Translated {
        let mut out = String::new();
        let mut rest = template;
        while let Some(at) = rest.find('$') {
            out.push_str(&rest[..at]);
            rest = &rest[at + 1..];
            if rest.starts_with('{') {
                out.push('$');
                continue;
            }
            let paren = rest.starts_with('(');
            rest = rest.trim_start_matches('(');
            let what = rest.chars().next().filter(char::is_ascii_uppercase).unwrap_or(' ');
            rest = rest.trim_start_matches(what);
            let digit = rest.chars().next().and_then(|c| c.to_digit(10));
            rest = &rest[usize::from(digit.is_some())..];
            let several = rest.starts_with('*');
            rest = &rest[usize::from(several) + usize::from(paren)..];
            let first = digit.map_or(0, |d| d as usize - 1);
            let given = args.get(first..).ok_or("a call with other arguments")?;
            let given = if several { given } else { given.get(..1).ok_or("a call with other arguments")? };
            let mut parts = Vec::new();
            for a in given {
                parts.push(match what {
                    'T' | 'N' => {
                        let name = a.iter().rev().find(|x| x.kind == Kind::Word && x.text != "class");
                        let name = name.ok_or("a class kept in a variable")?.text;
                        if what == 'N' { format!("\"{name}\"") } else { name.to_string() }
                    }
                    'W' => match calls(a) {
                        Some(c) if c.len() == 1 && matches!(c[0].0, "within" | "offset") && c[0].1.len() == 1 => {
                            self.expr(c[0].1[0])?
                        }
                        _ => return Err("a tolerance other than `within`".into()),
                    },
                    'M' | 'O' => self.matcher(a, if what == 'O' { "not" } else { "match" })?,
                    'R' => format!("Regex({})", self.expr(a)?),
                    'B' => self.body(a)?,
                    'S' => {
                        let arrow = find(a, "->").ok_or("a function kept in a variable")?;
                        let on = a[..arrow].iter().find(|x| x.kind == Kind::Word).map(|x| x.text.to_string());
                        let outer = std::mem::replace(&mut self.soft, on);
                        let body = &a[arrow + 1..];
                        let lines = match is(body, 0, "{") {
                            true => self.block(&body[1..body.len() - 1]),
                            false => self.value(body).map(|v| vec![v]),
                        };
                        self.soft = outer;
                        lines?.join("\n")
                    }
                    _ if paren => {
                        let text = self.expr(a)?;
                        let loose = ["==", "!=", "<", ">", "<=", ">=", "&&", "||", "?", "!"];
                        let joined = loose.iter().any(|m| find(a, m).is_some());
                        if joined || a.iter().any(|x| x.text == "instanceof") { format!("({text})") } else { text }
                    }
                    _ => self.expr(a)?,
                });
            }
            let joined = parts.join(match what {
                'S' => "\n",
                'M' => "",
                _ => ", ",
            });
            match what {
                'B' if parts.len() > 1 => write!(out, "({joined})").unwrap(),
                // The checks of `softly`, one a line.
                'S' => {
                    out.truncate(out.trim_end().len());
                    write!(out, "\n{}", indented(&joined)).unwrap();
                    rest = rest.trim_start();
                }
                _ => out.push_str(&joined),
            }
        }
        out.push_str(rest);
        Ok(out)
    }

    /// The checks of the matcher `t`, or of a value to be equal to.
    fn matcher(&mut self, t: &[Token<'_>], state: &str) -> Translated {
        match calls(t) {
            Some(c) if c.len() == 1 && is_matcher(c[0].0) => Ok(self.rule(state, &c)?.0),
            Some(c) if is_matcher(c[0].0) => Err(format!("`{}`", c.last().map_or("", |x| x.0))),
            _ if state == "match" => Ok(format!(".isEqualTo({})", self.expr(t)?)),
            _ => Err("a matcher kept in a variable".into()),
        }
    }
}

fn indented(lines: &str) -> String {
    lines.lines().map(|l| format!("    {l}\n")).collect()
}

struct Rule {
    state: &'static str,
    name: &'static str,
    count: &'static str,
    kinds: &'static str,
    template: &'static str,
    next: &'static str,
}

fn rules() -> impl Iterator<Item = Rule> {
    RULES.lines().filter(|l| !l.starts_with('#')).filter_map(|l| {
        let (head, template) = l.split_once(" => ")?;
        let (state, call) = head.split_once(' ')?;
        let (name, count) = call.split_once('/')?;
        let (count, kinds) = count.split_once(':').unwrap_or((count, ""));
        let (template, next) = template.split_once(" -> ").unwrap_or((template, ""));
        Some(Rule { state, name, count, kinds, template, next })
    })
}

fn is_matcher(name: &str) -> bool {
    rules().any(|r| r.state == "match" && r.name == name)
}

/// Whether an argument is what a letter of a rule's KINDS says.
fn of_kind(kind: char, a: &[Token<'_>]) -> bool {
    match kind {
        's' => matches!(a, [x] if matches!(x.kind, Kind::Text | Kind::Block)),
        'n' => a.len() == 1 && a[0].kind == Kind::Number,
        'l' => find(a, "->").or_else(|| find(a, "::")).is_some(),
        'm' => calls(a).is_some_and(|c| is_matcher(c[0].0)),
        'j' => a.len() >= 3 && EXCEPTIONS.contains(&a[a.len() - 3].text) && a[a.len() - 1].text == "class",
        _ => true,
    }
}

/// `a(x).b(y)` as its calls; `None` when `t` is anything else.
fn calls<'a, 'b>(t: &'b [Token<'a>]) -> Option<Vec<Call<'a, 'b>>> {
    let mut out = Vec::new();
    // `Matchers.is(x)`, and nothing else before the first call.
    let mut i = if t.first().is_some_and(|x| matches!(x.text, "Matchers" | "CoreMatchers")) { 2 } else { 0 };
    loop {
        // `Assertions.<Order>assertThat(x)`.
        i = types_end(t, i);
        if t.get(i)?.kind != Kind::Word || !is(t, i + 1, "(") {
            return None;
        }
        let end = closed(t, i + 1);
        out.push((t[i].text, split(&t[i + 2..end - 1], ",")));
        if end == t.len() {
            return Some(out);
        }
        if !is(t, end, ".") {
            return None;
        }
        i = end + 1;
    }
}

/// The name and the value of `Type name = value`.
fn declared<'a, 'b>(t: &'b [Token<'a>]) -> Option<(&'a str, &'b [Token<'a>])> {
    let at = find(t, "=")?;
    let named = at >= 2 && t[at - 1].kind == Kind::Word && (t[at - 2].kind == Kind::Word || t[at - 2].text == ">");
    named.then(|| (t[at - 1].text, &t[at + 1..]))
}

/// The file at `path`, whose text is `source`, as Dovy tests.
fn file(path: &str, source: &str, sums: &mut Checks) -> String {
    let t = tokens(source);
    sums.truth = source.contains("com.google.common.truth");
    sums.junit4 = source.contains("org.junit.Assert") || source.contains("junit.framework");
    let mut out = format!(
        "// The checks of {path}, by `dovy migrate checks`: what is left to translate is in\n// comments, with its line there.\n"
    );
    members(source, &t, "", sums, &mut out);
    out
}

/// The tests among the members of a class, and of the classes in it.
fn members(source: &str, t: &[Token<'_>], class: &str, sums: &mut Checks, out: &mut String) {
    let mut i = 0;
    let mut start = 0;
    while i < t.len() {
        match t[i].text {
            ";" => {
                let field = &t[start..i];
                if field.first().is_some_and(|x| !matches!(x.text, "import" | "package")) {
                    writeln!(out, "\n// {}: {};", field[0].line, shown(source, field)).unwrap();
                    sums.others += 1;
                }
                start = i + 1;
            }
            // An annotation's arguments, or a method's parameters.
            "(" => {
                i = closed(t, i);
                continue;
            }
            "{" => {
                let end = closed(t, i);
                let (head, inside) = (&t[start..i], &t[i + 1..(end - 1).max(i + 1)]);
                // The values of an array.
                if head.last().is_some_and(|x| matches!(x.text, "=" | "," | "]")) {
                    i = end;
                    continue;
                }
                let declares = |k: &usize| {
                    matches!(head[*k].text, "class" | "interface" | "enum" | "record")
                        && (*k == 0 || head[k - 1].text != ".")
                };
                let kind = (0..head.len()).find(declares);
                if let Some(k) = kind {
                    let name = head.get(k + 1).map_or("", |x| x.text);
                    let nested = head.iter().any(|x| x.text == "Nested");
                    let shown = named(head).unwrap_or_else(|| name.to_string());
                    let within = match (nested, class.is_empty()) {
                        (true, true) => shown,
                        (true, false) => format!("{class} {shown}"),
                        _ => String::new(),
                    };
                    members(source, inside, &within, sums, out);
                } else if let Some(open) = find(head, "(").or_else(|| head.iter().rposition(|x| x.text == "(")) {
                    method(source, head, open, inside, class, sums, out);
                }
                i = end;
                start = end;
                continue;
            }
            _ => {}
        }
        i += 1;
    }
}

/// The annotations of a declaration: each name, and its arguments.
fn annotations<'a, 'b>(head: &'b [Token<'a>]) -> Vec<Call<'a, 'b>> {
    let mut out = Vec::new();
    for (i, x) in head.iter().enumerate() {
        if x.text == "@" && i + 1 < head.len() {
            let args =
                if is(head, i + 2, "(") { split(&head[i + 3..closed(head, i + 2) - 1], ",") } else { Vec::new() };
            out.push((head[i + 1].text, args));
        }
    }
    out
}

/// The text of `@DisplayName("...")`.
fn named(head: &[Token<'_>]) -> Option<String> {
    let all = annotations(head);
    let (_, args) = all.iter().find(|a| a.0 == "DisplayName")?;
    match args.first()? {
        [x] if x.kind == Kind::Text => string(&x.text[1..x.text.len() - 1]).ok(),
        _ => None,
    }
}

fn method(
    source: &str,
    head: &[Token<'_>],
    open: usize,
    inside: &[Token<'_>],
    class: &str,
    sums: &mut Checks,
    out: &mut String,
) {
    let all = annotations(head);
    // The parameters' parenthesis follows the last word before it that no
    // annotation takes.
    let mut open = open;
    while open >= 2 && head[open - 2].text == "@" {
        let after = closed(head, open);
        match find(&head[after..], "(") {
            Some(n) => open = after + n,
            None => return,
        }
    }
    if open == 0 {
        return;
    }
    let name = head[open - 1].text;
    let line = head[open - 1].line;
    let is_test = all.iter().any(|a| matches!(a.0, "Test" | "ParameterizedTest" | "RepeatedTest"));
    if !is_test {
        writeln!(out, "\n// {line}: `{name}` is not a test").unwrap();
        sums.others += 1;
        return;
    }
    let title = named(head).unwrap_or_else(|| name.to_string());
    let title = if class.is_empty() { title } else { format!("{class} {title}") };
    out.push('\n');
    for (a, args) in &all {
        let text = args.iter().rev().find_map(|x| x.iter().rev().find(|w| w.kind == Kind::Text)).map(|w| w.text);
        match (*a, text) {
            ("Disabled" | "Ignore", Some(why)) => writeln!(out, "@Ignore({why})").unwrap(),
            ("Disabled" | "Ignore", None) => out.push_str("@Ignore\n"),
            ("Tag", Some(tag)) => writeln!(out, "@Tag({tag})").unwrap(),
            ("Test" | "DisplayName", _) if args.is_empty() || *a == "DisplayName" => {}
            _ => {
                let given: Vec<String> = args.iter().map(|x| shown(source, x)).collect();
                writeln!(out, "// @{a}({}) is left", given.join(", ")).unwrap();
            }
        }
    }
    let soft = inside.windows(5).find(|w| w[1].text == "=" && w[2].text == "new" && w[3].text == "SoftAssertions");
    sums.soft = soft.map(|w| w[0].text.to_string());
    if soft.is_some() {
        out.push_str("@Softly\n");
    }
    writeln!(out, "test \"{title}\" {{").unwrap();
    statements(source, inside, "    ", sums, out);
    out.push_str("}\n");
    sums.soft = None;
}

/// The source of `t`, as one line.
fn shown(source: &str, t: &[Token<'_>]) -> String {
    let (Some(a), Some(b)) = (t.first(), t.last()) else { return String::new() };
    source[a.at..b.at + b.text.len()].split_whitespace().collect::<Vec<_>>().join(" ")
}

fn statements(source: &str, t: &[Token<'_>], indent: &str, sums: &mut Checks, out: &mut String) {
    let mut i = 0;
    let mut after_if = false;
    while i < t.len() {
        // To the `;`, or the `{` of a statement that holds others.
        let mut end = i;
        while end < t.len() && t[end].text != ";" && t[end].text != "{" && t[end].text != "}" {
            let open = &t[end];
            end = if matches!(open.text, "(" | "[") { closed(t, end) } else { end + 1 };
            // The values of an array.
            if matches!(open.text, "[" | "=") && is(t, end, "{") {
                end = closed(t, end);
            }
            // A function's block belongs to its statement.
            if is(t, end, "->") && is(t, end + 1, "{") {
                end = closed(t, end + 1);
            }
        }
        let s = &t[i..end.min(t.len())];
        let line = t[i].line;
        if is(t, end, "{") {
            let close = closed(t, end);
            let within = &t[end + 1..(close - 1).max(end + 1)];
            i = close;
            if let Some(head) = sums.head(s, after_if) {
                if head.starts_with("else") {
                    out.truncate(out.trim_end().len());
                    writeln!(out, " {head} {{").unwrap();
                } else {
                    writeln!(out, "{indent}{head} {{").unwrap();
                }
                after_if = head.contains("if ");
                statements(source, within, &format!("{indent}    "), sums, out);
                writeln!(out, "{indent}}}").unwrap();
                continue;
            }
            after_if = false;
            writeln!(out, "{indent}// {line}: {}", format!("{} {{", shown(source, s)).trim_start()).unwrap();
            sums.others += 1;
            statements(source, within, indent, sums, out);
            writeln!(out, "{indent}// {}: }}", t[close - 1].line).unwrap();
            continue;
        }
        i = end + 1;
        after_if = false;
        // What `@Softly` does.
        let gathers = sums.soft.as_deref().is_some_and(|name| {
            s.first().is_some_and(|x| x.text == name) && is(s, 2, "assertAll")
                || declared(s).is_some_and(|(n, _)| n == name)
        });
        if s.is_empty() || gathers {
            continue;
        }
        match sums.check(s) {
            Some(Ok(text)) => {
                sums.translated += 1;
                for l in text.lines() {
                    writeln!(out, "{indent}{l}").unwrap();
                }
            }
            Some(Err(why)) => {
                sums.left += 1;
                writeln!(out, "{indent}// {line}, no form for {why}: {};", shown(source, s)).unwrap();
            }
            None => {
                if let Some(text) = sums.plain(s, t.get(i..).unwrap_or_default()) {
                    writeln!(out, "{indent}{}", text.replace('\n', &format!("\n{indent}"))).unwrap();
                    continue;
                }
                sums.others += 1;
                writeln!(out, "{indent}// {line}: {};", shown(source, s)).unwrap();
            }
        }
    }
}

/// The files, each its path and its text, as Dovy tests, and what was done.
pub fn translated(files: &[(String, String)]) -> (String, String) {
    let mut sums = Checks { truth: false, junit4: false, soft: None, translated: 0, left: 0, others: 0 };
    let texts: Vec<String> = files.iter().map(|(path, source)| file(path, source, &mut sums)).collect();
    let all = sums.translated + sums.left;
    let summary = format!(
        "{} of {all} check{} translated; {} other statement{} left in comments",
        sums.translated,
        if all == 1 { "" } else { "s" },
        sums.others,
        if sums.others == 1 { "" } else { "s" },
    );
    (texts.join("\n"), summary)
}
