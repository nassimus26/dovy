// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Typed bindings from Python stubs (chapter 15.3): when a module that
//! `import py` names has a `.pyi` stub, its functions, variables and classes
//! get Dovy types, so calls are checked when the program is compiled. What a
//! stub says that has no Dovy type (`Any`, unions, `*args`) stays `dyn`.
//!
//! The binding is generated Dovy code in the `python` package: a class per
//! module, `__PyStub_<module>`, whose methods call Python through the
//! package's own `PyObject`, a class per stubbed Python class,
//! `__PyStub_<module>_<Class>`, wrapping an instance, and a function
//! `__stub_<module>()` that the checker calls where the module's name is
//! used.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

/// A Python type as Dovy sees it.
#[derive(Clone, Debug, PartialEq)]
enum Ty {
    Int,
    Float,
    Bool,
    Str,
    Bytes,
    Unit,
    Dyn,
    List(Box<Ty>),
    Map(Box<Ty>),
    Optional(Box<Ty>),
    /// `tuple[A, B]` of scalar types, a Dovy tuple.
    Tuple(Vec<Ty>),
    /// A class the same stub declares: its wrapper's Dovy name and its
    /// Python name.
    Class(String, String),
}

impl Ty {
    fn dovy(&self) -> String {
        match self {
            Ty::Int => "Int".into(),
            Ty::Float => "f64".into(),
            Ty::Bool => "Bool".into(),
            Ty::Str => "String".into(),
            Ty::Bytes => "Bytes".into(),
            Ty::Unit => "Unit".into(),
            Ty::Dyn => "dyn".into(),
            Ty::List(t) => format!("List<{}>", t.dovy()),
            Ty::Map(t) => format!("Map<String, {}>", t.dovy()),
            Ty::Optional(t) => format!("{}?", t.dovy()),
            Ty::Tuple(ts) => format!("({})", ts.iter().map(Ty::dovy).collect::<Vec<_>>().join(", ")),
            Ty::Class(d, _) => d.clone(),
        }
    }

    /// The Python name of the type, for the error when a value is not one.
    fn python(&self) -> String {
        match self {
            Ty::Int => "int".into(),
            Ty::Float => "float".into(),
            Ty::Bool => "bool".into(),
            Ty::Str => "str".into(),
            Ty::Bytes => "bytes".into(),
            Ty::Unit => "None".into(),
            Ty::Dyn => "object".into(),
            Ty::List(t) => format!("list[{}]", t.python()),
            Ty::Map(t) => format!("dict[str, {}]", t.python()),
            Ty::Optional(t) => format!("{} | None", t.python()),
            Ty::Tuple(ts) => format!("tuple[{}]", ts.iter().map(Ty::python).collect::<Vec<_>>().join(", ")),
            Ty::Class(_, p) => p.clone(),
        }
    }

    fn scalar(&self) -> bool {
        matches!(self, Ty::Int | Ty::Float | Ty::Bool | Ty::Str | Ty::Bytes)
    }

    /// Whether a value of the type passes through `dyn` as it is.
    fn plain(&self) -> bool {
        !matches!(self, Ty::Tuple(_) | Ty::Class(..))
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Kind {
    Positional,
    Normal,
    Keyword,
}

#[derive(Clone, Debug)]
struct Param {
    name: String,
    ty: Ty,
    default: bool,
    kind: Kind,
}

#[derive(Clone, Debug)]
enum Member {
    /// A function whose parameters and result have Dovy types.
    Func { name: String, params: Vec<Param>, ret: Ty },
    /// A function the binding takes `dyn` arguments for: overloads,
    /// `*args`, `async def`.
    Untyped { name: String },
    /// A module variable, or an attribute or property of a class.
    Var { name: String, ty: Ty },
    /// Anything else: the attribute as `dyn`.
    Attr { name: String },
    /// A class: its constructor's parameters (`None` when `__init__` has no
    /// Dovy signature), its attributes and its methods.
    Class { name: String, init: Option<Vec<Param>>, members: Vec<Member> },
    /// A static or class method of a class: a `Func` or an `Untyped`,
    /// called on the class object.
    Static(Box<Member>),
}

impl Member {
    fn name(&self) -> &str {
        match self {
            Member::Func { name, .. }
            | Member::Untyped { name }
            | Member::Var { name, .. }
            | Member::Attr { name }
            | Member::Class { name, .. } => name,
            Member::Static(inner) => inner.name(),
        }
    }
}

/// What annotations can name: the classes of the stub being read.
#[derive(Default)]
struct Ctx {
    /// The module, as `mangle` writes it.
    module: String,
    classes: BTreeSet<String>,
}

/// The modules `import py` names in `texts`.
pub fn imported(texts: &[&str]) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    for text in texts {
        for line in text.lines() {
            let Some(rest) = line.trim_start().strip_prefix("import") else { continue };
            let Some(rest) = rest.trim_start().strip_prefix("py") else { continue };
            let rest = rest.trim_start();
            let Some(rest) = rest.strip_prefix('"') else { continue };
            if let Some(end) = rest.find('"') {
                out.insert(rest[..end].to_string());
            }
        }
    }
    out
}

/// The stub of `module` in one of `dirs`: `a/b.pyi`, `a/b/__init__.pyi`,
/// or the same under `a-stubs`, the name stub-only packages use.
pub fn find(module: &str, dirs: &[PathBuf]) -> Option<PathBuf> {
    let parts: Vec<&str> = module.split('.').collect();
    for dir in dirs {
        for root in [parts[0].to_string(), format!("{}-stubs", parts[0])] {
            let mut base = dir.join(&root);
            for p in &parts[1..] {
                base = base.join(p);
            }
            let file = base.with_extension("pyi");
            if (parts.len() > 1 || root == parts[0]) && file.is_file() {
                return Some(file);
            }
            let init = base.join("__init__.pyi");
            if init.is_file() {
                return Some(init);
            }
        }
    }
    None
}

/// Whether the types of `module` are for the generator to write: it has no
/// stub, or the one of the environment `site` takes names from the files
/// beside it.
pub fn unread(module: &str, dirs: &[PathBuf], site: &Path) -> bool {
    let Some(file) = find(module, dirs) else { return true };
    file.starts_with(site)
        && std::fs::read_to_string(file).is_ok_and(|t| t.lines().any(|l| l.starts_with("from ") && !outside(l)))
}

/// Whether an import takes from Python's own modules, which give types.
fn outside(line: &str) -> bool {
    let from = line[5..].split([' ', '.']).next().unwrap_or("");
    matches!(from, "typing" | "typing_extensions" | "_typeshed" | "collections" | "types" | "abc" | "datetime" | "enum")
}

/// The name of the generated class and function for `module`.
pub fn mangle(module: &str) -> String {
    module.replace('.', "__")
}

/// The generated Dovy binding of each stubbed module, as one file's text.
pub fn generate(stubs: &[(String, PathBuf)]) -> Result<String, String> {
    let mut out = String::from(
        "// Generated by `dovy`: typed bindings from Python stubs (chapter 15.3).\n\nimport math.{BigInt}\n",
    );
    for (module, path) in stubs {
        let text = std::fs::read_to_string(path).map_err(|e| format!("cannot read {}: {e}", path.display()))?;
        let members = parse(module, &text);
        out.push_str(&binding(module, &path.display().to_string(), &members));
    }
    Ok(out)
}

fn quoted(t: &str) -> String {
    t.replace('\\', "\\\\").replace('"', "\\\"").replace('$', "\\$")
}

/// What Python gets for the Dovy value `expr` of type `ty`.
fn arg_expr(ty: &Ty, expr: &str) -> String {
    match ty {
        Ty::Class(..) => format!("{expr}.pyHandle"),
        Ty::Tuple(ts) => {
            let items: Vec<String> = (0..ts.len()).map(|i| format!("{expr}.{i}")).collect();
            format!("__stubTuple([{}])?", items.join(", "))
        }
        _ => expr.to_string(),
    }
}

/// The signature and body of a method calling `name` on `target`.
fn call(target: &str, name: &str, params: &[Param], ret: &Ty, what: &str) -> (String, String) {
    let mut sig = Vec::new();
    let mut body = String::from("        var args: List<dyn> = []\n        var named: Map<String, dyn> = [:]\n");
    let mut stopped = false;
    for p in params {
        let pn = ident(&p.name);
        if p.default {
            let t = match &p.ty {
                Ty::Optional(_) | Ty::Dyn => p.ty.dovy(),
                t => format!("{}?", t.dovy()),
            };
            let t = if t == "dyn" { "dyn?".to_string() } else { t };
            sig.push(format!("{pn}: {t} = null"));
            match p.kind {
                Kind::Positional => {
                    // Positional only: passed while none before it is left out.
                    body.push_str(&format!(
                        "        if {pn} != null and args.count == {} {{\n            args.add({pn})\n        }}\n",
                        position(params, p)
                    ));
                    stopped = true;
                }
                // Positionally while none before it is left out, as C
                // functions want; by name after.
                Kind::Normal => body.push_str(&format!(
                    "        if {pn} != null {{\n            if args.count == {} {{\n                args.add({pn})\n            }} else {{\n                named[\"{}\"] = {pn}\n            }}\n        }}\n",
                    position(params, p),
                    quoted(&p.name)
                )),
                Kind::Keyword => body.push_str(&format!(
                    "        if {pn} != null {{\n            named[\"{}\"] = {pn}\n        }}\n",
                    quoted(&p.name)
                )),
            }
        } else {
            sig.push(format!("{pn}: {}", p.ty.dovy()));
            let v = arg_expr(&p.ty, &pn);
            match p.kind {
                Kind::Keyword => body.push_str(&format!("        named[\"{}\"] = {v}\n", quoted(&p.name))),
                _ if stopped => body.push_str(&format!("        named[\"{}\"] = {v}\n", quoted(&p.name))),
                _ => body.push_str(&format!("        args.add({v})\n")),
            }
        }
    }
    if let Ty::Class(d, _) = ret {
        body.push_str(&format!("        let o = __stubObject({target}, \"{}\", args, named)?\n", quoted(name)));
        body.push_str(&format!("        return Ok({d}(o))\n"));
    } else {
        body.push_str(&format!("        let r = __stubCall({target}, \"{}\", args, named)?\n", quoted(name)));
        body.push_str(&convert(ret, what));
    }
    (sig.join(", "), body)
}

/// The members of a module or class binding whose Python object is
/// `pyHandle`.
fn members_of(owner: &str, members: &[Member], out: &mut String, classes: &mut String, m: &str) {
    members_in(owner, None, members, out, classes, m)
}

/// The members of a binding; `class` names the Python class whose static
/// and class methods are among them.
fn members_in(owner: &str, class: Option<&str>, members: &[Member], out: &mut String, classes: &mut String, m: &str) {
    for member in members {
        let name = member.name();
        if name == "pyHandle" || name == "pyModule" || name == "pyObject" {
            continue;
        }
        let dovy_name = ident(name);
        match member {
            Member::Func { params, ret, .. } => {
                let (sig, body) = call("pyHandle", name, params, ret, &format!("{owner}.{name}"));
                out.push_str(&format!(
                    "    pub fun {dovy_name}({sig}): Result<{}, PyError> {{\n{body}    }}\n",
                    ret.dovy()
                ));
            }
            Member::Untyped { .. } => {
                out.push_str(&format!(
                    "    pub fun {dovy_name}(args: dyn...): Result<dyn, PyError> = __stubCall(pyHandle, \"{}\", args, [:])\n",
                    quoted(name)
                ));
            }
            Member::Static(inner) => {
                let Some(class) = class else { continue };
                // The class object, from the module, for each call.
                let cls = format!("        let cls = __stub_{m}().pyHandle.attr(\"{}\")?\n", quoted(class));
                match &**inner {
                    Member::Func { params, ret, .. } => {
                        let (sig, body) = call("cls", name, params, ret, &format!("{owner}.{name}"));
                        out.push_str(&format!(
                            "    pub static fun {dovy_name}({sig}): Result<{}, PyError> {{\n{cls}{body}    }}\n",
                            ret.dovy()
                        ));
                    }
                    _ => out.push_str(&format!(
                        "    pub static fun {dovy_name}(args: dyn...): Result<dyn, PyError> {{\n{cls}        return __stubCall(cls, \"{}\", args, [:])\n    }}\n",
                        quoted(name)
                    )),
                }
            }
            Member::Var { ty, .. } => {
                let v = format!("__stubAttr(pyHandle, \"{}\")", quoted(name));
                if *ty == Ty::Dyn || !ty.plain() {
                    out.push_str(&format!("    pub get {dovy_name}: dyn = {v}\n"));
                } else {
                    let t = ty.dovy();
                    out.push_str(&format!(
                        "    pub get {dovy_name}: {t} = ({v} as? {t}) ?? fail(\"{}.{} is not a {}\")\n",
                        quoted(owner),
                        quoted(name),
                        quoted(&ty.python())
                    ));
                }
            }
            Member::Attr { .. } => {
                out.push_str(&format!("    pub get {dovy_name}: dyn = __stubAttr(pyHandle, \"{}\")\n", quoted(name)));
            }
            Member::Class { init, members, .. } => {
                let wrapper = format!("__PyStub_{m}_{name}");
                let what = format!("{owner}.{name}");
                // The constructor, on the module.
                match init {
                    Some(params) => {
                        let (sig, body) = call("pyHandle", name, params, &Ty::Class(wrapper.clone(), name.into()), &what);
                        out.push_str(&format!(
                            "    pub fun {dovy_name}({sig}): Result<{wrapper}, PyError> {{\n{body}    }}\n"
                        ));
                    }
                    None => out.push_str(&format!(
                        "    pub fun {dovy_name}(args: dyn...): Result<{wrapper}, PyError> {{\n        let o = __stubObject(pyHandle, \"{}\", args, [:])?\n        return Ok({wrapper}(o))\n    }}\n",
                        quoted(name)
                    )),
                }
                // The wrapper of its instances.
                let mut body = String::new();
                members_in(&what, Some(name), members, &mut body, classes, m);
                classes.push_str(&format!(
                    "\n// `{what}`.\npub class {wrapper}(internal pyHandle: PyObject) {{\n    // The instance itself, as `dyn`.\n    pub get pyObject: dyn = fromPython(pyHandle)\n{body}}}\n"
                ));
            }
        }
    }
}

fn binding(module: &str, origin: &str, members: &[Member]) -> String {
    let m = mangle(module);
    let mut s = format!(
        "\n// `{module}`, from {origin}.\npub class __PyStub_{m}(internal pyHandle: PyObject) {{\n    // The module itself, as `dyn`.\n    pub get pyModule: dyn = fromPython(pyHandle)\n"
    );
    let mut classes = String::new();
    members_of(module, members, &mut s, &mut classes, &m);
    s.push_str("}\n");
    s.push_str(&classes);
    s.push_str(&format!(
        "\npub fun __stub_{m}(): __PyStub_{m} = match module(\"{}\") {{\n    Ok(o) -> __PyStub_{m}(o)\n    Err(e) -> fail(\"cannot import the Python module `{}`: ${{e.message}}\")\n}}\n",
        quoted(module),
        quoted(module)
    ));
    s
}

fn position(params: &[Param], p: &Param) -> usize {
    params.iter().position(|q| q.name == p.name).unwrap_or(0)
}

/// The statements that turn the `dyn` result `r` into `ret`.
fn convert(ret: &Ty, what: &str) -> String {
    let what = quoted(what);
    match ret {
        Ty::Unit => "        return Ok(())\n".into(),
        Ty::Dyn => "        return Ok(r)\n".into(),
        Ty::Optional(inner) => {
            let t = inner.dovy();
            if **inner == Ty::Dyn {
                return "        return Ok(r)\n".into();
            }
            format!(
                "        if __dynIsNull(__dynCheck(r)) {{\n            return Ok(null)\n        }}\n        let v = (r as? {t}) ?? return Err(__stubMismatch(\"{what}\", \"{}\", r))\n        return Ok(v)\n",
                inner.python()
            )
        }
        Ty::Tuple(ts) => {
            let mismatch = format!("return Err(__stubMismatch(\"{what}\", \"{}\", r))", ret.python());
            let mut s = format!(
                "        let items = (r as? List<dyn>) ?? {mismatch}\n        if items.count != {} {{\n            {mismatch}\n        }}\n",
                ts.len()
            );
            let parts: Vec<String> = ts
                .iter()
                .enumerate()
                .map(|(i, t)| {
                    s.push_str(&format!("        let i{i} = (items[{i}] as? {}) ?? {mismatch}\n", t.dovy()));
                    format!("i{i}")
                })
                .collect();
            s.push_str(&format!("        return Ok(({}))\n", parts.join(", ")));
            s
        }
        t => format!(
            "        let v = (r as? {}) ?? return Err(__stubMismatch(\"{what}\", \"{}\", r))\n        return Ok(v)\n",
            t.dovy(),
            t.python()
        ),
    }
}

/// A Python name usable in Dovy: a keyword gets a `_` after it.
fn ident(name: &str) -> String {
    if dovy_syntax::SyntaxKind::from_keyword(name).is_some() { format!("{name}_") } else { name.to_string() }
}

// ------------------------------------------------------------- parsing

/// The public top-level members a stub declares.
fn parse(module: &str, text: &str) -> Vec<Member> {
    let mut ctx = Ctx { module: mangle(module), classes: BTreeSet::new() };
    for line in text.lines() {
        if let Some(rest) = line.strip_prefix("class ") {
            let end = rest.find(['(', ':']).unwrap_or(rest.len());
            let name = rest[..end].trim();
            if !name.starts_with('_') && is_name(name) {
                ctx.classes.insert(name.to_string());
            }
        }
    }
    let bodies = class_bodies(text);
    members(&statements(text), &ctx, &bodies, false)
}

/// The indented body of each top-level class, dedented.
fn class_bodies(text: &str) -> std::collections::BTreeMap<String, String> {
    let mut out = std::collections::BTreeMap::new();
    let lines: Vec<&str> = text.lines().collect();
    let mut i = 0;
    while i < lines.len() {
        let Some(rest) = lines[i].strip_prefix("class ") else {
            i += 1;
            continue;
        };
        let end = rest.find(['(', ':']).unwrap_or(rest.len());
        let name = rest[..end].trim().to_string();
        let mut body = Vec::new();
        i += 1;
        while i < lines.len() && (lines[i].trim().is_empty() || lines[i].starts_with([' ', '\t'])) {
            body.push(lines[i]);
            i += 1;
        }
        let indent =
            body.iter().filter(|l| !l.trim().is_empty()).map(|l| l.len() - l.trim_start().len()).min().unwrap_or(0);
        let text: Vec<&str> = body.iter().map(|l| if l.len() >= indent { &l[indent..] } else { l.trim() }).collect();
        out.insert(name, text.join("\n"));
    }
    out
}

/// The members `stmts` declare, of a module or, with `in_class`, of a class.
fn members(
    stmts: &[String],
    ctx: &Ctx,
    bodies: &std::collections::BTreeMap<String, String>,
    in_class: bool,
) -> Vec<Member> {
    let mut members: Vec<Member> = Vec::new();
    let mut overloaded: BTreeSet<String> = BTreeSet::new();
    let mut decorators: Vec<String> = Vec::new();
    for stmt in stmts {
        if let Some(d) = stmt.strip_prefix('@') {
            decorators.push(d.trim().to_string());
            continue;
        }
        let decos = std::mem::take(&mut decorators);
        let (is_async, def) = match stmt.strip_prefix("async def ") {
            Some(rest) => (true, Some(rest)),
            None => (false, stmt.strip_prefix("def ")),
        };
        if let Some(def) = def {
            let Some(open) = def.find('(') else { continue };
            let name = def[..open].trim().to_string();
            if name.starts_with('_') && !(in_class && name == "__init__") {
                continue;
            }
            let has = |d: &str| decos.iter().any(|x| x == d || x.ends_with(&format!(".{d}")));
            let overload = has("overload");
            if overload {
                overloaded.insert(name.clone());
            }
            // Static and class methods are called on the class object.
            let fixed = has("staticmethod") || has("classmethod");
            let first = match () {
                _ if !in_class || has("staticmethod") => None,
                _ if has("classmethod") => Some("cls"),
                _ => Some("self"),
            };
            let f = if is_async || overload { None } else { function(&name, &def[open..], ctx, first) };
            members.retain(|m| m.name() != name);
            if in_class && fixed {
                members.push(Member::Static(Box::new(f.unwrap_or(Member::Untyped { name }))));
                continue;
            }
            if in_class && (has("property") || has("cached_property")) {
                let ty = match &f {
                    Some(Member::Func { params, ret, .. }) if params.is_empty() => ret.clone(),
                    _ => Ty::Dyn,
                };
                members.push(Member::Var { name, ty });
                continue;
            }
            members.push(f.unwrap_or(Member::Untyped { name }));
            continue;
        }
        if let Some(rest) = stmt.strip_prefix("class ") {
            let end = rest.find(['(', ':']).unwrap_or(rest.len());
            let name = rest[..end].trim().to_string();
            if !name.starts_with('_') && is_name(&name) {
                members.retain(|m| m.name() != name);
                if in_class {
                    members.push(Member::Attr { name });
                    continue;
                }
                let body = bodies.get(&name).map(String::as_str).unwrap_or("");
                let inner = members_class(body, ctx, bodies);
                members.push(Member::Class { name, init: inner.0, members: inner.1 });
            }
            continue;
        }
        // `name: type` or `name: type = value`.
        if let Some(colon) = stmt.find(':') {
            let name = stmt[..colon].trim();
            if is_name(name) && !name.starts_with('_') {
                let ann = stmt[colon + 1..].split('=').next().unwrap_or("").trim();
                if ann.starts_with("TypeAlias") || ann.starts_with("ClassVar") {
                    continue;
                }
                // `Final[T]` is a `T`; a bare `Final` says nothing of it.
                let ty = match ann.strip_prefix("Final") {
                    Some(rest) if rest.starts_with('[') && rest.ends_with(']') => {
                        annotation_in(&rest[1..rest.len() - 1], ctx)
                    }
                    Some(_) => Ty::Dyn,
                    None => annotation_in(ann, ctx),
                };
                let name = name.to_string();
                members.retain(|m| m.name() != name);
                members.push(Member::Var { name, ty });
            }
        }
    }
    // Overloads have no one signature.
    for m in members.iter_mut() {
        if overloaded.contains(m.name()) {
            *m = Member::Untyped { name: m.name().to_string() };
        }
    }
    members
}

/// A class body: the parameters of its constructor, and its members.
fn members_class(
    body: &str,
    ctx: &Ctx,
    bodies: &std::collections::BTreeMap<String, String>,
) -> (Option<Vec<Param>>, Vec<Member>) {
    let mut all = members(&statements(body), ctx, bodies, true);
    let init = match all.iter().position(|m| m.name() == "__init__") {
        Some(i) => match all.remove(i) {
            Member::Func { params, .. } => Some(params),
            _ => None,
        },
        // No `__init__`: `object`'s, which takes nothing.
        None => Some(Vec::new()),
    };
    (init, all)
}

fn is_name(s: &str) -> bool {
    !s.is_empty()
        && s.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
        && !s.chars().next().is_some_and(|c| c.is_ascii_digit())
}

/// The top-level statements of a stub, each on one line: brackets
/// joined, comments and indented blocks left out.
fn statements(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut current = String::new();
    let mut depth = 0i32;
    for raw in text.lines() {
        let line = match raw.find('#') {
            Some(i) if !in_string(raw, i) => &raw[..i],
            _ => raw,
        };
        if depth == 0 {
            if line.trim().is_empty() || line.starts_with([' ', '\t']) {
                continue;
            }
            current.clear();
        }
        for c in line.chars() {
            match c {
                '(' | '[' | '{' => depth += 1,
                ')' | ']' | '}' => depth -= 1,
                _ => {}
            }
        }
        current.push_str(line.trim());
        current.push(' ');
        if depth <= 0 {
            depth = 0;
            out.push(current.trim().to_string());
            current.clear();
        }
    }
    out
}

fn in_string(line: &str, at: usize) -> bool {
    line[..at].chars().filter(|&c| c == '"' || c == '\'').count() % 2 == 1
}

/// `(params) -> ret: ...` as a typed function, or `None` when it has no
/// Dovy signature. A method's first parameter, `self`, is left out.
fn function(name: &str, rest: &str, ctx: &Ctx, receiver: Option<&str>) -> Option<Member> {
    let close = matching(rest, 0)?;
    let inner = &rest[1..close];
    let after = &rest[close + 1..];
    let ret = match after.find("->") {
        Some(i) => {
            let r = after[i + 2..].trim();
            let r = r.strip_suffix("...").unwrap_or(r).trim();
            let r = r.strip_suffix(':').unwrap_or(r).trim();
            annotation_in(r, ctx)
        }
        None => Ty::Dyn,
    };
    let mut params = Vec::new();
    let mut kind = Kind::Normal;
    let mut parts = split_top(inner, ',');
    if let Some(receiver) = receiver {
        let first = parts.first().map(|p| p.split(':').next().unwrap_or("").trim().to_string());
        if first.as_deref() != Some(receiver) {
            return None;
        }
        parts.remove(0);
    }
    // A `/` makes the parameters before it positional only.
    let slash = parts.iter().position(|p| p.trim() == "/");
    for (i, part) in parts.iter().enumerate() {
        let p = part.trim();
        if p.is_empty() || p == "/" {
            continue;
        }
        if p == "*" {
            kind = Kind::Keyword;
            continue;
        }
        if p.starts_with("**") {
            continue;
        }
        if p.starts_with('*') {
            return None;
        }
        let (decl, default) = match split_top(p, '=').as_slice() {
            [d] => (d.trim().to_string(), false),
            [d, _] => (d.trim().to_string(), true),
            _ => return None,
        };
        let (pname, ty) = match decl.split_once(':') {
            Some((n, t)) => (n.trim().to_string(), annotation_in(t.trim(), ctx)),
            None => (decl.trim().to_string(), Ty::Dyn),
        };
        // Old stubs mark positional-only parameters with two underscores.
        let positional = slash.is_some_and(|s| i < s) || pname.starts_with("__");
        let pname = pname.trim_start_matches('_').to_string();
        if !is_name(&pname) || pname == "self" {
            return None;
        }
        let ty = if ty == Ty::Unit { Ty::Dyn } else { ty };
        // A left-out argument is `null`; a tuple or an instance has no
        // `null` to pass, so it goes as `dyn`.
        let ty = if default && !ty.plain() { Ty::Dyn } else { ty };
        params.push(Param { name: pname, ty, default, kind: if positional { Kind::Positional } else { kind } });
    }
    Some(Member::Func { name: name.to_string(), params, ret })
}

/// The index of the bracket closing the one at `open`.
fn matching(s: &str, open: usize) -> Option<usize> {
    let mut depth = 0;
    for (i, c) in s.char_indices().skip(open) {
        match c {
            '(' | '[' | '{' => depth += 1,
            ')' | ']' | '}' => {
                depth -= 1;
                if depth == 0 {
                    return Some(i);
                }
            }
            _ => {}
        }
    }
    None
}

/// `s` split at `sep` outside brackets.
fn split_top(s: &str, sep: char) -> Vec<String> {
    let mut out = Vec::new();
    let mut depth = 0;
    let mut current = String::new();
    for c in s.chars() {
        match c {
            '(' | '[' | '{' => depth += 1,
            ')' | ']' | '}' => depth -= 1,
            _ => {}
        }
        if c == sep && depth == 0 {
            out.push(std::mem::take(&mut current));
        } else {
            current.push(c);
        }
    }
    if !current.trim().is_empty() || !out.is_empty() {
        out.push(current);
    }
    out
}

/// A type annotation as a Dovy type; what has none is `dyn`.
#[cfg(test)]
fn annotation(text: &str) -> Ty {
    annotation_in(text, &Ctx::default())
}

/// A type annotation as a Dovy type, with the stub's classes; what has none
/// is `dyn`.
fn annotation_in(text: &str, ctx: &Ctx) -> Ty {
    let t = text.trim().trim_matches('"').trim_matches('\'').trim();
    let unions = split_top(t, '|');
    if unions.len() > 1 {
        let (none, rest): (Vec<&String>, Vec<&String>) = unions.iter().partition(|u| u.trim() == "None");
        return match (none.is_empty(), rest.as_slice()) {
            (false, [one]) => optional(annotation_in(one, ctx)),
            _ => Ty::Dyn,
        };
    }
    let (head, args) = match t.find('[') {
        Some(i) if t.ends_with(']') => (t[..i].trim(), split_top(&t[i + 1..t.len() - 1], ',')),
        _ => (t, Vec::new()),
    };
    let head = head.rsplit('.').next().unwrap_or(head);
    // Inside a list, a map or a union, only types that pass through `dyn`.
    let inner = |x: &str| match annotation_in(x, ctx) {
        Ty::Unit => Ty::Dyn,
        t if !t.plain() => Ty::Dyn,
        t => t,
    };
    match (head, args.as_slice()) {
        ("int", []) => Ty::Int,
        ("float", []) => Ty::Float,
        ("bool", []) => Ty::Bool,
        ("str", []) => Ty::Str,
        ("bytes", []) => Ty::Bytes,
        ("None" | "NoReturn" | "Never", []) => Ty::Unit,
        ("Optional", [x]) => optional(annotation_in(x, ctx)),
        ("Union", xs) => {
            let rest: Vec<&String> = xs.iter().filter(|x| x.trim() != "None").collect();
            if rest.len() == 1 && rest.len() < xs.len() { optional(annotation_in(rest[0], ctx)) } else { Ty::Dyn }
        }
        ("list" | "List" | "Sequence" | "MutableSequence", [x]) => match inner(x) {
            Ty::Dyn => Ty::List(Box::new(Ty::Dyn)),
            t => Ty::List(Box::new(t)),
        },
        // `tuple[X, ...]` is a sequence of any length.
        ("tuple" | "Tuple", [x, dots]) if dots.trim() == "..." => Ty::List(Box::new(inner(x))),
        ("tuple" | "Tuple", xs) if xs.len() >= 2 => {
            let ts: Vec<Ty> = xs.iter().map(|x| annotation_in(x, ctx)).collect();
            if ts.iter().all(Ty::scalar) { Ty::Tuple(ts) } else { Ty::Dyn }
        }
        ("dict" | "Dict" | "Mapping" | "MutableMapping", [k, v]) if annotation_in(k, ctx) == Ty::Str => {
            Ty::Map(Box::new(inner(v)))
        }
        (name, []) if ctx.classes.contains(name) => {
            Ty::Class(format!("__PyStub_{}_{name}", ctx.module), name.to_string())
        }
        _ => Ty::Dyn,
    }
}

fn optional(t: Ty) -> Ty {
    match t {
        Ty::Dyn | Ty::Unit | Ty::Tuple(_) | Ty::Class(..) => Ty::Dyn,
        Ty::Optional(_) => t,
        t => Ty::Optional(Box::new(t)),
    }
}

/// Where stubs are looked for: the project's `stubs` directory, the
/// directories of `DOVY_PYTHON_STUBS`, and the environment of
/// `[python-dependencies]`, where stub packages (`types-*`) and packages
/// that ship their own stubs are installed.
pub fn dirs(root: Option<&Path>, site: Option<&Path>) -> Vec<PathBuf> {
    let mut out = Vec::new();
    if let Some(r) = root {
        out.push(r.join("stubs"));
    }
    if let Some(extra) = std::env::var_os("DOVY_PYTHON_STUBS") {
        out.extend(std::env::split_paths(&extra));
    }
    if let Some(s) = site {
        out.push(s.to_path_buf());
    }
    out
}

/// A comment for each module of `imported` with no stub among `stubs`: why
/// it has no types, which [`report`] reads.
pub fn untyped(imported: &BTreeSet<String>, stubs: &[(String, PathBuf)], site: Option<&Path>) -> String {
    let mut out = String::new();
    for m in imported.iter().filter(|m| !stubs.iter().any(|(s, _)| s == *m)) {
        let top = m.split('.').next().unwrap_or(m);
        let installed = site.and_then(|s| std::fs::read_dir(s).ok()).is_some_and(|mut entries| {
            entries.any(|e| e.is_ok_and(|e| e.file_name().to_string_lossy().split('.').next() == Some(top)))
        });
        let why = if installed {
            "its package gives none that `dovy` reads"
        } else {
            "it is Python's own, or outside the project's environment"
        };
        out.push_str(&format!("// `{m}` has no types: {why}\n"));
    }
    out
}

/// What `dovy check --python-types` prints: the names of Python modules the
/// program uses through `dyn`, by module, and where their types would come
/// from. `files` are the program's, by the name shown and the text.
pub fn report(root: Option<&Path>, files: &[(&str, &str)], used: &dovy_hir::PythonUsed) -> String {
    let generated = |name: &str| files.iter().find(|(d, _)| *d == name).map_or("", |(_, t)| *t);
    let stubs = generated("<std>/python/stubs.dovy");
    let reasons = generated("<std>/python/environment.dovy");
    // By module, each name with its first place and how often it is used.
    let mut modules: std::collections::BTreeMap<&str, Vec<(String, String, usize)>> = Default::default();
    for (file, at, module) in used {
        let (shown, text) = files[*file];
        let after = |s: &str| -> Option<(String, usize)> {
            let word = |s: &str| s.find(|c| !in_word(c)).unwrap_or(s.len());
            let rest = &s[word(s)..];
            let name = rest.trim_start().strip_prefix('.')?.trim_start();
            Some((name[..word(name)].to_string(), s.len() - name.len()))
        };
        let from = &text[*at..];
        let (name, declared) = match after(from) {
            None => (String::new(), None),
            // The typed module as `dyn`.
            Some((n, skip)) if n == "pyModule" => (after(&from[skip..]).map_or(n, |(n, _)| n), Some("dyn".to_string())),
            Some((n, _)) => {
                let d = signature(stubs, module, &n);
                (n, d)
            }
        };
        let typed = stubs.contains(&format!("\n// `{module}`, from "));
        let label = match &declared {
            // Typed, or the typed module as a value.
            Some(d) if !d.split(|c| !in_word(c)).any(|w| w == "dyn") => continue,
            None if typed => continue,
            Some(d) if d != "dyn" => d.clone(),
            _ if name.is_empty() => "the module, as a value".to_string(),
            _ => name,
        };
        let names = modules.entry(module).or_default();
        match names.iter_mut().find(|(l, _, _)| *l == label) {
            Some(n) => n.2 += 1,
            None => {
                let (line, col) = crate::diag::line_col(text, *at);
                names.push((label, format!("{shown}:{line}:{col}"), 1));
            }
        }
    }
    if modules.is_empty() {
        return if used.is_empty() {
            "the program uses no Python module\n".into()
        } else {
            "every name the program takes from Python modules has a type\n".into()
        };
    }
    let mut out = String::new();
    for (module, names) in modules {
        let own = format!("stubs/{}/__init__.pyi", module.replace('.', "/"));
        let origin = stubs.split_once(&format!("\n// `{module}`, from ")).and_then(|(_, r)| r.split_once(".\n"));
        let to = match origin {
            Some((o, _)) => {
                let o = root
                    .and_then(|r| Path::new(o).strip_prefix(r).ok())
                    .map_or(o.to_string(), |p| p.display().to_string());
                let o = o.replace('\\', "/");
                out.push_str(&format!("{module}, typed from {o}\n"));
                if o.starts_with("stubs/") {
                    format!("say more in {o}")
                } else {
                    format!("copy that stub to {own} and say more there")
                }
            }
            None => {
                let start = format!("// `{module}` has no types: ");
                let why = reasons.lines().find_map(|l| l.strip_prefix(&start)).unwrap_or("none were found");
                out.push_str(&format!("{module} has no types: {why}\n"));
                format!("write {own}")
            }
        };
        for (label, place, count) in names {
            let more = if count > 1 { format!(" and {} more", count - 1) } else { String::new() };
            out.push_str(&format!("    {label}  {place}{more}\n"));
        }
        out.push_str(&format!("    to type them: {to}\n"));
    }
    out
}

fn in_word(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '_' || !c.is_ascii()
}

/// What the binding of `module` in `stubs` declares `name` as: the type of a
/// variable, or `name(parameters): result`.
fn signature(stubs: &str, module: &str, name: &str) -> Option<String> {
    let m = mangle(module);
    let (_, rest) = stubs.split_once(&format!("\npub class __PyStub_{m}("))?;
    let body = rest.split_once("\n}\n").map_or(rest, |(b, _)| b);
    let get = format!("    pub get {name}: ");
    let fun = format!("    pub fun {name}(");
    for l in body.lines() {
        if let Some(t) = l.strip_prefix(&get) {
            return Some(t.split_once(" = ").map_or(t, |(t, _)| t).to_string());
        }
        if l.starts_with(&fun) {
            let (params, ret) = l["    pub fun ".len()..].split_once("): Result<")?;
            let ret = ret.split_once(", PyError>").map_or(ret, |(r, _)| r);
            return Some(format!("{params}): {ret}").replace(&format!("__PyStub_{m}_"), ""));
        }
    }
    None
}

/// The program that writes the stubs of the modules whose package has none.
pub const GENERATOR: &str = include_str!("../../../compiler/src/driver/pystubs_gen.py");

/// The stubs of `modules` made from their own source, in the environment
/// `site`, without running it: the directory they are in, remade when the
/// modules, `dovy.toml` or `dovy.lock` change. A module that cannot be read
/// has none, and stays `dyn`.
pub fn from_sources(root: &Path, site: &Path, python: &Path, modules: &[&String]) -> Option<PathBuf> {
    if modules.is_empty() {
        return None;
    }
    let out = root.join("target").join("python").join("stubs");
    let manifest = root.join("dovy.toml");
    let read = |p: &Path| std::fs::read_to_string(p).unwrap_or_default();
    let mut stamp = format!("{}\n{}\n", GENERATOR, site.display());
    for m in modules {
        stamp.push_str(&format!("{m}\n"));
    }
    stamp.push_str(&read(&manifest));
    stamp.push_str(&read(&root.join("dovy.lock")));
    let marker = out.join("made.txt");
    if read(&marker) != stamp {
        let _ = std::fs::remove_dir_all(&out);
        std::fs::create_dir_all(&out).ok()?;
        let script = out.join("generate.py");
        std::fs::write(&script, GENERATOR).ok()?;
        let mut c = std::process::Command::new(python);
        c.arg("-I").arg(&script).arg(&out).arg(site).arg(&manifest).args(modules);
        // Without its answer the modules stay `dyn`, as if they had no stub.
        c.output().ok().filter(|o| o.status.success())?;
        std::fs::write(&marker, stamp).ok()?;
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn annotations_become_dovy_types() {
        assert_eq!(annotation("int").dovy(), "Int");
        assert_eq!(annotation("float | None").dovy(), "f64?");
        assert_eq!(annotation("Optional[str]").dovy(), "String?");
        assert_eq!(annotation("list[int]").dovy(), "List<Int>");
        assert_eq!(annotation("dict[str, list[float]]").dovy(), "Map<String, List<f64>>");
        assert_eq!(annotation("dict[int, str]").dovy(), "dyn");
        assert_eq!(annotation("int | str").dovy(), "dyn");
        assert_eq!(annotation("SupportsIndex").dovy(), "dyn");
        assert_eq!(annotation("typing.List[bytes]").dovy(), "List<Bytes>");
    }

    fn show(m: &Member) -> String {
        let params = |ps: &[Param]| {
            ps.iter()
                .map(|p| format!("{}:{}{}{:?}", p.name, p.ty.dovy(), if p.default { "=" } else { "" }, p.kind))
                .collect::<Vec<_>>()
                .join(",")
        };
        match m {
            Member::Func { name, params: ps, ret } => format!("fun {name}({}) -> {}", params(ps), ret.dovy()),
            Member::Untyped { name } => format!("untyped {name}"),
            Member::Var { name, ty } => format!("var {name}: {}", ty.dovy()),
            Member::Attr { name } => format!("attr {name}"),
            Member::Class { name, init, members } => format!(
                "class {name}({}) {{{}}}",
                init.as_deref().map(params).unwrap_or_else(|| "?".into()),
                members.iter().map(show).collect::<Vec<_>>().join("; ")
            ),
            Member::Static(inner) => format!("static {}", show(inner)),
        }
    }

    #[test]
    fn stubs_give_functions_variables_and_the_rest_as_dyn() {
        let members = parse(
            "m",
            "import sys\nfrom typing import overload\n\npi: float\ne: Final = 2.7\n\ndef gcd(*integers: int) -> int: ...\ndef sqrt(x: float, /) -> float: ...\ndef isclose(\n    a: float,\n    b: float,\n    *,\n    rel_tol: float = 1e-09,\n) -> bool: ...\n@overload\ndef f(x: int) -> int: ...\n@overload\ndef f(x: str) -> str: ...\ndef _hidden() -> None: ...\nasync def fetch(url: str) -> bytes: ...\n",
        );
        let names: Vec<String> = members.iter().map(show).collect();
        assert_eq!(
            names,
            [
                "var pi: f64",
                "var e: dyn",
                "untyped gcd",
                "fun sqrt(x:f64Positional) -> f64",
                "fun isclose(a:f64Normal,b:f64Normal,rel_tol:f64=Keyword) -> Bool",
                "untyped f",
                "untyped fetch",
            ]
        );
    }

    #[test]
    fn classes_and_tuples_get_dovy_types() {
        assert_eq!(annotation("tuple[int, str]").dovy(), "(Int, String)");
        assert_eq!(annotation("tuple[float, ...]").dovy(), "List<f64>");
        assert_eq!(annotation("tuple[int, list[int]]").dovy(), "dyn");
        let members = parse(
            "geo",
            "class Point:\n    x: float\n    y: float\n    def __init__(self, x: float, y: float = 0.0) -> None: ...\n    def norm(self) -> float: ...\n    def moved(self, dx: float, dy: float) -> Point: ...\n    @property\n    def label(self) -> str: ...\n    @staticmethod\n    def parse(text: str) -> Point: ...\n    @classmethod\n    def polar(cls, r: float, a: float) -> Point: ...\n\ndef origin() -> Point: ...\ndef divmod_(a: int, b: int) -> tuple[int, int]: ...\n",
        );
        let names: Vec<String> = members.iter().map(show).collect();
        assert_eq!(
            names,
            [
                "class Point(x:f64Normal,y:f64=Normal) {var x: f64; var y: f64; fun norm() -> f64; fun moved(dx:f64Normal,dy:f64Normal) -> __PyStub_geo_Point; var label: String; static fun parse(text:StringNormal) -> __PyStub_geo_Point; static fun polar(r:f64Normal,a:f64Normal) -> __PyStub_geo_Point}",
                "fun origin() -> __PyStub_geo_Point",
                "fun divmod_(a:IntNormal,b:IntNormal) -> (Int, Int)",
            ]
        );
    }

    #[test]
    fn modules_are_found_by_their_imports() {
        let found = imported(&["import py \"numpy.linalg\" as la\nimport py \"math\"\nimport math.{BigInt}\n"]);
        assert_eq!(found.into_iter().collect::<Vec<_>>(), ["math", "numpy.linalg"]);
    }
}
