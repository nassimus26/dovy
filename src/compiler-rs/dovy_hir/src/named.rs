// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Named facts (chapter 13.6): `fact Paid on Order` declares one, and
//! `Order[Paid]` in the parameter or the result of a function names it.
//! The facts of a value are kept beside its type, as a tree of the same
//! shape as the type's arguments: a `Result<List<Order[Paid]>>` has `Paid`
//! on the argument of its first argument. A type that may be null has the
//! facts of the type inside. `check/named.rs` carries them through bodies.

use dovy_syntax::SyntaxKind::*;
use dovy_syntax::{SyntaxNode, TextRange};

use crate::collect::{Cx, Item, child, is_type_node, name_of};
use crate::{AdtKind, AnnId, Annotated, FuncId, FuncKind, Hir, ParamId, TraitId, Ty};

/// The place of a receiver among the parameters that have facts.
pub(crate) const RECEIVER_FACTS: usize = usize::MAX;

/// `fact Loaded(path: String) on Row depends path`.
#[derive(Debug, Clone)]
pub struct FactDef {
    pub name: String,
    pub file: usize,
    pub(crate) pkg: usize,
    pub(crate) params: Vec<(String, Ty)>,
    /// The type or the trait its values have; any type when not written.
    pub(crate) on: Option<On>,
    /// What it speaks of: a copy that changes nothing of it keeps the fact.
    /// Without any, it speaks of the whole value.
    pub(crate) depends: Vec<Depends>,
    pub(crate) range: TextRange,
    /// What its package suggests where a value lacks it: `@WhenMissing`.
    pub(crate) help: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum On {
    Type(Ty),
    Trait(TraitId),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Depends {
    Field(String),
    /// The field its parameter names, a path whose first part counts.
    Path(usize),
}

/// What a fact is given.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Value {
    Text(String),
    Number(i128),
    Flag(bool),
    /// What a parameter of the function holds: `T[Loaded(path)]`.
    Param(usize),
}

/// A fact with what it is given: `Loaded("orders")`.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct Named {
    pub fact: u32,
    pub args: Vec<Value>,
}

/// Whether every relation loaded on a value is listed, so that one that is
/// not is not loaded (24.6).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Known {
    /// A value the compiler does not follow.
    #[default]
    No,
    /// A parameter that asks for some: those of the value itself, while its
    /// caller may have loaded more on the rows below.
    Here,
    /// What a repository read: on the value, and on the rows below it.
    Whole,
}

/// The facts of a value.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Tags {
    /// The value never is: `null`, the element of an empty list, a branch
    /// that leaves. It has every fact.
    pub(crate) never: bool,
    pub(crate) known: Known,
    /// In order, each once.
    pub(crate) own: Vec<Named>,
    /// Those of its type's arguments, or nothing when none has any.
    pub(crate) args: Vec<Tags>,
}

impl Tags {
    pub(crate) fn never() -> Tags {
        Tags { never: true, ..Tags::default() }
    }

    /// Nothing is said of the value nor of what it holds.
    pub(crate) fn is_plain(&self) -> bool {
        !self.never && self.known == Known::No && self.own.is_empty() && self.args.iter().all(Tags::is_plain)
    }

    pub(crate) fn add(&mut self, f: Named) {
        if let Err(at) = self.own.binary_search(&f) {
            self.own.insert(at, f);
        }
    }

    /// The facts of the argument `i` of its type.
    pub(crate) fn arg(&self, i: usize) -> Tags {
        if self.never {
            return Tags::never();
        }
        self.args.get(i).cloned().unwrap_or_default()
    }

    /// What is known of a value that is one or the other.
    pub(crate) fn join(self, o: Tags) -> Tags {
        if self.never {
            return o;
        }
        if o.never {
            return self;
        }
        let args = if self.args.len() == o.args.len() {
            self.args.into_iter().zip(o.args).map(|(a, b)| a.join(b)).collect()
        } else {
            Vec::new()
        };
        let own = self.own.into_iter().filter(|f| o.own.contains(f)).collect();
        Tags { never: false, known: self.known.min(o.known), own, args }
    }

    /// What is known of a value of which both are said.
    pub(crate) fn also(mut self, o: &Tags) -> Tags {
        if self.never || o.never {
            return Tags::never();
        }
        self.known = self.known.max(o.known);
        o.own.iter().for_each(|f| self.add(f.clone()));
        for (i, b) in o.args.iter().enumerate() {
            match self.args.get_mut(i) {
                Some(a) => *a = std::mem::take(a).also(b),
                None => self.args.push(b.clone()),
            }
        }
        self
    }

    /// The first fact of `need` that is missing here, and whether it is one
    /// of what the value holds rather than of the value.
    pub(crate) fn missing(&self, need: &Tags) -> Option<(Named, bool)> {
        if self.never {
            return None;
        }
        if let Some(f) = need.own.iter().find(|f| !self.own.contains(f)) {
            return Some((f.clone(), false));
        }
        need.args.iter().enumerate().find_map(|(i, n)| self.arg(i).missing(n).map(|(f, _)| (f, true)))
    }

    /// Each fact, here and below, changed or left out by `f`.
    pub(crate) fn map(&self, f: &impl Fn(&Named) -> Option<Named>) -> Tags {
        let mut out = Tags { never: self.never, known: self.known, ..Tags::default() };
        self.own.iter().filter_map(f).for_each(|n| out.add(n));
        out.args = self.args.iter().map(|a| a.map(f)).collect();
        out
    }

    pub(crate) fn all(&self) -> Vec<Named> {
        self.own.iter().cloned().chain(self.args.iter().flat_map(Tags::all)).collect()
    }
}

impl Hir {
    /// `Loaded("orders")`; `params` names what a parameter gives.
    /// `ty` with the facts `tags` of its value, as the programmer writes it:
    /// `List<Order[Paid]>`. `params` names what a parameter gives.
    pub fn show_with_facts(&self, ty: Ty, tags: &Tags, params: &[String]) -> String {
        if tags.never || tags.all().is_empty() {
            return self.show(ty);
        }
        if let Some(inner) = self.inner(ty) {
            return format!("{}?", self.show_with_facts(inner, tags, params));
        }
        let mut out = match self.adt_of(ty) {
            Some((adt, args)) if args.len() == tags.args.len() && !args.is_empty() => {
                let args: Vec<String> =
                    args.iter().zip(&tags.args).map(|(a, t)| self.show_with_facts(*a, t, params)).collect();
                if self.tuples.contains(&adt) {
                    format!("({})", args.join(", "))
                } else {
                    format!("{}<{}>", self.adt(adt).name, args.join(", "))
                }
            }
            _ => self.show(ty),
        };
        if !tags.own.is_empty() {
            let own: Vec<String> = tags.own.iter().map(|f| self.show_fact(f, params)).collect();
            out += &format!("[{}]", own.join(", "));
        }
        out
    }

    /// The type of the parameter `i` of `f`, with the facts it asks for.
    pub fn show_param(&self, f: FuncId, i: usize) -> String {
        let def = self.func(f);
        self.with_facts(def.params[i].ty, self.param_facts.get(&(f, i)), f)
    }

    /// The type of what `f` gives, with the facts it has.
    pub fn show_result(&self, f: FuncId) -> String {
        self.with_facts(self.func(f).ret, self.ret_facts.get(&f), f)
    }

    fn with_facts(&self, ty: Ty, tags: Option<&Tags>, f: FuncId) -> String {
        let names: Vec<String> = self.func(f).params.iter().map(|p| p.name.clone()).collect();
        tags.map_or_else(|| self.show(ty), |t| self.show_with_facts(ty, t, &names))
    }

    pub(crate) fn show_fact(&self, f: &Named, params: &[String]) -> String {
        let def = &self.named_facts[f.fact as usize];
        if f.args.is_empty() {
            return def.name.clone();
        }
        let args: Vec<String> = f
            .args
            .iter()
            .map(|a| match a {
                Value::Text(t) => format!("\"{t}\""),
                Value::Number(n) => n.to_string(),
                Value::Flag(b) => b.to_string(),
                Value::Param(i) => params.get(*i).cloned().unwrap_or_else(|| "...".into()),
            })
            .collect();
        format!("{}({})", def.name, args.join(", "))
    }
}

/// `dovy audit`: each named fact that the program trusts, with the package
/// that answers for it and the functions that give it. `files` are the names
/// and the texts of the program's files, `packages` their packages.
pub fn trusted(hir: &Hir, files: &[(&str, &str)], packages: &[&str]) -> String {
    let place = |file: usize, range: TextRange| {
        let (name, text) = files.get(file).copied().unwrap_or_default();
        format!("{name}:{}", text[..usize::from(range.start()).min(text.len())].matches('\n').count() + 1)
    };
    let (mut out, mut facts) = (String::new(), 0);
    let mut all: std::collections::BTreeSet<(usize, u32)> = Default::default();
    for (id, def) in hir.named_facts.iter().enumerate() {
        let id = id as u32;
        let mut by: Vec<(usize, u32, String)> = Vec::new();
        for (f, t) in &hir.ret_facts {
            if !t.all().iter().any(|x| x.fact == id) {
                continue;
            }
            let func = &hir.funcs[f.0 as usize];
            let ann = hir.vouched.get(f).and_then(|v| v.iter().find(|v| v.0 == id)).map(|v| v.1);
            let how = match ann {
                Some(a) => hir.annotation_defs[a.0 as usize].name.clone(),
                None if hir.givers.contains(f) && packages.get(func.span.file) == packages.get(def.file) => {
                    "Gives".to_string()
                }
                // It is held to what it says.
                None => continue,
            };
            let line = format!("    {}, `@{how}`, {}\n", func.name, place(func.span.file, func.span.range));
            by.push((func.span.file, func.span.range.start().into(), line));
        }
        by.sort();
        by.dedup();
        let loaded = hir.loaded_fact == Some(id);
        if by.is_empty() && !loaded {
            continue;
        }
        let package = packages.get(def.file).copied().unwrap_or_default();
        let shown = if package.is_empty() { def.name.clone() } else { format!("{package}.{}", def.name) };
        let whose = if package.is_empty() { "the root package".into() } else { format!("package {package}") };
        out += &format!("{shown}, {}\n  given by {whose}:\n", place(def.file, def.range));
        if loaded {
            out += "    the methods of a `@Repository`, for the relations they read\n";
        }
        by.iter().for_each(|b| out += &b.2);
        facts += 1;
        all.extend(by.iter().map(|b| (b.0, b.1)));
    }
    let count = |n: usize, what: &str| format!("{n} {what}{}", if n == 1 { "" } else { "s" });
    if facts == 0 {
        out += "the program trusts no named fact\n";
    } else {
        out += &format!("{} trusted, given by {}\n", count(facts, "named fact"), count(all.len(), "function"));
    }
    out + "not looked at: known vulnerabilities, `unsafe` and foreign code\n"
}

/// `sql.Loaded(path)`, and what a longer path says of the shorter ones:
/// `orders.lines` are loaded only where `orders` are.
pub(crate) fn loaded(fact: u32, paths: &[String], known: Known) -> Tags {
    let mut out = Tags { known, ..Tags::default() };
    for p in paths.iter().filter(|p| !p.is_empty()) {
        for (at, _) in p.match_indices('.').chain([(p.len(), "")]) {
            out.add(Named { fact, args: vec![Value::Text(p[..at].to_string())] });
        }
    }
    out
}

/// `own`, the facts of a row, on the rows that a `ty` holds: the elements
/// of the list in a `Result<List<Customer>>`.
pub(crate) fn on_rows(hir: &Hir, ty: Ty, own: &Tags) -> Tags {
    if let Some(inner) = hir.inner(ty) {
        return on_rows(hir, inner, own);
    }
    match hir.adt_of(ty) {
        Some((_, args)) if !args.is_empty() => {
            Tags { args: args.iter().map(|a| on_rows(hir, *a, own)).collect(), ..Tags::default() }
        }
        _ => own.clone(),
    }
}

/// A place where a type names facts, looked at once the traits that each
/// type implements are known.
pub(crate) struct Use {
    file: usize,
    range: TextRange,
    named: Named,
    ty: Ty,
}

/// `fact Paid on Order depends total`.
pub(crate) fn declare(cx: &mut Cx, file: usize, decl: &SyntaxNode) {
    let Some((name, range)) = name_of(decl) else { return };
    if !crate::collect::declare(cx, file, &name, range) {
        return;
    }
    let id = cx.hir.named_facts.len() as u32;
    let pkg = cx.pkgs.pkg_of(file);
    cx.hir.named_facts.push(FactDef {
        name: name.clone(),
        file,
        pkg,
        params: Vec::new(),
        on: None,
        depends: Vec::new(),
        range,
        help: None,
    });
    cx.fact_decls.push((id, file, decl.clone()));
    cx.insert_item(file, name, Item::Fact(id));
}

/// The rest of each declaration, once every type has a name.
pub(crate) fn read(cx: &mut Cx) {
    for (id, file, decl) in cx.fact_decls.clone() {
        let mut params: Vec<(String, Ty)> = Vec::new();
        for f in child(&decl, HEADER).into_iter().flat_map(|h| h.children()).filter(|n| n.kind() == FIELD) {
            let Some((name, range)) = name_of(&f) else { continue };
            let ty = match f.children().find(|n| is_type_node(n.kind())) {
                Some(t) => cx.resolve_type(file, &t, None),
                None => Ty::Error,
            };
            if !matches!(ty, Ty::Str | Ty::INT | Ty::Bool | Ty::Error) {
                let what = format!("`{name}` is given in a type, so it is a `String`, an `Int` or a `Bool`");
                cx.error(file, range, what, None);
            }
            params.push((name, ty));
        }
        let on = decl.children().find(|n| is_type_node(n.kind())).and_then(|t| {
            let name = t.text().to_string();
            match cx.lookup(file, name.trim()) {
                Some(Item::Trait(id)) => Some(On::Trait(id)),
                _ => Some(cx.resolve_type(file, &t, None)).filter(|t| *t != Ty::Error).map(On::Type),
            }
        });
        let mut depends = Vec::new();
        for n in child(&decl, FACT_DEPENDS).into_iter().flat_map(|d| d.children()).filter(|n| n.kind() == NAME_REF) {
            let name = n.text().to_string();
            if let Some(i) = params.iter().position(|p| p.0 == name) {
                if matches!(params[i].1, Ty::Str | Ty::Error) {
                    depends.push(Depends::Path(i));
                } else {
                    let what =
                        format!("`{name}` holds no name of a field: a fact depends on a parameter that is a `String`");
                    cx.error(file, n.text_range(), what, None);
                }
                continue;
            }
            // The fields are read later: `check` looks for them.
            depends.push(Depends::Field(name));
        }
        let def = &mut cx.hir.named_facts[id as usize];
        (def.params, def.on, def.depends) = (params, on, depends);
    }
}

/// The annotations on the declaration of the fact `id`: `@WhenMissing`, and
/// those of the program that are `on Fact`.
fn written_on(cx: &mut Cx, id: u32, file: usize, decl: &SyntaxNode) {
    for a in decl.children().filter(|n| n.kind() == ANNOTATION) {
        let Some(path) = child(&a, PATH) else { continue };
        let name = path.text().to_string();
        if name == "When" {
            continue;
        }
        let short = name.rsplit('.').next().unwrap_or_default().to_string();
        let found = match name.split_once('.') {
            Some((pkg, last)) => cx.pkgs.alias(file, pkg).and_then(|p| cx.pkgs.exported(p, &format!("@{last}"))),
            None => cx.lookup(file, &format!("@{name}")),
        };
        let Some(Item::Annotation(ann)) = found else {
            cx.error(file, a.text_range(), format!("cannot find the annotation `{short}`"), None);
            continue;
        };
        crate::annotations::named_at(cx, file, &path, ann);
        let def = cx.hir.annotation_defs[ann.0 as usize].clone();
        if !def.targets.as_ref().is_some_and(|t| t.contains(&crate::Target::Fact)) {
            cx.error(file, a.text_range(), format!("`@{short}` is not used on a fact"), None);
            continue;
        }
        if !def.builtin || def.name != "WhenMissing" {
            continue;
        }
        let given: Vec<SyntaxNode> =
            child(&a, ARG_LIST).map(|l| l.children().filter(|n| n.kind() == ARG).collect()).unwrap_or_default();
        let text = match given.as_slice() {
            [g] => g.children().filter(|n| n.kind() != NAME).last().and_then(|e| constant(&e, &[])),
            _ => None,
        };
        let Some(Value::Text(text)) = text else {
            let what = "`@WhenMissing` takes the help as a constant text: `@WhenMissing(\"call `pay` first\")`";
            cx.error(file, a.text_range(), what, None);
            continue;
        };
        let params = &cx.hir.named_facts[id as usize].params;
        let unknown = places_in(&text).into_iter().find(|p| !params.iter().any(|x| x.0 == *p)).map(str::to_string);
        if let Some(p) = unknown {
            let fact = cx.hir.named_facts[id as usize].name.clone();
            let what = format!("`@WhenMissing` names `{{{p}}}`, and `{fact}` is given no `{p}`");
            cx.error(file, a.text_range(), what, None);
        }
        cx.hir.named_facts[id as usize].help = Some(text);
    }
}

/// The names in braces in `text`: `path` in `load {path} first`.
fn places_in(text: &str) -> Vec<&str> {
    text.split('{').skip(1).filter_map(|p| p.split_once('}')).map(|p| p.0).collect()
}

/// `target.gives(Paid)` in the `apply` of the annotation `ann`, whose
/// parameters are `params`.
pub(crate) struct Gives {
    pub ann: AnnId,
    pub file: usize,
    pub call: SyntaxNode,
    pub params: Vec<String>,
}

/// The annotations on facts; and the results of the functions that carry an
/// annotation with `target.gives(...)` have its facts, for which its package
/// answers.
pub(crate) fn vouch(cx: &mut Cx) {
    for (id, file, decl) in std::mem::take(&mut cx.fact_decls) {
        written_on(cx, id, file, &decl);
    }
    for g in std::mem::take(&mut cx.fact_gives) {
        let given: Vec<SyntaxNode> = child(&g.call, ARG_LIST)
            .into_iter()
            .flat_map(|l| l.children().filter(|n| n.kind() == ARG).collect::<Vec<_>>())
            .filter_map(|a| a.children().last())
            .collect();
        if given.is_empty() {
            let what = "`gives` names the facts of the result: `target.gives(Paid)`";
            cx.error(g.file, g.call.text_range(), what, None);
        }
        for e in given {
            let Some(named) = fact_use(cx, g.file, &e, &g.params) else { continue };
            let def = cx.hir.named_facts[named.fact as usize].clone();
            if def.pkg != cx.pkgs.pkg_of(g.file) {
                let what = format!("only the package that declares `{}` gives it", def.name);
                let help = "write the annotation in that package, or give a fact of this one";
                cx.error(g.file, e.text_range(), what, Some(help.into()));
                continue;
            }
            let uses: Vec<crate::AnnotationUse> =
                cx.hir.annotations.iter().filter(|u| u.ann == g.ann).cloned().collect();
            for u in uses {
                if let Annotated::Func(f) = u.owner {
                    vouched(cx, f, &u, &named, &def);
                }
            }
        }
    }
}

/// The result of `f`, which carries the annotation as `u` says, has the fact
/// `named` of the annotation.
fn vouched(cx: &mut Cx, f: FuncId, u: &crate::AnnotationUse, named: &Named, def: &FactDef) {
    let mut named = named.clone();
    let ann = cx.hir.annotation_defs[u.ann.0 as usize].name.clone();
    for v in &mut named.args {
        let Value::Param(i) = *v else { continue };
        let written = u.args.get(i).and_then(|a| match &cx.sources[a.0 as usize] {
            crate::collect::Source::Default { expr, .. } => constant(expr, &[]),
            _ => None,
        });
        let Some(written) = written else {
            let what =
                format!("what `@{ann}` is given is part of the fact `{}`, so it is a constant written here", def.name);
            cx.error(u.span.file, u.span.range, what, None);
            return;
        };
        *v = written;
    }
    let ret = cx.hir.funcs[f.0 as usize].ret;
    let name = cx.hir.funcs[f.0 as usize].name.clone();
    if !matches!(cx.ret_state[f.0 as usize], crate::collect::RetState::Known) {
        let what = format!("`@{ann}` gives a fact to the result of `{name}`, whose type is not written");
        cx.error(u.span.file, u.span.range, what, Some("write the result type".into()));
        return;
    }
    let own = stated(cx, named.clone());
    let tags = on_values(cx, ret, def.on, &own);
    if tags.is_plain() {
        if ret != Ty::Error {
            let on = shown_on(cx, def.on);
            let what = format!("`@{ann}` gives `{}`, a fact {on}, and `{name}` gives none", def.name);
            cx.error(u.span.file, u.span.range, what, None);
        }
        return;
    }
    let ty = value_in(cx, ret, def.on);
    cx.fact_uses.push(Use { file: u.span.file, range: u.span.range, named: named.clone(), ty });
    let had = cx.hir.ret_facts.remove(&f).unwrap_or_default();
    cx.hir.ret_facts.insert(f, had.also(&tags));
    cx.hir.vouched.entry(f).or_default().push((named.fact, u.ann));
}

/// `own` on each value of a `ty` that a fact `on` is about: the orders of a
/// `Result<List<Order>>`.
fn on_values(cx: &mut Cx, ty: Ty, on: Option<On>, own: &Tags) -> Tags {
    if let Some(inner) = cx.hir.inner(ty) {
        return on_values(cx, inner, on, own);
    }
    if on.is_some() && about(cx, ty, on) {
        return own.clone();
    }
    match cx.hir.adt_of(ty).map(|(_, a)| a.to_vec()).unwrap_or_default() {
        args if !args.is_empty() => {
            let args: Vec<Tags> = args.iter().map(|a| on_values(cx, *a, on, own)).collect();
            if args.iter().all(Tags::is_plain) { Tags::default() } else { Tags { args, ..Tags::default() } }
        }
        _ if on.is_none() && !matches!(ty, Ty::Unit | Ty::Error) => own.clone(),
        _ => Tags::default(),
    }
}

/// The type of the first of those values.
fn value_in(cx: &mut Cx, ty: Ty, on: Option<On>) -> Ty {
    if let Some(inner) = cx.hir.inner(ty) {
        return value_in(cx, inner, on);
    }
    if on.is_some() && about(cx, ty, on) {
        return ty;
    }
    let args = cx.hir.adt_of(ty).map(|(_, a)| a.to_vec()).unwrap_or_default();
    args.iter().map(|a| value_in(cx, *a, on)).find(|t| *t != Ty::Error).unwrap_or(if on.is_none() {
        ty
    } else {
        Ty::Error
    })
}

/// Whether a fact `on` can be one of a `ty`.
fn about(cx: &mut Cx, ty: Ty, on: Option<On>) -> bool {
    match (on, ty) {
        (None, _) | (_, Ty::Param(_)) => true,
        (Some(On::Type(t)), _) => t == ty || cx.hir.adt_of(t).map(|a| a.0) == cx.hir.adt_of(ty).map(|a| a.0),
        (Some(On::Trait(t)), _) => cx.hir.impl_of(ty, t).is_some() || cx.hir.dyn_of(ty).is_some_and(|d| d.trait_ == t),
    }
}

fn shown_on(cx: &Cx, on: Option<On>) -> String {
    match on {
        Some(On::Type(t)) => format!("of `{}`", cx.show(t)),
        Some(On::Trait(t)) => format!("of a type that implements `{}`", cx.hir.traits[t.0 as usize].name),
        None => String::new(),
    }
}

/// The facts the written type `node` names, which resolved to `ty`.
/// `params` are the names of the function's parameters.
pub(crate) fn in_type(cx: &mut Cx, file: usize, node: &SyntaxNode, ty: Ty, params: &[String]) -> Tags {
    if ty == Ty::Error || !node.descendants().any(|n| n.kind() == FACT_LIST) {
        return Tags::default();
    }
    let types = |n: &SyntaxNode| -> Vec<SyntaxNode> {
        n.children().filter(|c| is_type_node(c.kind()) || c.kind() == CONST_ARG).collect()
    };
    let (own, parts) = match node.kind() {
        NULLABLE_TYPE => {
            let (Some(n), Some(t)) = (types(node).first().cloned(), cx.hir.inner(ty)) else { return Tags::default() };
            return in_type(cx, file, &n, t, params);
        }
        TUPLE_TYPE => {
            let parts = types(node);
            if let [one] = parts.as_slice() {
                return in_type(cx, file, one, ty, params);
            }
            (None, parts)
        }
        PATH_TYPE => (child(node, FACT_LIST), child(node, TYPE_ARGS).map(|a| types(&a)).unwrap_or_default()),
        _ => (None, Vec::new()),
    };
    let mut out = Tags::default();
    for f in own.iter().flat_map(|l| l.children()).filter(|n| n.kind() == FACT_USE) {
        let Some(named) = fact_use(cx, file, &f, params) else { continue };
        cx.fact_uses.push(Use { file, range: f.text_range(), named: named.clone(), ty });
        out = out.also(&stated(cx, named));
    }
    let args = cx.hir.adt_of(ty).map(|(_, a)| a.to_vec()).unwrap_or_default();
    let below = |n: &SyntaxNode| n.descendants().find(|d| d.kind() == FACT_LIST);
    // `Result<Order>` leaves the error out.
    let same = parts.len() <= args.len() && !alias(cx, file, node);
    for (i, p) in parts.iter().enumerate() {
        let Some(list) = below(p) else { continue };
        if !same {
            let what = "a fact cannot be named here, inside the arguments of this type";
            cx.error(file, list.text_range(), what, Some("write the type without the alias".into()));
            continue;
        }
        out.args.resize(args.len(), Tags::default());
        out.args[i] = in_type(cx, file, p, args[i], params);
    }
    if !matches!(node.kind(), PATH_TYPE | TUPLE_TYPE)
        && let Some(list) = below(node)
    {
        cx.error(
            file,
            list.text_range(),
            "a function type does not name facts",
            Some("take a function that is given the plain type, and call it in a lambda".into()),
        );
    }
    out
}

/// A fact as `Tags`: loaded paths with the shorter ones.
fn stated(cx: &Cx, named: Named) -> Tags {
    match named.args.as_slice() {
        [Value::Text(p)] if cx.hir.loaded_fact == Some(named.fact) => {
            loaded(named.fact, std::slice::from_ref(p), Known::Here)
        }
        _ => {
            let known = if cx.hir.loaded_fact == Some(named.fact) { Known::Here } else { Known::No };
            Tags { known, own: vec![named], ..Tags::default() }
        }
    }
}

fn alias(cx: &Cx, file: usize, node: &SyntaxNode) -> bool {
    let name = child(node, PATH).map(|p| p.text().to_string()).unwrap_or_default();
    matches!(cx.lookup(file, &name), Some(Item::Alias(_)))
}

/// `Loaded("orders")`, or `sql.Loaded("orders")`.
fn fact_use(cx: &mut Cx, file: usize, node: &SyntaxNode, params: &[String]) -> Option<Named> {
    let names: Vec<(String, TextRange)> = match child(node, PATH) {
        Some(p) => {
            p.children().filter(|n| n.kind() == NAME_REF).map(|n| (n.text().to_string(), n.text_range())).collect()
        }
        // An argument of `@Requires`, which is an expression.
        None => fact_path(node),
    };
    let (last, range) = (names.last()?.0.clone(), node.text_range());
    let found = match names.as_slice() {
        [_] => cx.item(file, &last, range),
        [pkg, name] => match cx.pkgs.alias(file, &pkg.0) {
            Some(pkg) => Some(cx.qualified_item(file, pkg, &last, name.1)?),
            None => None,
        },
        _ => None,
    };
    let fact = match found {
        Some(Item::Fact(f)) => f,
        Some(_) => {
            let help = "the brackets after a type name facts of its values, each declared with `fact` (13.6)";
            cx.error(file, range, format!("`{last}` is not a fact"), Some(help.into()));
            return None;
        }
        None => {
            let help = format!("declare it, `fact {last} on ...`, or import it from the package that does");
            cx.error(file, range, format!("cannot find the fact `{last}`"), Some(help));
            return None;
        }
    };
    let wanted = cx.hir.named_facts[fact as usize].params.clone();
    let given: Vec<SyntaxNode> =
        child(node, ARG_LIST).map(|l| l.children().filter(|n| n.kind() == ARG).collect()).unwrap_or_default();
    if given.len() != wanted.len() {
        let s = if wanted.len() == 1 { "" } else { "s" };
        let what = format!("`{last}` takes {} argument{s}, and this gives {}", wanted.len(), given.len());
        cx.error(file, range, what, None);
        return None;
    }
    let mut args = Vec::new();
    for (g, (pname, ty)) in given.iter().zip(&wanted) {
        let value = g.children().filter(|n| n.kind() != NAME).last().and_then(|e| constant(&e, params));
        let fits = match (&value, ty) {
            (_, Ty::Error) => true,
            (Some(Value::Text(_)), t) => *t == Ty::Str,
            (Some(Value::Number(_)), t) => *t == Ty::INT,
            (Some(Value::Flag(_)), t) => *t == Ty::Bool,
            (Some(Value::Param(_)), _) => true,
            (None, _) => false,
        };
        let Some(value) = value.filter(|_| fits) else {
            let shown = cx.show(*ty);
            let what = format!("`{pname}` of `{last}` is a constant `{shown}` here, or a parameter of the function");
            cx.error(file, g.text_range(), what, None);
            return None;
        };
        args.push(value);
    }
    Some(Named { fact, args })
}

/// `"orders"`, `3`, `true`, or the name of a parameter.
fn constant(e: &SyntaxNode, params: &[String]) -> Option<Value> {
    let text = e.text().to_string();
    match e.kind() {
        PATH_EXPR => params.iter().position(|p| *p == text).map(Value::Param),
        STRING_LIT if e.children().next().is_none() && !text.contains('\\') => {
            Some(Value::Text(text.trim_matches('"').to_string()))
        }
        LITERAL if text == "true" || text == "false" => Some(Value::Flag(text == "true")),
        LITERAL if e.children().next().is_some() => constant(&e.children().next()?, params),
        _ => crate::conds::number(e).map(Value::Number),
    }
}

/// The annotations beside which a parameter may name facts: they change
/// neither what a function is called with nor who calls it.
const BESIDE: &[&str] = &[
    "Gives",
    "Deprecated",
    "Inline",
    "NoInline",
    "Cold",
    "NoAlloc",
    "NoFail",
    "NoSuspend",
    "Requires",
    "Unwrapped",
    "Experimental",
];

/// Those beside which a function has a `requires` or an `ensures` (32.6):
/// what checks the code of the function, or says how it is compiled.
const COMPILED: &[&str] = &[
    "AsWritten",
    "Binds",
    "Consumes",
    "Hot",
    "Live",
    "MustUse",
    "NoCopy",
    "NoCount",
    "Optimize",
    "ParksLocked",
    "Suppress",
    "When",
];

/// Those of a route (24.5): the call that a controller makes for a request
/// tests the `requires` first (`web_clauses.rs`), and an `@HttpClient` is
/// called by the program.
const ROUTED: &[&str] = &["Get", "Post", "Put", "Patch", "Delete", "Produces", "Auth", "Allow", "Public"];

/// `@On` gives the function to a topic as a value, which checks its
/// `requires` on entry, and C calls the gate of an `@Export` (`gates.rs`).
const ENTERED: &[&str] = &["On", "Export"];

/// The method around the transaction has the same clauses as its body
/// (`tx.rs`).
const TRANSACTIONAL: &[&str] = &["Transactional"];

/// The first annotation of `decl` that may change what it is called with, or
/// who calls it. One that wraps the function, `@Timed`, does not: the
/// function around it has the same clauses (`wrap.rs`).
pub(crate) fn changes_calls(cx: &Cx, file: usize, decl: &SyntaxNode) -> Option<SyntaxNode> {
    decl.children().filter(|n| n.kind() == ANNOTATION).find(|a| {
        let name = annotation_name(a);
        let wraps = || match cx.lookup(file, &format!("@{name}")) {
            Some(crate::collect::Item::Annotation(id)) => name != "View" && crate::wrap::wraps(cx, id),
            _ => false,
        };
        // Another language calls an export through code of its own.
        let foreign = name == "Export" && (cx.pkgs.in_python_module(file) || cx.pkgs.in_java_module(file));
        foreign
            || ![BESIDE, COMPILED, ROUTED, ENTERED, TRANSACTIONAL].iter().any(|of| of.contains(&name.as_str()))
                && !wraps()
    })
}

/// The facts a function's signature names, noted for the function `id`.
pub(crate) fn note(cx: &mut Cx, id: FuncId, decl: &SyntaxNode, params: Vec<(usize, Tags)>, ret: Tags) {
    let def = cx.hir.funcs[id.0 as usize].clone();
    let file = def.span.file;
    if let Some(a) = decl.children().find(|n| n.kind() == ANNOTATION && annotation_name(n) == "Gives") {
        let pkg = cx.pkgs.pkg_of(file);
        let own = ret.all().iter().any(|f| cx.hir.named_facts[f.fact as usize].pkg == pkg);
        if !own {
            let what = "`@Gives` is for a function whose result type names a fact that this package declares";
            let help =
                "write the fact in the result type, `Order[Paid]`; only the package that declares a fact gives it";
            cx.error(file, a.text_range(), what, Some(help.into()));
        } else {
            cx.hir.givers.insert(id);
        }
    }
    for (i, tags) in params {
        asked(cx, id, decl, i, tags);
    }
    if !ret.is_plain() {
        cx.hir.ret_facts.insert(id, ret);
    }
}

pub(crate) fn annotation_name(a: &SyntaxNode) -> String {
    child(a, PATH).map(|p| p.text().to_string()).unwrap_or_default()
}

/// The parameter `place` of the function `id`, or its receiver, needs
/// `tags`, besides what it needs already.
fn asked(cx: &mut Cx, id: FuncId, decl: &SyntaxNode, place: usize, tags: Tags) {
    if tags.is_plain() {
        return;
    }
    let other =
        decl.children().filter(|n| n.kind() == ANNOTATION).find(|a| !BESIDE.contains(&annotation_name(a).as_str()));
    let def = &cx.hir.funcs[id.0 as usize];
    let names: Vec<String> = def.params.iter().map(|p| p.name.clone()).collect();
    let file = def.span.file;
    if let (Some(a), Some(fact)) = (other, tags.all().first().map(|f| cx.hir.show_fact(f, &names))) {
        let what = format!(
            "`@{}` stands on a function that needs `{fact}`, which its callers are not asked for yet",
            annotation_name(&a)
        );
        let help = "take the plain type here, and call a function that needs the fact once the value has it";
        cx.error(file, a.text_range(), what, Some(help.into()));
    }
    let had = cx.hir.param_facts.remove(&(id, place)).unwrap_or_default();
    cx.hir.param_facts.insert((id, place), had.also(&tags));
}

/// `@Requires(Paid)` on a member: what it is called on has the fact. Gives
/// whether `a` is one, and not the `@Requires(key)` of 11.9.
pub(crate) fn member_needs(cx: &mut Cx, file: usize, decl: &SyntaxNode, a: &SyntaxNode, f: FuncId) -> bool {
    if cx.hir.named_facts.is_empty() || annotation_name(a) != "Requires" {
        return false;
    }
    let given: Vec<SyntaxNode> = child(a, ARG_LIST)
        .into_iter()
        .flat_map(|l| l.children().filter(|n| n.kind() == ARG).collect::<Vec<_>>())
        .filter_map(|g| g.children().filter(|n| n.kind() != NAME).last())
        .collect();
    if !given.iter().any(|e| fact_named(cx, file, e)) {
        return false;
    }
    let def = cx.hir.funcs[f.0 as usize].clone();
    let recv = match def.kind {
        FuncKind::Method { adt, .. } => cx.hir.self_ty(adt),
        FuncKind::Extension { recv, .. } => recv,
        FuncKind::Trait { trait_, index } if !cx.hir.traits[trait_.0 as usize].members[index].is_static => {
            Ty::Param(cx.hir.traits[trait_.0 as usize].self_param)
        }
        _ => {
            let what = "`@Requires` names a fact on a member, of what it is called on";
            let help = "name the fact in the type of the parameter that has it: `order: Order[Paid]`";
            cx.error(file, a.text_range(), what, Some(help.into()));
            return true;
        }
    };
    let names: Vec<String> = def.params.iter().map(|p| p.name.clone()).collect();
    let mut all = Tags::default();
    for e in given {
        if !fact_named(cx, file, &e) {
            let what = "`@Requires` names facts or context keys, not both";
            cx.error(file, e.text_range(), what, Some("write one `@Requires` for each".into()));
            continue;
        }
        let Some(named) = fact_use(cx, file, &e, &names) else { continue };
        cx.fact_uses.push(Use { file, range: e.text_range(), named: named.clone(), ty: recv });
        all = all.also(&stated(cx, named));
    }
    asked(cx, f, decl, RECEIVER_FACTS, all);
    true
}

/// The path of a fact named by an expression, `Paid`, `Loaded("orders")` or
/// `sql.Loaded("orders")`, as its names.
fn fact_path(e: &SyntaxNode) -> Vec<(String, TextRange)> {
    let path = match e.kind() {
        CALL_EXPR => e.children().next(),
        _ => Some(e.clone()),
    };
    let Some(path) = path.filter(|p| matches!(p.kind(), PATH_EXPR | FIELD_EXPR)) else { return Vec::new() };
    path.descendants().filter(|n| n.kind() == NAME_REF).map(|n| (n.text().to_string(), n.text_range())).collect()
}

fn fact_named(cx: &Cx, file: usize, e: &SyntaxNode) -> bool {
    let found = match fact_path(e).as_slice() {
        [(name, _)] => cx.lookup(file, name),
        [(pkg, _), (name, _)] => cx.pkgs.alias(file, pkg).and_then(|p| cx.pkgs.exported(p, name)),
        _ => None,
    };
    matches!(found, Some(Item::Fact(_)))
}

/// The facts that `t`, a bound of the type parameter `id` of a function,
/// names: `R: Row[Loaded("orders")]`.
pub(crate) fn bound(cx: &mut Cx, file: usize, t: &SyntaxNode, id: ParamId) {
    let Some(list) = child(t, FACT_LIST) else { return };
    let Some(f) = cx.hir.funcs.iter().position(|f| f.generics.contains(&id)) else { return };
    let crate::collect::Source::Fun { node: decl, .. } = &cx.sources[f] else { return };
    let decl = decl.clone();
    let names: Vec<String> = cx.hir.funcs[f].params.iter().map(|p| p.name.clone()).collect();
    let mut all = Tags::default();
    for u in list.children().filter(|n| n.kind() == FACT_USE) {
        let Some(named) = fact_use(cx, file, &u, &names) else { continue };
        cx.fact_uses.push(Use { file, range: u.text_range(), named: named.clone(), ty: Ty::Param(id) });
        all = all.also(&stated(cx, named));
    }
    let def = cx.hir.funcs[f].clone();
    let recv = match def.kind {
        FuncKind::Extension { recv, .. } => Some((RECEIVER_FACTS, recv)),
        _ => None,
    };
    let places = recv.into_iter().chain(def.params.iter().enumerate().map(|(i, p)| (i, p.ty)));
    let had: Vec<(usize, Tags)> = places.map(|(i, ty)| (i, on_param(&cx.hir, ty, id, &all))).collect();
    if had.iter().all(|h| h.1.is_plain()) && !all.is_plain() {
        let what = "no parameter holds a value of this type, so the fact is asked of nothing";
        cx.error(file, list.text_range(), what, None);
    }
    for (i, tags) in had {
        asked(cx, FuncId(f as u32), &decl, i, tags);
    }
}

/// `own`, on each value of the type parameter `id` that a `ty` holds.
fn on_param(hir: &Hir, ty: Ty, id: ParamId, own: &Tags) -> Tags {
    if let Some(inner) = hir.inner(ty) {
        return on_param(hir, inner, id, own);
    }
    if ty == Ty::Param(id) {
        return own.clone();
    }
    let Some((_, args)) = hir.adt_of(ty) else { return Tags::default() };
    let args: Vec<Tags> = args.iter().map(|a| on_param(hir, *a, id, own)).collect();
    if args.iter().all(Tags::is_plain) { Tags::default() } else { Tags { args, ..Tags::default() } }
}

/// The paths of `@Loaded("orders")` on the parameter `p`, as facts of the
/// rows in its type.
pub(crate) fn loaded_param(cx: &Cx, p: &SyntaxNode, ty: Ty) -> Tags {
    let (Some(fact), Some(a)) = (cx.hir.loaded_fact, crate::web::annotation_named(p, "Loaded")) else {
        return Tags::default();
    };
    on_rows(&cx.hir, ty, &loaded(fact, &strings(&a), Known::Here))
}

/// Every string given to an annotation, in order.
pub(crate) fn strings(a: &SyntaxNode) -> Vec<String> {
    a.descendants()
        .filter(|n| n.kind() == STRING_LIT)
        .map(|l| l.text().to_string().trim_matches('"').to_string())
        .collect()
}

/// Once every type and trait is whole: each fact is on a type that has it,
/// what a fact depends on is a field, and a member keeps the facts of the
/// one it stands for.
pub(crate) fn check(cx: &mut Cx) {
    for i in 0..cx.hir.named_facts.len() {
        let def = cx.hir.named_facts[i].clone();
        for d in &def.depends {
            let Depends::Field(name) = d else { continue };
            let there = match def.on {
                Some(On::Type(t)) => field(cx, t, name),
                Some(On::Trait(t)) => Some(cx.hir.traits[t.0 as usize].fields.iter().any(|f| f.name == *name)),
                None => Some(false),
            };
            if there == Some(false) {
                let what = format!("`{}` depends on `{name}`, which is not a field of what it is a fact of", def.name);
                let help = "name fields of the type after `on`, or a `String` parameter that holds the name of one";
                cx.error(def.file, def.range, what, Some(help.into()));
            }
            let changes = match def.on {
                Some(On::Type(t)) => changing(cx, t, name),
                Some(On::Trait(t)) => cx.hir.traits[t.0 as usize].fields.iter().any(|f| f.name == *name && f.mutable),
                None => false,
            };
            if changes {
                let what = format!(
                    "`{}` depends on `{name}`, a `var` field, which can change once the fact is given",
                    def.name
                );
                cx.error(def.file, def.range, what, Some("a fact rests on fields that do not change".into()));
            }
        }
    }
    for u in std::mem::take(&mut cx.fact_uses) {
        let def = cx.hir.named_facts[u.named.fact as usize].clone();
        let shown = cx.show(u.ty);
        if !about(cx, u.ty, def.on) {
            let on = shown_on(cx, def.on);
            cx.error(u.file, u.range, format!("`{}` is a fact {on}, and this is a `{shown}`", def.name), None);
            continue;
        }
        for d in &def.depends {
            let Depends::Path(i) = d else { continue };
            let Some(Value::Text(path)) = u.named.args.get(*i) else { continue };
            let first = path.split('.').next().unwrap_or_default().to_string();
            if field(cx, u.ty, &first) == Some(false) {
                cx.error(u.file, u.range, format!("`{shown}` has no field `{first}`"), None);
            } else if changing(cx, u.ty, &first) {
                let what = format!(
                    "`{}` depends on `{first}`, a `var` field, which can change once the fact is given",
                    def.name
                );
                cx.error(u.file, u.range, what, Some("a fact rests on fields that do not change".into()));
            }
        }
    }
    if !cx.hir.param_facts.is_empty() || !cx.hir.ret_facts.is_empty() {
        inherited(cx);
    }
}

/// Whether `name` is a `var` field of the class `t`, seen by every holder of
/// an object.
fn changing(cx: &Cx, t: Ty, name: &str) -> bool {
    let Some((adt, _)) = cx.hir.adt_of(t) else { return false };
    let def = &cx.hir.adts[adt.0 as usize];
    def.kind == AdtKind::Class && def.fields.iter().any(|f| f.name == name && f.mutable)
}

/// Whether the type `t` has the field `name`; `None` when it has no fields
/// to look at.
fn field(cx: &Cx, t: Ty, name: &str) -> Option<bool> {
    let (adt, _) = cx.hir.adt_of(t)?;
    Some(cx.hir.adts[adt.0 as usize].fields.iter().any(|f| f.name == name))
}

/// A member is called through the one it stands for: it needs no fact that
/// one does not ask for, and gives those it promises.
fn inherited(cx: &mut Cx) {
    let mut pairs: Vec<(FuncId, FuncId)> = cx.hir.overrides.iter().map(|(f, g)| (*f, *g)).collect();
    let impls = cx.hir.adts.iter().flat_map(|a| &a.impls).chain(cx.hir.builtin_impls.iter().map(|b| &b.1));
    for i in impls {
        let members = &cx.hir.traits[i.trait_ref.trait_.0 as usize].members;
        pairs.extend(i.funcs.iter().zip(members).map(|(f, m)| (*f, m.func)));
    }
    pairs.retain(|(f, g)| f != g);
    pairs.sort_by_key(|(f, g)| (f.0, g.0));
    pairs.dedup();
    for (f, of) in pairs {
        let (me, up) = (cx.hir.funcs[f.0 as usize].clone(), cx.hir.funcs[of.0 as usize].name.clone());
        let names: Vec<String> = me.params.iter().map(|p| p.name.clone()).collect();
        let none = Tags::default();
        let called = "what it is called on".to_string();
        let places = names.iter().map(|n| format!("`{n}`")).enumerate().chain([(RECEIVER_FACTS, called)]);
        for (i, place) in places {
            let Some(mine) = cx.hir.param_facts.get(&(f, i)) else { continue };
            let theirs = cx.hir.param_facts.get(&(of, i)).unwrap_or(&none);
            if let Some((fact, _)) = theirs.missing(mine) {
                let fact = cx.hir.show_fact(&fact, &names);
                let what = format!("`{}` needs `{fact}` on {place}, which `{up}` does not ask for", me.name);
                let help = format!("name the fact in `{up}` too: it is what callers see");
                cx.error(me.span.file, me.span.range, what, Some(help));
            }
        }
        let Some(theirs) = cx.hir.ret_facts.get(&of) else { continue };
        // What the compiler writes for a trait gives what the trait says.
        if !matches!(cx.sources[f.0 as usize], crate::collect::Source::Fun { .. }) {
            continue;
        }
        if let Some((fact, _)) = cx.hir.ret_facts.get(&f).unwrap_or(&none).missing(theirs) {
            let fact = cx.hir.show_fact(&fact, &names);
            let what = format!("`{up}` gives `{fact}`, which the result type of `{}` does not name", me.name);
            cx.error(me.span.file, me.span.range, what, Some("write the same facts in its result type".into()));
        }
    }
}
