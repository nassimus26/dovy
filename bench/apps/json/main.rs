// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// json in Rust, written as main.dovy is: a tree of values written out as
// JSON text by hand, parsed back by a recursive-descent parser, summed,
// and written again.

use std::fmt::Write;

enum Value {
    Null,
    Bool(bool),
    Int(i64),
    Str(String),
    Arr(Vec<Value>),
    Obj(Vec<(String, Value)>),
}

fn record(i: i64, x: i64) -> Value {
    let mut tags = vec![Value::Str(format!("t{}", x % 7)), Value::Str(format!("t{}", x / 7 % 11))];
    if x % 3 == 0 {
        tags.push(Value::Str(format!("t{}", x / 77 % 13)));
    }
    let mut fields = vec![
        ("id".to_string(), Value::Int(i)),
        ("name".to_string(), Value::Str(format!("user-{}", x % 10000))),
        ("active".to_string(), Value::Bool(x % 2 == 0)),
        ("score".to_string(), Value::Int(x % 1000 - 500)),
        ("tags".to_string(), Value::Arr(tags)),
        ("pos".to_string(), Value::Obj(vec![("x".to_string(), Value::Int(x % 640)), ("y".to_string(), Value::Int(x / 640 % 480))])),
    ];
    if x % 5 == 0 {
        fields.push(("note".to_string(), Value::Str("said \"hi\"\\\n\tbye".to_string())));
    }
    if x % 11 == 0 {
        fields.push(("parent".to_string(), Value::Null));
    }
    Value::Obj(fields)
}

fn write_str(s: &str, out: &mut String) {
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\t' => out.push_str("\\t"),
            _ => out.push(c),
        }
    }
    out.push('"');
}

fn write(v: &Value, out: &mut String) {
    match v {
        Value::Null => out.push_str("null"),
        Value::Bool(b) => out.push_str(if *b { "true" } else { "false" }),
        Value::Int(n) => write!(out, "{}", n).unwrap(),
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
    s: &'a [u8],
    i: usize,
}

impl<'a> Parser<'a> {
    fn skip(&mut self) {
        while self.i < self.s.len() && matches!(self.s[self.i], b' ' | b'\n' | b'\t' | b'\r') {
            self.i += 1;
        }
    }

    fn string(&mut self) -> String {
        self.i += 1; // the opening quote
        let mut out = String::new();
        let mut start = self.i;
        loop {
            match self.s[self.i] {
                b'"' => {
                    out.push_str(std::str::from_utf8(&self.s[start..self.i]).unwrap());
                    self.i += 1;
                    return out;
                }
                b'\\' => {
                    out.push_str(std::str::from_utf8(&self.s[start..self.i]).unwrap());
                    out.push(match self.s[self.i + 1] {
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

    fn value(&mut self) -> Value {
        self.skip();
        match self.s[self.i] {
            b'{' => {
                self.i += 1;
                let mut fields = Vec::new();
                self.skip();
                if self.s[self.i] == b'}' {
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
                    let c = self.s[self.i];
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
                if self.s[self.i] == b']' {
                    self.i += 1;
                    return Value::Arr(items);
                }
                loop {
                    items.push(self.value());
                    self.skip();
                    let c = self.s[self.i];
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
                while self.i < self.s.len() && self.s[self.i].is_ascii_digit() {
                    n = n * 10 + (self.s[self.i] - b'0') as i64;
                    self.i += 1;
                }
                Value::Int(if negative { -n } else { n })
            }
        }
    }
}

fn field<'a>(obj: &'a Value, key: &str) -> Option<&'a Value> {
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
        Some(Value::Str(s)) => s.chars().count() as i64,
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
    let doc = Parser { s: text.as_bytes(), i: 0 }.value();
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
