// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! The bridge generator of `import rust` (chapter 15.4), shared by both
//! compilers: `dovy` (crates/dovy_cli/src/rustbridge.rs) and `dovyc`
//! (compiler/src/driver/rustbridge.dovy) build it once with `rustc` and
//! run it on the rustdoc JSON of each imported crate.
//!
//! `rustbridge-gen -out DIR TARGET...`, each TARGET `path=package=json`
//! (`textkit::geo=__rust_textkit__geo=/…/textkit.json`), writes
//! `DIR/lib.rs`, the bridge crate's source: one `extern "C"` function per
//! bound item, which catches panics and passes values in 8-byte slots;
//! and `DIR/<package>.dovy` for each target, the Dovy package that calls
//! those functions through `@Foreign` declarations. What cannot cross yet
//! is listed at the end of the package.
//!
//! It has no dependencies, so that it builds offline with the toolchain
//! alone: the JSON reader below is its own.

use std::collections::BTreeMap;
use std::fmt::Write as _;

// ------------------------------------------------------------------ JSON

#[derive(Debug, Clone)]
enum Json {
    Null,
    Bool(bool),
    Num(f64),
    Str(String),
    Arr(Vec<Json>),
    Obj(Vec<(String, Json)>),
}

impl Json {
    fn get(&self, key: &str) -> Option<&Json> {
        match self {
            Json::Obj(items) => items.iter().find(|(k, _)| k == key).map(|(_, v)| v),
            _ => None,
        }
    }
    fn str(&self) -> Option<&str> {
        match self {
            Json::Str(s) => Some(s),
            _ => None,
        }
    }
    fn arr(&self) -> &[Json] {
        match self {
            Json::Arr(a) => a,
            _ => &[],
        }
    }
    fn is_null(&self) -> bool {
        matches!(self, Json::Null)
    }
    fn bool(&self) -> bool {
        matches!(self, Json::Bool(true))
    }
    /// An id: a number in format 57, a string in older formats.
    fn id(&self) -> String {
        match self {
            Json::Num(n) => format!("{}", *n as i64),
            Json::Str(s) => s.clone(),
            _ => String::new(),
        }
    }
    /// The single key and value of an object such as `{"primitive": "i32"}`.
    fn variant(&self) -> Option<(&str, &Json)> {
        match self {
            Json::Obj(items) if items.len() == 1 => Some((items[0].0.as_str(), &items[0].1)),
            Json::Str(s) => Some((s.as_str(), &Json::Null)),
            _ => None,
        }
    }
}

struct Reader<'a> {
    b: &'a [u8],
    at: usize,
}

impl Reader<'_> {
    fn ws(&mut self) {
        while self.at < self.b.len() && matches!(self.b[self.at], b' ' | b'\n' | b'\r' | b'\t') {
            self.at += 1;
        }
    }
    fn err<T>(&self, what: &str) -> Result<T, String> {
        Err(format!("rustdoc JSON: {what} at byte {}", self.at))
    }
    fn value(&mut self) -> Result<Json, String> {
        self.ws();
        let Some(&c) = self.b.get(self.at) else { return self.err("unexpected end") };
        match c {
            b'{' => {
                self.at += 1;
                let mut items = Vec::new();
                loop {
                    self.ws();
                    if self.b.get(self.at) == Some(&b'}') {
                        self.at += 1;
                        return Ok(Json::Obj(items));
                    }
                    let Json::Str(k) = self.value()? else { return self.err("expected a key") };
                    self.ws();
                    if self.b.get(self.at) != Some(&b':') {
                        return self.err("expected `:`");
                    }
                    self.at += 1;
                    let v = self.value()?;
                    items.push((k, v));
                    self.ws();
                    match self.b.get(self.at) {
                        Some(b',') => self.at += 1,
                        Some(b'}') => {}
                        _ => return self.err("expected `,` or `}`"),
                    }
                }
            }
            b'[' => {
                self.at += 1;
                let mut items = Vec::new();
                loop {
                    self.ws();
                    if self.b.get(self.at) == Some(&b']') {
                        self.at += 1;
                        return Ok(Json::Arr(items));
                    }
                    items.push(self.value()?);
                    self.ws();
                    match self.b.get(self.at) {
                        Some(b',') => self.at += 1,
                        Some(b']') => {}
                        _ => return self.err("expected `,` or `]`"),
                    }
                }
            }
            b'"' => {
                self.at += 1;
                let mut out: Vec<u8> = Vec::new();
                loop {
                    let Some(&c) = self.b.get(self.at) else { return self.err("unterminated string") };
                    self.at += 1;
                    match c {
                        b'"' => break,
                        b'\\' => {
                            let Some(&e) = self.b.get(self.at) else { return self.err("bad escape") };
                            self.at += 1;
                            match e {
                                b'n' => out.push(b'\n'),
                                b't' => out.push(b'\t'),
                                b'r' => out.push(b'\r'),
                                b'b' => out.push(8),
                                b'f' => out.push(12),
                                b'u' => {
                                    let mut code = self.hex4()?;
                                    if (0xD800..0xDC00).contains(&code) && self.b.get(self.at) == Some(&b'\\') {
                                        self.at += 2;
                                        let low = self.hex4()?;
                                        code = 0x10000 + ((code - 0xD800) << 10) + (low - 0xDC00);
                                    }
                                    let ch = char::from_u32(code).unwrap_or('\u{fffd}');
                                    let mut buf = [0u8; 4];
                                    out.extend_from_slice(ch.encode_utf8(&mut buf).as_bytes());
                                }
                                other => out.push(other),
                            }
                        }
                        _ => out.push(c),
                    }
                }
                Ok(Json::Str(String::from_utf8_lossy(&out).into_owned()))
            }
            b't' if self.b[self.at..].starts_with(b"true") => {
                self.at += 4;
                Ok(Json::Bool(true))
            }
            b'f' if self.b[self.at..].starts_with(b"false") => {
                self.at += 5;
                Ok(Json::Bool(false))
            }
            b'n' if self.b[self.at..].starts_with(b"null") => {
                self.at += 4;
                Ok(Json::Null)
            }
            _ => {
                let start = self.at;
                while self.at < self.b.len() && matches!(self.b[self.at], b'-' | b'+' | b'.' | b'e' | b'E' | b'0'..=b'9') {
                    self.at += 1;
                }
                let text = std::str::from_utf8(&self.b[start..self.at]).unwrap_or("");
                match text.parse::<f64>() {
                    Ok(n) => Ok(Json::Num(n)),
                    Err(_) => self.err("unexpected character"),
                }
            }
        }
    }
    fn hex4(&mut self) -> Result<u32, String> {
        let s = self.b.get(self.at..self.at + 4).and_then(|s| std::str::from_utf8(s).ok());
        let Some(v) = s.and_then(|s| u32::from_str_radix(s, 16).ok()) else { return self.err("bad \\u escape") };
        self.at += 4;
        Ok(v)
    }
}

fn parse(text: &str) -> Result<Json, String> {
    Reader { b: text.as_bytes(), at: 0 }.value()
}

// ------------------------------------------------------------- the types

/// How a Rust type crosses the bridge.
#[derive(Debug, Clone, PartialEq)]
enum Ty {
    /// A number: its Rust name, its Dovy name, and whether it is `isize`
    /// or `usize`, which Dovy sees as `Int`.
    Num { rust: String, dovy: String },
    Size { rust: String },
    Bool,
    Char,
    /// `&str` as a parameter.
    Str,
    /// `&String` as a parameter.
    StrRef,
    /// `String`.
    Owned,
    Unit,
    Option(Box<Ty>),
    Result(Box<Ty>, String),
}

impl Ty {
    fn dovy(&self) -> String {
        match self {
            Ty::Num { dovy, .. } => dovy.clone(),
            Ty::Size { .. } => "Int".into(),
            Ty::Bool => "Bool".into(),
            Ty::Char => "Char".into(),
            Ty::Str | Ty::StrRef | Ty::Owned => "String".into(),
            Ty::Unit => "Unit".into(),
            Ty::Option(t) => format!("{}?", t.dovy()),
            Ty::Result(t, _) => format!("Result<{}, rustbridge.RustError>", t.dovy()),
        }
    }
    /// The slots a result of this type takes.
    fn slots(&self) -> usize {
        match self {
            Ty::Str | Ty::StrRef | Ty::Owned => 2,
            Ty::Unit => 0,
            Ty::Option(t) => 1 + t.slots(),
            Ty::Result(t, _) => t.slots().max(4),
            _ => 1,
        }
    }
}

/// Rust's numbers and their Dovy names.
fn number(name: &str) -> Option<Ty> {
    let dovy = match name {
        "i8" | "i16" | "i32" | "u8" | "u16" | "u32" | "u64" | "f32" | "f64" => name,
        "i64" => "Int",
        "isize" | "usize" => return Some(Ty::Size { rust: name.into() }),
        "bool" => return Some(Ty::Bool),
        "char" => return Some(Ty::Char),
        _ => return None,
    };
    Some(Ty::Num { rust: name.into(), dovy: dovy.into() })
}

/// The last segment of a path: `String` of `std::string::String`.
/// The path a `resolved_path` names: `path` in rustdoc's newer formats
/// (57 with Rust 1.97), `name` in older ones (37 with Rust 1.85).
fn path_of(rp: &Json) -> Option<&str> {
    rp.get("path").or_else(|| rp.get("name")).and_then(Json::str)
}

fn last(path: &str) -> &str {
    path.rsplit("::").next().unwrap_or(path)
}

/// The type arguments of a `resolved_path`.
fn type_args(rp: &Json) -> Vec<&Json> {
    let Some(ab) = rp.get("args").and_then(|a| a.get("angle_bracketed")) else { return Vec::new() };
    ab.get("args").map(|a| a.arr()).unwrap_or(&[]).iter().filter_map(|a| a.get("type")).collect()
}

/// A short Rust spelling of a type, for messages.
fn show(t: &Json) -> String {
    match t.variant() {
        Some(("primitive", p)) => p.str().unwrap_or("?").into(),
        Some(("generic", g)) => g.str().unwrap_or("?").into(),
        Some(("borrowed_ref", r)) => {
            let m = if r.get("is_mutable").is_some_and(Json::bool) { "mut " } else { "" };
            format!("&{m}{}", r.get("type").map(show).unwrap_or_default())
        }
        Some(("resolved_path", rp)) => {
            let name = last(path_of(rp).unwrap_or("?")).to_string();
            let args = type_args(rp);
            if args.is_empty() { name } else { format!("{name}<{}>", args.iter().map(|a| show(a)).collect::<Vec<_>>().join(", ")) }
        }
        Some(("tuple", items)) => format!("({})", items.arr().iter().map(show).collect::<Vec<_>>().join(", ")),
        Some(("slice", s)) => format!("[{}]", show(s)),
        Some(("array", a)) => format!("[{}; {}]", a.get("type").map(show).unwrap_or_default(), a.get("len").and_then(Json::str).unwrap_or("?")),
        Some(("dyn_trait", _)) => "dyn Trait".into(),
        Some(("impl_trait", _)) => "impl Trait".into(),
        Some(("raw_pointer", _)) => "a raw pointer".into(),
        Some(("function_pointer", _)) => "fn(...)".into(),
        Some((k, _)) => k.into(),
        None => "?".into(),
    }
}

/// How a parameter of type `t` crosses, or why it cannot yet.
fn param(t: &Json) -> Result<Ty, String> {
    match t.variant() {
        Some(("primitive", p)) => number(p.str().unwrap_or("")).ok_or_else(|| format!("the Rust type `{}`", show(t))),
        Some(("borrowed_ref", r)) if !r.get("is_mutable").is_some_and(Json::bool) => {
            let inner = r.get("type").unwrap_or(&Json::Null);
            match inner.variant() {
                Some(("primitive", p)) if p.str() == Some("str") => Ok(Ty::Str),
                Some(("resolved_path", rp)) if last(path_of(rp).unwrap_or("")) == "String" => Ok(Ty::StrRef),
                _ => Err(format!("the Rust type `{}`", show(t))),
            }
        }
        Some(("resolved_path", rp)) if last(path_of(rp).unwrap_or("")) == "String" => Ok(Ty::Owned),
        _ => Err(format!("the Rust type `{}`", show(t))),
    }
}

/// How a result of type `t` (none: `()`) crosses, or why it cannot yet.
fn result(t: Option<&Json>) -> Result<Ty, String> {
    let Some(t) = t.filter(|t| !t.is_null()) else { return Ok(Ty::Unit) };
    match t.variant() {
        Some(("tuple", items)) if items.arr().is_empty() => Ok(Ty::Unit),
        Some(("primitive", p)) => number(p.str().unwrap_or("")).ok_or_else(|| format!("the Rust type `{}`", show(t))),
        Some(("resolved_path", rp)) => {
            let path = path_of(rp).unwrap_or("");
            let args = type_args(rp);
            match (last(path), args.as_slice()) {
                ("String", []) => Ok(Ty::Owned),
                ("Option", [inner]) => match result(Some(inner))? {
                    Ty::Unit | Ty::Option(_) | Ty::Result(..) => Err(format!("the Rust type `{}`", show(t))),
                    inner => Ok(Ty::Option(Box::new(inner))),
                },
                ("Result", [ok, err]) => match result(Some(ok))? {
                    Ty::Result(..) => Err(format!("the Rust type `{}`", show(t))),
                    ok => Ok(Ty::Result(Box::new(ok), show(err))),
                },
                _ => Err(format!("the Rust type `{}`", show(t))),
            }
        }
        _ => Err(format!("the Rust type `{}`", show(t))),
    }
}

// ------------------------------------------------------------- the output

/// Dovy's keywords, which a Rust name may be: such a name gets a `_`.
const KEYWORDS: &[&str] = &[
    "as", "async", "await", "break", "case", "catch", "class", "const", "continue", "do", "else", "enum", "extends", "false",
    "for", "fun", "get", "if", "impl", "import", "in", "inout", "interface", "internal", "is", "let", "match", "null", "object",
    "open", "override", "package", "private", "protected", "pub", "return", "set", "shared", "static", "super", "then",
    "this", "throw", "trait", "true", "try", "type", "unsafe", "value", "var", "when", "where", "while", "with", "yield",
];

fn dovy_name(name: &str) -> String {
    let name = name.strip_prefix("r#").unwrap_or(name);
    if KEYWORDS.contains(&name) { format!("{name}_") } else { name.to_string() }
}

struct Target {
    path: String,
    package: String,
    doc: Json,
}

struct Gen {
    rust: String,
    count: usize,
}

/// The item `id` of the crate's index.
fn item<'a>(doc: &'a Json, id: &Json) -> Option<&'a Json> {
    let index = doc.get("index")?;
    let key = id.id();
    match index {
        Json::Obj(items) => items.iter().find(|(k, _)| *k == key).map(|(_, v)| v),
        _ => None,
    }
}

/// The module `path` names in the crate: its root, or a public module
/// inside it.
fn module<'a>(doc: &'a Json, path: &str) -> Result<&'a Json, String> {
    let root = item(doc, doc.get("root").unwrap_or(&Json::Null)).ok_or("the crate has no root module")?;
    let mut at = root;
    for seg in path.split("::").skip(1) {
        let items = at.get("inner").and_then(|i| i.get("module")).and_then(|m| m.get("items")).map(|i| i.arr()).unwrap_or(&[]);
        let next = items
            .iter()
            .filter_map(|id| item(doc, id))
            .find(|it| it.get("name").and_then(Json::str) == Some(seg) && it.get("inner").and_then(|i| i.get("module")).is_some());
        at = next.ok_or_else(|| format!("the crate has no public module `{seg}` in `{path}`"))?;
    }
    Ok(at)
}

fn doc_comment(text: Option<&str>, out: &mut String) {
    let Some(text) = text.map(str::trim).filter(|t| !t.is_empty()) else { return };
    for line in text.lines() {
        let _ = writeln!(out, "{}", format!("/// {line}").trim_end());
    }
}

impl Gen {
    /// The bridge function and the Dovy binding of the function `it` of
    /// the module `path`, or why it cannot be bound yet.
    fn function(&mut self, path: &str, package: &str, it: &Json, dovy: &mut String, foreign: &mut String) -> Result<(), String> {
        let name = it.get("name").and_then(Json::str).unwrap_or("");
        let f = it.get("inner").and_then(|i| i.get("function")).ok_or("not a function")?;
        let sig = f.get("sig").or_else(|| f.get("decl")).ok_or("no signature")?;
        let header = f.get("header").unwrap_or(&Json::Null);
        if header.get("is_async").is_some_and(Json::bool) {
            return Err("an `async fn`".into());
        }
        if header.get("abi").and_then(Json::str).is_some_and(|a| a != "Rust") {
            return Err("a function of another ABI (use `@Foreign`)".into());
        }
        let generics = f.get("generics").and_then(|g| g.get("params")).map(|p| p.arr()).unwrap_or(&[]);
        if generics.iter().any(|g| g.get("kind").and_then(|k| k.get("lifetime")).is_none()) {
            return Err("a generic function".into());
        }
        let unsafe_fn = header.get("is_unsafe").is_some_and(Json::bool);
        let mut params: Vec<(String, Ty)> = Vec::new();
        for p in sig.get("inputs").map(|i| i.arr()).unwrap_or(&[]) {
            let pair = p.arr();
            let (Some(pn), Some(pt)) = (pair.first().and_then(Json::str), pair.get(1)) else { continue };
            if pn == "self" {
                return Err("a method".into());
            }
            params.push((dovy_name(pn), param(pt)?));
        }
        let ret = result(sig.get("output"))?;
        let sym = format!("dovyrs_{}_{}", package.trim_start_matches('_'), self.count);
        self.count += 1;

        // The Rust side.
        let rust_path = format!("::{}::{}", path, name);
        let mut cparams: Vec<String> = Vec::new();
        let mut takes = String::new();
        let mut args: Vec<String> = Vec::new();
        for (i, (_, t)) in params.iter().enumerate() {
            let v = format!("a{i}");
            match t {
                Ty::Num { rust, .. } => {
                    cparams.push(format!("{v}: {rust}"));
                    args.push(v);
                }
                Ty::Size { rust } => {
                    cparams.push(format!("{v}: i64"));
                    let _ = writeln!(takes, "        let {v}: {rust} = dovy_size({v});");
                    args.push(v);
                }
                Ty::Bool => {
                    cparams.push(format!("{v}: u8"));
                    args.push(format!("{v} != 0"));
                }
                Ty::Char => {
                    cparams.push(format!("{v}: u32"));
                    let _ = writeln!(takes, "        let {v} = char::from_u32({v}).unwrap_or('\\u{{fffd}}');");
                    args.push(v);
                }
                Ty::Str | Ty::StrRef | Ty::Owned => {
                    cparams.push(format!("{v}_p: *const u8, {v}_n: i64"));
                    let _ = writeln!(takes, "        let {v} = unsafe {{ dovy_str({v}_p, {v}_n) }};");
                    args.push(match t {
                        Ty::Owned => format!("{v}.to_string()"),
                        Ty::StrRef => format!("&{v}.to_string()"),
                        _ => v,
                    });
                }
                _ => unreachable!(),
            }
        }
        cparams.push("ret: *mut i64".into());
        let call = format!("{}({})", rust_path, args.join(", "));
        let call = if unsafe_fn { format!("unsafe {{ {call} }}") } else { call };
        let _ = writeln!(self.rust, "#[no_mangle]\npub extern \"C\" fn {sym}({}) -> i32 {{", cparams.join(", "));
        let _ = writeln!(self.rust, "    let ret = DovySlots(ret);\n    dovy_call(ret, move || {{");
        self.rust.push_str(&takes);
        let _ = writeln!(self.rust, "        let v = {call};");
        match &ret {
            Ty::Result(ok, _) => {
                let _ = writeln!(self.rust, "        match v {{");
                let _ = writeln!(self.rust, "            Ok(v) => {{ {} 0 }}", put("v", ok, 0));
                let _ = writeln!(self.rust, "            Err(e) => {{ dovy_put_error!(ret, &e); 1 }}");
                let _ = writeln!(self.rust, "        }}");
            }
            t => {
                let _ = writeln!(self.rust, "        {}\n        0", put("v", t, 0));
            }
        }
        let _ = writeln!(self.rust, "    }})\n}}\n");

        // The Dovy side.
        doc_comment(it.get("docs").and_then(Json::str), dovy);
        let dps: Vec<String> = params.iter().map(|(n, t)| format!("{n}: {}", t.dovy())).collect();
        let unsafe_kw = if unsafe_fn { "unsafe " } else { "" };
        let _ = writeln!(dovy, "pub {unsafe_kw}fun {}({}): {} = unsafe {{", dovy_name(name), dps.join(", "), ret.dovy());
        let _ = writeln!(dovy, "    let rsSlots = rustbridge.slots({})", ret.slots().max(4));
        let mut fps: Vec<String> = Vec::new();
        let mut cargs: Vec<String> = Vec::new();
        for (n, t) in &params {
            match t {
                Ty::Num { dovy: d, .. } => {
                    fps.push(format!("{n}: {d}"));
                    cargs.push(n.clone());
                }
                Ty::Size { .. } => {
                    fps.push(format!("{n}: Int"));
                    cargs.push(n.clone());
                }
                Ty::Bool => {
                    fps.push(format!("{n}: u8"));
                    cargs.push(format!("if {n} {{ u8(1) }} else {{ u8(0) }}"));
                }
                Ty::Char => {
                    fps.push(format!("{n}: u32"));
                    cargs.push(format!("u32(Int({n}))"));
                }
                Ty::Str | Ty::StrRef | Ty::Owned => {
                    fps.push(format!("{n}P: c.Str, {n}N: Int"));
                    cargs.push(format!("{n}.toC()"));
                    cargs.push(format!("{n}.byteCount"));
                }
                _ => unreachable!(),
            }
        }
        fps.push("ret: Ptr<i64>".into());
        cargs.push("rsSlots".into());
        let _ = writeln!(foreign, "@Foreign\nunsafe fun {sym}({}): i32", fps.join(", "));
        let _ = writeln!(dovy, "    let rsStatus = {sym}({})", cargs.join(", "));
        let _ = writeln!(dovy, "    rustbridge.check(rsStatus, rsSlots)");
        match &ret {
            Ty::Result(ok, _) => {
                let _ = writeln!(dovy, "    if rsStatus == 1 {{\n        return Err(rustbridge.takeError(rsSlots))\n    }}");
                let _ = writeln!(dovy, "{}", take("rsValue", ok, 0));
                let _ = writeln!(dovy, "    rustbridge.freeSlots(rsSlots)\n    Ok(rsValue)\n}}\n");
            }
            t => {
                let _ = writeln!(dovy, "{}", take("rsValue", t, 0));
                let _ = writeln!(dovy, "    rustbridge.freeSlots(rsSlots)\n    rsValue\n}}\n");
            }
        }
        Ok(())
    }
}

/// Rust statements writing the value `v` of type `t` at slot `i` of `ret`.
fn put(v: &str, t: &Ty, i: usize) -> String {
    match t {
        Ty::Num { rust, .. } if rust.starts_with('f') => format!("ret.set_f{}({i}, {v});", &rust[1..]),
        Ty::Num { .. } => format!("ret.set({i}, {v} as i64);"),
        Ty::Size { .. } => format!("ret.set({i}, dovy_int({v}));"),
        Ty::Bool => format!("ret.set({i}, {v} as i64);"),
        Ty::Char => format!("ret.set({i}, {v} as i64);"),
        Ty::Str | Ty::StrRef | Ty::Owned => format!("ret.set_string({i}, &{v});"),
        Ty::Unit => format!("let () = {v};"),
        Ty::Option(inner) => format!(
            "match {v} {{ Some(x) => {{ ret.set({i}, 1); {} }} None => ret.set({i}, 0) }}",
            put("x", inner, i + 1)
        ),
        Ty::Result(..) => unreachable!(),
    }
}

/// Dovy statements reading the value of type `t` at slot `i` of `s` into `v`.
fn take(v: &str, t: &Ty, i: usize) -> String {
    match t {
        Ty::Num { rust, dovy } if rust.starts_with('f') => format!("    let {v}: {dovy} = rsSlots.offset({i}).cast<{dovy}>().read()"),
        Ty::Num { dovy, .. } if dovy == "Int" => format!("    let {v}: Int = rsSlots.offset({i}).read()"),
        Ty::Num { dovy, .. } => format!("    let {v}: {dovy} = rsSlots.offset({i}).cast<{dovy}>().read()"),
        Ty::Size { .. } => format!("    let {v}: Int = rsSlots.offset({i}).read()"),
        Ty::Bool => format!("    let {v} = rsSlots.offset({i}).read() != 0"),
        Ty::Char => format!("    let {v} = Char(rsSlots.offset({i}).read())"),
        Ty::Str | Ty::StrRef | Ty::Owned => format!("    let {v} = rustbridge.takeString(rsSlots, {i})"),
        Ty::Unit => format!("    let {v} = ()"),
        Ty::Option(inner) => {
            let inner_take = take(&format!("{v}In"), inner, i + 1);
            format!(
                "    var {v}: {} = null\n    if rsSlots.offset({i}).read() != 0 {{\n        {}\n        {v} = {v}In\n    }}",
                t.dovy(),
                inner_take.trim_start()
            )
        }
        Ty::Result(..) => unreachable!(),
    }
}

/// What every bridge needs: slots, strings, panics caught.
const PRELUDE: &str = r#"// Generated by the bridge generator of `import rust` (chapter 15.4).
// Do not edit: it is made again when the crates or their uses change.
#![allow(unused_unsafe, clippy::all, non_snake_case)]

extern "C" {
    fn malloc(n: usize) -> *mut u8;
}

#[derive(Clone, Copy)]
struct DovySlots(*mut i64);
unsafe impl Send for DovySlots {}

impl DovySlots {
    fn set(self, i: usize, v: i64) {
        unsafe { *self.0.add(i) = v }
    }
    fn set_f64(self, i: usize, v: f64) {
        unsafe { *(self.0.add(i) as *mut f64) = v }
    }
    fn set_f32(self, i: usize, v: f32) {
        unsafe { *(self.0.add(i) as *mut f32) = v }
    }
    /// A copy of `s`, with a zero byte after it, in memory Dovy frees.
    fn set_string(self, i: usize, s: &str) {
        unsafe {
            let p = malloc(s.len() + 1);
            if p.is_null() {
                std::process::abort();
            }
            std::ptr::copy_nonoverlapping(s.as_ptr(), p, s.len());
            *p.add(s.len()) = 0;
            self.set(i, p as i64);
            self.set(i + 1, s.len() as i64);
        }
    }
}

unsafe fn dovy_str<'a>(p: *const u8, n: i64) -> &'a str {
    if n == 0 {
        return "";
    }
    unsafe { std::str::from_utf8_unchecked(std::slice::from_raw_parts(p, n as usize)) }
}

fn dovy_size<T: TryFrom<i64>>(v: i64) -> T {
    match T::try_from(v) {
        Ok(v) => v,
        Err(_) => panic!("{v} does not fit the Rust type {}", std::any::type_name::<T>()),
    }
}

fn dovy_int<T: TryInto<i64> + Copy + std::fmt::Display>(v: T) -> i64 {
    match v.try_into() {
        Ok(v) => v,
        Err(_) => panic!("{v} does not fit an Int"),
    }
}

// An error's text: its `Display`, else its `Debug`, else its type (the
// first impl method lookup reaches from `&&&DovyShow` wins).
struct DovyShow<'a, T>(&'a T);
trait DovyViaDisplay {
    fn dovy_show(&self) -> String;
}
impl<T: std::fmt::Display> DovyViaDisplay for &&DovyShow<'_, T> {
    fn dovy_show(&self) -> String {
        self.0.to_string()
    }
}
trait DovyViaDebug {
    fn dovy_show(&self) -> String;
}
impl<T: std::fmt::Debug> DovyViaDebug for &DovyShow<'_, T> {
    fn dovy_show(&self) -> String {
        format!("{:?}", self.0)
    }
}
trait DovyViaName {
    fn dovy_show(&self) -> String;
}
impl<T> DovyViaName for DovyShow<'_, T> {
    fn dovy_show(&self) -> String {
        std::any::type_name::<T>().to_string()
    }
}

macro_rules! dovy_put_error {
    ($ret:expr, $e:expr) => {{
        let e = $e;
        $ret.set_string(0, &(&&&DovyShow(e)).dovy_show());
        $ret.set_string(2, dovy_type_of(e));
    }};
}

fn dovy_type_of<T>(_: &T) -> &'static str {
    std::any::type_name::<T>()
}

thread_local! {
    static DOVY_PANIC: std::cell::RefCell<Option<String>> = const { std::cell::RefCell::new(None) };
}

/// Runs `f`, catching a panic: status 2 with its message and place at
/// slots 0 and 2.
fn dovy_call(ret: DovySlots, f: impl FnOnce() -> i32) -> i32 {
    static HOOK: std::sync::Once = std::sync::Once::new();
    HOOK.call_once(|| {
        std::panic::set_hook(Box::new(|info| {
            let msg = if let Some(s) = info.payload().downcast_ref::<&str>() {
                s.to_string()
            } else if let Some(s) = info.payload().downcast_ref::<String>() {
                s.clone()
            } else {
                "a panic".to_string()
            };
            let at = info.location().map(|l| format!("{}:{}", l.file(), l.line())).unwrap_or_default();
            DOVY_PANIC.with(|p| *p.borrow_mut() = Some(format!("{msg}\u{0}{at}")));
        }));
    });
    match std::panic::catch_unwind(std::panic::AssertUnwindSafe(f)) {
        Ok(status) => status,
        Err(_) => {
            let text = DOVY_PANIC.with(|p| p.borrow_mut().take()).unwrap_or_else(|| "a panic\u{0}".into());
            let (msg, at) = text.split_once('\u{0}').unwrap_or((&text, ""));
            ret.set_string(0, msg);
            ret.set_string(2, at);
            2
        }
    }
}

"#;

fn run() -> Result<(), String> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut out = None;
    let mut targets: Vec<Target> = Vec::new();
    let mut i = 0;
    while i < args.len() {
        if args[i] == "-out" {
            out = args.get(i + 1).cloned();
            i += 2;
            continue;
        }
        let mut parts = args[i].splitn(3, '=');
        let (Some(path), Some(package), Some(json)) = (parts.next(), parts.next(), parts.next()) else {
            return Err(format!("expected `path=package=json`, not `{}`", args[i]));
        };
        let text = std::fs::read_to_string(json).map_err(|e| format!("cannot read {json}: {e}"))?;
        targets.push(Target { path: path.to_string(), package: package.to_string(), doc: parse(&text)? });
        i += 1;
    }
    let out = out.ok_or("give -out DIR")?;
    let mut g = Gen { rust: PRELUDE.to_string(), count: 0 };
    let mut packages: BTreeMap<String, String> = BTreeMap::new();
    for t in &targets {
        let m = module(&t.doc, &t.path).map_err(|e| format!("`import rust \"{}\"`: {e}", t.path))?;
        let mut funcs = String::new();
        let mut foreign = String::new();
        let mut unbound: Vec<(String, String)> = Vec::new();
        let items = m.get("inner").and_then(|i| i.get("module")).and_then(|m| m.get("items")).map(|i| i.arr()).unwrap_or(&[]);
        let mut found: Vec<&Json> = items.iter().filter_map(|id| item(&t.doc, id)).collect();
        found.sort_by_key(|it| it.get("name").and_then(Json::str).unwrap_or("").to_string());
        for it in found {
            if it.get("visibility").and_then(Json::str) != Some("public") {
                continue;
            }
            let name = it.get("name").and_then(Json::str).unwrap_or("").to_string();
            let Some((kind, _)) = it.get("inner").and_then(Json::variant) else { continue };
            match kind {
                "function" => {
                    if let Err(why) = g.function(&t.path, &t.package, it, &mut funcs, &mut foreign) {
                        unbound.push((name, why));
                    }
                }
                "module" => {}
                other => unbound.push((name, format!("a {}", other.replace('_', " ")))),
            }
        }
        let root_docs = m.get("docs").and_then(Json::str).unwrap_or("").trim().to_string();
        let mut d = String::new();
        let _ = writeln!(d, "// Generated by the bridge generator of `import rust` (chapter 15.4): the Rust module `{}`.", t.path);
        let _ = writeln!(d, "// Do not edit: it is made again when the crate or its version changes.");
        if !root_docs.is_empty() {
            d.push_str("//\n");
            for l in root_docs.lines() {
                let _ = writeln!(d, "{}", format!("// {l}").trim_end());
            }
        }
        d.push_str("\nimport rustbridge\n\n");
        d.push_str(&funcs);
        d.push_str("// --- The bridge: C functions of the Rust library ---\n\n");
        d.push_str(&foreign);
        if !unbound.is_empty() {
            d.push_str("\n// Not bound yet:\n");
            for (n, why) in &unbound {
                let _ = writeln!(d, "// - `{n}`: {why}");
            }
        }
        packages.insert(t.package.clone(), d);
    }
    let write = |path: String, text: &str| -> Result<(), String> {
        if std::fs::read_to_string(&path).is_ok_and(|t| t == text) {
            return Ok(());
        }
        std::fs::write(&path, text).map_err(|e| format!("cannot write {path}: {e}"))
    };
    write(format!("{out}/lib.rs"), &g.rust)?;
    for (p, text) in &packages {
        write(format!("{out}/{p}.dovy"), text)?;
    }
    Ok(())
}

fn main() {
    if let Err(e) = run() {
        eprintln!("{e}");
        std::process::exit(1);
    }
}
