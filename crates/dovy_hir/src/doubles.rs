// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Test doubles (chapter 19.7): `mock<T>()`, `spy(x)` and `stub(f) { }`.
//! They exist only in test builds: this pass runs for the test view alone.
//!
//! A mock is generated for the exact type, as Dovy source beside the type
//! it stands for, with no reflection and no proxy at run time:
//!
//! - For a trait `Mailer`, the class `__MockMailer : Mailer`, which
//!   records each call in a value with one field for each parameter
//!   (`__Call_Mailer_send`) and answers from its stubs. `mock<Mailer>()`
//!   becomes `__MockMailer()`, and `spy(x)` of an `any Mailer` the same
//!   class around `x`.
//! - For a class `Db`, the object stays a `Db`: `mock<Db>()` makes one
//!   whose constructor never ran, `spy(x)` marks `x` itself, and each
//!   method of `Db` first asks whether its object is a double
//!   ([`redirect`]). A class that no test doubles is left as written.
//! - `m.returns(Mailer.send, value)`, `fails`, `answers` and `calls` name
//!   the real method: the call becomes `m.returnsMailer_send(value)`, a
//!   member generated with the method's own types, so a wrong argument is
//!   a compile error and renaming the method renames every stub.
//! - `stub(f) { ... }` and `stub(binding, value)` set a context key
//!   generated beside `f`, which the test's frame holds until the test
//!   ends; the function asks the key first.
//!
//! Every edit keeps the length of what it replaces, and what is generated
//! comes after the file's own text, so positions stay those of the text.

use std::collections::{BTreeMap, HashMap, HashSet};

use dovy_syntax::SyntaxKind::*;
use dovy_syntax::{Parse, SyntaxNode, TextRange};

use crate::collect::{Cx, Item, Member as Declared, Source, Vis, child, is_type_node};
use crate::{FuncId, FuncKind};

/// The methods of a double that name a method of the doubled type.
const NAMING: [&str; 4] = ["returns", "fails", "answers", "calls"];

/// How a parameter is passed.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Mode {
    Plain,
    Inout,
    Lazy,
    Variadic,
}

#[derive(Clone)]
struct Param {
    name: String,
    ty: String,
    mode: Mode,
}

/// A member of a type that a double answers for.
#[derive(Clone)]
struct Member {
    name: String,
    /// `mut`, as written, with a space after it.
    modifiers: String,
    params: Vec<Param>,
    ret: String,
    /// A `get` property, read without parentheses.
    property: bool,
    /// It has a body where it is declared: a trait's default.
    default: bool,
}

/// A trait or a class that some test doubles.
struct Target {
    file: usize,
    node: SyntaxNode,
    name: String,
    class: bool,
}

fn name_of(node: &SyntaxNode) -> Option<String> {
    child(node, NAME).map(|n| n.text().to_string())
}

fn visibility(node: &SyntaxNode) -> String {
    child(node, VISIBILITY).map(|v| format!("{} ", v.text().to_string().trim())).unwrap_or_default()
}

/// The type parameters of a declaration as declared (`<T: Ord>`) and as
/// used (`<T>`).
fn generics(node: &SyntaxNode) -> (String, String) {
    let Some(tp) = child(node, TYPE_PARAMS) else { return (String::new(), String::new()) };
    let names: Vec<String> = tp.children().filter(|n| n.kind() == TYPE_PARAM).filter_map(|p| name_of(&p)).collect();
    (tp.text().to_string(), format!("<{}>", names.join(", ")))
}

fn params_of(fun: &SyntaxNode) -> Vec<Param> {
    let Some(list) = child(fun, PARAM_LIST) else { return Vec::new() };
    list.children()
        .filter(|n| n.kind() == PARAM)
        .filter_map(|p| {
            let name = name_of(&p)?;
            let ty = p.children().find(|n| is_type_node(n.kind()))?.text().to_string();
            let has = |k| p.children_with_tokens().any(|e| e.kind() == k);
            let mode = if has(INOUT_KW) {
                Mode::Inout
            } else if has(DOT3) {
                Mode::Variadic
            } else if has(LAZY_KW) {
                Mode::Lazy
            } else {
                Mode::Plain
            };
            Some(Param { name, ty, mode })
        })
        .collect()
}

/// The members of a trait or class body that a double answers for:
/// methods with a written result type (or none, which is `Unit`) and
/// `get` properties. Static members, generic methods and those whose type
/// is inferred keep what they are.
fn members_in(decl: &SyntaxNode, out: &mut Vec<Member>) {
    let Some(body) = child(decl, BODY) else { return };
    for m in body.children() {
        match m.kind() {
            FUN_DECL => {
                let mods = child(&m, MODIFIERS).map(|x| x.text().to_string()).unwrap_or_default();
                if mods.contains("static") || child(&m, TYPE_PARAMS).is_some() || child(&m, RECEIVER).is_some() {
                    continue;
                }
                let Some(name) = name_of(&m) else { continue };
                let ret = match child(&m, RET_TYPE) {
                    Some(r) => r.children().find(|n| is_type_node(n.kind())).map(|t| t.text().to_string()),
                    // `fun f() = expr`: its type is inferred.
                    None if child(&m, FUN_BODY).is_some_and(|b| b.children_with_tokens().any(|e| e.kind() == EQ)) => {
                        None
                    }
                    None => Some("Unit".to_string()),
                };
                let Some(ret) = ret else { continue };
                if out.iter().any(|o| o.name == name) {
                    continue;
                }
                let modifiers = if mods.contains("mut") { "mut ".to_string() } else { String::new() };
                out.push(Member {
                    name,
                    modifiers,
                    params: params_of(&m),
                    ret,
                    property: false,
                    default: child(&m, FUN_BODY).is_some(),
                });
            }
            PROPERTY if m.children_with_tokens().any(|e| e.kind() == GET_KW) => {
                let mods = child(&m, MODIFIERS).map(|x| x.text().to_string()).unwrap_or_default();
                if mods.contains("static") {
                    continue;
                }
                let Some(name) = name_of(&m) else { continue };
                let Some(ty) = m.children().find(|n| is_type_node(n.kind())) else { continue };
                if out.iter().any(|o| o.name == name) {
                    continue;
                }
                out.push(Member {
                    name,
                    modifiers: String::new(),
                    params: Vec::new(),
                    ret: ty.text().to_string(),
                    property: true,
                    default: m.descendants_with_tokens().any(|e| e.kind() == EQ),
                });
            }
            _ => {}
        }
    }
}

/// The declarations of the program that can be doubled, by name.
struct Index<'a> {
    files: &'a [Parse],
    packages: &'a [&'a str],
    types: HashMap<String, Vec<(usize, SyntaxNode)>>,
    funs: HashMap<String, Vec<(usize, SyntaxNode)>>,
}

impl<'a> Index<'a> {
    fn new(files: &'a [Parse], packages: &'a [&'a str]) -> Self {
        let mut types: HashMap<String, Vec<(usize, SyntaxNode)>> = HashMap::new();
        let mut funs: HashMap<String, Vec<(usize, SyntaxNode)>> = HashMap::new();
        for (file, p) in files.iter().enumerate() {
            for d in p.tree().decls() {
                let named =
                    if d.kind() == LET_DECL { child(&d, BIND_PAT).and_then(|b| name_of(&b)) } else { name_of(&d) };
                let Some(name) = named else { continue };
                match d.kind() {
                    TRAIT_DECL | CLASS_DECL | VALUE_DECL | ENUM_DECL => types.entry(name).or_default().push((file, d)),
                    FUN_DECL | LET_DECL => funs.entry(name).or_default().push((file, d)),
                    _ => {}
                }
            }
        }
        Index { files, packages, types, funs }
    }

    /// The declaration `name` means in `file`: the one of its file, of
    /// its package, of a package the file imports the name from, or the
    /// only one of the program.
    fn pick(&self, name: &str, found: &[(usize, SyntaxNode)], file: usize) -> Option<(usize, SyntaxNode)> {
        let pkg = |f: usize| self.packages.get(f).copied().unwrap_or("");
        let last = |f: usize| pkg(f).rsplit(['.', '/']).next().unwrap_or("").to_string();
        let imports: Vec<String> = self.files[file]
            .syntax()
            .descendants()
            .filter(|n| n.kind() == IMPORT)
            .map(|n| n.text().to_string().split_whitespace().collect::<String>())
            .collect();
        // `import mail.{Mailer}` and `import mail.Mailer` name it; `import mail` brings `mail.Mailer`.
        let named = |f: usize| {
            let p = last(f);
            !p.is_empty()
                && imports.iter().any(|i| {
                    i.ends_with(&format!("{p}.{name}"))
                        || i.split_once(&format!("{p}.{{")).is_some_and(|(_, names)| {
                            names
                                .trim_end_matches('}')
                                .split(',')
                                .any(|n| n == name || n.starts_with(&format!("{name}as")))
                        })
                })
        };
        let whole = |f: usize| {
            let p = last(f);
            !p.is_empty() && imports.iter().any(|i| i == &format!("import{p}") || i.ends_with(&format!(".{p}")))
        };
        found
            .iter()
            .find(|(f, _)| *f == file)
            .or_else(|| found.iter().find(|(f, _)| pkg(*f) == pkg(file) && *f + 1 != self.files.len()))
            .or_else(|| found.iter().find(|(f, _)| named(*f)))
            .or_else(|| found.iter().find(|(f, _)| whole(*f)))
            .or_else(|| (found.len() == 1).then(|| &found[0]))
            .cloned()
    }

    fn type_named(&self, name: &str, file: usize) -> Option<(usize, SyntaxNode)> {
        self.pick(name, self.types.get(name)?, file)
    }

    /// Whether `name`, in the call `call` of `file`, is a function or a
    /// variable of the program: one of a block, a function or a type around
    /// the call, a top-level one of its package, or one the file imports.
    fn declares(&self, name: &str, file: usize, call: &SyntaxNode) -> bool {
        let around = |n: &SyntaxNode| {
            n.ancestors()
                .skip(1)
                .find(|a| matches!(a.kind(), BLOCK | BODY | LAMBDA | FUN_DECL) || a.parent().is_none())
                .is_some_and(|scope| scope.text_range().contains_range(call.text_range()))
        };
        let found = self.funs.get(name).map_or(&[][..], |f| f);
        let pkg = |f: usize| self.packages.get(f).copied().unwrap_or("");
        found.iter().any(|(f, _)| pkg(*f) == pkg(file) && *f + 1 != self.files.len())
            || self.files[file].syntax().descendants().any(|n| match n.kind() {
                FUN_DECL | PARAM => name_of(&n).is_some_and(|own| own == name) && around(&n),
                BIND_PAT => n.text() == name && around(&n),
                IMPORT => n.text().to_string().split(|c: char| !(c.is_alphanumeric() || c == '_')).any(|w| w == name),
                _ => false,
            })
    }

    fn fun_named(&self, name: &str, file: usize) -> Option<(usize, SyntaxNode)> {
        self.pick(name, self.funs.get(name)?, file)
    }

    /// The members of a trait with those of its parents.
    fn trait_members(&self, file: usize, decl: &SyntaxNode, depth: usize) -> Vec<Member> {
        let mut out = Vec::new();
        members_in(decl, &mut out);
        if depth > 16 {
            return out;
        }
        for parent in decl.children().filter(|n| n.kind() == PARENTS).flat_map(|p| p.children()) {
            let Some(path) = parent.descendants().find(|n| n.kind() == PATH) else { continue };
            let Some(last) = path.children().filter(|n| n.kind() == NAME_REF).last() else { continue };
            if let Some((f, d)) = self.type_named(&last.text().to_string(), file)
                && d.kind() == TRAIT_DECL
            {
                for m in self.trait_members(f, &d, depth + 1) {
                    if !out.iter().any(|o| o.name == m.name) {
                        out.push(m);
                    }
                }
            }
        }
        out
    }

    /// The members of a class that a double answers for: its methods and
    /// properties, and the fields of its header that can be read.
    fn class_members(&self, decl: &SyntaxNode) -> Vec<Member> {
        let mut out = Vec::new();
        members_in(decl, &mut out);
        out
    }

    fn members(&self, t: &Target) -> Vec<Member> {
        if t.class { self.class_members(&t.node) } else { self.trait_members(t.file, &t.node, 0) }
    }
}

/// What a type path names: what is before its last name (`mail.`), that
/// name, and its type arguments as written.
fn path_parts(ty: &SyntaxNode) -> Option<(String, String, String)> {
    if ty.kind() != PATH_TYPE {
        return None;
    }
    let path = child(ty, PATH)?;
    let names: Vec<String> = path.children().filter(|n| n.kind() == NAME_REF).map(|n| n.text().to_string()).collect();
    let (last, before) = names.split_last()?;
    let prefix = before.iter().map(|n| format!("{n}.")).collect::<String>();
    let targs = child(ty, TYPE_ARGS).map(|a| a.text().to_string()).unwrap_or_default();
    Some((prefix, last.clone(), targs))
}

/// `Type.member` or `pkg.Type.member` as an expression: the type's name,
/// and the member's.
fn member_path(e: &SyntaxNode) -> Option<(String, String)> {
    if e.kind() != FIELD_EXPR {
        return None;
    }
    let member = child(e, NAME_REF)?.text().to_string();
    let base = e.children().next()?;
    let ty = match base.kind() {
        PATH_EXPR => base.text().to_string(),
        FIELD_EXPR => child(&base, NAME_REF)?.text().to_string(),
        _ => return None,
    };
    Some((ty.trim().to_string(), member))
}

/// The value a relaxed mock gives for a result of type `ty`, when its
/// text tells one.
fn default_of(ty: &str) -> Option<String> {
    let ty = ty.trim();
    if ty.ends_with('?') {
        return Some("null".into());
    }
    if let Some(inner) = ty.strip_prefix("Result<").and_then(|r| r.strip_suffix('>')) {
        let ok = split_top(inner).into_iter().next()?;
        return Some(if ok.trim() == "Unit" { "Ok(())".into() } else { format!("Ok({})", default_of(&ok)?) });
    }
    Some(
        match ty {
            "Int" | "i8" | "i16" | "i32" | "i64" | "u8" | "u16" | "u32" | "u64" => "0",
            "f64" | "f32" | "Float" => "0.0",
            "Bool" => "false",
            "String" => "\"\"",
            "Duration" => "0s",
            "Unit" => "()",
            _ if ty.starts_with("List<") => "[]",
            _ if ty.starts_with("Map<") => "[:]",
            _ => return None,
        }
        .to_string(),
    )
}

/// `a, b<c, d>` split at its top-level commas.
fn split_top(text: &str) -> Vec<String> {
    let (mut depth, mut out, mut cur) = (0i32, Vec::new(), String::new());
    for c in text.chars() {
        match c {
            '<' | '(' | '[' => depth += 1,
            '>' | ')' | ']' => depth -= 1,
            ',' if depth == 0 => {
                out.push(std::mem::take(&mut cur));
                continue;
            }
            _ => {}
        }
        cur.push(c);
    }
    out.push(cur);
    out
}

/// The value type that records a call of `m`, and the members that stub
/// and read it; `double` is the expression of the method's
/// `MethodDouble`.
fn naming_members(owner: &str, m: &Member, record: &str, double: &str) -> String {
    let (n, ret) = (&m.name, &m.ret);
    format!(
        "    pub fun returns{owner}_{n}(value: {ret}, given: (({record}) -> Bool)? = null) {{\n        {double}.returns(value, given)\n    }}\n\
         \x20   pub fun fails{owner}_{n}(message: String, given: (({record}) -> Bool)? = null) {{\n        {double}.fails(message, given)\n    }}\n\
         \x20   pub fun answers{owner}_{n}(given: (({record}) -> Bool)? = null, answer: ({record}) -> {ret}) {{\n        {double}.answers(given, answer)\n    }}\n\
         \x20   pub fun calls{owner}_{n}(): List<{record}> = {double}.calls()\n\
         \x20   pub fun order{owner}_{n}(): List<Int> = {double}.order()\n"
    )
}

fn record_decl(vis: &str, owner: &str, gdecl: &str, m: &Member) -> String {
    let fields: Vec<String> = m
        .params
        .iter()
        .map(|p| match p.mode {
            Mode::Variadic => format!("pub {}: List<{}>", p.name, p.ty),
            _ => format!("pub {}: {}", p.name, p.ty),
        })
        .collect();
    format!("{vis}value __Call_{owner}_{}{gdecl}({})\n", m.name, fields.join(", "))
}

/// The arguments that pass a member's parameters on.
fn passed(m: &Member) -> String {
    m.params
        .iter()
        .map(|p| match p.mode {
            Mode::Inout => format!("&{}", p.name),
            Mode::Variadic => format!("...{}", p.name),
            _ => p.name.clone(),
        })
        .collect::<Vec<_>>()
        .join(", ")
}

fn header(m: &Member) -> String {
    m.params
        .iter()
        .map(|p| match p.mode {
            Mode::Plain => format!("{}: {}", p.name, p.ty),
            Mode::Inout => format!("{}: inout {}", p.name, p.ty),
            Mode::Lazy => format!("{}: lazy {}", p.name, p.ty),
            Mode::Variadic => format!("{}: {}...", p.name, p.ty),
        })
        .collect::<Vec<_>>()
        .join(", ")
}

/// What a double does once no stub answers: `real` for a spy, nothing for
/// a `Unit` method, the type's default for a relaxed mock, and else the
/// failure of a strict one.
fn unanswered(owner: &str, m: &Member, core: &str, real: &str) -> String {
    let n = &m.name;
    let mut out = String::new();
    out.push_str(real);
    if m.ret.trim() == "Unit" {
        out.push_str("        return ()\n");
        return out;
    }
    if let Some(d) = default_of(&m.ret) {
        out.push_str(&format!("        if {core}.relaxed {{\n            return {d}\n        }}\n"));
    }
    out.push_str(&format!("        return fail({core}.unstubbed(\"{owner}.{n}\", \"$__c\"))\n"));
    out
}

/// The class generated for a trait: `__MockName`, which implements it.
fn trait_mock(ix: &Index<'_>, t: &Target) -> Result<String, String> {
    let name = &t.name;
    if child(&t.node, HEADER).is_some() {
        return Err(format!("`{name}` has fields, and a mock of a trait with fields is not compiled yet"));
    }
    let vis = visibility(&t.node);
    let (gdecl, guse) = generics(&t.node);
    let members = ix.members(t);
    let mut records = String::new();
    let mut fields = String::new();
    let mut body = String::new();
    for m in &members {
        let n = &m.name;
        let record = format!("__Call_{name}_{n}{guse}");
        records.push_str(&record_decl(&vis, name, &gdecl, m));
        fields.push_str(&format!(
            "    let __d_{n}: MethodDouble<{record}, {ret}> = MethodDouble<{record}, {ret}>(__core, \"{name}.{n}\")\n",
            ret = m.ret
        ));
        let names: Vec<&str> = m.params.iter().map(|p| p.name.as_str()).collect();
        let real = if m.property {
            format!("        let __r = __real\n        if __r != null {{\n            return __r.{n}\n        }}\n")
        } else {
            format!(
                "        let __r = __real\n        if __r != null {{\n            return __r.{n}({})\n        }}\n",
                passed(m)
            )
        };
        let inner = format!(
            "        let __c = {record}({})\n        let __f = __d_{n}.enter(__c, \"$__c\")\n        if __f != null {{\n            return __f(__c)\n        }}\n{}",
            names.join(", "),
            unanswered(name, m, "__core", &real)
        );
        let over = if m.default { "override " } else { "" };
        if m.property {
            body.push_str(&format!(
                "    pub {over}get {n}: {ret} = __p_{n}()\n    fun __p_{n}(): {ret} {{\n{inner}    }}\n",
                ret = m.ret
            ));
        } else {
            body.push_str(&format!(
                "    pub {over}{}fun {n}({}): {} {{\n{inner}    }}\n",
                m.modifiers,
                header(m),
                m.ret
            ));
        }
        body.push_str(&naming_members(name, m, &record, &format!("__d_{n}")));
    }
    Ok(format!(
        "\n// Generated for `mock<{name}>()` (chapter 19.7).\n{records}{vis}class __Mock{name}{gdecl}(relaxed: Bool = false, __real: (any {name}{guse})? = null) : {name}{guse} {{\n    let __core: MockCore = MockCore(\"{name}\", relaxed, __real != null)\n{fields}{body}    pub fun calls(): List<MockCall> = __core.calls()\n    pub fun assertNoOtherCalls() {{\n        __core.assertNoOtherCalls()\n    }}\n}}\n{vis}fun __spy_{name}{gdecl}(real: any {name}{guse}): __Mock{name}{guse} = __Mock{name}{guse}(false, real)\n"
    ))
}

/// Whether `node` is in a `test` or `bench` block, or in the function that
/// the test view makes of one.
fn in_test_block(node: &SyntaxNode) -> bool {
    node.ancestors().any(|a| match a.kind() {
        TEST_DECL | BENCH_DECL => true,
        FUN_DECL => name_of(&a).is_some_and(|n| n.starts_with("__test_") || n.starts_with("__bench_")),
        _ => false,
    })
}

/// The errors found, as (file, where, what).
pub(crate) type Errors = Vec<(usize, TextRange, String)>;

fn spaces(n: usize) -> String {
    " ".repeat(n)
}

/// The files with their doubles: the edits of the calls that make and
/// drive them, and what is generated beside each doubled type. `None`
/// when no file makes a double.
///
/// `mock`, `stub` and `spy` make doubles in test code alone, and where the
/// program has no function of its own by that name.
pub(crate) fn with_doubles(files: &[Parse], packages: &[&str], tests: &[bool]) -> Option<(Vec<Parse>, Errors)> {
    let wanted = |p: &Parse| {
        let t = p.text();
        t.contains("mock<") || t.contains("spy(") || t.contains("stub(")
    };
    if !files.iter().any(wanted) {
        return None;
    }
    let ix = Index::new(files, packages);
    let mut errors = Errors::new();
    let mut edits: Vec<Vec<(TextRange, String)>> = vec![Vec::new(); files.len()];
    // The types doubled, by file and name, in the order found.
    let mut targets: BTreeMap<(usize, String), Target> = BTreeMap::new();
    let mut seen: HashSet<(usize, String)> = HashSet::new();
    let mut want = |file: usize, node: SyntaxNode, name: &str| {
        if seen.insert((file, name.to_string())) {
            let class = node.kind() == CLASS_DECL;
            targets.insert((file, name.to_string()), Target { file, node, name: name.to_string(), class });
        }
    };
    // The functions and `lazy let`s stubbed.
    let mut stubs: Vec<(usize, SyntaxNode, String)> = Vec::new();
    let mut stubbed: HashSet<(usize, String)> = HashSet::new();
    for (file, parse) in files.iter().enumerate() {
        let text = parse.text();
        if !(text.contains("mock<")
            || text.contains("stub(")
            || text.contains("spy(")
            || NAMING.iter().any(|n| text.contains(&format!(".{n}("))))
        {
            continue;
        }
        for call in parse.syntax().descendants().filter(|n| n.kind() == CALL_EXPR) {
            let Some(callee) = call.children().next() else { continue };
            let in_test = || tests.get(file).is_some_and(|t| *t) || in_test_block(&call);
            if callee.kind() == PATH_EXPR
                && ["mock", "stub", "spy"]
                    .iter()
                    .any(|n| callee.text() == *n && (!in_test() || ix.declares(n, file, &call)))
            {
                continue;
            }
            // `mock<T>(...)`.
            if callee.kind() == PATH_EXPR
                && callee.text() == "mock"
                && let Some(targs) = child(&call, TYPE_ARGS)
            {
                let tys: Vec<SyntaxNode> = targs.children().filter(|n| is_type_node(n.kind())).collect();
                let at = TextRange::new(call.text_range().start(), targs.text_range().end());
                let [ty] = tys.as_slice() else {
                    errors.push((file, at, "`mock` takes one type: `mock<Mailer>()`".into()));
                    continue;
                };
                let Some((prefix, name, args)) = path_parts(ty) else {
                    errors.push((file, at, "`mock<T>()` takes a trait or a class by its name".into()));
                    continue;
                };
                match ix.type_named(&name, file) {
                    Some((f, d)) if matches!(d.kind(), TRAIT_DECL | CLASS_DECL) => {
                        want(f, d, &name);
                        edits[file].push((at, format!("{prefix}__Mock{name}{args}")));
                    }
                    Some(_) => errors.push((
                        file,
                        at,
                        format!("`{name}` is data, and values and enums are never mocked: build a real one"),
                    )),
                    None => errors.push((
                        file,
                        at,
                        format!("`mock<{name}>()` needs a trait or a class of the program, and `{name}` is not one"),
                    )),
                }
                continue;
            }
            // `stub(f) { ... }` and `stub(binding, value)`.
            if callee.kind() == PATH_EXPR && callee.text() == "stub" {
                let Some(list) = child(&call, ARG_LIST) else { continue };
                let args: Vec<SyntaxNode> = list.children().filter(|n| n.kind() == ARG).collect();
                let whole = TextRange::new(call.text_range().start(), list.text_range().end());
                let named = args.first().and_then(|a| a.children().next());
                let Some(named) = named.filter(|n| n.kind() == PATH_EXPR) else {
                    errors.push((
                        file,
                        whole,
                        "`stub` takes a top-level function or a `lazy let` by its name; a static function has no stub yet".into(),
                    ));
                    continue;
                };
                let name = named.text().to_string().trim().to_string();
                let Some((f, d)) = ix.fun_named(&name, file) else {
                    errors.push((
                        file,
                        named.text_range(),
                        format!("`stub` replaces a top-level function or a `lazy let` of the program, and `{name}` is neither"),
                    ));
                    continue;
                };
                let lambda = child(&call, LAMBDA).is_some();
                let fits = matches!(
                    (d.kind(), args.len(), lambda),
                    (FUN_DECL, 1, true) | (FUN_DECL, 2, false) | (LET_DECL, 2, false)
                );
                if !fits {
                    let how = if d.kind() == FUN_DECL {
                        format!("write `stub({name}) {{ ... }}`, with the function that takes its place")
                    } else {
                        format!("write `stub({name}, value)`, with the value that takes its place")
                    };
                    errors.push((file, whole, how));
                    continue;
                }
                if stubbed.insert((f, name.clone())) {
                    stubs.push((f, d, name.clone()));
                }
                // `stub(f)` before a block, `stub(f,` before a value.
                let at = if args.len() == 1 {
                    whole
                } else {
                    let comma = args[0].next_sibling_or_token().filter(|e| e.kind() == COMMA);
                    let Some(comma) = comma else { continue };
                    TextRange::new(call.text_range().start(), comma.text_range().end())
                };
                let new = if args.len() == 1 { format!("__stb{name} ") } else { format!("__stb{name}(") };
                let len = usize::from(at.len());
                if new.len() <= len {
                    edits[file].push((at, format!("{new}{}", spaces(len - new.len()))));
                }
                continue;
            }
            // `spy(Type(...))`: the class made there.
            if callee.kind() == PATH_EXPR && callee.text() == "spy" {
                let made = child(&call, ARG_LIST)
                    .and_then(|l| l.children().find(|n| n.kind() == ARG))
                    .and_then(|a| a.children().next())
                    .filter(|e| e.kind() == CALL_EXPR)
                    .and_then(|e| e.children().next())
                    .filter(|c| c.kind() == PATH_EXPR)
                    .map(|c| c.text().to_string());
                if let Some(name) = made
                    && let Some((f, d)) = ix.type_named(name.trim(), file)
                    && d.kind() == CLASS_DECL
                {
                    want(f, d, name.trim());
                }
                continue;
            }
            // `m.returns(T.method, ...)`, `fails`, `answers`, `calls`.
            if callee.kind() != FIELD_EXPR {
                continue;
            }
            let Some(method) = child(&callee, NAME_REF) else { continue };
            let mname = method.text().to_string();
            if !NAMING.contains(&mname.as_str()) {
                continue;
            }
            let Some(list) = child(&call, ARG_LIST) else { continue };
            let args: Vec<SyntaxNode> = list.children().filter(|n| n.kind() == ARG).collect();
            let Some(first) = args.first() else { continue };
            if child(first, NAME).is_some() {
                continue;
            }
            let Some(named) = first.children().next() else { continue };
            let Some((tname, member)) = member_path(&named) else { continue };
            let Some((f, d)) = ix.type_named(&tname, file) else { continue };
            if !matches!(d.kind(), TRAIT_DECL | CLASS_DECL) {
                continue;
            }
            let target = Target { file: f, node: d.clone(), name: tname.clone(), class: d.kind() == CLASS_DECL };
            if !ix.members(&target).iter().any(|m| m.name == member) {
                errors.push((
                    file,
                    named.text_range(),
                    format!("`{tname}` has no method or property `{member}` that a mock answers for"),
                ));
                continue;
            }
            want(f, d, &tname);
            // In `assertCallOrder(...)`, the places of the calls.
            let ordered = mname == "calls"
                && call
                    .parent()
                    .filter(|p| p.kind() == ARG)
                    .and_then(|a| a.parent())
                    .and_then(|l| l.parent())
                    .is_some_and(|outer| {
                        outer.kind() == CALL_EXPR
                            && outer.children().next().is_some_and(|c| c.text() == "assertCallOrder")
                    });
            let shown = if ordered { "order" } else { mname.as_str() };
            // From the method's name to the end of the first argument,
            // and its comma.
            let mut end = first.text_range().end();
            let mut comma = false;
            let mut next = first.next_sibling_or_token();
            while let Some(e) = next {
                if e.kind() == COMMA {
                    end = e.text_range().end();
                    comma = true;
                    break;
                }
                if e.as_node().is_some() {
                    break;
                }
                next = e.next_sibling_or_token();
            }
            // Alone, it goes with the closing parenthesis.
            if !comma {
                match list.children_with_tokens().filter(|e| e.kind() == R_PAREN).last() {
                    Some(close) if args.len() == 1 => end = close.text_range().end(),
                    _ => continue,
                }
            }
            let at = TextRange::new(method.text_range().start(), end);
            let new = format!("{shown}{tname}_{member}({}", if comma { "" } else { ")" });
            let len = usize::from(at.len());
            if new.len() > len {
                continue;
            }
            edits[file].push((at, format!("{new}{}", spaces(len - new.len()))));
            // `where = { ... }` is the parameter `given`.
            for a in &args[1..] {
                if let Some(n) = child(a, NAME).filter(|n| n.text() == "where") {
                    edits[file].push((n.text_range(), "given".into()));
                }
            }
        }
    }
    let mut extra: Vec<String> = vec![String::new(); files.len()];
    // A mock of a class needs those of what its constructor takes.
    let mut todo: Vec<Target> = targets.into_values().collect();
    let mut done: HashSet<(usize, String)> = HashSet::new();
    while let Some(t) = todo.pop() {
        if !done.insert((t.file, t.name.clone())) {
            continue;
        }
        let at = child(&t.node, NAME).map_or(t.node.text_range(), |n| n.text_range());
        let members = ix.members(&t);
        let mut needs = Vec::new();
        let made = if t.class { class_mock(&ix, &t, &members, &mut needs) } else { trait_mock(&ix, &t) };
        match made {
            Ok(text) => extra[t.file].push_str(&text),
            Err(message) => errors.push((t.file, at, message)),
        }
        for (file, node, name) in needs {
            let class = node.kind() == CLASS_DECL;
            todo.push(Target { file, node, name, class });
        }
    }
    for (file, decl, name) in stubs {
        let at = child(&decl, NAME)
            .or_else(|| decl.descendants().find(|n| n.kind() == NAME))
            .map_or(decl.text_range(), |n| n.text_range());
        match stub_of(&decl, &name) {
            Ok(text) => extra[file].push_str(&text),
            Err(message) => errors.push((file, at, message)),
        }
    }
    let out = files
        .iter()
        .enumerate()
        .map(|(i, p)| {
            if edits[i].is_empty() && extra[i].is_empty() {
                return p.clone();
            }
            edits[i].sort_by_key(|(r, _)| r.start());
            p.edited(&edits[i], &extra[i])
        })
        .collect();
    Some((out, errors))
}

/// What `mock<C>()` gives a constructor parameter of type `ty`: a mock
/// for a trait or a class of the program, a function that fails, and for
/// data the prelude's `__blank`. The traits and classes it needs are
/// added to `needs`.
fn blank_of(ix: &Index<'_>, file: usize, ty: &SyntaxNode, needs: &mut Vec<(usize, SyntaxNode, String)>) -> String {
    let text = ty.text().to_string();
    match ty.kind() {
        NULLABLE_TYPE => "null".into(),
        FUN_TYPE => {
            // The parameters of the function type, as `_` each.
            let inner = ty.children().filter(|n| is_type_node(n.kind())).count().saturating_sub(1);
            let names: Vec<String> = (0..inner).map(|_| "_".to_string()).collect();
            let head = if names.is_empty() { String::new() } else { format!("{} -> ", names.join(", ")) };
            format!("{{ {head}fail(\"a function of a mock's object was called\") }}")
        }
        ANY_TYPE | DYN_TYPE | SOME_TYPE | PATH_TYPE => {
            let path =
                if ty.kind() == PATH_TYPE { Some(ty.clone()) } else { ty.children().find(|n| n.kind() == PATH_TYPE) };
            if let Some((prefix, name, targs)) = path.as_ref().and_then(path_parts)
                && let Some((f, d)) = ix.type_named(&name, file)
                && (d.kind() == TRAIT_DECL || (d.kind() == CLASS_DECL && child(&d, TYPE_PARAMS).is_none()))
                && f + 1 != ix.files.len()
            {
                needs.push((f, d, name.clone()));
                return format!("{prefix}__Mock{name}{targs}(true)");
            }
            format!("__blank<{text}>()")
        }
        _ => format!("__blank<{text}>()"),
    }
}

/// What is generated for a class that a test doubles: the value recording
/// each member's calls, the state of one double, the table of the class's
/// doubles, the members that stub and read them, and the functions behind
/// `mock<C>()` and `spy(x)`.
fn class_mock(
    ix: &Index<'_>,
    t: &Target,
    members: &[Member],
    needs: &mut Vec<(usize, SyntaxNode, String)>,
) -> Result<String, String> {
    let name = &t.name;
    if child(&t.node, TYPE_PARAMS).is_some() {
        return Err(format!("`{name}` is a generic class, and doubles of generic classes are not compiled yet"));
    }
    let vis = visibility(&t.node);
    let mut records = String::new();
    let mut fields = String::new();
    let mut body = String::new();
    for m in members {
        let n = &m.name;
        let record = format!("__Call_{name}_{n}");
        records.push_str(&record_decl(&vis, name, "", m));
        fields.push_str(&format!(
            "    pub let d_{n}: MethodDouble<{record}, {ret}> = MethodDouble<{record}, {ret}>(core, \"{name}.{n}\")\n",
            ret = m.ret
        ));
        let names: Vec<&str> = m.params.iter().map(|p| p.name.as_str()).collect();
        let real = if m.property {
            format!("        if __s.core.spying {{\n            return self.__real_{n}\n        }}\n")
        } else {
            format!("        if __s.core.spying {{\n            return self.__real_{n}({})\n        }}\n", passed(m))
        };
        body.push_str(&format!(
            "    fun __dbl_{n}({}): {} {{\n        let __s = __state()\n        let __c = {record}({})\n        let __f = __s.d_{n}.enter(__c, \"$__c\")\n        if __f != null {{\n            return __f(__c)\n        }}\n{}    }}\n",
            header(m),
            m.ret,
            names.join(", "),
            unanswered(name, m, "__s.core", &real)
        ));
        body.push_str(&naming_members(name, m, &record, &format!("__state().d_{n}")));
    }
    // The constructor's parameters without a default, each given a blank.
    let mut blanks = Vec::new();
    if let Some(h) = child(&t.node, HEADER) {
        for f in h.children().filter(|n| matches!(n.kind(), FIELD | PARAM)) {
            if f.children_with_tokens().any(|e| e.kind() == EQ) {
                continue;
            }
            let (Some(fname), Some(ty)) = (name_of(&f), f.children().find(|n| is_type_node(n.kind()))) else {
                continue;
            };
            blanks.push(format!("{fname} = {}", blank_of(ix, t.file, &ty, needs)));
        }
    }
    Ok(format!(
        "\n// Generated for the doubles of `{name}` (chapter 19.7).\n{records}class __State_{name}(pub kept: {name}, relaxed: Bool, spying: Bool) {{\n    pub let core: MockCore = MockCore(\"{name}\", relaxed, spying)\n{fields}}}\nlazy let __doubles_{name}: DoubleTable<__State_{name}> = DoubleTable<__State_{name}>()\nextend {name} {{\n    fun __state(): __State_{name} = __doubles_{name}.of(__doubleId(self)) ?? fail(\"this `{name}` is neither a mock nor a spy: make one with `mock<{name}>()` or `spy(x)`\")\n{body}    pub fun calls(): List<MockCall> = __state().core.calls()\n    pub fun assertNoOtherCalls() {{\n        __state().core.assertNoOtherCalls()\n    }}\n}}\n{vis}fun __Mock{name}(relaxed: Bool = false): {name} {{\n    let made = __asBlank<{name}>({{ {name}({}) }})\n    __double<__State_{name}>(__doubles_{name}, __doubleId(made), __State_{name}(made, relaxed, false))\n    return made\n}}\n{vis}fun __spy_{name}(real: {name}): {name} {{\n    __double<__State_{name}>(__doubles_{name}, __doubleId(real), __State_{name}(real, false, true))\n    return real\n}}\n",
        blanks.join(", ")
    ))
}

/// What is generated for a function or a `lazy let` that a test stubs:
/// the context key holding what takes its place, which the test's frame
/// keeps until the test ends, the function that sets it, and for a
/// function what answers in its place ([`redirect`] makes it ask first).
fn stub_of(decl: &SyntaxNode, name: &str) -> Result<String, String> {
    let vis = visibility(decl);
    if decl.kind() == LET_DECL {
        let Some(ty) = crate::collect::written_type(decl) else {
            return Err(format!("a stub of `{name}` needs its type: write `lazy let {name}: Type = ...`"));
        };
        let ty = ty.text().to_string();
        return Ok(format!(
            "\n// Generated for `stub({name}, value)` (chapter 19.7).\nlazy let __stubkey_{name}: ContextKey<{ty}> = ContextKey<{ty}>()\n{vis}fun __stb{name}(value: {ty}) {{\n    __stubkey_{name}.setForTest(value)\n}}\nfun __stubread_{name}(): {ty} = __stubkey_{name}.get() ?? {name}\n"
        ));
    }
    if child(decl, TYPE_PARAMS).is_some() || child(decl, RECEIVER).is_some() {
        return Err(format!("`{name}` is generic or an extension, and a stub of one is not compiled yet"));
    }
    let mut found = Vec::new();
    // A function is read as a member is: wrap it in a body to reuse it.
    let Some(m) = member_of_fun(decl) else {
        return Err(format!("a stub of `{name}` needs its result type: write `fun {name}(...): Type`"));
    };
    found.push(m);
    let m = &found[0];
    let tys: Vec<String> = m.params.iter().map(|p| p.ty.clone()).collect();
    if m.params.iter().any(|p| p.mode != Mode::Plain) {
        return Err(format!(
            "`{name}` takes an `inout`, lazy or variadic parameter, and a stub of one is not compiled yet"
        ));
    }
    let fty = format!("shared ({}) -> {}", tys.join(", "), m.ret);
    let names: Vec<&str> = m.params.iter().map(|p| p.name.as_str()).collect();
    Ok(format!(
        "\n// Generated for `stub({name}) {{ ... }}` (chapter 19.7).\nlazy let __stubkey_{name}: ContextKey<{fty}> = ContextKey<{fty}>()\n{vis}fun __stb{name}(with: {fty}) {{\n    __stubkey_{name}.setForTest(with)\n}}\nfun __stubbed_{name}({}): {} {{\n    let __f = __stubkey_{name}.get() ?? fail(\"the stub of `{name}` is gone\")\n    return __f({})\n}}\n",
        header(m),
        m.ret,
        names.join(", ")
    ))
}

/// A top-level function read as a member: its parameters and its result.
fn member_of_fun(decl: &SyntaxNode) -> Option<Member> {
    let name = name_of(decl)?;
    let ret = match child(decl, RET_TYPE) {
        Some(r) => r.children().find(|n| is_type_node(n.kind()))?.text().to_string(),
        None if child(decl, FUN_BODY).is_some_and(|b| b.children_with_tokens().any(|e| e.kind() == EQ)) => return None,
        None => "Unit".to_string(),
    };
    Some(Member { name, modifiers: String::new(), params: params_of(decl), ret, property: false, default: true })
}

/// Makes the functions that have a double ask for it first, once every
/// declaration is collected: each method `m` of a class with a generated
/// `__dbl_m`, and each function `f` with a generated `__stubbed_f`. The
/// body as written stays, under a name only generated code uses
/// (`__real_m`), and the function becomes the test of its double. Nothing
/// of the file's text moves.
pub(crate) fn redirect(cx: &mut Cx) {
    if cx.tests.is_none() {
        return;
    }
    let mut found: Vec<(FuncId, String, String)> = Vec::new();
    for i in 0..cx.hir.funcs.len() {
        let def = &cx.hir.funcs[i];
        let last = def.name.rsplit('.').next().unwrap_or(&def.name);
        let file = def.span.file;
        if let Some(n) = last.strip_prefix("__dbl_") {
            // A member of the class it extends.
            let adt = match def.kind {
                FuncKind::Method { adt, .. } => Some(adt),
                FuncKind::Extension { recv, .. } => cx.hir.adt_of(recv).map(|(a, _)| a),
                _ => None,
            };
            let Some(adt) = adt else { continue };
            let class = cx.hir.adts[adt.0 as usize].name.clone();
            let class = class.rsplit('.').next().unwrap_or(&class).to_string();
            let target = match cx.members[adt.0 as usize].get(n) {
                Some(Declared::Method(f)) | Some(Declared::Getter(f)) => *f,
                _ => continue,
            };
            found.push((target, format!("__doubles_{class}.doubled(__doubleId(self))"), format!("self.__dbl_{n}")));
        } else if let Some(n) = last.strip_prefix("__stubbed_")
            && def.kind == FuncKind::Free
            && let Some(Item::Func(target)) = cx.lookup(file, n)
        {
            found.push((target, format!("__stubkey_{n}.get() != null"), format!("__stubbed_{n}")));
        }
    }
    for (f, cond, double) in found {
        let def = cx.hir.funcs[f.0 as usize].clone();
        let Source::Fun { file, node } = cx.sources[f.0 as usize].clone() else { continue };
        let Some(name) = name_of(&node) else { continue };
        let state = cx.ret_state[f.0 as usize];
        let mut orig = def.clone();
        orig.name = format!("{}$body", def.name);
        let next = cx.add_func(orig, Source::Fun { file, node: node.clone() }, state);
        if let Some(all) = cx.hir.contracts.get(&f).filter(|all| all.iter().all(|c| c.calls.is_empty())).cloned() {
            cx.hir.contracts.insert(next, all);
        }
        crate::conds::asks_too(cx, f, next);
        let property = node.kind() == PROPERTY;
        let real = match def.kind {
            FuncKind::Method { adt, .. } => {
                let member = if property { Declared::Getter(next) } else { Declared::Method(next) };
                cx.members[adt.0 as usize].insert(format!("__real_{name}"), member);
                cx.member_vis[adt.0 as usize].insert(format!("__real_{name}"), Vis::Pub);
                format!("self.__real_{name}")
            }
            _ => {
                cx.insert_item(file, format!("__real_{name}"), Item::Func(next));
                format!("__real_{name}")
            }
        };
        let Some(m) = (if property { members_of_property(&node) } else { member_of_fun(&node) }) else { continue };
        let args = passed(&m);
        let (text, kind) = if property {
            (
                format!(
                    "class __Doubled {{\n    get {name}: {} = if {cond} {{ {double}() }} else {{ {real} }}\n}}\n",
                    m.ret
                ),
                PROPERTY,
            )
        } else {
            (
                format!(
                    "fun {name}({}): {} = if {cond} {{ {double}({args}) }} else {{ {real}({args}) }}\n",
                    header(&m),
                    m.ret
                ),
                FUN_DECL,
            )
        };
        let parse = dovy_syntax::parse(&text);
        if !parse.errors().is_empty() {
            cx.not_yet(file, def.span.range, &format!("the double of `{name}`, whose generated code is\n{text}"));
            continue;
        }
        let Some(made) = parse.syntax().descendants().find(|n| n.kind() == kind) else { continue };
        cx.sources[f.0 as usize] = Source::Generated { file, node: made, at: def.span.range };
        cx.wrap_bodies.insert(f);
    }
}

/// A `get` property read as a member.
fn members_of_property(node: &SyntaxNode) -> Option<Member> {
    let name = name_of(node)?;
    let ty = node.children().find(|n| is_type_node(n.kind()))?;
    Some(Member {
        name,
        modifiers: String::new(),
        params: Vec::new(),
        ret: ty.text().to_string(),
        property: true,
        default: true,
    })
}
