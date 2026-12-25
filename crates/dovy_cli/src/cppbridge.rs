// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! `import cpp "shapes.hpp" as shapes` (chapter 15.6): clang++ reads the
//! header, and the classes and functions it declares itself (not those of
//! the headers it includes) are bound through `extern "C"` shims, compiled
//! with clang++ into one object per header, and a Dovy package that calls
//! them. The subset: classes with their public constructors, methods and
//! static functions, deleted when Dovy no longer reaches them (`Closeable`);
//! free functions; numbers, `bool`, `std::string`, `const char*`,
//! `std::vector` of numbers or strings, the bound classes (by value, by
//! reference or by pointer as parameters; by value or `std::unique_ptr` as
//! results; a `std::unique_ptr` parameter takes the object from Dovy),
//! operators as the methods of Dovy's operator traits, `std::map` and
//! `std::unordered_map` as `Map`s. A namespace's names are bound without
//! it, and `import cpp "x.hpp::ns"` is a package of one namespace's names.
//! Each binding is an `unsafe` function, as a C function is: the compiler
//! cannot check what the C++ code does. What it throws is an `Err`
//! (`CppError`). Anything else is listed, with
//! why, at the end of the package. The bindings are kept in
//! `target/<profile>/cpp/` and made again only when the header or a file
//! it includes changes. compiler/src/driver/cppbridge.dovy does the same.

use std::collections::HashMap;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::process::Command;

use dovy_syntax::ast::ForeignImport;

use crate::project::{File, Unit};

/// Changing how bindings are written makes every cached one stale.
const GENERATOR: &str = concat!("dovy-cppbridge 5 ", env!("CARGO_PKG_VERSION"));

/// What a C++ type is to the bindings.
#[derive(Debug, Clone, PartialEq)]
enum Ty {
    Unit,
    /// An integer of any width, as `Int`; the shim converts.
    Int,
    Bool,
    /// `double` or `float`, as `f64`.
    Float,
    /// `std::string`, `std::string_view` or `const char*`.
    Str,
    /// `const char*` in C++, as a parameter (the shim keeps the string).
    CStr,
    Ints,
    Floats,
    Strs,
    /// A bound class: how C++ takes or gives it.
    Class(String, Pass),
    /// A bound enum, by its Dovy name.
    Enum(String),
    /// A `std::function` parameter: a `shared` Dovy function.
    Func(Box<Sig>),
    /// `std::optional<T>` of a number, a `Bool`, a string, an enum or a
    /// bound class.
    Opt(Box<Ty>),
    /// `std::vector` of a bound class, or (`true`) of `std::shared_ptr`s of
    /// one.
    Objs(String, bool),
    /// `std::map` or `std::unordered_map` of a number, a `Bool`, a string or
    /// an enum to one of those or a bound class.
    Map(Box<Ty>, Box<Ty>),
}

/// The type of a callback: its parameters' and its result's types, each
/// a number, a `Bool`, a string or a bound enum.
#[derive(Debug, Clone, PartialEq)]
struct Sig {
    params: Vec<Ty>,
    ret: Ty,
}

impl Sig {
    /// `shared (Int, String) -> Bool`.
    fn dovy(&self) -> String {
        let ps: Vec<String> = self.params.iter().map(Ty::dovy).collect();
        format!("shared ({}) -> {}", ps.join(", "), self.ret.dovy())
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Pass {
    Value,
    Ref,
    Ptr,
    Unique,
    Shared,
}

impl Ty {
    fn dovy(&self) -> String {
        match self {
            Ty::Unit => "Unit".into(),
            Ty::Int => "Int".into(),
            Ty::Bool => "Bool".into(),
            Ty::Float => "f64".into(),
            Ty::Str | Ty::CStr => "String".into(),
            Ty::Ints => "List<Int>".into(),
            Ty::Floats => "List<f64>".into(),
            Ty::Strs => "List<String>".into(),
            Ty::Class(n, _) | Ty::Enum(n) => n.clone(),
            Ty::Func(s) => s.dovy(),
            Ty::Opt(t) => format!("{}?", t.dovy()),
            Ty::Objs(c, _) => format!("List<{c}>"),
            Ty::Map(k, v) => format!("Map<{}, {}>", k.dovy(), v.dovy()),
        }
    }
}

/// The list a map's keys or values cross as.
fn list_ty(t: &Ty) -> Ty {
    match t {
        Ty::Float => Ty::Floats,
        Ty::Str => Ty::Strs,
        Ty::Class(c, Pass::Shared) => Ty::Objs(c.clone(), true),
        Ty::Class(c, _) => Ty::Objs(c.clone(), false),
        _ => Ty::Ints,
    }
}

/// A template's arguments, split at the commas outside brackets.
fn split_args(s: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut depth = 0;
    let mut start = 0;
    for (i, c) in s.bytes().enumerate() {
        match c {
            b'<' | b'(' => depth += 1,
            b'>' | b')' => depth -= 1,
            b',' if depth == 0 => {
                out.push(s[start..i].trim().to_string());
                start = i + 1;
            }
            _ => {}
        }
    }
    let last = s[start..].trim();
    if !last.is_empty() {
        out.push(last.to_string());
    }
    out
}

const INTS: [&str; 30] = [
    "int",
    "long",
    "long long",
    "short",
    "unsigned int",
    "unsigned",
    "unsigned long",
    "unsigned long long",
    "unsigned short",
    "signed char",
    "unsigned char",
    "size_t",
    "std::size_t",
    "ptrdiff_t",
    "std::ptrdiff_t",
    "int8_t",
    "int16_t",
    "int32_t",
    "int64_t",
    "uint8_t",
    "uint16_t",
    "uint32_t",
    "uint64_t",
    "std::int8_t",
    "std::int16_t",
    "std::int32_t",
    "std::int64_t",
    "std::uint8_t",
    "std::uint32_t",
    "std::uint64_t",
];

const STRINGS: [&str; 5] =
    ["std::string", "std::basic_string<char>", "std::__cxx11::basic_string<char>", "string", "std::string_view"];

/// The names signatures can use: each spelling of a bound class or enum
/// (its full name, its own name, an alias) with its Dovy name.
#[derive(Default, Clone)]
struct Index {
    classes: Vec<(String, String)>,
    enums: Vec<(String, String)>,
    /// The namespace of the declaration being read, `geo::inner::`: a name
    /// is looked up in it and the namespaces around it first, as C++ does.
    ns: String,
}

impl Index {
    /// The spellings `n` may stand for, the innermost namespace first.
    fn candidates(&self, n: &str) -> Vec<String> {
        let mut out = Vec::new();
        let mut ns = self.ns.as_str();
        while !ns.is_empty() {
            out.push(format!("{ns}{n}"));
            let inner = &ns[..ns.len() - 2];
            ns = inner.rfind("::").map_or("", |i| &inner[..i + 2]);
        }
        out.push(n.to_string());
        out
    }

    fn class(&self, n: &str) -> Option<String> {
        self.candidates(n).iter().find_map(|c| self.classes.iter().find(|(s, _)| s == c).map(|(_, d)| d.clone()))
    }

    fn enumeration(&self, n: &str) -> Option<String> {
        self.candidates(n).iter().find_map(|c| self.enums.iter().find(|(s, _)| s == c).map(|(_, d)| d.clone()))
    }

    /// This index, reading a declaration of the namespace `ns`.
    fn within(&self, ns: &str) -> Index {
        Index { classes: self.classes.clone(), enums: self.enums.clone(), ns: ns.to_string() }
    }
}

/// The namespace of a full name, `geo::` for `geo::Box<int>`.
fn namespace_of(full: &str) -> String {
    let bare = full.split('<').next().unwrap_or(full);
    bare.rfind("::").map_or(String::new(), |i| bare[..i + 2].to_string())
}

/// The type a qualType names, for a parameter (`param`) or a result.
fn ty_of(q: &str, idx: &Index, param: bool) -> Result<Ty, String> {
    let mut t = q.trim().to_string();
    let constant = t.starts_with("const ");
    if constant {
        t = t["const ".len()..].trim().to_string();
    }
    let mut pass = Pass::Value;
    if let Some(s) = t.strip_suffix("&&") {
        // `std::unique_ptr<T> &&` takes the object as by value.
        if !(param && s.trim().starts_with("std::unique_ptr<")) {
            return Err(format!("`{q}`: an rvalue reference ({s}&&) is not bound yet"));
        }
        t = s.trim().to_string();
    } else if let Some(s) = t.strip_suffix('&') {
        t = s.trim().to_string();
        pass = Pass::Ref;
    } else if let Some(s) = t.strip_suffix('*') {
        t = s.trim().to_string();
        pass = Pass::Ptr;
    }
    if let Some(s) = t.strip_suffix(" const") {
        t = s.trim().to_string();
    }
    let base = t.as_str();
    if pass == Pass::Ptr && (base == "char" || base == "const char") {
        if !constant && base == "char" {
            return Err(format!("`{q}`: a `char *` C++ may write to is not bound yet"));
        }
        return Ok(if param { Ty::CStr } else { Ty::Str });
    }
    // A value or a constant reference is read only, so it crosses as one.
    let read_only = pass == Pass::Value || (pass == Pass::Ref && constant);
    if let Some(inner) = base.strip_prefix("std::unique_ptr<").and_then(|r| r.strip_suffix('>')) {
        return match idx.class(inner.trim()) {
            Some(c) if pass == Pass::Value => Ok(Ty::Class(c, Pass::Unique)),
            _ => Err(format!("`{q}`: a `std::unique_ptr` of a bound class is bound, by value")),
        };
    }
    if let Some(inner) = base.strip_prefix("std::shared_ptr<").and_then(|r| r.strip_suffix('>')) {
        return match idx.class(inner.trim()) {
            Some(c) if read_only => Ok(Ty::Class(c, Pass::Shared)),
            _ => Err(format!("`{q}`: a `std::shared_ptr` of a bound class is bound, by value or constant reference")),
        };
    }
    if let Some(inner) = base.strip_prefix("std::function<").and_then(|r| r.strip_suffix('>')) {
        if !param || !read_only {
            return Err(format!("`{q}`: a `std::function` is bound as a parameter, by value or constant reference"));
        }
        return sig_of(inner, idx).map(|s| Ty::Func(Box::new(s))).map_err(|e| format!("`{q}`: {e}"));
    }
    if let Some(inner) = base.strip_prefix("std::optional<").and_then(|r| r.strip_suffix('>')) {
        if !read_only {
            return Err(format!("`{q}`: a `std::optional` is bound by value or constant reference"));
        }
        return match ty_of(inner, idx, param) {
            Ok(t @ (Ty::Int | Ty::Bool | Ty::Float | Ty::Str | Ty::Enum(_) | Ty::Class(_, Pass::Value))) => {
                Ok(Ty::Opt(Box::new(t)))
            }
            _ => Err(format!(
                "`{q}`: a `std::optional` of a number, a `bool`, a string, an enum or a bound class is bound"
            )),
        };
    }
    for what in ["std::map", "std::unordered_map"] {
        let Some(inner) = base.strip_prefix(what).and_then(|r| r.strip_prefix('<')).and_then(|r| r.strip_suffix('>'))
        else {
            continue;
        };
        let bad = || {
            format!(
                "`{q}`: a `{what}` of numbers, `bool`s, strings or enums to those or to bound classes is bound, by value or constant reference"
            )
        };
        let args = split_args(inner);
        if !read_only || args.len() < 2 {
            return Err(bad());
        }
        let plain = |a: &str| !a.contains("char") && !a.contains("string_view");
        let k = match ty_of(&args[0], idx, true) {
            Ok(t @ (Ty::Int | Ty::Bool | Ty::Enum(_))) => t,
            Ok(Ty::Str) if plain(&args[0]) => Ty::Str,
            _ => return Err(bad()),
        };
        let v = match ty_of(&args[1], idx, true) {
            Ok(t @ (Ty::Int | Ty::Bool | Ty::Float | Ty::Enum(_) | Ty::Class(_, Pass::Value | Pass::Shared))) => t,
            Ok(Ty::Str) if plain(&args[1]) => Ty::Str,
            _ => return Err(bad()),
        };
        return Ok(Ty::Map(Box::new(k), Box::new(v)));
    }
    if let Some(c) = idx.class(base) {
        if !param && pass != Pass::Value {
            return Err(format!("`{q}`: a reference or pointer result is not bound: who owns it is not known"));
        }
        return Ok(Ty::Class(c, pass));
    }
    if let Some(e) = idx.enumeration(base) {
        if !read_only {
            return Err(format!("`{q}`: a pointer or a reference C++ may write to is not bound yet"));
        }
        return Ok(Ty::Enum(e));
    }
    // Numbers, strings and vectors cross by value.
    if !read_only {
        return Err(format!("`{q}`: a pointer or a reference C++ may write to is not bound yet"));
    }
    if base == "void" {
        return if param { Err("`void` as a parameter".into()) } else { Ok(Ty::Unit) };
    }
    if base == "bool" {
        return Ok(Ty::Bool);
    }
    if base == "double" || base == "float" {
        return Ok(Ty::Float);
    }
    if INTS.contains(&base) {
        return Ok(Ty::Int);
    }
    if STRINGS.contains(&base) {
        return Ok(Ty::Str);
    }
    if let Some(inner) = base
        .strip_prefix("std::vector<")
        .and_then(|r| r.strip_suffix('>'))
        .map(|i| i.split(", std::allocator").next().unwrap_or(i).trim())
    {
        if inner == "double" || inner == "float" {
            return Ok(Ty::Floats);
        }
        if INTS.contains(&inner) {
            return Ok(Ty::Ints);
        }
        if STRINGS.contains(&inner) {
            return Ok(Ty::Strs);
        }
        if let Some(c) = idx.class(inner) {
            return Ok(Ty::Objs(c, false));
        }
        if let Some(c) =
            inner.strip_prefix("std::shared_ptr<").and_then(|r| r.strip_suffix('>')).and_then(|i| idx.class(i.trim()))
        {
            return Ok(Ty::Objs(c, true));
        }
        return Err(format!("`{q}`: a `std::vector` of numbers, strings or bound classes is bound, not of `{inner}`"));
    }
    Err(format!("`{q}` is not bound yet"))
}

/// The result and the parameters of a function type, `int (int, double)`,
/// split at the commas outside brackets.
fn split_sig(s: &str) -> Option<(String, Vec<String>)> {
    let t = s.trim();
    let b = t.as_bytes();
    if b.last() != Some(&b')') {
        return None;
    }
    let mut depth = 0;
    let mut open = None;
    for i in (0..b.len()).rev() {
        match b[i] {
            b')' => depth += 1,
            b'(' => {
                depth -= 1;
                if depth == 0 {
                    open = Some(i);
                    break;
                }
            }
            _ => {}
        }
    }
    let open = open?;
    let ret = t[..open].trim().to_string();
    let inside = &t[open + 1..t.len() - 1];
    let mut params = Vec::new();
    let mut depth = 0;
    let mut start = 0;
    for (i, c) in inside.bytes().enumerate() {
        match c {
            b'<' | b'(' => depth += 1,
            b'>' | b')' => depth -= 1,
            b',' if depth == 0 => {
                params.push(inside[start..i].trim().to_string());
                start = i + 1;
            }
            _ => {}
        }
    }
    let last = inside[start..].trim();
    if !last.is_empty() && last != "void" {
        params.push(last.to_string());
    }
    Some((ret, params))
}

/// The type a callback may take (`param`) or give: a number, a `Bool`, a
/// string or a bound enum, and nothing as a result.
fn cb_ty(q: &str, idx: &Index, param: bool) -> Result<Ty, String> {
    match ty_of(q, idx, param)? {
        t @ (Ty::Int | Ty::Bool | Ty::Float | Ty::Enum(_)) => Ok(t),
        Ty::Unit if !param => Ok(Ty::Unit),
        Ty::Str | Ty::CStr if param => Ok(Ty::Str),
        Ty::Str if !q.contains("char") && !q.contains("string_view") && !q.contains('&') => Ok(Ty::Str),
        _ => Err(format!("a callback cannot take or give `{q}` yet")),
    }
}

/// The callback type `std::function<s>` holds.
fn sig_of(s: &str, idx: &Index) -> Result<Sig, String> {
    let (ret, params) = split_sig(s).ok_or_else(|| "not a function type".to_string())?;
    let mut ps = Vec::new();
    for p in &params {
        ps.push(cb_ty(p, idx, true)?);
    }
    Ok(Sig { params: ps, ret: cb_ty(&ret, idx, false)? })
}

/// The result type of a function's qualType, `int (int, int) const`.
fn result_of(q: &str) -> &str {
    let mut end = q.trim_end();
    loop {
        let before = end;
        for suffix in [" const", " noexcept", " volatile", " &&", " &"] {
            if let Some(s) = end.strip_suffix(suffix) {
                end = s.trim_end();
            }
        }
        if before == end {
            break;
        }
    }
    let bytes = end.as_bytes();
    if bytes.last() != Some(&b')') {
        return q;
    }
    let mut depth = 0;
    for i in (0..bytes.len()).rev() {
        match bytes[i] {
            b')' => depth += 1,
            b'(' => {
                depth -= 1;
                if depth == 0 {
                    return end[..i].trim();
                }
            }
            _ => {}
        }
    }
    q
}

const DOVY_KEYWORDS: [&str; 40] = [
    "fun", "let", "var", "if", "else", "for", "while", "return", "class", "value", "enum", "trait", "match", "import",
    "pub", "in", "is", "as", "true", "false", "null", "use", "async", "await", "static", "shared", "type", "unsafe",
    "break", "continue", "loop", "when", "then", "not", "and", "or", "self", "super", "internal", "private",
];

fn dovy_name(n: &str) -> String {
    if DOVY_KEYWORDS.contains(&n) { format!("{n}_") } else { n.to_string() }
}

/// The Dovy name of a template's instance: its name and each argument's
/// words capitalized, `BoxInt` for `Box<int>`, `PairStringDouble` for
/// `Pair<std::string, double>`.
fn instance_name(name: &str, args: &[String]) -> String {
    let mut out = name.to_string();
    for a in args {
        for w in a.split(|c: char| !c.is_ascii_alphanumeric()).filter(|w| !w.is_empty() && *w != "std") {
            let mut cs = w.chars();
            if let Some(f) = cs.next() {
                out.push(f.to_ascii_uppercase());
                out.push_str(cs.as_str());
            }
        }
    }
    out
}

/// A function the bindings call: what it is in C++ and in Dovy.
struct Func {
    /// The class it belongs to, for a member.
    class: Option<String>,
    /// How C++ names it: `geo::add`, `geo::twice<int>`, or the method's name.
    cpp: String,
    /// Its Dovy name, made unique among its overloads.
    name: String,
    params: Vec<(String, Ty)>,
    /// Each parameter's type as C++ writes it.
    cpp_types: Vec<String>,
    ret: Ty,
    kind: Kind,
    /// Whether it may throw (it is not `noexcept`): its binding gives a
    /// `Result`.
    throws: bool,
    /// For an operator: how C++ writes it, and the trait it implements.
    op: Option<Op>,
    /// Its name in its namespace's package, for a free function.
    local: String,
}

/// A C++ operator bound as a method of its left operand's class.
#[derive(Clone)]
struct Op {
    /// `+`, `[]`, `()`.
    sym: String,
    /// Whether C++ declares it outside the class (or as a friend).
    free: bool,
    /// The Dovy trait it implements: `Add`, `Neg`, `Ord`.
    tr: Option<&'static str>,
}

/// The Dovy method and trait of the C++ operator `sym` with `arity`
/// operands, or why it is not bound.
fn op_method(sym: &str, arity: usize) -> Result<(&'static str, Option<&'static str>), String> {
    Ok(match (sym, arity) {
        ("+", 2) => ("add", Some("Add")),
        ("-", 2) => ("sub", Some("Sub")),
        ("*", 2) => ("mul", Some("Mul")),
        ("/", 2) => ("div", Some("Div")),
        ("%", 2) => ("rem", Some("Rem")),
        ("&", 2) => ("bitAnd", Some("BitAnd")),
        ("|", 2) => ("bitOr", Some("BitOr")),
        ("^", 2) => ("bitXor", Some("BitXor")),
        ("<<", 2) => ("shl", Some("Shl")),
        (">>", 2) => ("shr", Some("Shr")),
        ("-", 1) => ("neg", Some("Neg")),
        ("~", 1) => ("bitNot", Some("BitNot")),
        ("<", 2) => ("__less", Some("Ord")),
        ("==", 2) => ("equals", None),
        ("[]", 2) => ("get", None),
        ("()", _) => ("call", None),
        ("+", 1) => return Err("unary `+`: Dovy has none".into()),
        ("!=", 2) => return Err("Dovy's `!=` is `not` of `==` (`equals`)".into()),
        (">" | "<=" | ">=", 2) => return Err("Dovy derives `>`, `<=` and `>=` from `<` (`Ord`)".into()),
        ("<=>", 2) => return Err("`<=>` is not bound: `<` is, as `Ord`".into()),
        ("++" | "--", _) => return Err("Dovy has no `++` or `--`".into()),
        ("&&" | "||" | "!" | ",", _) => return Err("Dovy's `and`, `or`, `not` and `,` are its own".into()),
        ("->" | "->*" | "*" | "&", _) => return Err("a pointer operator".into()),
        _ if sym.ends_with('=') => return Err("an assignment: Dovy's `=` and `+=` are its own".into()),
        _ if sym.starts_with("new") || sym.starts_with("delete") => return Err("memory is C++'s own".into()),
        _ if sym.starts_with('"') => return Err("a user-defined literal".into()),
        _ if sym.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_') => {
            return Err("a conversion".into());
        }
        _ => return Err("this operator is not bound".into()),
    })
}

/// Whether a function's qualType says it throws nothing.
fn nothrow(q: &str) -> bool {
    let t = q.trim_end();
    t.ends_with("noexcept") || t.ends_with("noexcept(true)")
}

impl Func {
    /// Its binding's result type.
    fn ret_dovy(&self) -> String {
        if self.throws { format!("Result<{}, cppbridge.CppError>", self.ret.dovy()) } else { self.ret.dovy() }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Kind {
    Free,
    Ctor,
    Method,
    Static,
}

/// A virtual function of a class, as a Dovy function may override it.
#[derive(Clone)]
struct VMethod {
    /// Its Dovy name, and its C++ one.
    name: String,
    cpp: String,
    params: Vec<(String, Ty)>,
    /// Each parameter's type, and its result's, as C++ writes them.
    cpp_types: Vec<String>,
    ret: Ty,
    ret_cpp: String,
    /// What follows its parameters: `const`, `noexcept`.
    tail: String,
    pure: bool,
    is_final: bool,
    /// Why a Dovy function cannot override it, if one cannot.
    unbound: Option<String>,
}

/// A bound class: its full C++ name (`geo::Box<int>`), its Dovy name, and
/// the Dovy names of the bound classes it derives from publicly.
struct Class {
    full: String,
    name: String,
    bases: Vec<String>,
    /// Its own name in C++, `Box` for `geo::Box<int>`.
    short: String,
    /// Whether it has virtual functions (so `dynamic_cast` reaches it), or
    /// is `final`.
    polymorphic: bool,
    is_final: bool,
    /// The constructors a subclass can call, an implicit one as no
    /// parameters.
    ctors: Vec<Params>,
    /// Its own virtual functions, in order.
    virtuals: Vec<VMethod>,
    /// The virtual functions `implement` overrides, required ones first,
    /// when it has one, and its Dovy name.
    implement: Option<Vec<VMethod>>,
    implement_names: Vec<String>,
    /// Its name in its namespace's package.
    local: String,
}

/// A bound enum and its constants.
struct EnumDef {
    full: String,
    name: String,
    variants: Vec<(String, i64)>,
    local: String,
}

/// The classes, enums and functions of the header, with what is not bound.
#[derive(Default)]
struct Found {
    classes: Vec<Class>,
    enums: Vec<EnumDef>,
    index: Index,
    funcs: Vec<Func>,
    skipped: Vec<(String, String)>,
    /// The callback types, in the order the bindings first use them.
    sigs: Vec<Sig>,
}

impl Found {
    fn full(&self, c: &str) -> String {
        self.classes.iter().find(|k| k.name == c).map_or(c.to_string(), |k| k.full.clone())
    }

    /// The bound classes `c` derives from, nearest first, each once.
    fn ancestors(&self, c: &str) -> Vec<String> {
        let mut out: Vec<String> = Vec::new();
        let mut queue = vec![c.to_string()];
        while !queue.is_empty() {
            let next = queue.remove(0);
            if let Some(k) = self.classes.iter().find(|k| k.name == next) {
                for b in &k.bases {
                    if !out.contains(b) && b != c {
                        out.push(b.clone());
                        queue.push(b.clone());
                    }
                }
            }
        }
        out
    }

    fn class(&self, c: &str) -> Option<&Class> {
        self.classes.iter().find(|k| k.name == c)
    }

    /// The number of the callback type `s`.
    fn sig(&self, s: &Sig) -> usize {
        self.sigs.iter().position(|x| x == s).unwrap_or(0)
    }

    /// The full C++ name of the bound enum `e`.
    fn enum_full(&self, e: &str) -> String {
        self.enums.iter().find(|x| x.name == e).map_or(e.to_string(), |x| x.full.clone())
    }

    /// Whether a bound class derives from `c`: then `c` has a trait.
    fn derived_from(&self, c: &str) -> bool {
        self.classes.iter().any(|k| self.ancestors(&k.name).iter().any(|a| a == c))
    }
}

fn kind(d: &serde_json::Value) -> &str {
    d.get("kind").and_then(|k| k.as_str()).unwrap_or("")
}

fn name(d: &serde_json::Value) -> &str {
    d.get("name").and_then(|k| k.as_str()).unwrap_or("")
}

fn qual(d: &serde_json::Value) -> &str {
    d.get("type").and_then(|t| t.get("qualType")).and_then(|q| q.as_str()).unwrap_or("")
}

/// The type a node names, without the sugar of aliases.
fn desugared(d: &serde_json::Value) -> &str {
    d.get("type").and_then(|t| t.get("desugaredQualType")).and_then(|q| q.as_str()).unwrap_or_else(|| qual(d))
}

fn flag(d: &serde_json::Value, key: &str) -> bool {
    d.get(key).and_then(|b| b.as_bool()) == Some(true)
}

fn inner(d: &serde_json::Value) -> &[serde_json::Value] {
    d.get("inner").and_then(|i| i.as_array()).map_or(&[], |v| v.as_slice())
}

/// The template arguments of an instance, as C++ writes them.
fn template_args(d: &serde_json::Value) -> Vec<String> {
    inner(d)
        .iter()
        .filter(|a| kind(a) == "TemplateArgument")
        .map(|a| {
            if qual(a).is_empty() {
                // A value: a number is written in decimal.
                a.get("value")
                    .and_then(|v| v.as_str().map(String::from).or_else(|| v.as_i64().map(|n| n.to_string())))
                    .unwrap_or_default()
            } else if STRINGS[..4].contains(&qual(a)) {
                // Clang spells `std::string` as what it stands for.
                "std::string".to_string()
            } else {
                qual(a).to_string()
            }
        })
        .collect()
}

/// Follow clang's location `l` into `current`: clang names a file only
/// when it differs from the last one it printed, anywhere in the tree.
fn track(l: Option<&serde_json::Value>, current: &mut String) {
    let Some(l) = l else { return };
    if l.get("spellingLoc").is_some() || l.get("expansionLoc").is_some() {
        track(l.get("spellingLoc"), current);
        track(l.get("expansionLoc"), current);
        return;
    }
    if let Some(f) = l.get("file").and_then(|f| f.as_str()) {
        *current = f.to_string();
    }
}

/// Follow the rest of node `d` after its own location: its range, then
/// its children, in the order clang printed them.
fn track_rest(d: &serde_json::Value, current: &mut String) {
    let range = d.get("range");
    track(range.and_then(|r| r.get("begin")), current);
    track(range.and_then(|r| r.get("end")), current);
    for c in inner(d) {
        track(c.get("loc"), current);
        track_rest(c, current);
    }
}

/// Whether clang's file `f` is the header `header`.
fn is_header(f: &str, header: &str) -> bool {
    let f = f.replace('\\', "/");
    let h = header.replace('\\', "/");
    f == h || f.ends_with(&format!("/{h}"))
}

const OWN_KINDS: [&str; 8] = [
    "CXXRecordDecl",
    "FunctionDecl",
    "FunctionTemplateDecl",
    "ClassTemplateDecl",
    "ClassTemplateSpecializationDecl",
    "EnumDecl",
    "TypeAliasDecl",
    "TypedefDecl",
];

/// The declarations of the header itself, in order, namespaces opened,
/// with their qualified names.
fn own_decls<'a>(
    nodes: &'a [serde_json::Value],
    header: &str,
    prefix: &str,
    current: &mut String,
    out: &mut Vec<(String, &'a serde_json::Value)>,
) {
    for d in nodes {
        track(d.get("loc"), current);
        let own = is_header(current, header);
        let range = d.get("range");
        track(range.and_then(|r| r.get("begin")), current);
        track(range.and_then(|r| r.get("end")), current);
        let k = kind(d);
        // A namespace is walked wherever it opens: the header may reopen
        // one of another file.
        if k == "NamespaceDecl" || k == "LinkageSpecDecl" {
            let ns = if k == "NamespaceDecl" { format!("{prefix}{}::", name(d)) } else { prefix.to_string() };
            own_decls(inner(d), header, &ns, current, out);
            continue;
        }
        if own && OWN_KINDS.contains(&k) {
            out.push((format!("{prefix}{}", name(d)), d));
        }
        for c in inner(d) {
            track(c.get("loc"), current);
            track_rest(c, current);
        }
    }
}

type Params = (Vec<(String, Ty)>, Vec<String>);

fn params_of(d: &serde_json::Value, idx: &Index) -> Result<Params, String> {
    let mut out = Vec::new();
    let mut types = Vec::new();
    for (i, p) in inner(d).iter().enumerate() {
        if kind(p) != "ParmVarDecl" {
            continue;
        }
        let n = if name(p).is_empty() { format!("a{i}") } else { dovy_name(name(p)) };
        out.push((n, ty_of(qual(p), idx, true)?));
        types.push(qual(p).to_string());
    }
    Ok((out, types))
}

/// The name `base` once more in its class (or among the free functions):
/// `create`, `create2`.
#[derive(Default)]
struct Names {
    used: HashMap<(Option<String>, String), usize>,
}

impl Names {
    fn unique(&mut self, class: &Option<String>, base: &str) -> String {
        let n = self.used.entry((class.clone(), base.to_string())).or_insert(0);
        *n += 1;
        if *n == 1 { base.to_string() } else { format!("{base}{n}") }
    }
}

/// A record of the header: a class, a struct or a template's explicit
/// instance, with the spellings signatures may use for it.
struct Record<'a> {
    full: String,
    name: String,
    spellings: Vec<String>,
    node: &'a serde_json::Value,
    /// Its name in its namespace, before one of another namespace made
    /// `name` unique.
    local: String,
}

fn find(tree: &serde_json::Value, header: &str) -> Found {
    let mut decls = Vec::new();
    own_decls(inner(tree), header, "", &mut String::new(), &mut decls);
    let mut found = Found::default();
    // The aliases: `using IntBox = Box<int>;` names an instance.
    let mut aliases: Vec<(String, String, String)> = Vec::new();
    for (full, d) in &decls {
        if kind(d) == "TypeAliasDecl" || kind(d) == "TypedefDecl" {
            aliases.push((full.clone(), name(d).to_string(), desugared(d).to_string()));
        }
    }
    // The records, so that signatures can name each other's.
    let mut records: Vec<Record> = Vec::new();
    for (full, d) in &decls {
        let tag = d.get("tagUsed").and_then(|t| t.as_str()).unwrap_or("");
        if (tag != "class" && tag != "struct") || name(d).is_empty() {
            continue;
        }
        let record = match kind(d) {
            "CXXRecordDecl" if flag(d, "completeDefinition") => Record {
                full: full.clone(),
                name: name(d).to_string(),
                spellings: vec![full.clone(), name(d).to_string()],
                node: d,
                local: name(d).to_string(),
            },
            "ClassTemplateSpecializationDecl" => {
                let args = template_args(d);
                let spelled = format!("{}<{}>", name(d), args.join(", "));
                let whole = format!("{full}<{}>", args.join(", "));
                let alias = aliases.iter().find(|(_, _, target)| *target == whole || *target == spelled);
                let mut spellings = vec![whole.clone(), spelled];
                let dovy = match alias {
                    Some((af, an, _)) => {
                        spellings.push(af.clone());
                        spellings.push(an.clone());
                        an.clone()
                    }
                    None => instance_name(name(d), &args),
                };
                Record { full: whole, name: dovy.clone(), spellings, node: d, local: dovy }
            }
            _ => continue,
        };
        if records.iter().any(|r| r.full == record.full) {
            continue;
        }
        let mut record = record;
        // The same name in two namespaces: the later one gets a number.
        if records.iter().any(|r| r.name == record.name) {
            let mut k = 2;
            while records.iter().any(|r| r.name == format!("{}{k}", record.local)) {
                k += 1;
            }
            record.name = format!("{}{k}", record.local);
        }
        records.push(record);
    }
    for r in &mut records {
        for (af, an, target) in &aliases {
            if (*target == r.full || r.spellings.contains(target)) && !r.spellings.contains(an) {
                r.spellings.push(af.clone());
                r.spellings.push(an.clone());
            }
        }
        for s in &r.spellings {
            found.index.classes.push((s.clone(), r.name.clone()));
        }
    }
    // The enums, whose constants become a `@Layout(C)` enum's.
    for (full, d) in &decls {
        if kind(d) != "EnumDecl" || name(d).is_empty() {
            continue;
        }
        let mut variants: Vec<(String, i64)> = Vec::new();
        let mut next = 0i64;
        for c in inner(d).iter().filter(|c| kind(c) == "EnumConstantDecl") {
            let given = inner(c)
                .iter()
                .find(|e| kind(e) == "ConstantExpr")
                .and_then(|e| e.get("value"))
                .and_then(|v| v.as_str())
                .and_then(|v| v.parse::<i64>().ok());
            let v = given.unwrap_or(next);
            variants.push((dovy_name(name(c)), v));
            next = v + 1;
        }
        let short = name(d).to_string();
        if variants.iter().any(|(_, v)| *v < i64::from(i32::MIN) || *v > i64::from(i32::MAX)) {
            found.skipped.push((short, "a constant does not fit in 32 bits".into()));
            continue;
        }
        if variants.iter().enumerate().any(|(i, (_, v))| variants[..i].iter().any(|(_, w)| w == v)) {
            found.skipped.push((short, "two of its constants have one value".into()));
            continue;
        }
        let mut dovy = short.clone();
        let mut k = 2;
        while found.enums.iter().any(|e| e.name == dovy) || records.iter().any(|r| r.name == dovy) {
            dovy = format!("{short}{k}");
            k += 1;
        }
        found.index.enums.push((full.clone(), dovy.clone()));
        found.index.enums.push((short.clone(), dovy.clone()));
        found.enums.push(EnumDef { full: full.clone(), name: dovy, variants, local: short });
    }
    let idx = found.index.clone();
    for r in &records {
        let idx = idx.within(&namespace_of(&r.full));
        let mut bases = Vec::new();
        for b in r.node.get("bases").and_then(|b| b.as_array()).into_iter().flatten() {
            if b.get("access").and_then(|a| a.as_str()) != Some("public") {
                continue;
            }
            let spelled = desugared(b);
            if let Some(c) = idx.class(spelled).or_else(|| idx.class(qual(b))) {
                bases.push(c);
            }
        }
        let data = r.node.get("definitionData");
        found.classes.push(Class {
            full: r.full.clone(),
            name: r.name.clone(),
            bases,
            short: name(r.node).to_string(),
            polymorphic: data.is_some_and(|x| flag(x, "isPolymorphic")),
            is_final: inner(r.node).iter().any(|a| kind(a) == "FinalAttr"),
            ctors: Vec::new(),
            virtuals: Vec::new(),
            implement: None,
            implement_names: Vec::new(),
            local: r.local.clone(),
        });
    }
    let mut names = Names::default();
    let mut ns_names = Names::default();
    for (full, d) in &decls {
        let short = full.rsplit("::").next().unwrap_or(full).to_string();
        let idx = idx.within(&namespace_of(full));
        match kind(d) {
            "ClassTemplateDecl" => {
                if !records.iter().any(|r| r.full.starts_with(&format!("{full}<"))) {
                    found.skipped.push((short, "a template: instantiate it explicitly in the header".into()));
                }
            }
            "FunctionTemplateDecl" => {
                let instances: Vec<&serde_json::Value> = inner(d)
                    .iter()
                    .filter(|f| kind(f) == "FunctionDecl" && inner(f).iter().any(|a| kind(a) == "TemplateArgument"))
                    .collect();
                if instances.is_empty() {
                    found.skipped.push((short.clone(), "a template: instantiate it explicitly in the header".into()));
                }
                for f in instances {
                    if name(f).starts_with("operator") {
                        found.skipped.push((short.clone(), "an operator template".into()));
                        continue;
                    }
                    let args = template_args(f);
                    let cpp = format!("{full}<{}>", args.join(", "));
                    let base = instance_name(&dovy_name(name(f)), &args);
                    free_function(&mut found, &mut names, &mut ns_names, &idx, f, &cpp, &base);
                }
            }
            "FunctionDecl" => {
                let n = name(d);
                if n.starts_with("operator") {
                    free_operator(&mut found, &mut names, &idx, d, full);
                    continue;
                }
                if flag(d, "variadic") {
                    found.skipped.push((short, "variadic".into()));
                    continue;
                }
                free_function(&mut found, &mut names, &mut ns_names, &idx, d, full, &dovy_name(n));
            }
            _ => {}
        }
        if let Some(r) = records.iter().find(|r| std::ptr::eq(r.node, *d)) {
            members(&mut found, &mut names, &idx, &r.name, d);
        }
    }
    finish(&mut found, &mut names);
    found
}

/// What a class's `implement` overrides: the virtual functions of it and
/// of the classes it derives from, the nearest of each name, required
/// (pure) ones first; or why it has none, if it would.
fn overridable(found: &Found, c: &str) -> Result<Vec<VMethod>, Option<String>> {
    let mut seen: Vec<String> = Vec::new();
    let mut required = Vec::new();
    let mut optional = Vec::new();
    let mut owners = vec![c.to_string()];
    owners.extend(found.ancestors(c));
    let mut blocked = None;
    for o in &owners {
        let Some(k) = found.class(o) else { continue };
        for v in &k.virtuals {
            if seen.contains(&v.name) {
                continue;
            }
            seen.push(v.name.clone());
            if v.is_final {
                continue;
            }
            if let Some(e) = &v.unbound {
                if v.pure && blocked.is_none() {
                    blocked = Some(format!("its pure virtual `{}`: {e}", v.cpp));
                }
                continue;
            }
            if v.pure { required.push(v.clone()) } else { optional.push(v.clone()) }
        }
    }
    let k = found.class(c);
    if required.is_empty() && optional.is_empty() && blocked.is_none() {
        return Err(None);
    }
    if let Some(b) = blocked {
        return Err(Some(b));
    }
    if k.is_some_and(|k| k.is_final) {
        return Err(Some("the class is `final`".into()));
    }
    if k.is_some_and(|k| k.ctors.is_empty()) {
        return Err(Some("no public constructor a Dovy subclass can call".into()));
    }
    required.extend(optional);
    Ok(required)
}

/// After the declarations: each class's `implement`, and the callback
/// types in the order the bindings use them.
fn finish(found: &mut Found, names: &mut Names) {
    for i in 0..found.classes.len() {
        let c = found.classes[i].name.clone();
        match overridable(found, &c) {
            Ok(v) => found.classes[i].implement = Some(v),
            Err(Some(why)) => found.skipped.push((format!("{c}.implement"), why)),
            Err(None) => {}
        }
        if found.classes[i].implement.is_some() {
            for _ in 0..found.classes[i].ctors.len() {
                let n = names.unique(&Some(c.clone()), "implement");
                found.classes[i].implement_names.push(n);
            }
        }
    }
    let mut sigs: Vec<Sig> = Vec::new();
    for f in &found.funcs {
        for (_, t) in &f.params {
            if let Ty::Func(s) = t
                && !sigs.contains(s)
            {
                sigs.push((**s).clone());
            }
        }
    }
    for k in &found.classes {
        for v in k.implement.iter().flatten() {
            let s = Sig { params: v.params.iter().map(|(_, t)| t.clone()).collect(), ret: v.ret.clone() };
            if !sigs.contains(&s) {
                sigs.push(s);
            }
        }
        for (ps, _) in &k.ctors {
            for (_, t) in ps {
                if let Ty::Func(s) = t
                    && !sigs.contains(s)
                {
                    sigs.push((**s).clone());
                }
            }
        }
    }
    found.sigs = sigs;
}

/// The virtual function `m`, named `n` in Dovy.
fn vmethod(m: &serde_json::Value, idx: &Index, n: String) -> VMethod {
    let mut params = Vec::new();
    let mut cpp_types = Vec::new();
    let mut unbound = None;
    for (i, p) in inner(m).iter().enumerate() {
        if kind(p) != "ParmVarDecl" {
            continue;
        }
        let pn = if name(p).is_empty() { format!("a{i}") } else { dovy_name(name(p)) };
        match cb_ty(qual(p), idx, true) {
            Ok(t) => params.push((pn, t)),
            Err(e) => {
                unbound.get_or_insert(e);
            }
        }
        cpp_types.push(qual(p).to_string());
    }
    let q = qual(m);
    let ret_cpp = result_of(q).to_string();
    let ret = match cb_ty(&ret_cpp, idx, false) {
        Ok(t) => t,
        Err(e) => {
            unbound.get_or_insert(e);
            Ty::Unit
        }
    };
    let tail = q.rfind(')').map_or("", |i| q[i + 1..].trim()).to_string();
    VMethod {
        name: n,
        cpp: name(m).to_string(),
        params,
        cpp_types,
        ret,
        ret_cpp,
        tail,
        pure: flag(m, "pure"),
        is_final: inner(m).iter().any(|a| kind(a) == "FinalAttr"),
        unbound,
    }
}

/// The free function `d`, called `cpp` in C++ and `base` in Dovy.
fn free_function(
    found: &mut Found,
    names: &mut Names,
    ns_names: &mut Names,
    idx: &Index,
    d: &serde_json::Value,
    cpp: &str,
    base: &str,
) {
    let short = cpp.rsplit("::").next().unwrap_or(cpp).to_string();
    let sig = params_of(d, idx).and_then(|p| Ok((p, ty_of(result_of(qual(d)), idx, false)?)));
    match sig {
        Ok(((params, cpp_types), ret)) => {
            let name = names.unique(&None, base);
            let local = ns_names.unique(&Some(namespace_of(cpp)), base);
            found.funcs.push(Func {
                class: None,
                cpp: cpp.to_string(),
                name,
                params,
                cpp_types,
                ret,
                kind: Kind::Free,
                throws: !nothrow(qual(d)),
                op: None,
                local,
            });
        }
        Err(e) => found.skipped.push((short, e)),
    }
}

/// The result of the operator `d`: what `[]` and `()` give by reference is
/// copied.
fn op_result(d: &serde_json::Value, sym: &str, idx: &Index) -> Result<Ty, String> {
    let rq = result_of(qual(d)).trim();
    match ty_of(rq, idx, false) {
        Err(e) if (sym == "[]" || sym == "()") && rq.ends_with('&') && !rq.ends_with("&&") => {
            let v = rq.trim_end_matches('&').trim();
            let v = v.strip_prefix("const ").unwrap_or(v).trim();
            let v = v.strip_suffix(" const").unwrap_or(v).trim();
            ty_of(v, idx, false).map_err(|_| e)
        }
        t => t,
    }
}

/// The operator `op` of the class `class`, as its method `method`.
#[allow(clippy::too_many_arguments)]
fn push_op(
    found: &mut Found,
    names: &mut Names,
    class: &str,
    what: String,
    cpp: String,
    op: Op,
    method: &str,
    sig: (Params, Ty),
) {
    let ((params, cpp_types), ret) = sig;
    if op.tr == Some("Ord") {
        let same = matches!(params.first(), Some((_, Ty::Class(c, Pass::Value | Pass::Ref))) if c == class);
        if !same {
            found.skipped.push((what, "`<` with another type on its right: `Ord` compares a class with itself".into()));
            return;
        }
        if found.funcs.iter().any(|f| f.class.as_deref() == Some(class) && f.op.as_ref().is_some_and(|o| o.tr == op.tr))
        {
            found.skipped.push((what, "a second `<`: `Ord` is the first".into()));
            return;
        }
    }
    let n = names.unique(&Some(class.to_string()), method);
    found.funcs.push(Func {
        class: Some(class.to_string()),
        cpp,
        name: n,
        params,
        cpp_types,
        ret,
        kind: Kind::Method,
        // An operator cannot give a `Result`: what C++ throws fails it.
        throws: false,
        op: Some(op),
        local: String::new(),
    });
}

/// The operator `d` C++ declares outside a class (or as a friend), named
/// `full`: a method of its left operand's class.
fn free_operator(found: &mut Found, names: &mut Names, idx: &Index, d: &serde_json::Value, full: &str) {
    let short = full.rsplit("::").next().unwrap_or(full).to_string();
    let sym = name(d)["operator".len()..].trim().to_string();
    let count = inner(d).iter().filter(|p| kind(p) == "ParmVarDecl").count();
    let (method, tr) = match op_method(&sym, count) {
        Ok(m) => m,
        Err(e) => {
            found.skipped.push((short, e));
            return;
        }
    };
    let sig = params_of(d, idx).and_then(|p| Ok((p, op_result(d, &sym, idx)?)));
    let ((mut params, mut cpp_types), ret) = match sig {
        Ok(s) => s,
        Err(e) => {
            found.skipped.push((short, e));
            return;
        }
    };
    let class = match params.first() {
        Some((_, Ty::Class(c, Pass::Value | Pass::Ref))) => c.clone(),
        _ => {
            found.skipped.push((
                short,
                "its left operand is not a bound class: a Dovy operator belongs to its left operand's type".into(),
            ));
            return;
        }
    };
    params.remove(0);
    cpp_types.remove(0);
    let what = format!("{class}.{}", name(d));
    push_op(
        found,
        names,
        &class,
        what,
        full.to_string(),
        Op { sym, free: true, tr },
        method,
        ((params, cpp_types), ret),
    );
}

/// The public constructors, methods and static functions of the record
/// `d`, bound as the Dovy class `class`.
fn members(found: &mut Found, names: &mut Names, idx: &Index, class: &str, d: &serde_json::Value) {
    let class = class.to_string();
    let tag = d.get("tagUsed").and_then(|t| t.as_str()).unwrap_or("");
    let mut public = tag == "struct";
    let abstract_class = inner(d).iter().any(|m| kind(m) == "CXXMethodDecl" && flag(m, "pure"))
        || d.get("definitionData").is_some_and(|x| flag(x, "isAbstract"));
    let mut made_ctor = false;
    let mut ctors: Vec<Params> = Vec::new();
    let mut virtuals: Vec<VMethod> = Vec::new();
    for m in inner(d) {
        if kind(m) == "FriendDecl" {
            for f in inner(m).iter().filter(|f| kind(f) == "FunctionDecl" && name(f).starts_with("operator")) {
                free_operator(found, names, idx, f, &format!("{}{}", idx.ns, name(f)));
            }
            continue;
        }
        if kind(m) == "AccessSpecDecl" {
            public = m.get("access").and_then(|a| a.as_str()) == Some("public");
            continue;
        }
        if !public || flag(m, "isImplicit") || flag(m, "explicitlyDeleted") {
            continue;
        }
        let mname = name(m);
        let what = format!("{class}.{mname}");
        let k = match kind(m) {
            "CXXConstructorDecl" => Kind::Ctor,
            "CXXMethodDecl" if m.get("storageClass").and_then(|s| s.as_str()) == Some("static") => Kind::Static,
            "CXXMethodDecl" => Kind::Method,
            "FunctionTemplateDecl" => {
                found.skipped.push((what, "a template".into()));
                continue;
            }
            _ => continue,
        };
        if let Some(rest) = mname.strip_prefix("operator") {
            if k != Kind::Method {
                found.skipped.push((what, "a static operator".into()));
                continue;
            }
            let sym = rest.trim().to_string();
            let sig = params_of(m, idx).and_then(|p| {
                let (method, tr) = op_method(&sym, p.0.len() + 1)?;
                Ok((p, op_result(m, &sym, idx)?, method, tr))
            });
            match sig {
                Ok((p, ret, method, tr)) => push_op(
                    found,
                    names,
                    &class,
                    what,
                    mname.to_string(),
                    Op { sym, free: false, tr },
                    method,
                    (p, ret),
                ),
                Err(e) => found.skipped.push((what, e)),
            }
            continue;
        }
        if k == Kind::Ctor {
            // What a Dovy subclass's constructor may call, copies and
            // moves aside.
            if let Ok((ps, ts)) = params_of(m, idx)
                && !(ps.len() == 1 && matches!(&ps[0].1, Ty::Class(c, _) if *c == class))
            {
                ctors.push((ps, ts));
            }
            if abstract_class {
                continue;
            }
        }
        let virt = flag(m, "virtual") || inner(m).iter().any(|a| kind(a) == "OverrideAttr" || kind(a) == "FinalAttr");
        if k == Kind::Method && virt && !["close", "create", "implement"].contains(&dovy_name(mname).as_str()) {
            let base = dovy_name(mname);
            let same = virtuals.iter().filter(|v| v.cpp == mname).count();
            let n = if same == 0 { base } else { format!("{base}{}", same + 1) };
            virtuals.push(vmethod(m, idx, n));
        }
        let (params, cpp_types) = match params_of(m, idx) {
            Ok(p) => p,
            Err(e) => {
                found.skipped.push((what, e));
                continue;
            }
        };
        // Copies and moves are C++'s own business.
        if k == Kind::Ctor && params.len() == 1 && matches!(&params[0].1, Ty::Class(c, _) if *c == class) {
            continue;
        }
        let ret = if k == Kind::Ctor {
            Ty::Class(class.clone(), Pass::Value)
        } else {
            match ty_of(result_of(qual(m)), idx, false) {
                Ok(t) => t,
                Err(e) => {
                    found.skipped.push((what, e));
                    continue;
                }
            }
        };
        let base = if k == Kind::Ctor { "create".to_string() } else { dovy_name(mname) };
        if k != Kind::Ctor && ["close", "create"].contains(&base.as_str()) {
            found.skipped.push((what, format!("its name: the Dovy class has its own `{base}`")));
            continue;
        }
        let n = names.unique(&Some(class.clone()), &base);
        made_ctor |= k == Kind::Ctor;
        found.funcs.push(Func {
            class: Some(class.clone()),
            cpp: mname.to_string(),
            name: n,
            params,
            cpp_types,
            ret,
            kind: k,
            throws: !nothrow(qual(m)),
            op: None,
            local: String::new(),
        });
    }
    // A class with no constructor of its own is made with the one C++
    // gives it.
    let data = d.get("definitionData");
    let implicit = data
        .and_then(|x| x.get("defaultCtor"))
        .is_some_and(|c| c.get("exists").and_then(|b| b.as_bool()) != Some(false) && !flag(c, "userProvided"));
    if !data.is_some_and(|x| flag(x, "hasUserDeclaredConstructor")) && implicit {
        ctors.push((Vec::new(), Vec::new()));
    }
    if let Some(k) = found.classes.iter_mut().find(|k| k.name == class) {
        k.ctors = ctors;
        k.virtuals = virtuals;
    }
    if !made_ctor && !abstract_class && !data.is_some_and(|x| flag(x, "hasUserDeclaredConstructor")) && implicit {
        let n = names.unique(&Some(class.clone()), "create");
        found.funcs.push(Func {
            class: Some(class.clone()),
            cpp: name(d).to_string(),
            name: n,
            params: Vec::new(),
            cpp_types: Vec::new(),
            ret: Ty::Class(class.clone(), Pass::Value),
            kind: Kind::Ctor,
            throws: true,
            op: None,
            local: String::new(),
        });
    }
}

/// The C parameters a Dovy-facing type crosses as.
fn c_params(n: &str, t: &Ty, found: &Found, ident: &str) -> Vec<String> {
    match t {
        Ty::Func(s) => vec![
            format!("int64_t {n}_id"),
            format!("dovy_cpp_{ident}_cb{} {n}_call", found.sig(s)),
            format!("void (*{n}_drop)(int64_t)"),
        ],
        Ty::Int | Ty::Bool | Ty::Enum(_) => vec![format!("int64_t {n}")],
        Ty::Float => vec![format!("double {n}")],
        Ty::Str | Ty::CStr => vec![format!("const char *{n}_p"), format!("int64_t {n}_n")],
        Ty::Ints => vec![format!("const int64_t *{n}_p"), format!("int64_t {n}_n")],
        Ty::Floats => vec![format!("const double *{n}_p"), format!("int64_t {n}_n")],
        Ty::Strs => vec![format!("const uint8_t *{n}_p")],
        Ty::Class(..) => vec![format!("void *{n}")],
        Ty::Opt(t) => {
            let mut v = vec![format!("int64_t {n}_has")];
            v.extend(c_params(n, t, found, ident));
            v
        }
        Ty::Objs(..) => vec![format!("void *const *{n}_p"), format!("int64_t {n}_n")],
        Ty::Map(k, v) => {
            let mut out = c_params(&format!("{n}_k"), &list_ty(k), found, ident);
            out.extend(c_params(&format!("{n}_v"), &list_ty(v), found, ident));
            out
        }
        Ty::Unit => vec![],
    }
}

/// The C++ type of a map as C++ wrote it (`cpp_type`), spelled for the
/// shim, outside the header's namespaces.
fn map_cpp(cpp_type: &str, k: &Ty, v: &Ty, found: &Found) -> String {
    let w = cpp_type.trim().trim_start_matches("const ").trim_end_matches('&').trim();
    let (tmpl, inner) = w.split_once('<').unwrap_or(("std::map", ""));
    let args = split_args(inner.strip_suffix('>').unwrap_or(inner));
    let spell = |t: &Ty, written: Option<&String>| match t {
        Ty::Str => "std::string".to_string(),
        Ty::Bool => "bool".to_string(),
        Ty::Enum(e) => found.enum_full(e),
        Ty::Class(c, Pass::Shared) => format!("std::shared_ptr<{}>", found.full(c)),
        Ty::Class(c, _) => found.full(c),
        _ => written.map_or("int64_t".to_string(), |x| x.trim_start_matches("const ").trim().to_string()),
    };
    format!("{}<{}, {}>", tmpl.trim(), spell(k, args.first()), spell(v, args.get(1)))
}

/// The C++ vector of a map's keys or values, from their C parameters `n`.
fn map_part(n: &str, t: &Ty, found: &Found) -> String {
    match t {
        Ty::Float => format!("std::vector<double>({n}_p, {n}_p + {n}_n)"),
        Ty::Str => format!("dovy_cpp_unstrings({n}_p)"),
        Ty::Class(c, Pass::Shared) => format!("dovy_cpp_shareds<{}>({n}_p, {n}_n)", found.full(c)),
        Ty::Class(c, _) => format!("dovy_cpp_objs<{}>({n}_p, {n}_n)", found.full(c)),
        _ => format!("std::vector<int64_t>({n}_p, {n}_p + {n}_n)"),
    }
}

/// A map's keys or values on their way out: the vector's element type,
/// one element `x` converted, and what makes the buffer of the vector.
fn map_out(t: &Ty, x: &str, found: &Found) -> (String, String, &'static str) {
    match t {
        Ty::Float => ("double".into(), format!("(double){x}"), "dovy_cpp_floats"),
        Ty::Str => ("std::string".into(), format!("std::string({x})"), "dovy_cpp_strings"),
        Ty::Class(c, Pass::Shared) => {
            (format!("std::shared_ptr<{}>", found.full(c)), x.to_string(), "dovy_cpp_hold_all")
        }
        Ty::Class(c, _) => (found.full(c), x.to_string(), "dovy_cpp_hold_all"),
        _ => ("int64_t".into(), format!("(int64_t){x}"), "dovy_cpp_ints"),
    }
}

/// The Dovy list of a map's keys or values from the buffer `p`.
fn map_take(t: &Ty, p: &str) -> String {
    match t {
        Ty::Float => format!("cppbridge.__takeFloats({p})"),
        Ty::Str => format!("cppbridge.__takeStrings({p})"),
        Ty::Bool => format!("cppbridge.__takeInts({p}).map {{ it != 0 }}"),
        Ty::Enum(e) => format!(
            "cppbridge.__takeInts({p}).map {{ {e}.fromRaw(i32(it)) ?? fail(\"the C++ code gave the {e} value ${{it}}, which none of its constants has\") }}"
        ),
        Ty::Class(c, _) => format!("cppbridge.__takeHandles({p}).map {{ {c}.__of(it) }}"),
        _ => format!("cppbridge.__takeInts({p})"),
    }
}

/// The C++ type a `std::optional` holds, spelled for the shim.
fn opt_inner(t: &Ty, cpp_type: &str, found: &Found) -> String {
    match t {
        Ty::Bool => "bool".into(),
        Ty::Str => "std::string".into(),
        Ty::Enum(e) => found.enum_full(e),
        Ty::Class(c, _) => found.full(c),
        _ => {
            let w = cpp_type.trim().trim_start_matches("const ").trim_end_matches('&').trim();
            w.strip_prefix("std::optional<").and_then(|r| r.strip_suffix('>')).unwrap_or(w).trim().to_string()
        }
    }
}

/// How a shim reaches the object behind a handle, which is always a
/// `std::shared_ptr` the Dovy object owns.
fn handle(full: &str, n: &str) -> String {
    format!("static_cast<std::shared_ptr<{full}>*>({n})")
}

/// The C++ expression of an argument, from its C parameters.
fn cpp_arg(n: &str, t: &Ty, cpp_type: &str, found: &Found, ident: &str) -> String {
    match t {
        Ty::Func(s) => format!("dovy_cpp_{ident}_fn{}({n}_id, {n}_call, {n}_drop)", found.sig(s)),
        Ty::Int => format!("static_cast<{}>({n})", cpp_type.trim_start_matches("const ").trim_end_matches('&').trim()),
        Ty::Bool => format!("{n} != 0"),
        Ty::Float => n.to_string(),
        Ty::Str => format!("std::string({n}_p, (size_t){n}_n)"),
        Ty::CStr => format!("std::string({n}_p, (size_t){n}_n).c_str()"),
        Ty::Ints => {
            let elem = cpp_type
                .trim_start_matches("const ")
                .trim_end_matches('&')
                .trim()
                .trim_start_matches("std::vector<")
                .trim_end_matches('>')
                .split(", std::allocator")
                .next()
                .unwrap_or("int64_t")
                .trim()
                .to_string();
            format!("std::vector<{elem}>({n}_p, {n}_p + {n}_n)")
        }
        Ty::Floats => {
            let elem = if cpp_type.contains("float") { "float" } else { "double" };
            format!("std::vector<{elem}>({n}_p, {n}_p + {n}_n)")
        }
        Ty::Strs => format!("dovy_cpp_unstrings({n}_p)"),
        Ty::Enum(e) => {
            let full = found.enums.iter().find(|x| x.name == *e).map_or(e.clone(), |x| x.full.clone());
            format!("static_cast<{full}>({n})")
        }
        Ty::Class(c, Pass::Ptr) => format!("{}->get()", handle(&found.full(c), n)),
        Ty::Class(c, Pass::Unique) => format!("dovy_cpp_take<{}>({n})", found.full(c)),
        Ty::Class(c, Pass::Shared) => format!("*{}", handle(&found.full(c), n)),
        Ty::Class(c, _) => format!("**{}", handle(&found.full(c), n)),
        Ty::Opt(t) => {
            let inner = opt_inner(t, cpp_type, found);
            let v = match &**t {
                Ty::Int => n.to_string(),
                _ => cpp_arg(n, t, &inner, found, ident),
            };
            format!("({n}_has ? std::optional<{inner}>({v}) : std::nullopt)")
        }
        Ty::Objs(c, false) => format!("dovy_cpp_objs<{}>({n}_p, {n}_n)", found.full(c)),
        Ty::Objs(c, true) => format!("dovy_cpp_shareds<{}>({n}_p, {n}_n)", found.full(c)),
        Ty::Map(k, v) => {
            let m = map_cpp(cpp_type, k, v, found);
            format!(
                "dovy_cpp_map<{m}>({}, {})",
                map_part(&format!("{n}_k"), k, found),
                map_part(&format!("{n}_v"), v, found)
            )
        }
        Ty::Unit => String::new(),
    }
}

/// The shim's C result type, and the statement that returns `%`.
fn c_result(t: &Ty, found: &Found) -> (&'static str, String) {
    match t {
        Ty::Unit | Ty::Func(_) => ("void", "%;".into()),
        Ty::Int | Ty::Enum(_) => ("int64_t", "return (int64_t)(%);".into()),
        Ty::Bool => ("int64_t", "return (%) ? 1 : 0;".into()),
        Ty::Float => ("double", "return (double)(%);".into()),
        Ty::Str | Ty::CStr => ("uint8_t *", "return dovy_cpp_str(%);".into()),
        Ty::Ints => ("uint8_t *", "return dovy_cpp_ints(%);".into()),
        Ty::Floats => ("uint8_t *", "return dovy_cpp_floats(%);".into()),
        Ty::Strs => ("uint8_t *", "return dovy_cpp_strings(%);".into()),
        Ty::Class(_, Pass::Unique) => ("void *", "return dovy_cpp_hold(dovy_cpp_own(%), dovy_error);".into()),
        Ty::Class(c, Pass::Shared) => {
            ("void *", format!("return dovy_cpp_hold(std::shared_ptr<{}>(%), dovy_error);", found.full(c)))
        }
        Ty::Class(c, _) => {
            let full = found.full(c);
            ("void *", format!("return dovy_cpp_hold(dovy_cpp_own(new {full}(%)), dovy_error);"))
        }
        Ty::Opt(t) => match &**t {
            Ty::Float => (
                "uint8_t *",
                "auto dovy_o = %; return dovy_o ? dovy_cpp_floats(std::vector<double>{(double)*dovy_o}) : nullptr;"
                    .into(),
            ),
            Ty::Str => ("uint8_t *", "auto dovy_o = %; return dovy_o ? dovy_cpp_str(*dovy_o) : nullptr;".into()),
            Ty::Class(c, _) => {
                let full = found.full(c);
                (
                    "void *",
                    format!(
                        "auto dovy_o = %; return dovy_o ? new std::shared_ptr<{full}>(dovy_cpp_own(new {full}(std::move(*dovy_o)))) : nullptr;"
                    ),
                )
            }
            _ => (
                "uint8_t *",
                "auto dovy_o = %; return dovy_o ? dovy_cpp_ints(std::vector<int64_t>{(int64_t)*dovy_o}) : nullptr;"
                    .into(),
            ),
        },
        Ty::Objs(..) => ("uint8_t *", "return dovy_cpp_hold_all(%);".into()),
        Ty::Map(k, v) => {
            let (kt, kc, ke) = map_out(k, "dovy_e.first", found);
            let (vt, vc, ve) = map_out(v, "dovy_e.second", found);
            (
                "uint8_t *",
                format!(
                    "auto dovy_m = %; std::vector<{kt}> dovy_k; std::vector<{vt}> dovy_v; for (auto &dovy_e : dovy_m) {{ dovy_k.push_back({kc}); dovy_v.push_back({vc}); }} return dovy_cpp_pair({ke}(dovy_k), {ve}(dovy_v));"
                ),
            )
        }
    }
}

const SHIM_HEAD: &str = r#"#include <cstdint>
#include <cstdlib>
#include <cstring>
#include <exception>
#include <memory>
#include <optional>
#include <stdexcept>
#include <string>
#include <string_view>
#include <typeinfo>
#include <vector>
#if !defined(_MSC_VER)
#include <cxxabi.h>
#endif

static uint8_t *dovy_cpp_bytes(const void *p, int64_t n) {
    uint8_t *b = static_cast<uint8_t *>(std::malloc(8 + (size_t)n));
    std::memcpy(b, &n, 8);
    if (n > 0) {
        std::memcpy(b + 8, p, (size_t)n);
    }
    return b;
}

static uint8_t *dovy_cpp_str(const std::string &s) { return dovy_cpp_bytes(s.data(), (int64_t)s.size()); }
static uint8_t *dovy_cpp_str(const char *s) { return dovy_cpp_bytes(s, s ? (int64_t)std::strlen(s) : 0); }
static uint8_t *dovy_cpp_str(std::string_view s) { return dovy_cpp_bytes(s.data(), (int64_t)s.size()); }

template <class T> static uint8_t *dovy_cpp_ints(const std::vector<T> &v) {
    int64_t n = (int64_t)v.size();
    uint8_t *b = static_cast<uint8_t *>(std::malloc(8 + 8 * (size_t)n));
    std::memcpy(b, &n, 8);
    for (int64_t i = 0; i < n; i++) {
        int64_t x = (int64_t)v[(size_t)i];
        std::memcpy(b + 8 + 8 * i, &x, 8);
    }
    return b;
}

template <class T> static uint8_t *dovy_cpp_floats(const std::vector<T> &v) {
    int64_t n = (int64_t)v.size();
    uint8_t *b = static_cast<uint8_t *>(std::malloc(8 + 8 * (size_t)n));
    std::memcpy(b, &n, 8);
    for (int64_t i = 0; i < n; i++) {
        double x = (double)v[(size_t)i];
        std::memcpy(b + 8 + 8 * i, &x, 8);
    }
    return b;
}

static uint8_t *dovy_cpp_strings(const std::vector<std::string> &v) {
    std::string out;
    int64_t n = (int64_t)v.size();
    out.append(reinterpret_cast<const char *>(&n), 8);
    for (const std::string &s : v) {
        int64_t len = (int64_t)s.size();
        out.append(reinterpret_cast<const char *>(&len), 8);
        out.append(s);
    }
    return dovy_cpp_bytes(out.data(), (int64_t)out.size());
}

static std::vector<std::string> dovy_cpp_unstrings(const uint8_t *p) {
    std::vector<std::string> out;
    int64_t n;
    std::memcpy(&n, p, 8);
    size_t at = 8;
    for (int64_t i = 0; i < n; i++) {
        int64_t len;
        std::memcpy(&len, p + at, 8);
        at += 8;
        out.emplace_back(reinterpret_cast<const char *>(p + at), (size_t)len);
        at += (size_t)len;
    }
    return out;
}

static void dovy_cpp_threw(uint8_t **error, const char *what) { *error = dovy_cpp_str(what); }
"#;

const SHIM_TAIL: &str = r#"
/// Keep a C++ object for Dovy: the handle is a `std::shared_ptr` of it.
template <class T> static void *dovy_cpp_hold(std::shared_ptr<T> p, uint8_t **error) {
    if (!p) {
        dovy_cpp_threw(error, "\x01the C++ code gave a null pointer");
        return nullptr;
    }
    return new std::shared_ptr<T>(std::move(p));
}

/// What C++ threw: its type, NUL, its message.
static void dovy_cpp_threw_typed(uint8_t **error, const std::string &type, const char *what) {
    std::string m = type;
    m.push_back('\0');
    m += what ? what : "";
    *error = dovy_cpp_str(m);
}

/// The name of the type of what C++ threw, `std::out_of_range`.
static std::string dovy_cpp_type(const std::exception &e) {
    const char *n = typeid(e).name();
#if !defined(_MSC_VER)
    int status = 0;
    char *d = abi::__cxa_demangle(n, nullptr, nullptr, &status);
    if (d) {
        std::string s(d);
        std::free(d);
        return s;
    }
#endif
    std::string s(n);
    for (const char *p : {"class ", "struct "}) {
        if (s.rfind(p, 0) == 0) {
            s.erase(0, std::strlen(p));
        }
    }
    return s;
}

/// A vector of copies of the objects behind `n` handles.
template <class T> static std::vector<T> dovy_cpp_objs(void *const *p, int64_t n) {
    std::vector<T> out;
    out.reserve((size_t)n);
    for (int64_t i = 0; i < n; i++) {
        out.push_back(**static_cast<std::shared_ptr<T> *>(p[i]));
    }
    return out;
}

/// The objects behind `n` handles, shared.
template <class T> static std::vector<std::shared_ptr<T>> dovy_cpp_shareds(void *const *p, int64_t n) {
    std::vector<std::shared_ptr<T>> out;
    out.reserve((size_t)n);
    for (int64_t i = 0; i < n; i++) {
        out.push_back(*static_cast<std::shared_ptr<T> *>(p[i]));
    }
    return out;
}

/// A handle for each object of `v`, after a count.
static uint8_t *dovy_cpp_handles(const std::vector<void *> &hs) {
    int64_t n = (int64_t)hs.size();
    uint8_t *b = static_cast<uint8_t *>(std::malloc(8 + 8 * (size_t)n));
    std::memcpy(b, &n, 8);
    if (n > 0) {
        std::memcpy(b + 8, hs.data(), 8 * (size_t)n);
    }
    return b;
}

/// The deleter of the objects Dovy makes: `released` once C++ took one
/// (`std::unique_ptr`), so that its last handle going does not delete it.
struct dovy_cpp_owner {
    bool released = false;
    template <class T> void operator()(T *p) const {
        if (!released) {
            delete p;
        }
    }
};

template <class T> static std::shared_ptr<T> dovy_cpp_own(T *p) { return std::shared_ptr<T>(p, dovy_cpp_owner()); }

template <class T> static std::shared_ptr<T> dovy_cpp_own(std::unique_ptr<T> p) {
    return std::shared_ptr<T>(p.release(), dovy_cpp_owner());
}

/// The object behind a handle, for C++ to own: only when Dovy made it and
/// no other handle of it is open.
template <class T> static std::unique_ptr<T> dovy_cpp_take(void *h) {
    auto *sp = static_cast<std::shared_ptr<T> *>(h);
    auto *d = std::get_deleter<dovy_cpp_owner>(*sp);
    if (!d || d->released) {
        throw std::logic_error("this object cannot be given to C++: C++ shares it (std::shared_ptr)");
    }
    if (sp->use_count() != 1) {
        throw std::logic_error("this object cannot be given to C++: another handle of it is open (a view of it as another class, or one C++ keeps)");
    }
    d->released = true;
    return std::unique_ptr<T>(sp->get());
}

/// Whether C++ took the object behind a handle.
template <class T> static int64_t dovy_cpp_given(void *h) {
    auto *d = std::get_deleter<dovy_cpp_owner>(*static_cast<std::shared_ptr<T> *>(h));
    return d && d->released ? 1 : 0;
}

template <class T> static uint8_t *dovy_cpp_hold_all(std::vector<T> v) {
    std::vector<void *> hs;
    for (T &x : v) {
        hs.push_back(new std::shared_ptr<T>(dovy_cpp_own(new T(std::move(x)))));
    }
    return dovy_cpp_handles(hs);
}

template <class T> static uint8_t *dovy_cpp_hold_all(std::vector<std::shared_ptr<T>> v) {
    std::vector<void *> hs;
    for (auto &x : v) {
        hs.push_back(new std::shared_ptr<T>(std::move(x)));
    }
    return dovy_cpp_handles(hs);
}

/// A map of `ks[i]` to `vs[i]`.
template <class M, class K, class V> static M dovy_cpp_map(const std::vector<K> &ks, const std::vector<V> &vs) {
    M m;
    for (size_t i = 0; i < ks.size() && i < vs.size(); i++) {
        m.emplace(typename M::key_type(ks[i]), typename M::mapped_type(vs[i]));
    }
    return m;
}

/// A map's keys and values: their two buffers, in one of `malloc`.
static uint8_t *dovy_cpp_pair(uint8_t *keys, uint8_t *values) {
    uint8_t **p = static_cast<uint8_t **>(std::malloc(2 * sizeof(uint8_t *)));
    p[0] = keys;
    p[1] = values;
    return reinterpret_cast<uint8_t *>(p);
}

#include <functional>

/// A Dovy function C++ holds: its number, released when the last copy of
/// the `std::function` holding it goes.
struct dovy_cpp_keep {
    int64_t id;
    void (*drop)(int64_t);
    dovy_cpp_keep(int64_t i, void (*d)(int64_t)) : id(i), drop(d) {}
    dovy_cpp_keep(const dovy_cpp_keep &) = delete;
    ~dovy_cpp_keep() { drop(id); }
};

/// The string of a length-prefixed buffer of `malloc`, which is freed.
static std::string dovy_cpp_unstr(uint8_t *p) {
    if (!p) {
        return std::string();
    }
    int64_t n;
    std::memcpy(&n, p, 8);
    std::string s(reinterpret_cast<const char *>(p + 8), (size_t)n);
    std::free(p);
    return s;
}
"#;

/// The C type a callback's value crosses as.
fn c_scalar(t: &Ty) -> &'static str {
    match t {
        Ty::Float => "double",
        Ty::Str => "uint8_t *",
        Ty::Unit => "void",
        _ => "int64_t",
    }
}

/// The Dovy type a callback's value crosses as.
fn dovy_scalar(t: &Ty) -> &'static str {
    match t {
        Ty::Float => "f64",
        Ty::Str => "Ptr<u8>?",
        Ty::Unit => "Unit",
        _ => "Int",
    }
}

/// The C++ type the shim's `std::function` of a callback uses.
fn canon(t: &Ty, found: &Found) -> String {
    match t {
        Ty::Float => "double".into(),
        Ty::Bool => "bool".into(),
        Ty::Str => "std::string".into(),
        Ty::Unit => "void".into(),
        Ty::Enum(e) => found.enum_full(e),
        _ => "int64_t".into(),
    }
}

/// The C function type of callback type `s` as Dovy declares it.
fn sig_foreign(s: &Sig) -> String {
    let mut ps = vec!["Int".to_string()];
    ps.extend(s.params.iter().map(|t| dovy_scalar(t).to_string()));
    format!("@Convention(C) ({}) -> {}", ps.join(", "), dovy_scalar(&s.ret))
}

/// A type as C++ wrote it, with a bound enum's full name, for code outside
/// its namespace.
fn spell(written: &str, t: &Ty, found: &Found) -> String {
    match t {
        Ty::Enum(e) => {
            let c = if written.trim_start().starts_with("const ") { "const " } else { "" };
            let r = if written.trim_end().ends_with('&') { " &" } else { "" };
            format!("{c}{}{r}", found.enum_full(e))
        }
        _ => written.to_string(),
    }
}

/// The C++ of callback type `k`: the C function Dovy gives, and the
/// `std::function` made of it.
fn sig_cpp(ident: &str, k: usize, s: &Sig, found: &Found) -> String {
    let mut cps = vec!["int64_t".to_string()];
    cps.extend(s.params.iter().map(|t| c_scalar(t).to_string()));
    let canon_ps: Vec<String> = s.params.iter().map(|t| canon(t, found)).collect();
    let lambda_ps: Vec<String> = canon_ps.iter().enumerate().map(|(i, t)| format!("{t} a{i}")).collect();
    let mut args = vec!["keep->id".to_string()];
    for (i, t) in s.params.iter().enumerate() {
        args.push(match t {
            Ty::Bool => format!("a{i} ? 1 : 0"),
            Ty::Float => format!("(double)a{i}"),
            Ty::Str => format!("dovy_cpp_str(a{i})"),
            _ => format!("(int64_t)a{i}"),
        });
    }
    let call = format!("call({})", args.join(", "));
    let ret = canon(&s.ret, found);
    let body = match &s.ret {
        Ty::Unit => format!("{call};"),
        Ty::Bool => format!("return {call} != 0;"),
        Ty::Str => format!("return dovy_cpp_unstr({call});"),
        Ty::Enum(_) => format!("return static_cast<{ret}>({call});"),
        _ => format!("return {call};"),
    };
    format!(
        "typedef {} (*dovy_cpp_{ident}_cb{k})({});\n\nstatic std::function<{ret} ({})> dovy_cpp_{ident}_fn{k}(int64_t id, dovy_cpp_{ident}_cb{k} call, void (*drop)(int64_t)) {{\n    auto keep = std::make_shared<dovy_cpp_keep>(id, drop);\n    return [keep, call]({}) -> {ret} {{\n        {body}\n    }};\n}}\n\n",
        c_scalar(&s.ret),
        cps.join(", "),
        canon_ps.join(", "),
        lambda_ps.join(", ")
    )
}

/// The Dovy of callback type `k`: the table of the functions C++ holds,
/// and the C functions it calls them and releases them through.
fn sig_dovy(k: usize, s: &Sig) -> String {
    let t = s.dovy();
    let mut ps = vec!["id: Int".to_string()];
    let mut args = Vec::new();
    for (i, p) in s.params.iter().enumerate() {
        ps.push(format!("a{i}: {}", dovy_scalar(p)));
        args.push(match p {
            Ty::Bool => format!("a{i} != 0"),
            Ty::Str => format!("cppbridge.__takeString(a{i})"),
            Ty::Enum(e) => format!(
                "{e}.fromRaw(i32(a{i})) ?? fail(\"C++ gave the {e} value ${{a{i}}}, which none of its constants has\")"
            ),
            _ => format!("a{i}"),
        });
    }
    let call = format!("f({})", args.join(", "));
    let (ret, body) = match &s.ret {
        Ty::Unit => (String::new(), format!("    {call}\n")),
        Ty::Bool => (": Int".into(), format!("    return if {call} then 1 else 0\n")),
        Ty::Str => (": Ptr<u8>?".into(), format!("    return cppbridge.__giveString({call})\n")),
        Ty::Enum(_) => (": Int".into(), format!("    return Int({call}.raw)\n")),
        r => (format!(": {}", dovy_scalar(r)), format!("    return {call}\n")),
    };
    format!(
        "// The Dovy functions of type `{t}` C++ holds, by number.\nshared class __Callbacks{k}() {{\n    var next = 0\n    var fns: Map<Int, {t}> = Map()\n\n    pub fun add(f: {t}): Int {{\n        next += 1\n        fns[next] = f\n        return next\n    }}\n\n    pub fun get(id: Int): ({t})? = fns[id]\n\n    pub fun drop(id: Int) {{\n        fns.remove(id)\n    }}\n}}\n\nlazy let __callbacks{k} = __Callbacks{k}()\n\n// C++ calls the function `id` of this type.\nfun __call{k}({}){ret} {{\n    let f = __callbacks{k}.get(id) ?? fail(\"C++ called a Dovy function it had released\")\n{body}}}\n\n// C++ no longer holds the function `id`.\nfun __drop{k}(id: Int) {{\n    __callbacks{k}.drop(id)\n}}\n\n",
        ps.join(", ")
    )
}

/// A parameter's Dovy type: a class that others derive from is taken as
/// its trait, so that they can be passed too.
fn param_type(t: &Ty, found: &Found) -> String {
    match t {
        Ty::Class(c, Pass::Unique) => c.clone(),
        Ty::Class(c, _) if found.derived_from(c) => format!("any {c}Like"),
        _ => t.dovy(),
    }
}

/// How the shim calls the operator `sym` on the object `obj` with `args`.
fn op_call(sym: &str, obj: &str, args: &str, unary: bool) -> String {
    match sym {
        "[]" => format!("{obj}[{args}]"),
        "()" => format!("{obj}({args})"),
        _ if unary => format!("{sym}{obj}"),
        _ => format!("{obj} {sym} ({args})"),
    }
}

/// How the Dovy argument `n` of type `t` crosses: the shim's parameters
/// as Dovy declares them, the arguments, and what goes before and after
/// the call.
fn cross(
    n: &str,
    t: &Ty,
    found: &Found,
    fps: &mut Vec<String>,
    cargs: &mut Vec<String>,
    prelude: &mut String,
    post: &mut String,
) {
    match t {
        Ty::Int | Ty::Bool => {
            fps.push(format!("{n}: Int"));
            cargs.push(if *t == Ty::Bool { format!("if {n} then 1 else 0") } else { n.to_string() });
        }
        Ty::Enum(_) => {
            fps.push(format!("{n}: Int"));
            cargs.push(format!("Int({n}.raw)"));
        }
        Ty::Float => {
            fps.push(format!("{n}: f64"));
            cargs.push(n.to_string());
        }
        Ty::Str | Ty::CStr => {
            fps.push(format!("{n}_p: Ptr<u8>?, {n}_n: Int"));
            let _ = writeln!(prelude, "    let {n}B = {n}.bytes()\n    let {n}P = __bufferHold({n}B.toList())");
            let _ = writeln!(post, "    __bufferRelease({n}P)");
            cargs.push(format!("{n}P, {n}B.count"));
        }
        Ty::Ints | Ty::Floats => {
            fps.push(format!("{n}_p: Ptr<u8>?, {n}_n: Int"));
            let _ = writeln!(prelude, "    let {n}P = __bufferHold({n})");
            let _ = writeln!(post, "    __bufferRelease({n}P)");
            cargs.push(format!("{n}P, {n}.count"));
        }
        Ty::Strs => {
            fps.push(format!("{n}_p: Ptr<u8>?"));
            let _ = writeln!(
                prelude,
                "    let {n}B = cppbridge.__packStrings({n})\n    let {n}P = __bufferHold({n}B.toList())"
            );
            let _ = writeln!(post, "    __bufferRelease({n}P)");
            cargs.push(format!("{n}P"));
        }
        Ty::Class(_, Pass::Unique) => {
            // C++ owns it after the call: the Dovy object is closed then.
            fps.push(format!("{n}: Ptr<u8>?"));
            cargs.push(format!("{n}.__handle()"));
            let _ = writeln!(post, "    {n}.__taken()");
        }
        Ty::Class(c, _) => {
            fps.push(format!("{n}: Ptr<u8>?"));
            if found.derived_from(c) {
                let _ = writeln!(prelude, "    let {n}H = {n}.as{c}()");
                cargs.push(format!("{n}H.__handle()"));
            } else {
                cargs.push(format!("{n}.__handle()"));
            }
        }
        Ty::Opt(inner) => {
            fps.push(format!("{n}_has: Int"));
            cargs.push(format!("if {n} == null then 0 else 1"));
            if let Ty::Class(..) = &**inner {
                fps.push(format!("{n}: Ptr<u8>?"));
                cargs.push(format!("if {n} == null then null else {n}.__handle()"));
                return;
            }
            let default = match &**inner {
                Ty::Float => "0.0".to_string(),
                Ty::Bool => "false".to_string(),
                Ty::Str => "\"\"".to_string(),
                Ty::Enum(e) => {
                    let first = found.enums.iter().find(|x| x.name == *e).and_then(|x| x.variants.first());
                    format!("{e}.{}", first.map_or("", |v| v.0.as_str()))
                }
                _ => "0".to_string(),
            };
            let _ = writeln!(prelude, "    let {n}V = {n} ?? {default}");
            cross(&format!("{n}V"), inner, found, fps, cargs, prelude, post);
        }
        Ty::Objs(..) => {
            fps.push(format!("{n}_p: Ptr<u8>?, {n}_n: Int"));
            let _ = writeln!(prelude, "    let {n}P = cppbridge.__holdHandles({n}.map {{ it.__handle() }})");
            let _ = writeln!(post, "    cppbridge.__freeHandles({n}P)");
            cargs.push(format!("{n}P, {n}.count"));
        }
        Ty::Map(k, v) => {
            for (part, t, side) in [("Keys", k, "keys"), ("Vals", v, "values")] {
                let src = match &**t {
                    Ty::Enum(_) => format!("{n}.{side}.map {{ Int(it.raw) }}"),
                    Ty::Bool => format!("{n}.{side}.map {{ if it then 1 else 0 }}"),
                    _ => format!("{n}.{side}"),
                };
                let _ = writeln!(prelude, "    let {n}{part} = {src}");
                cross(&format!("{n}{part}"), &list_ty(t), found, fps, cargs, prelude, post);
            }
        }
        Ty::Func(sg) => {
            let k = found.sig(sg);
            fps.push(format!("{n}_id: Int, {n}_call: {}, {n}_drop: @Convention(C) (Int) -> Unit", sig_foreign(sg)));
            cargs.push(format!("__callbacks{k}.add({n}), __call{k}, __drop{k}"));
        }
        Ty::Unit => {}
    }
}

/// The Dovy value of a shim's result `cppR` of type `t`, or none for `Unit`.
fn taken(t: &Ty) -> Option<String> {
    Some(match t {
        Ty::Unit | Ty::Func(_) => return None,
        Ty::Int | Ty::Float => "cppR".into(),
        Ty::Bool => "cppR != 0".into(),
        Ty::Str | Ty::CStr => "cppbridge.__takeString(cppR)".into(),
        Ty::Ints => "cppbridge.__takeInts(cppR)".into(),
        Ty::Floats => "cppbridge.__takeFloats(cppR)".into(),
        Ty::Strs => "cppbridge.__takeStrings(cppR)".into(),
        Ty::Class(c, _) => format!("{c}.__of(cppR)"),
        Ty::Enum(e) => {
            format!(
                "{e}.fromRaw(i32(cppR)) ?? fail(\"the C++ code gave the {e} value ${{cppR}}, which none of its constants has\")"
            )
        }
        Ty::Opt(inner) => {
            let v = match &**inner {
                Ty::Float => "cppbridge.__takeFloats(cppR)[0]".to_string(),
                Ty::Str => "cppbridge.__takeString(cppR)".to_string(),
                Ty::Class(c, _) => format!("{c}.__of(cppR)"),
                Ty::Bool => "cppbridge.__takeInts(cppR)[0] != 0".to_string(),
                Ty::Enum(e) => format!(
                    "{e}.fromRaw(i32(cppbridge.__takeInts(cppR)[0])) ?? fail(\"the C++ code gave a {e} value none of its constants has\")"
                ),
                _ => "cppbridge.__takeInts(cppR)[0]".to_string(),
            };
            format!("if cppR == null then null else {v}")
        }
        Ty::Objs(c, _) => format!("cppbridge.__takeHandles(cppR).map {{ {c}.__of(it) }}"),
        Ty::Map(k, v) => format!(
            "cppbridge.__zip({}, {}, cppR)",
            map_take(k, "cppbridge.__part(cppR, 0)"),
            map_take(v, "cppbridge.__part(cppR, 1)")
        ),
    })
}

/// The C++ subclass `implement` makes of class number `i`: each virtual
/// function it overrides calls the Dovy function it holds, else C++'s own.
fn sub_cpp(ident: &str, i: usize, c: &Class, ov: &[VMethod], found: &Found) -> String {
    let full = &c.full;
    let mut out = format!("struct dovy_cpp_{ident}_sub{i} final : public {full} {{\n    using {full}::{};\n", c.short);
    for v in ov {
        let ps: Vec<String> = v.params.iter().map(|(_, t)| canon(t, found)).collect();
        let _ = writeln!(out, "    std::function<{} ({})> dovy_{};", canon(&v.ret, found), ps.join(", "), v.name);
    }
    for v in ov {
        let ps: Vec<String> = v
            .params
            .iter()
            .zip(&v.cpp_types)
            .enumerate()
            .map(|(k, ((_, t), w))| format!("{} a{k}", spell(w, t, found)))
            .collect();
        let args: Vec<String> = (0..v.params.len()).map(|k| format!("a{k}")).collect();
        let args = args.join(", ");
        let tail = if v.tail.is_empty() { String::new() } else { format!(" {}", v.tail) };
        let call = format!("dovy_{}({args})", v.name);
        let body = match (v.pure, &v.ret) {
            (true, Ty::Unit) => format!("        {call};\n"),
            (true, _) => format!("        return {call};\n"),
            (false, Ty::Unit) => format!(
                "        if (dovy_{}) {{\n            {call};\n            return;\n        }}\n        {full}::{}({args});\n",
                v.name, v.cpp
            ),
            (false, _) => format!(
                "        if (dovy_{}) {{\n            return {call};\n        }}\n        return {full}::{}({args});\n",
                v.name, v.cpp
            ),
        };
        let _ = write!(
            out,
            "\n    {} {}({}){tail} override {{\n{body}    }}\n",
            spell(&v.ret_cpp, &v.ret, found),
            v.cpp,
            ps.join(", ")
        );
    }
    out.push_str("};\n\n");
    out
}

/// The shim's C++ source and the Dovy package of bindings.
fn generate(header: &str, package: &str, found: &Found) -> (String, String) {
    // The package's name is a C identifier already.
    let ident = package;
    let mut cpp = format!(
        "// The shims of the C++ header \"{header}\" (chapter 15.6), generated by `dovy`. Do not edit.\n#include \"{header}\"\n{SHIM_HEAD}{SHIM_TAIL}\n"
    );
    for (k, s) in found.sigs.iter().enumerate() {
        cpp.push_str(&sig_cpp(ident, k, s, found));
    }
    for (i, c) in found.classes.iter().enumerate() {
        if let Some(ov) = &c.implement {
            cpp.push_str(&sub_cpp(ident, i, c, ov, found));
        }
    }
    cpp.push_str("extern \"C\" {\n");
    let mut foreign = String::new();
    let mut free = String::new();
    let mut members: HashMap<String, String> = HashMap::new();
    for (i, f) in found.funcs.iter().enumerate() {
        let sym = format!("dovy_cpp_{ident}_{i}");
        let class_full = f.class.as_deref().map(|c| found.full(c)).unwrap_or_default();
        let mut cps = Vec::new();
        let mut fps = Vec::new();
        let mut cargs = Vec::new();
        let mut prelude = String::new();
        let mut post = String::new();
        if f.kind == Kind::Method {
            cps.push("void *obj".to_string());
            fps.push("obj: Ptr<u8>?".to_string());
            cargs.push("__handle()".to_string());
        }
        for (n, t) in &f.params {
            cps.extend(c_params(n, t, found, ident));
            cross(n, t, found, &mut fps, &mut cargs, &mut prelude, &mut post);
        }
        cps.push("uint8_t **dovy_error".into());
        fps.push("error: Ptr<u8>?".into());
        cargs.push("cppE".into());
        let (cret, ret_stmt) = c_result(&f.ret, found);
        let _ = write!(cpp, "{cret} {sym}({}) {{\n    try {{\n", cps.join(", "));
        let cpp_args: Vec<String> =
            f.params.iter().zip(&f.cpp_types).map(|((n, t), ct)| cpp_arg(n, t, ct, found, ident)).collect();
        let args = cpp_args.join(", ");
        let stmt = match f.kind {
            Kind::Free => ret_stmt.replace('%', &format!("{}({args})", f.cpp)),
            Kind::Ctor => format!("return dovy_cpp_hold(dovy_cpp_own(new {class_full}({args})), dovy_error);"),
            Kind::Method => match &f.op {
                Some(o) => ret_stmt.replace(
                    '%',
                    &op_call(&o.sym, &format!("(**{})", handle(&class_full, "obj")), &args, f.params.is_empty()),
                ),
                None => ret_stmt.replace('%', &format!("(*{})->{}({args})", handle(&class_full, "obj"), f.cpp)),
            },
            Kind::Static => ret_stmt.replace('%', &format!("{class_full}::{}({args})", f.cpp)),
        };
        let _ = writeln!(cpp, "        {stmt}");
        let zero = match cret {
            "void" => "",
            "int64_t" => " 0",
            "double" => " 0.0",
            _ => " nullptr",
        };
        let _ = write!(
            cpp,
            "    }} catch (const std::exception &e) {{\n        dovy_cpp_threw_typed(dovy_error, dovy_cpp_type(e), e.what());\n    }} catch (...) {{\n        dovy_cpp_threw_typed(dovy_error, \"\", \"an exception that is not a std::exception\");\n    }}\n    return{zero};\n}}\n\n"
        );
        let fret = match &f.ret {
            Ty::Unit => None,
            Ty::Int | Ty::Bool | Ty::Enum(_) => Some("Int"),
            Ty::Float => Some("f64"),
            _ => Some("Ptr<u8>?"),
        };
        let _ = writeln!(
            foreign,
            "@Foreign\nunsafe fun {sym}({}){}",
            fps.join(", "),
            fret.map_or(String::new(), |r| format!(": {r}"))
        );
        // The Dovy function.
        let dps: Vec<String> = f.params.iter().map(|(n, t)| format!("{n}: {}", param_type(t, found))).collect();
        let value = taken(&f.ret);
        let take = if f.throws {
            format!(
                "    let cppX = cppbridge.__thrown(cppE)\n    if cppX != null {{\n        return Err(cppX)\n    }}\n    Ok({})\n",
                value.as_deref().unwrap_or("Unit")
            )
        } else {
            let check = "    cppbridge.__check(cppE)\n";
            match value {
                Some(v) => format!("{check}    {v}\n"),
                None => check.to_string(),
            }
        };
        let call_line = if f.ret == Ty::Unit {
            format!("    {sym}({})\n", cargs.join(", "))
        } else {
            format!("    let cppR = {sym}({})\n", cargs.join(", "))
        };
        let body = format!("    let cppE = cppbridge.__errors()\n{prelude}{call_line}{post}{take}");
        let what = match (&f.class, &f.op) {
            (Some(_), Some(o)) if o.free => format!("`{}` in C++, its left operand this object", f.cpp),
            (Some(_), Some(_)) => format!("`{class_full}::{}` in C++", f.cpp),
            (Some(_), None) => format!("`{class_full}::{}` in C++", f.cpp),
            (None, _) => format!("`{}` in C++", f.cpp),
        };
        let head = format!("{}({}): {} = unsafe {{\n", f.name, dps.join(", "), f.ret_dovy());
        let text = match f.kind {
            Kind::Free => format!("/// {what}.\npub unsafe fun {head}{body}}}\n\n"),
            Kind::Ctor | Kind::Static => {
                format!("    /// {what}.\n    pub unsafe static fun {head}{}    }}\n\n", indent(&body))
            }
            // An operator is a safe method: a trait's method cannot be
            // `unsafe`, and it stands for a Dovy operator.
            Kind::Method if f.op.is_some() => {
                format!("    /// {what}; what it throws fails the call.\n    pub fun {head}{}    }}\n\n", indent(&body))
            }
            Kind::Method => format!("    /// {what}.\n    pub unsafe fun {head}{}    }}\n\n", indent(&body)),
        };
        match &f.class {
            Some(c) => members.entry(c.clone()).or_default().push_str(&text),
            None => free.push_str(&text),
        }
    }
    let mut dovy = format!(
        "// Generated by `dovy` from the C++ header \"{header}\" (chapter 15.6). Do not edit: it is made again when the header changes.\n\nimport cppbridge\n\n{foreign}\n"
    );
    for (k, s) in found.sigs.iter().enumerate() {
        dovy.push_str(&sig_dovy(k, s));
    }
    for e in &found.enums {
        let _ = write!(dovy, "/// The C++ enum `{}`.\n@Layout(C)\npub enum {}: c.Int {{\n", e.full, e.name);
        for (n, v) in &e.variants {
            let _ = writeln!(dovy, "    {n} = {v}");
        }
        dovy.push_str("}\n\n");
    }
    for c in &found.classes {
        if found.derived_from(&c.name) {
            let _ = write!(
                dovy,
                "/// What can be used as a C++ `{}`: it and the classes that derive from it.\npub trait {}Like {{\n    fun as{}(): {}\n}}\n\n",
                c.full, c.name, c.name, c.name
            );
        }
    }
    for (i, c) in found.classes.iter().enumerate() {
        let (fullname, name) = (&c.full, &c.name);
        let del = format!("dovy_cpp_{ident}_delete{i}");
        let _ = write!(cpp, "void {del}(void *obj) {{\n    delete {};\n}}\n\n", handle(fullname, "obj"));
        let _ = writeln!(dovy, "@Foreign\nunsafe fun {del}(obj: Ptr<u8>?)\n");
        let mut traits = String::new();
        let mut extra = String::new();
        let ancestors = found.ancestors(name);
        if found.derived_from(name) {
            let _ = write!(traits, "{name}Like, ");
            let _ = write!(extra, "    /// This object, as the trait asks.\n    pub fun as{name}(): {name} = self\n\n");
        }
        // The methods it has: its own, then those of each ancestor it does
        // not hide, called on the ancestor's view of it.
        let mut has: Vec<String> = found
            .funcs
            .iter()
            .filter(|f| f.class.as_deref() == Some(name) && f.kind == Kind::Method)
            .map(|f| f.name.clone())
            .collect();
        for a in &ancestors {
            let ai = found.classes.iter().position(|k| k.name == *a).unwrap_or(0);
            let up = format!("dovy_cpp_{ident}_up{i}_{ai}");
            let afull = found.full(a);
            let _ = write!(
                cpp,
                "void *{up}(void *obj) {{\n    return new std::shared_ptr<{afull}>(*{});\n}}\n\n",
                handle(fullname, "obj")
            );
            let _ = writeln!(dovy, "@Foreign\nunsafe fun {up}(obj: Ptr<u8>?): Ptr<u8>?\n");
            let _ = write!(traits, "{a}Like, ");
            let _ = write!(
                extra,
                "    /// This object as a C++ `{afull}`, which shares it.\n    pub fun as{a}(): {a} = {a}.__of(unsafe {{ {up}(__handle()) }})\n\n"
            );
            for f in found.funcs.iter().filter(|f| f.class.as_deref() == Some(a.as_str()) && f.kind == Kind::Method) {
                if has.contains(&f.name) {
                    continue;
                }
                has.push(f.name.clone());
                let dps: Vec<String> = f.params.iter().map(|(n, t)| format!("{n}: {}", param_type(t, found))).collect();
                let args: Vec<&str> = f.params.iter().map(|(n, _)| n.as_str()).collect();
                let _ = write!(
                    extra,
                    "    /// `{afull}::{}` in C++, from the class it derives from.\n    pub unsafe fun {}({}): {} = unsafe {{ as{a}().{}({}) }}\n\n",
                    f.cpp,
                    f.name,
                    dps.join(", "),
                    f.ret_dovy(),
                    f.name,
                    args.join(", ")
                );
            }
        }
        // `dynamic_cast` from each class it derives from that has virtual
        // functions.
        for a in &ancestors {
            if !found.class(a).is_some_and(|k| k.polymorphic) || !c.polymorphic {
                continue;
            }
            let ai = found.classes.iter().position(|k| k.name == *a).unwrap_or(0);
            let down = format!("dovy_cpp_{ident}_down{i}_{ai}");
            let _ = write!(
                cpp,
                "void *{down}(void *obj) {{\n    auto p = std::dynamic_pointer_cast<{fullname}>(*{});\n    return p ? new std::shared_ptr<{fullname}>(p) : nullptr;\n}}\n\n",
                handle(&found.full(a), "obj")
            );
            let _ = writeln!(dovy, "@Foreign\nunsafe fun {down}(obj: Ptr<u8>?): Ptr<u8>?\n");
            let _ = write!(
                extra,
                "    /// `v` as a C++ `{fullname}` (`dynamic_cast`), or null when it is not one.\n    pub unsafe static fun from{a}(v: any {a}Like): {name}? = unsafe {{\n        let vH = v.as{a}()\n        let h = {down}(vH.__handle())\n        if h == null then null else {name}.__of(h)\n    }}\n\n"
            );
        }
        if let Some(ov) = &c.implement {
            for (j, (ps, ts)) in c.ctors.iter().enumerate() {
                let sym = format!("dovy_cpp_{ident}_impl{i}_{j}");
                let mut cps = Vec::new();
                let mut fps = Vec::new();
                let mut cargs = Vec::new();
                let mut prelude = String::new();
                let mut post = String::new();
                for (n, t) in ps {
                    cps.extend(c_params(n, t, found, ident));
                    cross(n, t, found, &mut fps, &mut cargs, &mut prelude, &mut post);
                }
                let taken: Vec<&str> = ps.iter().map(|(n, _)| n.as_str()).collect();
                let mut dps: Vec<String> = ps.iter().map(|(n, t)| format!("{n}: {}", param_type(t, found))).collect();
                let mut sets = String::new();
                let mut ids = String::new();
                let mut listed = Vec::new();
                for v in ov {
                    let sg = Sig { params: v.params.iter().map(|(_, t)| t.clone()).collect(), ret: v.ret.clone() };
                    let k = found.sig(&sg);
                    let o = if taken.contains(&v.name.as_str()) { format!("{}_", v.name) } else { v.name.clone() };
                    listed.push(format!("`{o}`"));
                    if v.pure {
                        dps.push(format!("{o}: {}", sg.dovy()));
                        let _ = writeln!(ids, "    let {o}Id = __callbacks{k}.add({o})");
                    } else {
                        dps.push(format!("{o}: ({})? = null", sg.dovy()));
                        let _ = writeln!(ids, "    let {o}Id = if {o} == null then 0 else __callbacks{k}.add({o})");
                    }
                    cps.push(format!("int64_t o_{}_id", v.name));
                    cps.push(format!("dovy_cpp_{ident}_cb{k} o_{}_call", v.name));
                    cps.push(format!("void (*o_{}_drop)(int64_t)", v.name));
                    fps.push(format!(
                        "o_{}_id: Int, o_{}_call: {}, o_{}_drop: @Convention(C) (Int) -> Unit",
                        v.name,
                        v.name,
                        sig_foreign(&sg),
                        v.name
                    ));
                    cargs.push(format!("{o}Id, __call{k}, __drop{k}"));
                    let _ = write!(
                        sets,
                        "        if (o_{0}_id != 0) {{\n            obj->dovy_{0} = dovy_cpp_{ident}_fn{k}(o_{0}_id, o_{0}_call, o_{0}_drop);\n        }}\n",
                        v.name
                    );
                }
                cps.push("uint8_t **dovy_error".into());
                fps.push("error: Ptr<u8>?".into());
                cargs.push("cppE".into());
                let args: Vec<String> = ps.iter().zip(ts).map(|((n, t), ct)| cpp_arg(n, t, ct, found, ident)).collect();
                let _ = write!(
                    cpp,
                    "void *{sym}({}) {{\n    try {{\n        auto obj = dovy_cpp_own(new dovy_cpp_{ident}_sub{i}({}));\n{sets}        return dovy_cpp_hold(std::shared_ptr<{fullname}>(obj), dovy_error);\n    }} catch (const std::exception &e) {{\n        dovy_cpp_threw_typed(dovy_error, dovy_cpp_type(e), e.what());\n    }} catch (...) {{\n        dovy_cpp_threw_typed(dovy_error, \"\", \"an exception that is not a std::exception\");\n    }}\n    return nullptr;\n}}\n\n",
                    cps.join(", "),
                    args.join(", ")
                );
                let _ = writeln!(dovy, "@Foreign\nunsafe fun {sym}({}): Ptr<u8>?\n", fps.join(", "));
                let body = format!(
                    "    let cppE = cppbridge.__errors()\n{prelude}{ids}    let cppR = {sym}({})\n{post}    let cppX = cppbridge.__thrown(cppE)\n    if cppX != null {{\n        return Err(cppX)\n    }}\n    Ok({name}.__of(cppR))\n",
                    cargs.join(", ")
                );
                let _ = write!(
                    extra,
                    "    /// A C++ `{fullname}` whose virtual functions call the Dovy functions given ({}); one left out keeps C++'s own.\n    pub unsafe static fun {}({}): Result<{name}, cppbridge.CppError> = unsafe {{\n{}    }}\n\n",
                    listed.join(", "),
                    c.implement_names[j],
                    dps.join(", "),
                    indent(&body)
                );
            }
        }
        // Its operators' traits: the first operator of each.
        for f in found.funcs.iter().filter(|f| f.class.as_deref() == Some(name.as_str())) {
            let Some(o) = &f.op else { continue };
            let Some(tr) = o.tr else { continue };
            let method = op_method(&o.sym, f.params.len() + 1).map_or("", |m| m.0);
            if f.name != method {
                continue;
            }
            match (tr, f.params.first()) {
                ("Ord", _) => {
                    let _ = write!(traits, "Ord, ");
                    let _ = write!(
                        extra,
                        "    /// C++'s `<`, both ways.\n    pub override fun compare(other: {name}): Int = if {method}(other) then -1 else if other.{method}(self) then 1 else 0\n\n"
                    );
                }
                (_, None) => {
                    let _ = write!(traits, "{tr}<{}>, ", f.ret.dovy());
                }
                (_, Some((_, t))) if param_type(t, found) == t.dovy() => {
                    let _ = write!(traits, "{tr}<{}, {}>, ", t.dovy(), f.ret.dovy());
                }
                _ => {}
            }
        }
        // A class C++ may take (`std::unique_ptr`): closed once it did.
        let taken_by_cpp = found
            .funcs
            .iter()
            .any(|f| f.params.iter().any(|(_, t)| *t == Ty::Class(name.clone(), Pass::Unique)))
            || found.classes.iter().any(|k| {
                k.implement.is_some()
                    && k.ctors.iter().any(|(ps, _)| ps.iter().any(|(_, t)| *t == Ty::Class(name.clone(), Pass::Unique)))
            });
        if taken_by_cpp {
            let given = format!("dovy_cpp_{ident}_given{i}");
            let _ = write!(cpp, "int64_t {given}(void *obj) {{\n    return dovy_cpp_given<{fullname}>(obj);\n}}\n\n");
            let _ = writeln!(dovy, "@Foreign\nunsafe fun {given}(obj: Ptr<u8>?): Int\n");
            let _ = write!(
                extra,
                "    // After a call that gave this object to C++ (`std::unique_ptr`): closed if C++ took it.\n    internal fun __taken() {{\n        if handle != null and unsafe {{ {given}(handle) }} != 0 {{\n            close()\n        }}\n    }}\n\n"
            );
        }
        let _ = write!(
            dovy,
            "/// The C++ class `{fullname}`: an object of it, released when it is closed or no longer reached.\npub(read) class {name}(var handle: Ptr<u8>?) : {traits}Closeable {{\n{}{extra}    internal static fun __of(h: Ptr<u8>?): {name} = {name}(h)\n\n    internal fun __handle(): Ptr<u8>? = handle ?? fail(\"this {name} is closed\")\n\n    /// Release the C++ object now.\n    pub fun close() {{\n        if handle != null {{\n            unsafe {{ {del}(handle) }}\n            handle = null\n        }}\n    }}\n}}\n\n",
            members.get(name).map_or("", |s| s.as_str())
        );
    }
    cpp.push_str("}\n");
    dovy.push_str(&free);
    dovy.push_str(&namespaces(found));
    if !found.skipped.is_empty() {
        dovy.push_str("// Not bound:\n");
        for (n, why) in &found.skipped {
            let _ = writeln!(dovy, "// - `{n}`: {why}");
        }
    }
    (cpp, dovy)
}

/// The names of each namespace, for the packages `import cpp
/// "x.hpp::ns"` makes: `// namespace geo: Box, Point2 as Point, area`.
fn namespaces(found: &Found) -> String {
    let mut order: Vec<String> = Vec::new();
    let mut names: HashMap<String, Vec<String>> = HashMap::new();
    let mut add = |ns: String, flat: &str, local: &str| {
        if ns.is_empty() {
            return;
        }
        let ns = ns.trim_end_matches(':').to_string();
        if !order.contains(&ns) {
            order.push(ns.clone());
        }
        let entry = if flat == local { flat.to_string() } else { format!("{flat} as {local}") };
        names.entry(ns).or_default().push(entry);
    };
    for e in &found.enums {
        add(namespace_of(&e.full), &e.name, &e.local);
    }
    for c in &found.classes {
        if found.derived_from(&c.name) {
            add(namespace_of(&c.full), &format!("{}Like", c.name), &format!("{}Like", c.local));
        }
        add(namespace_of(&c.full), &c.name, &c.local);
    }
    for f in found.funcs.iter().filter(|f| f.kind == Kind::Free) {
        add(namespace_of(&f.cpp), &f.name, &f.local);
    }
    let mut out = String::new();
    for ns in &order {
        let _ = writeln!(out, "// namespace {ns}: {}", names[ns].join(", "));
    }
    if !out.is_empty() {
        out.insert_str(0, "\n// The names of each C++ namespace, for `import cpp \"header::namespace\"`.\n");
    }
    out
}

fn indent(s: &str) -> String {
    s.lines().map(|l| if l.is_empty() { String::new() } else { format!("    {l}\n") }).collect()
}

/// clang++: `DOVY_CLANGXX`, else `clang++` beside the clang `dovy` uses.
fn clangxx() -> String {
    if let Ok(c) = std::env::var("DOVY_CLANGXX") {
        return c;
    }
    if let Ok(c) = std::env::var("DOVY_CLANG") {
        let p = Path::new(&c);
        if let Some(dir) = p.parent() {
            let candidate = dir.join(if cfg!(windows) { "clang++.exe" } else { "clang++" });
            if candidate.exists() {
                return candidate.display().to_string();
            }
        }
    }
    "clang++".into()
}

/// A precompiled header of the system headers `header` includes, so that
/// clang++'s description of it leaves them out: `<string>` alone is over a
/// hundred megabytes of it. None when the header is not found or the
/// headers do not compile on their own (an include under `#if`), and then
/// the description has everything.
fn system_pch(dir: &Path, package: &str, header: &str, flags: &[String]) -> Option<PathBuf> {
    let found = flags
        .iter()
        .filter_map(|f| f.strip_prefix("-I"))
        .map(|d| Path::new(d).join(header))
        .chain(std::iter::once(PathBuf::from(header)))
        .find(|p| p.is_file())?;
    let text = std::fs::read_to_string(found).ok()?;
    let includes: Vec<&str> = text.lines().map(str::trim).filter(|l| l.starts_with("#include <")).collect();
    if includes.is_empty() {
        return None;
    }
    let inc = dir.join(format!("{package}.system.hpp"));
    let pch = dir.join(format!("{package}.system.pch"));
    let wanted = format!("{}\n", includes.join("\n"));
    if std::fs::read_to_string(&inc).ok().as_deref() == Some(wanted.as_str()) && pch.exists() {
        return Some(pch);
    }
    std::fs::write(&inc, &wanted).ok()?;
    let done = Command::new(clangxx())
        .args(["-x", "c++-header", "-std=c++17", "-w"])
        .args(flags)
        .arg(&inc)
        .arg("-o")
        .arg(&pch)
        .output()
        .ok()?;
    if !done.status.success() {
        let _ = std::fs::remove_file(&inc);
        return None;
    }
    Some(pch)
}

/// The bindings of `header`, made or read from the cache in `dir`: the
/// package's text and the shim's object.
fn bindings(dir: &Path, package: &str, header: &str, flags: &[String]) -> Result<(String, PathBuf), String> {
    // Microsoft's C++ library refuses a clang older than the one it was
    // tested with, unless this says to go on: a Visual Studio is often
    // newer than the LLVM beside it, and what clang then cannot read it
    // says itself.
    let mut flags = flags.to_vec();
    if crate::targets::msvc(crate::targets::current()) {
        flags.push("-D_ALLOW_COMPILER_AND_STL_VERSION_MISMATCH".into());
    }
    let flags = flags.as_slice();
    let out = dir.join(format!("{package}.dovy"));
    let obj = dir.join(format!("{package}.shims.o"));
    let stamp = dir.join(format!("{package}.stamp"));
    let key = format!("{GENERATOR}\n{}\n{}\n{header}\n", clangxx(), flags.join(" "));
    if let (Ok(text), Ok(s)) = (std::fs::read_to_string(&out), std::fs::read_to_string(&stamp))
        && let Some(deps) = s.strip_prefix(&key)
        && deps.lines().all(|l| l.split_once('\t').is_some_and(|(t, p)| crate::cimport::mtime(Path::new(p)) == t))
        && obj.exists()
    {
        return Ok((text, obj));
    }
    let no_clang =
        |e: std::io::Error| format!("`import cpp` needs clang++ ({e}); install clang, or name it with DOVY_CLANGXX");
    let source = dir.join(format!("{package}.cpp"));
    let depfile = dir.join(format!("{package}.d"));
    std::fs::write(&source, format!("#include \"{header}\"\n"))
        .map_err(|e| format!("cannot write {}: {e}", source.display()))?;
    let describe = || {
        let mut ast = Command::new(clangxx());
        ast.args(["-x", "c++", "-std=c++17", "-fsyntax-only", "-Xclang", "-ast-dump=json", "-MD", "-MF"])
            .arg(&depfile)
            .args(flags);
        let pch = system_pch(dir, package, header, flags);
        if let Some(pch) = &pch {
            ast.arg("-include-pch").arg(pch);
        }
        ast.arg(&source).output().map(|o| (o, pch.is_some()))
    };
    let (mut ast, with_pch) = describe().map_err(no_clang)?;
    if !ast.status.success() && with_pch {
        // A precompiled header another clang++ made, or one for another
        // version of the system, is refused: make it again, once.
        let _ = std::fs::remove_file(dir.join(format!("{package}.system.hpp")));
        ast = describe().map_err(no_clang)?.0;
    }
    if !ast.status.success() {
        return Err(format!("clang++ could not read the header:\n{}", String::from_utf8_lossy(&ast.stderr).trim_end()));
    }
    let tree: serde_json::Value = serde_json::from_slice(&ast.stdout)
        .map_err(|e| format!("clang++'s description of the header could not be read: {e}"))?;
    let found = find(&tree, header);
    let (shim, text) = generate(header, package, &found);
    let shim_file = dir.join(format!("{package}.shims.cpp"));
    std::fs::write(&shim_file, shim).map_err(|e| format!("cannot write {}: {e}", shim_file.display()))?;
    let mut cc = Command::new(clangxx());
    cc.args(["-c", "-O2", "-w", "-x", "c++", "-std=c++17"]).args(flags).arg(&shim_file).arg("-o").arg(&obj);
    if !crate::targets::current().contains("windows") {
        cc.arg("-fPIC");
    }
    let done = cc.output().map_err(no_clang)?;
    if !done.status.success() {
        return Err(format!(
            "clang++ could not compile the shims of the header:\n{}",
            String::from_utf8_lossy(&done.stderr).trim_end()
        ));
    }
    std::fs::write(&out, &text).map_err(|e| format!("cannot write {}: {e}", out.display()))?;
    let mut s = key;
    for p in crate::cimport::read_depfile(&depfile) {
        let _ = writeln!(s, "{}\t{}", crate::cimport::mtime(&p), p.display());
    }
    let _ = std::fs::write(&stamp, s);
    Ok((text, obj))
}

/// Bind the headers of the program's `import cpp`, and link the shims and
/// the C++ standard library.
/// The package name `dovy bind cpp` gives a header: its stem, as an
/// identifier.
fn bind_name(header: &str) -> String {
    let stem = header.rsplit(['/', '\\']).next().unwrap_or(header);
    let stem = stem.split('.').next().unwrap_or(stem);
    let mut out: String = stem.chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '_' }).collect();
    if out.is_empty() || out.starts_with(|c: char| c.is_ascii_digit()) {
        out.insert(0, '_');
    }
    out
}

/// `dovy bind cpp HEADER`: write the package of bindings and its shims to
/// `out` (`bindings/<name>` by default), to read them or to start a
/// curated wrapper from; `import cpp` never needs them. Gives what it
/// says when done.
pub fn bind(header: &Path, name: Option<&str>, out: Option<&Path>, include: &[PathBuf]) -> Result<String, String> {
    let shown = header.display().to_string();
    let file = header.file_name().and_then(|f| f.to_str()).unwrap_or("");
    if file.is_empty() || !header.is_file() {
        return Err(format!("{shown} is not a header that can be read"));
    }
    let name = name.map_or_else(|| bind_name(file), str::to_string);
    let first = name.chars().next().unwrap_or('0');
    if !(first.is_ascii_alphabetic() || first == '_') || !name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') {
        return Err(format!("`{name}` cannot name a package: use letters, digits and `_`"));
    }
    let out = out.map_or_else(|| PathBuf::from("bindings").join(&name), Path::to_path_buf);
    let mut flags: Vec<String> = include.iter().map(|d| format!("-I{}", d.display())).collect();
    let parent = header.parent().filter(|p| !p.as_os_str().is_empty()).unwrap_or(Path::new("."));
    flags.push(format!("-I{}", parent.display()));
    let cache = std::env::temp_dir().join(format!("dovy-bind-{}", std::process::id()));
    std::fs::create_dir_all(&cache).map_err(|e| format!("cannot create {}: {e}", cache.display()))?;
    let made = bindings(&cache, &name, file, &flags).and_then(|(text, _)| {
        std::fs::create_dir_all(&out).map_err(|e| format!("cannot create {}: {e}", out.display()))?;
        let package = out.join(format!("{name}.dovy"));
        let shims = out.join(format!("{name}.shims.cpp"));
        std::fs::copy(cache.join(format!("{name}.shims.cpp")), &shims)
            .map_err(|e| format!("cannot write {}: {e}", shims.display()))?;
        std::fs::write(&package, &text).map_err(|e| format!("cannot write {}: {e}", package.display()))?;
        let left = text.lines().filter(|l| l.starts_with("// - `")).count();
        Ok(format!(
            "Wrote {} and {} from {shown} ({left} not bound, listed at the end of the package)",
            package.display(),
            shims.display()
        ))
    });
    let _ = std::fs::remove_dir_all(&cache);
    made
}

/// The package of the C++ namespace `ns` of a header: what its bindings
/// (`text`, the package `package`) list for it, re-exported under its C++
/// names.
fn namespace_package(text: &str, package: &str, header: &str, ns: &str) -> Result<String, String> {
    let head = format!("// namespace {ns}: ");
    let Some(line) = text.lines().find(|l| l.starts_with(&head)) else {
        return Err(format!("the header binds nothing in the namespace `{ns}`"));
    };
    let mut plain = Vec::new();
    let mut out = format!(
        "// The C++ namespace `{ns}` of \"{header}\" (chapter 15.6), generated by `dovy`: its names in the header's bindings.\n\n"
    );
    let mut renamed = String::new();
    for entry in line[head.len()..].split(", ") {
        match entry.split_once(" as ") {
            Some((flat, local)) => {
                let _ = writeln!(renamed, "pub import {package}.{flat} as {local}");
            }
            None => plain.push(entry),
        }
    }
    if !plain.is_empty() {
        let _ = writeln!(out, "pub import {package}.{{{}}}", plain.join(", "));
    }
    out.push_str(&renamed);
    Ok(out)
}

pub fn add_bindings(unit: &mut Unit) -> Result<(), String> {
    let mut wanted: Vec<(Option<usize>, String, usize)> = Vec::new();
    for (i, f) in unit.files.iter().enumerate() {
        if !f.text.contains("import") {
            continue;
        }
        let parse = unit.scan_parse(i);
        for decl in parse.tree().decls() {
            let Some(imp) = ForeignImport::of(&decl) else { continue };
            let scope = unit.file_scope.get(i).copied();
            if imp.lang == "cpp" && !wanted.iter().any(|(s, h, _)| *s == scope && *h == imp.target) {
                wanted.push((scope, imp.target, i));
            }
        }
    }
    if wanted.is_empty() {
        return Ok(());
    }
    let dir = unit.out_dir.join("cpp");
    std::fs::create_dir_all(&dir).map_err(|e| format!("cannot create {}: {e}", dir.display()))?;
    let mut made: HashMap<String, (PathBuf, String)> = HashMap::new();
    let mut pushed: Vec<(Option<usize>, String)> = Vec::new();
    // `"shapes.hpp::geo"`: the namespace `geo` of the header's bindings.
    let mut all: Vec<(Option<usize>, String, usize, Option<String>)> = Vec::new();
    for (scope, target, first) in wanted {
        match target.split_once("::") {
            Some((h, ns)) => {
                all.push((scope, h.to_string(), first, None));
                all.push((scope, h.to_string(), first, Some(ns.to_string())));
            }
            None => all.push((scope, target, first, None)),
        }
    }
    for (scope, header, first, ns) in all {
        let package =
            ForeignImport { lang: "cpp".into(), target: header.clone(), alias: None, target_range: Default::default() }
                .package();
        let prefix = match scope.and_then(|s| unit.scopes.get(s)) {
            Some(s) if !s.prefix.is_empty() => format!("{}.", s.prefix),
            _ => String::new(),
        };
        if let Some(ns) = ns {
            let target = format!("{header}::{ns}");
            let sub = ForeignImport {
                lang: "cpp".into(),
                target: target.clone(),
                alias: None,
                target_range: Default::default(),
            }
            .package();
            let text = namespace_package(&made[&header].1, &format!("{prefix}{package}"), &header, &ns)
                .map_err(|e| format!("{}: `import cpp \"{target}\"`: {e}", unit.files[first].display))?;
            unit.files.push(File {
                display: format!("<cpp \"{target}\">"),
                path: dir.join(format!("{sub}.dovy")),
                text,
                package: format!("{prefix}{sub}"),
                generated: true,
                script: false,
            });
            if let Some(s) = scope {
                unit.file_scope.push(s);
            }
            continue;
        }
        if pushed.contains(&(scope, header.clone())) {
            continue;
        }
        pushed.push((scope, header.clone()));
        if !made.contains_key(&header) {
            let mut flags = crate::toolchain::current()?.target_flags();
            flags.extend(unit.c_libs.cflags.iter().cloned());
            if let Some(root) = &unit.root {
                flags.push(format!("-I{}", root.display()));
            }
            if let Some(parent) = unit.files[first].path.parent() {
                flags.push(format!("-I{}", parent.display()));
            }
            let (text, obj) = bindings(&dir, &package, &header, &flags)
                .map_err(|e| format!("{}: `import cpp \"{header}\"`: {e}", unit.files[first].display))?;
            unit.c_libs.link.push(obj.display().to_string());
            made.insert(header.clone(), (dir.join(format!("{package}.dovy")), text));
        }
        let (path, text) = made[&header].clone();
        let full = format!("{prefix}{package}");
        unit.files.push(File {
            display: format!("<cpp \"{header}\">"),
            path,
            text,
            package: full,
            generated: true,
            script: false,
        });
        if let Some(s) = scope {
            unit.file_scope.push(s);
        }
    }
    // The C++ standard library: libc++ on Apple's systems, libstdc++ on
    // the others; MSVC's links by itself.
    let target = crate::targets::current();
    let lib = if target.contains("apple") {
        Some("-lc++")
    } else if target.contains("windows") && !target.contains("gnu") {
        None
    } else {
        Some("-lstdc++")
    };
    if let Some(l) = lib
        && !unit.c_libs.link.iter().any(|x| x == l)
    {
        unit.c_libs.link.push(l.into());
    }
    if target.contains("linux") && !unit.c_libs.link.iter().any(|l| l == "-lm") {
        unit.c_libs.link.push("-lm".into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn results_and_types() {
        assert_eq!(result_of("int (int, int)"), "int");
        assert_eq!(result_of("std::vector<int> (const std::vector<int> &) const"), "std::vector<int>");
        assert_eq!(result_of("void (double (*)(double))"), "void");
        let idx = Index {
            classes: vec![("geo::Rect".to_string(), "Rect".to_string()), ("Rect".to_string(), "Rect".to_string())],
            enums: vec![("geo::Color".to_string(), "Color".to_string())],
            ns: String::new(),
        };
        assert_eq!(ty_of("const std::string &", &idx, true), Ok(Ty::Str));
        assert_eq!(ty_of("std::vector<int>", &idx, false), Ok(Ty::Ints));
        assert_eq!(ty_of("const geo::Rect &", &idx, true), Ok(Ty::Class("Rect".into(), Pass::Ref)));
        assert_eq!(ty_of("std::unique_ptr<Rect>", &idx, false), Ok(Ty::Class("Rect".into(), Pass::Unique)));
        assert_eq!(ty_of("std::shared_ptr<Rect>", &idx, true), Ok(Ty::Class("Rect".into(), Pass::Shared)));
        assert_eq!(ty_of("const std::shared_ptr<geo::Rect> &", &idx, true), Ok(Ty::Class("Rect".into(), Pass::Shared)));
        assert_eq!(ty_of("geo::Color", &idx, false), Ok(Ty::Enum("Color".into())));
        assert!(ty_of("geo::Color &", &idx, true).is_err());
        assert!(ty_of("Rect &", &idx, false).is_err());
        assert!(ty_of("int &", &idx, true).is_err());
        assert_eq!(ty_of("const char *", &idx, true), Ok(Ty::CStr));
        assert_eq!(ty_of("std::unique_ptr<Rect>", &idx, true), Ok(Ty::Class("Rect".into(), Pass::Unique)));
        assert_eq!(ty_of("std::unique_ptr<Rect> &&", &idx, true), Ok(Ty::Class("Rect".into(), Pass::Unique)));
        assert_eq!(
            ty_of("const std::map<std::string, Rect> &", &idx, true),
            Ok(Ty::Map(Box::new(Ty::Str), Box::new(Ty::Class("Rect".into(), Pass::Value))))
        );
        assert!(ty_of("std::map<Rect, int>", &idx, true).is_err());
        assert_eq!(Index { ns: "geo::".into(), ..idx.clone() }.class("Rect"), Some("Rect".into()));
        assert_eq!(namespace_of("geo::inner::Box<a::B>"), "geo::inner::");
        assert_eq!(op_method("+", 2), Ok(("add", Some("Add"))));
        assert_eq!(op_method("-", 1), Ok(("neg", Some("Neg"))));
        assert!(op_method("+=", 2).is_err() && op_method("bool", 1).is_err());
        assert_eq!(instance_name("Box", &["int".into()]), "BoxInt");
        assert_eq!(instance_name("Pair", &["std::string".into(), "double".into()]), "PairStringDouble");
    }
}
