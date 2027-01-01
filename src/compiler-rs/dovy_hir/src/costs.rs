// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! What the language makes a function do that its text does not show
//! (chapter 33.1): the report `dovy check --costs NAME`, and `@NoCopy`,
//! which refuses the copy of a buffer that the program did not write.
//!
//! Both rest on one question: where is the buffer of a collection or a
//! string *held once*? The rule is the specification's, not an
//! optimizer's, so that every compiler gives the same answers. This
//! module only answers it:
//!
//! 1. [`Graph`]: each body becomes a graph of the few steps that matter,
//!    in the order they run: a place is assigned, something else comes to
//!    hold it, an operation changes it, it is passed as `inout`, returned.
//!    It is built once and names the functions called, not their answers.
//! 2. Three answers per function, each the least fixed point over the
//!    calls: which parameters it may keep, whether it returns a fresh
//!    buffer, which `inout` parameters it keeps held once.
//! 3. The state of every place at every step, forward over the graph.
//! 4. Whether a function may copy a buffer, and why.
//!
//! The report is written by `costs_report.rs`. The compiler written in
//! Dovy has the same pass (`src/compiler/src/check/costs.dovy`).

use std::collections::{BTreeMap, BTreeSet, HashMap};

use crate::{
    AdtId, AdtKind, Annotated, BinOp, Body, Builtin, Diagnostic, ExprId, ExprKind, FuncDef, FuncId, FuncKind, Hir,
    InterpPart, Lit, LocalId, ParamId, PatId, PatKind, Span, Stmt, Ty, TyTable,
};

/// A local, or a field of a place that is a value.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(crate) struct Place {
    pub local: LocalId,
    pub path: Vec<usize>,
}

/// Which buffers of a new value nothing else holds.
#[derive(Debug, Clone)]
pub(crate) enum Fresh {
    No,
    All,
    /// All of them when each of these functions returns a fresh buffer.
    If(Vec<FuncId>),
    /// Field by field.
    Fields(Vec<(usize, Fresh)>),
    /// Those that every one of these leaves so.
    Both(Vec<Fresh>),
    /// Those this place has held once: a local whose block ended with it.
    Moved(Place),
}

/// What an expression gives.
#[derive(Debug, Clone)]
struct Given {
    /// The places whose buffers it may hold.
    carry: Vec<Place>,
    /// The place it is, when it is one.
    direct: Option<Place>,
    fresh: Fresh,
}

impl Given {
    fn new(fresh: Fresh) -> Given {
        Given { carry: Vec::new(), direct: None, fresh }
    }
}

/// An `inout` argument: the place, when it is one, and its parameter
/// (counting `self` first).
#[derive(Debug, Clone)]
pub(crate) struct Lent {
    pub place: Option<Place>,
    pub param: usize,
    pub ty: Ty,
    /// How it is written.
    pub text: String,
    /// Another argument of the call holds it too, or a loop goes over it.
    pub held: bool,
}

/// Who holds a place.
#[derive(Debug, Clone)]
pub(crate) enum Holder {
    /// A local it was assigned to.
    Local(LocalId),
    /// A parameter that may keep it: only when one of these does.
    Param(Vec<FuncId>, usize),
    /// Anything else, in words.
    Other(String),
}

#[derive(Debug, Clone)]
pub(crate) enum Step {
    Nothing,
    Read(LocalId),
    /// The place takes a new value.
    Set(Place, Ty, Fresh, String),
    /// The place's buffer has a holder; for certain only when what is held
    /// is the place itself.
    Hold(Place, Holder, bool),
    /// A `var` a lambda captures: the lambda may give its buffer to
    /// anything, whenever it runs.
    Seal(LocalId),
    /// A built-in operation writes the buffer.
    Change(Change),
    Call(Call),
    /// A call of a function value that is not known.
    Unknown,
    Return(Option<Given_>),
}

/// The part of [`Given`] a `return` needs.
#[derive(Debug, Clone)]
pub(crate) struct Given_ {
    direct: Option<Place>,
    fresh: Fresh,
    ty: Ty,
}

#[derive(Debug, Clone)]
pub(crate) struct Change {
    pub place: Option<Place>,
    /// How the place is written, and why it is never known to be held
    /// once when it is not one.
    pub text: String,
    pub why: String,
    pub ty: Ty,
    /// It writes on every run, rather than only when there is something to do.
    pub always: bool,
    /// It leaves the buffer held once whatever it was.
    pub leaves: bool,
    /// It may need more room.
    pub grows: bool,
    /// A `for` goes over the place around it.
    pub looped: bool,
}

#[derive(Debug, Clone)]
pub(crate) struct Call {
    pub targets: Vec<FuncId>,
    pub lent: Vec<Lent>,
}

pub(crate) struct Node {
    pub step: Step,
    pub span: Span,
    pub next: Vec<usize>,
}

/// What a place is at one step. Absent from the map: possibly shared
/// since the function was entered.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum State {
    Once,
    /// The step where a local came to hold it.
    Shared(usize),
    /// Possibly shared, by the first step that made it so.
    Maybe(usize),
    /// A `var` a lambda captured: for good.
    Sealed(usize),
}

pub(crate) type States = BTreeMap<Place, State>;

/// One body, or the lambdas in it, as steps.
#[derive(Default)]
pub(crate) struct Graph {
    pub nodes: Vec<Node>,
    /// Where the function starts, then each lambda.
    entries: Vec<usize>,
    /// Which steps are of a lambda.
    lambda: Vec<bool>,
    /// The locals another may take its buffer from: `(from, to)`.
    flows: Vec<(LocalId, LocalId)>,
    /// The locals whose value is stored, returned or captured here.
    kept: Vec<LocalId>,
    /// ... or given to a parameter of these.
    given: Vec<(LocalId, Vec<FuncId>, usize)>,
    /// The parameters called as functions, here or by a function they are
    /// given to.
    calls_param: BTreeSet<usize>,
    gives_param: Vec<(usize, Vec<FuncId>, usize)>,
    /// Function values that are not known given to a parameter.
    gives_unknown: Vec<(usize, Vec<FuncId>, usize)>,
    /// The step of each expression that has one of its own, for the report.
    pub at: HashMap<ExprId, usize>,
}

impl Graph {
    /// The locals that something may still read after each step.
    pub fn live(&self) -> Vec<BTreeSet<LocalId>> {
        let mut after: Vec<BTreeSet<LocalId>> = vec![BTreeSet::new(); self.nodes.len()];
        loop {
            let mut changed = false;
            for n in (0..self.nodes.len()).rev() {
                let mut now = BTreeSet::new();
                for m in &self.nodes[n].next {
                    now.extend(after[*m].iter().copied());
                    if let Step::Read(l) = self.nodes[*m].step {
                        now.insert(l);
                    }
                }
                if now.len() != after[n].len() {
                    after[n] = now;
                    changed = true;
                }
            }
            if !changed {
                return after;
            }
        }
    }
}

/// The text of the files checked, for the lines the messages name.
pub(crate) struct Files(Vec<String>);

impl Files {
    pub fn new(parses: &[dovy_syntax::Parse]) -> Files {
        Files(parses.iter().map(|p| p.syntax().text().to_string()).collect())
    }

    /// The line a span starts on, from 1.
    pub fn line(&self, span: Span) -> usize {
        let text = self.0.get(span.file).map_or("", |t| t.as_str());
        let at = (u32::from(span.range.start()) as usize).min(text.len());
        text.as_bytes()[..at].iter().filter(|b| **b == b'\n').count() + 1
    }

    /// Whether a place is in the text of the program: what an annotation
    /// makes stands after it.
    pub fn written(&self, span: Span) -> bool {
        self.0.get(span.file).is_some_and(|t| (u32::from(span.range.start()) as usize) < t.len())
    }

    /// The text of a line, without the space around it.
    pub fn text(&self, file: usize, line: usize) -> &str {
        self.0.get(file).and_then(|t| t.lines().nth(line - 1)).map_or("", str::trim)
    }
}

/// Why a function may copy: the text, or the function called.
#[derive(Debug, Clone)]
pub(crate) enum Why {
    Here { what: String, span: Span },
    Via(FuncId, usize),
}

/// The entry of a function: its `inout` parameters held once, or not known.
pub(crate) const ONCE: usize = 0;
pub(crate) const UNKNOWN: usize = 1;

pub(crate) struct Costs<'a> {
    pub hir: &'a Hir,
    /// Where each line of each file starts.
    pub files: &'a Files,
    pub tys: TyTable,
    pub graphs: BTreeMap<FuncId, Graph>,
    /// The members of each trait or `open` class a call may run instead.
    replaced: HashMap<FuncId, Vec<FuncId>>,
    keeps: BTreeSet<(FuncId, usize)>,
    opens: BTreeSet<(FuncId, usize)>,
    fresh: BTreeSet<FuncId>,
    keeps_once: BTreeSet<(FuncId, usize)>,
    copies: BTreeMap<(FuncId, usize), Why>,
}

/// The functions marked `@NoCopy`, and those that implement or replace a
/// member that is: they are held to it too.
pub fn no_copy(hir: &Hir) -> std::collections::HashSet<FuncId> {
    held_to(hir, "NoCopy")
}

/// The functions marked with the prelude's annotation `name`, and those
/// that implement or replace one.
pub(crate) fn held_to(hir: &Hir, name: &str) -> std::collections::HashSet<FuncId> {
    let marked = hir.annotations.iter().filter(|u| hir.builtin_name_of(u.ann) == Some(name));
    held_from(
        hir,
        marked
            .filter_map(|u| match u.owner {
                Annotated::Func(f) => Some(f),
                _ => None,
            })
            .collect(),
    )
}

/// `out`, with the functions that implement or replace one of them.
pub(crate) fn held_from(hir: &Hir, mut out: std::collections::HashSet<FuncId>) -> std::collections::HashSet<FuncId> {
    if out.is_empty() {
        return out;
    }
    loop {
        let before = out.len();
        for a in &hir.adts {
            for imp in &a.impls {
                for (m, f) in hir.traits[imp.trait_ref.trait_.0 as usize].members.iter().zip(&imp.funcs) {
                    if out.contains(&m.func) {
                        out.insert(*f);
                    }
                }
            }
        }
        for (_, imp) in &hir.builtin_impls {
            for (m, f) in hir.traits[imp.trait_ref.trait_.0 as usize].members.iter().zip(&imp.funcs) {
                if out.contains(&m.func) {
                    out.insert(*f);
                }
            }
        }
        for (f, of) in &hir.overrides {
            if out.contains(of) {
                out.insert(*f);
            }
        }
        if out.len() == before {
            return out;
        }
    }
}

/// `@NoCopy` proved, over the whole program.
pub(crate) fn check(hir: &Hir, files: &Files, diags: &mut Vec<Diagnostic>) {
    if hir.no_copy.is_empty() {
        return;
    }
    let marked = |f: FuncId| hir.has_builtin(Annotated::Func(f), "NoCopy");
    // A member is marked only where a call through the trait knows it.
    for a in &hir.adts {
        for imp in &a.impls {
            let t = &hir.traits[imp.trait_ref.trait_.0 as usize];
            for (m, f) in t.members.iter().zip(&imp.funcs) {
                if marked(*f) && !hir.no_copy.contains(&m.func) && *f != m.func {
                    unmarked(hir, *f, m.func, "implements", diags);
                }
            }
        }
    }
    let mut over: Vec<(FuncId, FuncId)> = hir.overrides.iter().map(|(a, b)| (*a, *b)).collect();
    over.sort();
    for (f, of) in over {
        if marked(f) && !hir.no_copy.contains(&of) {
            unmarked(hir, f, of, "replaces", diags);
        }
    }
    let mut roots: Vec<FuncId> = hir.no_copy.iter().copied().filter(|f| body_of(hir, *f).is_some()).collect();
    roots.sort_by_key(|f| f.0);
    let costs = Costs::new(hir, files, &roots);
    for f in roots {
        let Some((what, path)) = costs.breach(f, ONCE) else { continue };
        let def = &hir.funcs[f.0 as usize];
        let last = &hir.funcs[path[path.len() - 1].0 as usize].name;
        let who = if path.len() == 1 { "it ".to_string() } else { format!("`{last}` ") };
        let through = match path.len() {
            0..=2 => String::new(),
            _ => {
                let names: Vec<&str> = path.iter().map(|g| hir.funcs[g.0 as usize].name.as_str()).collect();
                format!(" ({})", names.join(" → "))
            }
        };
        diags.push(Diagnostic {
            file: def.span.file,
            range: def.span.range,
            message: format!("`{}` is `@NoCopy`, but {who}{what}{through}", def.name),
            help: Some("write the copy where it is meant, `xs.copy()`, or remove `@NoCopy`".into()),
        });
    }
}

/// Whether each of `funcs` may copy a buffer that `@NoCopy` would refuse,
/// as `dovy check --compatibility` compares it (33.5): `never copies`, or
/// `may copy` with the reason.
pub(crate) fn lines(hir: &Hir, files: &Files, funcs: &[FuncId]) -> Vec<String> {
    let costs = Costs::new(hir, files, funcs);
    let line = |f: &FuncId| {
        let Some((what, path)) = costs.breach(*f, ONCE) else { return "never copies a buffer".to_string() };
        let what = if what.starts_with("may ") { what } else { format!("may copy a buffer: it {what}") };
        let names: Vec<&str> = path.iter().map(|g| hir.funcs[g.0 as usize].name.as_str()).collect();
        if names.len() == 1 { what } else { format!("{what} ({})", names.join(" → ")) }
    };
    funcs.iter().map(line).collect()
}

fn unmarked(hir: &Hir, f: FuncId, of: FuncId, how: &str, diags: &mut Vec<Diagnostic>) {
    let def = &hir.funcs[f.0 as usize];
    let other = &hir.funcs[of.0 as usize].name;
    let d = Diagnostic {
        file: def.span.file,
        range: def.span.range,
        message: format!("`{}` is `@NoCopy`, but `{other}`, which it {how}, is not", def.name),
        help: Some(format!("mark `{other}` too: a call through it must know that its `inout` arguments are held once")),
    };
    if !diags.iter().any(|o| o.message == d.message && o.range == d.range) {
        diags.push(d);
    }
}

/// The body of a function written in Dovy: not of an intrinsic, a C
/// function or a member without one.
pub(crate) fn body_of(hir: &Hir, f: FuncId) -> Option<(&Body, ExprId)> {
    let body = hir.funcs[f.0 as usize].body.as_ref()?;
    let root = body.root?;
    (!matches!(body.expr(root).kind, ExprKind::Builtin(Builtin::Intrinsic, _))).then_some((body, root))
}

/// Whether the compiler itself gives `f`'s body.
pub(crate) fn intrinsic(hir: &Hir, f: FuncId) -> bool {
    hir.funcs[f.0 as usize].body.is_some() && body_of(hir, f).is_none()
}

/// The function's parameters with `self` first, when it has one.
fn self_count(def: &FuncDef) -> usize {
    usize::from(def.body.as_ref().is_some_and(|b| b.params.first().is_some_and(|p| b.local(*p).is_self)))
}

/// Whether `f` is the `copy()` of a list, a map or a set.
fn copies(hir: &Hir, f: FuncId) -> bool {
    let def = &hir.funcs[f.0 as usize];
    matches!(def.kind, FuncKind::Method { adt, .. } if [hir.list, hir.map, hir.set].contains(&Some(adt)))
        && def.span.file + 1 == hir.file_packages.len()
        && def.name.ends_with(".copy")
}

/// The field whose value `l` is a copy of, when the compiler changes the
/// copy and then gives it back whole: a field with a guard (chapter 4.4),
/// or whose type has a rule.
pub(crate) fn copied_field(body: &Body, l: LocalId) -> Option<ExprId> {
    if !body.local(l).name.starts_with('<') {
        return None;
    }
    let lets = body.exprs.iter().filter_map(|e| match &e.kind {
        ExprKind::Block { stmts, .. } => Some(stmts),
        _ => None,
    });
    lets.flatten().find_map(|s| match s {
        Stmt::Let { local, init: Some(i) } if *local == l => {
            matches!(body.expr(*i).kind, ExprKind::Field { .. }).then_some(*i)
        }
        _ => None,
    })
}

/// What a built-in operation of a collection does to its buffer: whether
/// it always writes, whether it leaves the buffer held once whatever it
/// was, and whether it may need more room. `None` for a function that is
/// not one: a `mut fun` of `List`, `Map` or `Set`.
pub(crate) fn operation(hir: &Hir, f: FuncId) -> Option<(bool, bool, bool)> {
    let def = &hir.funcs[f.0 as usize];
    let FuncKind::Method { adt, mutates: true } = def.kind else { return None };
    let name = def.name.rsplit('.').next().unwrap_or("");
    // An extension of one is a function like any other.
    if def.span.file + 1 != hir.file_packages.len() {
        return None;
    }
    if Some(adt) == hir.list {
        return Some(match name {
            "reserveExtra" | "add" | "include" | "insert" => (true, true, true),
            "set" | "swap" => (true, true, false),
            "addAll" | "reserve" | "__addCopies" | "__addUnset" => (false, false, true),
            _ => (false, false, false),
        });
    }
    // A map writes only the part of its storage that an entry needs.
    if Some(adt) == hir.map {
        return Some(match name {
            "set" | "include" | "update" => (true, false, true),
            _ => (false, false, false),
        });
    }
    if Some(adt) == hir.set {
        return Some((false, false, matches!(name, "add" | "include")));
    }
    None
}

impl<'a> Costs<'a> {
    /// The answers for `roots` and every function they may call.
    pub fn new(hir: &'a Hir, files: &'a Files, roots: &[FuncId]) -> Costs<'a> {
        let mut replaced: HashMap<FuncId, Vec<FuncId>> = HashMap::new();
        for (f, of) in &hir.overrides {
            replaced.entry(*of).or_default().push(*f);
        }
        let mut c = Costs {
            hir,
            files,
            tys: hir.tys.clone(),
            graphs: BTreeMap::new(),
            replaced,
            keeps: BTreeSet::new(),
            opens: BTreeSet::new(),
            fresh: BTreeSet::new(),
            keeps_once: BTreeSet::new(),
            copies: BTreeMap::new(),
        };
        let mut queue: Vec<FuncId> = roots.to_vec();
        while let Some(f) = queue.pop() {
            if c.graphs.contains_key(&f) || body_of(hir, f).is_none() {
                continue;
            }
            let (graph, calls) = Build::graph(&mut c, f);
            c.graphs.insert(f, graph);
            queue.extend(calls);
        }
        c.solve_keeps();
        c.solve_fresh();
        c.solve_copies();
        c
    }

    fn def(&self, f: FuncId) -> &'a FuncDef {
        &self.hir.funcs[f.0 as usize]
    }

    /// The functions a call may run.
    pub fn targets(&self, f: FuncId, receiver: Option<Ty>, direct: bool) -> Vec<FuncId> {
        let mut out = vec![f];
        if let FuncKind::Trait { trait_, index } = self.def(f).kind {
            if let Some((a, _)) = receiver.and_then(|t| self.hir.adt_of(t)) {
                let imp = self.hir.adts[a.0 as usize].impls.iter().find(|i| i.trait_ref.trait_ == trait_);
                if let Some(own) = imp.and_then(|i| i.funcs.get(index)) {
                    out = vec![*own];
                }
            }
            if out == [f] && !direct {
                for a in &self.hir.adts {
                    for imp in a.impls.iter().filter(|i| i.trait_ref.trait_ == trait_) {
                        out.extend(imp.funcs.get(index).copied());
                    }
                }
                for (_, imp) in self.hir.builtin_impls.iter().filter(|(_, i)| i.trait_ref.trait_ == trait_) {
                    out.extend(imp.funcs.get(index).copied());
                }
            }
        }
        // A member without a body is not what runs, when something is.
        if out.len() > 1 && body_of(self.hir, f).is_none() {
            out.remove(0);
        }
        if !direct {
            let mut i = 0;
            while i < out.len() {
                for g in self.replaced.get(&out[i]).into_iter().flatten() {
                    if !out.contains(g) {
                        out.push(*g);
                    }
                }
                i += 1;
            }
        }
        out.sort_by_key(|f| f.0);
        out.dedup();
        out
    }

    /// The places inside a value of type `ty` that are a buffer: a list or
    /// a string, itself or in the fields of values. `None` when a type
    /// parameter hides what is there.
    pub fn leaves(&mut self, ty: Ty) -> Option<Vec<Vec<usize>>> {
        let mut out = Vec::new();
        let known = self.leaves_into(ty, false, &mut Vec::new(), &mut out);
        known.then_some(out)
    }

    /// The buffers a call of a `@NoCopy` function makes held once in an
    /// `inout` argument: the lists that are always there. A string has no
    /// operation for it but making another, and a list that may be null is
    /// left as it is.
    fn entry(&mut self, p: &Place, ty: Ty) -> Vec<Place> {
        let mut out = Vec::new();
        self.leaves_into(ty, true, &mut Vec::new(), &mut out);
        under(p, out)
    }

    fn leaves_into(&mut self, ty: Ty, entry: bool, at: &mut Vec<usize>, out: &mut Vec<Vec<usize>>) -> bool {
        match ty {
            Ty::Str | Ty::Nullable(_) if entry => true,
            Ty::Str => {
                out.push(at.clone());
                true
            }
            Ty::Nullable(_) => {
                let inner = self.tys.inner(ty).unwrap();
                self.leaves_into(inner, entry, at, out)
            }
            // What it holds is not known here: one buffer stands for all.
            Ty::Param(_) => {
                out.push(at.clone());
                false
            }
            Ty::Adt(_) | Ty::App(_) => {
                let Some((adt, args)) = self.tys.adt_of(ty).map(|(a, x)| (a, x.to_vec())) else { return true };
                if Some(adt) == self.hir.list {
                    out.push(at.clone());
                    return true;
                }
                let def = &self.hir.adts[adt.0 as usize];
                if def.kind != AdtKind::Value || at.len() > 8 {
                    return true;
                }
                let subst: Vec<(ParamId, Ty)> = def.generics.iter().copied().zip(args).collect();
                let mut known = true;
                for (i, f) in def.fields.iter().enumerate() {
                    let t = self.tys.subst(f.ty, &subst);
                    at.push(i);
                    known &= self.leaves_into(t, entry, at, out);
                    at.pop();
                }
                known
            }
            _ => true,
        }
    }

    fn places(&mut self, p: &Place, ty: Ty) -> Vec<Place> {
        let mut out = Vec::new();
        self.leaves_into(ty, false, &mut Vec::new(), &mut out);
        under(p, out)
    }

    fn is_fresh(&self, s: &States, fresh: &Fresh, leaf: &[usize]) -> bool {
        match fresh {
            Fresh::No => false,
            Fresh::All => true,
            Fresh::If(fs) => fs.iter().all(|f| self.fresh.contains(f)),
            Fresh::Fields(fields) => match leaf.split_first() {
                Some((i, rest)) => fields.iter().any(|(k, f)| k == i && self.is_fresh(s, f, rest)),
                None => false,
            },
            Fresh::Both(all) => all.iter().all(|f| self.is_fresh(s, f, leaf)),
            Fresh::Moved(p) => {
                let q = Place { local: p.local, path: p.path.iter().chain(leaf).copied().collect() };
                self.lookup(s, &q) == Some(State::Once)
            }
        }
    }

    /// Whether one of `targets` may keep its parameter `param`.
    pub fn may_keep(&self, targets: &[FuncId], param: usize) -> bool {
        targets.iter().any(|g| {
            // What it returns is its own, whatever its body starts from.
            if copies(self.hir, *g) {
                return false;
            }
            if self.graphs.contains_key(g) {
                return self.keeps.contains(&(*g, param));
            }
            let def = self.def(*g);
            if self.hir.foreign.contains(g) {
                return false;
            }
            // An intrinsic keeps what it stores as an element, whose type is
            // a type parameter; it only reads the lists it is given. A
            // member without a body is not what runs.
            if def.body.as_ref().is_some_and(|b| b.root.is_some()) {
                let own = self_count(def);
                return param >= own && matches!(def.params.get(param - own).map(|p| p.ty), Some(Ty::Param(_)));
            }
            targets.len() == 1
        })
    }

    fn solve_keeps(&mut self) {
        loop {
            let before = (self.keeps.len(), self.opens.len());
            for (f, g) in &self.graphs {
                let (body, _) = body_of(self.hir, *f).unwrap();
                for (i, p) in body.params.iter().enumerate() {
                    if self.keeps.contains(&(*f, i)) {
                        continue;
                    }
                    let mut from = BTreeSet::from([*p]);
                    loop {
                        let n = from.len();
                        from.extend(
                            g.flows.iter().filter(|(a, _)| from.contains(a)).map(|(_, b)| *b).collect::<Vec<_>>(),
                        );
                        if from.len() == n {
                            break;
                        }
                    }
                    if g.kept.iter().any(|l| from.contains(l))
                        || g.given.iter().any(|(l, to, k)| from.contains(l) && self.may_keep(to, *k))
                    {
                        self.keeps.insert((*f, i));
                    }
                }
                for i in &g.calls_param {
                    self.opens.insert((*f, *i));
                }
                for (i, to, k) in &g.gives_param {
                    if to.iter().any(|t| self.opens.contains(&(*t, *k))) {
                        self.opens.insert((*f, *i));
                    }
                }
            }
            if (self.keeps.len(), self.opens.len()) == before {
                return;
            }
        }
    }

    /// The states before every step of `f`, entered as `mode` says.
    pub fn states(&mut self, f: FuncId, mode: usize) -> Vec<Option<States>> {
        let (body, _) = body_of(self.hir, f).unwrap();
        let mut start = States::new();
        if mode == ONCE {
            for (i, p) in body.params.iter().enumerate() {
                if self.is_inout(f, i) {
                    let ty = body.local(*p).ty;
                    for q in self.entry(&Place { local: *p, path: Vec::new() }, ty) {
                        start.insert(q, State::Once);
                    }
                }
            }
        }
        let graph = self.graphs.remove(&f).unwrap();
        let mut at: Vec<Option<States>> = vec![None; graph.nodes.len()];
        let mut queue = std::collections::VecDeque::new();
        for (k, e) in graph.entries.iter().enumerate() {
            at[*e] = Some(if k == 0 { start.clone() } else { States::new() });
            queue.push_back(*e);
        }
        while let Some(n) = queue.pop_front() {
            let mut s = at[n].clone().unwrap();
            self.step(&graph, n, &mut s);
            for t in &graph.nodes[n].next {
                let merged = match &at[*t] {
                    None => s.clone(),
                    Some(old) => join(old, &s),
                };
                if at[*t].as_ref() != Some(&merged) {
                    at[*t] = Some(merged);
                    if !queue.contains(t) {
                        queue.push_back(*t);
                    }
                }
            }
        }
        self.graphs.insert(f, graph);
        at
    }

    /// Whether parameter `i` of `f`, `self` first, is the caller's storage.
    fn is_inout(&self, f: FuncId, i: usize) -> bool {
        let def = self.def(f);
        let own = self_count(def);
        if i < own {
            return match def.kind {
                FuncKind::Method { adt, mutates: true } => self.hir.adts[adt.0 as usize].kind.is_value(),
                FuncKind::Trait { trait_, index } => {
                    self.hir.traits[trait_.0 as usize].members.get(index).is_some_and(|m| m.mutates)
                }
                _ => false,
            };
        }
        def.params.get(i - own).is_some_and(|p| p.inout)
    }

    /// Whether `f` leaves its `inout` parameter held once when it was: the
    /// operations of the collections all do.
    fn keeps_held(&self, f: FuncId, param: usize) -> bool {
        self.keeps_once.contains(&(f, param)) || (param == 0 && operation(self.hir, f).is_some())
    }

    /// What step `n` does to the states.
    fn step(&mut self, graph: &Graph, n: usize, s: &mut States) {
        match &graph.nodes[n].step {
            Step::Nothing | Step::Read(_) | Step::Unknown | Step::Return(_) => {}
            Step::Set(p, ty, fresh, _) => {
                for q in self.places(p, *ty) {
                    if self.sealed(s, &q) {
                        continue;
                    }
                    let now = self.is_fresh(s, fresh, &q.path[p.path.len()..]);
                    s.insert(q, if now { State::Once } else { State::Maybe(n) });
                }
            }
            Step::Hold(p, holder, sure) => {
                if matches!(holder, Holder::Param(to, k) if !self.may_keep(to, *k)) {
                    return;
                }
                let new = if *sure && matches!(holder, Holder::Local(_)) { State::Shared(n) } else { State::Maybe(n) };
                for (q, v) in s.iter_mut() {
                    if q.local == p.local
                        && (q.path.starts_with(&p.path) || p.path.starts_with(&q.path))
                        && !matches!(v, State::Sealed(_))
                    {
                        *v = new;
                    }
                }
                // A place the function was given, not known until now.
                if s.get(p).is_none() {
                    s.insert(p.clone(), new);
                }
            }
            Step::Seal(l) => {
                for (q, v) in s.iter_mut() {
                    if q.local == *l {
                        *v = State::Sealed(n);
                    }
                }
                s.entry(Place { local: *l, path: Vec::new() }).or_insert(State::Sealed(n));
            }
            Step::Change(c) => {
                if let (Some(p), true) = (&c.place, c.leaves) {
                    for q in self.places(p, c.ty) {
                        if !self.sealed(s, &q) {
                            s.insert(q, State::Once);
                        }
                    }
                } else if let Some(p) = &c.place {
                    // What was shared may now be its own, or not.
                    for q in self.places(p, c.ty) {
                        if let Some(v @ State::Shared(_)) = s.get_mut(&q) {
                            *v = State::Maybe(n);
                        }
                    }
                }
            }
            Step::Call(c) => {
                for l in &c.lent {
                    let Some(p) = &l.place else { continue };
                    let keeps = c.targets.iter().all(|g| self.keeps_held(*g, l.param));
                    let made = c.targets.iter().any(|g| self.hir.no_copy.contains(g));
                    let entry = self.entry(p, l.ty);
                    for q in self.places(p, l.ty) {
                        let made = made && entry.contains(&q);
                        match s.get(&q) {
                            _ if self.sealed(s, &q) => {}
                            Some(State::Once) if keeps && !l.held => {}
                            _ if keeps && made => {
                                s.insert(q, State::Once);
                            }
                            _ => {
                                s.insert(q, State::Maybe(n));
                            }
                        }
                    }
                }
            }
        }
    }

    /// The worst state among the buffers of `p`; `None` when it has none.
    pub fn state(&mut self, s: &States, p: &Place, ty: Ty) -> Option<Option<State>> {
        let places = self.places(p, ty);
        if places.is_empty() {
            return None;
        }
        let mut worst = State::Once;
        for q in places {
            match self.lookup(s, &q) {
                None => return Some(None),
                Some(v) => worst = worst.max(v),
            }
        }
        Some(Some(worst))
    }

    fn lookup(&self, s: &States, q: &Place) -> Option<State> {
        if let Some(v) = s.get(q) {
            return Some(*v);
        }
        // Known of the whole value only.
        (0..q.path.len()).find_map(|n| s.get(&Place { local: q.local, path: q.path[..n].to_vec() }).copied())
    }

    fn sealed(&self, s: &States, q: &Place) -> bool {
        matches!(self.lookup(s, q), Some(State::Sealed(_)))
    }

    fn once(&mut self, s: &States, p: &Option<Place>, ty: Ty) -> bool {
        let Some(p) = p else { return false };
        matches!(self.state(s, p, ty), None | Some(Some(State::Once)))
    }

    /// Whether an `inout` argument is as a `@NoCopy` function takes it.
    pub fn ready(&mut self, s: &States, l: &Lent) -> bool {
        if l.held {
            return false;
        }
        match &l.place {
            Some(p) => self.entry(p, l.ty).iter().all(|q| self.lookup(s, q) == Some(State::Once)),
            // Not a place: nothing to copy when it has no buffer.
            None => self.entry(&Place { local: LocalId(0), path: Vec::new() }, l.ty).is_empty(),
        }
    }

    fn solve_fresh(&mut self) {
        let funcs: Vec<FuncId> = self.graphs.keys().copied().collect();
        loop {
            let mut changed = false;
            for f in &funcs {
                let (body, _) = body_of(self.hir, *f).unwrap();
                let inout: Vec<usize> = (0..body.params.len())
                    .filter(|i| self.is_inout(*f, *i) && !self.keeps_once.contains(&(*f, *i)))
                    .collect();
                let ret = self.def(*f).ret;
                let leaves = self.leaves(ret).filter(|l| !l.is_empty() && !self.hir.lazy_lets.contains_key(f));
                let ask = leaves.is_some() && !self.fresh.contains(f);
                if inout.is_empty() && !ask {
                    continue;
                }
                let states = self.states(*f, ONCE);
                let mut fresh = ask;
                let mut once = vec![true; inout.len()];
                let count = self.graphs[f].nodes.len();
                for n in 0..count {
                    let node = &self.graphs[f].nodes[n];
                    let (Step::Return(given), Some(s)) = (&node.step, &states[n]) else { continue };
                    if self.graphs[f].lambda[n] {
                        continue;
                    }
                    let given = given.clone();
                    for (k, i) in inout.iter().enumerate() {
                        let p = body.params[*i];
                        let entry = self.entry(&Place { local: p, path: Vec::new() }, body.local(p).ty);
                        once[k] &= entry.iter().all(|q| self.lookup(s, q) == Some(State::Once));
                    }
                    if !fresh {
                        continue;
                    }
                    let Some(given) = given else { continue };
                    let own = given.direct.as_ref().is_some_and(|p| {
                        !body.local(p.local).inout && !(body.local(p.local).is_self && self.is_inout(*f, 0))
                    });
                    if own && self.once(s, &given.direct, given.ty) {
                        continue;
                    }
                    fresh = leaves.as_ref().unwrap().iter().all(|l| self.is_fresh(s, &given.fresh, l));
                }
                if fresh && ask {
                    changed |= self.fresh.insert(*f);
                }
                for (k, i) in inout.iter().enumerate() {
                    if once[k] {
                        changed |= self.keeps_once.insert((*f, *i));
                    }
                }
            }
            if !changed {
                return;
            }
        }
    }

    fn solve_copies(&mut self) {
        let funcs: Vec<FuncId> = self.graphs.keys().copied().collect();
        // Each function's own copies, and its calls with the entry each
        // gives: read once, since the states are settled.
        let mut calls: Vec<((FuncId, usize), Vec<(FuncId, usize)>)> = Vec::new();
        for f in funcs.iter().filter(|f| !copies(self.hir, **f)) {
            for mode in [ONCE, UNKNOWN] {
                let states = self.states(*f, mode);
                let graph = self.graphs.remove(f).unwrap();
                let mut to = Vec::new();
                for (n, node) in graph.nodes.iter().enumerate() {
                    let empty = States::new();
                    let s = states[n].as_ref().unwrap_or(&empty);
                    let what = match &node.step {
                        Step::Change(c) if c.looped || !self.once(s, &c.place, c.ty) => {
                            let why = self.reason(*f, &graph, s, c.place.as_ref(), c.ty, c.looped, &c.why);
                            Some(format!("may copy the buffer of {}: {why}", c.text))
                        }
                        Step::Unknown => Some("calls a function value, which may copy anything".to_string()),
                        Step::Call(c) => {
                            let mut bad = None;
                            for l in &c.lent {
                                if bad.is_none() && !self.ready(s, l) {
                                    bad = Some(l.clone());
                                }
                            }
                            let mut what = None;
                            for g in &c.targets {
                                if let (Some(_), Some(l)) = (operation(self.hir, *g), &bad) {
                                    let why = self.reason(*f, &graph, s, l.place.as_ref(), l.ty, l.held, ELEMENT);
                                    what = Some(format!("may copy the buffer of {}: {why}", l.text));
                                    continue;
                                }
                                if let (true, Some(l)) = (self.hir.no_copy.contains(g), &bad) {
                                    let why = self.reason(*f, &graph, s, l.place.as_ref(), l.ty, l.held, ELEMENT);
                                    let name = &self.def(*g).name;
                                    what = Some(format!("may copy the buffer of {} to call `{name}`: {why}", l.text));
                                    continue;
                                }
                                let entry = if bad.is_none() { ONCE } else { UNKNOWN };
                                to.push((*g, entry));
                            }
                            what
                        }
                        _ => None,
                    };
                    if let Some(what) = what {
                        self.copies.entry((*f, mode)).or_insert(Why::Here { what, span: node.span });
                    }
                }
                for (_, to, k) in &graph.gives_unknown {
                    if to.iter().any(|t| self.opens.contains(&(*t, *k))) {
                        let what = "calls a function value, which may copy anything".to_string();
                        let span = self.def(*f).span;
                        self.copies.entry((*f, mode)).or_insert(Why::Here { what, span });
                    }
                }
                self.graphs.insert(*f, graph);
                calls.push(((*f, mode), to));
            }
        }
        loop {
            let mut changed = false;
            for (f, to) in &calls {
                if self.copies.contains_key(f) {
                    continue;
                }
                if let Some((g, m)) = to.iter().find(|t| self.copies.contains_key(t)) {
                    self.copies.insert(*f, Why::Via(*g, *m));
                    changed = true;
                }
            }
            if !changed {
                return;
            }
        }
    }

    /// Why `f` may copy, and the functions on the way there.
    fn breach(&self, f: FuncId, mode: usize) -> Option<(String, Vec<FuncId>)> {
        // A function that calls what it is given does not know what runs.
        if let Some((_, _)) = self.opens.range((f, 0)..=(f, usize::MAX)).next()
            && !self.copies.contains_key(&(f, mode))
        {
            return Some(("calls a function value, which may copy anything".into(), vec![f]));
        }
        let mut path = vec![f];
        let mut at = (f, mode);
        loop {
            match self.copies.get(&at)? {
                Why::Here { what, span } => {
                    // What the compiler wrote has no line to show.
                    let made = self.def(at.0).name.starts_with("__");
                    let near = span.file == self.def(f).span.file && !made;
                    let place = if near { format!(" (line {})", self.files.line(*span)) } else { String::new() };
                    let what = match what.split_once(": ") {
                        Some((a, b)) => format!("{a}{place}: {b}"),
                        None => format!("{what}{place}"),
                    };
                    return Some((what, path));
                }
                Why::Via(g, m) => {
                    at = (*g, *m);
                    path.push(*g);
                }
            }
        }
    }

    /// Whether `p` is the copy of a field that a change is made in, still
    /// held by the field.
    pub fn copy_of_field(&self, body: &Body, graph: &Graph, p: &Place, state: Option<State>) -> bool {
        let changed = match state {
            Some(State::Once) => true,
            Some(State::Shared(n) | State::Maybe(n) | State::Sealed(n)) => {
                matches!(graph.nodes[n].step, Step::Change(_))
            }
            None => false,
        };
        !changed && copied_field(body, p.local).is_some()
    }

    /// Why a place is not known to be held once, in words.
    #[allow(clippy::too_many_arguments)]
    pub fn reason(
        &mut self,
        f: FuncId,
        graph: &Graph,
        s: &States,
        place: Option<&Place>,
        ty: Ty,
        looped: bool,
        otherwise: &str,
    ) -> String {
        let Some(p) = place else { return otherwise.to_string() };
        if looped {
            return "a `for` goes over it".into();
        }
        let (body, _) = body_of(self.hir, f).unwrap();
        let state = self.state(s, p, ty).flatten();
        if self.copy_of_field(body, graph, p, state) {
            return "the field takes its new value whole, so the change is made in a copy".into();
        }
        let sure = matches!(state, Some(State::Shared(_)));
        let n = match state {
            None | Some(State::Once) => {
                let l = body.local(p.local);
                return if body.params.contains(&p.local) || l.is_self {
                    "the caller may hold it".into()
                } else {
                    "it is not known to be held once".into()
                };
            }
            Some(State::Shared(n) | State::Maybe(n) | State::Sealed(n)) => n,
        };
        match &graph.nodes[n].step {
            Step::Hold(_, Holder::Local(l), _) => {
                let holds = if sure { "holds" } else { "may hold" };
                format!("`{}` {holds} it (line {})", body.local(*l).name, self.files.line(graph.nodes[n].span))
            }
            Step::Hold(_, Holder::Param(to, k), _) => {
                let g = to.iter().find(|g| self.may_keep(&[**g], *k)).unwrap_or(&to[0]);
                format!("it is passed to `{}`, which may keep it", self.def(*g).name)
            }
            Step::Hold(_, Holder::Other(what), _) => what.clone(),
            Step::Seal(_) => "a lambda captures it".into(),
            Step::Set(_, _, _, from) => from.clone(),
            Step::Call(c) => format!("`{}` may leave it shared", self.def(c.targets[0]).name),
            Step::Change(_) => "an earlier change may have left it shared".into(),
            _ => "it is not known to be held once".into(),
        }
    }
}

/// The places at `leaves` in `p`.
fn under(p: &Place, leaves: Vec<Vec<usize>>) -> Vec<Place> {
    leaves.into_iter().map(|l| Place { local: p.local, path: p.path.iter().copied().chain(l).collect() }).collect()
}

pub(crate) const ELEMENT: &str = "only a local, a parameter or a field of one is known to be held once";

/// The states where two paths meet.
fn join(a: &States, b: &States) -> States {
    let mut out = States::new();
    for (p, x) in a {
        // Not known on the other path: not known here.
        let v = match (x, b.get(p)) {
            (State::Sealed(n), _) => State::Sealed(*n),
            (_, Some(State::Sealed(n))) => State::Sealed(*n),
            (_, None) => continue,
            (x, Some(y)) if x == y => *x,
            (State::Once, Some(State::Shared(n) | State::Maybe(n)))
            | (State::Shared(n) | State::Maybe(n), Some(State::Once)) => State::Maybe(*n),
            (State::Shared(n) | State::Maybe(n), Some(State::Shared(m) | State::Maybe(m))) => State::Maybe(*n.min(m)),
            (State::Once, Some(State::Once)) => State::Once,
        };
        out.insert(p.clone(), v);
    }
    for (p, y) in b {
        if let (State::Sealed(_), false) = (y, a.contains_key(p)) {
            out.insert(p.clone(), *y);
        }
    }
    out
}

/// Builds the graph of one function.
struct Build<'a, 'b> {
    c: &'b mut Costs<'a>,
    hir: &'a Hir,
    body: &'a Body,
    graph: Graph,
    /// The steps the next one follows.
    from: Vec<usize>,
    /// Each open loop: its head, and the steps its `break`s leave from.
    loops: Vec<(usize, Vec<usize>)>,
    in_lambda: bool,
    /// The places the open `for` loops go over.
    over: Vec<Place>,
    /// The `let`s that are a lambda.
    lambdas: BTreeSet<LocalId>,
    /// The locals whose block ended with their value: it is moved.
    moved: BTreeSet<LocalId>,
    calls: Vec<FuncId>,
}

impl<'a> Build<'a, '_> {
    fn graph(c: &mut Costs<'a>, f: FuncId) -> (Graph, Vec<FuncId>) {
        let hir = c.hir;
        let (body, root) = body_of(hir, f).unwrap();
        let mut b = Build {
            c,
            hir,
            body,
            graph: Graph::default(),
            from: Vec::new(),
            loops: Vec::new(),
            in_lambda: false,
            over: Vec::new(),
            lambdas: BTreeSet::new(),
            moved: BTreeSet::new(),
            calls: Vec::new(),
        };
        b.enter(root);
        let v = b.expr(root);
        b.leave(root, v);
        (b.graph, b.calls)
    }

    /// Starts a function or a lambda.
    fn enter(&mut self, e: ExprId) {
        self.from.clear();
        let n = self.push(Step::Nothing, self.body.expr(e).span);
        self.graph.entries.push(n);
    }

    fn push(&mut self, step: Step, span: Span) -> usize {
        let n = self.graph.nodes.len();
        self.graph.nodes.push(Node { step, span, next: Vec::new() });
        self.graph.lambda.push(self.in_lambda);
        for p in std::mem::take(&mut self.from) {
            self.graph.nodes[p].next.push(n);
        }
        self.from = vec![n];
        n
    }

    /// The value `v` of `e` leaves the function or the lambda.
    fn leave(&mut self, e: ExprId, v: Given) {
        if self.from.is_empty() {
            return;
        }
        if !self.in_lambda {
            self.graph.kept.extend(v.carry.iter().map(|p| p.local));
        }
        let looped = v.direct.as_ref().is_some_and(|p| self.looped(p));
        let direct = if looped { None } else { v.direct };
        let given = Given_ { direct, fresh: v.fresh, ty: self.body.expr(e).ty };
        self.push(Step::Return(Some(given)), self.body.expr(e).span);
        self.from.clear();
    }

    fn looped(&self, p: &Place) -> bool {
        self.over.iter().any(|q| q.local == p.local && (q.path.starts_with(&p.path) || p.path.starts_with(&q.path)))
    }

    /// The value `v` comes to be held by `holder`.
    fn hold(&mut self, v: &Given, holder: Holder, span: Span) {
        // A `var` that holds it may take another value later.
        let sure = v.direct.is_some() && !matches!(holder, Holder::Local(l) if self.body.local(l).mutable);
        for p in &v.carry {
            match &holder {
                Holder::Local(l) => self.graph.flows.push((p.local, *l)),
                Holder::Param(to, k) => self.graph.given.push((p.local, to.clone(), *k)),
                Holder::Other(_) => self.graph.kept.push(p.local),
            }
            if !self.moved.contains(&p.local) {
                self.push(Step::Hold(p.clone(), holder.clone(), sure), span);
            }
        }
    }

    /// The place `e` names, when it is one.
    fn place(&self, e: ExprId) -> Option<Place> {
        match &self.body.expr(e).kind {
            ExprKind::Local(l) => Some(Place { local: *l, path: Vec::new() }),
            ExprKind::Field { base, index } => {
                let (adt, _) = self.hir.adt_of(self.body.expr(*base).ty)?;
                if self.hir.adts[adt.0 as usize].kind != AdtKind::Value {
                    return None;
                }
                let mut p = self.place(*base)?;
                p.path.push(*index);
                Some(p)
            }
            ExprKind::NonNull(x) => self.place(*x),
            _ => None,
        }
    }

    /// Whether `cond` is the test, written nowhere in the program, that a
    /// guarded collection has more elements than its guard takes.
    fn taken_back(&self, cond: ExprId) -> bool {
        let e = self.body.expr(cond);
        e.span.range.is_empty() && matches!(e.kind, ExprKind::Binary(BinOp::Gt, ..))
    }

    /// How a place is written, quoted.
    pub fn text(&self, e: ExprId) -> String {
        match &self.body.expr(e).kind {
            ExprKind::Local(l) => match copied_field(self.body, *l) {
                Some(field) => self.text(field),
                None => format!("`{}`", self.body.local(*l).name),
            },
            ExprKind::Field { base, index } => {
                let name = self
                    .hir
                    .adt_of(self.body.expr(*base).ty)
                    .and_then(|(a, _)| self.hir.adts[a.0 as usize].fields.get(*index))
                    .map_or("?", |f| f.name.as_str());
                match self.text(*base).strip_prefix('`').and_then(|b| b.strip_suffix('`')) {
                    Some(b) if !b.starts_with('<') => format!("`{b}.{name}`"),
                    _ => format!("`{name}`"),
                }
            }
            ExprKind::NonNull(x) => self.text(*x),
            ExprKind::Call { func, receiver: Some(r), .. } if element(self.hir, *func) => {
                format!("an element of {}", self.text(*r))
            }
            _ => "a value".into(),
        }
    }

    /// Why `e`, which is not a place, is never known to be held once.
    fn unplaced(&self, e: ExprId) -> String {
        match &self.body.expr(e).kind {
            ExprKind::Field { base, .. } if self.place(*base).is_none() || self.place(e).is_none() => {
                "a field of an object is never known to be held once".into()
            }
            ExprKind::NonNull(x) => self.unplaced(*x),
            ExprKind::Call { func, .. } if element(self.hir, *func) => {
                "an element of a collection is never known to be held once".into()
            }
            _ => ELEMENT.into(),
        }
    }

    /// Evaluates what comes before the place `e` is written, and marks the
    /// collections it is an element of as changed.
    fn reach(&mut self, e: ExprId) {
        match &self.body.expr(e).kind {
            ExprKind::Local(l) => {
                self.push(Step::Read(*l), self.body.expr(e).span);
            }
            ExprKind::Field { base, .. } => self.reach(*base),
            ExprKind::NonNull(x) => self.reach(*x),
            ExprKind::Call { func, receiver: Some(r), args, .. } if element(self.hir, *func) => {
                let (r, args) = (*r, args.clone());
                self.reach(r);
                for (_, a) in &args {
                    self.expr(*a);
                }
                self.change(r, e, (true, true, false));
            }
            _ => {
                self.expr(e);
            }
        }
    }

    fn change(&mut self, on: ExprId, at: ExprId, (always, leaves, grows): (bool, bool, bool)) {
        let mut place = self.place(on);
        let mut why = self.unplaced(on);
        // Text is added in place to a variable of the function only (27.4).
        if self.body.expr(on).ty == Ty::Str
            && let Some(p) = &place
            && (!p.path.is_empty() || self.body.local(p.local).inout || self.body.local(p.local).is_self)
        {
            place = None;
            why = "text is added in place only to a `var` of the function itself".into();
        }
        let change = Change {
            looped: place.as_ref().is_some_and(|p| self.looped(p)),
            text: self.text(on),
            why,
            ty: self.body.expr(on).ty,
            place,
            always,
            leaves,
            grows,
        };
        let n = self.push(Step::Change(change), self.body.expr(at).span);
        self.graph.at.insert(at, n);
    }

    fn all(&mut self, es: &[ExprId]) -> Vec<Given> {
        es.iter().map(|e| self.expr(*e)).collect()
    }

    fn expr(&mut self, e: ExprId) -> Given {
        let span = self.body.expr(e).span;
        let v = self.kind(e, span);
        if matches!(self.body.expr(e).ty, Ty::Never) {
            self.from.clear();
        }
        v
    }

    fn kind(&mut self, e: ExprId, span: Span) -> Given {
        let none = || Given::new(Fresh::No);
        match &self.body.expr(e).kind {
            ExprKind::Lit(Lit::Str(_) | Lit::Null) => Given::new(Fresh::All),
            ExprKind::Lit(_) | ExprKind::SizeParam(_) | ExprKind::CCallback(_) | ExprKind::Error => none(),
            ExprKind::Local(l) => {
                self.push(Step::Read(*l), span);
                self.given_place(e)
            }
            ExprKind::Field { base, .. } => {
                let v = self.expr(*base);
                if v.direct.is_some() && self.place(e).is_some() { self.given_place(e) } else { none() }
            }
            ExprKind::NonNull(x) | ExprKind::Lift(x) => self.expr(*x),
            ExprKind::Upcast(x) | ExprKind::Downcast(x) | ExprKind::Cast { value: x, .. } | ExprKind::ToDyn(x) => {
                let v = self.expr(*x);
                Given { direct: None, fresh: Fresh::No, ..v }
            }
            ExprKind::Try(x) => {
                let v = self.expr(*x);
                // The other way out returns null or an error, which holds
                // no buffer of the function's.
                let n = self.push(Step::Nothing, span);
                self.push(Step::Return(None), span);
                self.from = vec![n];
                Given { direct: None, fresh: Fresh::No, ..v }
            }
            ExprKind::Lambda { body, captures, .. } => {
                self.lambda(*body, captures, span);
                none()
            }
            ExprKind::Async(l) => {
                self.expr(*l);
                none()
            }
            ExprKind::Await(x) | ExprKind::TypeTest { value: x, .. } | ExprKind::IsNull { value: x, .. } => {
                self.expr(*x);
                none()
            }
            ExprKind::Matches { value, pat } => {
                let v = self.expr(*value);
                self.bind(*pat, &v, span);
                none()
            }
            ExprKind::Unary(_, x) => {
                self.expr(*x);
                none()
            }
            ExprKind::Binary(op, a, b) => {
                self.expr(*a);
                self.expr(*b);
                Given::new(if *op == BinOp::Add { Fresh::All } else { Fresh::No })
            }
            ExprKind::Interp(parts) => {
                let mut one = None;
                for p in parts {
                    if let InterpPart::Expr(x) = p {
                        let v = self.expr(*x);
                        self.shown(self.body.expr(*x).ty, span);
                        one = Some((v, self.body.expr(*x).ty));
                    }
                }
                match one {
                    // `"$s"` may be `s` itself, or what `show()` gave.
                    Some((v, Ty::Str)) if parts.len() == 1 => Given { direct: None, fresh: Fresh::No, ..v },
                    Some((_, ty)) if parts.len() == 1 && (self.holds(ty) || self.hir.adt_of(ty).is_some()) => none(),
                    _ => Given::new(Fresh::All),
                }
            }
            ExprKind::ListLit(items) => {
                for i in items {
                    let v = self.expr(*i);
                    self.hold(&v, Holder::Other("a list literal holds it".into()), span);
                }
                Given::new(Fresh::All)
            }
            ExprKind::CallC { callee, args } => {
                self.expr(*callee);
                self.all(args);
                none()
            }
            ExprKind::CallValue { callee, args } => {
                self.expr(*callee);
                for a in args {
                    let v = self.expr(*a);
                    self.hold(&v, Holder::Other("it is given to a function value, which may keep it".into()), span);
                }
                match self.known(*callee) {
                    Known::Lambda => {}
                    Known::Param(i) => {
                        self.graph.calls_param.insert(i);
                    }
                    Known::No => {
                        self.push(Step::Unknown, span);
                    }
                }
                none()
            }
            ExprKind::Builtin(b, args) => {
                let vs = self.all(args);
                match b {
                    Builtin::Print => {
                        for a in args {
                            self.shown(self.body.expr(*a).ty, span);
                        }
                    }
                    Builtin::Intrinsic | Builtin::WaitUntil => {
                        for v in vs {
                            self.hold(&v, Holder::Other("it is given to the compiler's own code".into()), span);
                        }
                    }
                    _ => {}
                }
                none()
            }
            ExprKind::New { adt, fields } => {
                let vs = self.all(fields);
                self.built(*adt, vs.into_iter().enumerate().collect(), span)
            }
            ExprKind::Variant { fields, .. } => {
                let mut out = none();
                for (_, f) in fields {
                    let v = self.expr(*f);
                    out.carry.extend(v.carry);
                }
                out
            }
            ExprKind::Call { .. } => self.call(e, span),
            ExprKind::Match { scrutinee, arms } => {
                let v = scrutinee.map(|s| self.expr(s)).unwrap_or_else(none);
                let mut from = std::mem::take(&mut self.from);
                let mut ends = Vec::new();
                let mut out = Vec::new();
                for a in arms {
                    self.from.clone_from(&from);
                    if let Some(p) = a.pat {
                        self.bind(p, &v, span);
                    }
                    if let Some(g) = a.guard {
                        self.expr(g);
                        // The next arm is tried after the guard too.
                        from.extend(self.from.iter().copied());
                        from.sort_unstable();
                        from.dedup();
                    }
                    let r = self.expr(a.body);
                    if !self.from.is_empty() {
                        out.push(r);
                    }
                    ends.append(&mut self.from);
                }
                self.from = ends;
                merge(out)
            }
            ExprKind::Elvis { value, default } => {
                let v = self.expr(*value);
                let split = self.push(Step::Nothing, span);
                let d = self.expr(*default);
                let alive = !self.from.is_empty();
                self.from.push(split);
                merge(if alive { vec![v, d] } else { vec![v] })
            }
            ExprKind::SafeAccess { base, tmp, access } => {
                let v = self.expr(*base);
                let split = self.push(Step::Nothing, span);
                self.assign(*tmp, v, span);
                let mut r = self.expr(*access);
                self.from.push(split);
                r.direct = None;
                r
            }
            ExprKind::Logic(_, a, b) => {
                self.expr(*a);
                let split = self.push(Step::Nothing, span);
                self.expr(*b);
                self.from.push(split);
                none()
            }
            ExprKind::Block { stmts, tail } => {
                for s in stmts {
                    self.stmt(s);
                }
                let Some(t) = *tail else { return none() };
                let mut v = self.expr(t);
                // `[:]` is one: a variable filled, then given.
                if let ExprKind::Local(l) = self.body.expr(t).kind
                    && stmts.iter().any(|s| matches!(s, Stmt::Let { local, .. } if *local == l))
                {
                    v.fresh = Fresh::Moved(Place { local: l, path: Vec::new() });
                    self.moved.insert(l);
                }
                v
            }
            ExprKind::If { cond, then, els } => {
                self.expr(*cond);
                // One element too many is taken back, and the program stops
                // there (`check/guard_count.rs`): no cost of the change.
                if self.taken_back(*cond) {
                    return merge(Vec::new());
                }
                let split = self.push(Step::Nothing, span);
                let a = self.expr(*then);
                let mut out = Vec::new();
                if !self.from.is_empty() {
                    out.push(a);
                }
                let mut ends = std::mem::replace(&mut self.from, vec![split]);
                if let Some(x) = els {
                    let b = self.expr(*x);
                    if !self.from.is_empty() {
                        out.push(b);
                    }
                }
                ends.append(&mut self.from);
                self.from = ends;
                merge(out)
            }
            ExprKind::While { cond, body } => {
                let head = self.push(Step::Nothing, span);
                self.loops.push((head, Vec::new()));
                self.expr(*cond);
                let forever = matches!(self.body.expr(*cond).kind, ExprKind::Lit(Lit::Bool(true)));
                let out = if forever { Vec::new() } else { self.from.clone() };
                self.expr(*body);
                self.close(head, out);
                none()
            }
            ExprKind::ForEach { var, list, body } => {
                let v = self.expr(*list);
                let head = self.push(Step::Nothing, span);
                self.loops.push((head, Vec::new()));
                let n = self.over.len();
                self.over.extend(v.carry.iter().cloned());
                self.element_of(*var, span);
                self.expr(*body);
                self.over.truncate(n);
                self.close(head, vec![head]);
                none()
            }
            ExprKind::ForRange { start, end, body, .. } => {
                self.expr(*start);
                self.expr(*end);
                let head = self.push(Step::Nothing, span);
                self.loops.push((head, Vec::new()));
                self.expr(*body);
                self.close(head, vec![head]);
                none()
            }
            ExprKind::Return(v) => {
                match v {
                    Some(x) => {
                        let g = self.expr(*x);
                        self.leave(*x, g);
                    }
                    None => {
                        self.push(Step::Return(None), span);
                    }
                }
                self.from.clear();
                none()
            }
            ExprKind::Break(k) | ExprKind::Continue(k) => {
                let i = self.loops.len().checked_sub(1 + *k as usize);
                let from = std::mem::take(&mut self.from);
                if let Some(i) = i {
                    if matches!(self.body.expr(e).kind, ExprKind::Break(_)) {
                        self.loops[i].1.extend(from);
                    } else {
                        let head = self.loops[i].0;
                        for p in from {
                            self.graph.nodes[p].next.push(head);
                        }
                    }
                }
                none()
            }
        }
    }

    /// Ends a loop: its body goes back to `head`, and what follows comes
    /// after `out` and its `break`s.
    fn close(&mut self, head: usize, mut out: Vec<usize>) {
        for p in std::mem::take(&mut self.from) {
            self.graph.nodes[p].next.push(head);
        }
        out.extend(self.loops.pop().unwrap().1);
        self.from = out;
    }

    fn given_place(&mut self, e: ExprId) -> Given {
        let direct = self.place(e);
        let holds = self.holds(self.body.expr(e).ty);
        Given { carry: direct.iter().filter(|_| holds).cloned().collect(), direct, fresh: Fresh::No }
    }

    /// Whether a value of type `ty` may have a buffer known to be held once.
    fn holds(&mut self, ty: Ty) -> bool {
        self.c.leaves(ty).is_none_or(|l| !l.is_empty())
    }

    /// `print(x)` and `"$x"` call the `show()` of the type, and it those of
    /// what the value holds. What a type parameter or a trait type stands
    /// for is not known here: any of them.
    fn shown(&mut self, ty: Ty, span: Span) {
        let mut targets = BTreeSet::new();
        self.shows(ty, &mut Vec::new(), &mut targets);
        if !targets.is_empty() {
            let targets: Vec<FuncId> = targets.into_iter().map(FuncId).collect();
            self.calls.extend(targets.iter().copied());
            self.push(Step::Call(Call { targets, lent: Vec::new() }), span);
        }
    }

    fn shows(&mut self, ty: Ty, seen: &mut Vec<Ty>, out: &mut BTreeSet<u32>) {
        if seen.contains(&ty) {
            return;
        }
        seen.push(ty);
        if let Some(inner) = self.c.tys.inner(ty) {
            return self.shows(inner, seen, out);
        }
        if matches!(ty, Ty::Param(_) | Ty::Dyn(_)) {
            out.extend(self.hir.show_methods.values().map(|f| f.0));
            return;
        }
        let Some((adt, args)) = self.c.tys.adt_of(ty).map(|(a, x)| (a, x.to_vec())) else { return };
        // A collection shows its elements, which its own code knows only as
        // a type parameter.
        for t in args {
            self.shows(t, seen, out);
        }
        if self.hir.adt_packages[adt.0 as usize] == "std" {
            return;
        }
        if let Some(f) = self.hir.show_methods.get(&adt) {
            out.extend(self.c.targets(*f, Some(ty), false).iter().map(|f| f.0));
        }
    }

    /// A lambda is made: what it captures is held from here on, and its
    /// body is steps of its own, which may run at any time.
    fn lambda(&mut self, body: ExprId, captures: &[LocalId], span: Span) {
        for l in captures {
            let d = self.body.local(*l);
            self.graph.kept.push(*l);
            if d.mutable || d.inout || d.is_self {
                self.push(Step::Seal(*l), span);
            } else if self.holds(d.ty) {
                let p = Place { local: *l, path: Vec::new() };
                self.push(Step::Hold(p, Holder::Other("a lambda captures it".into()), true), span);
            }
        }
        let from = std::mem::take(&mut self.from);
        let loops = std::mem::take(&mut self.loops);
        let over = std::mem::take(&mut self.over);
        let outer = std::mem::replace(&mut self.in_lambda, true);
        self.enter(body);
        // What it shares with the code around it is not known in it.
        for l in captures {
            self.push(Step::Seal(*l), span);
        }
        let v = self.expr(body);
        self.leave(body, v);
        self.in_lambda = outer;
        self.over = over;
        self.loops = loops;
        self.from = from;
    }

    /// The names of a pattern take parts of the value `v`.
    fn bind(&mut self, pat: PatId, v: &Given, span: Span) {
        let bound = |b: &mut Self, l: LocalId| {
            let v = Given { direct: None, fresh: Fresh::No, carry: v.carry.clone() };
            b.assign(l, v, span);
        };
        match &self.body.pat(pat).kind {
            PatKind::Wild | PatKind::Lit(_) | PatKind::Range { .. } | PatKind::Null => {}
            PatKind::Bind(l) => bound(self, *l),
            PatKind::Type { bind, .. } => {
                if let Some(l) = bind {
                    bound(self, *l);
                }
            }
            PatKind::List { before, after, whole, .. } => {
                for p in before.iter().chain(after) {
                    self.bind(*p, v, span);
                }
                if let Some(l) = whole {
                    bound(self, *l);
                }
            }
            PatKind::Variant { fields, .. } | PatKind::Fields { fields, .. } => {
                for (_, p) in fields {
                    self.bind(*p, v, span);
                }
            }
            PatKind::Or(ps) => {
                for p in ps {
                    self.bind(*p, v, span);
                }
            }
            PatKind::Some(p) => self.bind(*p, v, span),
        }
    }

    /// `let l = v`.
    fn assign(&mut self, l: LocalId, v: Given, span: Span) {
        self.hold(&v, Holder::Local(l), span);
        let ty = self.body.local(l).ty;
        if self.holds(ty) {
            let from = self.source(&v);
            self.push(Step::Set(Place { local: l, path: Vec::new() }, ty, v.fresh, from), span);
        }
    }

    /// Where a value that is not fresh came from, in words.
    fn source(&self, v: &Given) -> String {
        if let Some(p) = v.carry.iter().find(|p| !self.moved.contains(&p.local)) {
            return format!("it was taken from `{}`", self.body.local(p.local).name);
        }
        match &v.fresh {
            Fresh::If(fs) => format!("`{}` returned it, and may hold it", self.hir.funcs[fs[0].0 as usize].name),
            _ => "where it came from may hold it".into(),
        }
    }

    /// The loop variable takes an element, which its list holds.
    fn element_of(&mut self, l: LocalId, span: Span) {
        let ty = self.body.local(l).ty;
        if self.holds(ty) {
            let from = "the collection it is an element of holds it".to_string();
            self.push(Step::Set(Place { local: l, path: Vec::new() }, ty, Fresh::No, from), span);
        }
    }

    fn stmt(&mut self, s: &Stmt) {
        match s {
            Stmt::Let { local, init } => {
                if let Some(e) = init {
                    if matches!(self.body.expr(*e).kind, ExprKind::Lambda { .. }) && !self.body.local(*local).mutable {
                        self.lambdas.insert(*local);
                    }
                    let v = self.expr(*e);
                    if self.from.is_empty() {
                        return;
                    }
                    self.assign(*local, v, self.body.expr(*e).span);
                }
            }
            Stmt::Expr(e) => {
                self.expr(*e);
            }
            Stmt::Use { local, init, close } => {
                let v = self.expr(*init);
                self.assign(*local, v, self.body.expr(*init).span);
                self.expr(*close);
            }
            Stmt::Assign { target, value } => {
                let v = self.expr(*value);
                let span = self.body.expr(*target).span;
                self.store(*target, v, span);
            }
            Stmt::CompoundAssign { target, value, .. } => {
                self.reach(*target);
                self.expr(*value);
                if self.body.expr(*target).ty == Ty::Str {
                    self.change(*target, *target, (true, true, true));
                }
            }
        }
    }

    fn store(&mut self, target: ExprId, v: Given, span: Span) {
        let ty = self.body.expr(target).ty;
        let Some(p) = self.place(target) else {
            self.reach(target);
            self.hold(&v, Holder::Other(format!("it is stored in {}", self.text(target))), span);
            return;
        };
        let l = self.body.local(p.local);
        // The caller sees what an `inout` parameter is given.
        if l.inout || l.is_self {
            self.hold(&v, Holder::Other(format!("it is stored in {}", self.text(target))), span);
        } else {
            self.hold(&v, Holder::Local(p.local), span);
        }
        if self.holds(ty) {
            let from = self.source(&v);
            self.push(Step::Set(p, ty, v.fresh, from), span);
        }
    }

    /// A new `adt` with these fields: a value holds what they hold, an
    /// object keeps it.
    fn built(&mut self, adt: AdtId, fields: Vec<(usize, Given)>, span: Span) -> Given {
        let def = &self.hir.adts[adt.0 as usize];
        if def.kind != AdtKind::Value {
            for (_, v) in &fields {
                self.hold(v, Holder::Other(format!("a `{}` holds it", def.name)), span);
            }
            return Given::new(Fresh::No);
        }
        // `List<Int>()`, empty: nothing else holds any of it.
        if fields.is_empty() {
            return Given::new(Fresh::All);
        }
        let mut out = Given::new(Fresh::No);
        let mut fresh = Vec::new();
        for (i, v) in fields {
            out.carry.extend(v.carry);
            fresh.push((i, v.fresh));
        }
        out.fresh = Fresh::Fields(fresh);
        out
    }

    fn known(&self, e: ExprId) -> Known {
        match &self.body.expr(e).kind {
            ExprKind::Lambda { .. } => Known::Lambda,
            ExprKind::Lift(x) => self.known(*x),
            ExprKind::Local(l) if self.lambdas.contains(l) => Known::Lambda,
            ExprKind::Local(l) => match self.body.params.iter().position(|p| p == l) {
                Some(i) => Known::Param(i),
                None => Known::No,
            },
            ExprKind::Lit(_) => Known::Lambda,
            _ => Known::No,
        }
    }

    fn call(&mut self, e: ExprId, span: Span) -> Given {
        let ExprKind::Call { func, receiver, args, defaults, .. } = &self.body.expr(e).kind else { unreachable!() };
        let def = &self.hir.funcs[func.0 as usize];
        // A plain constructor of a value: its fields are its arguments.
        if let FuncKind::Ctor { adt } = def.kind
            && let Some(map) = header(self.hir, *func)
        {
            let mut fields = Vec::new();
            for (i, a) in args {
                let v = self.expr(*a);
                fields.extend(map.iter().filter(|(_, p)| p == i).map(|(f, _)| (*f, v.clone())));
            }
            for i in defaults {
                if let Some(d) = def.params[*i].default {
                    self.calls.push(d);
                    self.push(Step::Call(Call { targets: vec![d], lent: Vec::new() }), span);
                    let v = Given::new(Fresh::If(vec![d]));
                    fields.extend(map.iter().filter(|(_, p)| p == i).map(|(f, _)| (*f, v.clone())));
                }
            }
            return self.built(adt, fields, span);
        }
        // The same value under another type.
        if def.name == "__as"
            && def.span.file + 1 == self.hir.file_packages.len()
            && let [(_, a)] = args[..]
        {
            return self.expr(a);
        }
        let direct = self.body.direct.contains(&e);
        let targets = self.c.targets(*func, receiver.map(|r| self.body.expr(r).ty), direct);
        self.calls.extend(targets.iter().copied());
        let own = usize::from(receiver.is_some());
        let op = operation(self.hir, *func);
        let mutates = receiver.is_some_and(|r| {
            let value =
                self.hir.adt_of(self.body.expr(r).ty).is_none_or(|(a, _)| self.hir.adts[a.0 as usize].kind.is_value());
            value
                && match def.kind {
                    FuncKind::Method { mutates, .. } => mutates,
                    FuncKind::Trait { trait_, index } => self.hir.traits[trait_.0 as usize].members[index].mutates,
                    _ => false,
                }
        });
        let mut given: Vec<(usize, Given)> = Vec::new();
        if let Some(r) = receiver {
            if mutates {
                self.reach(*r);
            } else {
                given.push((0, self.expr(*r)));
            }
        }
        let inout = |i: usize| def.params.get(i).is_some_and(|p| p.inout);
        for (i, a) in args.iter().filter(|(i, _)| !inout(*i)) {
            let v = self.expr(*a);
            given.push((*i + own, v));
            if self.hir.fn_of(self.hir.inner(self.body.expr(*a).ty).unwrap_or(self.body.expr(*a).ty)).is_some() {
                match self.known(*a) {
                    Known::Lambda => {}
                    Known::Param(p) => self.graph.gives_param.push((p, targets.clone(), *i + own)),
                    Known::No => self.graph.gives_unknown.push((0, targets.clone(), *i + own)),
                }
            }
        }
        for i in defaults {
            if let Some(d) = def.params.get(*i).and_then(|p| p.default) {
                self.calls.push(d);
                self.push(Step::Call(Call { targets: vec![d], lent: Vec::new() }), span);
            }
        }
        let mut lent = Vec::new();
        let mut lend = |b: &mut Self, x: ExprId, param: usize| {
            let place = b.place(x);
            let held = place.as_ref().is_some_and(|p| {
                b.looped(p)
                    || given.iter().any(|(_, v)| {
                        v.carry
                            .iter()
                            .any(|q| q.local == p.local && (q.path.starts_with(&p.path) || p.path.starts_with(&q.path)))
                    })
            });
            let (ty, text) = (b.body.expr(x).ty, b.text(x));
            lent.push(Lent { place, param, ty, text, held });
        };
        if let Some(r) = receiver.filter(|_| mutates) {
            lend(self, r, 0);
        }
        for (i, a) in args.iter().filter(|(i, _)| inout(*i)) {
            self.reach(*a);
            lend(self, *a, *i + own);
        }
        for (k, v) in &given {
            self.hold(v, Holder::Param(targets.clone(), *k), span);
        }
        match (op, receiver) {
            (Some(op), Some(r)) => {
                self.change(*r, e, op);
                if lent[0].held
                    && let Step::Change(c) = &mut self.graph.nodes.last_mut().unwrap().step
                {
                    c.looped |= c.place.as_ref().is_some_and(|p| self.over.contains(p));
                    if !c.looped {
                        c.place = None;
                        c.why = "another argument of the call holds it".into();
                    }
                }
            }
            _ => {
                let n = self.push(Step::Call(Call { targets: targets.clone(), lent }), span);
                self.graph.at.insert(e, n);
            }
        }
        Given::new(Fresh::If(targets))
    }
}

enum Known {
    /// A lambda written here, or null: its steps are the function's.
    Lambda,
    Param(usize),
    No,
}

/// Either of these.
fn merge(mut all: Vec<Given>) -> Given {
    if all.len() == 1 {
        return all.pop().unwrap();
    }
    if all.is_empty() {
        return Given::new(Fresh::No);
    }
    let mut out = Given::new(Fresh::No);
    let mut fresh = Vec::new();
    for v in all {
        for p in v.carry {
            if !out.carry.contains(&p) {
                out.carry.push(p);
            }
        }
        fresh.push(v.fresh);
    }
    out.fresh = Fresh::Both(fresh);
    out
}

/// `xs[i]` on a list, whose place an operation on the element writes.
pub(crate) fn element(hir: &Hir, f: FuncId) -> bool {
    let def = &hir.funcs[f.0 as usize];
    matches!(def.kind, FuncKind::Method { adt, .. } if Some(adt) == hir.list) && def.name.ends_with(".get")
}

/// Which parameter fills each field, for a constructor that only stores
/// its arguments in a value.
fn header(hir: &Hir, f: FuncId) -> Option<Vec<(usize, usize)>> {
    let def = &hir.funcs[f.0 as usize];
    let FuncKind::Ctor { adt } = def.kind else { return None };
    if hir.adts[adt.0 as usize].kind != AdtKind::Value {
        return None;
    }
    let (body, mut root) = body_of(hir, f)?;
    while let ExprKind::Block { stmts, tail: Some(t) } = &body.expr(root).kind {
        if !stmts.is_empty() {
            return None;
        }
        root = *t;
    }
    let ExprKind::New { fields, .. } = &body.expr(root).kind else { return None };
    let mut out = Vec::new();
    for (i, x) in fields.iter().enumerate() {
        let ExprKind::Local(l) = &body.expr(*x).kind else { return None };
        out.push((i, body.params.iter().position(|p| p == l)?));
    }
    Some(out)
}
