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
    /// A number: its Rust name and its Dovy name.
    Num { rust: String, dovy: String },
    /// `isize` or `usize`, which Dovy sees as `Int`.
    Size { rust: String },
    /// `i128` or `u128`, a `BigInt`.
    Big { rust: String },
    Bool,
    Char,
    /// `&str`.
    Str,
    /// `String`.
    Owned,
    /// `&Path` and `PathBuf`, `Cow<str>`, `Box<str>`: a `String` in Dovy.
    Path,
    PathBuf,
    CowStr,
    BoxStr,
    Unit,
    Option(Box<Ty>),
    Result(Box<Ty>, Box<Ty>),
    /// `Vec`, `VecDeque`, `HashSet`, `BTreeSet`, or an array's length.
    Seq(&'static str, Box<Ty>),
    Array(String, Box<Ty>),
    /// `[T]`, behind a reference.
    Slice(Box<Ty>),
    Map(&'static str, Box<Ty>, Box<Ty>),
    Tuple(Vec<Ty>),
    /// A struct or an enum whose contents cross: a Dovy value or enum.
    Value(usize),
    /// Any other type of the crate: a class that holds the Rust value.
    Handle(usize),
    /// A type of another crate: held, with no methods.
    Any(String),
    Ref(Box<Ty>, bool),
    /// `Box`, `Rc` or `Arc` around something.
    Wrap(&'static str, Box<Ty>),
    /// A Dovy function given to Rust: its parameters (with their Rust
    /// spelling), its result, how Rust takes it, and whether Rust may keep
    /// it or call it from another thread.
    Fun { params: Vec<(Ty, String)>, ret: Box<Ty>, form: &'static str, kept: bool },
    /// A Dovy object that implements a trait of the crate.
    Dyn(usize, &'static str, String),
    /// `impl Iterator<Item = T>` as a result.
    Iter(Box<Ty>),
    /// `&mut Self` given back by a method that takes it: the same object.
    This,
    /// A type parameter that serde writes or reads: a type parameter of the
    /// Dovy function too, the call's `n`th.
    Doc(usize),
    /// A type parameter of a template: it never crosses, its instances do.
    Param(String),
}

/// The Dovy type parameters of a function, `T`, `T2`, and whether Rust reads
/// each.
fn doc_name(n: usize) -> String {
    if n == 0 { "T".into() } else { format!("T{}", n + 1) }
}

/// Rust's numbers and their Dovy names.
fn number(name: &str) -> Option<Ty> {
    let dovy = match name {
        "i8" | "i16" | "i32" | "u8" | "u16" | "u32" | "u64" | "f32" | "f64" => name,
        "i64" => "Int",
        "isize" | "usize" => return Some(Ty::Size { rust: name.into() }),
        "i128" | "u128" => return Some(Ty::Big { rust: name.into() }),
        "bool" => return Some(Ty::Bool),
        "char" => return Some(Ty::Char),
        _ => return None,
    };
    Some(Ty::Num { rust: name.into(), dovy: dovy.into() })
}

/// The path a `resolved_path` names: `path` in rustdoc's newer formats
/// (57 with Rust 1.97), `name` in older ones (37 with Rust 1.85).
fn path_of(rp: &Json) -> Option<&str> {
    rp.get("path").or_else(|| rp.get("name")).and_then(Json::str)
}

/// The last segment of a path: `String` of `std::string::String`.
fn last(path: &str) -> &str {
    path.rsplit("::").next().unwrap_or(path)
}

fn list<'a>(j: Option<&'a Json>) -> &'a [Json] {
    j.map(Json::arr).unwrap_or(&[])
}

/// The type arguments of a `resolved_path`.
fn type_args(rp: &Json) -> Vec<&Json> {
    let Some(ab) = rp.get("args").and_then(|a| a.get("angle_bracketed")) else { return Vec::new() };
    list(ab.get("args")).iter().filter_map(|a| a.get("type")).collect()
}

/// Whether a type has a lifetime among its arguments (`Pages<'a>`).
fn lifetime_args(rp: &Json) -> bool {
    let Some(ab) = rp.get("args").and_then(|a| a.get("angle_bracketed")) else { return false };
    list(ab.get("args")).iter().any(|a| a.get("lifetime").is_some())
}

/// A short Rust spelling of a type, for messages.
fn show(t: &Json) -> String {
    match t.variant() {
        Some(("dovy_param", n)) => n.str().unwrap_or("").into(),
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
        Some(("dyn_trait", d)) => {
            let t = list(d.get("traits")).first().and_then(|t| t.get("trait")).and_then(path_of).unwrap_or("Trait");
            format!("dyn {}", last(t))
        }
        Some(("impl_trait", b)) => {
            let t = b.arr().iter().find_map(|b| b.get("trait_bound")).and_then(|t| t.get("trait")).and_then(path_of).unwrap_or("Trait");
            format!("impl {}", last(t))
        }
        Some(("qualified_path", q)) => format!("{}::{}", q.get("self_type").map(show).unwrap_or_default(), q.get("name").and_then(Json::str).unwrap_or("?")),
        Some(("raw_pointer", _)) => "a raw pointer".into(),
        Some(("function_pointer", _)) => "fn(...)".into(),
        Some((k, _)) => k.into(),
        None => "?".into(),
    }
}

/// `{"key": value}`.
fn one(key: &str, v: Json) -> Json {
    Json::Obj(vec![(key.to_string(), v)])
}

/// The type `t` with its type parameters replaced: `T`, `Self`, and
/// `Self::Item` (under the name `Self::Item`).
fn subst(t: &Json, env: &BTreeMap<String, Json>) -> Json {
    if env.is_empty() {
        return t.clone();
    }
    if let Some(("generic", g)) = t.variant() {
        return g.str().and_then(|g| env.get(g)).cloned().unwrap_or_else(|| t.clone());
    }
    if let Some(("qualified_path", q)) = t.variant() {
        let of = q.get("self_type").map(show).unwrap_or_default();
        let name = q.get("name").and_then(Json::str).unwrap_or("");
        if let Some(known) = env.get(&format!("{of}::{name}")) {
            return known.clone();
        }
        // `Tz::Offset`, whose `Tz` is known: `project` finds the rest.
    }
    match t {
        Json::Arr(a) => Json::Arr(a.iter().map(|x| subst(x, env)).collect()),
        Json::Obj(o) => Json::Obj(o.iter().map(|(k, v)| (k.clone(), subst(v, env))).collect()),
        t => t.clone(),
    }
}

/// A type written in `[rust-instances]` (`Vec<i64>`, `(String, f64)`), as
/// rustdoc's JSON would write it.
fn written(text: &str, known: &dyn Fn(&str) -> Option<Json>) -> Result<Json, String> {
    let text = text.trim();
    if let Some(inner) = text.strip_prefix('(').and_then(|t| t.strip_suffix(')')) {
        let items: Result<Vec<Json>, String> = pieces(inner).iter().map(|t| written(t, known)).collect();
        return Ok(one("tuple", Json::Arr(items?)));
    }
    let (name, args) = match text.split_once('<') {
        Some((n, rest)) => (n.trim(), pieces(rest.trim().strip_suffix('>').ok_or_else(|| format!("`{text}` is not a type"))?)),
        None => (text, Vec::new()),
    };
    if name.is_empty() || !name.chars().all(|c| c.is_alphanumeric() || c == '_' || c == ':') {
        return Err(format!("`{text}` is not a type"));
    }
    if number(name).is_some() {
        return Ok(one("primitive", Json::Str(name.into())));
    }
    let args: Result<Vec<Json>, String> = args.iter().map(|a| Ok(one("type", written(a, known)?))).collect();
    let args = args?;
    let mut path = match known(name) {
        Some(p) => p,
        None if ["String", "Vec", "Option", "HashMap", "BTreeMap", "HashSet", "BTreeSet", "VecDeque", "Box", "PathBuf"].contains(&last(name)) => {
            Json::Obj(vec![("path".into(), Json::Str(last(name).into())), ("id".into(), Json::Null)])
        }
        None => return Err(format!("the crate has no public type `{name}`")),
    };
    if let Json::Obj(o) = &mut path {
        o.push(("args".into(), one("angle_bracketed", Json::Obj(vec![("args".into(), Json::Arr(args))]))));
    }
    Ok(one("resolved_path", path))
}

/// Dovy's keywords, which a Rust name may be: such a name gets a `_`.
const KEYWORDS: &[&str] = &[
    "and", "as", "assert", "async", "await", "break", "class", "const", "continue", "else", "enum", "extend",
    "false", "for", "fun", "if", "import", "in", "inout", "internal", "is", "let", "match", "mut", "not", "null",
    "or", "override", "protected", "pub", "return", "self", "static", "super", "then", "trait", "true", "unsafe",
    "var", "weak", "where", "while",
];

fn dovy_name(name: &str) -> String {
    let name = name.strip_prefix("r#").unwrap_or(name);
    if KEYWORDS.contains(&name) { format!("{name}_") } else { name.to_string() }
}

/// The items of a crate, by id: the index is searched for each type.
struct Doc {
    path: String,
    json: Json,
    index: BTreeMap<String, usize>,
    /// The public path of each item reachable from the crate's root.
    public: BTreeMap<String, String>,
    /// The key the crate goes by in Rust code.
    key: String,
}

impl Doc {
    fn new(path: &str, json: Json, key: &str) -> Doc {
        let mut index = BTreeMap::new();
        if let Some(Json::Obj(items)) = json.get("index") {
            for (i, (k, _)) in items.iter().enumerate() {
                index.insert(k.clone(), i);
            }
        }
        let mut d = Doc { path: path.into(), json, index, public: BTreeMap::new(), key: key.into() };
        let mut at = 0;
        let mut queue = vec![(d.json.get("root").map(Json::id).unwrap_or_default(), key.to_string())];
        let mut seen: Vec<String> = Vec::new();
        while at < queue.len() {
            let (id, path) = queue[at].clone();
            at += 1;
            if seen.contains(&id) {
                continue;
            }
            seen.push(id.clone());
            let mut found = Vec::new();
            if let Some(m) = d.item(&id) {
                d.members(m, &mut found, &mut Vec::new());
            }
            let found: Vec<(String, String, bool)> = found
                .into_iter()
                .map(|(name, it)| (it.get("id").map(Json::id).unwrap_or_default(), name, it.get("inner").is_some_and(|i| i.get("module").is_some())))
                .collect();
            for (id, name, module) in found {
                let full = format!("{path}::{name}");
                d.public.entry(id.clone()).or_insert_with(|| full.clone());
                if module {
                    queue.push((id, full));
                }
            }
        }
        d
    }
    fn item(&self, id: &str) -> Option<&Json> {
        match self.json.get("index")? {
            Json::Obj(items) => self.index.get(id).map(|i| &items[*i].1),
            _ => None,
        }
    }
    /// The public items of a module, by the name each goes by there:
    /// its own, and those `pub use` gives it.
    fn members<'a>(&'a self, module: &'a Json, out: &mut Vec<(String, &'a Json)>, seen: &mut Vec<String>) {
        for id in list(module.get("inner").and_then(|i| i.get("module")).and_then(|m| m.get("items"))) {
            let Some(it) = self.item(&id.id()) else { continue };
            if it.get("visibility").and_then(Json::str) != Some("public") {
                continue;
            }
            let name = it.get("name").and_then(Json::str).unwrap_or("").to_string();
            let Some(u) = it.get("inner").and_then(|i| i.get("use").or_else(|| i.get("import"))) else {
                out.push((name, it));
                continue;
            };
            let name = u.get("name").and_then(Json::str).unwrap_or("").to_string();
            let target = u.get("id").filter(|i| !i.is_null()).map(Json::id).unwrap_or_default();
            if u.get("is_glob").or_else(|| u.get("glob")).is_some_and(Json::bool) {
                if let Some(m) = self.item(&target).filter(|_| !seen.contains(&target)) {
                    seen.push(target);
                    self.members(m, out, seen);
                }
            } else {
                // One of another crate stays a `use`: it is listed as not
                // bound, with where it comes from.
                out.push((name, self.item(&target).unwrap_or(it)));
            }
        }
        // A name of the module's own hides one a glob gives.
        let mut names: Vec<(String, bool)> = Vec::new();
        out.retain(|(n, it)| {
            let key = (n.clone(), it.get("inner").is_some_and(|i| i.get("function").is_some() || i.get("constant").is_some()));
            let new = !names.contains(&key);
            names.push(key);
            new
        });
    }
    /// The module `path` names in the crate: its root, or a public module
    /// inside it.
    fn module(&self, path: &str) -> Result<&Json, String> {
        let root = self.json.get("root").map(Json::id).unwrap_or_default();
        let mut at = self.item(&root).ok_or("the crate has no root module")?;
        for seg in path.split("::").skip(1) {
            let mut found = Vec::new();
            self.members(at, &mut found, &mut Vec::new());
            at = found
                .into_iter()
                .find(|(n, it)| n == seg && it.get("inner").is_some_and(|i| i.get("module").is_some()))
                .map(|(_, it)| it)
                .ok_or_else(|| format!("the crate has no public module `{seg}` in `{path}`"))?;
        }
        Ok(at)
    }
}

/// A type of a crate that the program can meet, or one instance of a
/// generic one.
struct Kind {
    doc: usize,
    /// Its item's id.
    id: String,
    /// Its name in Dovy.
    name: String,
    /// The package it is written in.
    package: String,
    /// Its Rust path with its arguments: `::kit::Stack::<String>`.
    rust: String,
    /// The Rust type itself, and its parameters.
    ty: Json,
    env: BTreeMap<String, Json>,
    /// The fields of a value, or the variants of an enum, once they are
    /// known to cross; an opaque handle otherwise.
    shape: Shape,
    copy: bool,
    send: bool,
    /// `Send` and `Sync`: a `shared class`.
    shared: bool,
    lifetimes: bool,
    /// The generic Dovy class it is an instance of (`Stack`), and its type
    /// arguments there; empty for a class of its own.
    base: String,
    targs: Vec<Ty>,
}

#[derive(Clone, PartialEq)]
enum Shape {
    Handle,
    Struct(Vec<(String, Ty)>),
    Enum(Vec<(String, VariantFields)>),
}

/// The fields of an enum's variant: none, by position, or by name.
#[derive(Clone, PartialEq)]
enum VariantFields {
    None,
    Tuple(Vec<Ty>),
    Named(Vec<(String, Ty)>),
}

/// A trait of a crate, and the methods of it that cross.
struct Trait {
    doc: usize,
    id: String,
    name: String,
    package: String,
    rust: String,
    /// Each method, or nothing until the trait is first needed.
    methods: Vec<Method>,
    /// Why Dovy cannot implement it, if so.
    closed: Option<String>,
}

#[derive(Clone)]
struct Method {
    name: String,
    docs: Option<String>,
    /// The parameters after the receiver, with their Rust spelling.
    params: Vec<(String, Ty, String)>,
    ret: Ty,
    ret_rust: String,
    receiver: String,
    /// Has a body in the trait: Dovy may leave it out.
    provided: bool,
}

fn no<T>(t: &Json) -> Result<T, String> {
    Err(format!("the Rust type `{}`", show(t)))
}

impl Ty {
    /// Whether a value of the type holds a Rust object, or a function: it
    /// cannot be rebuilt from its contents.
    fn held(&self) -> bool {
        match self {
            Ty::Handle(_) | Ty::Any(_) | Ty::Fun { .. } | Ty::Dyn(..) | Ty::Iter(_) | Ty::This => true,
            Ty::Option(t) | Ty::Seq(_, t) | Ty::Array(_, t) | Ty::Slice(t) | Ty::Ref(t, _) | Ty::Wrap(_, t) => t.held(),
            Ty::Map(_, a, b) | Ty::Result(a, b) => a.held() || b.held(),
            Ty::Tuple(ts) => ts.iter().any(Ty::held),
            _ => false,
        }
    }
    /// Whether it holds a reference.
    fn refs(&self) -> bool {
        match self {
            Ty::Ref(..) | Ty::Str | Ty::Path | Ty::CowStr => true,
            Ty::Option(t) | Ty::Seq(_, t) | Ty::Array(_, t) | Ty::Slice(t) | Ty::Wrap(_, t) | Ty::Iter(t) => t.refs(),
            Ty::Map(_, a, b) | Ty::Result(a, b) => a.refs() || b.refs(),
            Ty::Tuple(ts) => ts.iter().any(Ty::refs),
            _ => false,
        }
    }
    /// Whether a value of it can be a key of a Dovy map or in a set.
    fn key(&self) -> bool {
        matches!(self, Ty::Num { .. } | Ty::Size { .. } | Ty::Bool | Ty::Char | Ty::Str | Ty::Owned | Ty::Big { .. } | Ty::Value(_))
            || matches!(self, Ty::Tuple(ts) if ts.iter().all(Ty::key))
            || matches!(self, Ty::Ref(t, false) if t.key())
    }
    /// One that a call passes or returns without words of its own.
    fn plain(&self) -> bool {
        matches!(self, Ty::Num { .. } | Ty::Size { .. } | Ty::Bool | Ty::Char | Ty::Str | Ty::Owned)
    }
    fn plain_result(&self) -> bool {
        match self {
            Ty::Unit => true,
            Ty::Option(t) => t.plain(),
            t => t.plain(),
        }
    }
}

/// What a function's generic parameter, or an `impl Trait`, is in Dovy.
struct Bound<'a> {
    trait_path: String,
    trait_id: String,
    node: &'a Json,
}

fn bounds_of(bounds: &[Json]) -> (Vec<Bound<'_>>, bool) {
    let mut out = Vec::new();
    let mut kept = false;
    for b in bounds {
        if let Some(life) = b.get("outlives") {
            kept |= life.str() == Some("'static");
            continue;
        }
        let Some(t) = b.get("trait_bound").and_then(|t| t.get("trait")).or_else(|| b.get("trait")) else { continue };
        let modifier = b.get("trait_bound").and_then(|t| t.get("modifier")).and_then(Json::str).unwrap_or("none");
        if modifier == "maybe" {
            continue;
        }
        let path = last(path_of(t).unwrap_or("")).to_string();
        if path == "Send" || path == "Sync" {
            kept = true;
            continue;
        }
        out.push(Bound { trait_path: path, trait_id: t.get("id").map(Json::id).unwrap_or_default(), node: t });
    }
    (out, kept)
}

/// Whether a type holds a type parameter of a template.
fn is_open(t: &Json) -> bool {
    match t {
        Json::Arr(a) => a.iter().any(is_open),
        Json::Obj(fields) => fields.iter().any(|(k, x)| k == "dovy_param" || is_open(x)),
        _ => false,
    }
}

/// Whether `t` names the type parameter `name`.
fn mentions(t: &Json, name: &str) -> bool {
    match t {
        Json::Arr(items) => items.iter().any(|x| mentions(x, name)),
        Json::Obj(fields) => fields.iter().any(|(k, x)| (k == "generic" && x.str() == Some(name)) || mentions(x, name)),
        _ => false,
    }
}

/// How many times the type `id` holds itself in `t`, one in the other.
fn nested(t: &Json, id: &str) -> usize {
    match t {
        Json::Arr(items) => items.iter().map(|x| nested(x, id)).max().unwrap_or(0),
        Json::Obj(fields) => {
            let here = t.get("path").is_some() && t.get("id").is_some_and(|i| i.id() == id);
            usize::from(here) + fields.iter().map(|(_, x)| nested(x, id)).max().unwrap_or(0)
        }
        _ => 0,
    }
}

/// Whether a type holds a reference that must never end (`&'static str`).
/// The `'static` of a function or a trait object only says that Rust may
/// keep it.
fn lives_forever(t: &Json) -> bool {
    match t {
        Json::Arr(items) => items.iter().any(lives_forever),
        Json::Obj(fields) => fields.iter().any(|(k, v)| match k.as_str() {
            "lifetime" => v.str() == Some("'static"),
            "dyn_trait" => lives_forever(v.get("traits").unwrap_or(&Json::Null)),
            _ => lives_forever(v),
        }),
        _ => false,
    }
}

/// The `Item = T` of `Iterator<Item = T>`.
fn assoc(t: &Json, name: &str) -> Option<Json> {
    let ab = t.get("args")?.get("angle_bracketed")?;
    let all = ab.get("constraints").or_else(|| ab.get("bindings"));
    let c = list(all).iter().find(|c| c.get("name").and_then(Json::str) == Some(name))?;
    c.get("binding")?.get("equality")?.get("type").cloned()
}

fn borrowed(t: Json) -> Json {
    one("borrowed_ref", Json::Obj(vec![("lifetime".into(), Json::Null), ("is_mutable".into(), Json::Bool(false)), ("type".into(), t)]))
}

fn named(name: &str, args: Vec<Json>) -> Json {
    let args = args.into_iter().map(|a| one("type", a)).collect();
    one(
        "resolved_path",
        Json::Obj(vec![
            ("path".into(), Json::Str(name.into())),
            ("id".into(), Json::Null),
            ("args".into(), one("angle_bracketed", Json::Obj(vec![("args".into(), Json::Arr(args))]))),
        ]),
    )
}

/// How a call receives `self`.
#[derive(Clone, Copy, PartialEq)]
enum Recv {
    None,
    Ref,
    Mut,
    Own,
}

struct Func {
    name: String,
    docs: Option<String>,
    /// Its Dovy type parameters: whether Rust reads each.
    types: Vec<bool>,
    /// The Rust expression called: a path.
    callee: String,
    recv: Recv,
    params: Vec<(String, Ty)>,
    ret: Ty,
    is_unsafe: bool,
    is_async: bool,
    /// A parameter, or the receiver's type, names a lifetime.
    named_lifetimes: bool,
    /// Its result borrows only from the receiver (Rust's elision).
    from_receiver: bool,
    /// `override`, and no documentation of its own.
    replaces: bool,
}

/// The leaf of a function, as Dovy calls it.
struct Leaf {
    sym: String,
    params: String,
    args: String,
    ret: String,
    /// The result, from `rsLeaf`.
    give: String,
    /// What the arguments must be for it; the other call reports the rest.
    guard: String,
    /// Whether the result may be too large for an `Int`.
    large: bool,
}

impl Leaf {
    fn dovy(&self) -> String {
        let call = format!("{}({})", self.sym, self.args);
        let mut b = if self.ret.is_empty() { format!("{call}\n") } else { format!("let rsLeaf = {call}\n") };
        if self.large {
            b.push_str("if rsLeaf < 0 {\n    fail(\"a Rust `usize` does not fit an Int\")\n}\n");
        }
        if self.guard.is_empty() {
            b.push_str(&self.give);
            b.push('\n');
            return b;
        }
        let inner: String = b.lines().map(|l| format!("    {l}\n")).collect();
        format!("if {} {{\n{inner}    return {}\n}}\n", self.guard, self.give)
    }
}

struct Gen {
    docs: Vec<Doc>,
    /// The package types of each document are written in.
    owner: Vec<String>,
    kinds: Vec<Kind>,
    traits: Vec<Trait>,
    rust: String,
    count: usize,
    /// The bridge functions `rustc` refused, with its words: not bound.
    refused: BTreeMap<String, String>,
    /// The leaves of the bridge, once it is built ([`leaves`]).
    leaves: std::collections::BTreeSet<String>,
    /// Each package's Dovy text: aliases, functions, types, C functions.
    out: BTreeMap<String, Package>,
    helpers: String,
    /// Whether the crates use serde.
    serde: bool,
    /// The type parameters that serde writes or reads in the function being
    /// bound: the name of each in Rust, and whether it is read.
    types: Vec<(String, bool)>,
    /// While a template is made (`template`): the type parameters nothing
    /// tells, which stay parameters in Dovy.
    open: Option<Vec<String>>,
    /// The instances the program uses, `(package, "largest<Int>")`.
    uses: Vec<(String, String)>,
    /// What `generics.txt` says: each template, and each instance with why
    /// it cannot be, when it cannot.
    generics: String,
    /// The generic types bound as generic classes: the kind that stands for
    /// `Stack<T>`; nothing for a type whose instances have their classes.
    groups: BTreeMap<(usize, String), Option<usize>>,
    /// The names the crate or the program gives instances of them.
    aliases: Vec<(String, usize)>,
    /// What a method that gives itself back gives, in a generic class.
    this: Option<String>,
    /// While a template and its instances are made: a crate's iterator with
    /// no generic class of its own (`Iter<'a, K, V>`) is one by its trait.
    steps: bool,
}

#[derive(Default)]
struct Package {
    funcs: String,
    types: String,
    foreign: String,
    unbound: Vec<(String, String)>,
    names: Vec<String>,
}

const LIST_FORMS: &[&str] = &["Vec", "VecDeque", "HashSet", "BTreeSet"];

impl Gen {
    /// The type `t` of the crate `d`, or why it does not cross.
    fn ty(&mut self, d: usize, t: &Json) -> Result<Ty, String> {
        let Some((key, v)) = t.variant() else { return no(t) };
        match key {
            "primitive" => match v.str().unwrap_or("") {
                "unit" => Ok(Ty::Unit),
                p => number(p).map_or_else(|| no(t), Ok),
            },
            "tuple" if v.arr().is_empty() => Ok(Ty::Unit),
            "tuple" => {
                let ts: Result<Vec<Ty>, String> = v.arr().iter().map(|x| self.ty(d, x)).collect();
                let ts = ts?;
                if ts.len() == 1 || ts.contains(&Ty::Unit) { no(t) } else { Ok(Ty::Tuple(ts)) }
            }
            "array" => {
                let n = v.get("len").and_then(Json::str).unwrap_or("").to_string();
                if n.is_empty() || !n.chars().all(|c| c.is_ascii_digit()) {
                    return no(t);
                }
                Ok(Ty::Array(n, Box::new(self.ty(d, v.get("type").unwrap_or(&Json::Null))?)))
            }
            "borrowed_ref" => {
                let m = v.get("is_mutable").or_else(|| v.get("mutable")).is_some_and(Json::bool);
                let inner = v.get("type").unwrap_or(&Json::Null);
                match inner.variant() {
                    Some(("primitive", p)) if p.str() == Some("str") && !m => return Ok(Ty::Str),
                    Some(("slice", s)) => return Ok(Ty::Ref(Box::new(Ty::Slice(Box::new(self.ty(d, s)?))), m)),
                    Some(("resolved_path", rp)) if last(path_of(rp).unwrap_or("")) == "Path" && !m => return Ok(Ty::Path),
                    Some(("dyn_trait", x)) => return self.dyn_trait(d, x, if m { "mut" } else { "ref" }, t),
                    Some(("dovy_fn", _) | ("dovy_dyn", _)) => {
                        return match self.ty(d, inner)? {
                            Ty::Fun { params, ret, kept, .. } => Ok(Ty::Fun { params, ret, kept, form: if m { "mut" } else { "ref" } }),
                            Ty::Dyn(i, _, auto) => Ok(Ty::Dyn(i, if m { "mut" } else { "ref" }, auto)),
                            _ => no(t),
                        };
                    }
                    _ => {}
                }
                match self.ty(d, inner)? {
                    Ty::Unit | Ty::Iter(_) | Ty::Result(..) => no(t),
                    inner => Ok(Ty::Ref(Box::new(inner), m)),
                }
            }
            "resolved_path" => self.path_ty(d, t, v),
            "dyn_trait" => no(t),
            "impl_trait" => {
                let (bounds, _) = bounds_of(v.arr());
                match bounds.as_slice() {
                    [b] if ["Iterator", "DoubleEndedIterator", "ExactSizeIterator"].contains(&b.trait_path.as_str()) => {
                        match assoc(b.node, "Item") {
                            Some(x) => Ok(Ty::Iter(Box::new(self.ty(d, &x)?))),
                            None => no(t),
                        }
                    }
                    _ => no(t),
                }
            }
            "dovy_fn" => {
                let kept = v.get("kept").is_some_and(Json::bool);
                self.function_ty(d, v.get("trait").unwrap_or(&Json::Null), "impl", kept, t)
            }
            "dovy_doc" => {
                let (name, reads) = (v.get("name").and_then(Json::str).unwrap_or(""), v.get("reads").is_some_and(Json::bool));
                if let Some(n) = self.types.iter().position(|t| t.0 == name) {
                    return Ok(Ty::Doc(n));
                }
                self.types.push((name.to_string(), reads));
                Ok(Ty::Doc(self.types.len() - 1))
            }
            "dovy_param" => Ok(Ty::Param(v.str().unwrap_or("").into())),
            "dovy_dyn" => {
                let i = self.trait_of(d, v.str().unwrap_or("")).ok_or_else(|| format!("the Rust type `{}`", show(t)))?;
                match &self.traits[i].closed {
                    Some(why) => Err(why.clone()),
                    None => Ok(Ty::Dyn(i, "impl", String::new())),
                }
            }
            _ => no(t),
        }
    }

    /// `dyn Fn(A) -> R` or `dyn Trait`, behind `form`.
    fn dyn_trait(&mut self, d: usize, x: &Json, form: &'static str, whole: &Json) -> Result<Ty, String> {
        let traits = list(x.get("traits"));
        let (bounds, mut kept) = bounds_of(traits);
        let life = x.get("lifetime").and_then(Json::str);
        // What a `Box` holds may outlive the call, unless it says not.
        kept |= life == Some("'static") || (life.is_none() && matches!(form, "Box" | "Arc" | "Rc"));
        let [b] = bounds.as_slice() else { return no(whole) };
        if b.trait_path.starts_with("Fn") {
            return self.function_ty(d, b.node, form, kept, whole);
        }
        if self.docs[d].item(&b.trait_id).is_none() {
            return no(whole);
        }
        let i = self.trait_of(d, &b.trait_id).ok_or_else(|| format!("the Rust type `{}`", show(whole)))?;
        match &self.traits[i].closed {
            Some(why) => Err(why.clone()),
            None => {
                // Named in the type that a list of them has.
                let auto = traits
                    .iter()
                    .filter_map(|t| t.get("trait").and_then(|t| t.get("path").or_else(|| t.get("name"))).and_then(Json::str))
                    .filter(|p| matches!(last(p), "Send" | "Sync"))
                    .map(|p| format!(" + {}", last(p)))
                    .collect();
                Ok(Ty::Dyn(i, form, auto))
            }
        }
    }

    fn function_ty(&mut self, d: usize, node: &Json, form: &'static str, kept: bool, whole: &Json) -> Result<Ty, String> {
        let Some(p) = node.get("args").and_then(|a| a.get("parenthesized")) else { return no(whole) };
        let mut params = Vec::new();
        for x in list(p.get("inputs")) {
            let t = self.ty(d, x)?;
            // Only a shared reference can be lent to a Dovy function.
            if matches!(&t, Ty::Ref(_, true) | Ty::Fun { .. } | Ty::Dyn(..) | Ty::Iter(_)) || t == Ty::Unit {
                return no(whole);
            }
            params.push((t, self.spell(d, x)?));
        }
        let ret = match p.get("output").filter(|o| !o.is_null()) {
            None => Ty::Unit,
            Some(o) => {
                let r = self.ty(d, o)?;
                if r.refs() || matches!(r, Ty::Fun { .. } | Ty::Dyn(..) | Ty::Iter(_) | Ty::Result(..)) {
                    return no(whole);
                }
                r
            }
        };
        Ok(Ty::Fun { params, ret: Box::new(ret), form, kept })
    }

    fn path_ty(&mut self, d: usize, t: &Json, rp: &Json) -> Result<Ty, String> {
        let id = rp.get("id").filter(|i| !i.is_null()).map(Json::id).unwrap_or_default();
        let name = last(path_of(rp).unwrap_or("")).to_string();
        let args: Vec<Json> = type_args(rp).into_iter().cloned().collect();
        if let Some(it) = self.docs[d].item(&id).cloned() {
            let inner = it.get("inner").cloned().unwrap_or(Json::Null);
            if let Some(a) = inner.get("type_alias").or_else(|| inner.get("typedef")) {
                let env = self.env(a, &args)?;
                let target = subst(a.get("type").unwrap_or(&Json::Null), &env);
                return self.ty(d, &target);
            }
            if inner.get("struct").is_some() || inner.get("enum").is_some() || inner.get("union").is_some() {
                let k = self.kind(d, &id, &args, None)?;
                return Ok(if self.kinds[k].shape == Shape::Handle { Ty::Handle(k) } else { Ty::Value(k) });
            }
            return no(t);
        }
        // The standard library's types, by where they are defined.
        let home = self.docs[d].json.get("paths").and_then(|p| p.get(&id)).and_then(|p| p.get("path"));
        let from = list(home).first().and_then(Json::str).unwrap_or("std").to_string();
        if !["std", "alloc", "core"].contains(&from.as_str()) {
            return Ok(Ty::Any(show(t)));
        }
        let one_of = |s: &mut Self, i: usize| -> Result<Box<Ty>, String> { Ok(Box::new(s.ty(d, &args[i])?)) };
        match (name.as_str(), args.len()) {
            ("String", 0) => Ok(Ty::Owned),
            ("PathBuf", 0) => Ok(Ty::PathBuf),
            ("Option", 1) => match *one_of(self, 0)? {
                Ty::Unit | Ty::Option(_) | Ty::Result(..) | Ty::Iter(_) => no(t),
                x => Ok(Ty::Option(Box::new(x))),
            },
            ("Result", 1 | 2) => {
                let ok = one_of(self, 0)?;
                if matches!(*ok, Ty::Result(..)) {
                    return no(t);
                }
                let err = match args.get(1) {
                    None => Ty::Any("Error".into()),
                    Some(e) => match self.ty(d, e) {
                        Ok(x) if !x.refs() && !matches!(x, Ty::Fun { .. } | Ty::Dyn(..) | Ty::Result(..)) => x,
                        // `Box<dyn Error>`.
                        _ if show(e).starts_with("Box<dyn ") => Ty::Any(show(e)),
                        _ => Ty::Unit,
                    },
                };
                let err = match err {
                    Ty::Handle(k) if self.kinds[k].lifetimes => Ty::Unit,
                    e => e,
                };
                Ok(Ty::Result(ok, Box::new(err)))
            }
            ("Box" | "Rc" | "Arc", 1) => {
                let form: &'static str = match name.as_str() {
                    "Box" => "Box",
                    "Rc" => "Rc",
                    _ => "Arc",
                };
                match args[0].variant() {
                    Some(("primitive", p)) if p.str() == Some("str") && form == "Box" => return Ok(Ty::BoxStr),
                    Some(("dyn_trait", x)) => {
                        return match self.dyn_trait(d, x, form, t) {
                            Err(_) if form == "Box" => Ok(Ty::Any(show(t))),
                            r => r,
                        };
                    }
                    _ => {}
                }
                match *one_of(self, 0)? {
                    Ty::Unit | Ty::Result(..) => no(t),
                    x => Ok(Ty::Wrap(form, Box::new(x))),
                }
            }
            ("Cow", 1) if show(&args[0]) == "str" => Ok(Ty::CowStr),
            ("HashMap" | "BTreeMap", 2) => {
                let (k, v) = (one_of(self, 0)?, one_of(self, 1)?);
                if !k.key() || *v == Ty::Unit {
                    return no(t);
                }
                Ok(Ty::Map(if name == "HashMap" { "HashMap" } else { "BTreeMap" }, k, v))
            }
            (n, 1) if LIST_FORMS.contains(&n) => {
                let x = one_of(self, 0)?;
                if *x == Ty::Unit || matches!(*x, Ty::Result(..)) || (n.ends_with("Set") && !x.key()) {
                    return no(t);
                }
                Ok(Ty::Seq(LIST_FORMS.iter().find(|f| **f == n).unwrap(), x))
            }
            ("Path" | "OsStr" | "Rc" | "RefCell" | "Cell" | "dyn", _) => no(t),
            _ if lifetime_args(rp) => no(t),
            _ => Ok(Ty::Any(show(t))),
        }
    }

    /// The type parameters of a generic item, and what they are here.
    fn env(&mut self, item: &Json, args: &[Json]) -> Result<BTreeMap<String, Json>, String> {
        let mut env = BTreeMap::new();
        let mut at = 0;
        for p in list(item.get("generics").and_then(|g| g.get("params"))) {
            let name = p.get("name").and_then(Json::str).unwrap_or("").to_string();
            let Some((kind, v)) = p.get("kind").and_then(Json::variant) else { continue };
            match kind {
                "lifetime" => {}
                "type" => {
                    let v = match args.get(at) {
                        Some(a) => a.clone(),
                        None => match v.get("default").filter(|d| !d.is_null()) {
                            Some(x) => subst(x, &env),
                            None => return Err(format!("a generic type (its `{name}` is not known here)")),
                        },
                    };
                    at += 1;
                    if matches!(v.variant(), Some(("generic", _))) {
                        return Err(format!("a generic type (its `{name}` is not known here)"));
                    }
                    env.insert(name, v);
                }
                _ => return Err("a type with a constant parameter".into()),
            }
        }
        Ok(env)
    }

    /// Whether everything in a type can be rebuilt from its contents, for
    /// the fields of a struct or an enum: types met on the way are taken
    /// to be so, since one that is not makes the answer no.
    fn crosses(&mut self, d: usize, id: &str, args: &[Json], seen: &mut Vec<String>) -> bool {
        let key = format!("{id} {}", args.iter().map(show).collect::<Vec<_>>().join(","));
        if seen.contains(&key) {
            return true;
        }
        seen.push(key);
        let Some(it) = self.docs[d].item(id).cloned() else { return false };
        let inner = it.get("inner").cloned().unwrap_or(Json::Null);
        if format!("{:?}", it.get("attrs")).contains("non_exhaustive") || !self.docs[d].public.contains_key(id) {
            return false;
        }
        let Some((kind, body)) = inner.variant() else { return false };
        let Ok(env) = self.env(body, args) else { return false };
        if list(body.get("generics").and_then(|g| g.get("params"))).iter().any(|p| p.get("kind").is_some_and(|k| k.get("lifetime").is_some())) {
            return false;
        }
        let mut fields: Vec<Json> = Vec::new();
        match kind {
            "struct" => {
                let Some(ids) = body.get("kind").and_then(|k| k.get("plain")).filter(|p| !p.get("has_stripped_fields").is_some_and(Json::bool)) else {
                    return false;
                };
                let ids = list(ids.get("fields"));
                if ids.is_empty() || (!self.has_impl(d, body, "Copy") && (self.changes(d, body) || self.has_impl(d, body, "Drop"))) {
                    return false;
                }
                for f in ids {
                    let Some(f) = self.docs[d].item(&f.id()) else { return false };
                    if f.get("visibility").and_then(Json::str) != Some("public") {
                        return false;
                    }
                    fields.push(f.get("inner").and_then(|i| i.get("struct_field")).cloned().unwrap_or(Json::Null));
                }
            }
            "enum" => {
                if body.get("has_stripped_variants").or_else(|| body.get("variants_stripped")).is_some_and(Json::bool)
                    || list(body.get("variants")).is_empty()
                {
                    return false;
                }
                for v in list(body.get("variants")) {
                    let Some(v) = self.docs[d].item(&v.id()) else { return false };
                    let k = v.get("inner").and_then(|i| i.get("variant")).and_then(|v| v.get("kind"));
                    let ids = match k.and_then(Json::variant) {
                        Some(("tuple", t)) => t.arr(),
                        Some(("struct", s)) => {
                            if s.get("has_stripped_fields").is_some_and(Json::bool) {
                                return false;
                            }
                            list(s.get("fields"))
                        }
                        _ => &[],
                    };
                    for f in ids {
                        let Some(f) = self.docs[d].item(&f.id()) else { return false };
                        fields.push(f.get("inner").and_then(|i| i.get("struct_field")).cloned().unwrap_or(Json::Null));
                    }
                }
            }
            _ => return false,
        }
        fields.iter().all(|f| self.field_crosses(d, &subst(f, &env), seen))
    }

    fn field_crosses(&mut self, d: usize, t: &Json, seen: &mut Vec<String>) -> bool {
        match t.variant() {
            Some(("primitive", p)) => number(p.str().unwrap_or("")).is_some(),
            Some(("tuple", ts)) => ts.arr().len() > 1 && ts.arr().iter().all(|x| self.field_crosses(d, x, seen)),
            Some(("array", a)) => a.get("type").cloned().is_some_and(|x| self.field_crosses(d, &x, seen)),
            Some(("resolved_path", rp)) => {
                let id = rp.get("id").map(Json::id).unwrap_or_default();
                let args: Vec<Json> = type_args(rp).into_iter().cloned().collect();
                match self.docs[d].item(&id).cloned() {
                    Some(it) => {
                        let inner = it.get("inner").cloned().unwrap_or(Json::Null);
                        if let Some(a) = inner.get("type_alias") {
                            let Ok(env) = self.env(a, &args) else { return false };
                            let target = subst(a.get("type").unwrap_or(&Json::Null), &env);
                            return self.field_crosses(d, &target, seen);
                        }
                        self.crosses(d, &id, &args, seen)
                    }
                    None => {
                        let name = last(path_of(rp).unwrap_or(""));
                        ["String", "PathBuf", "Option", "Box", "HashMap", "BTreeMap"].iter().chain(LIST_FORMS).any(|n| *n == name)
                            && args.iter().all(|a| self.field_crosses(d, a, seen))
                            // What only `ty` can say: nested options, keys.
                            && (args.iter().any(|a| self.local(d, a)) || self.ty(d, t).is_ok())
                    }
                }
            }
            _ => false,
        }
    }

    /// Whether a type names one of the crate's own.
    fn local(&self, d: usize, t: &Json) -> bool {
        match t {
            Json::Arr(a) => a.iter().any(|x| self.local(d, x)),
            Json::Obj(o) => o.iter().any(|(k, v)| (k == "id" && self.docs[d].item(&v.id()).is_some()) || self.local(d, v)),
            _ => false,
        }
    }

    /// The impls of a type: each with its trait's name.
    fn impls(&self, d: usize, body: &Json) -> Vec<(String, Json)> {
        list(body.get("impls"))
            .iter()
            .filter_map(|id| self.docs[d].item(&id.id()))
            .filter_map(|it| it.get("inner").and_then(|i| i.get("impl")))
            .map(|i| (i.get("trait").and_then(path_of).map(|p| last(p).to_string()).unwrap_or_default(), i.clone()))
            .collect()
    }

    fn has_impl(&self, d: usize, body: &Json, name: &str) -> bool {
        self.impls(d, body).iter().any(|(n, i)| {
            n == name
                && !i.get("is_negative").or_else(|| i.get("negative")).is_some_and(Json::bool)
                && i.get("blanket_impl").is_none_or(Json::is_null)
        })
    }

    /// Whether a method of the type's own changes it.
    fn changes(&self, d: usize, body: &Json) -> bool {
        self.impls(d, body).iter().filter(|(n, _)| n.is_empty()).any(|(_, i)| {
            list(i.get("items")).iter().filter_map(|m| self.docs[d].item(&m.id())).any(|m| {
                let sig = m.get("inner").and_then(|i| i.get("function")).and_then(|f| f.get("sig").or_else(|| f.get("decl")));
                receiver(sig.unwrap_or(&Json::Null)) == Some(Recv::Mut)
            })
        })
    }

    /// The struct or enum `id` with these type arguments: its number.
    fn kind(&mut self, d: usize, id: &str, args: &[Json], alias: Option<&str>) -> Result<usize, String> {
        let instance = match self.group(d, id) {
            Some(open) => self.member(d, id, args, open)?,
            None => None,
        };
        if let Some(k) = instance {
            if let Some(a) = alias {
                let (a, package) = (a.to_string(), self.kinds[k].package.clone());
                let taken = &mut self.out.entry(package).or_default().names;
                if !taken.contains(&a) {
                    taken.push(a.clone());
                    self.aliases.push((a, k));
                }
            }
            return Ok(k);
        }
        if args.iter().any(is_open) {
            let name = self.docs[d].item(id).and_then(|it| it.get("name")).and_then(Json::str).unwrap_or("?");
            return Err(format!("`{name}`, which has a class for each instance, not for every type"));
        }
        let shown: Vec<String> = args.iter().map(show).collect();
        let known = |k: &Kind| k.doc == d && k.id == id && list(k.ty.get("args")).iter().map(show).collect::<Vec<_>>() == shown;
        if let Some(i) = self.kinds.iter().position(known) {
            return Ok(i);
        }
        let it = self.docs[d].item(id).cloned().ok_or("a type of another crate")?;
        let (_, body) = it.get("inner").and_then(Json::variant).ok_or("not a type")?;
        let env = self.env(body, args)?;
        let name = it.get("name").and_then(Json::str).unwrap_or("").to_string();
        // `fn by_ref(&mut self) -> ByRef<Self>` gives a type inside itself
        // for as long as it is asked.
        if args.iter().any(|a| nested(a, id) > 1) {
            return Err(format!("`{name}` inside itself, again and again"));
        }
        let Some(path) = self.docs[d].public.get(id).cloned() else {
            return Err(format!("`{name}`, a type the crate keeps private"));
        };
        let mut rust = format!("::{path}");
        if !args.is_empty() {
            let spelled: Result<Vec<String>, String> = args.iter().map(|a| self.spell(d, a)).collect();
            rust.push_str(&format!("::<{}>", spelled?.join(", ")));
        }
        let package = self.owner[d].clone();
        let mut dovy = match alias {
            Some(a) => a.to_string(),
            None if args.is_empty() => dovy_name(&name),
            None => format!("{name}_{}", instance_name(&shown)),
        };
        let taken = &mut self.out.entry(package.clone()).or_default().names;
        if taken.contains(&dovy) || dovy == "Reader" || dovy == "Writer" {
            // Two modules have a type of this name.
            let parent = path.rsplit("::").nth(1).unwrap_or("").to_string();
            dovy = format!("{parent}_{dovy}");
        }
        taken.push(dovy.clone());
        // `DelayedFormat<StrftimeItems<'a>>` borrows too, by its argument.
        let lifetimes = has_lifetimes(body) || args.iter().any(|a| self.borrows(d, a));
        let auto = |g: &Self, n: &str| g.has_impl(d, body, n);
        let (send, sync, copy) = (auto(self, "Send"), auto(self, "Sync"), auto(self, "Copy"));
        let held_arg = args.iter().any(|a| self.local(d, a));
        let value = self.crosses(d, id, args, &mut Vec::new());
        self.kinds.push(Kind {
            doc: d,
            id: id.to_string(),
            name: dovy,
            package,
            rust,
            ty: Json::Obj(vec![("body".into(), body.clone()), ("args".into(), Json::Arr(args.to_vec()))]),
            env: env.clone(),
            // A value until its fields are read, so that a type may hold
            // itself.
            shape: if value { Shape::Struct(Vec::new()) } else { Shape::Handle },
            copy,
            send: send && !held_arg,
            shared: send && sync && !held_arg && !lifetimes,
            lifetimes,
            base: String::new(),
            targs: Vec::new(),
        });
        let at = self.kinds.len() - 1;
        if value {
            let shape = self.shape(d, body, &env)?;
            self.kinds[at].shape = shape;
        }
        Ok(at)
    }

    /// The kind that stands for a generic type with its own parameters,
    /// when it is a generic class in Dovy: one Rust holds, whose
    /// parameters are bound by the standard library's traits alone. A
    /// parameter with a trait of the crate (`DateTime<Tz: TimeZone>`)
    /// changes what the methods take and give: each instance has a class.
    fn group(&mut self, d: usize, id: &str) -> Option<usize> {
        let key = (d, id.to_string());
        if let Some(k) = self.groups.get(&key) {
            return *k;
        }
        self.groups.insert(key.clone(), None);
        let it = self.docs[d].item(id)?.clone();
        let (kind, body) = it.get("inner").and_then(Json::variant)?;
        let path = self.docs[d].public.get(id)?.clone();
        if !matches!(kind, "struct" | "enum") || has_lifetimes(body) {
            return None;
        }
        let generics = body.get("generics")?;
        let mut open = Vec::new();
        for p in list(generics.get("params")) {
            let t = p.get("kind").and_then(|k| k.get("type"))?;
            if t.get("default").is_none_or(Json::is_null) {
                open.push(p.get("name").and_then(Json::str)?.to_string());
            }
        }
        let own = self.impls(d, body);
        let own = own.iter().filter(|(n, _)| n.is_empty()).filter_map(|(_, i)| i.get("generics"));
        if open.is_empty() || std::iter::once(generics).chain(own).any(|g| self.bound_here(d, g)) {
            return None;
        }
        // A plain one is a value, an instance at a time.
        let number = one("primitive", Json::Str("i64".into()));
        if self.crosses(d, id, &vec![number; open.len()], &mut Vec::new()) {
            return None;
        }
        let args: Vec<Json> = open.iter().map(|n| one("dovy_param", Json::Str(n.clone()))).collect();
        let env = self.env(body, &args).ok()?;
        let name = dovy_name(it.get("name").and_then(Json::str)?);
        let package = self.owner[d].clone();
        let taken = &mut self.out.entry(package.clone()).or_default().names;
        if taken.contains(&name) || name == "Reader" || name == "Writer" {
            return None;
        }
        taken.push(name.clone());
        let auto = |n: &str| self.has_impl(d, body, n);
        let (send, sync) = (auto("Send"), auto("Sync"));
        self.kinds.push(Kind {
            doc: d,
            id: id.to_string(),
            name: format!("{name}<{}>", open.join(", ")),
            package,
            rust: format!("::{path}::<{}>", open.join(", ")),
            ty: Json::Obj(vec![("body".into(), body.clone()), ("args".into(), Json::Arr(args))]),
            env,
            shape: Shape::Handle,
            copy: false,
            send,
            shared: send && sync,
            lifetimes: false,
            base: name,
            targs: open.into_iter().map(Ty::Param).collect(),
        });
        let at = self.kinds.len() - 1;
        self.groups.insert(key, Some(at));
        Some(at)
    }

    /// Whether some bound names a trait of the crate.
    fn bound_here(&self, d: usize, t: &Json) -> bool {
        match t {
            Json::Arr(a) => a.iter().any(|x| self.bound_here(d, x)),
            Json::Obj(o) => o.iter().any(|(k, x)| {
                (k == "trait" && x.get("id").is_some_and(|i| self.docs[d].item(&i.id()).is_some())) || self.bound_here(d, x)
            }),
            _ => false,
        }
    }

    /// The instance of the generic class `open` with these type arguments;
    /// nothing when Dovy does not write them (`Stack<usize>`, which is not
    /// `Stack<Int>`), or when they must stay on a thread.
    fn member(&mut self, d: usize, id: &str, args: &[Json], open: usize) -> Result<Option<usize>, String> {
        let count = self.kinds[open].targs.len();
        let body = self.kinds[open].ty.get("body").cloned().unwrap_or(Json::Null);
        if args.len() < count {
            return Err(format!("a generic type, `{}`", self.kinds[open].name));
        }
        let (args, more) = args.split_at(count);
        let env = self.env(&body, args)?;
        let fixed: Vec<Json> = list(body.get("generics").and_then(|g| g.get("params")))
            .iter()
            .filter_map(|p| p.get("name").and_then(Json::str))
            .skip(count)
            .filter_map(|n| env.get(n).cloned())
            .collect();
        if more.iter().map(show).ne(fixed.iter().take(more.len()).map(show)) {
            return Ok(None);
        }
        let shown: Vec<String> = args.iter().map(show).collect();
        let known = |k: &Kind| !k.base.is_empty() && k.doc == d && k.id == id && list(k.ty.get("args")).iter().map(show).collect::<Vec<_>>() == shown;
        if let Some(k) = self.kinds.iter().position(known) {
            return Ok(Some(k));
        }
        let base = self.kinds[open].base.clone();
        if args.iter().any(|a| nested(a, id) > 1) {
            return Err(format!("`{base}` inside itself, again and again"));
        }
        let package = self.kinds[open].package.clone();
        let mut targs = Vec::new();
        for a in args {
            let Ok(t) = self.ty(d, a) else { return Ok(None) };
            if t.held() || t.refs() || !self.crosses_threads(&t) {
                return Ok(None);
            }
            if !is_open(a) && self.of_dovy(d, &self.dovy(&t, &package)).map(|j| show(&j)) != Ok(show(a)) {
                return Ok(None);
            }
            targs.push(t);
        }
        let spelled: Result<Vec<String>, String> = args.iter().map(|a| self.spell(d, a)).collect();
        let path = self.kinds[open].rust.split("::<").next().unwrap_or("").to_string();
        let names: Vec<String> = targs.iter().map(|t| self.dovy(t, &package)).collect();
        self.kinds.push(Kind {
            doc: d,
            id: id.to_string(),
            name: format!("{base}<{}>", names.join(", ")),
            package,
            rust: format!("{path}::<{}>", spelled?.join(", ")),
            ty: Json::Obj(vec![("body".into(), body), ("args".into(), Json::Arr(args.to_vec()))]),
            env,
            shape: Shape::Handle,
            copy: false,
            send: self.kinds[open].send,
            shared: self.kinds[open].shared,
            lifetimes: false,
            base,
            targs,
        });
        Ok(Some(self.kinds.len() - 1))
    }

    fn shape(&mut self, d: usize, body: &Json, env: &BTreeMap<String, Json>) -> Result<Shape, String> {
        let field = |g: &mut Self, id: &Json| -> Result<(String, Ty), String> {
            let f = g.docs[d].item(&id.id()).cloned().unwrap_or(Json::Null);
            let t = subst(f.get("inner").and_then(|i| i.get("struct_field")).unwrap_or(&Json::Null), env);
            Ok((f.get("name").and_then(Json::str).unwrap_or("").to_string(), g.ty(d, &t)?))
        };
        if let Some(p) = body.get("kind").and_then(|k| k.get("plain")) {
            let fs: Result<Vec<_>, String> = list(p.get("fields")).iter().map(|f| field(self, f)).collect();
            return Ok(Shape::Struct(fs?));
        }
        let mut out = Vec::new();
        for v in list(body.get("variants")) {
            let v = self.docs[d].item(&v.id()).cloned().unwrap_or(Json::Null);
            let name = v.get("name").and_then(Json::str).unwrap_or("").to_string();
            let fields = match v.get("inner").and_then(|i| i.get("variant")).and_then(|v| v.get("kind")).and_then(Json::variant) {
                Some(("tuple", t)) => {
                    let ts: Result<Vec<_>, String> = t.arr().iter().map(|f| Ok(field(self, f)?.1)).collect();
                    VariantFields::Tuple(ts?)
                }
                Some(("struct", s)) => {
                    let fs: Result<Vec<_>, String> = list(s.get("fields")).iter().map(|f| field(self, f)).collect();
                    VariantFields::Named(fs?)
                }
                _ => VariantFields::None,
            };
            out.push((name, fields));
        }
        Ok(Shape::Enum(out))
    }

    /// The Rust spelling of a type, with the crate's public paths.
    fn spell(&self, d: usize, t: &Json) -> Result<String, String> {
        if let Some(("dovy_doc", v)) = t.variant() {
            let name = v.get("name").and_then(Json::str).unwrap_or("");
            return self.types.iter().position(|t| t.0 == name).map_or_else(|| no(t), |n| Ok(format!("DovyDoc<{n}>")));
        }
        let all = |ts: Vec<&Json>| -> Result<String, String> {
            Ok(ts.into_iter().map(|a| self.spell(d, a)).collect::<Result<Vec<_>, _>>()?.join(", "))
        };
        match t.variant() {
            Some(("dovy_param", n)) => Ok(n.str().unwrap_or("").into()),
            Some(("primitive", p)) => Ok(p.str().unwrap_or("").into()),
            Some(("tuple", ts)) => Ok(format!("({}{})", all(ts.arr().iter().collect())?, if ts.arr().len() == 1 { "," } else { "" })),
            Some(("slice", s)) => Ok(format!("[{}]", self.spell(d, s)?)),
            Some(("array", a)) => {
                Ok(format!("[{}; {}]", self.spell(d, a.get("type").unwrap_or(&Json::Null))?, a.get("len").and_then(Json::str).unwrap_or("")))
            }
            Some(("borrowed_ref", r)) => {
                let m = if r.get("is_mutable").is_some_and(Json::bool) { "mut " } else { "" };
                Ok(format!("&{m}{}", self.spell(d, r.get("type").unwrap_or(&Json::Null))?))
            }
            Some(("resolved_path", rp)) => {
                let id = rp.get("id").map(Json::id).unwrap_or_default();
                let path = match self.docs[d].item(&id) {
                    Some(_) => format!("::{}", self.docs[d].public.get(&id).ok_or_else(|| format!("the Rust type `{}`", show(t)))?),
                    None => {
                        let home = self.docs[d].json.get("paths").and_then(|p| p.get(&id)).and_then(|p| p.get("path"));
                        if list(home).first().and_then(Json::str).is_some_and(|c| !["std", "alloc", "core"].contains(&c)) {
                            return no(t);
                        }
                        match last(path_of(rp).unwrap_or("")) {
                            n @ ("String" | "Vec" | "Option" | "Box" | "Result") => n.to_string(),
                            n @ ("HashMap" | "BTreeMap" | "HashSet" | "BTreeSet" | "VecDeque") => format!("std::collections::{n}"),
                            n @ ("Path" | "PathBuf") => format!("std::path::{n}"),
                            n @ ("Rc" | "Arc") => format!("std::{}::{n}", if n == "Rc" { "rc" } else { "sync" }),
                            "Cow" => "std::borrow::Cow".into(),
                            _ => return no(t),
                        }
                    }
                };
                let args = type_args(rp);
                if args.is_empty() { Ok(path) } else { Ok(format!("{path}<{}>", all(args)?)) }
            }
            _ => no(t),
        }
    }

    /// Whether a value of the type `t` may hold a reference: to a type
    /// argument of a class, what it was made from must outlive it.
    fn borrows(&self, d: usize, t: &Json) -> bool {
        match t {
            Json::Arr(a) => a.iter().any(|x| self.borrows(d, x)),
            Json::Obj(o) => {
                let named = t.get("path").and(t.get("id")).and_then(|id| self.docs[d].item(&id.id()));
                let declared = named.and_then(|it| it.get("inner")).and_then(Json::variant).is_some_and(|(_, b)| has_lifetimes(b));
                declared || o.iter().any(|(k, x)| k == "borrowed_ref" || (k == "lifetime" && x.str().is_some()) || self.borrows(d, x))
            }
            _ => false,
        }
    }

    /// The trait `id` of the crate, bound the first time it is met.
    fn trait_of(&mut self, d: usize, id: &str) -> Option<usize> {
        if let Some(i) = self.traits.iter().position(|t| t.doc == d && t.id == id) {
            return Some(i);
        }
        let it = self.docs[d].item(id)?.clone();
        let body = it.get("inner")?.get("trait")?.clone();
        let path = self.docs[d].public.get(id)?.clone();
        let name = dovy_name(it.get("name").and_then(Json::str)?);
        let at = self.traits.len();
        let package = self.owner[d].clone();
        self.traits.push(Trait {
            doc: d,
            id: id.into(),
            name: name.clone(),
            package: package.clone(),
            rust: format!("::{path}"),
            methods: Vec::new(),
            closed: Some(format!("the trait `{name}`, which refers to itself")),
        });
        let mut closed = None;
        let generic = |g: Option<&Json>| list(g.and_then(|g| g.get("params"))).iter().any(|p| p.get("kind").is_none_or(|k| k.get("lifetime").is_none()));
        if generic(body.get("generics")) {
            closed = Some(format!("the generic trait `{name}`"));
        }
        let (supers, _) = bounds_of(list(body.get("bounds")));
        if let Some(b) = supers.iter().find(|b| b.trait_path != "Debug") {
            closed = Some(format!("the trait `{name}`, which needs `{}`", b.trait_path));
        }
        let mut methods = Vec::new();
        for m in list(body.get("items")) {
            let Some(m) = self.docs[d].item(&m.id()).cloned() else { continue };
            let mname = m.get("name").and_then(Json::str).unwrap_or("").to_string();
            let Some(f) = m.get("inner").and_then(|i| i.get("function")) else {
                closed.get_or_insert(format!("the trait `{name}`, which has the associated item `{mname}`"));
                continue;
            };
            let provided = f.get("has_body").is_some_and(Json::bool);
            match self.trait_method(d, &mname, &m, f, provided) {
                Ok(x) => methods.push(x),
                Err(_) if provided => {}
                Err(why) => {
                    closed.get_or_insert(format!("the trait `{name}`, whose `{mname}` does not cross: {why}"));
                }
            }
        }
        self.traits[at].methods = methods;
        self.traits[at].closed = closed.clone();
        if closed.is_none() {
            self.out.entry(package).or_default().names.push(name);
            self.emit_trait(at, it.get("docs").and_then(Json::str), supers.iter().any(|b| b.trait_path == "Debug"));
        }
        Some(at)
    }

    fn trait_method(&mut self, d: usize, name: &str, it: &Json, f: &Json, provided: bool) -> Result<Method, String> {
        let sig = f.get("sig").or_else(|| f.get("decl")).ok_or("no signature")?;
        if list(f.get("generics").and_then(|g| g.get("params"))).iter().any(|p| p.get("kind").is_none_or(|k| k.get("lifetime").is_none())) {
            return Err("a generic method".into());
        }
        if f.get("header").is_some_and(|h| h.get("is_async").is_some_and(Json::bool) || h.get("is_unsafe").is_some_and(Json::bool)) {
            return Err("an `async` or `unsafe` method".into());
        }
        let receiver = match receiver(sig) {
            Some(Recv::Ref) => "&self",
            Some(Recv::Mut) => "&mut self",
            _ => return Err("a method without `&self`".into()),
        };
        let mut params = Vec::new();
        for p in list(sig.get("inputs")).iter().skip(1) {
            let t = p.arr().get(1).ok_or("no type")?;
            let ty = self.ty(d, t)?;
            if matches!(&ty, Ty::Ref(_, true) | Ty::Fun { .. } | Ty::Dyn(..) | Ty::Iter(_)) {
                return no(t);
            }
            params.push((dovy_name(p.arr()[0].str().unwrap_or("x")), ty, self.spell(d, t)?));
        }
        let (ret, ret_rust) = match sig.get("output").filter(|o| !o.is_null()) {
            None => (Ty::Unit, "()".to_string()),
            Some(o) => {
                let r = self.ty(d, o)?;
                if r.refs() || matches!(r, Ty::Fun { .. } | Ty::Dyn(..) | Ty::Iter(_) | Ty::Result(..)) {
                    return no(o);
                }
                (r, self.spell(d, o)?)
            }
        };
        let docs = it.get("docs").and_then(Json::str).map(str::to_string);
        Ok(Method { name: name.into(), docs, params, ret, ret_rust, receiver: receiver.into(), provided })
    }

    /// The Dovy trait, and the Rust type that implements the Rust one by
    /// calling Dovy.
    fn emit_trait(&mut self, at: usize, docs: Option<&str>, debug: bool) {
        let t = &self.traits[at];
        let (name, package, path, methods) = (t.name.clone(), t.package.clone(), t.rust.clone(), t.methods.clone());
        let mut d = String::new();
        doc_comment(docs, "", &mut d);
        let _ = writeln!(d, "pub trait {name} {{");
        let mut r = format!("struct DovyImpl{at}(DovyFn);\n");
        if debug {
            let _ = writeln!(r, "impl std::fmt::Debug for DovyImpl{at} {{\n    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {{\n        f.write_str(\"{name}\")\n    }}\n}}");
        }
        let _ = writeln!(r, "impl {path} for DovyImpl{at} {{");
        let mut first = true;
        for (op, m) in methods.iter().enumerate() {
            if m.provided {
                continue;
            }
            if !std::mem::replace(&mut first, false) {
                d.push('\n');
            }
            doc_comment(m.docs.as_deref(), "    ", &mut d);
            let ps: Vec<String> = m.params.iter().map(|(n, t, _)| format!("{n}: {}", self.dovy(t, &package))).collect();
            let _ = writeln!(d, "    fun {}({}): {}", dovy_name(&m.name), ps.join(", "), self.dovy(&m.ret, &package));
            let rps: Vec<String> = m.params.iter().enumerate().map(|(i, (_, _, s))| format!(", a{i}: {s}")).collect();
            let puts: String = m.params.iter().enumerate().map(|(i, (_, t, _))| self.put(&format!("a{i}"), t, false)).collect();
            let _ = writeln!(
                r,
                "    fn {}({}{}) -> {} {{\n        self.0.call({op}, |w| {{ let _ = &w; {puts} }}, |r| {{ let _ = &r; {} }})\n    }}",
                m.name,
                m.receiver,
                rps.concat(),
                m.ret_rust,
                self.take(&m.ret)
            );
        }
        d.push_str("}\n\n");
        r.push_str("}\n\n");
        self.helpers.push_str(&r);
        let types = &mut self.out.entry(package).or_default().types;
        types.push_str(&d);
    }

    /// The name of a type or a trait of `of` as `package` sees it.
    fn seen(&self, of: &str, name: &str, package: &str) -> String {
        if of == package { name.to_string() } else { format!("{of}.{name}") }
    }

    /// The Dovy type.
    fn dovy(&self, t: &Ty, p: &str) -> String {
        match t {
            Ty::Num { dovy, .. } => dovy.clone(),
            Ty::Size { .. } => "Int".into(),
            Ty::Big { .. } => "BigInt".into(),
            Ty::Bool => "Bool".into(),
            Ty::Char => "Char".into(),
            Ty::Str | Ty::Owned | Ty::Path | Ty::PathBuf | Ty::CowStr | Ty::BoxStr => "String".into(),
            Ty::Unit => "Unit".into(),
            Ty::Option(t) => format!("{}?", self.dovy(t, p)),
            Ty::Result(t, e) => format!("Result<{}, rustbridge.RustError<{}>>", self.dovy(t, p), self.dovy(e, p)),
            Ty::Seq(form, t) if form.ends_with("Set") => format!("Set<{}>", self.dovy(t, p)),
            Ty::Seq(_, t) | Ty::Slice(t) | Ty::Array(_, t) => format!("List<{}>", self.dovy(t, p)),
            Ty::Map(_, k, v) => format!("Map<{}, {}>", self.dovy(k, p), self.dovy(v, p)),
            Ty::Tuple(ts) => format!("({})", ts.iter().map(|t| self.dovy(t, p)).collect::<Vec<_>>().join(", ")),
            Ty::Handle(k) if !self.kinds[*k].base.is_empty() => {
                let k = &self.kinds[*k];
                format!("{}<{}>", self.seen(&k.package, &k.base, p), k.targs.iter().map(|t| self.dovy(t, p)).collect::<Vec<_>>().join(", "))
            }
            Ty::Value(k) | Ty::Handle(k) => self.seen(&self.kinds[*k].package, &self.kinds[*k].name, p),
            Ty::Any(_) => "rustbridge.RustObject".into(),
            Ty::Ref(t, _) | Ty::Wrap(_, t) => self.dovy(t, p),
            Ty::Fun { params, ret, kept, .. } => {
                let ps: Vec<String> = params.iter().map(|(t, _)| self.dovy(t, p)).collect();
                format!("{}({}) -> {}", if *kept { "shared " } else { "" }, ps.join(", "), self.dovy(ret, p))
            }
            Ty::Dyn(i, ..) => format!("any {}", self.seen(&self.traits[*i].package, &self.traits[*i].name, p)),
            Ty::Iter(t) => format!("rustbridge.RustIterator<{}>", self.dovy(t, p)),
            Ty::This => "Self".into(),
            Ty::Doc(n) => doc_name(*n),
            Ty::Param(n) => n.clone(),
        }
    }

    // ------------------------------------------------- the Rust side

    /// Rust statements writing `e`, a `t` (or a `&t` when `by_ref`), to `w`.
    fn put(&self, e: &str, t: &Ty, by_ref: bool) -> String {
        let star = if by_ref { "*" } else { "" };
        let (into, amp) = if by_ref { ("iter", "") } else { ("into_iter", "&") };
        match t {
            Ty::Param(n) => unreachable!("the template parameter `{n}` crosses"),
            Ty::Num { rust, .. } if rust.starts_with('f') => format!("w.float(({star}{e}) as f64);"),
            Ty::Num { .. } | Ty::Bool | Ty::Char => format!("w.int(({star}{e}) as i64);"),
            Ty::Size { .. } => format!("w.int(dovy_int({star}{e}));"),
            Ty::Big { .. } => format!("w.str(&({e}).to_string());"),
            Ty::Str | Ty::Owned | Ty::CowStr | Ty::BoxStr => format!("w.str(&{e});"),
            Ty::Path | Ty::PathBuf => format!("w.str(&({e}).to_string_lossy());"),
            Ty::Unit => format!("let _ = {e};"),
            Ty::Doc(n) => format!("w.doc::<{n}>({amp}{e});"),
            Ty::Option(t) => format!("match {e} {{ Some(x) => {{ w.int(1); {} }} None => w.int(0) }}", self.put("x", t, by_ref)),
            Ty::Seq(_, t) | Ty::Array(_, t) | Ty::Slice(t) => {
                format!("{{ let v = {e}; w.int(v.len() as i64); for x in v.{into}() {{ {} }} }}", self.put("x", t, by_ref))
            }
            Ty::Map(_, k, v) => format!(
                "{{ let v = {e}; w.int(v.len() as i64); for (k, x) in v.{into}() {{ {} {} }} }}",
                self.put("k", k, by_ref),
                self.put("x", v, by_ref)
            ),
            Ty::Tuple(ts) => {
                let names: Vec<String> = (0..ts.len()).map(|i| format!("x{i}")).collect();
                let puts: Vec<String> = ts.iter().zip(&names).map(|(t, n)| self.put(n, t, by_ref)).collect();
                format!("{{ let ({}) = {e}; {} }}", names.join(", "), puts.join(" "))
            }
            Ty::Value(k) => format!("put_v{k}(w, {amp}{e});"),
            Ty::Handle(_) if by_ref => format!("w.view(dovy_ptr({e}), false);"),
            Ty::Handle(_) => format!("w.handle({e});"),
            Ty::Any(_) if by_ref => {
                format!("{{ let v = {e}; let c = dovy_probe(v).crosses(); w.any_view(dovy_ptr(v), false, c); }}")
            }
            Ty::Any(_) => format!("{{ let v = {e}; let c = dovy_probe(&v).crosses(); w.any(v, c); }}"),
            Ty::Ref(t, m) => match (&**t, m) {
                (Ty::Handle(_), true) => format!("w.view({star}{e} as *mut _, true);"),
                (Ty::Any(_), true) => {
                    format!("{{ let v = {star}{e}; let c = dovy_probe(&*v).crosses(); w.any_view(v as *mut _, true, c); }}")
                }
                (t, true) => self.put(&format!("(&*{star}{e})"), t, true),
                (t, false) => self.put(&format!("({star}{e})"), t, true),
            },
            Ty::Wrap("Arc", t) if matches!(**t, Ty::Handle(_)) => format!("w.arc(({e}).clone());"),
            Ty::Wrap("Box", t) if !by_ref => self.put(&format!("(*{e})"), t, false),
            Ty::Wrap(_, t) if by_ref => self.put(&format!("(&**{e})"), t, true),
            Ty::Wrap(_, t) => self.put(&format!("(&*{e})"), t, true),
            Ty::Iter(t) => format!(
                "{{ let mut it = {e}; w.steps(Box::new(move |w: &mut DovyOut| match it.next() {{ Some(x) => {{ {} true }} None => false }})); }}",
                self.put("x", t, false)
            ),
            Ty::This | Ty::Fun { .. } | Ty::Dyn(..) | Ty::Result(..) => format!("let _ = {e};"),
        }
    }

    /// A Rust expression reading a `t` from `r`.
    fn take(&self, t: &Ty) -> String {
        match t {
            Ty::Param(n) => unreachable!("the template parameter `{n}` crosses"),
            Ty::Num { rust, .. } if rust.starts_with('f') => format!("r.float() as {rust}"),
            Ty::Num { rust, .. } => format!("r.int() as {rust}"),
            Ty::Size { rust } => format!("dovy_size::<{rust}>(r.int())"),
            Ty::Big { rust } => format!("dovy_big::<{rust}>(r.str())"),
            Ty::Bool => "(r.int() != 0)".into(),
            Ty::Char => "char::from_u32(r.int() as u32).unwrap_or('\\u{fffd}')".into(),
            Ty::Str => "r.str()".into(),
            Ty::Owned => "r.str().to_string()".into(),
            Ty::Path => "std::path::Path::new(r.str())".into(),
            Ty::PathBuf => "std::path::PathBuf::from(r.str())".into(),
            Ty::CowStr => "std::borrow::Cow::Owned(r.str().to_string())".into(),
            Ty::BoxStr => "Box::<str>::from(r.str())".into(),
            Ty::Unit => "()".into(),
            Ty::Doc(n) => format!("r.doc::<{n}>()"),
            Ty::Option(t) => format!("if r.int() != 0 {{ Some({}) }} else {{ None }}", self.take(t)),
            Ty::Seq(form, t) => {
                let c = if *form == "Vec" { "Vec<_>".to_string() } else { format!("std::collections::{form}<_>") };
                format!("{{ let n = r.int(); (0..n).map(|_| {}).collect::<{c}>() }}", self.take(t))
            }
            Ty::Slice(t) => self.take(&Ty::Seq("Vec", t.clone())),
            Ty::Array(n, t) => {
                format!("dovy_array::<_, {n}>({})", self.take(&Ty::Seq("Vec", t.clone())))
            }
            Ty::Map(form, k, v) => format!(
                "{{ let n = r.int(); (0..n).map(|_| ({}, {})).collect::<std::collections::{form}<_, _>>() }}",
                self.take(k),
                self.take(v)
            ),
            Ty::Tuple(ts) => format!("({})", ts.iter().map(|t| self.take(t)).collect::<Vec<_>>().join(", ")),
            Ty::Value(k) => format!("take_v{k}(r)"),
            Ty::Handle(k) => self.take_handle(*k, "{ let h = r.int(); h }"),
            Ty::Any(_) => "{ let h = r.int(); r.own_any(h) }".into(),
            Ty::Ref(t, m) => match (&**t, m) {
                (Ty::Handle(k), false) => format!("{{ let h = r.int(); r.read::<{}>(h) }}", self.kinds[*k].rust),
                (Ty::Handle(k), true) => format!("{{ let h = r.int(); r.write::<{}>(h) }}", self.kinds[*k].rust),
                (Ty::Any(_), false) => "{ let h = r.int(); r.read_any(h) }".into(),
                (Ty::Any(_), true) => "{ let h = r.int(); r.write_any(h) }".into(),
                (Ty::Slice(_), _) => format!("&{{ let v = {}; r.hold(v) }}[..]", self.take(t)),
                (t, _) => format!("&*{{ let v = {}; r.hold(v) }}", self.take(t)),
            },
            Ty::Wrap(form, t) => {
                let p = match *form {
                    "Box" => "Box",
                    "Rc" => "std::rc::Rc",
                    _ => "std::sync::Arc",
                };
                format!("{p}::new({})", self.take(t))
            }
            Ty::Fun { params, ret, form, .. } => {
                let ps: Vec<String> = params.iter().enumerate().map(|(i, (_, s))| format!("a{i}: {s}")).collect();
                let puts: String = params.iter().enumerate().map(|(i, (t, _))| self.put(&format!("a{i}"), t, false)).collect();
                let f = format!(
                    "{{ let f = DovyFn(r.int()); move |{}| f.call(0, |w| {{ let _ = &w; {puts} }}, |r| {{ let _ = &r; {} }}) }}",
                    ps.join(", "),
                    self.take(ret)
                );
                self.formed(form, f)
            }
            Ty::Dyn(i, form, auto) => {
                let made = self.formed(form, format!("DovyImpl{i}(DovyFn(r.int()))"));
                let holder = match *form {
                    "Box" => "Box",
                    "Rc" => "std::rc::Rc",
                    "Arc" => "std::sync::Arc",
                    _ => return made,
                };
                format!("{made} as {holder}<dyn {}{auto}>", self.traits[*i].rust)
            }
            Ty::Iter(_) | Ty::This | Ty::Result(..) => "unreachable!()".into(),
        }
    }

    fn formed(&self, form: &str, e: String) -> String {
        match form {
            "Box" => format!("Box::new({e})"),
            "Rc" => format!("std::rc::Rc::new({e})"),
            "Arc" => format!("std::sync::Arc::new({e})"),
            "ref" => format!("&*{{ let v = {e}; r.hold(v) }}"),
            "mut" => format!("{{ let v = {e}; r.hold(v) }}"),
            _ => e,
        }
    }

    fn take_handle(&self, k: usize, h: &str) -> String {
        let how = if self.kinds[k].copy { "copied" } else { "own" };
        format!("{{ let h = {h}; r.{how}(h) }}")
    }

    // ------------------------------------------------- the Dovy side

    /// Dovy statements writing `e`, a `t`, to the writer `w`.
    fn dovy_put(&self, w: &str, e: &str, t: &Ty, p: &str, depth: usize) -> String {
        let (w2, x) = (format!("rsW{depth}"), format!("rsX{depth}"));
        let inner = |t: &Ty| format!("{{ {w2}, {x} -> {} }}", self.dovy_put(&w2, &x, t, p, depth + 1));
        match t {
            Ty::Param(n) => unreachable!("the template parameter `{n}` crosses"),
            Ty::Num { rust, .. } if rust == "f64" => format!("{w}.float({e})"),
            Ty::Num { rust, .. } if rust == "f32" => format!("{w}.float(f64({e}))"),
            Ty::Num { rust, .. } if rust == "u64" => format!("{w}.unsigned({e})"),
            Ty::Num { dovy, .. } if dovy != "Int" => format!("{w}.int(Int({e}))"),
            Ty::Num { .. } | Ty::Size { .. } => format!("{w}.int({e})"),
            Ty::Big { .. } => format!("{w}.text({e}.show())"),
            Ty::Bool => format!("{w}.bool({e})"),
            Ty::Char => format!("{w}.int(Int({e}))"),
            Ty::Str | Ty::Owned | Ty::Path | Ty::PathBuf | Ty::CowStr | Ty::BoxStr => format!("{w}.text({e})"),
            Ty::Unit | Ty::Iter(_) | Ty::This | Ty::Result(..) => "()".into(),
            Ty::Doc(_) => format!("{w}.text(rustbridge.encoded({e}))"),
            Ty::Option(t) => format!("{w}.option({e}, {})", inner(t)),
            Ty::Seq(f, t) if f.ends_with("Set") => format!("{w}.set({e}, {})", inner(t)),
            Ty::Seq(_, t) | Ty::Slice(t) | Ty::Array(_, t) => format!("{w}.list({e}, {})", inner(t)),
            Ty::Map(_, k, v) => format!("{w}.map({e}, {}, {})", inner(k), inner(v)),
            Ty::Tuple(ts) => {
                ts.iter().enumerate().map(|(i, t)| self.dovy_put(w, &format!("{e}.{i}"), t, p, depth)).collect::<Vec<_>>().join("\n")
            }
            Ty::Value(k) => format!("{}({w}, {e})", self.seen(&self.kinds[*k].package, &format!("rsPut{}", self.kinds[*k].name), p)),
            Ty::Handle(_) | Ty::Any(_) => format!("{w}.object({e}.handle)"),
            Ty::Ref(t, _) | Ty::Wrap(_, t) => self.dovy_put(w, e, t, p, depth),
            Ty::Fun { params, ret, kept, .. } => {
                let names: Vec<String> = (0..params.len()).map(|i| format!("rsA{depth}x{i}")).collect();
                let mut b = String::new();
                for (n, (t, _)) in names.iter().zip(params) {
                    let _ = writeln!(b, "    let {n} = {}", self.dovy_take("rsIn", t, p, depth + 1));
                }
                let call = format!("{e}({})", names.join(", "));
                b.push_str(&self.dovy_answer(&call, ret, p, depth));
                let to = if *kept { "rustbridge.register" } else { "rsCalls.add" };
                format!("{w}.int({to}({{ rsOp, rsIn, rsOut ->\n{b}}}))")
            }
            Ty::Dyn(i, ..) => {
                let mut b = String::from("    match rsOp {\n");
                for (op, m) in self.traits[*i].methods.iter().enumerate().filter(|(_, m)| !m.provided) {
                    let names: Vec<String> = (0..m.params.len()).map(|i| format!("rsA{depth}x{i}")).collect();
                    let _ = writeln!(b, "        {op} -> {{");
                    for (n, (_, t, _)) in names.iter().zip(&m.params) {
                        let _ = writeln!(b, "            let {n} = {}", self.dovy_take("rsIn", t, p, depth + 1));
                    }
                    let call = format!("{e}.{}({})", dovy_name(&m.name), names.join(", "));
                    for l in self.dovy_answer(&call, &m.ret, p, depth).lines() {
                        let _ = writeln!(b, "        {l}");
                    }
                    b.push_str("        }\n");
                }
                b.push_str("        _ -> {}\n    }\n");
                format!("{w}.int(rsCalls.add({{ rsOp, rsIn, rsOut ->\n{b}}}))")
            }
        }
    }

    /// Dovy statements making a call for Rust and writing its result.
    fn dovy_answer(&self, call: &str, ret: &Ty, p: &str, depth: usize) -> String {
        if *ret == Ty::Unit {
            return format!("    {call}\n");
        }
        let mut b = format!("    let rsAnswer = {call}\n");
        for l in self.dovy_put("rsOut", "rsAnswer", ret, p, depth + 1).lines() {
            let _ = writeln!(b, "    {l}");
        }
        b
    }

    /// A Dovy expression reading a `t` from the reader `r`.
    fn dovy_take(&self, r: &str, t: &Ty, p: &str, depth: usize) -> String {
        let r2 = format!("rsR{depth}");
        let inner = |t: &Ty| format!("{{ {r2} -> {} }}", self.dovy_take(&r2, t, p, depth + 1));
        match t {
            Ty::Param(n) => unreachable!("the template parameter `{n}` crosses"),
            Ty::Num { rust, .. } if rust == "f64" => format!("{r}.float()"),
            Ty::Num { rust, .. } if rust == "f32" => format!("f32({r}.float())"),
            Ty::Num { rust, .. } if rust == "u64" => format!("{r}.unsigned()"),
            Ty::Num { dovy, .. } if dovy != "Int" => format!("{dovy}({r}.int())"),
            Ty::Num { .. } | Ty::Size { .. } => format!("{r}.int()"),
            Ty::Big { .. } => format!("rustbridge.big({r}.text())"),
            Ty::Bool => format!("{r}.bool()"),
            Ty::Char => format!("Char({r}.int())"),
            Ty::Str | Ty::Owned | Ty::Path | Ty::PathBuf | Ty::CowStr | Ty::BoxStr => format!("{r}.text()"),
            Ty::Unit | Ty::Fun { .. } | Ty::Dyn(..) | Ty::Result(..) => "()".into(),
            Ty::Doc(n) => format!("rustbridge.decoded<{}>({r}.text())", doc_name(*n)),
            Ty::Option(t) => format!("{r}.option({})", inner(t)),
            Ty::Seq(f, t) if f.ends_with("Set") => format!("{r}.set({})", inner(t)),
            Ty::Seq(_, t) | Ty::Slice(t) | Ty::Array(_, t) => format!("{r}.list({})", inner(t)),
            Ty::Map(_, k, v) => format!("{r}.map({}, {})", inner(k), inner(v)),
            Ty::Tuple(ts) => format!("({})", ts.iter().map(|t| self.dovy_take(r, t, p, depth)).collect::<Vec<_>>().join(", ")),
            Ty::Value(k) => format!("{}({r})", self.seen(&self.kinds[*k].package, &format!("rsTake{}", self.kinds[*k].name), p)),
            Ty::Handle(_) => format!("{}({r}.int())", self.dovy(t, p)),
            Ty::Any(_) => format!("rustbridge.RustObject({r}.int())"),
            Ty::Ref(t, _) | Ty::Wrap(_, t) => self.dovy_take(r, t, p, depth),
            Ty::Iter(t) => format!("rustbridge.RustIterator({r}.int(), {})", inner(t)),
            Ty::This => format!("{r}.int()"),
        }
    }
}

/// How a function takes `self`; nothing when it is not a method.
fn receiver(sig: &Json) -> Option<Recv> {
    let first = list(sig.get("inputs")).first()?;
    if first.arr().first().and_then(Json::str) != Some("self") {
        return None;
    }
    Some(match first.arr().get(1).and_then(Json::variant) {
        Some(("generic", _)) => Recv::Own,
        Some(("borrowed_ref", r)) if r.get("type").is_some_and(|t| show(t) == "Self") => {
            if r.get("is_mutable").or_else(|| r.get("mutable")).is_some_and(Json::bool) { Recv::Mut } else { Recv::Ref }
        }
        // `self: Box<Self>` and the like.
        _ => Recv::None,
    })
}

/// `i64_String` of `i64, String`, `Vec_f64` of `Vec<f64>`.
fn instance_name(args: &[String]) -> String {
    let mut out = String::new();
    for c in args.join("_").chars() {
        if c.is_alphanumeric() {
            out.push(c);
        } else if !out.ends_with('_') {
            out.push('_');
        }
    }
    out.trim_matches('_').to_string()
}

fn doc_comment(text: Option<&str>, indent: &str, out: &mut String) {
    let Some(text) = text.map(str::trim).filter(|t| !t.is_empty()) else { return };
    for line in text.lines() {
        let _ = writeln!(out, "{indent}{}", format!("/// {line}").trim_end());
    }
}

/// `Int, Map<String, Int>` in its pieces.
fn pieces(text: &str) -> Vec<String> {
    let (mut depth, mut out, mut cur) = (0, Vec::new(), String::new());
    for c in text.chars() {
        match c {
            '<' | '(' | '[' => depth += 1,
            '>' | ')' | ']' => depth -= 1,
            ',' if depth == 0 => {
                out.push(std::mem::take(&mut cur).trim().to_string());
                continue;
            }
            _ => {}
        }
        cur.push(c);
    }
    if !cur.trim().is_empty() {
        out.push(cur.trim().to_string());
    }
    out
}

/// Makes the function of a template: for a kind of its owner, with its own
/// type parameters and their Rust spelling, `::<i64>`.
type Make<'a> = dyn FnMut(&mut Gen, Option<usize>, &BTreeMap<String, Json>, &str) -> Result<Func, String> + 'a;

/// How a template is written.
#[derive(Clone, Copy, PartialEq)]
enum How {
    Shown,
    /// Private to its class.
    Hidden,
    /// Over a function of the base class, called for the types Rust refuses.
    Override,
}

/// The type parameters of a function in Rust's order, without `impl Trait`'s.
fn declared(it: &Json) -> Vec<String> {
    let generics = it.get("inner").and_then(|i| i.get("function")).and_then(|f| f.get("generics"));
    list(generics.and_then(|g| g.get("params")))
        .iter()
        .filter(|p| p.get("kind").and_then(|k| k.get("type")).is_some_and(|t| !t.get("is_synthetic").is_some_and(Json::bool)))
        .filter_map(|p| p.get("name").and_then(Json::str).map(str::to_string))
        .collect()
}

/// `t` with the name of its type parameter, when it is one serde reads or
/// writes.
fn named_doc(t: Json, name: &str) -> Json {
    match t.variant() {
        Some(("dovy_doc", v)) => {
            let reads = v.get("reads").is_some_and(Json::bool);
            one("dovy_doc", Json::Obj(vec![("name".into(), Json::Str(name.into())), ("reads".into(), Json::Bool(reads))]))
        }
        _ => t,
    }
}

impl Gen {
    /// The parameters' generic types, and `impl Trait`, as what Dovy passes:
    /// `AsRef<str>` a text, `Fn(A) -> R` a function, a trait of the crate
    /// an object that implements it.
    fn generic_env(&mut self, d: usize, generics: &Json, env: &mut BTreeMap<String, Json>) -> Result<(), String> {
        let wheres = list(generics.get("where_predicates")).to_vec();
        // `fn new<I, S>(all: I) where I: IntoIterator<Item = S>, S: AsRef<str>`:
        // `S` first, since `I` names it.
        let mut params = list(generics.get("params")).to_vec();
        let mut ordered = Vec::new();
        while !params.is_empty() {
            let free = params.iter().position(|g| {
                let name = g.get("name").and_then(Json::str).unwrap_or("");
                !params.iter().any(|o| {
                    let other = o.get("name").and_then(Json::str).unwrap_or("");
                    other != name
                        && (mentions(g, other)
                            || wheres.iter().filter_map(|w| w.get("bound_predicate")).any(|p| {
                                p.get("type").is_some_and(|t| show(t) == name) && p.get("bounds").is_some_and(|b| mentions(b, other))
                            }))
                })
            });
            ordered.push(params.remove(free.unwrap_or(0)));
        }
        for g in &ordered {
            let Some(t) = g.get("kind").and_then(|k| k.get("type")) else {
                if g.get("kind").and_then(|k| k.get("const")).is_some() {
                    return Err("a function with a constant parameter".into());
                }
                continue;
            };
            let name = g.get("name").and_then(Json::str).unwrap_or("").to_string();
            if env.contains_key(&name) || t.get("is_synthetic").or_else(|| t.get("synthetic")).is_some_and(Json::bool) {
                continue;
            }
            let mut bounds = list(t.get("bounds")).to_vec();
            for w in &wheres {
                if let Some(p) = w.get("bound_predicate").filter(|p| p.get("type").is_some_and(|t| show(t) == name)) {
                    bounds.extend(list(p.get("bounds")).to_vec());
                }
            }
            let bounds = subst(&Json::Arr(bounds), env);
            // `get<Q>(&self, key: &Q) where K: Borrow<Q>`: a key as Dovy
            // gives it, text for a `String`.
            let key = wheres.iter().filter_map(|w| w.get("bound_predicate")).find_map(|p| {
                let (all, _) = bounds_of(list(p.get("bounds")));
                let borrows = all.iter().any(|b| b.trait_path == "Borrow" && type_args(b.node).first().is_some_and(|t| show(t) == name));
                borrows.then(|| subst(p.get("type").unwrap_or(&Json::Null), env))
            });
            if let Some(k) = key.filter(|k| k.get("generic").is_none()) {
                let k = if show(&k) == "String" { one("primitive", Json::Str("str".into())) } else { k };
                env.insert(name, k);
                continue;
            }
            match self.bound_type(d, bounds.arr()) {
                Some(t) => {
                    let t = named_doc(t, &name);
                    env.insert(name, t);
                }
                None if self.open.is_some() => {
                    self.open.iter_mut().for_each(|o| o.push(name.clone()));
                    env.insert(name.clone(), one("dovy_param", Json::Str(name)));
                }
                None => return Err(format!("a generic function: name the types it is used with in [rust-instances] (its `{name}`)")),
            }
        }
        Ok(())
    }

    fn bound_type(&mut self, d: usize, bounds: &[Json]) -> Option<Json> {
        let (bounds, kept) = bounds_of(bounds);
        let reads = bounds.iter().any(|b| matches!(b.trait_path.as_str(), "Deserialize" | "DeserializeOwned"));
        if self.serde && (reads || bounds.iter().any(|b| b.trait_path == "Serialize")) {
            return Some(one("dovy_doc", Json::Obj(vec![("reads".into(), Json::Bool(reads))])));
        }
        let text = || one("primitive", Json::Str("str".into()));
        for b in &bounds {
            let args: Vec<Json> = type_args(b.node).into_iter().cloned().collect();
            match (b.trait_path.as_str(), args.as_slice()) {
                ("Fn" | "FnMut" | "FnOnce", _) => {
                    return Some(one("dovy_fn", Json::Obj(vec![("trait".into(), b.node.clone()), ("kept".into(), Json::Bool(kept))])));
                }
                ("AsRef" | "Borrow", [x]) if ["str", "Path", "OsStr"].contains(&show(x).as_str()) => return Some(borrowed(text())),
                ("AsRef" | "Borrow", [x]) => return Some(borrowed(x.clone())),
                ("Into", [x]) => return Some(x.clone()),
                ("ToString" | "Display", _) => return Some(named("String", vec![])),
                ("IntoIterator" | "Iterator", _) => return Some(named("Vec", vec![assoc(b.node, "Item")?])),
                _ if self.docs[d].item(&b.trait_id).is_some() => {
                    // A trait that Dovy cannot implement is given as the
                    // text it is implemented for (`Replacer` for `&str`).
                    let closed = self.trait_of(d, &b.trait_id).is_none_or(|i| self.traits[i].closed.is_some());
                    if closed && self.text_implements(d, &b.trait_id) {
                        return Some(borrowed(text()));
                    }
                    return Some(one("dovy_dyn", Json::Str(b.trait_id.clone())));
                }
                _ => {}
            }
        }
        None
    }

    /// `<Utc as TimeZone>::Offset` becomes what the implementation says.
    fn project(&self, d: usize, t: &Json) -> Json {
        if let Some(("qualified_path", q)) = t.variant() {
            let of = q.get("self_type").and_then(|t| t.get("resolved_path"));
            let name = q.get("name").and_then(Json::str).unwrap_or("");
            let found = of.and_then(|rp| {
                let id = rp.get("id")?.id();
                let args: Vec<Json> = type_args(rp).into_iter().cloned().collect();
                let (_, body) = self.docs[d].item(&id)?.get("inner")?.variant()?;
                let outer = BTreeMap::from([("Self".to_string(), q.get("self_type")?.clone())]);
                self.impls(d, body).iter().find_map(|(_, i)| self.impl_env(d, i, &outer, &args)?.remove(&format!("Self::{name}")))
            });
            return found.unwrap_or_else(|| t.clone());
        }
        match t {
            Json::Arr(a) => Json::Arr(a.iter().map(|x| self.project(d, x)).collect()),
            Json::Obj(o) => Json::Obj(o.iter().map(|(k, v)| (k.clone(), self.project(d, v))).collect()),
            t => t.clone(),
        }
    }

    /// Whether a trait of the crate is implemented for `&str`.
    fn text_implements(&self, d: usize, id: &str) -> bool {
        let Some(t) = self.docs[d].item(id).and_then(|it| it.get("inner")).and_then(|i| i.get("trait")) else { return false };
        list(t.get("implementations").or_else(|| t.get("implementors")))
            .iter()
            .filter_map(|i| self.docs[d].item(&i.id()))
            .filter_map(|i| i.get("inner")?.get("impl")?.get("for"))
            .any(|t| ["str", "&str"].contains(&show(t).as_str()))
    }

    /// `impl Trait` parameters become the types `bound_type` gives.
    fn param_impls(&mut self, d: usize, t: &Json) -> Json {
        if let Some(("impl_trait", b)) = t.variant() {
            let name = format!("impl {}", self.types.len());
            return self.bound_type(d, b.arr()).map_or_else(|| t.clone(), |t| named_doc(t, &name));
        }
        match t {
            Json::Arr(a) => Json::Arr(a.iter().map(|x| self.param_impls(d, x)).collect()),
            Json::Obj(o) => Json::Obj(o.iter().map(|(k, v)| (k.clone(), self.param_impls(d, v))).collect()),
            t => t.clone(),
        }
    }

    /// The function `it`, ready to be written; `env` holds what the type
    /// parameters around it are, `callee` its Rust path.
    fn function(&mut self, d: usize, name: &str, it: &Json, env: &BTreeMap<String, Json>, callee: String, own_life: bool) -> Result<Func, String> {
        let f = it.get("inner").and_then(|i| i.get("function")).ok_or("not a function")?;
        let sig = f.get("sig").or_else(|| f.get("decl")).ok_or("no signature")?;
        let header = f.get("header").unwrap_or(&Json::Null);
        if header.get("abi").and_then(Json::str).is_some_and(|a| a != "Rust") {
            return Err("a function of another ABI (use `@Foreign`)".into());
        }
        let mut env = env.clone();
        self.types.clear();
        self.generic_env(d, f.get("generics").unwrap_or(&Json::Null), &mut env)?;
        let recv = match receiver(sig) {
            None => Recv::None,
            Some(Recv::None) => return Err("a method whose `self` is not `self`, `&self` or `&mut self`".into()),
            Some(r) => r,
        };
        let mut params = Vec::new();
        let mut named_lifetimes = false;
        for p in list(sig.get("inputs")).iter().skip(usize::from(recv != Recv::None)) {
            let pair = p.arr();
            let (Some(pn), Some(pt)) = (pair.first().and_then(Json::str), pair.get(1)) else { continue };
            named_lifetimes |= names_lifetime(pt);
            if lives_forever(pt) {
                return Err(format!("the Rust type `{}`, which must live forever", show(pt)));
            }
            let t = subst(pt, &env);
            let t = self.project(d, &t);
            let t = self.param_impls(d, &t);
            let t = self.ty(d, &t)?;
            if matches!(t, Ty::Iter(_) | Ty::Result(..) | Ty::Unit) {
                return Err(format!("the Rust type `{}`", show(pt)));
            }
            // A `_` or a pattern has no name of its own.
            let pn = if pn.is_empty() || pn == "_" || !pn.chars().all(|c| c.is_alphanumeric() || c == '_') {
                format!("arg{}", params.len())
            } else {
                dovy_name(pn)
            };
            params.push((pn, t));
        }
        let out = sig.get("output").filter(|o| !o.is_null());
        let is_async = header.get("is_async").is_some_and(Json::bool);
        let ret = match out {
            None => Ty::Unit,
            Some(o) => {
                let same = recv == Recv::Mut && o.get("borrowed_ref").and_then(|r| r.get("type")).is_some_and(|t| show(t) == "Self");
                let t = self.project(d, &subst(o, &env));
                let steps = if self.steps { self.stepping(d, &t) } else { None };
                match steps.map_or_else(|| self.ty(d, &t), Ok)? {
                    Ty::Ref(h, true) if same && matches!(*h, Ty::Handle(_)) => Ty::This,
                    Ty::Fun { .. } | Ty::Dyn(..) => return Err(format!("the Rust type `{}`", show(o))),
                    t => t,
                }
            }
        };
        let elided = out.is_none_or(|o| !names_lifetime(o)) && !format!("{:?}", out).contains("impl_trait");
        Ok(Func {
            name: dovy_name(name),
            docs: it.get("docs").and_then(Json::str).map(str::to_string),
            types: self.types.iter().map(|t| t.1).collect(),
            callee,
            recv,
            params,
            ret,
            is_unsafe: header.get("is_unsafe").is_some_and(Json::bool),
            is_async,
            named_lifetimes: named_lifetimes || own_life,
            from_receiver: elided && matches!(recv, Recv::Ref | Recv::Mut) && !is_async,
            replaces: false,
        })
    }

    /// What a crate's type gives as an iterator, when it has type parameters
    /// and no generic class.
    fn stepping(&mut self, d: usize, t: &Json) -> Option<Ty> {
        let rp = t.get("resolved_path")?;
        let id = rp.get("id")?.id();
        let args: Vec<Json> = type_args(rp).into_iter().cloned().collect();
        if args.is_empty() || self.group(d, &id).is_some() {
            return None;
        }
        let (_, body) = self.docs[d].item(&id)?.get("inner")?.variant()?;
        let outer = BTreeMap::from([("Self".to_string(), t.clone())]);
        let item = self.impls(d, body).iter().filter(|(n, _)| n == "Iterator").find_map(|(_, i)| self.impl_env(d, i, &outer, &args)?.remove("Self::Item"))?;
        // Dovy would change a copy of what it gives.
        if show(&item).contains("&mut ") {
            return None;
        }
        match self.ty(d, &item).ok()? {
            Ty::Option(_) | Ty::Result(..) | Ty::Unit | Ty::Iter(_) => None,
            t => Some(Ty::Iter(Box::new(t))),
        }
    }

    /// Whether a result keeps something borrowed.
    fn lends(&self, t: &Ty) -> bool {
        match t {
            Ty::Ref(t, _) => t.held() || self.lends(t),
            Ty::Handle(k) => self.kinds[*k].lifetimes,
            Ty::Iter(_) | Ty::This => true,
            Ty::Any(_) => false,
            Ty::Option(t) | Ty::Seq(_, t) | Ty::Array(_, t) | Ty::Slice(t) | Ty::Wrap(_, t) => self.lends(t),
            Ty::Map(_, a, b) | Ty::Result(a, b) => self.lends(a) || self.lends(b),
            Ty::Tuple(ts) => ts.iter().any(|t| self.lends(t)),
            _ => false,
        }
    }

    /// Whether what a call uses and gives may cross to another thread.
    fn crosses_threads(&self, t: &Ty) -> bool {
        match t {
            Ty::Handle(k) => self.kinds[*k].shared,
            Ty::Any(_) | Ty::Fun { .. } | Ty::Dyn(..) | Ty::Iter(_) | Ty::This => false,
            Ty::Ref(t, _) | Ty::Option(t) | Ty::Seq(_, t) | Ty::Array(_, t) | Ty::Slice(t) => self.crosses_threads(t),
            Ty::Wrap(f, t) => *f != "Rc" && self.crosses_threads(t),
            Ty::Map(_, a, b) | Ty::Result(a, b) => self.crosses_threads(a) && self.crosses_threads(b),
            Ty::Tuple(ts) => ts.iter().all(|t| self.crosses_threads(t)),
            _ => true,
        }
    }

    /// The Rust type a Dovy type is given as to a generic function, as
    /// rustdoc would write it: `Int` is `i64`, `List<T>` a `Vec`.
    fn of_dovy(&self, d: usize, text: &str) -> Result<Json, String> {
        let text = text.trim();
        let path = |name: &str, id: Json, args: Vec<Json>| {
            let args = args.into_iter().map(|a| one("type", a)).collect();
            let args = one("angle_bracketed", Json::Obj(vec![("args".into(), Json::Arr(args))]));
            one("resolved_path", Json::Obj(vec![("path".into(), Json::Str(name.into())), ("id".into(), id), ("args".into(), args)]))
        };
        if let Some(t) = text.strip_suffix('?') {
            return Ok(path("Option", Json::Null, vec![self.of_dovy(d, t)?]));
        }
        if let Some(inner) = text.strip_prefix('(').and_then(|t| t.strip_suffix(')')) {
            let items: Result<Vec<Json>, String> = pieces(inner).iter().map(|t| self.of_dovy(d, t)).collect();
            return Ok(one("tuple", Json::Arr(items?)));
        }
        if let Some((name, rest)) = text.split_once('<') {
            let args: Result<Vec<Json>, String> =
                pieces(rest.strip_suffix('>').unwrap_or(rest)).iter().map(|t| self.of_dovy(d, t)).collect();
            let name = match name {
                "List" => "Vec",
                "Map" => "HashMap",
                "Set" => "HashSet",
                n if self.kinds.iter().any(|k| k.doc == d && k.base == n) => {
                    let k = self.kinds.iter().find(|k| k.doc == d && k.base == n).unwrap();
                    return Ok(path(last(k.rust.split("::<").next().unwrap_or("")), Json::Str(k.id.clone()), args?));
                }
                _ => return Err(format!("Rust does not know the Dovy type `{text}`")),
            };
            return Ok(path(name, Json::Null, args?));
        }
        let rust = match text {
            "Int" => "i64",
            "Bool" => "bool",
            "Char" => "char",
            "BigInt" => "i128",
            "String" => return Ok(path("String", Json::Null, vec![])),
            t => t,
        };
        if number(rust).is_some() {
            return Ok(one("primitive", Json::Str(rust.into())));
        }
        match self.kinds.iter().find(|k| k.doc == d && k.name == text) {
            Some(k) => Ok(path(last(k.rust.split("::<").next().unwrap_or("")), Json::Str(k.id.clone()), list(k.ty.get("args")).to_vec())),
            None => Err(format!("Rust does not know the Dovy type `{text}`: use a number, a text, a collection of them or a type of the crate")),
        }
    }

    /// A generic function that nothing tells the types of, as a generic
    /// Dovy function.
    #[allow(clippy::too_many_arguments)]
    fn template(&mut self, d: usize, name: &str, it: &Json, env: &BTreeMap<String, Json>, callee: &str, own_life: bool, owner: Option<usize>, package: &str) -> Result<String, String> {
        let declared = declared(it);
        self.template_of(d, &dovy_name(name), owner, package, &declared, How::Shown, &mut |g, _, extra, turbofish| {
            let mut env = env.clone();
            env.extend(extra.clone());
            g.function(d, name, it, &env, format!("{callee}{turbofish}"), own_life)
        })
    }

    /// A Dovy function with type parameters, those of its generic class
    /// first: it calls the instance made for the types it is used with
    /// (`uses`). A build finds which are missing from `generics.txt` and
    /// runs the generator again with them. `make` gives the function for a
    /// kind of the owner and for its own type parameters, `declared` in
    /// Rust's order: with none, those nothing tells stay open.
    #[allow(clippy::too_many_arguments)]
    fn template_of(&mut self, d: usize, name: &str, owner: Option<usize>, package: &str, declared: &[String], how: How, make: &mut Make<'_>) -> Result<String, String> {
        self.steps = true;
        let made = self.template_with(d, name, owner, package, declared, how, make);
        self.steps = false;
        made
    }

    #[allow(clippy::too_many_arguments)]
    fn template_with(&mut self, d: usize, name: &str, owner: Option<usize>, package: &str, declared: &[String], how: How, make: &mut Make<'_>) -> Result<String, String> {
        self.open = Some(Vec::new());
        let made = make(self, owner, &BTreeMap::new(), "");
        let open = self.open.take().unwrap_or_default();
        let f = made?;
        // The class's parameters, when it is generic.
        let class = owner.filter(|k| !self.kinds[*k].base.is_empty()).map(|k| self.groups[&(d, self.kinds[k].id.clone())].unwrap_or(k));
        let class_params: Vec<String> = class.map(|k| self.kinds[k].targs.iter().map(|t| self.dovy(t, package)).collect()).unwrap_or_default();
        let value_owner = owner.is_some_and(|k| self.kinds[k].shape != Shape::Handle);
        if (open.is_empty() && class.is_none()) || !f.types.is_empty() || (value_owner && f.recv == Recv::Mut) {
            return Err("a generic function of this form".into());
        }
        if f.params.iter().any(|(_, t)| matches!(t, Ty::Ref(t, true) if !matches!(**t, Ty::Handle(_) | Ty::Any(_)))) {
            return Err("a generic function that changes its argument".into());
        }
        let own: Vec<String> = declared.iter().filter(|n| open.contains(n)).cloned().collect();
        let types: Vec<String> = class_params.iter().chain(&own).cloned().collect();
        let owner_name = class.or(owner).map(|k| self.kinds[k].name.clone()).unwrap_or_default();
        let short = class.map(|k| self.kinds[k].base.clone()).unwrap_or_else(|| owner_name.clone());
        let shown = if short.is_empty() { name.to_string() } else { format!("{short}.{name}") };
        let _ = writeln!(self.generics, "T\t{package}\t{shown}");
        let result = |g: &Self, t: &Ty| if *t == Ty::This { owner_name.clone() } else { g.dovy(t, package) };
        let (ret, params) = (result(self, &f.ret), f.params.iter().map(|(_, t)| self.dovy(t, package)).collect::<Vec<_>>());

        let mut instances = String::new();
        let mut body = String::new();
        let start = format!("{shown}<");
        for (n, (p, used)) in self.uses.clone().iter().enumerate() {
            let Some(args) = used.strip_prefix(&start).and_then(|t| t.strip_suffix('>')).filter(|_| p == package) else { continue };
            let args = pieces(args);
            if args.len() != types.len() {
                continue;
            }
            // The instance's type arguments, then the function itself.
            let mut given = Vec::new();
            let mut one_of = || -> Result<(Func, String, Option<usize>), String> {
                let mut rust = Vec::new();
                for a in &args {
                    let json = self.of_dovy(d, a)?;
                    let ty = self.ty(d, &json)?;
                    given.push(self.dovy(&ty, package));
                    rust.push(json);
                }
                let (of_class, of_own) = rust.split_at(class_params.len());
                let at = match class {
                    Some(k) => {
                        let id = self.kinds[k].id.clone();
                        let at = self.member(d, &id, of_class, k)?;
                        Some(at.ok_or_else(|| format!("Dovy cannot hold a Rust `{short}` of `{}`", args[..class_params.len()].join(", ")))?)
                    }
                    None => owner,
                };
                let extra: BTreeMap<String, Json> = own.iter().cloned().zip(of_own.iter().cloned()).collect();
                let spelled: Result<Vec<String>, String> =
                    declared.iter().map(|n| if let Some(t) = extra.get(n) { self.spell(d, t) } else { Ok("_".into()) }).collect();
                let turbofish = if extra.is_empty() { String::new() } else { format!("::<{}>", spelled?.join(", ")) };
                let mut g = make(self, at, &extra, &turbofish)?;
                g.name = format!("rsUse{n}_{name}");
                g.docs = None;
                g.replaces = false;
                self.this = class.map(|_| owner_name.clone());
                let text = self.emit(&g, at, package);
                self.this = None;
                if text.is_empty() {
                    let why = self.out.get_mut(package).and_then(|o| o.unbound.pop()).map(|u| u.1);
                    return Err(why.unwrap_or_else(|| "refused".into()));
                }
                Ok((g, text.replacen("pub ", "", 1), at))
            };
            let (g, text, at) = match one_of() {
                Ok(made) => made,
                Err(why) => {
                    let why = if how == How::Override { String::new() } else { why.replace(['\n', '\t'], " ") };
                    let _ = writeln!(self.generics, "I\t{package}\t{used}\t{why}");
                    continue;
                }
            };
            let _ = writeln!(self.generics, "I\t{package}\t{used}\t");
            instances.push_str(&text);
            let same: Vec<String> = types.iter().zip(&given).map(|(t, i)| format!("__sameType<{t}, {i}>()")).collect();
            let cast = |from: &str, to: &str, v: String| if from == to { v } else { format!("__as<{from}, {to}>({v})") };
            let passed: Vec<String> =
                f.params.iter().zip(&params).zip(&g.params).map(|(((n, _), t), (_, i))| cast(t, &self.dovy(i, package), n.clone())).collect();
            let to = match (at, f.recv) {
                (Some(k), Recv::None) => format!("{}.", self.kinds[k].name),
                (Some(_), _) => "self.".into(),
                _ => String::new(),
            };
            let call = format!("{to}{}({})", g.name, passed.join(", "));
            let call = if f.is_unsafe { format!("unsafe {{ {call} }}") } else { call };
            let call = cast(&result(self, &g.ret), &ret, call);
            let _ = writeln!(body, "    if {} {{\n        return {call}\n    }}", same.join(" and "));
        }
        let mut text = String::new();
        if how == How::Shown {
            doc_comment(f.docs.as_deref(), "", &mut text);
        }
        let none = if how == How::Override {
            format!("return super.{name}()")
        } else {
            format!("fail(\"`{shown}` of the Rust crate was not built for these types\")")
        };
        let _ = write!(
            text,
            "{}{}{}fun {name}{}({}): {ret} {{\n{body}    {none}\n}}",
            match how {
                How::Shown => "pub ",
                How::Hidden => "",
                How::Override => "override ",
            },
            if owner.is_some() && f.recv == Recv::None { "static " } else { "" },
            if f.is_unsafe { "unsafe " } else { "" },
            if own.is_empty() { String::new() } else { format!("<{}>", own.join(", ")) },
            f.params.iter().zip(&params).map(|((n, _), t)| format!("{n}: {t}")).collect::<Vec<_>>().join(", ")
        );
        let ind = if owner.is_some() { "    " } else { "" };
        Ok(format!("{instances}{ind}{}\n\n", indented(&text, ind)))
    }

    /// Writes the bridge function of `f` and its Dovy binding, a method of
    /// `owner` when there is one.
    fn emit(&mut self, f: &Func, owner: Option<usize>, package: &str) -> String {
        let sym = format!("dovyrs_{}_{}", package.trim_start_matches('_'), self.count);
        self.count += 1;
        if let Some(why) = self.refused.get(&sym) {
            let shown = owner.map(|k| format!("{}.", self.kinds[k].name)).unwrap_or_default() + &f.name;
            let why = why.clone();
            self.out.entry(package.to_string()).or_default().unbound.push((shown, why));
            return String::new();
        }
        let leaf = self.leaf(f, &sym);
        let ind = if owner.is_some() { "    " } else { "" };
        let self_ty = owner.map(|k| if self.kinds[k].shape == Shape::Handle { Ty::Handle(k) } else { Ty::Value(k) });
        let mut all: Vec<(String, Ty)> = Vec::new();
        if f.recv != Recv::None {
            let t = self_ty.clone().unwrap_or(Ty::Unit);
            let t = match f.recv {
                Recv::Ref => Ty::Ref(Box::new(t), false),
                Recv::Mut => Ty::Ref(Box::new(t), true),
                _ => t,
            };
            all.push(("self".into(), t));
        }
        all.extend(f.params.iter().cloned());
        let lends = self.lends(&f.ret);
        let storing: Vec<usize> = if f.named_lifetimes && all.len() > 1 {
            let life = |t: &Ty| matches!(t, Ty::Ref(t, _) if matches!(**t, Ty::Handle(k) if self.kinds[k].lifetimes));
            (0..all.len()).filter(|i| life(&all[*i].1)).collect()
        } else {
            Vec::new()
        };
        // `&mut` of what Dovy holds by value: written back after the call.
        let written_back = |t: &Ty| matches!(t, Ty::Ref(t, true) if !matches!(**t, Ty::Handle(_) | Ty::Any(_)));
        let backs: Vec<usize> = (0..all.len()).filter(|i| written_back(&all[*i].1)).collect();
        let own_thread = f.is_async && all.iter().all(|(_, t)| self.crosses_threads(t)) && self.crosses_threads(&f.ret) && !lends;

        // How each parameter is passed.
        let mut cparams: Vec<String> = Vec::new();
        let mut fparams: Vec<String> = Vec::new();
        let mut cargs: Vec<String> = Vec::new();
        let mut takes = String::new();
        let mut args: Vec<String> = Vec::new();
        let mut puts = String::new();
        let mut before = String::new();
        let mut after = String::new();
        let mut words = !f.types.is_empty();
        for (n, reads) in f.types.iter().enumerate() {
            let t = doc_name(n);
            let check = if *reads { format!("rustbridge.reading<{t}>()") } else { "0".into() };
            let _ = writeln!(puts, "rsWords.text(rustbridge.shape<{t}>())\nrsWords.int({check})");
            let _ = writeln!(takes, "        let _t{n} = r.typed({n});");
        }
        for (i, (n, t)) in all.iter().enumerate() {
            let v = format!("a{i}");
            let dn = if n == "self" { "self".to_string() } else { n.clone() };
            let kept = dn.clone();
            let c = if n == "self" { "rsSelf".to_string() } else { n.clone() };
            if i > 0 && (lends || !storing.is_empty()) {
                let _ = writeln!(takes, "        r.param = {i};");
            }
            let numbers = |t: &Ty| matches!(t, Ty::Num { .. });
            let mut direct = |cp: String, fp: String, ca: String| {
                cparams.push(cp);
                fparams.push(fp);
                cargs.push(ca);
            };
            match t {
                Ty::Num { rust, dovy } => direct(format!("{v}: {rust}"), format!("{c}: {dovy}"), dn),
                Ty::Size { rust } => {
                    direct(format!("{v}: i64"), format!("{c}: Int"), dn);
                    let _ = writeln!(takes, "        let {v}: {rust} = dovy_size({v});");
                }
                Ty::Bool => {
                    direct(format!("{v}: u8"), format!("{c}: u8"), format!("if {dn} {{ u8(1) }} else {{ u8(0) }}"));
                    let _ = writeln!(takes, "        let {v} = {v} != 0;");
                }
                Ty::Char => {
                    direct(format!("{v}: u32"), format!("{c}: u32"), format!("u32(Int({dn}))"));
                    let _ = writeln!(takes, "        let {v} = char::from_u32({v}).unwrap_or('\\u{{fffd}}');");
                }
                Ty::Str | Ty::Owned | Ty::Path | Ty::PathBuf => {
                    direct(
                        format!("{v}_p: *const u8, {v}_n: i64"),
                        format!("{c}P: c.Str, {c}N: Int"),
                        format!("{dn}.toC(), {dn}.byteCount"),
                    );
                    let how = match t {
                        Ty::Owned => format!("r.text({v}_p, {v}_n).to_string()"),
                        Ty::Path => format!("std::path::Path::new(r.text({v}_p, {v}_n))"),
                        Ty::PathBuf => format!("std::path::PathBuf::from(r.text({v}_p, {v}_n))"),
                        _ => format!("r.text({v}_p, {v}_n)"),
                    };
                    let _ = writeln!(takes, "        let {v} = {how};");
                }
                Ty::Handle(_) | Ty::Any(_) => {
                    direct(format!("{v}: i64"), format!("{c}: Int"), format!("{dn}.handle"));
                    let how = match t {
                        Ty::Handle(k) => self.take_handle(*k, &v),
                        _ => format!("r.own_any({v})"),
                    };
                    if storing.contains(&i) {
                        let _ = writeln!(takes, "        let h{i} = {v};");
                    }
                    let _ = writeln!(takes, "        let {v} = {how};");
                }
                Ty::Ref(x, m) if matches!(**x, Ty::Handle(_) | Ty::Any(_)) => {
                    direct(format!("{v}: i64"), format!("{c}: Int"), format!("{dn}.handle"));
                    let how = format!("{}{}", if *m { "write" } else { "read" }, if matches!(**x, Ty::Any(_)) { "_any" } else { "" });
                    if storing.contains(&i) {
                        let _ = writeln!(takes, "        let h{i} = {v};");
                    }
                    let of = match **x {
                        Ty::Handle(k) => format!("::<{}>", self.kinds[k].rust),
                        _ => String::new(),
                    };
                    let _ = writeln!(takes, "        let {v} = r.{how}{of}({v});");
                }
                Ty::Ref(x, false) if matches!(&**x, Ty::Slice(e) if numbers(e)) => {
                    let Ty::Slice(e) = &**x else { unreachable!() };
                    self.lent_list(e, &v, &c, &dn, &mut cparams, &mut fparams, &mut cargs, &mut before, &mut after);
                    let _ = writeln!(takes, "        let {v} = r.slice({v}_p, {v}_n);");
                }
                Ty::Seq("Vec", e) if numbers(e) => {
                    self.lent_list(e, &v, &c, &dn, &mut cparams, &mut fparams, &mut cargs, &mut before, &mut after);
                    let _ = writeln!(takes, "        let {v} = r.slice({v}_p, {v}_n).to_vec();");
                }
                t => {
                    words = true;
                    puts.push_str(&self.dovy_put("rsWords", &dn, t, package, 0));
                    puts.push('\n');
                    let how = match t {
                        Ty::Ref(x, true) => {
                            let _ = writeln!(takes, "        let b{i}: *mut _ = {{ let v = {}; r.hold(v) }};", self.take(x));
                            let slice = if matches!(**x, Ty::Slice(_)) { "[..]" } else { "" };
                            if slice.is_empty() { format!("unsafe {{ &mut *b{i} }}") } else { format!("unsafe {{ &mut *b{i} }}.as_mut_slice()") }
                        }
                        t => self.take(t),
                    };
                    let _ = writeln!(takes, "        let {v} = {how};");
                }
            }
            args.push(v);
            if t.held() && n != "self" {
                let _ = writeln!(after, "rustbridge.alive({kept})");
            }
        }

        // The Rust side.
        let _ = writeln!(
            self.rust,
            "#[no_mangle]\npub extern \"C\" fn {sym}({}rs_w: *const i64, rs_n: i64, {}ret: *mut i64) -> i32 {{",
            cparams.iter().map(|p| format!("{p}, ")).collect::<String>(),
            if own_thread { "rs_id: i64, " } else { "" }
        );
        let _ = writeln!(self.rust, "    let ret = DovySlots(ret);");
        let open = if own_thread { "dovy_async(rs_id, move || dovy_call(ret, move || {" } else { "dovy_call(ret, move || {" };
        let _ = writeln!(self.rust, "    {open}\n        let mut rs = DovyIn::new(rs_w, rs_n, {});\n        let r = &mut rs;", lends || !storing.is_empty());
        self.rust.push_str(&takes);
        for i in &storing {
            let _ = writeln!(self.rust, "        r.lend_to(h{i}, {i});");
        }
        if f.ret == Ty::This {
            let _ = writeln!(self.rust, "        let this = a0 as *const _ as *const u8;");
        }
        let call = format!("{}({})", f.callee, args.join(", "));
        let call = if f.is_async { format!("dovy_wait({call})") } else { call };
        let call = if f.is_unsafe { format!("unsafe {{ {call} }}") } else { call };
        let _ = writeln!(self.rust, "        let v = {call};");
        let lease = if lends { format!("Some(r.lease({}))", f.from_receiver) } else { "None".into() };
        if lends {
            let _ = writeln!(self.rust, "        let lease = {lease};");
        }
        let new_out = format!("let mut out = DovyOut {{ lease: {}, ..Default::default() }}; let w = &mut out;", if lends { "lease.clone()" } else { "None" });
        let backs_put: String = backs
            .iter()
            .map(|i| {
                let Ty::Ref(x, _) = &all[*i].1 else { unreachable!() };
                self.put(&format!("(unsafe {{ &*b{i} }})"), x, true)
            })
            .collect();
        let ok_ty = match &f.ret {
            Ty::Result(ok, _) => &**ok,
            t => t,
        };
        let plain = ok_ty.plain_result() && backs.is_empty();
        let give = if plain {
            put_slots("v", ok_ty, 0)
        } else if *ok_ty == Ty::This {
            format!("{{ {new_out} if v as *const _ as *const u8 == this {{ w.int(0) }} else {{ w.view(v as *mut _, true) }} {backs_put} out.give(ret); }}")
        } else {
            format!("{{ {new_out} {} {backs_put} out.give(ret); }}", self.put("v", ok_ty, false))
        };
        match &f.ret {
            Ty::Result(_, e) => {
                let _ = writeln!(
                    self.rust,
                    "        match v {{\n            Ok(v) => {{ {give} 0 }}\n            Err(e) => {{ dovy_put_error!(ret, &e); {new_out} {} {backs_put} out.give(ret.after(4)); 1 }}\n        }}",
                    self.put("e", e, false)
                );
            }
            _ => {
                let _ = writeln!(self.rust, "        {give}\n        0");
            }
        }
        let _ = writeln!(self.rust, "    }}){}\n}}\n", if own_thread { ");\n    0" } else { "" });

        // The Dovy side.
        let mut d = String::new();
        if !f.replaces {
            doc_comment(f.docs.as_deref(), "", &mut d);
        }
        let inout = |i: usize| backs.contains(&(i + usize::from(f.recv != Recv::None)));
        let dps: Vec<String> = f
            .params
            .iter()
            .enumerate()
            .map(|(i, (n, t))| format!("{n}: {}{}", if inout(i) { "inout " } else { "" }, self.dovy(t, package)))
            .collect();
        let mut ret_text = self.dovy(&f.ret, package);
        if f.ret == Ty::This {
            ret_text = self.this.clone().or_else(|| owner.map(|k| self.kinds[k].name.clone())).unwrap_or_default();
        }
        let _ = writeln!(
            d,
            "{}pub {}{}fun {}{}({}): {ret_text} = unsafe {{",
            if f.replaces { "override " } else { "" },
            if owner.is_some() && f.recv == Recv::None { "static " } else { "" },
            if f.is_unsafe { "unsafe " } else { "" },
            f.name,
            if f.types.is_empty() { String::new() } else { format!("<{}>", (0..f.types.len()).map(doc_name).collect::<Vec<_>>().join(", ")) },
            dps.join(", ")
        );
        let d0 = d.replace("override pub ", "override ");
        d = d0;
        let mut body = String::new();
        let whole = leaf.as_ref().is_some_and(|l| l.guard.is_empty());
        if let Some(l) = &leaf {
            body.push_str(&l.dovy());
            let foreign = &mut self.out.entry(package.to_string()).or_default().foreign;
            let _ = writeln!(foreign, "@Foreign\nunsafe fun {}({}){}", l.sym, l.params, l.ret);
        }
        if whole {
            for l in body.lines() {
                let _ = writeln!(d, "    {l}");
            }
            d.push_str("}\n");
            let mut out = String::from("\n");
            for l in d.lines() {
                out.push_str(if l.is_empty() { "" } else { ind });
                out.push_str(l);
                out.push('\n');
            }
            return out;
        }
        let calls = puts.contains("rsCalls.");
        body.push_str("let rsSlots = rustbridge.slots(6)\n");
        if calls {
            body.push_str("let rsCalls = rustbridge.Calls()\n");
        }
        if words {
            body.push_str("let rsWords = rustbridge.Writer()\n");
            body.push_str(&puts);
        }
        body.push_str(&before);
        fparams.push("rsW: Ptr<i64>?, rsN: Int".into());
        cargs.push(if words { "rsWords.at, rsWords.count".into() } else { "null, 0".into() });
        if own_thread {
            fparams.push("rsId: Int".into());
            cargs.push("rsId".into());
        }
        fparams.push("ret: Ptr<i64>".into());
        cargs.push("rsSlots".into());
        let call = format!("{sym}({})", cargs.join(", "));
        if own_thread {
            let _ = writeln!(body, "let rsWait = rustbridge.Wait()\nlet rsId = rsWait.id\n_ = {call}\nlet rsStatus = rsWait.status()");
        } else if calls {
            let _ = writeln!(body, "let rsStatus = rsCalls.run({{ {call} }})");
        } else {
            let _ = writeln!(body, "let rsStatus = {call}");
        }
        if words {
            body.push_str("rsWords.free()\n");
        }
        body.push_str(&after);
        body.push_str("rustbridge.check(rsStatus, rsSlots)\n");
        let read_backs: String = backs
            .iter()
            .map(|i| format!("{} = {}\n", all[*i].0, self.dovy_take("rsR", &all[*i].1, package, 0)))
            .collect();
        if let Ty::Result(_, e) = &f.ret {
            let _ = writeln!(body, "if rsStatus == 1 {{");
            let _ = writeln!(body, "    let rsText = rustbridge.takeString(rsSlots, 0)\n    let rsType = rustbridge.takeString(rsSlots, 2)");
            let _ = writeln!(body, "    let rsR = rustbridge.Reader(rsSlots, 4)\n    let rsError = {}", indented(&self.dovy_take("rsR", e, package, 0), "    "));
            for l in read_backs.lines() {
                let _ = writeln!(body, "    {l}");
            }
            let _ = writeln!(body, "    rsR.free()\n    rustbridge.freeSlots(rsSlots)\n    return Err(rustbridge.RustError(rsText, rsType, rsError))\n}}");
        }
        if plain {
            let _ = writeln!(body, "{}", take_slots("rsValue", ok_ty, 0));
        } else {
            let _ = writeln!(body, "let rsR = rustbridge.Reader(rsSlots, 0)\nlet rsValue = {}\n{read_backs}rsR.free()", self.dovy_take("rsR", ok_ty, package, 0));
        }
        body.push_str("rustbridge.freeSlots(rsSlots)\n");
        body.push_str(match &f.ret {
            Ty::Result(..) => "Ok(rsValue)\n",
            Ty::This => {
                ret_text.insert_str(0, "if rsValue == 0 { self } else { ");
                ret_text.push_str("(rsValue) }\n");
                &ret_text
            }
            _ => "rsValue\n",
        });
        for l in body.lines() {
            let _ = writeln!(d, "    {l}");
        }
        d.push_str("}\n");
        let foreign = &mut self.out.entry(package.to_string()).or_default().foreign;
        let _ = writeln!(foreign, "@Foreign\nunsafe fun {sym}({}): i32", fparams.join(", "));
        let mut out = String::from("\n");
        for l in d.lines() {
            out.push_str(if l.is_empty() { "" } else { ind });
            out.push_str(l);
            out.push('\n');
        }
        out
    }

    /// The leaf of the function `f` of plain values: a second bridge
    /// function that takes and gives them as they are, without a status. It
    /// is what Dovy calls when Rust's compiler left nothing in it that could
    /// fail or run long ([`leaves`]).
    fn leaf(&mut self, f: &Func, sym: &str) -> Option<Leaf> {
        if f.is_async || f.is_unsafe || !f.types.is_empty() || f.recv != Recv::None {
            return None;
        }
        let sym = sym.replacen("dovyrs_", "dovyrs_leaf_", 1);
        let (mut rust, mut takes, mut names) = (Vec::new(), String::new(), Vec::new());
        let (mut params, mut args, mut guard) = (Vec::new(), Vec::new(), Vec::new());
        for (i, (n, t)) in f.params.iter().enumerate() {
            let v = format!("a{i}");
            let (r, p, a) = match t {
                Ty::Num { rust, dovy } => (format!("{v}: {rust}"), format!("{n}: {dovy}"), n.clone()),
                Ty::Size { rust } => {
                    let _ = writeln!(takes, "    let {v} = {v} as {rust};");
                    if rust == "usize" {
                        guard.push(format!("{n} >= 0"));
                    }
                    (format!("{v}: i64"), format!("{n}: Int"), n.clone())
                }
                Ty::Bool => {
                    let _ = writeln!(takes, "    let {v} = {v} != 0;");
                    (format!("{v}: u8"), format!("{n}: u8"), format!("if {n} {{ u8(1) }} else {{ u8(0) }}"))
                }
                Ty::Char => {
                    let _ = writeln!(takes, "    let {v} = char::from_u32({v}).unwrap_or('\\u{{fffd}}');");
                    (format!("{v}: u32"), format!("{n}: u32"), format!("u32(Int({n}))"))
                }
                Ty::Str => {
                    let _ = writeln!(takes, "    let {v} = unsafe {{ dovy_str({v}_p, {v}_n) }};");
                    (
                        format!("{v}_p: *const u8, {v}_n: i64"),
                        format!("{n}P: c.Str, {n}N: Int"),
                        format!("{n}.toC(), {n}.byteCount"),
                    )
                }
                _ => return None,
            };
            rust.push(r);
            params.push(p);
            args.push(a);
            names.push(v);
        }
        let (rust_ret, how, ret, give) = match &f.ret {
            Ty::Unit => ("", "", "", "()"),
            Ty::Num { rust, dovy } => (rust.as_str(), "", dovy.as_str(), "rsLeaf"),
            Ty::Size { .. } => ("i64", " as i64", "Int", "rsLeaf"),
            Ty::Bool => ("u8", " as u8", "u8", "rsLeaf != 0"),
            Ty::Char => ("u32", " as u32", "u32", "Char(Int(rsLeaf))"),
            _ => return None,
        };
        // A size is a Dovy `Int` as it is where addresses have 64 bits.
        let _ = writeln!(
            self.rust,
            "#[cfg(target_pointer_width = \"64\")]\n#[no_mangle]\npub extern \"C\" fn {sym}({}){} {{\n{takes}    {}({}){how}\n}}\n",
            rust.join(", "),
            if rust_ret.is_empty() { String::new() } else { format!(" -> {rust_ret}") },
            f.callee,
            names.join(", ")
        );
        if !self.leaves.contains(&sym) {
            return None;
        }
        let large = matches!(&f.ret, Ty::Size { rust } if rust == "usize");
        Some(Leaf {
            sym,
            params: params.join(", "),
            args: args.join(", "),
            ret: if ret.is_empty() { String::new() } else { format!(": {ret}") },
            give: give.to_string(),
            guard: guard.join(" and "),
            large,
        })
    }

    /// A list of numbers, which Rust reads in Dovy's own memory.
    #[allow(clippy::too_many_arguments)]
    fn lent_list(
        &self,
        e: &Ty,
        v: &str,
        c: &str,
        n: &str,
        cparams: &mut Vec<String>,
        fparams: &mut Vec<String>,
        cargs: &mut Vec<String>,
        before: &mut String,
        after: &mut String,
    ) {
        let Ty::Num { rust, .. } = e else { return };
        cparams.push(format!("{v}_p: *const {rust}, {v}_n: i64"));
        fparams.push(format!("{c}P: Ptr<u8>?, {c}N: Int"));
        cargs.push(format!("{c}Data, {n}.count"));
        let _ = writeln!(before, "let {c}Data = __bufferHold({n})");
        let _ = writeln!(after, "__bufferRelease({c}Data)");
    }

    /// The members of the type `k`: its own functions, its traits', its
    /// fields, its constants.
    fn emit_kind(&mut self, k: usize) {
        if !self.kinds[k].base.is_empty() {
            if self.groups.get(&(self.kinds[k].doc, self.kinds[k].id.clone())) == Some(&Some(k)) {
                self.emit_group(k);
            }
            return;
        }
        let (d, id, package, rust, name) = {
            let x = &self.kinds[k];
            (x.doc, x.id.clone(), x.package.clone(), x.rust.clone(), x.name.clone())
        };
        let Some(it) = self.docs[d].item(&id).cloned() else { return };
        let body = self.kinds[k].ty.get("body").cloned().unwrap_or(Json::Null);
        let args = list(self.kinds[k].ty.get("args")).to_vec();
        let shape = self.kinds[k].shape.clone();
        let handle = shape == Shape::Handle;
        let mut env = self.kinds[k].env.clone();
        let me = one(
            "resolved_path",
            Json::Obj(vec![
                ("path".into(), Json::Str(it.get("name").and_then(Json::str).unwrap_or("").into())),
                ("id".into(), Json::Str(id.clone())),
                ("args".into(), one("angle_bracketed", Json::Obj(vec![("args".into(), Json::Arr(args.iter().map(|a| one("type", a.clone())).collect()))]))),
            ]),
        );
        env.insert("Self".into(), me);
        let own_life = self.kinds[k].lifetimes;
        let mut names: Vec<String> = ["handle", "close", "hash", "show", "copy"].map(String::from).to_vec();
        let mut text = String::new();
        let mut supers: Vec<String> = Vec::new();
        let mut unbound: Vec<(String, String)> = Vec::new();
        let impls = self.impls(d, &body);
        // Its own functions first: they win a name over a trait's.
        for (tname, i) in impls.iter().filter(|(n, _)| n.is_empty()).chain(impls.iter().filter(|(n, _)| !n.is_empty())) {
            if i.get("is_synthetic").or_else(|| i.get("synthetic")).is_some_and(Json::bool)
                || i.get("is_negative").or_else(|| i.get("negative")).is_some_and(Json::bool)
                || i.get("blanket_impl").is_some_and(|b| !b.is_null())
            {
                continue;
            }
            let Some(env) = self.impl_env(d, i, &env, &args) else { continue };
            let tr = i.get("trait").filter(|t| !t.is_null());
            let trait_id = tr.and_then(|t| t.get("id")).map(Json::id).unwrap_or_default();
            let local = self.docs[d].item(&trait_id).is_some();
            if tr.is_some() && !local {
                self.std_trait(k, d, tname, i, &env, &mut names, &mut text, &mut supers);
                continue;
            }
            let mut items: Vec<Json> = list(i.get("items")).iter().filter_map(|m| self.docs[d].item(&m.id())).cloned().collect();
            let mut prefix = rust.clone();
            let mut generic_trait = false;
            if local {
                // The methods the trait gives by itself, too.
                let t = self.docs[d].item(&trait_id).cloned().unwrap_or(Json::Null);
                for m in list(t.get("inner").and_then(|i| i.get("trait")).and_then(|t| t.get("items"))) {
                    let Some(m) = self.docs[d].item(&m.id()) else { continue };
                    if !items.iter().any(|x| x.get("name").and_then(Json::str) == m.get("name").and_then(Json::str)) {
                        items.push(m.clone());
                    }
                }
                let Some(path) = self.docs[d].public.get(&trait_id).cloned() else { continue };
                generic_trait = tr.is_some_and(|t| !type_args(t).is_empty() || lifetime_args(t));
                prefix = format!("<{} as ::{path}{}>", rust.replacen("::<", "<", 1), if generic_trait { "<_>" } else { "" });
            }
            let implements = local && !generic_trait;
            for m in &items {
                let mname = m.get("name").and_then(Json::str).unwrap_or("").to_string();
                if !local && m.get("visibility").and_then(Json::str) != Some("public") {
                    continue;
                }
                let shown = format!("{name}.{mname}");
                match m.get("inner").and_then(Json::variant) {
                    Some(("function", _)) => {
                        let dn = dovy_name(&mname);
                        if local && names.contains(&dn) {
                            continue;
                        }
                        match self.function(d, &mname, m, &env, format!("{prefix}::{mname}"), own_life) {
                            Ok(mut f) => {
                                if !handle && f.recv == Recv::Mut {
                                    unbound.push((shown, "a method that changes a value".into()));
                                    continue;
                                }
                                if names.contains(&f.name) {
                                    f.name.push('_');
                                }
                                names.push(f.name.clone());
                                text.push_str(&self.emit(&f, Some(k), &package));
                            }
                            Err(why) if why.starts_with("a generic function:") && !names.contains(&dn) => {
                                match self.template(d, &mname, m, &env, &format!("{prefix}::{mname}"), own_life, Some(k), &package) {
                                    Ok(t) => {
                                        names.push(dn);
                                        text.push_str(&t);
                                    }
                                    Err(_) => unbound.push((shown, why)),
                                }
                            }
                            Err(why) => unbound.push((shown, why)),
                        }
                    }
                    Some(("assoc_const" | "constant", c)) if !names.contains(&dovy_name(&mname)) => {
                        let t = subst(c.get("type").unwrap_or(&Json::Null), &env);
                        match self.constant(d, &dovy_name(&mname), &t, &format!("{prefix}::{mname}"), m, Some(k), &package) {
                            Ok(t) => {
                                names.push(dovy_name(&mname));
                                text.push_str(&t);
                            }
                            Err(why) => unbound.push((shown, why)),
                        }
                    }
                    _ => {}
                }
            }
            let known = if implements { self.trait_of(d, &trait_id) } else { None };
            if let Some(t) = known.filter(|t| self.traits[*t].closed.is_none()) {
                let all = self.traits[t].methods.iter().filter(|m| !m.provided).all(|m| names.contains(&dovy_name(&m.name)));
                let shown = self.seen(&self.traits[t].package, &self.traits[t].name, &package);
                if all && !supers.contains(&shown) {
                    supers.push(shown);
                }
            }
        }
        if handle {
            text.push_str(&self.fields(k, d, &body, &env, &mut names, &mut unbound));
        }

        // The type itself.
        let docs = it.get("docs").and_then(Json::str).map(str::to_string);
        let mut out = String::new();
        doc_comment(docs.as_deref(), "", &mut out);
        let list_of = |supers: &[String]| if supers.is_empty() { String::new() } else { format!(" : {}", supers.join(", ")) };
        match &shape {
            Shape::Handle => {
                let x = &self.kinds[k];
                let base = if x.shared {
                    "rustbridge.RustValue(handle)"
                } else if x.send {
                    "rustbridge.LocalRustValue(handle)"
                } else {
                    "rustbridge.PinnedRustValue(handle)"
                };
                supers.insert(0, base.into());
                let _ = writeln!(out, "pub {}class {name}(handle: Int){} {{", if x.shared { "shared " } else { "" }, list_of(&supers));
                out.push_str(text.strip_prefix('\n').unwrap_or(&text));
                out.push_str("}\n\n");
            }
            Shape::Struct(fs) => {
                let ps: Vec<String> = fs.iter().map(|(n, t)| format!("{}: {}", dovy_name(n), self.dovy(t, &package))).collect();
                let _ = write!(out, "pub value {name}({}){}", ps.join(", "), list_of(&supers));
                self.value_body(&text, &mut out);
                let _ = writeln!(out, "pub fun rsPut{name}(w: rustbridge.Writer, v: {name}) {{");
                for (n, t) in fs {
                    let _ = writeln!(out, "    {}", indented(&self.dovy_put("w", &format!("v.{}", dovy_name(n)), t, &package, 0), "    "));
                }
                let _ = writeln!(out, "}}\n\npub fun rsTake{name}(r: rustbridge.Reader): {name} {{");
                for (i, (_, t)) in fs.iter().enumerate() {
                    let _ = writeln!(out, "    let f{i} = {}", self.dovy_take("r", t, &package, 0));
                }
                let _ = writeln!(out, "    return {name}({})\n}}\n", (0..fs.len()).map(|i| format!("f{i}")).collect::<Vec<_>>().join(", "));
                let puts: String = fs.iter().map(|(n, t)| self.put(&format!("(&v.{n})"), t, true)).collect::<Vec<_>>().join(" ");
                let takes: Vec<String> = fs.iter().map(|(n, t)| format!("{n}: {}", self.take(t))).collect();
                let ty = rust.replacen("::<", "<", 1);
                let _ = writeln!(self.helpers, "fn put_v{k}(w: &mut DovyOut, v: &{ty}) {{ {puts} }}\nfn take_v{k}(r: &mut DovyIn) -> {ty} {{ {rust} {{ {} }} }}\n", takes.join(", "));
            }
            Shape::Enum(vs) => self.enum_body(k, &name, &rust, vs, &text, &list_of(&supers), &package, &mut out),
        }
        let p = self.out.entry(package).or_default();
        p.types.push_str(&out);
        p.unbound.extend(unbound);
    }

    fn value_body(&self, text: &str, out: &mut String) {
        if text.is_empty() {
            out.push_str("\n\n");
        } else {
            let _ = write!(out, " {{\n{}}}\n\n", text.strip_prefix('\n').unwrap_or(text));
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn enum_body(&mut self, k: usize, name: &str, rust: &str, vs: &[(String, VariantFields)], text: &str, supers: &str, package: &str, out: &mut String) {
        let _ = writeln!(out, "pub enum {name}{supers} {{");
        let (mut puts, mut takes, mut rputs, mut rtakes) = (String::new(), String::new(), String::new(), String::new());
        for (i, (v, fields)) in vs.iter().enumerate() {
            let (fs, named): (Vec<(String, Ty)>, bool) = match fields {
                VariantFields::None => (Vec::new(), true),
                VariantFields::Tuple(ts) => {
                    let one = ts.len() == 1;
                    (ts.iter().enumerate().map(|(j, t)| (if one { "item".into() } else { format!("item{j}") }, t.clone())).collect(), false)
                }
                VariantFields::Named(fs) => (fs.clone(), true),
            };
            let dv = dovy_name(v);
            if fs.is_empty() {
                let _ = writeln!(out, "    {dv}");
            } else {
                let ps: Vec<String> = fs.iter().map(|(n, t)| format!("{}: {}", dovy_name(n), self.dovy(t, package))).collect();
                let _ = writeln!(out, "    {dv}({})", ps.join(", "));
            }
            let xs: Vec<String> = (0..fs.len()).map(|j| format!("x{j}")).collect();
            let pat = if fs.is_empty() { format!("{name}.{dv}") } else { format!("{name}.{dv}({})", xs.join(", ")) };
            let _ = writeln!(puts, "        {pat} -> {{\n            w.int({i})");
            let _ = writeln!(takes, "        {i} -> {{");
            for (x, (_, t)) in xs.iter().zip(&fs) {
                let _ = writeln!(puts, "            {}", indented(&self.dovy_put("w", x, t, package, 0), "            "));
                let _ = writeln!(takes, "            let {x} = {}", self.dovy_take("r", t, package, 0));
            }
            puts.push_str("        }\n");
            let _ = writeln!(takes, "            return {pat}\n        }}");
            let rput: Vec<String> = xs.iter().zip(&fs).map(|(x, (_, t))| self.put(x, t, true)).collect();
            let (rpat, rmake) = if !named {
                (format!("({})", xs.join(", ")), format!("({})", fs.iter().map(|(_, t)| self.take(t)).collect::<Vec<_>>().join(", ")))
            } else if matches!(fields, VariantFields::Named(_)) {
                (
                    format!(" {{ {} }}", fs.iter().zip(&xs).map(|((n, _), x)| format!("{n}: {x}")).collect::<Vec<_>>().join(", ")),
                    format!(" {{ {} }}", fs.iter().map(|(n, t)| format!("{n}: {}", self.take(t))).collect::<Vec<_>>().join(", ")),
                )
            } else {
                (String::new(), String::new())
            };
            let _ = write!(rputs, "{rust}::{v}{rpat} => {{ w.int({i}); {} }} ", rput.join(" "));
            let _ = write!(rtakes, "{i} => {rust}::{v}{rmake}, ");
        }
        if !text.is_empty() {
            out.push_str(text);
        }
        out.push_str("}\n\n");
        let _ = writeln!(out, "pub fun rsPut{name}(w: rustbridge.Writer, v: {name}) {{\n    match v {{\n{puts}    }}\n}}\n");
        let _ = writeln!(out, "pub fun rsTake{name}(r: rustbridge.Reader): {name} {{\n    match r.int() {{\n{takes}        n -> fail(\"no variant $n of {name}\")\n    }}\n}}\n");
        let ty = rust.replacen("::<", "<", 1);
        let _ = writeln!(
            self.helpers,
            "fn put_v{k}(w: &mut DovyOut, v: &{ty}) {{ match v {{ {rputs}}} }}\nfn take_v{k}(r: &mut DovyIn) -> {ty} {{ match r.int() {{ {rtakes}n => panic!(\"no variant {{n}}\") }} }}\n"
        );
    }

    /// The type parameters of an impl, from the type it is for; nothing
    /// when the impl is for other arguments than these.
    fn impl_env(&self, d: usize, i: &Json, outer: &BTreeMap<String, Json>, args: &[Json]) -> Option<BTreeMap<String, Json>> {
        let mut env = BTreeMap::new();
        env.insert("Self".to_string(), outer.get("Self")?.clone());
        let for_args: Vec<Json> = match i.get("for").and_then(Json::variant) {
            Some(("resolved_path", rp)) => type_args(rp).into_iter().cloned().collect(),
            _ => return None,
        };
        for (f, a) in for_args.iter().zip(args) {
            match f.variant() {
                Some(("generic", g)) => {
                    env.insert(g.str()?.to_string(), a.clone());
                }
                _ if show(f) == show(a) => {}
                _ => return None,
            }
        }
        for m in list(i.get("items")).iter().filter_map(|m| self.docs[d].item(&m.id())) {
            if let Some(t) = m.get("inner").and_then(|i| i.get("assoc_type")).and_then(|a| a.get("type").or_else(|| a.get("default"))) {
                env.insert(format!("Self::{}", m.get("name").and_then(Json::str)?), subst(t, &env));
            }
        }
        Some(env)
    }

    /// The function a trait of the standard library gives a type in Dovy.
    fn std_func(&mut self, k: usize, d: usize, name: &str, i: &Json, env: &BTreeMap<String, Json>) -> Option<Func> {
        let handle = self.kinds[k].shape == Shape::Handle;
        let me = if handle { Ty::Handle(k) } else { Ty::Value(k) };
        let func = |name: &str, callee: String, recv: Recv, params: Vec<(String, Ty)>, ret: Ty, docs: &str, replaces: bool| {
            Some(Func {
                types: Vec::new(),
                name: name.into(),
                docs: Some(docs.into()),
                callee,
                recv,
                params,
                ret,
                is_unsafe: false,
                is_async: false,
                named_lifetimes: false,
                from_receiver: recv != Recv::None,
                replaces,
            })
        };
        let first_arg = i.get("trait").map(type_args).and_then(|a| a.first().map(|x| subst(x, env)));
        let same = first_arg.as_ref().is_none_or(|a| show(a) == show(&env["Self"]) || show(a) == "Self");
        let other = || vec![("other".to_string(), Ty::Ref(Box::new(me.clone()), false))];
        match name {
            "Display" => func("show", "(|v: &_| std::string::ToString::to_string(v))".into(), Recv::Ref, vec![], Ty::Owned, "", handle),
            "Clone" if handle => func("clone", "Clone::clone".into(), Recv::Ref, vec![], me, "A copy of the Rust value (`Clone`).", false),
            "PartialEq" if handle && same => {
                func("eq", "PartialEq::eq".into(), Recv::Ref, other(), Ty::Bool, "Whether Rust finds the two equal (`PartialEq`).", false)
            }
            "Ord" if handle => {
                let callee = "(|a: &_, b: &_| Ord::cmp(a, b) as i8 as i64)".to_string();
                let int = Ty::Num { rust: "i64".into(), dovy: "Int".into() };
                func("compare", callee, Recv::Ref, other(), int, "", true)
            }
            "Default" => {
                let ty = self.kinds[k].rust.clone();
                func("default", format!("{ty}::default"), Recv::None, vec![], me, "The default value (`Default`).", false)
            }
            "FromStr" => {
                let err = env.get("Self::Err").cloned().unwrap_or(Json::Null);
                let err = match self.ty(d, &err) {
                    Ok(t) if !t.refs() => t,
                    _ => Ty::Unit,
                };
                let ty = self.kinds[k].rust.replacen("::<", "<", 1);
                let ret = Ty::Result(Box::new(me), Box::new(err));
                func("from_str", format!("<{ty} as std::str::FromStr>::from_str"), Recv::None, vec![("s".into(), Ty::Str)], ret, "Reads it from text (`FromStr`).", false)
            }
            "Iterator" if handle => {
                let Some(Ok(t)) = env.get("Self::Item").cloned().map(|t| self.ty(d, &t)) else { return None };
                if matches!(t, Ty::Option(_) | Ty::Result(..) | Ty::Unit) {
                    return None;
                }
                func("next", "Iterator::next".into(), Recv::Mut, vec![], Ty::Option(Box::new(t)), "The next element, or `null` at the end.", false)
            }
            _ => None,
        }
    }

    /// What a trait of the standard library gives a type in Dovy.
    #[allow(clippy::too_many_arguments)]
    fn std_trait(&mut self, k: usize, d: usize, name: &str, i: &Json, env: &BTreeMap<String, Json>, names: &mut Vec<String>, text: &mut String, supers: &mut Vec<String>) {
        let package = self.kinds[k].package.clone();
        let Some(f) = self.std_func(k, d, name, i, env) else { return };
        if name == "Ord" {
            supers.push("Ord".into());
        }
        if f.name != "show" && names.contains(&f.name) {
            return;
        }
        names.push(f.name.clone());
        text.push_str(&self.emit(&f, Some(k), &package));
        if let ("Iterator", Ty::Option(t)) = (name, &f.ret) {
            text.push_str(&self.iterates(t, &package, supers));
        }
    }

    /// What makes a class with a `next` of Rust's an iterator of `t`.
    fn iterates(&self, t: &Ty, package: &str, supers: &mut Vec<String>) -> String {
        let shown = self.dovy(t, package);
        supers.push(format!("Iterator<{shown}>"));
        supers.push(format!("Iterable<{shown}>"));
        format!("\n    pub fun iterator(): any Iterator<{shown}> = self\n")
    }

    /// What `Self` and the parameters of the type `k` are.
    fn self_env(&self, k: usize) -> BTreeMap<String, Json> {
        let k = &self.kinds[k];
        let args: Vec<Json> = list(k.ty.get("args")).iter().map(|a| one("type", a.clone())).collect();
        let me = one(
            "resolved_path",
            Json::Obj(vec![
                ("path".into(), Json::Str(last(k.rust.split("::<").next().unwrap_or("")).into())),
                ("id".into(), Json::Str(k.id.clone())),
                ("args".into(), one("angle_bracketed", Json::Obj(vec![("args".into(), Json::Arr(args))]))),
            ]),
        );
        let mut env = k.env.clone();
        env.insert("Self".into(), me);
        env
    }

    /// The type parameters of the impl `i` for the type `k`.
    fn env_in(&self, d: usize, i: &Json, k: usize) -> Result<BTreeMap<String, Json>, String> {
        let args = list(self.kinds[k].ty.get("args")).to_vec();
        self.impl_env(d, i, &self.self_env(k), &args).ok_or_else(|| {
            let only = i.get("for").map(show).unwrap_or_default();
            format!("the crate gives it to `{only}` only")
        })
    }

    /// The kind an impl is for: the generic class, or some of its instances
    /// (`impl Stack<f64>`).
    fn impl_for(&mut self, d: usize, i: &Json, open: usize) -> Option<usize> {
        if self.env_in(d, i, open).is_ok() {
            return Some(open);
        }
        let own = list(self.kinds[open].ty.get("args")).to_vec();
        let of = type_args(i.get("for")?.get("resolved_path")?);
        let args: Vec<Json> = of.into_iter().zip(&own).map(|(f, o)| if f.get("generic").is_some() { o.clone() } else { f.clone() }).collect();
        let id = self.kinds[open].id.clone();
        self.member(d, &id, &args, open).ok().flatten()
    }

    /// A generic type as a generic Dovy class: each member is a template,
    /// whose first type parameters are the class's.
    fn emit_group(&mut self, open: usize) {
        let (d, id, package, base, name, body, shared, send) = {
            let k = &self.kinds[open];
            (k.doc, k.id.clone(), k.package.clone(), k.base.clone(), k.name.clone(), k.ty.get("body").cloned().unwrap_or(Json::Null), k.shared, k.send)
        };
        let Some(it) = self.docs[d].item(&id).cloned() else { return };
        let mut names: Vec<String> = ["handle", "close", "hash", "show", "copy"].map(String::from).to_vec();
        let mut text = String::new();
        let mut supers: Vec<String> = Vec::new();
        let mut unbound: Vec<(String, String)> = Vec::new();
        let impls = self.impls(d, &body);
        for (tname, i) in impls.iter().filter(|(n, _)| n.is_empty()).chain(impls.iter().filter(|(n, _)| !n.is_empty())) {
            if i.get("is_synthetic").or_else(|| i.get("synthetic")).is_some_and(Json::bool)
                || i.get("is_negative").or_else(|| i.get("negative")).is_some_and(Json::bool)
                || i.get("blanket_impl").is_some_and(|b| !b.is_null())
            {
                continue;
            }
            let Some(of) = self.impl_for(d, i, open) else { continue };
            // Implemented for every type: the class has the trait. Else
            // its functions alone, which say which types they are not for.
            let always = of == open && !has_bounds(i.get("generics").unwrap_or(&Json::Null));
            let tr = i.get("trait").filter(|t| !t.is_null());
            let trait_id = tr.and_then(|t| t.get("id")).map(Json::id).unwrap_or_default();
            let local = self.docs[d].item(&trait_id).is_some();
            if tr.is_some() && !local {
                let Ok(env) = self.env_in(d, i, of) else { continue };
                let Some(f) = self.std_func(of, d, tname, i, &env) else { continue };
                // An order for some types only is not one of the class.
                if tname == "Ord" || (f.name != "show" && names.contains(&f.name)) {
                    continue;
                }
                let how = if tname == "Display" { How::Override } else { How::Shown };
                let made = self.template_of(d, &f.name, Some(of), &package, &[], how, &mut |g, k, _, _| {
                    let k = k.unwrap_or(of);
                    let env = g.env_in(d, i, k)?;
                    g.std_func(k, d, tname, i, &env).ok_or_else(|| "a type that does not cross".into())
                });
                if let Ok(made) = made {
                    names.push(f.name.clone());
                    text.push_str(&made);
                    if let ("Iterator", Ty::Option(t), true) = (tname.as_str(), &f.ret, always) {
                        text.push_str(&self.iterates(t, &package, &mut supers));
                    }
                }
                continue;
            }
            let mut items: Vec<Json> = list(i.get("items")).iter().filter_map(|m| self.docs[d].item(&m.id())).cloned().collect();
            let mut through = None;
            if local {
                let t = self.docs[d].item(&trait_id).cloned().unwrap_or(Json::Null);
                for m in list(t.get("inner").and_then(|i| i.get("trait")).and_then(|t| t.get("items"))) {
                    let Some(m) = self.docs[d].item(&m.id()) else { continue };
                    if !items.iter().any(|x| x.get("name").and_then(Json::str) == m.get("name").and_then(Json::str)) {
                        items.push(m.clone());
                    }
                }
                let Some(path) = self.docs[d].public.get(&trait_id).cloned() else { continue };
                let generic = tr.is_some_and(|t| !type_args(t).is_empty() || lifetime_args(t));
                through = Some((path, generic));
            }
            for m in &items {
                let mname = m.get("name").and_then(Json::str).unwrap_or("").to_string();
                let mut dn = dovy_name(&mname);
                if (!local && m.get("visibility").and_then(Json::str) != Some("public")) || (local && names.contains(&dn)) {
                    continue;
                }
                match m.get("inner").and_then(Json::variant) {
                    Some(("function", _)) => {
                        if names.contains(&dn) {
                            dn.push('_');
                        }
                        let made = self.template_of(d, &dn, Some(of), &package, &declared(m), How::Shown, &mut |g, k, extra, turbofish| {
                            let k = k.unwrap_or(of);
                            let mut env = g.env_in(d, i, k)?;
                            env.extend(extra.clone());
                            let rust = g.kinds[k].rust.clone();
                            let callee = match &through {
                                Some((path, generic)) => {
                                    format!("<{} as ::{path}{}>::{mname}{turbofish}", rust.replacen("::<", "<", 1), if *generic { "<_>" } else { "" })
                                }
                                None => format!("{rust}::{mname}{turbofish}"),
                            };
                            g.function(d, &mname, m, &env, callee, false)
                        });
                        match made {
                            Ok(t) => {
                                names.push(dn);
                                text.push_str(&t);
                            }
                            Err(why) => unbound.push((format!("{base}.{mname}"), why)),
                        }
                    }
                    Some(("assoc_const" | "constant", _)) => unbound.push((format!("{base}.{mname}"), "a constant of a generic type".into())),
                    _ => {}
                }
            }
            let whole = matches!(through, Some((_, false))) && always;
            let known = if whole { self.trait_of(d, &trait_id) } else { None };
            let has_all = |t: &usize| {
                let t = &self.traits[*t];
                t.closed.is_none() && t.methods.iter().filter(|m| !m.provided).all(|m| names.contains(&dovy_name(&m.name)))
            };
            if let Some(t) = known.filter(has_all) {
                let shown = self.seen(&self.traits[t].package, &self.traits[t].name, &package);
                if !supers.contains(&shown) {
                    supers.push(shown);
                }
            }
        }
        // The public fields, read and written through functions of its own.
        for f in list(body.get("kind").and_then(|k| k.get("plain")).and_then(|p| p.get("fields"))) {
            let Some(f) = self.docs[d].item(&f.id()).cloned() else { continue };
            if f.get("visibility").and_then(Json::str) != Some("public") {
                continue;
            }
            let field = f.get("name").and_then(Json::str).unwrap_or("").to_string();
            let mut dn = dovy_name(&field);
            if names.contains(&dn) {
                dn.push('_');
            }
            let of = f.get("inner").and_then(|i| i.get("struct_field")).cloned().unwrap_or(Json::Null);
            let member = |g: &mut Gen, set: bool| {
                let name = format!("{}_{field}", if set { "rsSet" } else { "rsGet" });
                g.template_of(d, &name, Some(open), &package, &[], How::Hidden, &mut |g, k, _, _| {
                    let k = k.unwrap_or(open);
                    let rust = g.kinds[k].rust.replacen("::<", "<", 1);
                    let t = subst(&of, &g.kinds[k].env);
                    let t = match g.ty(d, &t)? {
                        t if t.refs() || matches!(t, Ty::Fun { .. } | Ty::Dyn(..) | Ty::Any(_)) || (set && t.held()) => {
                            return Err(format!("the Rust type `{}`", show(&of)));
                        }
                        t => t,
                    };
                    let (callee, recv, params, ret) = if set {
                        (format!("(|v: &mut {rust}, x| v.{field} = x)"), Recv::Mut, vec![("x".to_string(), t)], Ty::Unit)
                    } else {
                        (format!("(|v: &{rust}| dovy_ref(&v.{field}))"), Recv::Ref, vec![], Ty::Ref(Box::new(t), false))
                    };
                    Ok(Func {
                        types: Vec::new(),
                        name: name.clone(),
                        docs: None,
                        callee,
                        recv,
                        params,
                        ret,
                        is_unsafe: false,
                        is_async: false,
                        named_lifetimes: false,
                        from_receiver: true,
                        replaces: false,
                    })
                })
            };
            let get = member(self, false);
            let set = member(self, true);
            match get {
                Ok(t) => {
                    names.push(dn.clone());
                    let shown = self.ty(d, &subst(&of, &self.kinds[open].env.clone())).map(|t| self.dovy(&t, &package)).unwrap_or_default();
                    text.push_str(&t);
                    doc_comment(f.get("docs").and_then(Json::str), "    ", &mut text);
                    let _ = writeln!(text, "    pub get {dn}: {shown} = rsGet_{field}()\n");
                    if let Ok(t) = set {
                        text.push_str(&t);
                        let _ = writeln!(text, "    pub set {dn}(x) {{\n        rsSet_{field}(x)\n    }}\n");
                    }
                }
                Err(why) => unbound.push((format!("{base}.{field}"), why)),
            }
        }
        supers.insert(
            0,
            match (shared, send) {
                (true, _) => "rustbridge.RustValue(handle)",
                (_, true) => "rustbridge.LocalRustValue(handle)",
                _ => "rustbridge.PinnedRustValue(handle)",
            }
            .into(),
        );
        let mut out = String::new();
        doc_comment(it.get("docs").and_then(Json::str), "", &mut out);
        let _ = writeln!(out, "pub {}class {name}(handle: Int) : {} {{", if shared { "shared " } else { "" }, supers.join(", "));
        out.push_str(text.strip_prefix('\n').unwrap_or(&text).trim_end_matches('\n'));
        out.push_str("\n}\n\n");
        let p = self.out.entry(package).or_default();
        p.types.push_str(&out);
        p.unbound.extend(unbound);
    }

    /// The public fields of a type Rust holds, read and written through it.
    fn fields(&mut self, k: usize, d: usize, body: &Json, env: &BTreeMap<String, Json>, names: &mut Vec<String>, unbound: &mut Vec<(String, String)>) -> String {
        let package = self.kinds[k].package.clone();
        let rust = self.kinds[k].rust.replacen("::<", "<", 1);
        let mut out = String::new();
        let ids = list(body.get("kind").and_then(|k| k.get("plain")).and_then(|p| p.get("fields"))).to_vec();
        for f in ids {
            let Some(f) = self.docs[d].item(&f.id()).cloned() else { continue };
            if f.get("visibility").and_then(Json::str) != Some("public") {
                continue;
            }
            let field = f.get("name").and_then(Json::str).unwrap_or("").to_string();
            let mut name = dovy_name(&field);
            if names.contains(&name) {
                name.push('_');
            }
            let t = subst(f.get("inner").and_then(|i| i.get("struct_field")).unwrap_or(&Json::Null), env);
            let t = match self.ty(d, &t) {
                Ok(t) if !t.refs() && !matches!(t, Ty::Fun { .. } | Ty::Dyn(..) | Ty::Any(_)) => t,
                Ok(_) => {
                    unbound.push((format!("{}.{field}", self.kinds[k].name), format!("the Rust type `{}`", show(&t))));
                    continue;
                }
                Err(why) => {
                    unbound.push((format!("{}.{field}", self.kinds[k].name), why));
                    continue;
                }
            };
            names.push(name.clone());
            let shown = self.dovy(&t, &package);
            let func = |name: String, callee: String, recv: Recv, params: Vec<(String, Ty)>, ret: Ty| Func { types: Vec::new(),
                name,
                docs: None,
                callee,
                recv,
                params,
                ret,
                is_unsafe: false,
                is_async: false,
                named_lifetimes: false,
                from_receiver: true,
                replaces: false,
            };
            // `&mut` of a handle's field would keep the owner busy: views.
            // The lifetime can only be left out of a type written whole.
            let life = if self.kinds[k].lifetimes && !rust.ends_with('>') { "<'_>" } else { "" };
            let get = func(format!("rsGet_{field}"), format!("(|v: &{rust}{life}| dovy_ref(&v.{field}))"), Recv::Ref, vec![], Ty::Ref(Box::new(t.clone()), false));
            out.push_str(&private(&self.emit(&get, Some(k), &package)));
            out.push('\n');
            doc_comment(f.get("docs").and_then(Json::str), "    ", &mut out);
            let _ = writeln!(out, "    pub get {name}: {shown} = rsGet_{field}()");
            if !t.held() {
                let set = func(format!("rsSet_{field}"), format!("(|v: &mut {rust}{life}, x| v.{field} = x)"), Recv::Mut, vec![("x".into(), t)], Ty::Unit);
                out.push_str(&private(&self.emit(&set, Some(k), &package)));
                let _ = writeln!(out, "\n    pub set {name}(x) {{\n        rsSet_{field}(x)\n    }}");
            }
        }
        out
    }

    /// A constant or a `static`: a Dovy `const` when it is a number or a
    /// `bool` written out, else a function that reads it.
    #[allow(clippy::too_many_arguments)]
    fn constant(&mut self, d: usize, name: &str, t: &Json, path: &str, it: &Json, owner: Option<usize>, package: &str) -> Result<String, String> {
        let ty = self.ty(d, t)?;
        if ty.held() && !matches!(&ty, Ty::Handle(k) if !self.kinds[*k].lifetimes) {
            return no(t);
        }
        let docs = it.get("docs").and_then(Json::str);
        let c = it.get("inner").and_then(Json::variant).map(|(_, c)| c.clone()).unwrap_or(Json::Null);
        let value = c.get("const").and_then(|c| c.get("value")).and_then(Json::str).unwrap_or("");
        let (ind, kw) = if owner.is_some() { ("    ", "static ") } else { ("", "") };
        let literal = match &ty {
            Ty::Num { rust, .. } | Ty::Size { rust } if !rust.starts_with('f') => {
                value.strip_suffix(rust.as_str()).map(|v| v.replace('_', "")).filter(|v| v.parse::<i64>().is_ok())
            }
            Ty::Bool if value == "true" || value == "false" => Some(value.to_string()),
            _ => None,
        };
        let mut out = String::new();
        if let Some(v) = literal {
            out.push('\n');
            doc_comment(docs, ind, &mut out);
            let _ = writeln!(out, "{ind}pub {kw}const {name}: {} = {v}", self.dovy(&ty, package));
            return Ok(out);
        }
        // Read through a closure: Rust's constant may not be `Copy`.
        let f = Func { types: Vec::new(),
            name: name.into(),
            docs: docs.map(str::to_string),
            callee: format!("(|| {path})"),
            recv: Recv::None,
            params: vec![],
            ret: ty,
            is_unsafe: false,
            is_async: false,
            named_lifetimes: false,
            from_receiver: false,
            replaces: false,
        };
        Ok(self.emit(&f, owner, package))
    }
}

/// Whether the type parameters of an item are bound by some trait.
fn has_bounds(generics: &Json) -> bool {
    let bound = |bounds: Option<&Json>| list(bounds).iter().any(|b| b.get("trait_bound").is_some() || b.get("trait").is_some());
    list(generics.get("params")).iter().any(|p| bound(p.get("kind").and_then(|k| k.get("type")).and_then(|t| t.get("bounds"))))
        || list(generics.get("where_predicates")).iter().any(|w| bound(w.get("bound_predicate").and_then(|p| p.get("bounds"))))
}

fn private(text: &str) -> String {
    text.replacen("    pub fun ", "    fun ", 1)
}

fn indented(text: &str, ind: &str) -> String {
    text.replace('\n', &format!("\n{ind}"))
}

/// Whether a type names a lifetime (`&'a str`, `Pages<'a>`).
fn names_lifetime(t: &Json) -> bool {
    match t {
        Json::Arr(a) => a.iter().any(names_lifetime),
        Json::Obj(o) => o.iter().any(|(k, v)| (k == "lifetime" && v.str().is_some_and(|l| l != "'_")) || names_lifetime(v)),
        _ => false,
    }
}

/// Whether a type is declared with lifetimes of its own.
fn has_lifetimes(body: &Json) -> bool {
    list(body.get("generics").and_then(|g| g.get("params"))).iter().any(|p| p.get("kind").is_some_and(|k| k.get("lifetime").is_some()))
}

/// Rust statements writing the plain result `v` at slot `i` of `ret`.
fn put_slots(v: &str, t: &Ty, i: usize) -> String {
    match t {
        Ty::Num { rust, .. } if rust.starts_with('f') => format!("ret.set_f{}({i}, {v});", &rust[1..]),
        Ty::Num { .. } | Ty::Bool | Ty::Char => format!("ret.set({i}, {v} as i64);"),
        Ty::Size { .. } => format!("ret.set({i}, dovy_int({v}));"),
        Ty::Str | Ty::Owned => format!("ret.set_string({i}, &{v});"),
        Ty::Option(inner) => {
            format!("match {v} {{ Some(x) => {{ ret.set({i}, 1); {} }} None => ret.set({i}, 0) }}", put_slots("x", inner, i + 1))
        }
        _ => format!("let () = {v};"),
    }
}

/// Dovy statements reading the plain result at slot `i` into `v`.
fn take_slots(v: &str, t: &Ty, i: usize) -> String {
    match t {
        Ty::Num { dovy, .. } if dovy == "Int" => format!("let {v}: Int = rsSlots.offset({i}).read()"),
        Ty::Num { dovy, .. } => format!("let {v}: {dovy} = rsSlots.offset({i}).cast<{dovy}>().read()"),
        Ty::Size { .. } => format!("let {v}: Int = rsSlots.offset({i}).read()"),
        Ty::Bool => format!("let {v} = rsSlots.offset({i}).read() != 0"),
        Ty::Char => format!("let {v} = Char(rsSlots.offset({i}).read())"),
        Ty::Str | Ty::Owned => format!("let {v} = rustbridge.takeString(rsSlots, {i})"),
        Ty::Option(inner) => {
            let shown = match &**inner {
                Ty::Num { dovy, .. } => dovy.as_str(),
                Ty::Size { .. } => "Int",
                Ty::Bool => "Bool",
                Ty::Char => "Char",
                _ => "String",
            };
            format!(
                "var {v}: {shown}? = null\nif rsSlots.offset({i}).read() != 0 {{\n    {}\n    {v} = {v}In\n}}",
                take_slots(&format!("{v}In"), inner, i + 1)
            )
        }
        _ => format!("let {v} = ()"),
    }
}

/// What every bridge needs: slots, strings, panics caught.
const PRELUDE: &str = r#"// Generated by the bridge generator of `import rust` (chapter 15.4).
// Do not edit: it is made again when the crates or their uses change.
#![allow(warnings, clippy::all)]

#[cfg(not(target_family = "wasm"))]
extern "C" {
    fn malloc(n: usize) -> *mut std::ffi::c_void;
    fn free(p: *mut std::ffi::c_void);
}
#[cfg(target_family = "wasm")]
use dovy_wasm::{free, malloc};

/// WebAssembly: the program and its crates share one memory, which only
/// Dovy's runtime makes larger, and its randomness.
#[cfg(target_family = "wasm")]
mod dovy_wasm {
    use std::alloc::{GlobalAlloc, Layout};
    use std::ffi::c_void;

    extern "C" {
        #[link_name = "dovy_rust_malloc"]
        pub fn malloc(n: usize) -> *mut c_void;
        #[link_name = "dovy_rust_free"]
        pub fn free(p: *mut c_void);
        #[link_name = "dovy_rust_realloc"]
        pub fn realloc(p: *mut c_void, n: usize) -> *mut c_void;
        fn dovy_rust_random(to: *mut u8, n: usize);
    }

    /// Blocks are aligned to 16 bytes; before one aligned to more stands
    /// where the block it is in begins.
    struct Shared;
    #[global_allocator]
    static SHARED: Shared = Shared;
    unsafe impl GlobalAlloc for Shared {
        unsafe fn alloc(&self, l: Layout) -> *mut u8 {
            unsafe { aligned(l.align(), l.size()) }
        }
        unsafe fn dealloc(&self, p: *mut u8, l: Layout) {
            unsafe { free(if l.align() <= 16 { p as *mut c_void } else { *(p as *mut *mut c_void).sub(1) }) }
        }
        unsafe fn realloc(&self, p: *mut u8, l: Layout, size: usize) -> *mut u8 {
            unsafe {
                if l.align() <= 16 {
                    return realloc(p as *mut c_void, size) as *mut u8;
                }
                let new = aligned(l.align(), size);
                if !new.is_null() {
                    std::ptr::copy_nonoverlapping(p, new, l.size().min(size));
                    self.dealloc(p, l);
                }
                new
            }
        }
    }
    unsafe fn aligned(align: usize, size: usize) -> *mut u8 {
        unsafe {
            if align <= 16 {
                return malloc(size) as *mut u8;
            }
            let Some(room) = size.checked_add(align + 16) else { return std::ptr::null_mut() };
            let block = malloc(room);
            if block.is_null() {
                return std::ptr::null_mut();
            }
            let at = (block as usize + 16).next_multiple_of(align) as *mut u8;
            *(at as *mut *mut c_void).sub(1) = block;
            at
        }
    }

    /// The names under which the crate `getrandom` asks for random bytes
    /// where Rust knows no system.
    #[cfg(target_os = "unknown")]
    #[no_mangle]
    unsafe extern "Rust" fn __getrandom_v03_custom(to: *mut u8, n: usize) -> Result<(), std::num::NonZeroU32> {
        unsafe { dovy_rust_random(to, n) };
        Ok(())
    }
    #[cfg(target_os = "unknown")]
    #[no_mangle]
    unsafe extern "Rust" fn __getrandom_custom(to: *mut u8, n: usize) -> u32 {
        unsafe { dovy_rust_random(to, n) };
        0
    }

    /// The allocator of the C library Rust comes with under WASI, which
    /// would take memory of its own, and the size of a page, which that
    /// library asks of a newer linker.
    #[cfg(target_os = "wasi")]
    mod c {
        use super::{aligned, c_void};
        #[no_mangle]
        extern "C" fn malloc(n: usize) -> *mut c_void {
            unsafe { super::malloc(n) }
        }
        #[no_mangle]
        extern "C" fn calloc(count: usize, size: usize) -> *mut c_void {
            let Some(n) = count.checked_mul(size) else { return std::ptr::null_mut() };
            unsafe {
                let p = super::malloc(n);
                if !p.is_null() {
                    std::ptr::write_bytes(p as *mut u8, 0, n);
                }
                p
            }
        }
        #[no_mangle]
        extern "C" fn realloc(p: *mut c_void, n: usize) -> *mut c_void {
            unsafe { super::realloc(p, n) }
        }
        #[no_mangle]
        extern "C" fn getpagesize() -> i32 {
            65536
        }
        #[no_mangle]
        extern "C" fn sysconf(what: i32) -> i32 {
            const PAGE_SIZE: i32 = 30;
            const PROCESSORS: i32 = 83;
            const ONLINE: i32 = 84;
            match what {
                PAGE_SIZE => 65536,
                PROCESSORS | ONLINE => 1,
                _ => -1,
            }
        }
        #[no_mangle]
        extern "C" fn aligned_alloc(align: usize, n: usize) -> *mut c_void {
            // `free` takes what begins a block: these are never given back
            // when they ask for more than blocks have.
            unsafe { aligned(align, n) as *mut c_void }
        }
        #[no_mangle]
        extern "C" fn posix_memalign(to: *mut *mut c_void, align: usize, n: usize) -> i32 {
            unsafe { *to = aligned_alloc(align, n) };
            if unsafe { *to }.is_null() { 48 } else { 0 }
        }
        #[no_mangle]
        extern "C" fn free(p: *mut c_void) {
            if !p.is_null() {
                unsafe { super::free(p) }
            }
        }
    }
}

#[derive(Clone, Copy)]
struct DovySlots(*mut i64);
unsafe impl Send for DovySlots {}

impl DovySlots {
    fn after(self, n: usize) -> DovySlots {
        DovySlots(unsafe { self.0.add(n) })
    }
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
            let p = malloc(s.len() + 1) as *mut u8;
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
        Err(_) => dovy_fail(format!("{v} does not fit the Rust type {}", std::any::type_name::<T>())),
    }
}

fn dovy_int<T: TryInto<i64> + Copy + std::fmt::Display>(v: T) -> i64 {
    match v.try_into() {
        Ok(v) => v,
        Err(_) => dovy_fail(format!("{v} does not fit an Int")),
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
    let _inside = dovy_enter();
    match std::panic::catch_unwind(std::panic::AssertUnwindSafe(f)) {
        Ok(status) => status,
        Err(e) => {
            // A Dovy function Rust called failed: its own message.
            if let Some(f) = e.downcast_ref::<DovyFailure>() {
                ret.set_string(0, &f.0);
                return 3;
            }
            let text = DOVY_PANIC.with(|p| p.borrow_mut().take()).unwrap_or_else(|| "a panic\u{0}".into());
            let (msg, at) = text.split_once('\u{0}').unwrap_or((&text, ""));
            ret.set_string(0, msg);
            ret.set_string(2, at);
            2
        }
    }
}

"#;

/// The objects Dovy holds, their borrows, and what crosses in words.
/// What each call enters: nothing, or the Tokio runtime of the program when
/// a crate uses Tokio, for its timers, its sockets and `tokio::spawn`.
fn enter(tokio: Option<&str>) -> String {
    let Some(t) = tokio else {
        return r#"fn dovy_enter() {}

/// Runs a future to its end. There is one thread: a future that waits, and
/// that nothing it did itself wakes, would wait for ever.
#[cfg(target_family = "wasm")]
#[allow(dead_code)]
fn dovy_wait<F: std::future::Future>(f: F) -> F::Output {
    let mut f = std::pin::pin!(f);
    let park = std::sync::Arc::new(DovyPark(false.into()));
    let waker = park.clone().into();
    let mut cx = std::task::Context::from_waker(&waker);
    loop {
        if let std::task::Poll::Ready(v) = f.as_mut().poll(&mut cx) {
            return v;
        }
        if !park.0.swap(false, std::sync::atomic::Ordering::Acquire) {
            dovy_fail("an `async` function of Rust waits for something that nothing on WebAssembly gives it".into());
        }
    }
}

"#
        .into();
    };
    format!(
        r#"fn dovy_enter() -> ::{t}::runtime::EnterGuard<'static> {{
    dovy_runtime().enter()
}}
fn dovy_runtime() -> &'static ::{t}::runtime::Runtime {{
    static RUNTIME: std::sync::OnceLock<::{t}::runtime::Runtime> = std::sync::OnceLock::new();
    RUNTIME.get_or_init(|| {{
        #[cfg(not(target_family = "wasm"))]
        let made = ::{t}::runtime::Builder::new_multi_thread().enable_all().build();
        // One thread; a page has no clock that Rust knows.
        #[cfg(target_os = "wasi")]
        let made = ::{t}::runtime::Builder::new_current_thread().enable_all().build();
        #[cfg(all(target_family = "wasm", target_os = "unknown"))]
        let made = ::{t}::runtime::Builder::new_current_thread().build();
        match made {{
            Ok(r) => r,
            Err(e) => {{
                eprintln!("cannot start the Tokio runtime: {{e}}");
                std::process::abort();
            }}
        }}
    }})
}}
#[cfg(target_family = "wasm")]
#[allow(dead_code)]
fn dovy_wait<F: std::future::Future>(f: F) -> F::Output {{
    dovy_runtime().block_on(f)
}}

"#
    )
}

const RUNTIME: &str = r#"// ---------------------------------------------------- objects and words

type DovyKeeps = std::sync::Arc<Vec<DovyKeep>>;

/// Something a call must keep alive: a value made for it, or the use of an
/// object Dovy holds.
enum DovyKeep {
    Held(*mut u8, unsafe fn(*mut u8)),
    #[allow(dead_code)]
    Use(DovyUse),
    #[allow(dead_code)]
    More(DovyKeeps),
}
impl Drop for DovyKeep {
    fn drop(&mut self) {
        if let DovyKeep::Held(p, f) = self {
            unsafe { f(*p) }
        }
    }
}

unsafe fn dovy_free<T>(p: *mut u8) {
    unsafe { drop(Box::from_raw(p as *mut T)) }
}

#[derive(Default)]
struct DovyState {
    /// The calls using the object now: their threads, and whether they
    /// may change it.
    active: Vec<(std::thread::ThreadId, bool)>,
    /// The views of it Dovy holds.
    views: usize,
    changing_view: bool,
}

/// A Rust value Dovy holds: owned, or a view of a part of another one,
/// which `keeps` keeps alive and borrowed.
struct DovyObj {
    ptr: std::sync::atomic::AtomicPtr<u8>,
    free: Option<unsafe fn(*mut u8)>,
    name: &'static str,
    /// For a type the bindings have no class for: checked at each use.
    id: Option<std::any::TypeId>,
    /// The thread it must stay on, when its type is not known to be `Send`.
    thread: Option<std::thread::ThreadId>,
    changeable: bool,
    state: std::sync::Mutex<DovyState>,
    idle: std::sync::Condvar,
    keeps: Option<DovyKeeps>,
    more: std::sync::Mutex<Vec<DovyKeeps>>,
    /// Cleared when a callback this was lent to returns.
    alive: Option<std::sync::Arc<std::sync::atomic::AtomicBool>>,
}
unsafe impl Send for DovyObj {}
unsafe impl Sync for DovyObj {}

fn dovy_short(name: &str) -> String {
    // `kit::Note` of `kit::Note<alloc::string::String>`: paths cut to
    // their last segment.
    let mut out = String::new();
    let mut word = String::new();
    for c in name.chars() {
        if c.is_alphanumeric() || c == '_' || c == ':' {
            word.push(c);
        } else {
            out.push_str(word.rsplit("::").next().unwrap_or(""));
            word.clear();
            out.push(c);
        }
    }
    out.push_str(word.rsplit("::").next().unwrap_or(""));
    out
}

impl DovyObj {
    fn new(ptr: *mut u8, free: Option<unsafe fn(*mut u8)>, name: &'static str, changeable: bool, keeps: Option<DovyKeeps>) -> DovyObj {
        DovyObj {
            ptr: std::sync::atomic::AtomicPtr::new(ptr),
            free,
            name,
            id: None,
            thread: None,
            changeable,
            state: Default::default(),
            idle: Default::default(),
            keeps,
            more: Default::default(),
            alive: None,
        }
    }
    fn handle(self) -> i64 {
        std::sync::Arc::into_raw(std::sync::Arc::new(self)) as i64
    }
    fn state(&self) -> std::sync::MutexGuard<'_, DovyState> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }
    fn at(&self) -> *mut u8 {
        let p = self.ptr.load(std::sync::atomic::Ordering::Acquire);
        if p.is_null() {
            dovy_fail(format!("the `{}` was given away to Rust by an earlier call", dovy_short(self.name)));
        }
        if self.alive.as_ref().is_some_and(|a| !a.load(std::sync::atomic::Ordering::Acquire)) {
            dovy_fail(format!("the `{}` was lent for one call only, which has returned", dovy_short(self.name)));
        }
        if self.thread.is_some_and(|t| t != std::thread::current().id()) {
            dovy_fail(format!("the `{}` must stay on the thread that made it", dovy_short(self.name)));
        }
        p
    }
    /// Waits for calls on other threads, and fails when a view, or a call
    /// further up on this thread, holds the object in a way Rust forbids.
    fn enter(self: &std::sync::Arc<Self>, write: bool) -> DovyUse {
        self.at();
        let me = std::thread::current().id();
        let mut st = self.state();
        loop {
            if st.changing_view || (write && st.views > 0) {
                drop(st);
                dovy_fail(format!(
                    "the `{}` cannot be {} while a view of it is still held",
                    dovy_short(self.name),
                    if write { "changed" } else { "used" }
                ));
            }
            if !st.active.iter().any(|(_, w)| write || *w) {
                break;
            }
            if st.active.iter().any(|(t, w)| *t == me && (write || *w)) {
                drop(st);
                dovy_fail(format!("the `{}` is already in use by the call this one was made from", dovy_short(self.name)));
            }
            st = self.idle.wait(st).unwrap_or_else(|e| e.into_inner());
        }
        st.active.push((me, write));
        drop(st);
        DovyUse { obj: self.clone(), write, view: false, thread: me }
    }
}

impl Drop for DovyObj {
    fn drop(&mut self) {
        let p = *self.ptr.get_mut();
        if let (Some(free), false) = (self.free, p.is_null()) {
            // A value that may not leave its thread is left there.
            if self.thread.is_none_or(|t| t == std::thread::current().id()) {
                unsafe { free(p as *mut _) }
            }
        }
    }
}

/// One use of an object: a call, or a view that outlives it.
struct DovyUse {
    obj: std::sync::Arc<DovyObj>,
    write: bool,
    view: bool,
    thread: std::thread::ThreadId,
}
impl DovyUse {
    fn leave(&self) {
        let mut st = self.obj.state();
        if let Some(i) = st.active.iter().position(|u| *u == (self.thread, self.write)) {
            st.active.swap_remove(i);
        }
        self.obj.idle.notify_all();
    }
    fn into_view(&mut self) {
        self.leave();
        let mut st = self.obj.state();
        if self.write {
            st.changing_view = true;
        } else {
            st.views += 1;
        }
        self.view = true;
    }
}
impl Drop for DovyUse {
    fn drop(&mut self) {
        if !self.view {
            return self.leave();
        }
        let mut st = self.obj.state();
        if self.write {
            st.changing_view = false;
        } else {
            st.views -= 1;
        }
    }
}

unsafe fn dovy_obj(h: i64) -> std::sync::Arc<DovyObj> {
    let p = h as *const DovyObj;
    unsafe {
        std::sync::Arc::increment_strong_count(p);
        std::sync::Arc::from_raw(p)
    }
}

#[no_mangle]
pub extern "C" fn dovyrs_release(h: i64) {
    let _ = std::panic::catch_unwind(|| unsafe { drop(std::sync::Arc::from_raw(h as *const DovyObj)) });
}

/// One more use of the object `h`, for Rust to release.
#[no_mangle]
pub extern "C" fn dovyrs_dup(h: i64) {
    unsafe { std::sync::Arc::increment_strong_count(h as *const DovyObj) }
}

#[no_mangle]
pub extern "C" fn dovyrs_type(h: i64, ret: *mut i64) -> i32 {
    let ret = DovySlots(ret);
    dovy_call(ret, move || {
        ret.set_string(0, unsafe { dovy_obj(h) }.name);
        0
    })
}

/// What a call reads: its arguments in 8-byte words, the objects it uses.
struct DovyIn {
    words: *const i64,
    at: usize,
    /// The parameter being read, kept apart so that a result keeps only
    /// what it borrows.
    param: usize,
    keeps: Vec<(usize, DovyKeep)>,
    /// Whether the texts and lists passed must outlive the call.
    lends: bool,
    /// A Dovy function's answer: its objects are Rust's to release.
    answer: bool,
}
#[allow(dead_code)]
impl DovyIn {
    fn object(&self, h: i64) -> std::sync::Arc<DovyObj> {
        if self.answer { unsafe { std::sync::Arc::from_raw(h as *const DovyObj) } } else { unsafe { dovy_obj(h) } }
    }
    fn new(words: *const i64, count: i64, lends: bool) -> DovyIn {
        let mut r = DovyIn { words, at: 0, param: 0, keeps: Vec::new(), lends, answer: false };
        if lends && count > 0 {
            let copy = unsafe { std::slice::from_raw_parts(words, count as usize) }.to_vec();
            r.words = copy.as_ptr();
            r.param = usize::MAX;
            r.hold(copy);
            r.param = 0;
        }
        r
    }
    fn hold<'a, T>(&mut self, v: T) -> &'a mut T {
        let p = Box::into_raw(Box::new(v));
        self.keeps.push((self.param, DovyKeep::Held(p as *mut u8, dovy_free::<T>)));
        unsafe { &mut *p }
    }
    fn int(&mut self) -> i64 {
        let v = unsafe { *self.words.add(self.at) };
        self.at += 1;
        v
    }
    fn float(&mut self) -> f64 {
        f64::from_bits(self.int() as u64)
    }
    fn str<'a>(&mut self) -> &'a str {
        let n = self.int() as usize;
        let p = unsafe { self.words.add(self.at) } as *const u8;
        self.at += n / 8 + 1;
        unsafe { dovy_str(p, n as i64) }
    }
    /// A text passed as an argument of its own.
    fn text<'a>(&mut self, p: *const u8, n: i64) -> &'a str {
        let s: &'a str = unsafe { dovy_str(p, n) };
        if self.lends { self.hold(s.to_string()).as_str() } else { s }
    }
    /// A list of numbers read in place.
    fn slice<'a, T: Copy>(&mut self, p: *const T, n: i64) -> &'a [T] {
        if n == 0 {
            return &[];
        }
        let s: &'a [T] = unsafe { std::slice::from_raw_parts(p, n as usize) };
        if self.lends { &self.hold(s.to_vec())[..] } else { s }
    }
    fn read<'a, T>(&mut self, h: i64) -> &'a T {
        let u = self.object(h).enter(false);
        let p = u.obj.at();
        self.keeps.push((self.param, DovyKeep::Use(u)));
        unsafe { &*(p as *const T) }
    }
    fn write<'a, T>(&mut self, h: i64) -> &'a mut T {
        let o = self.object(h);
        if !o.changeable {
            dovy_fail(format!("the `{}` is a view that cannot be changed", dovy_short(o.name)));
        }
        let u = o.enter(true);
        let p = u.obj.at();
        self.keeps.push((self.param, DovyKeep::Use(u)));
        unsafe { &mut *(p as *mut T) }
    }
    fn copied<T: Copy>(&mut self, h: i64) -> T {
        *self.read::<T>(h)
    }
    /// The value itself, which Dovy gives away.
    fn own<T>(&mut self, h: i64) -> T {
        let o = self.object(h);
        if o.free.is_none() {
            dovy_fail(format!("a view of a `{}` cannot be given away: Rust still owns it", dovy_short(o.name)));
        }
        let u = o.enter(true);
        o.at();
        let p = o.ptr.swap(std::ptr::null_mut(), std::sync::atomic::Ordering::AcqRel);
        drop(u);
        if let Some(k) = &o.keeps {
            self.keeps.push((self.param, DovyKeep::More(k.clone())));
        }
        for k in o.more.lock().unwrap_or_else(|e| e.into_inner()).drain(..) {
            self.keeps.push((self.param, DovyKeep::More(k)));
        }
        *unsafe { Box::from_raw(p as *mut T) }
    }
    fn known<T: 'static>(h: i64) {
        let o = unsafe { dovy_obj(h) };
        if o.id != Some(std::any::TypeId::of::<T>()) {
            dovy_fail(format!("expected a `{}`, not a `{}`", dovy_short(std::any::type_name::<T>()), dovy_short(o.name)));
        }
    }
    fn read_any<'a, T: 'static>(&mut self, h: i64) -> &'a T {
        Self::known::<T>(h);
        self.read(h)
    }
    fn write_any<'a, T: 'static>(&mut self, h: i64) -> &'a mut T {
        Self::known::<T>(h);
        self.write(h)
    }
    fn own_any<T: 'static>(&mut self, h: i64) -> T {
        Self::known::<T>(h);
        self.own(h)
    }
    /// Keeps what this call passes for as long as the object `h`, which
    /// may store it, lives.
    fn lend_to(&mut self, h: i64, param: usize) {
        let mut kept = Vec::new();
        for (p, mut k) in std::mem::take(&mut self.keeps) {
            if p == param {
                self.keeps.push((p, k));
                continue;
            }
            if let DovyKeep::Use(u) = &mut k {
                u.into_view();
            }
            kept.push(k);
        }
        unsafe { dovy_obj(h) }.more.lock().unwrap_or_else(|e| e.into_inner()).push(std::sync::Arc::new(kept));
    }
    /// What the result borrows from: everything the call was given, or
    /// only its receiver. The uses become views.
    fn lease(&mut self, receiver_only: bool) -> DovyKeeps {
        let mut kept = Vec::new();
        for (param, mut k) in std::mem::take(&mut self.keeps) {
            if receiver_only && param != 0 {
                self.keeps.push((param, k));
                continue;
            }
            if let DovyKeep::Use(u) = &mut k {
                u.into_view();
            }
            kept.push(k);
        }
        std::sync::Arc::new(kept)
    }
}

/// Whether a type may cross threads, for one the bindings know nothing of.
struct DovyProbe<T>(std::marker::PhantomData<T>);
#[allow(dead_code)]
fn dovy_probe<T>(_: &T) -> DovyProbe<T> {
    DovyProbe(std::marker::PhantomData)
}
#[allow(dead_code)]
trait DovyAnyThread {
    fn crosses(&self) -> bool {
        false
    }
}
impl<T> DovyAnyThread for DovyProbe<T> {}
#[allow(dead_code)]
impl<T: Send + Sync> DovyProbe<T> {
    fn crosses(&self) -> bool {
        true
    }
}

/// What a call gives back, in 8-byte words.
#[derive(Default)]
struct DovyOut {
    words: Vec<i64>,
    lease: Option<DovyKeeps>,
    alive: Option<std::sync::Arc<std::sync::atomic::AtomicBool>>,
}
#[allow(dead_code)]
fn dovy_ptr<T>(v: &T) -> *mut T {
    v as *const T as *mut T
}
/// A field's place, for as long as the object that a call borrowed.
#[allow(dead_code)]
fn dovy_ref<'a, T: ?Sized>(v: &T) -> &'a T {
    unsafe { &*(v as *const T) }
}
#[allow(dead_code)]
impl DovyOut {
    fn int(&mut self, v: i64) {
        self.words.push(v);
    }
    fn float(&mut self, v: f64) {
        self.words.push(v.to_bits() as i64);
    }
    fn str(&mut self, s: &str) {
        self.words.push(s.len() as i64);
        let at = self.words.len();
        self.words.resize(at + s.len() / 8 + 1, 0);
        unsafe { std::ptr::copy_nonoverlapping(s.as_ptr(), self.words.as_mut_ptr().add(at) as *mut u8, s.len()) }
    }
    fn handle<T>(&mut self, v: T) {
        let p = Box::into_raw(Box::new(v)) as *mut u8;
        let o = DovyObj::new(p, Some(dovy_free::<T>), std::any::type_name::<T>(), true, self.lease.clone());
        self.words.push(o.handle());
    }
    fn view<T>(&mut self, p: *mut T, changeable: bool) {
        let mut o = DovyObj::new(p as *mut u8, None, std::any::type_name::<T>(), changeable, self.lease.clone());
        o.alive = self.alive.clone();
        self.words.push(o.handle());
    }
    fn any<T: 'static>(&mut self, v: T, crosses: bool) {
        let p = Box::into_raw(Box::new(v)) as *mut u8;
        let mut o = DovyObj::new(p, Some(dovy_free::<T>), std::any::type_name::<T>(), true, self.lease.clone());
        o.id = Some(std::any::TypeId::of::<T>());
        o.thread = (!crosses).then(|| std::thread::current().id());
        self.words.push(o.handle());
    }
    fn any_view<T: 'static>(&mut self, p: *mut T, changeable: bool, crosses: bool) {
        let mut o = DovyObj::new(p as *mut u8, None, std::any::type_name::<T>(), changeable, self.lease.clone());
        o.id = Some(std::any::TypeId::of::<T>());
        o.thread = (!crosses).then(|| std::thread::current().id());
        o.alive = self.alive.clone();
        self.words.push(o.handle());
    }
    /// A value behind an `Arc`, shared with the Rust code that holds it.
    fn arc<T>(&mut self, v: std::sync::Arc<T>) {
        let p = std::sync::Arc::as_ptr(&v) as *mut T;
        let kept = Box::into_raw(Box::new(v)) as *mut u8;
        let mut keeps = vec![DovyKeep::Held(kept, dovy_free::<std::sync::Arc<T>>)];
        keeps.extend(self.lease.clone().map(DovyKeep::More));
        let o = DovyObj::new(p as *mut u8, None, std::any::type_name::<T>(), false, Some(std::sync::Arc::new(keeps)));
        self.words.push(o.handle());
    }
    /// An iterator, by the function that writes its next element.
    fn steps<'a>(&mut self, next: Box<dyn FnMut(&mut DovyOut) -> bool + 'a>) {
        let next: DovySteps = unsafe { std::mem::transmute(next) };
        let lease = self.lease.clone();
        let p = Box::into_raw(Box::new(next)) as *mut u8;
        let mut o = DovyObj::new(p, Some(dovy_free::<DovySteps>), "an iterator", true, lease);
        o.thread = Some(std::thread::current().id());
        self.words.push(o.handle());
    }
    /// The words in memory Dovy frees, at slots 0 and 1.
    fn give(self, ret: DovySlots) {
        let n = self.words.len();
        let p = unsafe { malloc(8 * n + 8) } as *mut i64;
        if p.is_null() {
            std::process::abort();
        }
        unsafe { std::ptr::copy_nonoverlapping(self.words.as_ptr(), p, n) }
        ret.set(0, p as i64);
        ret.set(1, n as i64);
    }
}

type DovySteps = Box<dyn FnMut(&mut DovyOut) -> bool>;

/// The next element of an iterator Dovy goes over: status 0 with its
/// words, 1 at the end.
#[no_mangle]
pub extern "C" fn dovyrs_next(h: i64, ret: *mut i64) -> i32 {
    let ret = DovySlots(ret);
    dovy_call(ret, move || {
        let o = unsafe { dovy_obj(h) };
        let mut r = DovyIn::new(std::ptr::null(), 0, false);
        let next = r.write::<DovySteps>(h);
        let mut w = DovyOut { lease: o.keeps.clone(), ..Default::default() };
        if !next(&mut w) {
            return 1;
        }
        w.give(ret);
        0
    })
}

// ------------------------------------------------ Dovy functions Rust calls

type DovyDispatch = extern "C" fn(i64, i64, *const i64, i64, *mut i64) -> i32;
static DOVY_DISPATCH: std::sync::OnceLock<DovyDispatch> = std::sync::OnceLock::new();
static DOVY_DEAD: std::sync::Mutex<Vec<i64>> = std::sync::Mutex::new(Vec::new());

#[no_mangle]
pub extern "C" fn dovyrs_set_dispatch(f: DovyDispatch) {
    let _ = DOVY_DISPATCH.set(f);
}

/// The numbers of the Dovy functions Rust let go of, `cap` at most.
#[no_mangle]
pub extern "C" fn dovyrs_dead(out: *mut i64, cap: i64) -> i64 {
    let mut dead = DOVY_DEAD.lock().unwrap_or_else(|e| e.into_inner());
    let n = dead.len().min(cap as usize);
    for (i, id) in dead.drain(..n).enumerate() {
        unsafe { *out.add(i) = id }
    }
    n as i64
}

/// A Dovy function, or an object whose methods Rust calls, by its number.
#[allow(dead_code)]
struct DovyFn(i64);
impl Drop for DovyFn {
    fn drop(&mut self) {
        DOVY_DEAD.lock().unwrap_or_else(|e| e.into_inner()).push(self.0);
    }
}
#[allow(dead_code)]
impl DovyFn {
    fn call<T>(&self, op: i64, put: impl FnOnce(&mut DovyOut), take: impl FnOnce(&mut DovyIn) -> T) -> T {
        let alive = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(true));
        let mut w = DovyOut { alive: Some(alive.clone()), ..Default::default() };
        put(&mut w);
        let mut ret = [0i64; 4];
        let f = DOVY_DISPATCH.get().expect("Dovy registered its functions");
        let status = f(self.0, op, w.words.as_ptr(), w.words.len() as i64, ret.as_mut_ptr());
        alive.store(false, std::sync::atomic::Ordering::Release);
        let words = DovyWords(ret[0] as *mut i64);
        let mut r = DovyIn::new(words.0, ret[1], false);
        r.answer = true;
        if status != 0 {
            let text = r.str().to_string();
            drop(words);
            std::panic::resume_unwind(Box::new(DovyFailure(text)));
        }
        take(&mut r)
    }
}
/// A failure of a Dovy function, on its way through Rust back to Dovy.
struct DovyFailure(String);
/// Fails the calling fiber with the bridge's own words: no Rust panic.
fn dovy_fail(text: String) -> ! {
    std::panic::resume_unwind(Box::new(DovyFailure(text)))
}
struct DovyWords(*mut i64);
impl Drop for DovyWords {
    fn drop(&mut self) {
        unsafe { free(self.0 as *mut _) }
    }
}

#[cfg(target_family = "wasm")]
#[allow(dead_code)]
struct DovyPark(std::sync::atomic::AtomicBool);
#[cfg(target_family = "wasm")]
impl std::task::Wake for DovyPark {
    fn wake(self: std::sync::Arc<Self>) {
        self.0.store(true, std::sync::atomic::Ordering::Release);
    }
}
#[cfg(not(target_family = "wasm"))]
#[allow(dead_code)]
struct DovyPark(std::thread::Thread);
#[cfg(not(target_family = "wasm"))]
impl std::task::Wake for DovyPark {
    fn wake(self: std::sync::Arc<Self>) {
        self.0.unpark();
    }
}
/// Runs a future to its end on this thread.
#[cfg(not(target_family = "wasm"))]
#[allow(dead_code)]
fn dovy_wait<F: std::future::Future>(f: F) -> F::Output {
    let mut f = std::pin::pin!(f);
    let waker = std::sync::Arc::new(DovyPark(std::thread::current())).into();
    let mut cx = std::task::Context::from_waker(&waker);
    loop {
        if let std::task::Poll::Ready(v) = f.as_mut().poll(&mut cx) {
            return v;
        }
        std::thread::park();
    }
}

fn dovy_big<T: std::str::FromStr>(s: &str) -> T {
    s.parse().unwrap_or_else(|_| dovy_fail(format!("{s} does not fit the Rust type {}", std::any::type_name::<T>())))
}

#[allow(dead_code)]
fn dovy_array<T, const N: usize>(v: Vec<T>) -> [T; N] {
    let n = v.len();
    <[T; N]>::try_from(v).unwrap_or_else(|_| dovy_fail(format!("the array takes {N} elements, not {n}")))
}

/// Runs a whole call on a thread of its own, and tells Dovy when it is
/// done, so that only the calling fiber waits.
#[cfg(target_family = "wasm")]
#[allow(dead_code)]
fn dovy_async(id: i64, f: impl FnOnce() -> i32) {
    let status = f();
    DovyFn(id).call(0, |w| w.int(status as i64), |_| ());
}
#[cfg(not(target_family = "wasm"))]
#[allow(dead_code)]
fn dovy_async(id: i64, f: impl FnOnce() -> i32) {
    struct Job(Box<dyn FnOnce() -> i32>);
    unsafe impl Send for Job {}
    impl Job {
        fn run(self) -> i32 {
            (self.0)()
        }
    }
    let f: Box<dyn FnOnce() -> i32> = unsafe { std::mem::transmute(Box::new(f) as Box<dyn FnOnce() -> i32 + '_>) };
    let job = Job(f);
    std::thread::spawn(move || {
        let status = job.run();
        DovyFn(id).call(0, |w| w.int(status as i64), |_| ());
    });
}
"#;

/// What the bridge adds when the crates use serde, `SERDE` for its name.
const SERDE: &str = r#"// ------------------------------------------------------ Dovy's types in serde

/// What a Dovy type is, as `rustbridge.shape` says it.
#[derive(Debug, PartialEq)]
enum DovyShape {
    Any,
    Bool,
    Char,
    Text,
    /// `j` to `m`: `i8` to `i64`; `n` to `q`: `u8` to `u64`; `f`, `g`: floats.
    Num(u8),
    Option(Box<DovyShape>),
    List(Box<DovyShape>),
    Map(Box<DovyShape>),
    Tuple(Vec<DovyShape>),
    Named(usize),
}
/// A field: `b` for both ways, `w` only written, `r` only read; its name.
type DovyField = (u8, &'static str, DovyShape);
#[derive(Debug, PartialEq)]
struct DovyRecord {
    name: &'static str,
    strict: bool,
    fields: Vec<DovyField>,
    read: &'static [&'static str],
}
#[derive(Debug, PartialEq)]
enum DovyType {
    Record(DovyRecord),
    Enum { name: &'static str, names: &'static [&'static str], variants: Vec<Option<DovyRecord>> },
}
#[derive(Debug, PartialEq)]
struct DovyShapes {
    types: Vec<DovyType>,
    root: DovyShape,
}
struct DovyScan<'a>(&'a str);
impl DovyScan<'_> {
    fn one(&mut self) -> u8 {
        let c = self.0.as_bytes().first().copied().unwrap_or(b'*');
        self.0 = self.0.get(1..).unwrap_or("");
        c
    }
    fn count(&mut self, end: char) -> usize {
        let (n, rest) = self.0.split_once(end).unwrap_or(("0", ""));
        self.0 = rest;
        n.parse().unwrap_or(0)
    }
    fn name(&mut self) -> &'static str {
        let n = self.count(':');
        let (name, rest) = self.0.split_at(n);
        self.0 = rest;
        Box::leak(name.to_string().into_boxed_str())
    }
    fn shape(&mut self) -> DovyShape {
        match self.one() {
            b'b' => DovyShape::Bool,
            b'c' => DovyShape::Char,
            b's' => DovyShape::Text,
            b'?' => DovyShape::Option(Box::new(self.shape())),
            b'[' => DovyShape::List(Box::new(self.shape())),
            b'{' => DovyShape::Map(Box::new(self.shape())),
            b'(' => {
                let n = self.count(';');
                DovyShape::Tuple((0..n).map(|_| self.shape()).collect())
            }
            b'D' => DovyShape::Named(self.count(';')),
            c @ (b'j'..=b'q' | b'f' | b'g') => DovyShape::Num(c),
            _ => DovyShape::Any,
        }
    }
    fn record(&mut self, name: &'static str, strict: bool) -> DovyRecord {
        let n = self.count(';');
        let fields: Vec<DovyField> = (0..n).map(|_| (self.one(), self.name(), self.shape())).collect();
        let read: Vec<&'static str> = fields.iter().filter(|f| f.0 != b'w').map(|f| f.1).collect();
        DovyRecord { name, strict, fields, read: Vec::leak(read) }
    }
}
impl DovyShapes {
    /// Each type's shape is read once and kept: a program has a few.
    fn read(text: &str) -> &'static DovyShapes {
        static ALL: std::sync::Mutex<std::collections::BTreeMap<String, &'static DovyShapes>> =
            std::sync::Mutex::new(std::collections::BTreeMap::new());
        let mut all = ALL.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(s) = all.get(text) {
            return s;
        }
        let mut p = DovyScan(text);
        let n = p.count(';');
        let mut types = Vec::new();
        for _ in 0..n {
            let kind = p.one();
            let name = p.name();
            types.push(if kind == b'E' {
                let n = p.count(';');
                let mut names = Vec::new();
                let mut variants = Vec::new();
                for _ in 0..n {
                    let v = p.name();
                    names.push(v);
                    variants.push(if p.one() == b'+' { Some(p.record(v, false)) } else { None });
                }
                DovyType::Enum { name, names: Vec::leak(names), variants }
            } else {
                DovyType::Record(p.record(name, kind == b'T'))
            });
        }
        let root = p.shape();
        let s: &'static DovyShapes = Box::leak(Box::new(DovyShapes { types, root }));
        all.insert(text.to_string(), s);
        s
    }
}

/// A JSON document Dovy wrote.
enum DovyJson {
    Null,
    Bool(bool),
    Num(String),
    Str(String),
    List(Vec<DovyJson>),
    Map(Vec<(String, DovyJson)>),
}
struct DovyJsonScan<'a> {
    s: &'a str,
    i: usize,
}
impl DovyJsonScan<'_> {
    fn at(&self) -> u8 {
        self.s.as_bytes().get(self.i).copied().unwrap_or(0)
    }
    fn text(&mut self) -> String {
        let mut out = String::new();
        self.i += 1;
        loop {
            let from = self.i;
            while !matches!(self.at(), b'"' | b'\\' | 0) {
                self.i += 1;
            }
            out.push_str(&self.s[from..self.i]);
            if self.at() != b'\\' {
                self.i += 1;
                return out;
            }
            let c = self.s.as_bytes().get(self.i + 1).copied().unwrap_or(0);
            self.i += 2;
            match c {
                b'n' => out.push('\n'),
                b'r' => out.push('\r'),
                b't' => out.push('\t'),
                b'u' => {
                    let code = self.s.get(self.i..self.i + 4).and_then(|h| u32::from_str_radix(h, 16).ok());
                    out.push(code.and_then(char::from_u32).unwrap_or('\u{fffd}'));
                    self.i += 4;
                }
                c => out.push(c as char),
            }
        }
    }
    fn value(&mut self) -> DovyJson {
        match self.at() {
            b'"' => DovyJson::Str(self.text()),
            b'[' => {
                let mut all = Vec::new();
                self.i += 1;
                while !matches!(self.at(), b']' | 0) {
                    all.push(self.value());
                    if self.at() == b',' {
                        self.i += 1;
                    }
                }
                self.i += 1;
                DovyJson::List(all)
            }
            b'{' => {
                let mut all = Vec::new();
                self.i += 1;
                while !matches!(self.at(), b'}' | 0) {
                    let key = self.text();
                    self.i += 1;
                    all.push((key, self.value()));
                    if self.at() == b',' {
                        self.i += 1;
                    }
                }
                self.i += 1;
                DovyJson::Map(all)
            }
            _ => {
                let from = self.i;
                while !matches!(self.at(), b',' | b']' | b'}' | 0) {
                    self.i += 1;
                }
                match &self.s[from..self.i] {
                    "null" => DovyJson::Null,
                    "true" => DovyJson::Bool(true),
                    "false" => DovyJson::Bool(false),
                    n => DovyJson::Num(n.to_string()),
                }
            }
        }
    }
}

/// A part of a Dovy value on its way to a serializer.
struct DovyPart<'a> {
    all: &'static DovyShapes,
    shape: &'static DovyShape,
    v: &'a DovyJson,
}
impl DovyPart<'_> {
    fn record<S>(&self, r: &'static DovyRecord, m: &[(String, DovyJson)], mut f: impl FnMut(&'static str, Option<DovyPart>) -> Result<(), S>) -> Result<(), S> {
        for (way, name, shape) in &r.fields {
            if *way != b'r' {
                f(name, m.iter().find(|(k, _)| k == name).map(|(_, v)| DovyPart { all: self.all, shape, v }))?;
            }
        }
        Ok(())
    }
}
fn dovy_present(r: &DovyRecord, m: &[(String, DovyJson)]) -> usize {
    r.fields.iter().filter(|f| f.0 != b'r' && m.iter().any(|(k, _)| k == f.1)).count()
}
impl ::SERDE::Serialize for DovyPart<'_> {
    fn serialize<S: ::SERDE::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        use ::SERDE::ser::{Error, SerializeMap, SerializeSeq, SerializeStruct, SerializeStructVariant, SerializeTuple};
        let part = |shape: &'static DovyShape, v| DovyPart { all: self.all, shape, v };
        static ANY: DovyShape = DovyShape::Any;
        match (self.shape, self.v) {
            (DovyShape::Option(_), DovyJson::Null) => s.serialize_none(),
            (DovyShape::Option(x), v) => s.serialize_some(&DovyPart { all: self.all, shape: x, v }),
            (DovyShape::Num(b'f'), DovyJson::Null) => s.serialize_f32(f32::NAN),
            (DovyShape::Num(b'g'), DovyJson::Null) => s.serialize_f64(f64::NAN),
            (_, DovyJson::Null) => s.serialize_unit(),
            (_, DovyJson::Bool(b)) => s.serialize_bool(*b),
            (DovyShape::Num(k), DovyJson::Num(n)) => {
                macro_rules! number {
                    ($t:ty, $f:ident) => {
                        match n.parse::<$t>() {
                            Ok(x) => s.$f(x),
                            Err(e) => Err(S::Error::custom(format!("{n}: {e}"))),
                        }
                    };
                }
                match k {
                    b'j' => number!(i8, serialize_i8),
                    b'k' => number!(i16, serialize_i16),
                    b'l' => number!(i32, serialize_i32),
                    b'm' => number!(i64, serialize_i64),
                    b'n' => number!(u8, serialize_u8),
                    b'o' => number!(u16, serialize_u16),
                    b'p' => number!(u32, serialize_u32),
                    b'q' => number!(u64, serialize_u64),
                    b'f' => number!(f32, serialize_f32),
                    _ => number!(f64, serialize_f64),
                }
            }
            (_, DovyJson::Num(n)) => {
                if let Ok(x) = n.parse::<i64>() {
                    s.serialize_i64(x)
                } else if let Ok(x) = n.parse::<u64>() {
                    s.serialize_u64(x)
                } else {
                    s.serialize_f64(n.parse().map_err(|_| S::Error::custom(format!("{n} is not a number")))?)
                }
            }
            (DovyShape::Char, DovyJson::Str(t)) => s.serialize_char(t.chars().next().unwrap_or('\u{fffd}')),
            (DovyShape::Named(t), DovyJson::Str(v)) => match &self.all.types[*t] {
                DovyType::Enum { name, names, .. } => match names.iter().position(|n| n == v) {
                    Some(i) => s.serialize_unit_variant(name, i as u32, names[i]),
                    None => Err(S::Error::custom(format!("`{v}` is not a `{name}`"))),
                },
                _ => s.serialize_str(v),
            },
            (_, DovyJson::Str(t)) => s.serialize_str(t),
            (DovyShape::Tuple(ts), DovyJson::List(all)) if ts.len() == all.len() => {
                let mut to = s.serialize_tuple(ts.len())?;
                for (t, v) in ts.iter().zip(all) {
                    to.serialize_element(&part(t, v))?;
                }
                to.end()
            }
            (shape, DovyJson::List(all)) => {
                let of = if let DovyShape::List(x) = shape { x } else { &ANY };
                let mut to = s.serialize_seq(Some(all.len()))?;
                for v in all {
                    to.serialize_element(&part(of, v))?;
                }
                to.end()
            }
            (DovyShape::Named(t), DovyJson::Map(m)) => match &self.all.types[*t] {
                DovyType::Record(r) => {
                    let mut to = s.serialize_struct(r.name, dovy_present(r, m))?;
                    self.record(r, m, |name, v| match v {
                        Some(v) => to.serialize_field(name, &v),
                        None => to.skip_field(name),
                    })?;
                    to.end()
                }
                DovyType::Enum { name, names, variants } => {
                    let found = m.first().and_then(|(k, v)| Some((names.iter().position(|n| n == k)?, v)));
                    let Some((i, DovyJson::Map(m))) = found else { return Err(S::Error::custom(format!("not a `{name}`"))) };
                    let Some(r) = &variants[i] else { return Err(S::Error::custom(format!("not a `{name}`"))) };
                    let mut to = s.serialize_struct_variant(name, i as u32, names[i], dovy_present(r, m))?;
                    self.record(r, m, |name, v| match v {
                        Some(v) => to.serialize_field(name, &v),
                        None => to.skip_field(name),
                    })?;
                    to.end()
                }
            },
            (shape, DovyJson::Map(m)) => {
                let of = if let DovyShape::Map(x) = shape { x } else { &ANY };
                let mut to = s.serialize_map(Some(m.len()))?;
                for (k, v) in m {
                    to.serialize_entry(k, &part(of, v))?;
                }
                to.end()
            }
        }
    }
}

fn dovy_quote(s: &str, out: &mut String) {
    use std::fmt::Write;
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            c if (c as u32) < 32 => {
                let _ = write!(out, "\\u{:04x}", c as u32);
            }
            c => out.push(c),
        }
    }
    out.push('"');
}

/// A part of a Dovy value read from a deserializer, as JSON.
struct DovyInto<'a> {
    all: &'static DovyShapes,
    shape: &'static DovyShape,
    out: &'a mut String,
}
impl DovyInto<'_> {
    fn fits(&self, k: u8, n: i128) -> bool {
        match k {
            b'j' => i8::try_from(n).is_ok(),
            b'k' => i16::try_from(n).is_ok(),
            b'l' => i32::try_from(n).is_ok(),
            b'm' => i64::try_from(n).is_ok(),
            b'n' => u8::try_from(n).is_ok(),
            b'o' => u16::try_from(n).is_ok(),
            b'p' => u32::try_from(n).is_ok(),
            b'q' => u64::try_from(n).is_ok(),
            _ => true,
        }
    }
    fn integer<E: ::SERDE::de::Error>(self, n: i128, found: ::SERDE::de::Unexpected) -> Result<(), E> {
        match self.shape {
            DovyShape::Num(k) if !self.fits(*k, n) => Err(E::invalid_value(found, &self)),
            DovyShape::Any | DovyShape::Num(_) => {
                self.out.push_str(&n.to_string());
                Ok(())
            }
            _ => Err(E::invalid_type(found, &self)),
        }
    }
    fn within<'b>(&'b mut self, shape: &'static DovyShape) -> DovyInto<'b> {
        DovyInto { all: self.all, shape, out: self.out }
    }
}
impl<'de> ::SERDE::de::DeserializeSeed<'de> for DovyInto<'_> {
    type Value = ();
    fn deserialize<D: ::SERDE::Deserializer<'de>>(self, d: D) -> Result<(), D::Error> {
        match self.shape {
            DovyShape::Any => d.deserialize_any(self),
            DovyShape::Bool => d.deserialize_bool(self),
            DovyShape::Char => d.deserialize_char(self),
            DovyShape::Text => d.deserialize_string(self),
            DovyShape::Num(k) => match k {
                b'j' => d.deserialize_i8(self),
                b'k' => d.deserialize_i16(self),
                b'l' => d.deserialize_i32(self),
                b'm' => d.deserialize_i64(self),
                b'n' => d.deserialize_u8(self),
                b'o' => d.deserialize_u16(self),
                b'p' => d.deserialize_u32(self),
                b'q' => d.deserialize_u64(self),
                b'f' => d.deserialize_f32(self),
                _ => d.deserialize_f64(self),
            },
            DovyShape::Option(_) => d.deserialize_option(self),
            DovyShape::List(_) => d.deserialize_seq(self),
            DovyShape::Map(_) => d.deserialize_map(self),
            DovyShape::Tuple(ts) => d.deserialize_tuple(ts.len(), self),
            DovyShape::Named(t) => match &self.all.types[*t] {
                DovyType::Record(r) => d.deserialize_struct(r.name, r.read, DovyFields { all: self.all, of: r, out: self.out }),
                DovyType::Enum { name, names, .. } => d.deserialize_enum(name, names, self),
            },
        }
    }
}
impl<'de> ::SERDE::de::Visitor<'de> for DovyInto<'_> {
    type Value = ();
    fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        f.write_str(match self.shape {
            DovyShape::Any => "any value",
            DovyShape::Bool => "a boolean",
            DovyShape::Char => "a character",
            DovyShape::Text => "a string",
            DovyShape::Num(k) => match k {
                b'j' => "i8",
                b'k' => "i16",
                b'l' => "i32",
                b'm' => "i64",
                b'n' => "u8",
                b'o' => "u16",
                b'p' => "u32",
                b'q' => "u64",
                b'f' => "f32",
                _ => "f64",
            },
            DovyShape::Option(_) => "an optional value",
            DovyShape::List(_) => "a sequence",
            DovyShape::Map(_) => "a map",
            DovyShape::Tuple(ts) => return write!(f, "a tuple of {} items", ts.len()),
            DovyShape::Named(t) => match &self.all.types[*t] {
                DovyType::Record(r) => return write!(f, "struct {}", r.name),
                DovyType::Enum { name, .. } => return write!(f, "enum {name}"),
            },
        })
    }
    fn visit_bool<E: ::SERDE::de::Error>(self, v: bool) -> Result<(), E> {
        if !matches!(self.shape, DovyShape::Any | DovyShape::Bool) {
            return Err(E::invalid_type(::SERDE::de::Unexpected::Bool(v), &self));
        }
        self.out.push_str(if v { "true" } else { "false" });
        Ok(())
    }
    fn visit_i64<E: ::SERDE::de::Error>(self, v: i64) -> Result<(), E> {
        self.integer(v as i128, ::SERDE::de::Unexpected::Signed(v))
    }
    fn visit_u64<E: ::SERDE::de::Error>(self, v: u64) -> Result<(), E> {
        self.integer(v as i128, ::SERDE::de::Unexpected::Unsigned(v))
    }
    fn visit_f64<E: ::SERDE::de::Error>(self, v: f64) -> Result<(), E> {
        let found = ::SERDE::de::Unexpected::Float(v);
        if !matches!(self.shape, DovyShape::Any | DovyShape::Num(b'f' | b'g')) {
            return Err(E::invalid_type(found, &self));
        }
        if !v.is_finite() {
            return Err(E::invalid_value(found, &"a finite number"));
        }
        self.out.push_str(&format!("{v:?}"));
        Ok(())
    }
    fn visit_str<E: ::SERDE::de::Error>(self, v: &str) -> Result<(), E> {
        let one = matches!(self.shape, DovyShape::Char) && v.chars().count() == 1;
        if !one && !matches!(self.shape, DovyShape::Any | DovyShape::Text) {
            return Err(E::invalid_type(::SERDE::de::Unexpected::Str(v), &self));
        }
        dovy_quote(v, self.out);
        Ok(())
    }
    fn visit_bytes<E: ::SERDE::de::Error>(self, v: &[u8]) -> Result<(), E> {
        match (self.shape, std::str::from_utf8(v)) {
            (DovyShape::Text, Ok(t)) => dovy_quote(t, self.out),
            (DovyShape::Any | DovyShape::List(_), _) => self.out.push_str(&format!("{v:?}")),
            _ => return Err(E::invalid_type(::SERDE::de::Unexpected::Bytes(v), &self)),
        }
        Ok(())
    }
    fn visit_none<E: ::SERDE::de::Error>(self) -> Result<(), E> {
        self.visit_unit()
    }
    fn visit_unit<E: ::SERDE::de::Error>(self) -> Result<(), E> {
        if !matches!(self.shape, DovyShape::Any | DovyShape::Option(_)) {
            return Err(E::invalid_type(::SERDE::de::Unexpected::Unit, &self));
        }
        self.out.push_str("null");
        Ok(())
    }
    fn visit_some<D: ::SERDE::Deserializer<'de>>(mut self, d: D) -> Result<(), D::Error> {
        let of = if let DovyShape::Option(x) = self.shape { x } else { self.shape };
        ::SERDE::de::DeserializeSeed::deserialize(self.within(of), d)
    }
    fn visit_newtype_struct<D: ::SERDE::Deserializer<'de>>(self, d: D) -> Result<(), D::Error> {
        ::SERDE::de::DeserializeSeed::deserialize(self, d)
    }
    fn visit_seq<A: ::SERDE::de::SeqAccess<'de>>(mut self, mut a: A) -> Result<(), A::Error> {
        use ::SERDE::de::Error;
        self.out.push('[');
        let mut n = 0;
        loop {
            let of = match self.shape {
                DovyShape::Any => self.shape,
                DovyShape::List(x) => x,
                DovyShape::Tuple(ts) if n < ts.len() => &ts[n],
                DovyShape::Tuple(_) => break,
                _ => return Err(A::Error::invalid_type(::SERDE::de::Unexpected::Seq, &self)),
            };
            let before = self.out.len();
            if n > 0 {
                self.out.push(',');
            }
            if a.next_element_seed(self.within(of))?.is_none() {
                self.out.truncate(before);
                break;
            }
            n += 1;
        }
        if matches!(self.shape, DovyShape::Tuple(ts) if ts.len() != n) {
            return Err(A::Error::invalid_length(n, &self));
        }
        self.out.push(']');
        Ok(())
    }
    fn visit_map<A: ::SERDE::de::MapAccess<'de>>(mut self, mut a: A) -> Result<(), A::Error> {
        use ::SERDE::de::Error;
        let of = match self.shape {
            DovyShape::Any => self.shape,
            DovyShape::Map(x) => x,
            _ => return Err(A::Error::invalid_type(::SERDE::de::Unexpected::Map, &self)),
        };
        self.out.push('{');
        let mut n = 0;
        while let Some(DovyKey(k)) = a.next_key()? {
            if n > 0 {
                self.out.push(',');
            }
            dovy_quote(&k, self.out);
            self.out.push(':');
            a.next_value_seed(self.within(of))?;
            n += 1;
        }
        self.out.push('}');
        Ok(())
    }
    fn visit_enum<A: ::SERDE::de::EnumAccess<'de>>(self, a: A) -> Result<(), A::Error> {
        use ::SERDE::de::{Error, VariantAccess};
        let DovyShape::Named(t) = self.shape else { return Err(A::Error::invalid_type(::SERDE::de::Unexpected::Enum, &self)) };
        let DovyType::Enum { names, variants, .. } = &self.all.types[*t] else {
            return Err(A::Error::invalid_type(::SERDE::de::Unexpected::Enum, &self));
        };
        let (found, a) = a.variant_seed(DovyIdent(names))?;
        let i = found.map_err(|k| A::Error::unknown_variant(&k, names))?;
        match &variants[i] {
            None => {
                a.unit_variant()?;
                dovy_quote(names[i], self.out);
            }
            Some(r) => {
                self.out.push('{');
                dovy_quote(names[i], self.out);
                self.out.push(':');
                a.struct_variant(r.read, DovyFields { all: self.all, of: r, out: self.out })?;
                self.out.push('}');
            }
        }
        Ok(())
    }
}
/// The fields of a struct, or of an enum's variant.
struct DovyFields<'a> {
    all: &'static DovyShapes,
    of: &'static DovyRecord,
    out: &'a mut String,
}
impl DovyFields<'_> {
    fn next(&mut self, n: usize, name: &str) {
        if n > 0 {
            self.out.push(',');
        }
        dovy_quote(name, self.out);
        self.out.push(':');
    }
}
impl<'de> ::SERDE::de::Visitor<'de> for DovyFields<'_> {
    type Value = ();
    fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        write!(f, "struct {}", self.of.name)
    }
    fn visit_seq<A: ::SERDE::de::SeqAccess<'de>>(mut self, mut a: A) -> Result<(), A::Error> {
        use ::SERDE::de::Error;
        self.out.push('{');
        for (n, (_, name, shape)) in self.of.fields.iter().filter(|f| f.0 != b'w').enumerate() {
            self.next(n, name);
            if a.next_element_seed(DovyInto { all: self.all, shape, out: self.out })?.is_none() {
                return Err(A::Error::invalid_length(n, &self));
            }
        }
        self.out.push('}');
        Ok(())
    }
    fn visit_map<A: ::SERDE::de::MapAccess<'de>>(mut self, mut a: A) -> Result<(), A::Error> {
        use ::SERDE::de::Error;
        self.out.push('{');
        let mut seen = vec![false; self.of.read.len()];
        let mut n = 0;
        while let Some(found) = a.next_key_seed(DovyIdent(self.of.read))? {
            let i = match found {
                Ok(i) => i,
                Err(k) if self.of.strict => return Err(A::Error::unknown_field(&k, self.of.read)),
                Err(_) => {
                    a.next_value::<::SERDE::de::IgnoredAny>()?;
                    continue;
                }
            };
            let name = self.of.read[i];
            if std::mem::replace(&mut seen[i], true) {
                return Err(A::Error::duplicate_field(name));
            }
            self.next(n, name);
            let Some((_, _, shape)) = self.of.fields.iter().find(|f| f.1 == name) else { continue };
            a.next_value_seed(DovyInto { all: self.all, shape, out: self.out })?;
            n += 1;
        }
        self.out.push('}');
        Ok(())
    }
}
/// The place of a field or of a variant among these names; else its name.
struct DovyIdent(&'static [&'static str]);
impl<'de> ::SERDE::de::DeserializeSeed<'de> for DovyIdent {
    type Value = Result<usize, String>;
    fn deserialize<D: ::SERDE::Deserializer<'de>>(self, d: D) -> Result<Self::Value, D::Error> {
        d.deserialize_identifier(self)
    }
}
impl<'de> ::SERDE::de::Visitor<'de> for DovyIdent {
    type Value = Result<usize, String>;
    fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        f.write_str("a name")
    }
    fn visit_str<E: ::SERDE::de::Error>(self, v: &str) -> Result<Self::Value, E> {
        Ok(self.0.iter().position(|n| *n == v).ok_or_else(|| v.to_string()))
    }
    fn visit_bytes<E: ::SERDE::de::Error>(self, v: &[u8]) -> Result<Self::Value, E> {
        self.visit_str(&String::from_utf8_lossy(v))
    }
    fn visit_u64<E: ::SERDE::de::Error>(self, v: u64) -> Result<Self::Value, E> {
        Ok(usize::try_from(v).ok().filter(|i| *i < self.0.len()).ok_or_else(|| v.to_string()))
    }
}
/// The key of a map, as text.
struct DovyKey(String);
impl<'de> ::SERDE::Deserialize<'de> for DovyKey {
    fn deserialize<D: ::SERDE::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        struct Text;
        impl ::SERDE::de::Visitor<'_> for Text {
            type Value = DovyKey;
            fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
                f.write_str("a string as key")
            }
            fn visit_str<E: ::SERDE::de::Error>(self, v: &str) -> Result<DovyKey, E> {
                Ok(DovyKey(v.to_string()))
            }
            fn visit_i64<E: ::SERDE::de::Error>(self, v: i64) -> Result<DovyKey, E> {
                Ok(DovyKey(v.to_string()))
            }
            fn visit_u64<E: ::SERDE::de::Error>(self, v: u64) -> Result<DovyKey, E> {
                Ok(DovyKey(v.to_string()))
            }
        }
        d.deserialize_str(Text)
    }
}

/// A value of the Dovy type a call is made with, its `N`th: what a type
/// that derives serde's traits is to the crate.
#[derive(Clone, Debug, PartialEq)]
struct DovyDoc<const N: usize> {
    text: String,
    shapes: &'static DovyShapes,
}
type DovyReads = (&'static DovyShapes, Option<std::rc::Rc<DovyFn>>);
thread_local! {
    /// The types of the call this thread runs, and what checks each.
    static DOVY_TYPES: std::cell::RefCell<std::collections::BTreeMap<usize, DovyReads>> =
        const { std::cell::RefCell::new(std::collections::BTreeMap::new()) };
}
struct DovyTyped(usize, Option<DovyReads>);
impl Drop for DovyTyped {
    fn drop(&mut self) {
        let old = self.1.take();
        DOVY_TYPES.with(|t| match old {
            Some(o) => t.borrow_mut().insert(self.0, o),
            None => t.borrow_mut().remove(&self.0),
        });
    }
}
#[allow(dead_code)]
impl DovyIn {
    /// The call's `n`th Dovy type, until what this gives is dropped.
    fn typed(&mut self, n: usize) -> DovyTyped {
        let shapes = DovyShapes::read(self.str());
        let id = self.int();
        let check = (id != 0).then(|| std::rc::Rc::new(DovyFn(id)));
        DovyTyped(n, DOVY_TYPES.with(|t| t.borrow_mut().insert(n, (shapes, check))))
    }
    fn doc<const N: usize>(&mut self) -> DovyDoc<N> {
        let text = self.str().to_string();
        match DOVY_TYPES.with(|t| t.borrow().get(&N).map(|t| t.0)) {
            Some(shapes) => DovyDoc { text, shapes },
            None => dovy_fail("Rust asks for a Dovy value on a thread of its own".into()),
        }
    }
}
#[allow(dead_code)]
impl DovyOut {
    fn doc<const N: usize>(&mut self, d: &DovyDoc<N>) {
        self.str(&d.text);
    }
}
impl<const N: usize> ::SERDE::Serialize for DovyDoc<N> {
    fn serialize<S: ::SERDE::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        let v = DovyJsonScan { s: &self.text, i: 0 }.value();
        ::SERDE::Serialize::serialize(&DovyPart { all: self.shapes, shape: &self.shapes.root, v: &v }, s)
    }
}
impl<'de, const N: usize> ::SERDE::Deserialize<'de> for DovyDoc<N> {
    fn deserialize<D: ::SERDE::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        use ::SERDE::de::{DeserializeSeed, Error};
        let Some((shapes, check)) = DOVY_TYPES.with(|t| t.borrow().get(&N).cloned()) else {
            return Err(D::Error::custom("a Dovy type is read on the thread of the call only"));
        };
        let mut text = String::new();
        DovyInto { all: shapes, shape: &shapes.root, out: &mut text }.deserialize(d)?;
        if let Some(f) = check {
            let wrong = f.call(0, |w| w.str(&text), |r| r.str().to_string());
            if !wrong.is_empty() {
                return Err(D::Error::custom(wrong));
            }
        }
        Ok(DovyDoc { text, shapes })
    }
}
"#;

/// The leaves of the bridge, from the LLVM code Rust's compiler made of it:
/// the `dovyrs_leaf_` functions that call nothing, so cannot panic, have no
/// loop, so are done in a moment, are short, and keep nothing on the stack. Such a
/// function runs on the fiber's own stack, like a Dovy function.
fn leaves(code: &str) -> std::collections::BTreeSet<String> {
    let mut out = std::collections::BTreeSet::new();
    let mut at: Option<(String, bool, Vec<String>)> = None;
    let mut size = 0;
    for l in code.lines() {
        if l.starts_with("define ") {
            size = 0;
            at = l.split_once("@dovyrs_leaf_").and_then(|(_, r)| r.split_once('(')).map(|(n, _)| {
                (format!("dovyrs_leaf_{n}"), true, vec!["start".to_string()])
            });
            continue;
        }
        let Some((name, plain, blocks)) = &mut at else { continue };
        if l == "}" {
            if *plain && size <= 100 {
                out.insert(name.clone());
            }
            at = None;
            continue;
        }
        if !l.starts_with(' ') {
            if let Some((b, _)) = l.split_once(':') {
                blocks.push(b.trim_matches('"').to_string());
            }
            continue;
        }
        size += 1;
        let words = || l.split(|c: char| c.is_whitespace() || c == ',');
        let calls = words().any(|w| w == "call") && !l.contains("@llvm.");
        let other = words().any(|w| ["invoke", "alloca", "callbr", "indirectbr", "asm", "resume"].contains(&w));
        // A branch to a block already seen closes a loop.
        let back = l.split("label %").skip(1).any(|r| {
            let to = r.trim_start_matches('"').split(|c: char| c == '"' || c == ',' || c.is_whitespace()).next().unwrap_or("");
            blocks.iter().any(|b| b == to)
        });
        *plain &= !calls && !other && !back;
    }
    out
}

/// The bridge functions left out: those that `rustc`'s messages in the
/// file `errors` name, by the lines of the `lib.rs` written last, and those
/// of the times before, kept in `refused.txt`.
/// Once the bridge is built (`again`), those kept are all there are.
fn refused(out: &str, errors: Option<&str>, again: bool) -> Result<BTreeMap<String, String>, String> {
    let kept = format!("{out}/refused.txt");
    let Some(errors) = errors else {
        if again {
            let all = std::fs::read_to_string(&kept).unwrap_or_default();
            return Ok(all.lines().filter_map(|l| l.split_once(' ')).map(|(s, w)| (s.to_string(), w.to_string())).collect());
        }
        let _ = std::fs::remove_file(&kept);
        return Ok(BTreeMap::new());
    };
    let read = |p: &str| std::fs::read_to_string(p).map_err(|e| format!("cannot read {p}: {e}"));
    let before = std::fs::read_to_string(&kept).unwrap_or_default();
    let mut all: BTreeMap<String, String> =
        before.lines().filter_map(|l| l.split_once(' ')).map(|(s, w)| (s.to_string(), w.to_string())).collect();
    let code = read(&format!("{out}/lib.rs"))?;
    let code: Vec<&str> = code.lines().collect();
    let mut message: Option<String> = None;
    for l in read(errors)?.lines() {
        if l.starts_with("error") {
            message = l.split_once(": ").map(|(_, m)| m.to_string());
        } else if l.starts_with("warning") {
            message = None;
        } else if let Some(at) = l.trim_start().strip_prefix("--> src").and_then(|r| r[1..].strip_prefix("lib.rs:")) {
            let line: usize = at.split(':').next().and_then(|n| n.parse().ok()).unwrap_or(0);
            // Up to the function's first line, and not out of it.
            let start = code[..line.min(code.len())].iter().rev().take_while(|l| **l != "}").find_map(|l| l.strip_prefix("pub extern \"C\" fn "));
            if let (Some(m), Some(f)) = (message.take(), start) {
                let sym = f.split('(').next().unwrap_or("").to_string();
                all.entry(sym).or_insert(format!("the Rust compiler refuses the call: {m}"));
            }
        }
    }
    let text: String = all.iter().map(|(s, w)| format!("{s} {w}\n")).collect();
    std::fs::write(&kept, text).map_err(|e| format!("cannot write {kept}: {e}"))?;
    Ok(all)
}

/// Makes every symbol of the WebAssembly object `path` its own, except the
/// bridge's functions (`dovyrs_*`): the program's other Rust code has some
/// by the same names. The flags of a symbol are the byte after its kind, in
/// the table of the section `linking`.
fn hide(path: &str) -> Result<(), String> {
    fn number(b: &[u8], at: &mut usize) -> Option<usize> {
        let (mut v, mut shift) = (0usize, 0);
        loop {
            let c = *b.get(*at)?;
            *at += 1;
            v |= usize::from(c & 127) << shift;
            shift += 7;
            if c & 128 == 0 {
                return Some(v);
            }
        }
    }
    fn table(b: &mut [u8], mut at: usize) -> Option<()> {
        const WEAK: u8 = 1;
        const LOCAL: u8 = 2;
        const UNDEFINED: usize = 16;
        const EXPORTED: u8 = 32;
        const NAMED: usize = 64;
        for _ in 0..number(b, &mut at)? {
            let kind = *b.get(at)?;
            at += 1;
            let flags_at = at;
            let flags = number(b, &mut at)?;
            let defined = flags & UNDEFINED == 0;
            let mut name = Vec::new();
            let mut named = |b: &[u8], at: &mut usize| {
                let n = number(b, at)?;
                name = b.get(*at..*at + n)?.to_vec();
                *at += n;
                Some(())
            };
            match kind {
                1 => {
                    named(b, &mut at)?;
                    if defined {
                        (0..3).try_for_each(|_| number(b, &mut at).map(|_| ()))?;
                    }
                }
                3 => {
                    number(b, &mut at)?;
                    continue;
                }
                _ => {
                    number(b, &mut at)?;
                    if defined || flags & NAMED != 0 {
                        named(b, &mut at)?;
                    }
                }
            }
            if defined {
                b[flags_at] &= !EXPORTED;
                if !name.starts_with(b"dovyrs_") {
                    b[flags_at] = b[flags_at] & !WEAK | LOCAL;
                }
            }
        }
        Some(())
    }
    fn sections(b: &mut [u8]) -> Option<()> {
        let mut at = 8;
        while at < b.len() {
            let kind = b[at];
            at += 1;
            let size = number(b, &mut at)?;
            let end = at + size;
            if kind == 0 {
                let mut p = at;
                let n = number(b, &mut p)?;
                if b.get(p..p + n)? == b"linking" {
                    p += n;
                    number(b, &mut p)?;
                    while p < end {
                        let part = b[p];
                        p += 1;
                        let size = number(b, &mut p)?;
                        if part == 8 {
                            table(b, p)?;
                        }
                        p += size;
                    }
                }
            }
            at = end;
        }
        Some(())
    }
    let mut b = std::fs::read(path).map_err(|e| format!("cannot read {path}: {e}"))?;
    sections(&mut b).ok_or_else(|| format!("{path} is not an object the linker made"))?;
    std::fs::write(path, b).map_err(|e| format!("cannot write {path}: {e}"))
}

fn run() -> Result<(), String> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if let [hidden, path] = args.as_slice() {
        if hidden == "-hide" {
            return hide(path);
        }
    }
    let mut out = None;
    // Each module to bind: its path, its package and its crate's JSON.
    let mut targets: Vec<(String, String, String)> = Vec::new();
    let mut instances: Vec<(String, String)> = Vec::new();
    let mut uses: Vec<(String, String)> = Vec::new();
    let mut errors = None;
    let mut built: Option<String> = None;
    let mut tokio = None;
    let mut serde: Option<String> = None;
    let mut i = 0;
    while i < args.len() {
        if args[i] == "-refused" {
            errors = args.get(i + 1).cloned();
            i += 2;
            continue;
        }
        if args[i] == "-built" {
            let ll = args.get(i + 1).cloned().unwrap_or_default();
            built = Some(std::fs::read_to_string(&ll).map_err(|e| format!("cannot read {ll}: {e}"))?);
            i += 2;
            continue;
        }
        if args[i] == "-serde" {
            serde = args.get(i + 1).cloned();
            i += 2;
            continue;
        }
        if args[i] == "-tokio" {
            tokio = args.get(i + 1).cloned();
            i += 2;
            continue;
        }
        if args[i] == "-out" {
            out = args.get(i + 1).cloned();
            i += 2;
            continue;
        }
        // `-use PACKAGE=largest<Int>`: a generic function at Dovy's types.
        if args[i] == "-use" {
            let given = args.get(i + 1).cloned().unwrap_or_default();
            let (p, t) = given.split_once('=').ok_or("give -use PACKAGE=FUNCTION<TYPES>")?;
            uses.push((p.to_string(), t.to_string()));
            i += 2;
            continue;
        }
        if args[i] == "-instance" {
            let given = args.get(i + 1).cloned().unwrap_or_default();
            let (c, t) = given.split_once('=').ok_or("give -instance CRATE=TYPE")?;
            // `IntStack = Stack<i64>` holds a `=` of its own.
            instances.push((c.to_string(), t.trim().to_string()));
            i += 2;
            continue;
        }
        let mut parts = args[i].splitn(3, '=');
        let (Some(path), Some(package), Some(json)) = (parts.next(), parts.next(), parts.next()) else {
            return Err(format!("expected `path=package=json`, not `{}`", args[i]));
        };
        targets.push((path.to_string(), package.to_string(), json.to_string()));
        i += 1;
    }
    let out = out.ok_or("give -out DIR")?;
    let mut g = Gen {
        docs: Vec::new(),
        owner: Vec::new(),
        kinds: Vec::new(),
        traits: Vec::new(),
        rust: String::new(),
        count: 0,
        refused: refused(&out, errors.as_deref(), built.is_some())?,
        leaves: built.as_deref().map(leaves).unwrap_or_default(),
        out: BTreeMap::new(),
        helpers: String::new(),
        serde: serde.is_some(),
        types: Vec::new(),
        open: None,
        uses,
        generics: String::new(),
        groups: BTreeMap::new(),
        aliases: Vec::new(),
        this: None,
        steps: false,
    };
    // The modules of one crate share its types, which are written in the
    // package of the first of them.
    let mut doc_of: Vec<usize> = Vec::new();
    for (path, package, json) in &targets {
        let key = path.split("::").next().unwrap_or("");
        let d = match g.docs.iter().position(|d| d.path == *json && d.key == key) {
            Some(d) => d,
            None => {
                let text = std::fs::read_to_string(json).map_err(|e| format!("cannot read {json}: {e}"))?;
                g.docs.push(Doc::new(json, parse(&text)?, key));
                g.owner.push(package.clone());
                g.docs.len() - 1
            }
        };
        doc_of.push(d);
        g.out.entry(package.clone()).or_default();
    }
    let mut heads: BTreeMap<String, String> = BTreeMap::new();
    // The names other modules of a crate give its types.
    let mut shown: Vec<(String, usize, String)> = Vec::new();
    let none: BTreeMap<String, Json> = BTreeMap::new();

    // The types the program lists, first: they name their classes.
    let mut functions: Vec<(usize, String, Json, BTreeMap<String, Json>, String)> = Vec::new();
    for (key, text) in &instances {
        let Some(d) = g.docs.iter().position(|d| d.key == *key) else { continue };
        let wrong = |e: String| format!("[rust-instances] `{key}`: `{text}`: {e}");
        let (alias, what) = match text.split_once('=') {
            Some((a, t)) => (Some(a.trim().to_string()), t.trim()),
            None => (None, text.as_str()),
        };
        let (name, _) = what.split_once('<').ok_or_else(|| wrong("give its types, such as `Stack<i64>`".into()))?;
        let public = g.docs[d].public.clone();
        let full = |n: &str| public.iter().find(|(_, p)| p.split_once("::").is_some_and(|(_, r)| r == n) || last(p) == n).map(|(id, _)| id.clone());
        let known = |n: &str| {
            full(n).map(|id| Json::Obj(vec![("path".into(), Json::Str(last(n).into())), ("id".into(), Json::Str(id))]))
        };
        let id = full(name.trim()).ok_or_else(|| wrong(format!("the crate has no public item `{}`", name.trim())))?;
        let t = written(what, &known).map_err(wrong)?;
        let args: Vec<Json> = t.get("resolved_path").map(type_args).unwrap_or_default().into_iter().cloned().collect();
        let it = g.docs[d].item(&id).cloned().unwrap_or(Json::Null);
        let shown_args: Vec<String> = args.iter().map(show).collect();
        if let Some(f) = it.get("inner").and_then(|i| i.get("function")) {
            let mut env = BTreeMap::new();
            let named = list(f.get("generics").and_then(|g| g.get("params")))
                .iter()
                .filter(|p| p.get("kind").and_then(|k| k.get("type")).is_some_and(|t| !t.get("is_synthetic").is_some_and(Json::bool)))
                .filter_map(|p| p.get("name").and_then(Json::str));
            for (n, a) in named.zip(&args) {
                env.insert(n.to_string(), a.clone());
            }
            let spelled: Result<Vec<String>, String> = args.iter().map(|a| g.spell(d, a)).collect();
            let callee = format!("::{}::<{}>", public[&id], spelled.map_err(wrong)?.join(", "));
            let dn = alias.unwrap_or_else(|| format!("{}_{}", last(name.trim()), instance_name(&shown_args)));
            functions.push((d, dn, it, env, callee));
        } else {
            let named = alias.unwrap_or_else(|| format!("{}_{}", last(name.trim()), instance_name(&shown_args)));
            g.kind(d, &id, &args, Some(&named)).map_err(wrong)?;
        }
    }

    for ((path, package, _), d) in targets.iter().zip(&doc_of) {
        let d = *d;
        let m = g.docs[d].module(path).map_err(|e| format!("`import rust \"{path}\"`: {e}"))?.clone();
        heads.insert(package.clone(), m.get("docs").and_then(Json::str).unwrap_or("").trim().to_string());
        let mut found = Vec::new();
        g.docs[d].members(&m, &mut found, &mut Vec::new());
        let mut found: Vec<(String, Json)> = found.into_iter().map(|(n, it)| (n, it.clone())).collect();
        found.sort_by(|a, b| a.0.cmp(&b.0));
        // The types first, so that a function never takes a type's name.
        for (name, it) in &found {
            let id = it.get("id").map(Json::id).unwrap_or_default();
            let Some((kind, body)) = it.get("inner").and_then(Json::variant) else { continue };
            let done = match kind {
                "struct" | "enum" if g.group(d, &id).is_some() => {
                    let k = g.groups[&(d, id.clone())].unwrap_or(0);
                    shown.push((package.clone(), k, name.clone()));
                    Ok(())
                }
                "struct" | "enum" | "union" => g.kind(d, &id, &[], None).map(|k| shown.push((package.clone(), k, name.clone()))),
                "type_alias" | "typedef" => {
                    // An alias of an instance of the crate's own types
                    // names its class; another needs no name of its own.
                    let t = body.get("type").cloned().unwrap_or(Json::Null);
                    let target = t.get("resolved_path").map(|rp| (rp.get("id").map(Json::id).unwrap_or_default(), type_args(rp)));
                    match target {
                        Some((id, args)) if !args.is_empty() && g.docs[d].item(&id).is_some_and(|i| i.get("inner").is_some_and(|i| i.get("struct").is_some() || i.get("enum").is_some())) => {
                            let args: Vec<Json> = args.into_iter().cloned().collect();
                            g.kind(d, &id, &args, Some(&dovy_name(name))).map(|k| shown.push((package.clone(), k, name.clone())))
                        }
                        _ => Ok(()),
                    }
                }
                "trait" => {
                    if let Some(why) = g.trait_of(d, &id).and_then(|t| g.traits[t].closed.clone()) {
                        g.out.get_mut(package).unwrap().unbound.push((name.clone(), why));
                    }
                    Ok(())
                }
                _ => Ok(()),
            };
            if let Err(why) = done {
                g.out.get_mut(package).unwrap().unbound.push((name.clone(), why));
            }
        }
        for (name, it) in &found {
            let Some((kind, body)) = it.get("inner").and_then(Json::variant) else { continue };
            let done = match kind {
                "function" => match g.function(d, name, it, &none, format!("::{path}::{name}"), false) {
                    Ok(f) => Ok(g.emit(&f, None, package)),
                    Err(why) if why.starts_with("a generic function:") => {
                        g.template(d, name, it, &none, &format!("::{path}::{name}"), false, None, package).map_err(|_| why)
                    }
                    Err(why) => Err(why),
                },
                "constant" => {
                    let t = body.get("type").cloned().unwrap_or(Json::Null);
                    g.constant(d, &dovy_name(name), &t, &format!("::{path}::{name}"), it, None, package)
                }
                "static" if !body.get("is_mutable").is_some_and(Json::bool) => {
                    let t = body.get("type").cloned().unwrap_or(Json::Null);
                    g.constant(d, &dovy_name(name), &t, &format!("&::{path}::{name}"), it, None, package)
                }
                "struct" | "enum" | "union" | "type_alias" | "typedef" | "trait" | "module" => continue,
                "use" | "import" => {
                    let from = body.get("source").and_then(Json::str).unwrap_or("another crate");
                    Err(format!("an item of another crate (`{from}`): add that crate and import it"))
                }
                "macro" | "proc_macro" => Err("a macro".into()),
                other => Err(format!("a {}", other.replace('_', " "))),
            };
            match done {
                Ok(text) => g.out.get_mut(package).unwrap().funcs.push_str(&text),
                Err(why) => g.out.get_mut(package).unwrap().unbound.push((name.clone(), why)),
            }
        }
    }
    for (d, name, it, env, callee) in functions {
        let package = g.owner[d].clone();
        let f = g.function(d, &name, &it, &env, callee, false).map_err(|e| format!("[rust-instances] `{name}`: {e}"))?;
        let text = g.emit(&f, None, &package);
        g.out.get_mut(&package).unwrap().funcs.push_str(&text);
    }
    // The types met, each with its members, which may meet others.
    let mut k = 0;
    while k < g.kinds.len() {
        g.emit_kind(k);
        k += 1;
    }

    for (name, k) in g.aliases.clone() {
        let k = &g.kinds[k];
        let _ = writeln!(g.out.entry(k.package.clone()).or_default().types, "pub type {name} = {}\n", k.name);
    }

    let write = |path: String, text: &str| -> Result<(), String> {
        if std::fs::read_to_string(&path).is_ok_and(|t| t == text) {
            return Ok(());
        }
        std::fs::write(&path, text).map_err(|e| format!("cannot write {path}: {e}"))
    };
    write(format!("{out}/lib.rs"), &format!("{PRELUDE}{}{RUNTIME}{}\n{}{}", enter(tokio.as_deref()), serde.map(|s| SERDE.replace("SERDE", &s)).unwrap_or_default(), g.helpers, g.rust))?;
    write(format!("{out}/generics.txt"), &g.generics)?;
    for (path, package, _) in &targets {
        let p = &g.out[package];
        let mut d = String::new();
        let _ = writeln!(d, "// Generated by the bridge generator of `import rust` (chapter 15.4): the Rust module `{path}`.");
        let _ = writeln!(d, "// Do not edit: it is made again when the crate or its version changes.");
        if !heads[package].is_empty() {
            d.push_str("//\n");
            for l in heads[package].lines() {
                let _ = writeln!(d, "{}", format!("// {l}").trim_end());
            }
        }
        d.push_str("\nimport rustbridge\n");
        let code = format!("{}\n{}", p.funcs, p.types);
        if code.contains("BigInt") {
            d.push_str("import math.{BigInt}\n");
        }
        let mut others: Vec<&String> = g.owner.iter().filter(|o| *o != package && code.contains(&format!("{o}."))).collect();
        others.dedup();
        for o in others {
            let _ = writeln!(d, "import {o}");
        }
        // Types of the module written in another's package.
        let mut again: Vec<(String, String)> = shown
            .iter()
            .filter(|(pk, k, _)| pk == package && g.kinds[*k].package != *package)
            .map(|(_, k, n)| {
                let x = &g.kinds[*k];
                let alias = g.aliases.iter().find(|(a, of)| of == k && *a == dovy_name(n)).map(|(a, _)| a.clone());
                (x.package.clone(), alias.unwrap_or_else(|| if x.base.is_empty() { x.name.clone() } else { x.base.clone() }))
            })
            .collect();
        again.sort();
        again.dedup();
        for (o, n) in again {
            let _ = writeln!(d, "pub import {o}.{{{n}}}");
        }
        d.push_str(&code);
        d.push_str("// --- The bridge: C functions of the Rust library ---\n\n");
        d.push_str(&p.foreign);
        if !p.unbound.is_empty() {
            let mut unbound = p.unbound.clone();
            unbound.sort();
            unbound.dedup();
            d.push_str("\n// Not bound yet:\n");
            for (n, why) in &unbound {
                let _ = writeln!(d, "// - `{n}`: {why}");
            }
        }
        write(format!("{out}/{package}.dovy"), &d)?;
    }
    Ok(())
}

fn main() {
    if let Err(e) = run() {
        eprintln!("{e}");
        std::process::exit(1);
    }
}
