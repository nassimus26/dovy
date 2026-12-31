// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// json in Rust at its best: strings are written in whole runs, and one without
// escapes is a view of the text it was read from.

use std::borrow::Cow;

enum Value<'a> {
    Null,
    Bool(bool),
    Int(i64),
    Str(Cow<'a, str>),
    Arr(Vec<Value<'a>>),
    Obj(Vec<(Cow<'a, str>, Value<'a>)>),
}

// Appends `v` in decimal.
fn digits(out: &mut String, v: i64) {
    let mut buf = [0u8; 20];
    let mut at = 20;
    let mut u = v.unsigned_abs();
    loop {
        at -= 1;
        buf[at] = b'0' + (u % 10) as u8;
        u /= 10;
        if u == 0 {
            break;
        }
    }
    if v < 0 {
        out.push('-');
    }
    out.push_str(std::str::from_utf8(&buf[at..]).unwrap());
}

fn named(start: &str, n: i64) -> Value<'static> {
    let mut s = String::with_capacity(16);
    s.push_str(start);
    digits(&mut s, n);
    Value::Str(s.into())
}

fn record(i: i64, x: i64) -> Value<'static> {
    let mut tags = vec![named("t", x % 7), named("t", x / 7 % 11)];
    if x % 3 == 0 {
        tags.push(named("t", x / 77 % 13));
    }
    let mut fields = vec![
        ("id".into(), Value::Int(i)),
        ("name".into(), named("user-", x % 10000)),
        ("active".into(), Value::Bool(x % 2 == 0)),
        ("score".into(), Value::Int(x % 1000 - 500)),
        ("tags".into(), Value::Arr(tags)),
        ("pos".into(), Value::Obj(vec![("x".into(), Value::Int(x % 640)), ("y".into(), Value::Int(x / 640 % 480))])),
    ];
    if x % 5 == 0 {
        fields.push(("note".into(), Value::Str("said \"hi\"\\\n\tbye".into())));
    }
    if x % 11 == 0 {
        fields.push(("parent".into(), Value::Null));
    }
    Value::Obj(fields)
}

fn write_str(s: &str, out: &mut String) {
    out.push('"');
    let mut start = 0;
    for (i, c) in s.bytes().enumerate() {
        let escaped = match c {
            b'"' => "\\\"",
            b'\\' => "\\\\",
            b'\n' => "\\n",
            b'\t' => "\\t",
            _ => continue,
        };
        out.push_str(&s[start..i]);
        out.push_str(escaped);
        start = i + 1;
    }
    out.push_str(&s[start..]);
    out.push('"');
}

fn write(v: &Value, out: &mut String) {
    match v {
        Value::Null => out.push_str("null"),
        Value::Bool(b) => out.push_str(if *b { "true" } else { "false" }),
        Value::Int(n) => digits(out, *n),
        Value::Str(s) => write_str(s, out),
        Value::Arr(items) => {
            out.push('[');
            for (i, item) in items.iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                write(item, out);
            }
            out.push(']');
        }
        Value::Obj(fields) => {
            out.push('{');
            for (i, (k, item)) in fields.iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                write_str(k, out);
                out.push(':');
                write(item, out);
            }
            out.push('}');
        }
    }
}

struct Parser<'a> {
    s: &'a str,
    i: usize,
}

impl<'a> Parser<'a> {
    fn byte(&self) -> u8 {
        self.s.as_bytes()[self.i]
    }

    fn skip(&mut self) {
        while self.i < self.s.len() && matches!(self.byte(), b' ' | b'\n' | b'\t' | b'\r') {
            self.i += 1;
        }
    }

    fn string(&mut self) -> Cow<'a, str> {
        self.i += 1; // the opening quote
        let mut out = String::new();
        let mut start = self.i;
        loop {
            match self.byte() {
                b'"' => {
                    let run = &self.s[start..self.i];
                    self.i += 1;
                    if out.is_empty() {
                        return run.into();
                    }
                    out.push_str(run);
                    return out.into();
                }
                b'\\' => {
                    out.push_str(&self.s[start..self.i]);
                    out.push(match self.s.as_bytes()[self.i + 1] {
                        b'n' => '\n',
                        b't' => '\t',
                        e => e as char,
                    });
                    self.i += 2;
                    start = self.i;
                }
                _ => self.i += 1,
            }
        }
    }

    fn value(&mut self) -> Value<'a> {
        self.skip();
        match self.byte() {
            b'{' => {
                self.i += 1;
                let mut fields = Vec::new();
                self.skip();
                if self.byte() == b'}' {
                    self.i += 1;
                    return Value::Obj(fields);
                }
                loop {
                    self.skip();
                    let key = self.string();
                    self.skip();
                    self.i += 1; // the colon
                    let item = self.value();
                    fields.push((key, item));
                    self.skip();
                    let c = self.byte();
                    self.i += 1;
                    if c == b'}' {
                        return Value::Obj(fields);
                    }
                }
            }
            b'[' => {
                self.i += 1;
                let mut items = Vec::new();
                self.skip();
                if self.byte() == b']' {
                    self.i += 1;
                    return Value::Arr(items);
                }
                loop {
                    items.push(self.value());
                    self.skip();
                    let c = self.byte();
                    self.i += 1;
                    if c == b']' {
                        return Value::Arr(items);
                    }
                }
            }
            b'"' => Value::Str(self.string()),
            b't' => {
                self.i += 4;
                Value::Bool(true)
            }
            b'f' => {
                self.i += 5;
                Value::Bool(false)
            }
            b'n' => {
                self.i += 4;
                Value::Null
            }
            c => {
                let negative = c == b'-';
                if negative {
                    self.i += 1;
                }
                let mut n: i64 = 0;
                while self.i < self.s.len() && self.byte().is_ascii_digit() {
                    n = n * 10 + (self.byte() - b'0') as i64;
                    self.i += 1;
                }
                Value::Int(if negative { -n } else { n })
            }
        }
    }
}

fn field<'a>(obj: &'a Value<'a>, key: &str) -> Option<&'a Value<'a>> {
    if let Value::Obj(fields) = obj {
        for (k, v) in fields {
            if k == key {
                return Some(v);
            }
        }
    }
    None
}

fn int(v: Option<&Value>) -> i64 {
    match v {
        Some(Value::Int(n)) => *n,
        _ => 0,
    }
}

fn len(v: Option<&Value>) -> i64 {
    match v {
        Some(Value::Str(s)) => s.len() as i64,
        Some(Value::Arr(items)) => items.len() as i64,
        _ => 0,
    }
}

fn main() {
    let size: i64 = std::env::args().nth(1).map_or(1000, |s| s.parse().unwrap());
    let mut x: i64 = 1;
    let mut records = Vec::new();
    for i in 0..size {
        x = x * 48271 % 2147483647;
        records.push(record(i, x));
    }
    let mut text = String::new();
    write(&Value::Arr(records), &mut text);
    let doc = Parser { s: &text, i: 0 }.value();
    let (mut active, mut score, mut tags, mut names, mut notes) = (0i64, 0i64, 0i64, 0i64, 0i64);
    let items = match &doc {
        Value::Arr(items) => items,
        _ => unreachable!(),
    };
    for r in items {
        if let Some(Value::Bool(true)) = field(r, "active") {
            active += 1;
            score += int(field(r, "score"));
        }
        tags += len(field(r, "tags"));
        names += len(field(r, "name"));
        let pos = field(r, "pos").unwrap();
        score += int(field(pos, "x")) * int(field(pos, "y")) % 7;
        notes += len(field(r, "note"));
    }
    let mut again = String::new();
    write(&doc, &mut again);
    println!("{} {} {} {} {} {} {} {}", text.len(), again.len(), items.len(), active, score, tags, names, notes);
}
