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
//! results). A namespace's names are bound without it. Each binding is an
//! `unsafe` function, as a C function is: the compiler cannot check what
//! the C++ code does. What it throws fails the call with its `what()`. Anything else is listed, with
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
const GENERATOR: &str = concat!("dovy-cppbridge 2 ", env!("CARGO_PKG_VERSION"));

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
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Pass {
    Value,
    Ref,
    Ptr,
    Unique,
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
            Ty::Class(n, _) => n.clone(),
        }
    }
}

const INTS: [&str; 30] = [
    "int", "long", "long long", "short", "unsigned int", "unsigned", "unsigned long", "unsigned long long",
    "unsigned short", "signed char", "unsigned char", "size_t", "std::size_t", "ptrdiff_t", "std::ptrdiff_t",
    "int8_t", "int16_t", "int32_t", "int64_t", "uint8_t", "uint16_t", "uint32_t", "uint64_t", "std::int8_t",
    "std::int16_t", "std::int32_t", "std::int64_t", "std::uint8_t", "std::uint32_t", "std::uint64_t",
];

const STRINGS: [&str; 5] =
    ["std::string", "std::basic_string<char>", "std::__cxx11::basic_string<char>", "string", "std::string_view"];

/// The type a qualType names, for a parameter (`param`) or a result.
fn ty_of(q: &str, classes: &[(String, String)], param: bool) -> Result<Ty, String> {
    let mut t = q.trim().to_string();
    let constant = t.starts_with("const ");
    if constant {
        t = t["const ".len()..].trim().to_string();
    }
    let mut pass = Pass::Value;
    if let Some(s) = t.strip_suffix("&&") {
        return Err(format!("`{q}`: an rvalue reference ({s}&&) is not bound yet"));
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
    let class = |name: &str| classes.iter().find(|(full, short)| full == name || short == name).map(|(_, s)| s.clone());
    if let Some(inner) = base.strip_prefix("std::unique_ptr<").and_then(|r| r.strip_suffix('>')) {
        let inner = inner.trim();
        return match class(inner) {
            Some(c) if !param && pass == Pass::Value => Ok(Ty::Class(c, Pass::Unique)),
            _ => Err(format!("`{q}`: only a `std::unique_ptr` of a bound class, as a result, is bound")),
        };
    }
    if let Some(c) = class(base) {
        if !param && pass != Pass::Value {
            return Err(format!("`{q}`: a reference or pointer result is not bound: who owns it is not known"));
        }
        return Ok(Ty::Class(c, pass));
    }
    // Numbers, strings and vectors cross by value; a constant reference is
    // read only, so it crosses the same way.
    if pass == Pass::Ptr || (pass == Pass::Ref && !constant) {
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
        return Err(format!("`{q}`: a `std::vector` of numbers or strings is bound, not of `{inner}`"));
    }
    Err(format!("`{q}` is not bound yet"))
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

/// A function the bindings call: what it is in C++ and in Dovy.
struct Func {
    /// The class it belongs to, for a member.
    class: Option<String>,
    /// How C++ names it: `geo::add`, or the method's name.
    cpp: String,
    /// Its Dovy name, made unique among its overloads.
    name: String,
    params: Vec<(String, Ty)>,
    /// Each parameter's type as C++ writes it.
    cpp_types: Vec<String>,
    ret: Ty,
    kind: Kind,
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Kind {
    Free,
    Ctor,
    Method,
    Static,
}

/// The classes and functions of the header, with what is not bound.
#[derive(Default)]
struct Found {
    /// Each class: its full C++ name and its Dovy name.
    classes: Vec<(String, String)>,
    funcs: Vec<Func>,
    skipped: Vec<(String, String)>,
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

fn flag(d: &serde_json::Value, key: &str) -> bool {
    d.get(key).and_then(|b| b.as_bool()) == Some(true)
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
    for c in d.get("inner").and_then(|i| i.as_array()).into_iter().flatten() {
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

/// The declarations of the header itself, in order, namespaces opened,
/// with their qualified names.
fn own_decls<'a>(
    inner: &'a [serde_json::Value],
    header: &str,
    prefix: &str,
    current: &mut String,
    out: &mut Vec<(String, &'a serde_json::Value)>,
) {
    for d in inner {
        track(d.get("loc"), current);
        let own = is_header(current, header);
        let range = d.get("range");
        track(range.and_then(|r| r.get("begin")), current);
        track(range.and_then(|r| r.get("end")), current);
        let children = d.get("inner").and_then(|i| i.as_array());
        match kind(d) {
            // A namespace is walked wherever it opens: the header may
            // reopen one of another file.
            "NamespaceDecl" | "LinkageSpecDecl" => {
                let ns = if kind(d) == "NamespaceDecl" { format!("{prefix}{}::", name(d)) } else { prefix.to_string() };
                if let Some(i) = children {
                    own_decls(i, header, &ns, current, out);
                }
                continue;
            }
            "CXXRecordDecl" | "FunctionDecl" | "FunctionTemplateDecl" | "ClassTemplateDecl" if own => {
                out.push((format!("{prefix}{}", name(d)), d));
            }
            _ => {}
        }
        for c in children.into_iter().flatten() {
            track(c.get("loc"), current);
            track_rest(c, current);
        }
    }
}

type Params = (Vec<(String, Ty)>, Vec<String>);

fn params_of(d: &serde_json::Value, classes: &[(String, String)]) -> Result<Params, String> {
    let mut out = Vec::new();
    let mut types = Vec::new();
    for (i, p) in d.get("inner").and_then(|i| i.as_array()).into_iter().flatten().enumerate() {
        if kind(p) != "ParmVarDecl" {
            continue;
        }
        let n = if name(p).is_empty() { format!("a{i}") } else { dovy_name(name(p)) };
        out.push((n, ty_of(qual(p), classes, true)?));
        types.push(qual(p).to_string());
    }
    Ok((out, types))
}

fn find(tree: &serde_json::Value, header: &str) -> Found {
    let empty = Vec::new();
    let inner = tree.get("inner").and_then(|i| i.as_array()).unwrap_or(&empty);
    let mut decls = Vec::new();
    own_decls(inner, header, "", &mut String::new(), &mut decls);
    let mut found = Found::default();
    // The classes first, so that signatures can name each other's.
    for (full, d) in &decls {
        if kind(d) == "CXXRecordDecl" && flag(d, "completeDefinition") && !name(d).is_empty() {
            let tag = d.get("tagUsed").and_then(|t| t.as_str()).unwrap_or("");
            if tag == "class" || tag == "struct" {
                if !found.classes.iter().any(|(_, s)| s == name(d)) {
                    found.classes.push((full.clone(), name(d).to_string()));
                }
            }
        }
    }
    let classes = found.classes.clone();
    let mut used: HashMap<(Option<String>, String), usize> = HashMap::new();
    let mut unique = |class: &Option<String>, base: &str| -> String {
        let n = used.entry((class.clone(), base.to_string())).or_insert(0);
        *n += 1;
        if *n == 1 { base.to_string() } else { format!("{base}{n}") }
    };
    for (full, d) in &decls {
        let short = full.rsplit("::").next().unwrap_or(full).to_string();
        match kind(d) {
            "FunctionTemplateDecl" | "ClassTemplateDecl" => {
                found.skipped.push((short.clone(), "a template: bind an explicit instance through a thin wrapper".into()))
            }
            "FunctionDecl" => {
                let n = name(d);
                if n.starts_with("operator") {
                    found.skipped.push((short.clone(), "an operator".into()));
                    continue;
                }
                if flag(d, "variadic") {
                    found.skipped.push((short.clone(), "variadic".into()));
                    continue;
                }
                let sig = params_of(d, &classes).and_then(|p| Ok((p, ty_of(result_of(qual(d)), &classes, false)?)));
                match sig {
                    Ok(((params, cpp_types), ret)) => {
                        let name = unique(&None, &dovy_name(n));
                        found.funcs.push(Func {
                            class: None,
                            cpp: full.clone(),
                            name,
                            params,
                            cpp_types,
                            ret,
                            kind: Kind::Free,
                        });
                    }
                    Err(e) => found.skipped.push((short.clone(), e)),
                }
            }
            "CXXRecordDecl" if flag(d, "completeDefinition") && !name(d).is_empty() => {
                let class = name(d).to_string();
                let tag = d.get("tagUsed").and_then(|t| t.as_str()).unwrap_or("");
                let mut public = tag == "struct";
                let mut abstract_class = false;
                let mut made_ctor = false;
                for m in d.get("inner").and_then(|i| i.as_array()).into_iter().flatten() {
                    if kind(m) == "CXXMethodDecl" && flag(m, "pure") {
                        abstract_class = true;
                    }
                }
                for m in d.get("inner").and_then(|i| i.as_array()).into_iter().flatten() {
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
                        "CXXMethodDecl" if m.get("storageClass").and_then(|s| s.as_str()) == Some("static") => {
                            Kind::Static
                        }
                        "CXXMethodDecl" => Kind::Method,
                        "FunctionTemplateDecl" => {
                            found.skipped.push((what, "a template".into()));
                            continue;
                        }
                        _ => continue,
                    };
                    if mname.starts_with("operator") {
                        found.skipped.push((what, "an operator".into()));
                        continue;
                    }
                    if k == Kind::Ctor && abstract_class {
                        continue;
                    }
                    let (params, cpp_types) = match params_of(m, &classes) {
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
                        match ty_of(result_of(qual(m)), &classes, false) {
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
                    let n = unique(&Some(class.clone()), &base);
                    made_ctor |= k == Kind::Ctor;
                    found.funcs.push(Func {
                        class: Some(class.clone()),
                        cpp: mname.to_string(),
                        name: n,
                        params,
                        cpp_types,
                        ret,
                        kind: k,
                    });
                }
                // A class with no constructor of its own is made with the
                // one C++ gives it.
                let implicit = d.get("definitionData").and_then(|x| x.get("defaultCtor")).is_some_and(|c| {
                    c.get("exists").and_then(|b| b.as_bool()) != Some(false) && !flag(c, "userProvided")
                });
                if !made_ctor && !abstract_class && !d.get("definitionData").is_some_and(|x| flag(x, "hasUserDeclaredConstructor")) && implicit {
                    let n = unique(&Some(class.clone()), "create");
                    found.funcs.push(Func {
                        class: Some(class.clone()),
                        cpp: class.clone(),
                        name: n,
                        params: Vec::new(),
                        cpp_types: Vec::new(),
                        ret: Ty::Class(class.clone(), Pass::Value),
                        kind: Kind::Ctor,
                    });
                }
            }
            _ => {}
        }
    }
    found
}

/// The C parameters a Dovy-facing type crosses as.
fn c_params(n: &str, t: &Ty) -> Vec<String> {
    match t {
        Ty::Int | Ty::Bool => vec![format!("int64_t {n}")],
        Ty::Float => vec![format!("double {n}")],
        Ty::Str | Ty::CStr => vec![format!("const char *{n}_p"), format!("int64_t {n}_n")],
        Ty::Ints => vec![format!("const int64_t *{n}_p"), format!("int64_t {n}_n")],
        Ty::Floats => vec![format!("const double *{n}_p"), format!("int64_t {n}_n")],
        Ty::Strs => vec![format!("const uint8_t *{n}_p")],
        Ty::Class(..) => vec![format!("void *{n}")],
        Ty::Unit => vec![],
    }
}

/// The C++ expression of an argument, from its C parameters.
fn cpp_arg(n: &str, t: &Ty, cpp_type: &str, classes: &[(String, String)]) -> String {
    let full = |c: &str| classes.iter().find(|(_, s)| s == c).map_or(c.to_string(), |(f, _)| f.clone());
    match t {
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
        Ty::Class(c, Pass::Ptr) => format!("static_cast<{}*>({n})", full(c)),
        Ty::Class(c, _) => format!("*static_cast<{}*>({n})", full(c)),
        Ty::Unit => String::new(),
    }
}

/// The shim's C result type, and the statement that returns `e`.
fn c_result(t: &Ty, classes: &[(String, String)]) -> (&'static str, String) {
    let full = |c: &str| classes.iter().find(|(_, s)| s == c).map_or(c.to_string(), |(f, _)| f.clone());
    match t {
        Ty::Unit => ("void", "%;".into()),
        Ty::Int => ("int64_t", "return (int64_t)(%);".into()),
        Ty::Bool => ("int64_t", "return (%) ? 1 : 0;".into()),
        Ty::Float => ("double", "return (double)(%);".into()),
        Ty::Str | Ty::CStr => ("uint8_t *", "return dovy_cpp_str(%);".into()),
        Ty::Ints => ("uint8_t *", "return dovy_cpp_ints(%);".into()),
        Ty::Floats => ("uint8_t *", "return dovy_cpp_floats(%);".into()),
        Ty::Strs => ("uint8_t *", "return dovy_cpp_strings(%);".into()),
        Ty::Class(_, Pass::Unique) => ("void *", "return (%).release();".into()),
        Ty::Class(c, _) => ("void *", format!("return new {}(%);", full(c))),
    }
}

const SHIM_HEAD: &str = r#"#include <cstdint>
#include <cstdlib>
#include <cstring>
#include <exception>
#include <memory>
#include <string>
#include <vector>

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

/// The shim's C++ source and the Dovy package of bindings.
fn generate(header: &str, package: &str, found: &Found) -> (String, String) {
    // The package's name is a C identifier already.
    let ident = package;
    let classes = &found.classes;
    let full = |c: &str| classes.iter().find(|(_, s)| s == c).map_or(c.to_string(), |(f, _)| f.clone());
    let mut cpp = format!(
        "// The shims of the C++ header \"{header}\" (chapter 15.6), generated by `dovy`. Do not edit.\n#include \"{header}\"\n{SHIM_HEAD}\nextern \"C\" {{\n"
    );
    let mut foreign = String::new();
    let mut free = String::new();
    let mut members: HashMap<String, String> = HashMap::new();
    for (i, f) in found.funcs.iter().enumerate() {
        let sym = format!("dovy_cpp_{ident}_{i}");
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
        let mut cpp_args = Vec::new();
        // The C++ type of each parameter, for the conversions.
        for (n, t) in &f.params {
            cps.extend(c_params(n, t));
            match t {
                Ty::Int | Ty::Bool => {
                    fps.push(format!("{n}: Int"));
                    cargs.push(if *t == Ty::Bool { format!("if {n} then 1 else 0") } else { n.clone() });
                }
                Ty::Float => {
                    fps.push(format!("{n}: f64"));
                    cargs.push(n.clone());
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
                Ty::Class(..) => {
                    fps.push(format!("{n}: Ptr<u8>?"));
                    cargs.push(format!("{n}.__handle()"));
                }
                Ty::Unit => {}
            }
        }
        cps.push("uint8_t **dovy_error".into());
        fps.push("error: Ptr<u8>?".into());
        cargs.push("cppE".into());
        let (cret, ret_stmt) = c_result(&f.ret, classes);
        let _ = write!(cpp, "{cret} {sym}({}) {{\n    try {{\n", cps.join(", "));
        // The parameter types as C++ wrote them, for integer and vector casts.
        for ((n, t), ct) in f.params.iter().zip(&f.cpp_types) {
            cpp_args.push(cpp_arg(n, t, ct, classes));
        }
        let call = match f.kind {
            Kind::Free => format!("{}({})", f.cpp, cpp_args.join(", ")),
            Kind::Ctor => format!("{}({})", full(f.class.as_deref().unwrap_or("")), cpp_args.join(", ")),
            Kind::Method => format!(
                "static_cast<{}*>(obj)->{}({})",
                full(f.class.as_deref().unwrap_or("")),
                f.cpp,
                cpp_args.join(", ")
            ),
            Kind::Static => {
                format!("{}::{}({})", full(f.class.as_deref().unwrap_or("")), f.cpp, cpp_args.join(", "))
            }
        };
        let _ = writeln!(cpp, "        {}", ret_stmt.replace('%', &call));
        let zero = match cret {
            "void" => "",
            "int64_t" => " 0",
            "double" => " 0.0",
            _ => " nullptr",
        };
        let _ = write!(
            cpp,
            "    }} catch (const std::exception &e) {{\n        dovy_cpp_threw(dovy_error, e.what());\n    }} catch (...) {{\n        dovy_cpp_threw(dovy_error, \"an exception that is not a std::exception\");\n    }}\n    return{zero};\n}}\n\n"
        );
        let fret = match &f.ret {
            Ty::Unit => None,
            Ty::Int | Ty::Bool => Some("Int"),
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
        let dps: Vec<String> = f.params.iter().map(|(n, t)| format!("{n}: {}", t.dovy())).collect();
        let take = match &f.ret {
            Ty::Unit => "    cppbridge.__check(cppE)\n".to_string(),
            Ty::Int | Ty::Float => "    cppbridge.__check(cppE)\n    cppR\n".to_string(),
            Ty::Bool => "    cppbridge.__check(cppE)\n    cppR != 0\n".to_string(),
            Ty::Str | Ty::CStr => "    cppbridge.__check(cppE)\n    cppbridge.__takeString(cppR)\n".to_string(),
            Ty::Ints => "    cppbridge.__check(cppE)\n    cppbridge.__takeInts(cppR)\n".to_string(),
            Ty::Floats => "    cppbridge.__check(cppE)\n    cppbridge.__takeFloats(cppR)\n".to_string(),
            Ty::Strs => "    cppbridge.__check(cppE)\n    cppbridge.__takeStrings(cppR)\n".to_string(),
            Ty::Class(c, _) => format!("    cppbridge.__check(cppE)\n    {c}(cppR)\n"),
        };
        let call_line = if f.ret == Ty::Unit {
            format!("    {sym}({})\n", cargs.join(", "))
        } else {
            format!("    let cppR = {sym}({})\n", cargs.join(", "))
        };
        let body = format!("    let cppE = cppbridge.__errors()\n{prelude}{call_line}{post}{take}");
        let what = match &f.class {
            Some(c) => format!("`{}::{}`", full(c), if f.kind == Kind::Ctor { c.as_str() } else { f.cpp.as_str() }),
            None => format!("`{}`", f.cpp),
        };
        let head = format!("{}({}): {} = unsafe {{\n", f.name, dps.join(", "), f.ret.dovy());
        let text = match f.kind {
            Kind::Free => format!("/// {what} in C++.\npub unsafe fun {head}{body}}}\n\n"),
            Kind::Ctor | Kind::Static => {
                format!("    /// {what} in C++.\n    pub unsafe static fun {head}{}    }}\n\n", indent(&body))
            }
            Kind::Method => format!("    /// {what} in C++.\n    pub unsafe fun {head}{}    }}\n\n", indent(&body)),
        };
        match &f.class {
            Some(c) => members.entry(c.clone()).or_default().push_str(&text),
            None => free.push_str(&text),
        }
    }
    let mut dovy = format!(
        "// Generated by `dovy` from the C++ header \"{header}\" (chapter 15.6). Do not edit: it is made again when the header changes.\n\nimport cppbridge\n\n{foreign}\n"
    );
    for (i, (fullname, c)) in classes.iter().enumerate() {
        let del = format!("dovy_cpp_{ident}_delete{i}");
        let _ = write!(cpp, "void {del}(void *obj) {{\n    delete static_cast<{fullname}*>(obj);\n}}\n\n");
        let _ = writeln!(dovy, "@Foreign\nunsafe fun {del}(obj: Ptr<u8>?)\n");
        let _ = write!(
            dovy,
            "/// The C++ class `{fullname}`: an object of it, deleted when it is closed or no longer reached.\npub(read) class {c}(var handle: Ptr<u8>?) : Closeable {{\n{}    internal fun __handle(): Ptr<u8>? = handle ?? fail(\"this {c} is closed\")\n\n    /// Delete the C++ object now.\n    pub fun close() {{\n        if handle != null {{\n            unsafe {{ {del}(handle) }}\n            handle = null\n        }}\n    }}\n}}\n\n",
            members.get(c).map_or("", |s| s.as_str())
        );
    }
    cpp.push_str("}\n");
    dovy.push_str(&free);
    if !found.skipped.is_empty() {
        dovy.push_str("// Not bound:\n");
        for (n, why) in &found.skipped {
            let _ = writeln!(dovy, "// - `{n}`: {why}");
        }
    }
    (cpp, dovy)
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
    let no_clang = |e: std::io::Error| {
        format!("`import cpp` needs clang++ ({e}); install clang, or name it with DOVY_CLANGXX")
    };
    let source = dir.join(format!("{package}.cpp"));
    let depfile = dir.join(format!("{package}.d"));
    std::fs::write(&source, format!("#include \"{header}\"\n"))
        .map_err(|e| format!("cannot write {}: {e}", source.display()))?;
    let mut ast = Command::new(clangxx());
    ast.args(["-x", "c++", "-std=c++17", "-fsyntax-only", "-Xclang", "-ast-dump=json", "-MD", "-MF"])
        .arg(&depfile)
        .args(flags);
    if let Some(pch) = system_pch(dir, package, header, flags) {
        ast.arg("-include-pch").arg(pch);
    }
    let ast = ast.arg(&source).output().map_err(no_clang)?;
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
    for (scope, header, first) in wanted {
        let package =
            ForeignImport { lang: "cpp".into(), target: header.clone(), alias: None, target_range: Default::default() }
                .package();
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
        let full = match scope.and_then(|s| unit.scopes.get(s)) {
            Some(s) if !s.prefix.is_empty() => format!("{}.{package}", s.prefix),
            _ => package,
        };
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
        let classes = vec![("geo::Rect".to_string(), "Rect".to_string())];
        assert_eq!(ty_of("const std::string &", &classes, true), Ok(Ty::Str));
        assert_eq!(ty_of("std::vector<int>", &classes, false), Ok(Ty::Ints));
        assert_eq!(ty_of("const geo::Rect &", &classes, true), Ok(Ty::Class("Rect".into(), Pass::Ref)));
        assert_eq!(ty_of("std::unique_ptr<Rect>", &classes, false), Ok(Ty::Class("Rect".into(), Pass::Unique)));
        assert!(ty_of("Rect &", &classes, false).is_err());
        assert!(ty_of("int &", &classes, true).is_err());
        assert_eq!(ty_of("const char *", &classes, true), Ok(Ty::CStr));
    }
}
