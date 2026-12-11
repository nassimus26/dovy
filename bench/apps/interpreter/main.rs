// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// interpreter in Rust, written as main.dovy is, with enums for the tree's
// nodes as Rust programs have them, and a slice of slots for the variables.

use std::collections::HashMap;
use std::fmt::Write;

enum Expr {
    Num(i64),
    Var(usize),
    Bin(u8, Box<Expr>, Box<Expr>),
}

enum Stmt {
    Assign(usize, Expr),
    If(Expr, Vec<Stmt>, Vec<Stmt>),
    While(Expr, Vec<Stmt>),
}

fn eval(e: &Expr, env: &[i64]) -> i64 {
    match e {
        Expr::Num(value) => *value,
        Expr::Var(slot) => env[*slot],
        Expr::Bin(op, left, right) => {
            let (a, b) = (eval(left, env), eval(right, env));
            match op {
                b'+' => a + b,
                b'*' => a * b,
                b'/' => a / b,
                b'%' => a % b,
                b'<' => (a < b) as i64,
                _ => (a == b) as i64,
            }
        }
    }
}

fn run(stmts: &[Stmt], env: &mut [i64]) {
    for s in stmts {
        match s {
            Stmt::Assign(slot, value) => env[*slot] = eval(value, env),
            Stmt::If(test, yes, otherwise) => {
                if eval(test, env) != 0 {
                    run(yes, env)
                } else {
                    run(otherwise, env)
                }
            }
            Stmt::While(test, body) => {
                while eval(test, env) != 0 {
                    run(body, env)
                }
            }
        }
    }
}

// A token: a number (kind 0), a name (1), a symbol (2) or the end (3).
struct Token {
    kind: u8,
    text: String,
    value: i64,
}

fn tokens(source: &str) -> Vec<Token> {
    let s = source.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < s.len() {
        let c = s[i];
        if c == b' ' || c == b'\n' {
            i += 1;
        } else if c.is_ascii_digit() {
            let mut value = 0i64;
            while i < s.len() && s[i].is_ascii_digit() {
                value = value * 10 + (s[i] - b'0') as i64;
                i += 1;
            }
            out.push(Token { kind: 0, text: String::new(), value });
        } else if c.is_ascii_lowercase() {
            let start = i;
            while i < s.len() && (s[i].is_ascii_lowercase() || s[i].is_ascii_digit()) {
                i += 1;
            }
            out.push(Token { kind: 1, text: source[start..i].to_string(), value: 0 });
        } else if c == b'=' && i + 1 < s.len() && s[i + 1] == b'=' {
            out.push(Token { kind: 2, text: "==".to_string(), value: 0 });
            i += 2;
        } else {
            out.push(Token { kind: 2, text: source[i..i + 1].to_string(), value: 0 });
            i += 1;
        }
    }
    out.push(Token { kind: 3, text: String::new(), value: 0 });
    out
}

struct Parser {
    tokens: Vec<Token>,
    at: usize,
    names: HashMap<String, usize>,
}

impl Parser {
    fn slot(&mut self, name: &str) -> usize {
        if let Some(known) = self.names.get(name) {
            return *known;
        }
        let made = self.names.len();
        self.names.insert(name.to_string(), made);
        made
    }

    fn symbol(&self, text: &str) -> bool {
        self.tokens[self.at].kind == 2 && self.tokens[self.at].text == text
    }

    fn skip(&mut self, text: &str) {
        assert!(self.symbol(text));
        self.at += 1;
    }

    fn primary(&mut self) -> Expr {
        let (kind, value) = (self.tokens[self.at].kind, self.tokens[self.at].value);
        self.at += 1;
        if kind == 0 {
            return Expr::Num(value);
        }
        if kind == 1 {
            let name = self.tokens[self.at - 1].text.clone();
            return Expr::Var(self.slot(&name));
        }
        let inner = self.comparison();
        self.skip(")");
        inner
    }

    fn product(&mut self) -> Expr {
        let mut left = self.primary();
        while self.symbol("*") || self.symbol("/") || self.symbol("%") {
            let op = self.tokens[self.at].text.as_bytes()[0];
            self.at += 1;
            left = Expr::Bin(op, Box::new(left), Box::new(self.primary()));
        }
        left
    }

    fn sum(&mut self) -> Expr {
        let mut left = self.product();
        while self.symbol("+") {
            self.at += 1;
            left = Expr::Bin(b'+', Box::new(left), Box::new(self.product()));
        }
        left
    }

    fn comparison(&mut self) -> Expr {
        let left = self.sum();
        if self.symbol("<") {
            self.at += 1;
            return Expr::Bin(b'<', Box::new(left), Box::new(self.sum()));
        }
        if self.symbol("==") {
            self.at += 1;
            return Expr::Bin(b'=', Box::new(left), Box::new(self.sum()));
        }
        left
    }

    fn block(&mut self) -> Vec<Stmt> {
        self.skip("{");
        let mut out = Vec::new();
        while !self.symbol("}") {
            out.push(self.statement());
        }
        self.skip("}");
        out
    }

    fn statement(&mut self) -> Stmt {
        let text = self.tokens[self.at].text.clone();
        self.at += 1;
        if text == "while" {
            let test = self.comparison();
            return Stmt::While(test, self.block());
        }
        if text == "if" {
            let test = self.comparison();
            let yes = self.block();
            let mut otherwise = Vec::new();
            if self.tokens[self.at].kind == 1 && self.tokens[self.at].text == "else" {
                self.at += 1;
                otherwise = self.block();
            }
            return Stmt::If(test, yes, otherwise);
        }
        let target = self.slot(&text);
        self.skip("=");
        let value = self.comparison();
        self.skip(";");
        Stmt::Assign(target, value)
    }

    fn program(&mut self) -> Vec<Stmt> {
        let mut out = Vec::new();
        while self.tokens[self.at].kind != 3 {
            out.push(self.statement());
        }
        out
    }
}

fn source(size: i64) -> String {
    let mut text = String::new();
    for v in 0..16 {
        writeln!(text, "v{} = {};", v, v + 1).unwrap();
    }
    writeln!(text, "n = 0;\nwhile n < {} {{", size).unwrap();
    let mut x: i64 = 1;
    for _ in 0..120 {
        x = x * 48271 % 2147483647;
        let (a, b, c, k) = (x % 16, x / 16 % 16, x / 256 % 16, x / 4096 % 97 + 2);
        match x / 1048576 % 4 {
            0 => writeln!(text, "v{a} = (v{b} * {k} + v{c}) % 9973;").unwrap(),
            1 => {
                let test = if k % 2 == 0 { "<" } else { "==" };
                writeln!(text, "if v{b} {test} v{c} {{ v{a} = (v{a} + {k}) % 9973; }} else {{ v{a} = (v{a} * 3 + v{b}) % 9973; }}").unwrap()
            }
            2 => writeln!(text, "v{a} = (v{b} + v{c} * v{c} + {k}) % 9973;").unwrap(),
            _ => writeln!(text, "t = 0; while t < {} {{ t = t + 1; v{a} = (v{a} + v{b} / (t + 1) + t) % 9973; }}", k % 5 + 1).unwrap(),
        }
    }
    text.push_str("n = n + 1;\n}\n");
    text
}

fn main() {
    let size: i64 = std::env::args().nth(1).and_then(|s| s.parse().ok()).unwrap_or(1000);
    let all = tokens(&source(size));
    let count = all.len();
    let mut parser = Parser { tokens: all, at: 0, names: HashMap::new() };
    let program = parser.program();
    let mut env = vec![0i64; parser.names.len()];
    run(&program, &mut env);
    let mut sum = 0i64;
    for v in 0..16 {
        sum = (sum * 31 + env[parser.names[&format!("v{v}")]]) % 1000000007;
    }
    println!("{count} {sum}");
}
