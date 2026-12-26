// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! `import proto "orders.proto"` (chapters 18.8 and 24.5): the `dovy`
//! command reads a Protocol Buffers file (proto3, and proto2's `optional`
//! and `required`) and writes a package of Dovy declarations, which the
//! import binds:
//!
//! - each message as a value (a class when it contains itself) with
//!   `encode(): Bytes` and `static decode(Bytes)`, in the wire format of
//!   the `grpc` package; nested messages and enums as `OuterInner`;
//! - each enum as an `enum X: Int` whose variants carry their numbers;
//! - each `oneof` as an enum with a variant per field, held as `T?`;
//! - each service as a trait with a method per call, a client class
//!   `<Service>Client(target)` implementing it over gRPC, and
//!   `<service>Router(service)` serving an implementation.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use dovy_syntax::ast::ForeignImport;

use crate::project::{File, Unit};

/// Adds a package for each `.proto` file imported by the unit's files.
pub fn add_bindings(unit: &mut Unit) -> Result<(), String> {
    let mut wanted: Vec<(Option<usize>, String, usize)> = Vec::new();
    for (i, f) in unit.files.iter().enumerate() {
        if !f.text.contains("proto") {
            continue;
        }
        let parse = unit.scan_parse(i);
        for decl in parse.tree().decls() {
            let Some(imp) = ForeignImport::of(&decl) else { continue };
            let scope = unit.file_scope.get(i).copied();
            if imp.lang == "proto" && !wanted.iter().any(|(s, t, _)| *s == scope && *t == imp.target) {
                wanted.push((scope, imp.target, i));
            }
        }
    }
    if wanted.is_empty() {
        return Ok(());
    }
    let dir = unit.out_dir.join("proto");
    std::fs::create_dir_all(&dir).map_err(|e| format!("cannot create {}: {e}", dir.display()))?;
    for (scope, target, first) in wanted {
        let package = ForeignImport {
            lang: "proto".into(),
            target: target.clone(),
            alias: None,
            target_range: Default::default(),
        }
        .package();
        let at = unit.files[first].path.parent().map(Path::to_path_buf);
        let text = generate_file(&target, at.as_deref(), unit.root.as_deref())
            .map_err(|e| format!("{}: `import proto \"{target}\"`: {e}", unit.files[first].display))?;
        let out = dir.join(format!("{package}.dovy"));
        let _ = std::fs::write(&out, &text);
        let full = match scope.and_then(|s| unit.scopes.get(s)) {
            Some(s) if !s.prefix.is_empty() => format!("{}.{package}", s.prefix),
            _ => package,
        };
        unit.files.push(File {
            display: format!("<proto \"{target}\">"),
            path: out,
            text,
            package: full,
            generated: true,
            script: false,
        });
        if let Some(s) = scope {
            unit.file_scope.push(s);
        }
    }
    Ok(())
}

fn find(target: &str, bases: &[&Path]) -> Option<PathBuf> {
    let p = Path::new(target);
    if p.is_absolute() {
        return p.exists().then(|| p.to_path_buf());
    }
    bases.iter().map(|b| b.join(p)).find(|c| c.exists())
}

/// Reads `target` and the files it imports, and generates their package.
fn generate_file(target: &str, at: Option<&Path>, root: Option<&Path>) -> Result<String, String> {
    let bases: Vec<&Path> = [at, root].into_iter().flatten().collect();
    let path = find(target, &bases).ok_or_else(|| format!("cannot find `{target}`"))?;
    let mut files = Vec::new();
    let mut seen = HashSet::new();
    let mut todo = vec![(path, target.to_string())];
    while let Some((p, name)) = todo.pop() {
        if !seen.insert(p.clone()) {
            continue;
        }
        let text = std::fs::read_to_string(&p).map_err(|e| format!("cannot read {}: {e}", p.display()))?;
        let mut file = parse(&text).map_err(|e| format!("{}: {e}", p.display()))?;
        file.name = name;
        let dir = p.parent().map(Path::to_path_buf).unwrap_or_default();
        for imp in &file.imports {
            if imp.starts_with("google/protobuf/") {
                return Err(format!("the well-known types (`{imp}`) are not read yet"));
            }
            let mut b: Vec<&Path> = vec![&dir];
            b.extend(bases.iter().copied());
            todo.push((find(imp, &b).ok_or_else(|| format!("cannot find the import `{imp}`"))?, imp.clone()));
        }
        files.push(file);
    }
    generate(&files, target)
}

// ---------------------------------------------------------------------
// The `.proto` language.

#[derive(Clone, Debug, PartialEq)]
enum Tok {
    Ident(String),
    Int(i64),
    Str(String),
    Sym(char),
}

fn lex(text: &str) -> Result<Vec<(Tok, usize)>, String> {
    let b = text.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    let mut line = 1;
    while i < b.len() {
        let c = b[i];
        if c == b'\n' {
            line += 1;
            i += 1;
        } else if c.is_ascii_whitespace() {
            i += 1;
        } else if text[i..].starts_with("//") {
            while i < b.len() && b[i] != b'\n' {
                i += 1;
            }
        } else if text[i..].starts_with("/*") {
            let end = text[i + 2..].find("*/").ok_or(format!("line {line}: a comment that does not end"))?;
            line += text[i..i + 2 + end].matches('\n').count();
            i += end + 4;
        } else if c.is_ascii_alphabetic() || c == b'_' {
            let s = i;
            while i < b.len() && (b[i].is_ascii_alphanumeric() || b[i] == b'_' || b[i] == b'.') {
                i += 1;
            }
            out.push((Tok::Ident(text[s..i].to_string()), line));
        } else if c.is_ascii_digit() || (c == b'-' && b.get(i + 1).is_some_and(|d| d.is_ascii_digit())) {
            let s = i;
            i += 1;
            while i < b.len() && (b[i].is_ascii_alphanumeric() || b[i] == b'.') {
                i += 1;
            }
            let t = &text[s..i];
            let (neg, body) = t.strip_prefix('-').map_or((false, t), |r| (true, r));
            let v = if let Some(h) = body.strip_prefix("0x").or_else(|| body.strip_prefix("0X")) {
                i64::from_str_radix(h, 16).ok()
            } else if body.len() > 1 && body.starts_with('0') && body.chars().all(|c| c.is_ascii_digit()) {
                i64::from_str_radix(&body[1..], 8).ok()
            } else {
                body.parse::<i64>().ok()
            };
            match v {
                Some(v) => out.push((Tok::Int(if neg { -v } else { v }), line)),
                // A float, in an option: kept as an identifier, never read.
                None => out.push((Tok::Ident(t.to_string()), line)),
            }
        } else if c == b'"' || c == b'\'' {
            let q = c;
            i += 1;
            let mut s = String::new();
            while i < b.len() && b[i] != q {
                if b[i] == b'\\' && i + 1 < b.len() {
                    i += 1;
                    s.push(match b[i] {
                        b'n' => '\n',
                        b't' => '\t',
                        other => other as char,
                    });
                } else {
                    s.push(b[i] as char);
                }
                i += 1;
            }
            i += 1;
            out.push((Tok::Str(s), line));
        } else {
            out.push((Tok::Sym(c as char), line));
            i += 1;
        }
    }
    Ok(out)
}

#[derive(Debug, Default)]
struct ProtoFile {
    /// The name it was imported by (the root: as `import proto` wrote it).
    name: String,
    /// `syntax = "proto2"`.
    proto2: bool,
    package: String,
    imports: Vec<String>,
    messages: Vec<Message>,
    enums: Vec<Enum>,
    services: Vec<Service>,
}

#[derive(Debug, Default, Clone)]
struct Message {
    /// The full name: `pkg.Outer.Inner`.
    full: String,
    fields: Vec<Field>,
    oneofs: Vec<String>,
    messages: Vec<Message>,
    enums: Vec<Enum>,
}

#[derive(Debug, Clone)]
struct Field {
    name: String,
    number: i64,
    ty: String,
    label: Label,
    /// `map<K, V>`: the key's type.
    key: Option<String>,
    /// The index in `oneofs` of the oneof that holds it.
    oneof: Option<usize>,
    /// `[packed = false]`.
    unpacked: bool,
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Label {
    Plain,
    Optional,
    Repeated,
}

#[derive(Debug, Clone)]
struct Enum {
    full: String,
    values: Vec<(String, i64)>,
}

#[derive(Debug, Clone)]
struct Service {
    name: String,
    full: String,
    rpcs: Vec<Rpc>,
}

#[derive(Debug, Clone)]
struct Rpc {
    name: String,
    input: String,
    input_stream: bool,
    output: String,
    output_stream: bool,
}

struct Parser {
    toks: Vec<(Tok, usize)>,
    at: usize,
}

impl Parser {
    fn line(&self) -> usize {
        self.toks.get(self.at).or(self.toks.last()).map_or(0, |t| t.1)
    }
    fn err<T>(&self, m: &str) -> Result<T, String> {
        Err(format!("line {}: {m}", self.line()))
    }
    fn peek(&self) -> Option<&Tok> {
        self.toks.get(self.at).map(|t| &t.0)
    }
    fn next(&mut self) -> Option<Tok> {
        let t = self.toks.get(self.at).map(|t| t.0.clone());
        self.at += 1;
        t
    }
    fn is(&self, c: char) -> bool {
        self.peek() == Some(&Tok::Sym(c))
    }
    fn eat(&mut self, c: char) -> bool {
        if self.is(c) {
            self.at += 1;
            true
        } else {
            false
        }
    }
    fn expect(&mut self, c: char) -> Result<(), String> {
        if self.eat(c) { Ok(()) } else { self.err(&format!("expected `{c}`")) }
    }
    fn ident(&mut self) -> Result<String, String> {
        match self.next() {
            Some(Tok::Ident(s)) => Ok(s),
            _ => {
                self.at -= 1;
                self.err("expected a name")
            }
        }
    }
    fn word(&self, w: &str) -> bool {
        matches!(self.peek(), Some(Tok::Ident(s)) if s == w)
    }
    fn int(&mut self) -> Result<i64, String> {
        match self.next() {
            Some(Tok::Int(v)) => Ok(v),
            _ => {
                self.at -= 1;
                self.err("expected a number")
            }
        }
    }
    /// Skips to the end of the statement: past `;`, or past a balanced
    /// `{ ... }`.
    fn skip_statement(&mut self) -> Result<(), String> {
        let mut depth = 0;
        while let Some(t) = self.next() {
            match t {
                Tok::Sym('{') => depth += 1,
                Tok::Sym('}') => {
                    depth -= 1;
                    if depth <= 0 {
                        self.eat(';');
                        return Ok(());
                    }
                }
                Tok::Sym(';') if depth == 0 => return Ok(()),
                _ => {}
            }
        }
        self.err("the file ends inside a statement")
    }
    /// `[ name = value, ... ]` after a field, with whether it says
    /// `packed = false`.
    fn field_options(&mut self) -> Result<bool, String> {
        let mut unpacked = false;
        if !self.eat('[') {
            return Ok(false);
        }
        let mut depth = 1;
        let mut last = None;
        while depth > 0 {
            let Some(t) = self.next() else { return self.err("the file ends inside options") };
            match &t {
                Tok::Sym('[') => depth += 1,
                Tok::Sym(']') => depth -= 1,
                Tok::Ident(s) if s == "false" && last == Some("packed".to_string()) => unpacked = true,
                _ => {}
            }
            if let Tok::Ident(s) = &t
                && s != "false"
            {
                last = Some(s.clone());
            }
        }
        Ok(unpacked)
    }
}

fn parse(text: &str) -> Result<ProtoFile, String> {
    let mut p = Parser { toks: lex(text)?, at: 0 };
    let mut file = ProtoFile::default();
    while let Some(t) = p.peek().cloned() {
        match t {
            Tok::Ident(w) if w == "syntax" || w == "edition" => {
                p.at += 1;
                p.expect('=')?;
                match p.next() {
                    Some(Tok::Str(s)) if s == "proto3" || s == "proto2" => file.proto2 = s == "proto2",
                    Some(Tok::Str(s)) => {
                        return p.err(&format!("`{s}` files are not read; Dovy reads proto3 and proto2"));
                    }
                    _ => return p.err("expected the syntax's name"),
                }
                p.expect(';')?;
            }
            Tok::Ident(w) if w == "package" => {
                p.at += 1;
                file.package = p.ident()?;
                p.expect(';')?;
            }
            Tok::Ident(w) if w == "import" => {
                p.at += 1;
                if p.word("public") || p.word("weak") {
                    p.at += 1;
                }
                match p.next() {
                    Some(Tok::Str(s)) => file.imports.push(s),
                    _ => return p.err("expected the imported file's name"),
                }
                p.expect(';')?;
            }
            Tok::Ident(w) if w == "option" || w == "extend" => p.skip_statement()?,
            Tok::Ident(w) if w == "message" => {
                p.at += 1;
                let prefix = file.package.clone();
                let m = message(&mut p, &prefix)?;
                file.messages.push(m);
            }
            Tok::Ident(w) if w == "enum" => {
                p.at += 1;
                let prefix = file.package.clone();
                file.enums.push(enumeration(&mut p, &prefix)?);
            }
            Tok::Ident(w) if w == "service" => {
                p.at += 1;
                let prefix = file.package.clone();
                file.services.push(service(&mut p, &prefix)?);
            }
            Tok::Sym(';') => p.at += 1,
            _ => return p.err("expected `message`, `enum`, `service`, `import`, `package`, `option` or `syntax`"),
        }
    }
    Ok(file)
}

fn qualify(prefix: &str, name: &str) -> String {
    if prefix.is_empty() { name.to_string() } else { format!("{prefix}.{name}") }
}

fn message(p: &mut Parser, prefix: &str) -> Result<Message, String> {
    let name = p.ident()?;
    let mut m = Message { full: qualify(prefix, &name), ..Default::default() };
    p.expect('{')?;
    body(p, &mut m, None)?;
    Ok(m)
}

/// A message's body up to its `}`; inside a `oneof` when `oneof` is set.
fn body(p: &mut Parser, m: &mut Message, oneof: Option<usize>) -> Result<(), String> {
    loop {
        if p.eat('}') {
            return Ok(());
        }
        if p.eat(';') {
            continue;
        }
        let Some(Tok::Ident(w)) = p.peek().cloned() else { return p.err("expected a field") };
        match w.as_str() {
            "message" if oneof.is_none() => {
                p.at += 1;
                let full = m.full.clone();
                let inner = message(p, &full)?;
                m.messages.push(inner);
            }
            "enum" if oneof.is_none() => {
                p.at += 1;
                let full = m.full.clone();
                m.enums.push(enumeration(p, &full)?);
            }
            "oneof" if oneof.is_none() => {
                p.at += 1;
                let name = p.ident()?;
                m.oneofs.push(name);
                p.expect('{')?;
                let index = m.oneofs.len() - 1;
                body(p, m, Some(index))?;
            }
            "option" | "reserved" | "extensions" | "extend" => p.skip_statement()?,
            "group" => return p.err("groups are not read"),
            "map" => {
                p.at += 1;
                p.expect('<')?;
                let key = p.ident()?;
                p.expect(',')?;
                let value = p.ident()?;
                p.expect('>')?;
                let name = p.ident()?;
                p.expect('=')?;
                let number = p.int()?;
                p.field_options()?;
                p.expect(';')?;
                m.fields.push(Field {
                    name,
                    number,
                    ty: value,
                    label: Label::Repeated,
                    key: Some(key),
                    oneof: None,
                    unpacked: false,
                });
            }
            _ => {
                let mut label = Label::Plain;
                if w == "repeated" {
                    label = Label::Repeated;
                    p.at += 1;
                } else if w == "optional" {
                    label = Label::Optional;
                    p.at += 1;
                } else if w == "required" {
                    p.at += 1;
                }
                let ty = p.ident()?;
                let name = p.ident()?;
                p.expect('=')?;
                let number = p.int()?;
                let unpacked = p.field_options()?;
                p.expect(';')?;
                m.fields.push(Field { name, number, ty, label, key: None, oneof, unpacked });
            }
        }
    }
}

fn enumeration(p: &mut Parser, prefix: &str) -> Result<Enum, String> {
    let name = p.ident()?;
    let mut e = Enum { full: qualify(prefix, &name), values: Vec::new() };
    p.expect('{')?;
    loop {
        if p.eat('}') {
            return Ok(e);
        }
        if p.eat(';') {
            continue;
        }
        if p.word("option") || p.word("reserved") {
            p.skip_statement()?;
            continue;
        }
        let v = p.ident()?;
        p.expect('=')?;
        let n = p.int()?;
        p.field_options()?;
        p.expect(';')?;
        e.values.push((v, n));
    }
}

fn service(p: &mut Parser, prefix: &str) -> Result<Service, String> {
    let name = p.ident()?;
    let mut s = Service { full: qualify(prefix, &name), name, rpcs: Vec::new() };
    p.expect('{')?;
    loop {
        if p.eat('}') {
            return Ok(s);
        }
        if p.eat(';') {
            continue;
        }
        if p.word("option") {
            p.skip_statement()?;
            continue;
        }
        if !p.word("rpc") {
            return p.err("expected `rpc`");
        }
        p.at += 1;
        let name = p.ident()?;
        p.expect('(')?;
        let input_stream = p.word("stream") && {
            p.at += 1;
            true
        };
        let input = p.ident()?;
        p.expect(')')?;
        if !p.word("returns") {
            return p.err("expected `returns`");
        }
        p.at += 1;
        p.expect('(')?;
        let output_stream = p.word("stream") && {
            p.at += 1;
            true
        };
        let output = p.ident()?;
        p.expect(')')?;
        if p.is('{') {
            p.skip_statement()?;
        } else {
            p.expect(';')?;
        }
        s.rpcs.push(Rpc { name, input, input_stream, output, output_stream });
    }
}

// ---------------------------------------------------------------------
// The generated package.

/// How a scalar type is written and read: (Dovy type, writer method,
/// reader method, packed writer, packed reader, default).
fn scalar(ty: &str) -> Option<(&'static str, &'static str, &'static str, &'static str, &'static str, &'static str)> {
    Some(match ty {
        "int32" => ("Int", "int", "int32", "ints", "int32s", "0"),
        "int64" | "uint64" => ("Int", "int", "int", "ints", "ints", "0"),
        "uint32" => ("Int", "int", "uint32", "ints", "uint32s", "0"),
        "sint32" | "sint64" => ("Int", "sint", "sint", "sints", "sints", "0"),
        "bool" => ("Bool", "bool", "bool", "bools", "bools", "false"),
        "fixed32" => ("Int", "fixed32", "fixed32", "fixed32s", "fixed32s", "0"),
        "sfixed32" => ("Int", "fixed32", "sfixed32", "fixed32s", "sfixed32s", "0"),
        "fixed64" | "sfixed64" => ("Int", "fixed64", "fixed64", "fixed64s", "fixed64s", "0"),
        "float" => ("f64", "float", "float", "floats", "floats", "0.0"),
        "double" => ("f64", "double", "double", "doubles", "doubles", "0.0"),
        "string" => ("String", "string", "string", "", "", "\"\""),
        "bytes" => ("Bytes", "bytes", "bytes", "", "", "Bytes.empty()"),
        _ => return None,
    })
}

#[derive(Clone)]
enum Kind {
    Message(String),
    Enum(String, String),
}

struct Gen {
    /// Full proto name -> Dovy name and kind.
    types: HashMap<String, Kind>,
    out: String,
}

fn type_name(full: &str, package: &str) -> String {
    let local = full.strip_prefix(package).map(|s| s.trim_start_matches('.')).unwrap_or(full);
    local
        .split('.')
        .map(|part| {
            let mut c = part.chars();
            match c.next() {
                Some(f) => f.to_ascii_uppercase().to_string() + c.as_str(),
                None => String::new(),
            }
        })
        .collect()
}

/// `order_id` as `orderId`.
fn field_name(s: &str) -> String {
    let mut out = String::new();
    let mut up = false;
    for c in s.chars() {
        if c == '_' {
            up = !out.is_empty();
        } else if up {
            out.push(c.to_ascii_uppercase());
            up = false;
        } else {
            out.push(c);
        }
    }
    if out.is_empty() {
        out.push('n');
    }
    if out.starts_with(|c: char| c.is_ascii_uppercase()) {
        out = out[..1].to_ascii_lowercase() + &out[1..];
    }
    if dovy_syntax::SyntaxKind::from_keyword(&out).is_some() || out == "self" {
        out.push('_');
    }
    out
}

/// `ORDER_STATUS_PLACED` in enum `OrderStatus` as `Placed`.
fn variant_name(value: &str, enum_name: &str) -> String {
    let mut screaming = String::new();
    for (i, c) in enum_name.chars().enumerate() {
        if c.is_ascii_uppercase() && i > 0 {
            screaming.push('_');
        }
        screaming.push(c.to_ascii_uppercase());
    }
    screaming.push('_');
    let rest =
        value.strip_prefix(&screaming).filter(|r| r.starts_with(|c: char| c.is_ascii_alphabetic())).unwrap_or(value);
    let out: String = rest
        .split('_')
        .filter(|w| !w.is_empty())
        .map(|w| {
            let lower = w.to_ascii_lowercase();
            let mut c = lower.chars();
            match c.next() {
                Some(f) => f.to_ascii_uppercase().to_string() + c.as_str(),
                None => String::new(),
            }
        })
        .collect();
    if out.starts_with(|c: char| c.is_ascii_uppercase()) { out } else { format!("V{out}") }
}

fn all_messages<'a>(ms: &'a [Message], out: &mut Vec<&'a Message>) {
    for m in ms {
        out.push(m);
        all_messages(&m.messages, out);
    }
}

fn all_enums<'a>(ms: &[&'a Message], top: &'a [Enum], out: &mut Vec<&'a Enum>) {
    out.extend(top.iter());
    for m in ms {
        out.extend(m.enums.iter());
    }
}

impl Gen {
    /// The full name `name` refers to from inside `scope`.
    fn resolve(&self, name: &str, scope: &str) -> Option<String> {
        if let Some(abs) = name.strip_prefix('.') {
            return self.types.contains_key(abs).then(|| abs.to_string());
        }
        let mut s = scope.to_string();
        loop {
            let c = qualify(&s, name);
            if self.types.contains_key(&c) {
                return Some(c);
            }
            if s.is_empty() {
                return None;
            }
            s = s.rfind('.').map_or(String::new(), |i| s[..i].to_string());
        }
    }

    fn kind(&self, name: &str, scope: &str) -> Result<Kind, String> {
        let full = self.resolve(name, scope).ok_or_else(|| format!("the type `{name}` is not declared"))?;
        Ok(self.types[&full].clone())
    }

    fn message(&mut self, m: &Message, cyclic: bool) -> Result<(), String> {
        let Kind::Message(name) = self.types[&m.full].clone() else { unreachable!() };
        let scope = m.full.as_str();
        let mut params = Vec::new();
        let mut writes = Vec::new();
        let mut reads = Vec::new();
        let mut locals = Vec::new();
        let mut args = Vec::new();
        let mut used = HashSet::new();
        let modifier = if cyclic { "pub let" } else { "pub" };
        // Each oneof: its enum, field, and the variants' writes.
        let mut oneof_names = Vec::new();
        let mut oneof_variants: Vec<Vec<String>> = vec![Vec::new(); m.oneofs.len()];
        let mut oneof_writes: Vec<Vec<String>> = vec![Vec::new(); m.oneofs.len()];
        for o in &m.oneofs {
            let mut fname = field_name(o);
            while !used.insert(fname.clone()) {
                fname.push('_');
            }
            let ty = format!("{name}{}", type_name(o, ""));
            oneof_names.push((fname, ty));
        }
        let mut oneof_done = vec![false; m.oneofs.len()];
        for f in &m.fields {
            let n = f.number;
            if let Some(o) = f.oneof {
                let (oname, oty) = oneof_names[o].clone();
                if !oneof_done[o] {
                    oneof_done[o] = true;
                    params.push(format!("    {modifier} {oname}: {oty}? = null"));
                    locals.push(format!("        var {oname}: {oty}? = null"));
                    args.push(oname.clone());
                }
                let variant = type_name(&f.name, "");
                let (ty, write, read) = match scalar(&f.ty) {
                    Some((ty, w, r, ..)) => {
                        (ty.to_string(), format!("w.{w}({n}, value, true)"), format!("r.{r}(tag)?"))
                    }
                    None => match self.kind(&f.ty, scope)? {
                        Kind::Message(t) => (
                            t.clone(),
                            format!("w.message({n}, value.encode())"),
                            format!("{t}.decode(r.message(tag)?)?"),
                        ),
                        Kind::Enum(t, first) => (
                            t.clone(),
                            format!("w.int({n}, value.raw, true)"),
                            format!("{t}.fromRaw(r.int32(tag)?) ?? {t}.{first}"),
                        ),
                    },
                };
                oneof_variants[o].push(format!("    {variant}(value: {ty})\n"));
                oneof_writes[o].push(format!("                {variant}(value) -> {{ {write} }}\n"));
                reads.push(format!(
                    "        }} else if field == {n} {{\n            {oname} = {oty}.{variant}({read})\n"
                ));
                continue;
            }
            let mut fname = field_name(&f.name);
            while !used.insert(fname.clone()) {
                fname.push('_');
            }
            args.push(fname.clone());
            if let Some(key) = &f.key {
                let (kt, kw, kr, ..) = scalar(key).ok_or_else(|| format!("a map key of type `{key}`"))?;
                let (vt, vw, vr) = match scalar(&f.ty) {
                    Some((t, w, r, ..)) => (t.to_string(), format!("e.{w}(2, value, true)"), format!("v = er.{r}(t)?")),
                    None => match self.kind(&f.ty, scope)? {
                        Kind::Message(t) => (
                            t.clone(),
                            "e.message(2, value.encode())".into(),
                            format!("v = {t}.decode(er.message(t)?)?"),
                        ),
                        Kind::Enum(t, first) => {
                            let _ = &first;
                            (
                                t.clone(),
                                "e.int(2, value.raw, true)".into(),
                                format!("v = {t}.fromRaw(er.int32(t)?) ?? v"),
                            )
                        }
                    },
                };
                let vdefault = match scalar(&f.ty) {
                    Some((.., d)) => d.to_string(),
                    None => match self.kind(&f.ty, scope)? {
                        Kind::Message(t) => format!("{t}()"),
                        Kind::Enum(t, first) => format!("{t}.{first}"),
                    },
                };
                let kdefault = scalar(key).map(|s| s.5).unwrap_or("0");
                params.push(format!("    {modifier} {fname}: Map<{kt}, {vt}> = Map()"));
                locals.push(format!("        var {fname} = Map<{kt}, {vt}>()"));
                writes.push(format!(
                    "        for (key, value) in {fname}.entries {{\n            let e = grpc.ProtoWriter()\n            e.{kw}(1, key, true)\n            {vw}\n            w.message({n}, e.toBytes())\n        }}\n"
                ));
                reads.push(format!(
                    "        }} else if field == {n} {{\n            let er = grpc.ProtoReader(r.message(tag)?)\n            var k = {kdefault}\n            var v = {vdefault}\n            while er.more() {{\n                let t = er.next()?\n                if t >> 3 == 1 {{\n                    k = er.{kr}(t)?\n                }} else if t >> 3 == 2 {{\n                    {vr}\n                }} else {{\n                    er.skip(t)?\n                }}\n            }}\n            {fname}.set(k, v)\n"
                ));
                continue;
            }
            match (scalar(&f.ty), f.label) {
                (Some((ty, w, r, pw, pr, _)), Label::Repeated) => {
                    params.push(format!("    {modifier} {fname}: List<{ty}> = []"));
                    locals.push(format!("        var {fname} = List<{ty}>()"));
                    if pw.is_empty() || f.unpacked {
                        writes.push(format!(
                            "        for value in {fname} {{\n            w.{w}({n}, value, true)\n        }}\n"
                        ));
                    } else {
                        writes.push(format!("        w.{pw}({n}, {fname})\n"));
                    }
                    if pr.is_empty() {
                        reads.push(format!(
                            "        }} else if field == {n} {{\n            {fname}.add(r.{r}(tag)?)\n"
                        ));
                    } else {
                        reads.push(format!(
                            "        }} else if field == {n} {{\n            {fname}.addAll(r.{pr}(tag)?)\n"
                        ));
                    }
                }
                (Some((ty, w, r, ..)), Label::Optional) => {
                    params.push(format!("    {modifier} {fname}: {ty}? = null"));
                    locals.push(format!("        var {fname}: {ty}? = null"));
                    writes.push(format!(
                        "        let {fname}Set = {fname}\n        if {fname}Set != null {{\n            w.{w}({n}, {fname}Set, true)\n        }}\n"
                    ));
                    reads.push(format!("        }} else if field == {n} {{\n            {fname} = r.{r}(tag)?\n"));
                }
                (Some((ty, w, r, _, _, d)), Label::Plain) => {
                    params.push(format!("    {modifier} {fname}: {ty} = {d}"));
                    locals.push(format!("        var {fname}: {ty} = {d}"));
                    writes.push(format!("        w.{w}({n}, {fname})\n"));
                    reads.push(format!("        }} else if field == {n} {{\n            {fname} = r.{r}(tag)?\n"));
                }
                (None, label) => match self.kind(&f.ty, scope)? {
                    Kind::Message(t) => {
                        if label == Label::Repeated {
                            params.push(format!("    {modifier} {fname}: List<{t}> = []"));
                            locals.push(format!("        var {fname} = List<{t}>()"));
                            writes.push(format!(
                                "        for value in {fname} {{\n            w.message({n}, value.encode())\n        }}\n"
                            ));
                            reads.push(format!(
                                "        }} else if field == {n} {{\n            {fname}.add({t}.decode(r.message(tag)?)?)\n"
                            ));
                        } else {
                            params.push(format!("    {modifier} {fname}: {t}? = null"));
                            locals.push(format!("        var {fname}: {t}? = null"));
                            writes.push(format!(
                                "        let {fname}Set = {fname}\n        if {fname}Set != null {{\n            w.message({n}, {fname}Set.encode())\n        }}\n"
                            ));
                            reads.push(format!(
                                "        }} else if field == {n} {{\n            {fname} = {t}.decode(r.message(tag)?)?\n"
                            ));
                        }
                    }
                    Kind::Enum(t, first) => match label {
                        Label::Repeated => {
                            params.push(format!("    {modifier} {fname}: List<{t}> = []"));
                            locals.push(format!("        var {fname} = List<{t}>()"));
                            writes.push(format!("        w.ints({n}, {fname}.map {{ v -> v.raw }})\n"));
                            reads.push(format!(
                                "        }} else if field == {n} {{\n            for v in r.int32s(tag)? {{\n                {fname}.add({t}.fromRaw(v) ?? {t}.{first})\n            }}\n"
                            ));
                        }
                        Label::Optional => {
                            params.push(format!("    {modifier} {fname}: {t}? = null"));
                            locals.push(format!("        var {fname}: {t}? = null"));
                            writes.push(format!(
                                "        let {fname}Set = {fname}\n        if {fname}Set != null {{\n            w.int({n}, {fname}Set.raw, true)\n        }}\n"
                            ));
                            reads.push(format!(
                                "        }} else if field == {n} {{\n            {fname} = {t}.fromRaw(r.int32(tag)?) ?? {t}.{first}\n"
                            ));
                        }
                        Label::Plain => {
                            params.push(format!("    {modifier} {fname}: {t} = {t}.{first}"));
                            locals.push(format!("        var {fname}: {t} = {t}.{first}"));
                            writes.push(format!("        w.int({n}, {fname}.raw)\n"));
                            reads.push(format!(
                                "        }} else if field == {n} {{\n            {fname} = {t}.fromRaw(r.int32(tag)?) ?? {t}.{first}\n"
                            ));
                        }
                    },
                },
            }
        }
        for (o, (oname, oty)) in oneof_names.iter().enumerate() {
            self.out.push_str(&format!(
                "// One of the fields of `{}`'s oneof `{}`.\npub enum {oty} {{\n{}}}\n\n",
                name,
                m.oneofs[o],
                oneof_variants[o].concat()
            ));
            writes.push(format!(
                "        let {oname}Set = {oname}\n        if {oname}Set != null {{\n            match {oname}Set {{\n{}            }}\n        }}\n",
                oneof_writes[o].concat()
            ));
        }
        let kind = if cyclic { "class" } else { "value" };
        let fields = if params.is_empty() { String::new() } else { format!("\n{}\n", params.join(",\n")) };
        let mut text = format!("// The message `{}`.\npub {kind} {name}({fields}) {{\n", m.full);
        text.push_str(&format!(
            "    // The message in the Protocol Buffers wire format.\n    pub fun encode(): Bytes {{\n        let w = grpc.ProtoWriter()\n{}        return w.toBytes()\n    }}\n\n",
            writes.concat()
        ));
        let reads = if reads.is_empty() {
            "        r.skip(r.next()?)?\n".to_string()
        } else {
            let mut body =
                String::from("        let tag = r.next()?\n        let field = tag >> 3\n        if false {\n");
            for r in &reads {
                body.push_str(r);
            }
            body.push_str("        } else {\n            r.skip(tag)?\n        }\n");
            body
        };
        let indented: String = reads.lines().map(|l| format!("    {l}\n")).collect();
        let locals: String = locals.iter().map(|l| format!("{l}\n")).collect();
        text.push_str(&format!(
            "    // The message that `data` holds; fields it does not know are passed over.\n    pub static fun decode(data: Bytes): Result<{name}, grpc.ProtoError> {{\n        let r = grpc.ProtoReader(data)\n{locals}        while r.more() {{\n{indented}        }}\n        return Ok({name}({}))\n    }}\n}}\n\n",
            args.join(", ")
        ));
        self.out.push_str(&text);
        Ok(())
    }
}

/// Whether message `m` contains itself, through its fields.
fn cyclic(m: &Message, by_name: &HashMap<String, &Message>, g: &Gen) -> bool {
    let mut seen = HashSet::new();
    let mut todo: Vec<(String, String)> = m.fields.iter().map(|f| (f.ty.clone(), m.full.clone())).collect();
    while let Some((ty, scope)) = todo.pop() {
        let Some(full) = g.resolve(&ty, &scope) else { continue };
        if full == m.full {
            return true;
        }
        if seen.insert(full.clone())
            && let Some(inner) = by_name.get(&full)
        {
            todo.extend(inner.fields.iter().map(|f| (f.ty.clone(), inner.full.clone())));
        }
    }
    false
}

fn generate(files: &[ProtoFile], target: &str) -> Result<String, String> {
    let package = files.first().map(|f| f.package.clone()).unwrap_or_default();
    let mut g = Gen { types: HashMap::new(), out: String::new() };
    let mut messages = Vec::new();
    let mut enums = Vec::new();
    for f in files {
        let mut ms = Vec::new();
        all_messages(&f.messages, &mut ms);
        all_enums(&ms, &f.enums, &mut enums);
        messages.extend(ms);
    }
    let mut taken = HashSet::new();
    for m in &messages {
        let name = type_name(&m.full, &package);
        if !taken.insert(name.clone()) {
            return Err(format!("two types are named `{name}` once nested names are joined"));
        }
        g.types.insert(m.full.clone(), Kind::Message(name));
    }
    for e in &enums {
        let name = type_name(&e.full, &package);
        if !taken.insert(name.clone()) {
            return Err(format!("two types are named `{name}` once nested names are joined"));
        }
        let short = e.full.rsplit('.').next().unwrap_or(&e.full);
        let first = e
            .values
            .first()
            .map(|(v, _)| variant_name(v, short))
            .ok_or(format!("the enum `{}` has no values", e.full))?;
        g.types.insert(e.full.clone(), Kind::Enum(name, first));
    }
    g.out.push_str(&format!(
        "// Generated from the Protocol Buffers file \"{target}\"{} (chapter 24.5).\n// Edit the file, not this one.\n\nimport grpc\n{}\n",
        if package.is_empty() { String::new() } else { format!(", package `{package}`") },
        if files.iter().any(|f| !f.services.is_empty()) { "import http\n" } else { "" }
    ));
    let mut reflection = String::new();
    if files.iter().any(|f| !f.services.is_empty()) {
        let mut set = String::new();
        let mut services = Vec::new();
        for (i, f) in files.iter().enumerate() {
            let d = g.file_descriptor(f)?;
            let mut names = Vec::new();
            symbols(f, &mut names);
            let names: Vec<String> = names.iter().map(|n| format!("\"{n}\"")).collect();
            set.push_str(&format!(
                "        grpc.FileDescriptor(\"{}\", Bytes.fromHex(\"{}\") ?? Bytes.empty(), [{}]){}\n",
                f.name,
                hex(&d),
                names.join(", "),
                if i + 1 < files.len() { "," } else { "" }
            ));
            services.extend(f.services.iter().map(|s| format!("\"{}\"", s.full)));
        }
        g.out.push_str(&format!(
            "// The files of this package and the files they import, described for reflection.\npub fun descriptors(): grpc.Descriptors = grpc.Descriptors([\n{set}    ], [{}])\n\n",
            services.join(", ")
        ));
        reflection.push_str("\n        .stream(\"POST\", \"/grpc.reflection.v1.ServerReflection/ServerReflectionInfo\") { exchange -> grpc.serveStream(exchange) { ins -> grpc.reflection(ins, descriptors()) } }");
        reflection.push_str("\n        .stream(\"POST\", \"/grpc.reflection.v1alpha.ServerReflection/ServerReflectionInfo\") { exchange -> grpc.serveStream(exchange) { ins -> grpc.reflection(ins, descriptors()) } }");
    }
    for e in &enums {
        let Kind::Enum(name, _) = g.types[&e.full].clone() else { unreachable!() };
        let short = e.full.rsplit('.').next().unwrap_or(&e.full);
        let mut used = HashSet::new();
        let mut values = String::new();
        for (v, n) in &e.values {
            let mut vn = variant_name(v, short);
            if !used.insert(vn.clone()) {
                // An alias of an earlier number keeps that variant.
                vn = format!("{vn}{n}");
                used.insert(vn.clone());
                continue;
            }
            values.push_str(&format!("    {vn} = {n}\n"));
        }
        g.out.push_str(&format!("// The enum `{}`.\npub enum {name}: Int {{\n{values}}}\n\n", e.full));
    }
    let by_name: HashMap<String, &Message> = messages.iter().map(|m| (m.full.clone(), *m)).collect();
    for m in &messages {
        let c = cyclic(m, &by_name, &g);
        g.message(m, c)?;
    }
    for f in files {
        for s in &f.services {
            let mut methods = String::new();
            let mut client = String::new();
            let mut routes = String::new();
            let tname = type_name(&s.name, "");
            for r in &s.rpcs {
                let input = match g.kind(&r.input, &f.package)? {
                    Kind::Message(t) => t,
                    Kind::Enum(..) => return Err(format!("`{}` takes an enum", r.name)),
                };
                let output = match g.kind(&r.output, &f.package)? {
                    Kind::Message(t) => t,
                    Kind::Enum(..) => return Err(format!("`{}` returns an enum", r.name)),
                };
                let path = format!("/{}/{}", s.full, r.name);
                let fname = field_name(&r.name);
                let (ins, outs) = (r.input_stream, r.output_stream);
                let param =
                    if ins { format!("requests: Seq<{input}, any Error>") } else { format!("request: {input}") };
                let ret = if outs { format!("Seq<{output}, any Error>") } else { format!("Result<{output}>") };
                if !ins && !outs {
                    client.push_str(&format!(
                        "    pub fun {fname}(request: {input}): Result<{output}> {{\n        let out = grpc.callOn(connection, target, \"{path}\", request.encode(), metadata, timeout)?\n        return Ok({output}.decode(out)?)\n    }}\n"
                    ));
                    routes.push_str(&format!(
                        "\n        .route(\"POST\", \"{path}\") {{ request -> grpc.answer(request) {{ body -> Ok((service.{fname}({input}.decode(body)?)?).encode()) }} }}"
                    ));
                } else {
                    // Streams are sequences, each message sent and read as
                    // it comes (24.5).
                    let sent = if ins {
                        "grpc.encodedAll(requests) { r -> r.encode() }".to_string()
                    } else {
                        "grpc.single(request.encode())".to_string()
                    };
                    let call = format!("grpc.streamOn(connection, target, \"{path}\", {sent}, metadata, timeout)");
                    let back = if outs {
                        format!("        return grpc.decodedAll({call}) {{ b -> {output}.decode(b) }}\n")
                    } else {
                        format!("        return grpc.onlyOf({call}) {{ b -> {output}.decode(b) }}\n")
                    };
                    client.push_str(&format!("    pub fun {fname}({param}): {ret} {{\n{back}    }}\n"));
                    let reply = |arg: &str| {
                        if outs {
                            format!("grpc.encodedAll(service.{fname}({arg})) {{ o -> o.encode() }}")
                        } else {
                            format!("grpc.singleEncoded(service.{fname}({arg})) {{ o -> o.encode() }}")
                        }
                    };
                    let body = if ins {
                        reply(&format!("grpc.decodedAll(ins) {{ b -> {input}.decode(b) }}"))
                    } else {
                        format!("grpc.withFirst(ins, {{ b -> {input}.decode(b) }}) {{ r: {input} -> {} }}", reply("r"))
                    };
                    routes.push_str(&format!(
                        "\n        .stream(\"POST\", \"{path}\") {{ exchange -> grpc.serveStream(exchange, {}) {{ ins -> {body} }} }}",
                        !ins
                    ));
                }
                let kind = match (ins, outs) {
                    (false, false) => "",
                    (false, true) => ", streaming its responses",
                    (true, false) => ", streaming its requests",
                    (true, true) => ", streaming both ways",
                };
                methods.push_str(&format!(
                    "    // `rpc {}` of `{}`{kind}.\n    fun {fname}({param}): {ret}\n",
                    r.name, s.full
                ));
            }
            g.out.push_str(&format!("// The service `{}`.\npub trait {tname} {{\n{methods}}}\n\n", s.full));
            g.out.push_str(&format!(
                "// Calls `{}` on the server at `target`, on one kept connection: `http://host:port` for HTTP/2 in the clear, `https://` over TLS.\npub class {tname}Client(pub target: String, pub metadata: http.Headers = http.Headers(), pub timeout: Duration? = null) : {tname}, Closeable {{\n    // One HTTP/2 connection, kept for every call.\n    internal let connection = http.Client(priorKnowledge = true)\n\n    // How many connections it opened.\n    pub fun opened(): Int = connection.opened\n\n    // Close its connection.\n    pub fun close() {{\n        connection.close()\n    }}\n\n{client}}}\n\n",
                s.full
            ));
            let lower = field_name(&tname);
            g.out.push_str(&format!(
                "// The routes that serve `{}` from `service`, for `http.Server.serve`, with health checking and reflection.\npub fun {lower}Router<S: {tname}>(service: S): http.Router {{\n    return http.Router(){routes}\n        .route(\"POST\", \"/grpc.health.v1.Health/Check\") {{ request -> grpc.health(request) }}{reflection}\n}}\n\n",
                s.full
            ));
        }
    }
    Ok(g.out)
}

// ---------------------------------------------------------------------
// Descriptors, for reflection: each file as a `FileDescriptorProto` in the
// binary format, as `protoc` would describe it.

fn put_varint(out: &mut Vec<u8>, mut v: u64) {
    while v >= 0x80 {
        out.push((v as u8) | 0x80);
        v >>= 7;
    }
    out.push(v as u8);
}

fn put_tag(out: &mut Vec<u8>, field: u64, wire: u64) {
    put_varint(out, (field << 3) | wire);
}

fn put_int(out: &mut Vec<u8>, field: u64, v: i64) {
    put_tag(out, field, 0);
    put_varint(out, v as u64);
}

fn put_bytes(out: &mut Vec<u8>, field: u64, b: &[u8]) {
    put_tag(out, field, 2);
    put_varint(out, b.len() as u64);
    out.extend_from_slice(b);
}

/// The JSON name `protoc` gives a field: underscores dropped, the letter
/// after each one upper-cased.
fn json_name(name: &str) -> String {
    let mut out = String::new();
    let mut up = false;
    for c in name.chars() {
        if c == '_' {
            up = true;
        } else if up {
            out.extend(c.to_uppercase());
            up = false;
        } else {
            out.push(c);
        }
    }
    out
}

/// The name of a map field's entry type: `my_map` is `MyMapEntry`.
fn entry_name(field: &str) -> String {
    let mut out = String::new();
    let mut up = true;
    for c in field.chars() {
        if c == '_' {
            up = true;
        } else if up {
            out.extend(c.to_uppercase());
            up = false;
        } else {
            out.push(c);
        }
    }
    out + "Entry"
}

/// `FieldDescriptorProto.Type` of a scalar.
fn scalar_number(ty: &str) -> Option<i64> {
    Some(match ty {
        "double" => 1,
        "float" => 2,
        "int64" => 3,
        "uint64" => 4,
        "int32" => 5,
        "fixed64" => 6,
        "fixed32" => 7,
        "bool" => 8,
        "string" => 9,
        "bytes" => 12,
        "uint32" => 13,
        "sfixed32" => 15,
        "sfixed64" => 16,
        "sint32" => 17,
        "sint64" => 18,
        _ => return None,
    })
}

impl Gen {
    /// A field's type and type name, `type_name` fully qualified with a
    /// leading dot.
    fn field_type(&self, ty: &str, scope: &str) -> Result<(i64, Option<String>), String> {
        if let Some(n) = scalar_number(ty) {
            return Ok((n, None));
        }
        let full = self.resolve(ty, scope).ok_or_else(|| format!("the type `{ty}` is not declared"))?;
        let n = match self.types[&full] {
            Kind::Message(_) => 11,
            Kind::Enum(..) => 14,
        };
        Ok((n, Some(format!(".{full}"))))
    }

    fn field_descriptor(&self, name: &str, number: i64, label: i64, ty: &str, scope: &str) -> Result<Vec<u8>, String> {
        let mut f = Vec::new();
        put_bytes(&mut f, 1, name.as_bytes());
        put_int(&mut f, 3, number);
        put_int(&mut f, 4, label);
        let (t, type_name) = self.field_type(ty, scope)?;
        put_int(&mut f, 5, t);
        if let Some(n) = type_name {
            put_bytes(&mut f, 6, n.as_bytes());
        }
        Ok(f)
    }

    fn message_descriptor(&self, m: &Message, proto2: bool) -> Result<Vec<u8>, String> {
        let mut out = Vec::new();
        let short = m.full.rsplit('.').next().unwrap_or(&m.full);
        put_bytes(&mut out, 1, short.as_bytes());
        let mut entries = Vec::new();
        // proto3's `optional` fields each get a oneof of their own, after
        // the written ones.
        let mut synthetic = Vec::new();
        for field in &m.fields {
            let mut f = if let Some(key) = &field.key {
                let entry = entry_name(&field.name);
                let mut e = Vec::new();
                put_bytes(&mut e, 1, entry.as_bytes());
                put_bytes(&mut e, 2, &self.field_descriptor("key", 1, 1, key, &m.full)?);
                put_bytes(&mut e, 2, &self.field_descriptor("value", 2, 1, &field.ty, &m.full)?);
                let mut options = Vec::new();
                put_int(&mut options, 7, 1);
                put_bytes(&mut e, 7, &options);
                entries.push(e);
                let mut f = Vec::new();
                put_bytes(&mut f, 1, field.name.as_bytes());
                put_int(&mut f, 3, field.number);
                put_int(&mut f, 4, 3);
                put_int(&mut f, 5, 11);
                put_bytes(&mut f, 6, format!(".{}.{entry}", m.full).as_bytes());
                f
            } else {
                let label = if field.label == Label::Repeated { 3 } else { 1 };
                self.field_descriptor(&field.name, field.number, label, &field.ty, &m.full)?
            };
            if let Some(i) = field.oneof {
                put_int(&mut f, 9, i as i64);
            } else if field.label == Label::Optional && !proto2 {
                put_int(&mut f, 9, (m.oneofs.len() + synthetic.len()) as i64);
                synthetic.push(format!("_{}", field.name));
            }
            put_bytes(&mut f, 10, json_name(&field.name).as_bytes());
            if field.label == Label::Optional && !proto2 && field.oneof.is_none() {
                put_int(&mut f, 17, 1);
            }
            if field.unpacked {
                let mut options = Vec::new();
                put_int(&mut options, 2, 0);
                put_bytes(&mut f, 8, &options);
            }
            put_bytes(&mut out, 2, &f);
        }
        for inner in &m.messages {
            put_bytes(&mut out, 3, &self.message_descriptor(inner, proto2)?);
        }
        for e in &entries {
            put_bytes(&mut out, 3, e);
        }
        for e in &m.enums {
            put_bytes(&mut out, 4, &enum_descriptor(e));
        }
        for o in m.oneofs.iter().chain(synthetic.iter()) {
            let mut d = Vec::new();
            put_bytes(&mut d, 1, o.as_bytes());
            put_bytes(&mut out, 8, &d);
        }
        Ok(out)
    }

    fn file_descriptor(&self, f: &ProtoFile) -> Result<Vec<u8>, String> {
        let mut out = Vec::new();
        put_bytes(&mut out, 1, f.name.as_bytes());
        if !f.package.is_empty() {
            put_bytes(&mut out, 2, f.package.as_bytes());
        }
        for i in &f.imports {
            put_bytes(&mut out, 3, i.as_bytes());
        }
        for m in &f.messages {
            put_bytes(&mut out, 4, &self.message_descriptor(m, f.proto2)?);
        }
        for e in &f.enums {
            put_bytes(&mut out, 5, &enum_descriptor(e));
        }
        for s in &f.services {
            let mut d = Vec::new();
            put_bytes(&mut d, 1, s.name.as_bytes());
            for r in &s.rpcs {
                let mut m = Vec::new();
                put_bytes(&mut m, 1, r.name.as_bytes());
                for (field, ty) in [(2, &r.input), (3, &r.output)] {
                    let full =
                        self.resolve(ty, &f.package).ok_or_else(|| format!("the type `{ty}` is not declared"))?;
                    put_bytes(&mut m, field, format!(".{full}").as_bytes());
                }
                if r.input_stream {
                    put_int(&mut m, 5, 1);
                }
                if r.output_stream {
                    put_int(&mut m, 6, 1);
                }
                put_bytes(&mut d, 2, &m);
            }
            put_bytes(&mut out, 6, &d);
        }
        put_bytes(&mut out, 12, if f.proto2 { b"proto2" } else { b"proto3" });
        Ok(out)
    }
}

fn enum_descriptor(e: &Enum) -> Vec<u8> {
    let mut out = Vec::new();
    let short = e.full.rsplit('.').next().unwrap_or(&e.full);
    put_bytes(&mut out, 1, short.as_bytes());
    for (name, number) in &e.values {
        let mut v = Vec::new();
        put_bytes(&mut v, 1, name.as_bytes());
        put_int(&mut v, 2, *number);
        put_bytes(&mut out, 2, &v);
    }
    out
}

/// Every name a file declares, for `file_containing_symbol`: its
/// messages, enums, services and methods, fully qualified.
fn symbols(f: &ProtoFile, out: &mut Vec<String>) {
    fn message(m: &Message, out: &mut Vec<String>) {
        out.push(m.full.clone());
        for inner in &m.messages {
            message(inner, out);
        }
        for e in &m.enums {
            out.push(e.full.clone());
        }
    }
    for m in &f.messages {
        message(m, out);
    }
    for e in &f.enums {
        out.push(e.full.clone());
    }
    for s in &f.services {
        out.push(s.full.clone());
        for r in &s.rpcs {
            out.push(format!("{}.{}", s.full, r.name));
        }
    }
}

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_becomes_types() {
        let file = parse(
            "syntax = \"proto3\";\npackage shop.v1;\n// c\nmessage Order {\n  string id = 1;\n  repeated Line lines = 2;\n  Status status = 3;\n  map<string, int64> tags = 4;\n  oneof payment { string card = 5; int64 cash = 6; }\n  message Line { string sku = 1; int32 quantity = 2 [packed = false]; }\n  enum Status { STATUS_UNSPECIFIED = 0; STATUS_PLACED = 1; }\n}\nservice Shop { rpc Place (Order) returns (Order); rpc Watch (Order) returns (stream Order) {} }\n",
        )
        .unwrap();
        let out = generate(&[file], "shop.proto").unwrap();
        assert!(out.contains("pub enum OrderStatus: Int {\n    Unspecified = 0\n    Placed = 1\n}"), "{out}");
        assert!(out.contains("pub lines: List<OrderLine> = []"), "{out}");
        assert!(out.contains("fun place(request: Order): Result<Order>"), "{out}");
        assert_eq!(field_name("order_id"), "orderId");
        assert_eq!(variant_name("PLACED", "Status"), "Placed");
    }
}
