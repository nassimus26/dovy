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

/// Choose the injection profile from the command line (chapter 24.4).
pub fn set_profile(profile: Option<String>) {
    *PROFILE.lock().unwrap_or_else(|e| e.into_inner()) = profile;
}

/// The profile of the project's manifest, used when the command line
/// chooses none.
pub fn set_default_profile(profile: Option<String>) {
    *DEFAULT_PROFILE.lock().unwrap_or_else(|e| e.into_inner()) = profile;
}

/// The profile builds are for, if any.
pub fn profile() -> Option<String> {
    let chosen = PROFILE.lock().unwrap_or_else(|e| e.into_inner()).clone();
    chosen.or_else(|| DEFAULT_PROFILE.lock().unwrap_or_else(|e| e.into_inner()).clone())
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

/// A `@Component` type.
#[derive(Clone, Copy)]
struct Comp {
    adt: AdtId,
    /// Made for every dependent (`scope = Each`).
    each: bool,
    primary: bool,
    /// Its place in a `List<any T>` (`@Order`), then declaration order.
    order: i64,
}

/// The bindings of the program.
struct Graph {
    components: Vec<Comp>,
    /// `@Provides` functions: each with the type it provides and whether
    /// it returns a `Result`.
    providers: Vec<(FuncId, Ty, bool)>,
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
            let mut plan = Plan {
                cx,
                graph: g,
                file,
                lines: Vec::new(),
                made: HashMap::new(),
                making: Vec::new(),
                fallible: false,
                named: 0,
                closers: Vec::new(),
                pending: Vec::new(),
            };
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

fn bindings(cx: &Cx, current: Option<&str>) -> Graph {
    let mut components = Vec::new();
    for a in 0..cx.hir.adts.len() {
        let id = AdtId(a as u32);
        let primary = cx.hir.has_builtin(Annotated::Adt(id), "Primary");
        let order = cx.hir.builtin_on(Annotated::Adt(id), "Order").and_then(|u| arg_int(cx, u, 0)).unwrap_or(0);
        if let Some(u) = cx.hir.builtin_on(Annotated::Adt(id), "Component") {
            let each = u.args.first().is_some_and(|f| matches!(&cx.sources[f.0 as usize], Source::Default { expr, .. } if expr.text().to_string().ends_with("Each")));
            if !in_profile(&arg_str(cx, u, 1).unwrap_or_default(), current) {
                continue;
            }
            components.push(Comp { adt: id, each, primary, order });
        } else if cx.hir.has_builtin(Annotated::Adt(id), "Controller") {
            // A controller is a shared component (24.5), so `wire` builds
            // it with what it needs, ready for `Server.serve`.
            components.push(Comp { adt: id, each: false, primary, order });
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
    Graph { components, providers }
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
    /// Cells of `Lazy<T>` parameters that break a cycle, each set once its
    /// component is built.
    pending: Vec<(Ty, String)>,
}

impl Plan<'_> {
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
        // A cycle: the component is being built, so the `Lazy` reads a cell
        // set once it is.
        let (comps, _) = self.candidates(inner);
        if let [c] = comps.as_slice() {
            let name = self.cx.hir.adts[c.adt.0 as usize].name.clone();
            if self.making.contains(&name) {
                let own = self.cx.hir.app(c.adt, vec![]);
                let cell = self.fresh();
                let shown = self.show(inner);
                self.lines.push(format!("    let {cell} = LazyCell<{shown}>()"));
                self.pending.push((own, cell.clone()));
                return Ok(format!("Lazy {{ {cell}.get() }}"));
            }
        }
        let (outer_lines, outer_made, outer_fallible) =
            (std::mem::take(&mut self.lines), self.made.clone(), std::mem::replace(&mut self.fallible, false));
        let built = self.resolve(inner);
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
        let trait_ = self.cx.hir.dyn_of(want).map(|t| t.trait_);
        let comps = self
            .graph
            .components
            .iter()
            .copied()
            .filter(|c| match trait_ {
                Some(t) => self.cx.hir.adts[c.adt.0 as usize].impls.iter().any(|i| i.trait_ref.trait_ == t),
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
        !c.is_empty() || !p.is_empty()
    }

    /// An expression of the generated code giving a `want`.
    fn resolve(&mut self, want: Ty) -> Result<String, String> {
        if let Ty::Nullable(_) = want {
            let inner = self.cx.hir.inner(want).unwrap_or(want);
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
        // `List<any T>`: every component implementing `T`, by `@Order`.
        if let Some((list, args)) = self.cx.hir.adt_of(want)
            && Some(list) == self.cx.hir.list
            && let [elem] = args
            && self.cx.hir.dyn_of(*elem).is_some()
        {
            let (comps, _) = self.candidates(*elem);
            let mut items = Vec::new();
            for c in comps {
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
        let Some(&Comp { adt, each, .. }) = comps.first() else {
            return Err(format!(
                "nothing provides `{shown}`{}; mark a type `@Component` or a function `@Provides`",
                self.chain()
            ));
        };
        let def = self.cx.hir.adts[adt.0 as usize].clone();
        if def.kind == AdtKind::Enum || !def.generics.is_empty() {
            return Err(format!(
                "`{}` cannot be a component: it needs a constructor without type parameters",
                def.name
            ));
        }
        if self.making.contains(&def.name) {
            return Err(format!(
                "`{}` needs itself: {} → {}; take one side as `Lazy<T>` to break the cycle",
                def.name,
                self.making.join(" → "),
                def.name
            ));
        }
        let own = self.cx.hir.app(adt, vec![]);
        // A trait is given the component of its own type, shared.
        if own != want {
            let v = self.resolve(own)?;
            return Ok(if each { v } else { self.bind(want, v, true) });
        }
        self.making.push(def.name.clone());
        let ctor = self.cx.hir.funcs[def.ctor.0 as usize].clone();
        let args = self.args(def.ctor)?;
        self.making.pop();
        let pkg = self.cx.pkgs.pkg_of(ctor.span.file);
        let name = self.qualify(pkg, &def.name)?;
        let call = format!("{name}({args})");
        // `@Init` methods run once it is built, in dependency order; one
        // returning a `Result` makes the wiring fallible.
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
        if inits.is_empty() {
            return Ok(if each { call } else { self.bind(want, call, false) });
        }
        let v = self.fresh();
        self.lines.push(format!("    let {v} = {call}"));
        let own = self.cx.hir.app(adt, vec![]);
        self.closable(own, &v);
        self.fill(own, &v);
        for (method, fallible) in inits {
            self.fallible |= fallible;
            self.lines.push(format!("    {v}.{method}(){}", if fallible { "?" } else { "" }));
        }
        if !each {
            self.made.insert(want, v.clone());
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
        self.fill(ty, &v);
        v
    }

    /// Set the cells waiting for `ty`.
    fn fill(&mut self, ty: Ty, v: &str) {
        let waiting: Vec<String> = self.pending.iter().filter(|(t, _)| *t == ty).map(|(_, c)| c.clone()).collect();
        for cell in waiting {
            self.lines.push(format!("    {cell}.set({v})"));
        }
        self.pending.retain(|(t, _)| *t != ty);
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
    let mut plan = Plan {
        cx,
        graph,
        file,
        lines: Vec::new(),
        made,
        making: Vec::new(),
        fallible: false,
        named: 0,
        closers: Vec::new(),
        pending: Vec::new(),
    };
    let root = match plan.resolve(ty) {
        Ok(v) => v,
        Err(message) => {
            cx.error(file, range, format!("`wire<{shown}>()` cannot build it: {message}"), None);
            return None;
        }
    };
    let (lines, fallible) = (plan.lines.join("\n"), plan.fallible);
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
