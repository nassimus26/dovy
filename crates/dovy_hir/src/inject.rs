// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Dependency injection (chapter 24.4): each `wire<T>()` becomes a
//! generated function that builds `T` and what it needs with plain
//! constructor and provider calls, in dependency order. `@Component`
//! types are bound under their own type and every trait they implement,
//! `@Provides` functions under their result type (`Result<T>` makes the
//! wiring fallible). A missing binding, an ambiguous one and a cycle are
//! compile errors that show the chain of dependencies. A component or
//! provider with a `profile` exists only when that profile is chosen
//! (`dovy build --profile`, or `[inject] profile` in dovy.toml); `@Init`
//! methods run once a component is built; `List<any T>` receives every
//! component implementing `T`, by `@Order`; `@Named` picks one of several.

use std::collections::HashMap;
use std::sync::Mutex;

use dovy_syntax::{Parse, SyntaxKind::*, SyntaxNode, TextRange};

use crate::collect::{Cx, Source};
use crate::{AdtId, AdtKind, Annotated, FuncId, FuncKind, Ty};

/// The profile chosen with `--profile`, which wins over the manifest's.
static PROFILE: Mutex<Option<String>> = Mutex::new(None);
/// The profile of `[inject] profile` in dovy.toml.
static DEFAULT_PROFILE: Mutex<Option<String>> = Mutex::new(None);
static COMMAND_PROFILE: Mutex<Option<String>> = Mutex::new(None);

/// Choose the injection profile from the command line (chapter 24.4).
pub fn set_profile(profile: Option<String>) {
    *PROFILE.lock().unwrap_or_else(|e| e.into_inner()) = profile;
}

/// The profile of the project's manifest, used when the command line
/// chooses none.
pub fn set_default_profile(profile: Option<String>) {
    *DEFAULT_PROFILE.lock().unwrap_or_else(|e| e.into_inner()) = profile;
}

/// The profile of the command when neither the command line, the
/// environment nor the manifest chooses one: `dev` for `dovy run` and
/// `dovy test` (24.3).
pub fn set_command_profile(profile: Option<String>) {
    *COMMAND_PROFILE.lock().unwrap_or_else(|e| e.into_inner()) = profile;
}

/// The profile builds are for, if any: `--profile`, then `DOVY_PROFILE`,
/// then `[inject] profile` of the manifest, then the command's own.
pub fn profile() -> Option<String> {
    let chosen = PROFILE.lock().unwrap_or_else(|e| e.into_inner()).clone();
    chosen
        .or_else(|| std::env::var("DOVY_PROFILE").ok().filter(|p| !p.trim().is_empty()))
        .or_else(|| DEFAULT_PROFILE.lock().unwrap_or_else(|e| e.into_inner()).clone())
        .or_else(|| COMMAND_PROFILE.lock().unwrap_or_else(|e| e.into_inner()).clone())
}

/// Whether a declaration with `profile = spec` exists in this build: an
/// empty spec always, `dev` only in `dev`, `!prod` in every profile but
/// `prod`, and `dev, test` in either.
fn in_profile(spec: &str, current: Option<&str>) -> bool {
    let spec = spec.trim();
    if spec.is_empty() {
        return true;
    }
    spec.split(',').map(str::trim).any(|p| match p.strip_prefix('!') {
        Some(not) => current != Some(not.trim()),
        None => current == Some(p),
    })
}

/// How long a component lives (chapter 24.4).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Kind {
    /// One for the wired graph.
    Shared,
    /// One for every dependent, living as long as it does.
    Each,
    /// One for each request or message handled.
    Request,
    /// One for each fiber.
    Fiber,
}

impl Kind {
    fn name(self) -> &'static str {
        match self {
            Kind::Shared => "Shared",
            Kind::Each => "Each",
            Kind::Request => "Request",
            Kind::Fiber => "Fiber",
        }
    }

    /// Whether a component living as `self` may hold one of `held`
    /// directly: only what lives at least as long.
    fn may_hold(self, held: Kind) -> bool {
        match held {
            Kind::Shared | Kind::Each => true,
            Kind::Request | Kind::Fiber => self == held,
        }
    }
}

/// A `@Component` type.
#[derive(Clone, Copy)]
struct Comp {
    adt: AdtId,
    scope: Kind,
    primary: bool,
    /// Its place in a `List<any T>` (`@Order`), then declaration order.
    order: i64,
    /// `whenConfig`: the place in `Graph::settings` of the setting that
    /// must be `true`, when the program is wired, for it to exist (24.3).
    setting: Option<usize>,
}

/// The bindings of the program.
struct Graph {
    components: Vec<Comp>,
    /// `@Provides` functions: each with the type it provides and whether
    /// it returns a `Result`.
    providers: Vec<(FuncId, Ty, bool)>,
    /// Components left out by a `when` condition that is false, with the
    /// condition as written.
    excluded: Vec<(AdtId, String)>,
    /// The settings named by `whenConfig`.
    settings: Vec<String>,
}

/// The text of a string argument of an annotation, as written.
fn arg_str(cx: &Cx, u: &crate::AnnotationUse, index: usize) -> Option<String> {
    let f = u.args.get(index)?;
    let Source::Default { expr, .. } = &cx.sources[f.0 as usize] else { return None };
    let text = expr.text().to_string();
    let text = text.trim();
    text.strip_prefix('"').and_then(|t| t.strip_suffix('"')).map(str::to_string)
}

/// The integer argument of an annotation, as written.
fn arg_int(cx: &Cx, u: &crate::AnnotationUse, index: usize) -> Option<i64> {
    let f = u.args.get(index)?;
    let Source::Default { expr, .. } = &cx.sources[f.0 as usize] else { return None };
    expr.text().to_string().trim().replace('_', "").parse().ok()
}

/// The `@Named` name of a declaration.
fn named(cx: &Cx, owner: Annotated) -> Option<String> {
    cx.hir.builtin_on(owner, "Named").and_then(|u| arg_str(cx, u, 0))
}

/// The function generated for `wire<T>()` in a file.
pub(crate) struct Wire {
    pub file: usize,
    pub ty: Ty,
    /// For a call with `with = [...]`, the call: its function takes the
    /// replacements, in order.
    pub call: Option<TextRange>,
    /// `wireClosing<T>()`: the result is a `Wired<T>` that closes the
    /// graph.
    pub closing: bool,
    /// None when the graph has an error, reported already.
    pub func: Option<FuncId>,
}

pub(crate) fn wire(cx: &mut Cx, files: &[Parse]) {
    let mut calls: Vec<(usize, SyntaxNode, TextRange, Vec<SyntaxNode>, bool)> = Vec::new();
    for (file, parse) in files.iter().enumerate() {
        // Most files call neither, nor does the prelude, whose comments
        // speak of both: their trees are not walked.
        if file == cx.hir.prelude_file || !parse.text().contains("wire") {
            continue;
        }
        for call in parse.syntax().descendants().filter(|n| n.kind() == CALL_EXPR) {
            let Some(callee) = call.children().next() else { continue };
            if callee.kind() != PATH_EXPR || (callee.text() != "wire" && callee.text() != "wireClosing") {
                continue;
            }
            let closing = callee.text() == "wireClosing";
            let Some(targs) = crate::collect::type_args(&call) else { continue };
            if targs.len() == 1 {
                calls.push((file, targs[0].clone(), call.text_range(), with_items(&call), closing));
            }
        }
    }
    if calls.is_empty() {
        return;
    }
    let current = profile();
    let graph = bindings(cx, current.as_deref());
    // Every other profile named is checked too, so a binding missing in
    // one is an error before a build for it.
    let others: Vec<(String, Graph)> = profiles_named(cx)
        .into_iter()
        .filter(|p| Some(p) != current.as_ref())
        .map(|p| {
            let g = bindings(cx, Some(&p));
            (p, g)
        })
        .collect();
    for (file, targ, range, items, closing) in calls {
        let ty = cx.resolve_type(file, &targ, None);
        if ty == Ty::Error {
            continue;
        }
        if !items.is_empty() {
            // Replacements: each binds its type and the traits it implements.
            let mut seeds = Vec::new();
            for item in &items {
                match replacement_type(cx, file, item) {
                    Some(t) => seeds.push(t),
                    None => {
                        cx.error(
                            file,
                            item.text_range(),
                            "`with` needs to see the type of each replacement: write a constructor call such as `FakeClock()`, or a call with its type, such as `mock<Mailer>()`".to_string(),
                            None,
                        );
                        seeds.push(Ty::Error);
                    }
                }
            }
            let func = if seeds.contains(&Ty::Error) {
                None
            } else {
                generate_with(cx, &graph, file, ty, range, &seeds, closing)
            };
            cx.wires.push(Wire { file, ty, call: Some(range), closing, func });
            continue;
        }
        if cx.wires.iter().any(|w| w.file == file && w.ty == ty && w.call.is_none() && w.closing == closing) {
            continue;
        }
        let func = generate_with(cx, &graph, file, ty, range, &[], closing);
        let ok = func.is_some();
        cx.wires.push(Wire { file, ty, call: None, closing, func });
        if !ok {
            continue;
        }
        for (name, g) in &others {
            let shown = cx.hir.show(ty);
            let mut plan = Plan::new(cx, g, file, HashMap::new());
            if let Err(message) = plan.resolve(ty) {
                cx.error(
                    file,
                    range,
                    format!("`wire<{shown}>()` cannot build it in profile `{name}`: {message}"),
                    None,
                );
            }
        }
    }
}

/// The elements of a `with = [...]` argument.
fn with_items(call: &SyntaxNode) -> Vec<SyntaxNode> {
    let Some(list) = call.children().find(|n| n.kind() == ARG_LIST) else { return Vec::new() };
    for arg in list.children().filter(|n| n.kind() == ARG) {
        let named = arg.children().find(|n| n.kind() == NAME).is_some_and(|n| n.text() == "with");
        if !named {
            continue;
        }
        if let Some(e) = arg.children().find(|n| n.kind() != NAME)
            && e.kind() == LIST_EXPR
        {
            return e.children().collect();
        }
    }
    Vec::new()
}

/// The type of a replacement written as `Type(...)` or `f<Type>(...)`.
fn replacement_type(cx: &mut Cx, file: usize, item: &SyntaxNode) -> Option<Ty> {
    if item.kind() != CALL_EXPR {
        return None;
    }
    let callee = item.children().next()?;
    let targs = crate::collect::type_args(item).or_else(|| crate::collect::type_args(&callee));
    if let Some(targs) = targs
        && targs.len() == 1
    {
        let t = cx.resolve_type(file, &targs[0], None);
        return (t != Ty::Error).then_some(t);
    }
    if callee.kind() != PATH_EXPR {
        return None;
    }
    let name = callee.text().to_string();
    if !name.chars().next().is_some_and(char::is_uppercase) {
        return None;
    }
    let parse = dovy_syntax::parse(&format!("fun __replacement(x: {name}) {{}}\n"));
    let node = parse.syntax().descendants().find(|n| crate::collect::is_type_node(n.kind()))?;
    let t = cx.resolve_type(file, &node, None);
    (t != Ty::Error).then_some(t)
}

/// The profiles that `profile = ...` arguments name, `!` removed.
fn profiles_named(cx: &Cx) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for u in &cx.hir.annotations {
        let index = match cx.hir.builtin_name_of(u.ann) {
            Some("Component") => 1,
            Some("Provides") => 0,
            _ => continue,
        };
        for p in arg_str(cx, u, index).unwrap_or_default().split(',') {
            let p = p.trim().trim_start_matches('!').trim();
            if !p.is_empty() && !out.iter().any(|q| q == p) {
                out.push(p.to_string());
            }
        }
    }
    out.sort();
    out
}

/// A value of a `when` condition.
#[derive(PartialEq)]
enum Cond {
    Bool(bool),
    Str(String),
}

/// Compute a `when = ...` condition (chapter 24.4) while wiring, which
/// happens before bodies are checked: literals, `not`, `and`, `or`, `==`
/// and `!=`, `Feature.enabled("name")`, `Target.os()`, `Target.arch()`,
/// and the program's constants made of these.
fn condition(cx: &mut Cx, file: usize, e: &SyntaxNode, depth: usize) -> Result<Cond, String> {
    let unsupported = || {
        format!(
            "`{}` cannot be computed while wiring: a `when` condition is made of literals, constants, `Feature.enabled(name)`, `Target.os()`, `Target.arch()`, `not`, `and`, `or`, `==` and `!=`",
            e.text()
        )
    };
    if depth > 32 {
        return Err("the condition's constants refer to each other too deeply".into());
    }
    let kids: Vec<SyntaxNode> = e.children().collect();
    let op = e
        .children_with_tokens()
        .filter_map(|t| t.into_token())
        .find(|t| !t.kind().is_trivia())
        .map(|t| t.text().to_string());
    match e.kind() {
        STRING_LIT | LITERAL => {
            let t = e.text().to_string();
            let t = t.trim();
            match t {
                "true" => Ok(Cond::Bool(true)),
                "false" => Ok(Cond::Bool(false)),
                _ if t.starts_with('"') && t.ends_with('"') && t.len() >= 2 && !t.contains('$') => {
                    Ok(Cond::Str(t[1..t.len() - 1].to_string()))
                }
                _ => Err(unsupported()),
            }
        }
        PAREN_EXPR if kids.len() == 1 => condition(cx, file, &kids[0], depth),
        PREFIX_EXPR if kids.len() == 1 && matches!(op.as_deref(), Some("not") | Some("!")) => {
            match condition(cx, file, &kids[0], depth)? {
                Cond::Bool(b) => Ok(Cond::Bool(!b)),
                Cond::Str(_) => Err(format!("`not` needs a `Bool`, and `{}` is a `String`", kids[0].text())),
            }
        }
        BIN_EXPR if kids.len() == 2 => {
            let a = condition(cx, file, &kids[0], depth)?;
            let b = condition(cx, file, &kids[1], depth)?;
            match (op.as_deref(), a, b) {
                (Some("and"), Cond::Bool(x), Cond::Bool(y)) => Ok(Cond::Bool(x && y)),
                (Some("or"), Cond::Bool(x), Cond::Bool(y)) => Ok(Cond::Bool(x || y)),
                (Some("=="), x, y) => Ok(Cond::Bool(x == y)),
                (Some("!="), x, y) => Ok(Cond::Bool(x != y)),
                _ => Err(unsupported()),
            }
        }
        CALL_EXPR => {
            let callee: String = kids.first().map(|c| c.text().to_string()).unwrap_or_default();
            let callee: String = callee.chars().filter(|c| !c.is_whitespace()).collect();
            let args: Vec<SyntaxNode> = e
                .children()
                .find(|n| n.kind() == ARG_LIST)
                .map(|l| l.children().filter(|n| n.kind() == ARG).filter_map(|a| a.children().last()).collect())
                .unwrap_or_default();
            match (callee.as_str(), args.as_slice()) {
                ("Feature.enabled", [name]) => match condition(cx, file, name, depth)? {
                    Cond::Str(n) => crate::facts::declared_feature_in(file, &n).map(Cond::Bool),
                    Cond::Bool(_) => Err("`Feature.enabled` takes the feature's name".into()),
                },
                ("Target.os", []) => Ok(Cond::Str(crate::facts::os())),
                ("Target.arch", []) => Ok(Cond::Str(crate::facts::arch())),
                _ => Err(unsupported()),
            }
        }
        PATH_EXPR => {
            let name = e.text().to_string();
            let name = name.trim();
            let found = cx.item(file, name, e.text_range());
            let Some(crate::collect::Item::Const(f)) = found else { return Err(unsupported()) };
            let Source::Const { file: cfile, node } = cx.sources[f.0 as usize].clone() else {
                return Err(unsupported());
            };
            let Some(init) =
                node.children().filter(|n| !crate::collect::is_type_node(n.kind()) && n.kind() != NAME).last()
            else {
                return Err(unsupported());
            };
            condition(cx, cfile, &init, depth + 1)
                .map_err(|m| format!("the constant `{name}` cannot be computed while wiring: {m}"))
        }
        _ => Err(unsupported()),
    }
}

/// Whether the `when` of a `@Component` holds; an error is reported once,
/// and the component left out.
fn holds(cx: &mut Cx, u: &crate::AnnotationUse, excluded: &mut Vec<(AdtId, String)>, adt: AdtId) -> bool {
    let Some(f) = u.args.get(2) else { return true };
    let Source::Default { file, expr } = cx.sources[f.0 as usize].clone() else { return true };
    match condition(cx, file, &expr, 0) {
        Ok(Cond::Bool(true)) => true,
        Ok(Cond::Bool(false)) => {
            excluded.push((adt, expr.text().to_string().trim().to_string()));
            false
        }
        Ok(Cond::Str(_)) => {
            cx.error(file, expr.text_range(), "a `when` condition is a `Bool`".to_string(), None);
            false
        }
        Err(message) => {
            if !cx.diags.iter().any(|d| d.file == file && d.range == expr.text_range()) {
                cx.error(file, expr.text_range(), message, None);
            }
            false
        }
    }
}

fn bindings(cx: &mut Cx, current: Option<&str>) -> Graph {
    let mut components = Vec::new();
    let mut excluded = Vec::new();
    let mut settings: Vec<String> = Vec::new();
    for a in 0..cx.hir.adts.len() {
        let id = AdtId(a as u32);
        let primary = cx.hir.has_builtin(Annotated::Adt(id), "Primary");
        let order = cx.hir.builtin_on(Annotated::Adt(id), "Order").and_then(|u| arg_int(cx, u, 0)).unwrap_or(0);
        if let Some(u) = cx.hir.builtin_on(Annotated::Adt(id), "Component") {
            let scope = match u.args.first().map(|f| &cx.sources[f.0 as usize]) {
                Some(Source::Default { expr, .. }) => {
                    let t = expr.text().to_string();
                    if t.ends_with("Each") {
                        Kind::Each
                    } else if t.ends_with("Request") {
                        Kind::Request
                    } else if t.ends_with("Fiber") {
                        Kind::Fiber
                    } else {
                        Kind::Shared
                    }
                }
                _ => Kind::Shared,
            };
            if !in_profile(&arg_str(cx, u, 1).unwrap_or_default(), current) {
                continue;
            }
            let u = u.clone();
            if !holds(cx, &u, &mut excluded, id) {
                continue;
            }
            let setting = arg_str(cx, &u, 3).filter(|k| !k.is_empty()).map(|k| {
                settings.push(k);
                settings.len() - 1
            });
            components.push(Comp { adt: id, scope, primary, order, setting });
        } else if cx.hir.has_builtin(Annotated::Adt(id), "Controller") {
            // A controller is a shared component (24.5), so `wire` builds
            // it with what it needs, ready for `Server.serve`.
            components.push(Comp { adt: id, scope: Kind::Shared, primary, order, setting: None });
        }
    }
    components.sort_by_key(|c| c.order);
    let mut providers = Vec::new();
    for f in 0..cx.hir.funcs.len() {
        let id = FuncId(f as u32);
        if let Some(u) = cx.hir.builtin_on(Annotated::Func(id), "Provides") {
            if !in_profile(&arg_str(cx, u, 0).unwrap_or_default(), current) {
                continue;
            }
            let ret = cx.hir.funcs[f].ret;
            match cx.hir.result_of(ret) {
                Some((ok, _)) => providers.push((id, ok, true)),
                None => providers.push((id, ret, false)),
            }
        }
    }
    Graph { components, providers, excluded, settings }
}

struct Plan<'a> {
    cx: &'a mut Cx,
    graph: &'a Graph,
    file: usize,
    lines: Vec<String>,
    made: HashMap<Ty, String>,
    making: Vec<String>,
    fallible: bool,
    /// The number of values named so far.
    named: usize,
    /// What closes each value built, as lambdas, in creation order.
    closers: Vec<String>,
    /// How long the component being built lives, innermost last: what it
    /// may hold directly.
    scopes: Vec<Kind>,
    /// The lines of the code around the lambda being written, outermost
    /// first: the wiring function's own lines are `outer[0]`.
    outer: Vec<Vec<String>>,
    /// For each component of scope `Request` or `Fiber`, the value giving
    /// the current scope's instance.
    getters: HashMap<AdtId, String>,
    /// Components a `Lazy<T>` reaches back to while they are built, with
    /// the variable that holds each once built.
    forward: HashMap<String, String>,
    /// How many components were being built when each `Lazy<T>` being
    /// written started, innermost last.
    lazy_marks: Vec<usize>,
    /// Variables declared before everything else.
    decls: Vec<String>,
    /// The components under `whenConfig` being built inside the test of
    /// their setting.
    conditional: Vec<AdtId>,
}

impl Plan<'_> {
    fn new<'a>(cx: &'a mut Cx, graph: &'a Graph, file: usize, made: HashMap<Ty, String>) -> Plan<'a> {
        Plan {
            cx,
            graph,
            file,
            lines: Vec::new(),
            made,
            making: Vec::new(),
            fallible: false,
            named: 0,
            closers: Vec::new(),
            scopes: vec![Kind::Shared],
            outer: Vec::new(),
            getters: HashMap::new(),
            forward: HashMap::new(),
            lazy_marks: Vec::new(),
            decls: Vec::new(),
            conditional: Vec::new(),
        }
    }

    /// Run `f` with the wiring function's own lines, as for a component
    /// built once for the graph, from inside a lambda.
    fn at_top<R>(&mut self, f: impl FnOnce(&mut Self) -> R) -> R {
        if self.outer.is_empty() {
            return f(self);
        }
        let mut outer = std::mem::take(&mut self.outer);
        let here = std::mem::replace(&mut self.lines, std::mem::take(&mut outer[0]));
        let scopes = std::mem::replace(&mut self.scopes, vec![Kind::Shared]);
        let r = f(self);
        outer[0] = std::mem::replace(&mut self.lines, here);
        self.outer = outer;
        self.scopes = scopes;
        r
    }

    /// A lambda whose body `f` writes, for a component living as `scope`.
    fn lambda(&mut self, scope: Kind, f: impl FnOnce(&mut Self) -> Result<String, String>) -> Result<String, String> {
        self.outer.push(std::mem::take(&mut self.lines));
        self.scopes.push(scope);
        let r = f(self);
        self.scopes.pop();
        let body = std::mem::replace(&mut self.lines, self.outer.pop().unwrap_or_default());
        let v = r?;
        let body: Vec<String> = body.iter().map(|l| format!("    {l}")).collect();
        Ok(if body.is_empty() { format!("{{ {v} }}") } else { format!("{{\n{}\n        {v}\n    }}", body.join("\n")) })
    }

    /// The lambda that closes an instance of `adt` when its scope ends:
    /// its `@Destroy` methods, then `close()` when it is `Closeable`.
    fn destroyer(&self, adt: AdtId) -> String {
        let mut steps = Vec::new();
        for f in 0..self.cx.hir.funcs.len() {
            if matches!(self.cx.hir.funcs[f].kind, FuncKind::Method { adt: a, .. } if a == adt)
                && self.cx.hir.has_builtin(Annotated::Func(FuncId(f as u32)), "Destroy")
            {
                let name = &self.cx.hir.funcs[f].name;
                steps.push(format!("x.{}()", name.rsplit('.').next().unwrap_or(name)));
            }
        }
        let closeable = self.cx.hir.adts[adt.0 as usize]
            .impls
            .iter()
            .any(|i| self.cx.hir.traits[i.trait_ref.trait_.0 as usize].name == "Closeable");
        if closeable {
            steps.push("(x as any Closeable).close()".into());
        }
        if steps.is_empty() {
            "{ x -> }".into()
        } else {
            format!("{{ x ->\n        {}\n    }}", steps.join("\n        "))
        }
    }

    /// The value giving the current request's or fiber's instance of the
    /// component `adt` of scope `scope`, made once per graph.
    fn getter(&mut self, adt: AdtId, scope: Kind) -> Result<String, String> {
        if let Some(g) = self.getters.get(&adt) {
            return Ok(g.clone());
        }
        self.at_top(|p| {
            let def_name = p.cx.hir.adts[adt.0 as usize].name.clone();
            let pkg = p.cx.pkgs.pkg_of(p.cx.hir.funcs[p.cx.hir.adts[adt.0 as usize].ctor.0 as usize].span.file);
            let name = p.qualify(pkg, &def_name)?;
            let body = p.lambda(scope, |p| p.construct(adt, true))?;
            let destroy = p.destroyer(adt);
            let slot = p.fresh();
            p.lines
                .push(format!("    let {slot} = ScopedSlot<{name}>({def_name:?}, Scope.{}, {destroy})", scope.name()));
            let g = p.fresh();
            p.lines.push(format!("    let {g}: shared () -> {name} = {{ scoped({slot}, {body}) }}"));
            p.getters.insert(adt, g.clone());
            Ok(g)
        })
    }

    /// The scope of the components that provide `want`, when one does.
    fn kind_of(&self, want: Ty) -> Option<(AdtId, Kind)> {
        let (comps, provs) = self.candidates(want);
        if !provs.is_empty() {
            return None;
        }
        let primary: Vec<_> = comps.iter().filter(|c| c.primary).collect();
        let c = if comps.len() == 1 {
            comps.first()
        } else if primary.len() == 1 {
            Some(primary[0])
        } else {
            None
        };
        c.map(|c| (c.adt, c.scope))
    }

    /// `Provider<T>`: a value whose `get()` gives the current `T`.
    fn resolve_provider(&mut self, want: Ty, inner: Ty) -> Result<String, String> {
        let shown = self.show(inner);
        match self.kind_of(inner) {
            Some((adt, scope @ (Kind::Request | Kind::Fiber))) => {
                let g = self.getter(adt, scope)?;
                Ok(format!("Provider<{shown}>({g})"))
            }
            Some((adt, Kind::Each)) => {
                let own = self.cx.hir.app(adt, vec![]);
                let ctx = *self.scopes.last().unwrap_or(&Kind::Shared);
                let body = self.lambda(ctx, |p| if own == inner { p.construct(adt, true) } else { p.resolve(own) })?;
                Ok(format!("Provider<{shown}>({body})"))
            }
            _ => {
                let v = self.at_top(|p| p.resolve(inner))?;
                let _ = want;
                Ok(format!("Provider<{shown}> {{ {v} }}"))
            }
        }
    }

    fn show(&self, ty: Ty) -> String {
        self.cx.hir.show(ty)
    }

    /// How the generated code names a declaration of package `pkg`.
    fn qualify(&mut self, pkg: usize, name: &str) -> Result<String, String> {
        if pkg == self.cx.pkgs.pkg_of(self.file) || pkg == self.cx.pkgs.prelude {
            return Ok(name.to_string());
        }
        let alias = self.cx.pkgs.imports[self.file]
            .iter()
            .find(|i| i.kind == crate::packages::ImportKind::Package && i.pkg == pkg)
            .map(|i| i.bind.clone());
        match alias {
            Some(a) => {
                self.cx.pkgs.alias(self.file, &a);
                Ok(format!("{a}.{name}"))
            }
            None => Err(format!("`{name}` is in a package this file does not import; import it to wire it here")),
        }
    }

    /// A new name for a value of the generated code.
    fn fresh(&mut self) -> String {
        self.named += 1;
        format!("v{}", self.named)
    }

    /// `Lazy<T>`: a `Lazy` whose first `get()` builds `T` and what it needs
    /// that is not built already, sharing what is.
    fn resolve_lazy(&mut self, inner: Ty) -> Result<String, String> {
        if let Some(v) = self.made.get(&inner) {
            return Ok(format!("Lazy {{ {v} }}"));
        }
        let (outer_lines, outer_made, outer_fallible) =
            (std::mem::take(&mut self.lines), self.made.clone(), std::mem::replace(&mut self.fallible, false));
        self.lazy_marks.push(self.making.len());
        let built = self.resolve(inner);
        self.lazy_marks.pop();
        let (lines, fallible) = (std::mem::replace(&mut self.lines, outer_lines), self.fallible);
        self.made = outer_made;
        self.fallible = outer_fallible;
        let v = built?;
        if fallible {
            return Err(format!(
                "`Lazy<{}>` needs a provider that can fail, and a lazy value cannot fail yet{}",
                self.show(inner),
                self.chain()
            ));
        }
        let body: Vec<String> = lines.iter().map(|l| format!("    {l}")).collect();
        Ok(format!("Lazy {{\n{}\n        {v}\n    }}", body.join("\n")))
    }

    fn chain(&self) -> String {
        if self.making.is_empty() { String::new() } else { format!(", needed by {}", self.making.join(" → ")) }
    }

    /// The candidates for `want`: components of that type or implementing
    /// that trait, and providers of it.
    fn candidates(&self, want: Ty) -> (Vec<Comp>, Vec<(FuncId, Ty, bool)>) {
        let trait_ = self.cx.hir.dyn_of(want);
        let comps = self
            .graph
            .components
            .iter()
            .copied()
            .filter(|c| match trait_ {
                Some(t) => self.cx.hir.adts[c.adt.0 as usize].impls.iter().any(|i| i.trait_ref == *t),
                None => self.cx.hir.adt_of(want).is_some_and(|(b, args)| b == c.adt && args.is_empty()),
            })
            .collect();
        let provs = self.graph.providers.iter().copied().filter(|(_, t, _)| *t == want).collect();
        (comps, provs)
    }

    fn bound(&self, want: Ty) -> bool {
        let inner = self.cx.hir.inner(want).filter(|_| matches!(want, Ty::Nullable(_))).unwrap_or(want);
        if let Some((list, [elem])) = self.cx.hir.adt_of(inner)
            && Some(list) == self.cx.hir.list
            && self.cx.hir.dyn_of(*elem).is_some()
        {
            return true;
        }
        if let Some((map, [key, elem])) = self.cx.hir.adt_of(inner)
            && Some(map) == self.cx.hir.map
            && *key == Ty::Str
            && self.cx.hir.dyn_of(*elem).is_some()
        {
            return true;
        }
        if let Some((lazy, [elem])) = self.cx.hir.adt_of(inner)
            && Some(lazy) == self.cx.hir.lazy
        {
            return self.bound(*elem);
        }
        let (c, p) = self.candidates(inner);
        !c.is_empty() || !p.is_empty() || self.is_config(inner) || self.live_config(inner).is_some()
    }

    /// A component in a `List<any T>` or a `Map<String, any T>` cannot be
    /// under `whenConfig` yet.
    fn unconditional(&self, c: Comp) -> Result<(), String> {
        let Some(k) = c.setting else { return Ok(()) };
        Err(format!(
            "`{}` exists only when the setting `{}` is `true`, and a list or a map of components cannot hold such a one yet{}",
            self.cx.hir.adts[c.adt.0 as usize].name,
            self.graph.settings[k],
            self.chain()
        ))
    }

    /// The component that gives `want`, when it is under `whenConfig`.
    fn when_setting(&self, want: Ty) -> Option<Comp> {
        if self.made.contains_key(&want) {
            return None;
        }
        let (comps, provs) = self.candidates(want);
        if !provs.is_empty() {
            return None;
        }
        let primary: Vec<Comp> = comps.iter().copied().filter(|c| c.primary).collect();
        let chosen = if comps.len() == 1 {
            comps.first().copied()
        } else {
            primary.first().copied().filter(|_| primary.len() == 1)
        };
        chosen.filter(|c| c.setting.is_some())
    }

    /// `T?` for a component under `whenConfig`: the component when its
    /// setting is `true` as the program is wired, else null. What it needs
    /// is built either way, so that it is shared with the rest of the graph.
    fn resolve_conditional(&mut self, want: Ty, inner: Ty, comp: Comp) -> Result<String, String> {
        if let Some(v) = self.made.get(&want) {
            return Ok(v.clone());
        }
        let def = self.cx.hir.adts[comp.adt.0 as usize].clone();
        let key = self.graph.settings[comp.setting.unwrap_or(0)].clone();
        if comp.scope != Kind::Shared || !self.outer.is_empty() {
            return Err(format!(
                "`{}` is under `whenConfig` and has scope `{}`: only a component built once for the graph can depend on a setting yet{}",
                def.name,
                comp.scope.name(),
                self.chain()
            ));
        }
        let Some(config) = crate::web::alias(self.cx, self.file, "config") else {
            return Err(format!(
                "import `config`, whose `enabled` reads the setting `{key}` of `{}`{}",
                def.name,
                self.chain()
            ));
        };
        self.making.push(def.name.clone());
        let needs = self.args(def.ctor);
        self.making.pop();
        needs?;
        let name = self.fresh();
        let shown = self.show(want);
        let outer_lines = std::mem::take(&mut self.lines);
        let outer_made = self.made.clone();
        let mark = self.closers.len();
        self.conditional.push(comp.adt);
        let built = self.resolve(inner);
        self.conditional.pop();
        let lines = std::mem::replace(&mut self.lines, outer_lines);
        self.made = outer_made;
        let v = built?;
        // What closes it reads the variable that is null when it is absent.
        for c in self.closers.split_off(mark) {
            let own = format!("{{ {v}.");
            if !c.starts_with(&own) {
                return Err(format!(
                    "`{}` is under `whenConfig` and is `Closeable`, which is not supported yet: give it a `@Destroy` method{}",
                    def.name,
                    self.chain()
                ));
            }
            self.closers.push(c.replacen(&own, &format!("{{ {name}?."), 1));
        }
        self.lines.push(format!("    var {name}: {shown} = null"));
        self.lines.push(format!("    if {config}.enabled({key:?})? {{"));
        self.lines.extend(lines.iter().map(|l| format!("    {l}")));
        self.lines.push(format!("        {name} = {v}"));
        self.lines.push("    }".to_string());
        self.fallible = true;
        self.made.insert(want, name.clone());
        Ok(name)
    }

    /// Whether `ty` is a configuration type (`@Derive(Config)`, 24.3):
    /// with no binding of its own, `config.load` provides it.
    fn is_config(&self, ty: Ty) -> bool {
        self.cx.hir.adt_of(ty).is_some_and(|(adt, args)| {
            args.is_empty() && self.cx.hir.derive_formats.iter().any(|(a, n)| *a == adt && n == "Config")
        })
    }

    /// The configuration type `T` of a `config.Live<T>`, which
    /// `config.watch` provides.
    fn live_config(&self, ty: Ty) -> Option<Ty> {
        let (adt, [inner]) = self.cx.hir.adt_of(ty)? else { return None };
        let def = &self.cx.hir.adts[adt.0 as usize];
        let pkg = self.cx.pkgs.pkg_of(self.cx.hir.funcs[def.ctor.0 as usize].span.file);
        let name = &self.cx.pkgs.names[pkg];
        let live = def.name.rsplit('.').next() == Some("Live") && (name == "config" || name == "std.config");
        (live && self.is_config(*inner)).then_some(*inner)
    }

    /// `config.load<T>()?` or `config.watch<T>()?`, for a configuration
    /// type nothing else provides: the wiring fails with its problems.
    fn resolve_config(&mut self, want: Ty, of: Ty, call: &str) -> Result<String, String> {
        let shown = self.show(of);
        let Some(config) = crate::web::alias(self.cx, self.file, "config") else {
            return Err(format!("import `config`, whose `{call}` gives `{}`{}", self.show(want), self.chain()));
        };
        // A configuration type of another package (`sql.DataSourceConfig`)
        // is written under the name this file imports the package by.
        let shown = match self.cx.hir.adt_of(of) {
            Some((adt, _)) => {
                let def = &self.cx.hir.adts[adt.0 as usize];
                let pkg = self.cx.pkgs.pkg_of(self.cx.hir.funcs[def.ctor.0 as usize].span.file);
                let name = def.name.rsplit('.').next().unwrap_or(&def.name).to_string();
                self.qualify(pkg, &name).map_err(|e| format!("{e}{}", self.chain()))?
            }
            None => shown,
        };
        self.fallible = true;
        Ok(self.bind(want, format!("{config}.{call}<{shown}>()?"), false))
    }

    /// An expression of the generated code giving a `want`.
    fn resolve(&mut self, want: Ty) -> Result<String, String> {
        if let Ty::Nullable(_) = want {
            let inner = self.cx.hir.inner(want).unwrap_or(want);
            if let Some(comp) = self.when_setting(inner) {
                return self.resolve_conditional(want, inner, comp);
            }
            return if self.bound(inner) { self.resolve(inner) } else { Ok("null".into()) };
        }
        if let Some(v) = self.made.get(&want) {
            return Ok(v.clone());
        }
        if let Some((lazy, [inner])) = self.cx.hir.adt_of(want)
            && Some(lazy) == self.cx.hir.lazy
        {
            let inner = *inner;
            return self.resolve_lazy(inner);
        }
        if let Some((provider, [inner])) = self.cx.hir.adt_of(want)
            && Some(provider) == self.cx.hir.provider
        {
            let inner = *inner;
            return self.resolve_provider(want, inner);
        }
        // Inside a lambda building a request's or fiber's instance, what
        // is built once for the graph is built with the graph.
        if !self.outer.is_empty() && self.kind_of(want).is_none_or(|(_, k)| k == Kind::Shared) {
            return self.at_top(|p| p.resolve(want));
        }
        // `List<any T>`: every component implementing `T`, by `@Order`.
        if let Some((list, args)) = self.cx.hir.adt_of(want)
            && Some(list) == self.cx.hir.list
            && let [elem] = args
            && self.cx.hir.dyn_of(*elem).is_some()
        {
            let (comps, _) = self.candidates(*elem);
            let mut items = Vec::new();
            for c in comps {
                self.unconditional(c)?;
                let own = self.cx.hir.app(c.adt, vec![]);
                items.push(self.resolve(own)?);
            }
            let shown = self.show(want);
            return Ok(self.bind_typed(want, format!("[{}]", items.join(", ")), Some(shown)));
        }
        // `Map<String, any T>`: every component implementing `T`, under its
        // `@Named` name or else its type's name.
        if let Some((map, [key, elem])) = self.cx.hir.adt_of(want)
            && Some(map) == self.cx.hir.map
            && *key == Ty::Str
            && self.cx.hir.dyn_of(*elem).is_some()
        {
            let elem = *elem;
            let (comps, _) = self.candidates(elem);
            let mut items = Vec::new();
            for c in comps {
                self.unconditional(c)?;
                let own = self.cx.hir.app(c.adt, vec![]);
                let v = self.resolve(own)?;
                let name = named(self.cx, Annotated::Adt(c.adt))
                    .unwrap_or_else(|| self.cx.hir.adts[c.adt.0 as usize].name.clone());
                items.push(format!("{name:?}: {v}"));
            }
            let shown = self.show(want);
            let literal = if items.is_empty() { "[:]".to_string() } else { format!("[{}]", items.join(", ")) };
            return Ok(self.bind_typed(want, literal, Some(shown)));
        }
        let (mut comps, provs) = self.candidates(want);
        let shown = self.show(want);
        // A configuration type nothing provides is loaded, and a `Live` of
        // one is watched (24.3, Injection).
        if comps.is_empty() && provs.is_empty() {
            if self.is_config(want) {
                return self.resolve_config(want, want, "load");
            }
            if let Some(inner) = self.live_config(want) {
                return self.resolve_config(want, inner, "watch");
            }
        }
        if comps.len() + provs.len() > 1 {
            let primary: Vec<_> = comps.iter().copied().filter(|c| c.primary).collect();
            if primary.len() == 1 && provs.is_empty() {
                comps = primary;
            } else {
                let mut names: Vec<String> =
                    comps.iter().map(|c| format!("`{}`", self.cx.hir.adts[c.adt.0 as usize].name)).collect();
                names.extend(provs.iter().map(|(f, _, _)| format!("`{}()`", self.cx.hir.funcs[f.0 as usize].name)));
                return Err(format!(
                    "{} provide `{shown}`{}; mark one `@Primary`, or give each its own one-field `value` type",
                    names.join(" and "),
                    self.chain()
                ));
            }
        }
        if let Some(&(f, _, fallible)) = provs.first() {
            let def = self.cx.hir.funcs[f.0 as usize].clone();
            if self.making.contains(&def.name) {
                return Err(format!("`{}` needs itself: {} → {}", def.name, self.making.join(" → "), def.name));
            }
            self.making.push(format!("{}()", def.name));
            let args = self.args(f)?;
            self.making.pop();
            let pkg = self.cx.pkgs.pkg_of(def.span.file);
            let name = self.qualify(pkg, &def.name)?;
            self.fallible |= fallible;
            let call = format!("{name}({args}){}", if fallible { "?" } else { "" });
            return Ok(self.bind(want, call, false));
        }
        let Some(&Comp { adt, scope, .. }) = comps.first() else {
            let trait_ = self.cx.hir.dyn_of(want).map(|t| t.trait_);
            let left_out = self.graph.excluded.iter().find(|(a, _)| match trait_ {
                Some(t) => self.cx.hir.adts[a.0 as usize].impls.iter().any(|i| i.trait_ref.trait_ == t),
                None => self.cx.hir.adt_of(want).is_some_and(|(b, _)| b == *a),
            });
            if let Some((a, cond)) = left_out {
                return Err(format!(
                    "`{}` exists only when `{cond}`, which is false in this build{}; take it as `{shown}?` to accept its absence",
                    self.cx.hir.adts[a.0 as usize].name,
                    self.chain()
                ));
            }
            return Err(format!(
                "nothing provides `{shown}`{}; mark a type `@Component` or a function `@Provides`",
                self.chain()
            ));
        };
        let def = self.cx.hir.adts[adt.0 as usize].clone();
        if let Some(k) = comps.first().and_then(|c| c.setting)
            && !self.conditional.contains(&adt)
        {
            return Err(format!(
                "`{}` exists only when the setting `{}` is `true`, which is known when the program runs{}; take it as `{shown}?` to accept its absence",
                def.name,
                self.graph.settings[k],
                self.chain()
            ));
        }
        if def.kind == AdtKind::Enum || !def.generics.is_empty() {
            return Err(format!(
                "`{}` cannot be a component: it needs a constructor without type parameters",
                def.name
            ));
        }
        // What lives shorter is reached through `Provider<T>`.
        let ctx = *self.scopes.last().unwrap_or(&Kind::Shared);
        if !ctx.may_hold(scope) {
            let holder = self.making.last().cloned().unwrap_or_else(|| format!("wire<{shown}>()"));
            return Err(format!(
                "`{}` has scope `{}`, so `{holder}`, of scope `{}`, cannot hold it, since the instance would outlive its request or fiber; ask for `Provider<{shown}>`, whose `get()` gives the current one{}",
                def.name,
                scope.name(),
                ctx.name(),
                self.chain()
            ));
        }
        if let Some(i) = self.making.iter().position(|m| *m == def.name) {
            // A `Lazy<T>` reaching back to a component being built gets it
            // once it is built: the lazy value is read after wiring.
            if self.lazy_marks.last().is_some_and(|&mark| i < mark) && scope == Kind::Shared {
                let fwd = match self.forward.get(&def.name) {
                    Some(f) => f.clone(),
                    None => {
                        let f = format!("late{}", self.forward.len() + 1);
                        let pkg = self.cx.pkgs.pkg_of(self.cx.hir.funcs[def.ctor.0 as usize].span.file);
                        let name = self.qualify(pkg, &def.name)?;
                        self.decls.push(format!("    var {f}: {name}? = null"));
                        self.forward.insert(def.name.clone(), f.clone());
                        f
                    }
                };
                return Ok(format!("({fwd} ?? fail(\"`{}` is used before it is wired\"))", def.name));
            }
            return Err(format!(
                "`{}` needs itself: {} → {}; take one side as `Lazy<T>` to break the cycle",
                def.name,
                self.making.join(" → "),
                def.name
            ));
        }
        if matches!(scope, Kind::Request | Kind::Fiber) {
            let g = self.getter(adt, scope)?;
            return Ok(format!("{g}()"));
        }
        let own = self.cx.hir.app(adt, vec![]);
        // A trait is given the component of its own type, shared.
        if own != want {
            let v = self.resolve(own)?;
            return Ok(if scope == Kind::Each { v } else { self.bind(want, v, true) });
        }
        if scope == Kind::Shared && !self.outer.is_empty() {
            return self.at_top(|p| p.resolve(want));
        }
        let v = self.construct(adt, scope == Kind::Each)?;
        if scope == Kind::Each || self.made.contains_key(&want) {
            return Ok(v);
        }
        Ok(self.bind(want, v, false))
    }

    /// Build the component `adt`: its constructor called with what it
    /// needs, then its `@Init` methods. Gives an expression, or the
    /// variable holding it once its `@Init` methods ran. Unless `fresh`,
    /// the instance is the graph's one of its type.
    fn construct(&mut self, adt: AdtId, fresh: bool) -> Result<String, String> {
        let def = self.cx.hir.adts[adt.0 as usize].clone();
        self.making.push(def.name.clone());
        let ctor = self.cx.hir.funcs[def.ctor.0 as usize].clone();
        let args = self.args(def.ctor);
        self.making.pop();
        let args = args?;
        let pkg = self.cx.pkgs.pkg_of(ctor.span.file);
        let name = self.qualify(pkg, &def.name)?;
        let call = format!("{name}({args})");
        // `@Init` methods run once it is built, in dependency order; one
        // returning a `Result` makes the wiring fallible, or, inside the
        // lambda building a request's or fiber's instance, fails there.
        let inits: Vec<(String, bool)> = (0..self.cx.hir.funcs.len())
            .filter(|&f| {
                matches!(self.cx.hir.funcs[f].kind, FuncKind::Method { adt: a, .. } if a == adt)
                    && self.cx.hir.has_builtin(Annotated::Func(FuncId(f as u32)), "Init")
            })
            .map(|f| {
                let name = &self.cx.hir.funcs[f].name;
                let method = name.rsplit('.').next().unwrap_or(name).to_string();
                (method, self.cx.hir.result_of(self.cx.hir.funcs[f].ret).is_some())
            })
            .collect();
        let late = self.forward.get(&def.name).cloned();
        if inits.is_empty() && late.is_none() {
            return Ok(call);
        }
        let v = self.fresh();
        self.lines.push(format!("    let {v} = {call}"));
        let own = self.cx.hir.app(adt, vec![]);
        if self.outer.is_empty() {
            self.closable(own, &v);
        }
        if let Some(f) = late {
            self.lines.push(format!("    {f} = {v}"));
        }
        for (method, fallible) in inits {
            if fallible && !self.outer.is_empty() {
                self.lines.push(format!("    {v}.{method}().orFail(\"`{}.{method}` failed\")", def.name));
            } else {
                self.fallible |= fallible;
                self.lines.push(format!("    {v}.{method}(){}", if fallible { "?" } else { "" }));
            }
        }
        if !fresh && self.outer.is_empty() {
            self.made.insert(own, v.clone());
        }
        Ok(v)
    }

    /// The component named `name` (`@Named`) for `want`.
    fn resolve_named(&mut self, want: Ty, name: &str) -> Result<String, String> {
        let inner = self.cx.hir.inner(want).filter(|_| matches!(want, Ty::Nullable(_))).unwrap_or(want);
        let (comps, _) = self.candidates(inner);
        let found = comps.into_iter().find(|c| {
            named(self.cx, Annotated::Adt(c.adt)).as_deref() == Some(name)
                || self.cx.hir.adts[c.adt.0 as usize].name == name
        });
        match found {
            Some(c) => {
                let own = self.cx.hir.app(c.adt, vec![]);
                self.resolve(own)
            }
            None if matches!(want, Ty::Nullable(_)) => Ok("null".into()),
            None => Err(format!("no component named \"{name}\" provides `{}`{}", self.show(inner), self.chain())),
        }
    }

    /// The arguments for the parameters of `func`: each bound one, by name;
    /// a parameter with a default and no binding keeps its default.
    fn args(&mut self, func: FuncId) -> Result<String, String> {
        let params = self.cx.hir.funcs[func.0 as usize].params.clone();
        let mut out = Vec::new();
        for (i, p) in params.iter().enumerate() {
            if p.name.starts_with(crate::web::CHECKS) {
                let v = self.checks(p.ty)?;
                out.push(format!("{} = {v}", p.name));
                continue;
            }
            // A header parameter's annotations are on its field.
            let field = match self.cx.hir.funcs[func.0 as usize].kind {
                FuncKind::Ctor { adt } => self.cx.hir.adts[adt.0 as usize]
                    .fields
                    .iter()
                    .position(|f| f.name == p.name)
                    .map(|k| Annotated::Field(adt, k)),
                _ => None,
            };
            let name = named(self.cx, Annotated::Param(func, i)).or_else(|| field.and_then(|f| named(self.cx, f)));
            if let Some(name) = name {
                let v = self.resolve_named(p.ty, &name)?;
                out.push(format!("{} = {v}", p.name));
                continue;
            }
            if p.default.is_some() && !self.bound(p.ty) {
                continue;
            }
            let v = self.resolve(p.ty)?;
            out.push(format!("{} = {v}", p.name));
        }
        Ok(out.join(", "))
    }

    /// The checks a controller runs on bodies (24.1), of type
    /// `List<shared (T) -> List<Violation>>`: one for each component that
    /// is a `Check<T>`, by `@Order`.
    fn checks(&mut self, want: Ty) -> Result<String, String> {
        let of = match self.cx.hir.adt_of(want) {
            Some((_, [each])) => self.cx.hir.fn_of(*each).and_then(|(params, _)| params.first().copied()),
            _ => None,
        };
        let Some(of) = of else { return Ok("[]".into()) };
        let Some(errors) = crate::signatures::validation_call(self.cx, self.file, "ValidationErrors") else {
            return Ok("[]".into());
        };
        let comps: Vec<Comp> =
            self.graph.components.iter().copied().filter(|c| crate::web::checks_a(self.cx, c.adt, of)).collect();
        let mut items = Vec::new();
        for c in comps {
            let own = self.cx.hir.app(c.adt, vec![]);
            if !self.cx.hir.shareable(own) {
                return Err(format!(
                    "`{}` checks the bodies `{}` reads, on the fiber of each request: make it a `shared class`",
                    self.cx.hir.adts[c.adt.0 as usize].name,
                    self.making.last().cloned().unwrap_or_default()
                ));
            }
            let v = match c.scope {
                Kind::Request | Kind::Fiber => format!("{}()", self.getter(c.adt, c.scope)?),
                Kind::Shared | Kind::Each => {
                    let made = self.resolve(own)?;
                    let v = self.fresh();
                    self.lines.push(format!("    let {v} = {made}"));
                    v
                }
            };
            items.push(format!(
                "{{ x ->\n        var e = {errors}()\n        {v}.check(x, &e)\n        e.violations\n    }}"
            ));
        }
        Ok(format!("[{}]", items.join(", ")))
    }

    fn bind(&mut self, ty: Ty, expr: String, alias: bool) -> String {
        if alias {
            self.made.insert(ty, expr.clone());
            return expr;
        }
        self.bind_typed(ty, expr, None)
    }

    fn bind_typed(&mut self, ty: Ty, expr: String, shown: Option<String>) -> String {
        let v = self.fresh();
        match shown {
            Some(t) => self.lines.push(format!("    let {v}: {t} = {expr}")),
            None => self.lines.push(format!("    let {v} = {expr}")),
        }
        self.made.insert(ty, v.clone());
        self.closable(ty, &v);
        v
    }

    /// Record how `v`, of type `ty`, is closed: its `@Destroy` methods,
    /// then `close()` when it is `Closeable`.
    fn closable(&mut self, ty: Ty, v: &str) {
        let Some((adt, _)) = self.cx.hir.adt_of(ty) else { return };
        for f in 0..self.cx.hir.funcs.len() {
            if matches!(self.cx.hir.funcs[f].kind, FuncKind::Method { adt: a, .. } if a == adt)
                && self.cx.hir.has_builtin(Annotated::Func(FuncId(f as u32)), "Destroy")
            {
                let name = &self.cx.hir.funcs[f].name;
                let method = name.rsplit('.').next().unwrap_or(name).to_string();
                self.closers.push(format!("{{ {v}.{method}() }}"));
            }
        }
        let closeable = self.cx.hir.adts[adt.0 as usize]
            .impls
            .iter()
            .any(|i| self.cx.hir.traits[i.trait_ref.trait_.0 as usize].name == "Closeable");
        if closeable {
            self.closers.push(format!("{{ ({v} as any Closeable).close() }}"));
        }
    }
}

/// `generate`, the function taking the replacements `seeds`, in order.
fn generate_with(
    cx: &mut Cx,
    graph: &Graph,
    file: usize,
    ty: Ty,
    range: TextRange,
    seeds: &[Ty],
    closing: bool,
) -> Option<FuncId> {
    let shown = cx.hir.show(ty);
    let n = cx.wires.len();
    let mut made = HashMap::new();
    let mut params = Vec::new();
    for (i, &seed) in seeds.iter().enumerate() {
        let v = format!("with{i}");
        params.push(format!("{v}: {}", cx.hir.show(seed)));
        made.insert(seed, v.clone());
        if let Some((adt, args)) = cx.hir.adt_of(seed)
            && args.is_empty()
        {
            let impls: Vec<crate::TraitRef> =
                cx.hir.adts[adt.0 as usize].impls.iter().map(|i| i.trait_ref.clone()).collect();
            for tr in impls {
                let t = cx.hir.dyn_(tr);
                made.insert(t, v.clone());
            }
        }
    }
    let mut plan = Plan::new(cx, graph, file, made);
    let root = match plan.resolve(ty) {
        Ok(v) => v,
        Err(message) => {
            cx.error(file, range, format!("`wire<{shown}>()` cannot build it: {message}"), None);
            return None;
        }
    };
    let mut all = std::mem::take(&mut plan.decls);
    all.append(&mut plan.lines);
    let (lines, fallible) = (all.join("\n"), plan.fallible);
    // `wireClosing`: the value with what closes the graph, in creation
    // order; `Wired.close` runs them backwards.
    let (shown_ret, root) = if closing {
        (format!("Wired<{shown}>"), format!("Wired({root}, [{}])", plan.closers.join(", ")))
    } else {
        (shown.clone(), root)
    };
    let (ret, tail) =
        if fallible { (format!("Result<{shown_ret}>"), format!("Ok({root})")) } else { (shown_ret.clone(), root) };
    let text = format!("fun __wire{n}({}): {ret} {{\n{lines}\n    return {tail}\n}}\n", params.join(", "));
    let parse = dovy_syntax::parse(&text);
    if !parse.errors().is_empty() {
        cx.not_yet(file, range, &format!("wiring `{shown}`, whose generated code is\n{text}"));
        return None;
    }
    let node = parse.tree().decls().find(|d| d.kind() == FUN_DECL)?;
    let f = crate::collect::fun_signature(cx, file, &node, format!("wire<{shown}>"), FuncKind::Free, None, false)?;
    cx.sources[f.0 as usize] = Source::Generated { file, node: node.clone(), at: range };
    cx.hir.funcs[f.0 as usize].span.range = range;
    if let Some((adt, _)) = cx.hir.adt_of(ty) {
        cx.hir.generated.push((adt, text));
    }
    Some(f)
}
