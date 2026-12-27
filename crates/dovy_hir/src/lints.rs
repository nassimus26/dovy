// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Two lints about concurrency, over a program that has no error. Both
//! compilers report the same places (compiler/src/check/lints.dovy).
//!
//! - `check-then-act` (chapter 33.3): a value read from a `shared class`
//!   instance or a thread-safe collection decides whether a later call on
//!   the same name runs, and that call may write what was read. Another
//!   fiber can come between the two.
//! - `unresponsive-cancellation` (chapter 11.4): a loop with no visible
//!   bound inside a `timeout`, a task or a test, with a path from one turn
//!   to the next that meets no cancellation point.
//!
//! Neither changes what a program means. Where the compiler cannot see
//! something, they are silent rather than wrong.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::rc::Rc;

use dovy_syntax::{Parse, TextRange};

use crate::effects::children;
use crate::{
    AdtId, AdtKind, Annotated, Body, Builtin, Diagnostic, ExprId, ExprKind, FuncId, FuncKind, Hir, Lit, LocalId, Logic,
    Stmt, Ty,
};

const CHECK: &str = "check-then-act";
const UNRESPONSIVE: &str = "unresponsive-cancellation";

/// The operations of 28.4 that change a collection or an atomic; every
/// other one reads.
const WRITES: &[&str] = &[
    "include",
    "set",
    "put",
    "putIfAbsent",
    "getOrPut",
    "compute",
    "merge",
    "replace",
    "remove",
    "removeIf",
    "removeWhere",
    "removeAt",
    "removeFirst",
    "removeLast",
    "insert",
    "putAll",
    "addAll",
    "clear",
    "add",
    "addFirst",
    "addLast",
    "push",
    "pop",
    "offer",
    "steal",
    "pollFirst",
    "pollLast",
    "store",
    "swap",
    "update",
    "getAndUpdate",
    "getAndAdd",
    "compareAndSet",
    "sub",
    "increment",
    "decrement",
    "reset",
    "write",
    "close",
];

/// Both lints over the project checked, in the order of the source: what
/// its dependencies do is for their own checks to say. `file_scope` gives
/// each file's project, the first being the one checked.
pub(crate) fn check(hir: &Hir, files: &[Parse], file_scope: &[usize]) -> Vec<Diagnostic> {
    let std_files: HashSet<usize> = hir.std_files.iter().copied().collect();
    let tests: HashSet<FuncId> = hir.tests.iter().map(|(f, _)| *f).collect();
    let mut reads = Summaries { hir, std_files: &std_files, direct: HashMap::new(), whole: HashMap::new() };
    let mut out = Vec::new();
    let mut loops = Vec::new();
    for (i, def) in hir.funcs.iter().enumerate() {
        let here = FuncId(i as u32);
        let Some(body) = &def.body else { continue };
        let Some(root) = body.root else { continue };
        let file = def.span.file;
        if std_files.contains(&file) || file >= files.len() || file_scope.get(file).is_some_and(|s| *s != 0) {
            continue;
        }
        if !suppressed(hir, here, CHECK) {
            check_then_act(&mut reads, files, here, body, root, &mut out);
        }
        if !suppressed(hir, here, UNRESPONSIVE) {
            let place = tests.contains(&here).then_some(Place::Test);
            unbounded_loops(hir, here, body, root, place, &mut loops);
        }
    }
    unresponsive(hir, &loops, &mut out);
    out.sort_by_key(|d| (d.file, d.range.start(), d.range.end()));
    // An expanded body can be checked more than once at one place.
    out.dedup_by(|a, b| a.file == b.file && a.range == b.range && a.message == b.message);
    out
}

/// Whether `@Suppress(lint)` is on the function or its type.
fn suppressed(hir: &Hir, f: FuncId, lint: &str) -> bool {
    let on = |owner: Annotated| {
        hir.annotations_on(owner)
            .any(|u| hir.builtin_name(u.ann) == Some("Suppress") && hir.annotation_str(u, 0).as_deref() == Some(lint))
    };
    on(Annotated::Func(f)) || hir.func_adt(f).is_some_and(|a| on(Annotated::Adt(a)))
}

/// The expression under the wrappers the checker puts around a value.
fn bare(body: &Body, e: ExprId) -> ExprId {
    match body.expr(e).kind {
        ExprKind::Lift(x) | ExprKind::ToDyn(x) | ExprKind::Upcast(x) | ExprKind::Downcast(x) | ExprKind::NonNull(x) => {
            bare(body, x)
        }
        _ => e,
    }
}

/// `withdraw` of `Account.withdraw`.
fn short(name: &str) -> &str {
    name.rsplit('.').next().unwrap_or(name)
}

fn shared_class(hir: &Hir, ty: Ty) -> Option<AdtId> {
    let (a, _) = hir.adt_of(ty)?;
    let def = &hir.adts[a.0 as usize];
    (def.kind == AdtKind::Class && def.shared).then_some(a)
}

/// An atomic or a thread-safe collection of `sync` (28.4).
fn collection(hir: &Hir, ty: Ty) -> Option<AdtId> {
    shared_class(hir, ty).filter(|a| hir.adt_packages.get(a.0 as usize).is_some_and(|p| p == "std.sync"))
}

fn is_method(kind: &FuncKind) -> bool {
    matches!(kind, FuncKind::Method { .. } | FuncKind::Trait { .. } | FuncKind::Extension { .. })
}

/// Whether a call changes its receiver in place: a `mut fun`.
fn mutates(hir: &Hir, f: FuncId) -> bool {
    match hir.funcs[f.0 as usize].kind {
        FuncKind::Method { mutates, .. } => mutates,
        FuncKind::Trait { trait_, index } => {
            hir.traits[trait_.0 as usize].members.get(index).is_some_and(|m| m.mutates)
        }
        _ => false,
    }
}

/// The functions a call may run: a trait's member runs that of the
/// receiver's type when it is known, or else some implementation.
fn targets(hir: &Hir, f: FuncId, receiver: Option<Ty>) -> Vec<FuncId> {
    let FuncKind::Trait { trait_, index } = hir.funcs[f.0 as usize].kind else { return vec![f] };
    if let Some((a, _)) = receiver.and_then(|t| hir.adt_of(t)) {
        let def = &hir.adts[a.0 as usize];
        let imp = def.impls.iter().find(|i| i.trait_ref.trait_ == trait_);
        if let Some(own) = imp.and_then(|i| i.funcs.get(index)).filter(|_| !def.open) {
            return vec![*own];
        }
    }
    let mut out: Vec<FuncId> = Vec::new();
    for a in &hir.adts {
        for imp in a.impls.iter().filter(|i| i.trait_ref.trait_ == trait_) {
            out.extend(imp.funcs.get(index).copied());
        }
    }
    out.sort_by_key(|f| f.0);
    out.dedup();
    out
}

// ---- check-then-act (33.3) ----

/// A field of a class.
type FieldOf = (AdtId, usize);

/// What a function may read and write of the fields of shared classes,
/// through any call.
#[derive(Default, Clone)]
struct ReadsWrites {
    reads: BTreeSet<FieldOf>,
    writes: BTreeSet<FieldOf>,
}

struct Summaries<'a> {
    hir: &'a Hir,
    std_files: &'a HashSet<usize>,
    /// Of one body alone, with the functions it calls.
    direct: HashMap<FuncId, (ReadsWrites, Vec<FuncId>)>,
    whole: HashMap<FuncId, Rc<ReadsWrites>>,
}

impl Summaries<'_> {
    /// Whether `f`, called on a thread-safe collection, changes it; `None`
    /// when it is not an operation of the standard library.
    fn operation(&self, f: FuncId, adt: AdtId) -> Option<bool> {
        let def = &self.hir.funcs[f.0 as usize];
        if !self.std_files.contains(&def.span.file) {
            return None;
        }
        let name = short(&def.name);
        // `max` and `min` of a collection only read it.
        let atomic = self.hir.adts[adt.0 as usize].name == "Atomic";
        Some(WRITES.contains(&name) || atomic && matches!(name, "max" | "min"))
    }

    /// The field of a shared class that a change to the place `e` writes:
    /// `self.state` for `self.state.n = 3`.
    fn field_of(&self, body: &Body, e: ExprId) -> Option<FieldOf> {
        let ExprKind::Field { base, index } = body.expr(bare(body, e)).kind else { return None };
        match shared_class(self.hir, body.expr(base).ty) {
            Some(a) => Some((a, index)),
            None if self
                .hir
                .adt_of(body.expr(base).ty)
                .is_some_and(|(a, _)| self.hir.adts[a.0 as usize].kind == AdtKind::Class) =>
            {
                None
            }
            None => self.field_of(body, base),
        }
    }

    fn collect(&self, body: &Body, e: ExprId, own: &mut ReadsWrites, calls: &mut Vec<FuncId>) {
        match &body.expr(e).kind {
            ExprKind::Field { base, index } => {
                if let Some(a) = shared_class(self.hir, body.expr(*base).ty)
                    && self.hir.adts[a.0 as usize].fields.get(*index).is_some_and(|f| f.mutable)
                {
                    own.reads.insert((a, *index));
                }
            }
            ExprKind::Call { func, receiver, defaults, .. } => {
                if let Some(r) = receiver {
                    let ty = body.expr(bare(body, *r)).ty;
                    if let Some(c) = collection(self.hir, ty)
                        && let Some(writes) = self.operation(*func, c)
                    {
                        // An operation on a field that is a collection is
                        // a read or a write of the field.
                        if let Some(field) = self.field_of(body, *r) {
                            if writes {
                                own.writes.insert(field)
                            } else {
                                own.reads.insert(field)
                            };
                        }
                    } else {
                        calls.extend(targets(self.hir, *func, Some(ty)));
                    }
                    if mutates(self.hir, *func)
                        && let Some(field) = self.field_of(body, *r)
                    {
                        own.writes.insert(field);
                    }
                } else {
                    calls.push(*func);
                }
                let params = &self.hir.funcs[func.0 as usize].params;
                calls.extend(defaults.iter().filter_map(|i| params.get(*i).and_then(|p| p.default)));
                for (i, a) in self.args(body, e) {
                    if params.get(i).is_some_and(|p| p.inout)
                        && let Some(field) = self.field_of(body, a)
                    {
                        own.writes.insert(field);
                    }
                }
            }
            ExprKind::Block { stmts, .. } => {
                for s in stmts {
                    let (target, reads) = match s {
                        Stmt::Assign { target, .. } => (*target, false),
                        Stmt::CompoundAssign { target, .. } => (*target, true),
                        _ => continue,
                    };
                    let Some(field) = self.field_of(body, target) else { continue };
                    own.writes.insert(field);
                    if reads {
                        own.reads.insert(field);
                    }
                }
                for c in children(body, e) {
                    let target = stmts.iter().any(|s| matches!(s, Stmt::Assign { target, .. } if *target == c));
                    // The field assigned is written, not read; what leads
                    // to it is read.
                    match body.expr(c).kind {
                        ExprKind::Field { base, .. } if target => self.collect(body, base, own, calls),
                        _ => self.collect(body, c, own, calls),
                    }
                }
                return;
            }
            _ => {}
        }
        for c in children(body, e) {
            self.collect(body, c, own, calls);
        }
    }

    fn args(&self, body: &Body, e: ExprId) -> Vec<(usize, ExprId)> {
        match &body.expr(e).kind {
            ExprKind::Call { args, .. } => args.clone(),
            _ => Vec::new(),
        }
    }

    /// The summary of `f` and of every function it reaches: each is its
    /// own with those of its callees, to a fixed point, callees first.
    fn of(&mut self, f: FuncId) -> Rc<ReadsWrites> {
        if let Some(s) = self.whole.get(&f) {
            return s.clone();
        }
        let mut order: Vec<FuncId> = Vec::new();
        let mut seen: HashSet<FuncId> = HashSet::from([f]);
        let mut path: Vec<(FuncId, usize)> = vec![(f, 0)];
        while let Some((g, at)) = path.last_mut() {
            let g = *g;
            if !self.direct.contains_key(&g) {
                let mut own = ReadsWrites::default();
                let mut calls = Vec::new();
                if let Some(body) = &self.hir.funcs[g.0 as usize].body
                    && let Some(root) = body.root
                {
                    self.collect(body, root, &mut own, &mut calls);
                }
                calls.sort_by_key(|c| c.0);
                calls.dedup();
                self.direct.insert(g, (own, calls));
            }
            let calls = &self.direct[&g].1;
            match calls.get(*at) {
                Some(c) => {
                    *at += 1;
                    if !self.whole.contains_key(c) && seen.insert(*c) {
                        path.push((*c, 0));
                    }
                }
                None => {
                    order.push(g);
                    path.pop();
                }
            }
        }
        for g in &order {
            self.whole.insert(*g, Rc::new(self.direct[g].0.clone()));
        }
        let mut changed = true;
        while std::mem::take(&mut changed) {
            for g in &order {
                let mut mine = self.whole[g].clone();
                for c in &self.direct[g].1 {
                    let theirs = &self.whole[c];
                    if !theirs.reads.is_subset(&mine.reads) || !theirs.writes.is_subset(&mine.writes) {
                        let own = Rc::make_mut(&mut mine);
                        own.reads.extend(theirs.reads.iter().copied());
                        own.writes.extend(theirs.writes.iter().copied());
                        changed = true;
                    }
                }
                self.whole.insert(*g, mine);
            }
        }
        self.whole[&f].clone()
    }

    /// The fields of the receiver's own class that a call may read and
    /// write: what it does to another class's objects is not about this one.
    fn of_call(&mut self, f: FuncId, ty: Ty) -> ReadsWrites {
        let mut out = ReadsWrites::default();
        let Some(own) = shared_class(self.hir, ty) else { return out };
        for t in targets(self.hir, f, Some(ty)) {
            let s = self.of(t);
            out.reads.extend(s.reads.iter().filter(|(a, _)| *a == own));
            out.writes.extend(s.writes.iter().filter(|(a, _)| *a == own));
        }
        out
    }
}

/// What names an object: a local that is never assigned or a global, then
/// fields that cannot change. Two names that are equal are one object.
type Name = Vec<u32>;

/// What a test read.
enum Read {
    Fields(BTreeSet<FieldOf>),
    Collection,
}

struct Test {
    name: Name,
    /// `account`, `server.jobs`.
    object: String,
    /// `account.balance`.
    text: String,
    range: TextRange,
    file: usize,
    read: Read,
    reported: bool,
}

struct Checker<'a, 'b, 'c> {
    sums: &'b mut Summaries<'a>,
    files: &'b [Parse],
    body: &'b Body,
    /// What each `let` of one value was given.
    inits: HashMap<LocalId, ExprId>,
    assigned: HashSet<LocalId>,
    /// The expressions whose value is tested, or given to the caller.
    tested: HashSet<ExprId>,
    tests: Vec<Test>,
    out: &'c mut Vec<Diagnostic>,
}

fn check_then_act(
    sums: &mut Summaries<'_>,
    files: &[Parse],
    f: FuncId,
    body: &Body,
    root: ExprId,
    out: &mut Vec<Diagnostic>,
) {
    let hir = sums.hir;
    // Nothing to find without a call on a shared object.
    let any = body.exprs.iter().any(|e| match &e.kind {
        ExprKind::Field { base, .. } | ExprKind::Call { receiver: Some(base), .. } => {
            shared_class(hir, body.expr(bare(body, *base)).ty).is_some()
        }
        _ => false,
    });
    if !any {
        return;
    }
    let mut c = Checker {
        sums,
        files,
        body,
        inits: HashMap::new(),
        assigned: HashSet::new(),
        tested: HashSet::new(),
        tests: Vec::new(),
        out,
    };
    c.prepare(root);
    let def = &hir.funcs[f.0 as usize];
    if def.ret != Ty::Unit {
        c.gives(root);
    }
    c.mark(root);
    // A method of a class with a lock holds it for the whole call.
    let mut held: Vec<Name> = Vec::new();
    if let FuncKind::Method { adt, .. } = def.kind {
        let a = &hir.adts[adt.0 as usize];
        if a.kind == AdtKind::Class
            && a.shared
            && a.fields.iter().any(|f| f.mutable)
            && let Some(own) = body.params.iter().find(|p| body.local(**p).is_self)
        {
            held.push(vec![own.0]);
        }
    }
    let mut active = Vec::new();
    c.walk(root, &held, &mut active);
}

impl Checker<'_, '_, '_> {
    fn hir(&self) -> &Hir {
        self.sums.hir
    }

    /// Which locals are assigned, and what the others were given.
    fn prepare(&mut self, e: ExprId) {
        if let ExprKind::Block { stmts, .. } = &self.body.expr(e).kind {
            for s in stmts {
                match s {
                    Stmt::Let { local, init: Some(init) } | Stmt::Use { local, init, .. } => {
                        self.inits.insert(*local, *init);
                    }
                    Stmt::Assign { target, .. } | Stmt::CompoundAssign { target, .. } => {
                        if let ExprKind::Local(l) = self.body.expr(*target).kind {
                            self.assigned.insert(l);
                        }
                    }
                    _ => {}
                }
            }
        }
        if let ExprKind::Call { func, args, .. } = &self.body.expr(e).kind {
            let params = &self.sums.hir.funcs[func.0 as usize].params;
            for (i, a) in args {
                if params.get(*i).is_some_and(|p| p.inout)
                    && let ExprKind::Local(l) = self.body.expr(*a).kind
                {
                    self.assigned.insert(l);
                }
            }
        }
        for c in children(self.body, e) {
            self.prepare(c);
        }
    }

    /// What the `let` read at `e` was given.
    fn given(&self, e: ExprId) -> Option<ExprId> {
        match self.body.expr(e).kind {
            ExprKind::Local(l) if !self.assigned.contains(&l) => self.inits.get(&l).copied(),
            _ => None,
        }
    }

    /// Marks what is tested: conditions, the subjects of `match`, and what
    /// `?`, `??` and `?.` look at.
    fn mark(&mut self, e: ExprId) {
        let body = self.body;
        match &body.expr(e).kind {
            ExprKind::If { cond, .. } | ExprKind::While { cond, .. } => self.whole(*cond),
            ExprKind::Match { scrutinee, arms } => {
                for x in scrutinee.iter().chain(arms.iter().filter_map(|a| a.guard.as_ref())) {
                    self.whole(*x);
                }
            }
            ExprKind::Builtin(Builtin::Require | Builtin::Assert, args) => {
                if let Some(c) = args.first() {
                    self.whole(*c);
                }
            }
            ExprKind::Try(x) | ExprKind::Elvis { value: x, .. } | ExprKind::SafeAccess { base: x, .. } => {
                self.whole(*x)
            }
            ExprKind::Return(Some(v)) => self.gives(*v),
            ExprKind::Lambda { body: inner, .. }
                if self.hir().fn_of(body.expr(e).ty).is_some_and(|(_, r)| r != Ty::Unit) =>
            {
                self.gives(*inner);
            }
            _ => {}
        }
        for c in children(body, e) {
            self.mark(c);
        }
    }

    /// Everything a condition is made of is tested, through the `let`s it
    /// names.
    fn whole(&mut self, e: ExprId) {
        if !self.tested.insert(e) {
            return;
        }
        if let Some(init) = self.given(e) {
            self.whole(init);
        }
        for c in children(self.body, e) {
            self.whole(c);
        }
    }

    /// The value of `e` goes to the caller, who can test it.
    fn gives(&mut self, e: ExprId) {
        let body = self.body;
        self.tested.insert(e);
        match &body.expr(e).kind {
            ExprKind::Block { tail: Some(t), .. } => self.gives(*t),
            ExprKind::If { then, els, .. } => {
                self.gives(*then);
                if let Some(x) = els {
                    self.gives(*x);
                }
            }
            ExprKind::Match { arms, .. } => arms.iter().for_each(|a| self.gives(a.body)),
            ExprKind::Lift(x) | ExprKind::ToDyn(x) | ExprKind::Upcast(x) => self.gives(*x),
            ExprKind::Return(Some(x)) => self.gives(*x),
            ExprKind::Elvis { value, default } => {
                self.gives(*value);
                self.gives(*default);
            }
            ExprKind::Local(_) => {
                if let Some(init) = self.given(e) {
                    self.gives(init);
                }
            }
            _ => {}
        }
    }

    /// The name `e` is, with its text.
    fn name(&self, e: ExprId) -> Option<(Name, String)> {
        let e = bare(self.body, e);
        match &self.body.expr(e).kind {
            ExprKind::Local(l) if !self.assigned.contains(l) => {
                let def = self.body.local(*l);
                Some((vec![l.0], if def.is_self { "self".into() } else { def.name.clone() }))
            }
            ExprKind::Field { base, index } => {
                let (mut name, text) = self.name(*base)?;
                let (a, _) = self.hir().adt_of(self.body.expr(*base).ty)?;
                let field = self.hir().adts[a.0 as usize].fields.get(*index).filter(|f| !f.mutable)?;
                name.push(*index as u32);
                Some((name, format!("{text}.{}", field.name)))
            }
            ExprKind::Call { func, receiver: None, args, .. }
                if args.is_empty() && self.hir().lazy_lets.contains_key(func) =>
            {
                Some((vec![u32::MAX, func.0], short(&self.hir().funcs[func.0 as usize].name).to_string()))
            }
            _ => None,
        }
    }

    /// The reads of `e`, the condition, from shared objects, at `at` when
    /// they come through a `let` named there.
    fn reads(
        &mut self,
        e: ExprId,
        at: Option<ExprId>,
        seen: &mut HashSet<ExprId>,
        held: &[Name],
        out: &mut Vec<usize>,
    ) {
        if !seen.insert(e) {
            return;
        }
        let body = self.body;
        let span = body.expr(at.unwrap_or(e)).span;
        let mut add = |c: &mut Self, name: Name, object: String, member: &str, read: Read| {
            if !held.iter().any(|h| name.starts_with(h)) {
                out.push(c.tests.len());
                let text = format!("{object}.{member}");
                c.tests.push(Test { name, object, text, range: span.range, file: span.file, read, reported: false });
            }
        };
        match &body.expr(e).kind {
            ExprKind::Lambda { .. } => return,
            ExprKind::Field { base, index } => {
                if let Some(a) = shared_class(self.hir(), body.expr(bare(body, *base)).ty)
                    && let Some(f) = self.hir().adts[a.0 as usize].fields.get(*index).filter(|f| f.mutable)
                    && let Some((name, object)) = self.name(*base)
                {
                    let member = f.name.clone();
                    add(self, name, object, &member, Read::Fields(BTreeSet::from([(a, *index)])));
                }
            }
            ExprKind::Call { func, receiver: Some(r), .. } if is_method(&self.hir().funcs[func.0 as usize].kind) => {
                let ty = body.expr(bare(body, *r)).ty;
                if shared_class(self.hir(), ty).is_some()
                    && let Some((name, object)) = self.name(*r)
                {
                    let member = short(&self.hir().funcs[func.0 as usize].name).to_string();
                    let op = collection(self.hir(), ty).map(|c| self.sums.operation(*func, c));
                    match op {
                        Some(Some(false)) => add(self, name, object, &member, Read::Collection),
                        Some(_) => {}
                        None => {
                            let s = self.sums.of_call(*func, ty);
                            if s.writes.is_empty() && !s.reads.is_empty() {
                                add(self, name, object, &member, Read::Fields(s.reads));
                            }
                        }
                    }
                }
            }
            ExprKind::Local(_) => {
                if let Some(init) = self.given(e) {
                    self.reads(init, Some(at.unwrap_or(e)), seen, held, out);
                }
            }
            _ => {}
        }
        for c in children(body, e) {
            self.reads(c, at, seen, held, out);
        }
    }

    fn tests_of(&mut self, conds: &[ExprId], held: &[Name]) -> Vec<usize> {
        let mut out = Vec::new();
        let mut seen = HashSet::new();
        for c in conds {
            self.reads(*c, None, &mut seen, held, &mut out);
        }
        out
    }

    /// Whether `e` never goes on to what follows it.
    fn leaves(&self, e: ExprId) -> bool {
        let x = self.body.expr(e);
        if x.ty == Ty::Never {
            return true;
        }
        match &x.kind {
            ExprKind::Return(_) | ExprKind::Break(_) | ExprKind::Continue(_) => true,
            ExprKind::Builtin(Builtin::Fail, _) => true,
            ExprKind::Block { stmts, tail } => {
                stmts.iter().any(|s| match s {
                    Stmt::Expr(e) => self.leaves(*e),
                    _ => false,
                }) || tail.is_some_and(|t| self.leaves(t))
            }
            ExprKind::If { then, els: Some(els), .. } => self.leaves(*then) && self.leaves(*els),
            ExprKind::Match { arms, .. } => !arms.is_empty() && arms.iter().all(|a| self.leaves(a.body)),
            _ => false,
        }
    }

    /// The branches of a decision made by `tests`: each is walked with the
    /// tests active, and they stay so after it when a branch leaves.
    fn branches(&mut self, tests: Vec<usize>, branches: &[ExprId], held: &[Name], active: &mut Vec<usize>) {
        let base = active.len();
        let mut after = Vec::new();
        for b in branches {
            active.extend(&tests);
            self.walk(*b, held, active);
            if !self.leaves(*b) {
                after.extend_from_slice(&active[base + tests.len()..]);
            }
            active.truncate(base);
        }
        if branches.iter().any(|b| self.leaves(*b)) {
            active.extend(&tests);
        }
        active.extend(after);
    }

    fn walk(&mut self, e: ExprId, held: &[Name], active: &mut Vec<usize>) {
        let body = self.body;
        match &body.expr(e).kind {
            ExprKind::If { cond, then, els } => {
                self.walk(*cond, held, active);
                let tests = self.tests_of(&[*cond], held);
                let mut all = vec![*then];
                all.extend(els.iter().copied());
                self.branches(tests, &all, held, active);
            }
            ExprKind::Match { scrutinee, arms } => {
                let conds: Vec<ExprId> = scrutinee.iter().copied().chain(arms.iter().filter_map(|a| a.guard)).collect();
                for c in &conds {
                    self.walk(*c, held, active);
                }
                let tests = self.tests_of(&conds, held);
                let all: Vec<ExprId> = arms.iter().map(|a| a.body).collect();
                self.branches(tests, &all, held, active);
            }
            ExprKind::Builtin(Builtin::Require, args) => {
                for a in args {
                    self.walk(*a, held, active);
                }
                let tests = self.tests_of(&args[..args.len().min(1)], held);
                active.extend(tests);
            }
            ExprKind::While { cond, body: inner } => {
                let base = active.len();
                self.walk(*cond, held, active);
                let tests = self.tests_of(&[*cond], held);
                active.extend(tests);
                self.walk(*inner, held, active);
                active.truncate(base);
            }
            ExprKind::ForEach { list, body: inner, .. } => {
                self.walk(*list, held, active);
                self.scoped(*inner, held, active);
            }
            ExprKind::ForRange { start, end, body: inner, .. } => {
                self.walk(*start, held, active);
                self.walk(*end, held, active);
                self.scoped(*inner, held, active);
            }
            ExprKind::Lambda { body: inner, .. } => self.scoped(*inner, held, active),
            ExprKind::Async(lambda) => {
                // Another fiber: it holds none of the locks held here.
                if let ExprKind::Lambda { body: inner, .. } = body.expr(*lambda).kind {
                    self.scoped(inner, &[], active);
                }
            }
            ExprKind::Call { func, receiver, args, .. } => {
                if let Some(r) = receiver {
                    self.acts(e, *func, *r, active);
                }
                let hir = self.sums.hir;
                let def = &hir.funcs[func.0 as usize];
                let mut under = held.to_vec();
                if def.name == "locked" && def.span.file == hir.prelude_file {
                    under.extend(args.iter().filter_map(|(_, a)| self.name(*a)).map(|(n, _)| n));
                } else if let (FuncKind::Method { adt, .. }, Some(r)) = (&def.kind, receiver)
                    && hir.adts[adt.0 as usize].shared
                    && hir.adts[adt.0 as usize].fields.iter().any(|f| f.mutable)
                {
                    under.extend(self.name(*r).map(|(n, _)| n));
                }
                if let Some(r) = receiver {
                    self.walk(*r, held, active);
                }
                for (_, a) in args {
                    let inside = matches!(body.expr(*a).kind, ExprKind::Lambda { .. });
                    self.walk(*a, if inside { &under } else { held }, active);
                }
            }
            _ => {
                for c in children(body, e) {
                    self.walk(c, held, active);
                }
            }
        }
    }

    /// Code that ends without leaving what is around it: what it decides
    /// ends with it.
    fn scoped(&mut self, e: ExprId, held: &[Name], active: &mut Vec<usize>) {
        let base = active.len();
        self.walk(e, held, active);
        active.truncate(base);
    }

    /// The call `e` of `func` on `receiver`, when it may write what an
    /// active test read, and says nothing of whether it did.
    fn acts(&mut self, e: ExprId, func: FuncId, receiver: ExprId, active: &[usize]) {
        let body = self.body;
        if active.is_empty() || !is_method(&self.hir().funcs[func.0 as usize].kind) {
            return;
        }
        let ty = body.expr(bare(body, receiver)).ty;
        if shared_class(self.hir(), ty).is_none() {
            return;
        }
        let Some((name, object)) = self.name(receiver) else { return };
        if !active.iter().any(|i| self.tests[*i].name == name && !self.tests[*i].reported) {
            return;
        }
        let result = body.expr(e).ty;
        let says = result == Ty::Bool
            || matches!(result, Ty::Nullable(_))
            || self.hir().adt_of(result).is_some_and(|(a, _)| Some(a) == self.hir().result);
        if says && self.tested.contains(&e) {
            return;
        }
        let member = short(&self.hir().funcs[func.0 as usize].name).to_string();
        let what = format!("{object}.{member}");
        match collection(self.hir(), ty) {
            Some(c) => {
                if self.sums.operation(func, c) == Some(true) {
                    self.report(e, &name, active, &what, Some((c, member)), |r| matches!(r, Read::Collection));
                }
            }
            None => {
                let writes = self.sums.of_call(func, ty).writes;
                self.report(
                    e,
                    &name,
                    active,
                    &what,
                    None,
                    |r| matches!(r, Read::Fields(fs) if !fs.is_disjoint(&writes)),
                );
            }
        }
    }

    /// Reports the first test of `active` on `name` that `meets` accepts:
    /// one act, one warning, and no test is reported twice.
    fn report(
        &mut self,
        act: ExprId,
        name: &Name,
        active: &[usize],
        what: &str,
        op: Option<(AdtId, String)>,
        meets: impl Fn(&Read) -> bool,
    ) {
        let span = self.body.expr(act).span;
        let met: Vec<usize> = active
            .iter()
            .copied()
            .filter(|i| {
                let t = &self.tests[*i];
                !t.reported && t.name == *name && meets(&t.read)
            })
            .collect();
        if let Some(first) = met.first() {
            let t = &self.tests[*first];
            let line = line_of(&self.files[span.file], span.range);
            let object = &t.object;
            let help = match &op {
                Some((adt, member)) => single(&self.hir().adts[adt.0 as usize].name, member),
                None => {
                    let class = match &t.read {
                        Read::Fields(fs) => fs.first().map(|(a, _)| &self.hir().adts[a.0 as usize]),
                        Read::Collection => None,
                    };
                    let name = class.map(|c| c.name.as_str()).unwrap_or_default();
                    if class.is_some_and(|c| c.fields.iter().any(|f| f.mutable)) {
                        format!(
                            "do both in one method of `{name}`, or hold its lock over both: `locked({object}, {object}) {{ ... }}`"
                        )
                    } else {
                        // Without a `var` field it has no lock to hold.
                        format!("do both in one operation of its field, in a method of `{name}`")
                    }
                }
            };
            let message = format!(
                "{CHECK}: `{}` is tested here and `{what}` changes `{object}` on line {line}; another fiber can change `{object}` between the two",
                t.text
            );
            self.out.push(Diagnostic {
                file: t.file,
                range: t.range,
                message,
                help: Some(format!("{help}; `@Suppress(\"{CHECK}\")` on the function keeps it as it is")),
            });
        }
        for i in met {
            self.tests[i].reported = true;
        }
    }
}

/// The operation of 28.4 that does in one step what a test and `member`
/// do in two.
fn single(class: &str, member: &str) -> String {
    if matches!(class, "Atomic" | "AtomicArray" | "SeqLock" | "Counter") {
        return if class == "Atomic" {
            "do both in one step with `compareAndSet` or `update`".into()
        } else {
            "do both in one step with `update`, or in an `Atomic`".into()
        };
    }
    if class.ends_with("Map") && matches!(member, "set" | "put" | "putIfAbsent" | "putAll" | "replace" | "merge") {
        return "do both in one step with `putIfAbsent`, `getOrPut` or `compute`".into();
    }
    if matches!(member, "add" | "push" | "offer") {
        return format!(
            "call `{member}` alone and test its result, on a collection with a capacity if its size is the limit"
        );
    }
    format!("call `{member}` alone and test its result")
}

/// The line `range` starts on, from 1.
fn line_of(file: &Parse, range: TextRange) -> usize {
    let at = usize::from(range.start()).min(file.text().len());
    file.text().as_bytes()[..at].iter().filter(|b| **b == b'\n').count() + 1
}

// ---- unresponsive-cancellation (11.4) ----

/// What is around a loop that something may ask to stop.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Place {
    Timeout,
    Task,
    Test,
}

/// Finds the loops with no visible bound in `e`, inside a place.
fn unbounded_loops(
    hir: &Hir,
    f: FuncId,
    body: &Body,
    e: ExprId,
    place: Option<Place>,
    out: &mut Vec<(FuncId, ExprId, Place)>,
) {
    match &body.expr(e).kind {
        ExprKind::Async(lambda) => {
            for c in children(body, *lambda) {
                unbounded_loops(hir, f, body, c, Some(Place::Task), out);
            }
            return;
        }
        ExprKind::Call { func, args, .. } => {
            let def = &hir.funcs[func.0 as usize];
            if def.name == "timeout" && def.kind == FuncKind::Free && def.span.file == hir.prelude_file {
                for (_, a) in args {
                    let inside = matches!(body.expr(*a).kind, ExprKind::Lambda { .. });
                    unbounded_loops(hir, f, body, *a, if inside { Some(Place::Timeout) } else { place }, out);
                }
                return;
            }
        }
        ExprKind::While { cond, body: inner } => {
            if let Some(p) = place
                && !iterates(body, *inner)
                && !bounded(hir, body, *cond, *cond, *inner)
            {
                out.push((f, e, p));
            }
        }
        _ => {}
    }
    for c in children(body, e) {
        unbounded_loops(hir, f, body, c, place, out);
    }
}

/// Whether a loop is a `for` over something with an `iterator()`: the
/// checker writes `let x = it.next() ?? break` first in its body.
fn iterates(body: &Body, inner: ExprId) -> bool {
    let ExprKind::Block { stmts, .. } = &body.expr(inner).kind else { return false };
    let Some(Stmt::Let { init: Some(init), .. }) = stmts.first() else { return false };
    let ExprKind::Elvis { value, .. } = body.expr(*init).kind else { return false };
    let ExprKind::Call { receiver: Some(r), .. } = body.expr(value).kind else { return false };
    matches!(body.expr(r).kind, ExprKind::Local(l) if body.local(l).name == "<iterator>")
}

/// Whether the condition shows a bound: it reads something other than a
/// `Bool`, through a local, that the loop changes.
fn bounded(hir: &Hir, body: &Body, part: ExprId, cond: ExprId, inner: ExprId) -> bool {
    match &body.expr(part).kind {
        ExprKind::Logic(Logic::And, a, b) => bounded(hir, body, *a, cond, inner) || bounded(hir, body, *b, cond, inner),
        ExprKind::Logic(Logic::Or, a, b) => bounded(hir, body, *a, cond, inner) && bounded(hir, body, *b, cond, inner),
        ExprKind::Lambda { .. } => false,
        ExprKind::Local(_) | ExprKind::Field { .. } => match root_of(body, part) {
            Some(l) => {
                body.expr(part).ty != Ty::Bool
                    && (changes(hir, body, cond, l, true) || changes(hir, body, inner, l, false))
            }
            None => children(body, part).iter().any(|c| bounded(hir, body, *c, cond, inner)),
        },
        _ => children(body, part).iter().any(|c| bounded(hir, body, *c, cond, inner)),
    }
}

/// The local a place starts at: `node` of `node.next.value`.
fn root_of(body: &Body, e: ExprId) -> Option<LocalId> {
    match body.expr(bare(body, e)).kind {
        ExprKind::Local(l) => Some(l),
        ExprKind::Field { base, .. } => root_of(body, base),
        _ => None,
    }
}

/// Whether `e` may change what `l` leads to: it assigns it, calls a method
/// that changes it in place, or gives an object to a call. In the
/// condition itself a call on a shared object only looks at it.
fn changes(hir: &Hir, body: &Body, e: ExprId, l: LocalId, in_cond: bool) -> bool {
    let object = |x: ExprId| {
        hir.adt_of(body.expr(bare(body, x)).ty).is_some_and(|(a, _)| {
            let def = &hir.adts[a.0 as usize];
            def.kind == AdtKind::Class && !(in_cond && def.shared)
        })
    };
    let here = match &body.expr(e).kind {
        ExprKind::Block { stmts, .. } => stmts.iter().any(|s| {
            matches!(s, Stmt::Assign { target, .. } | Stmt::CompoundAssign { target, .. }
                if root_of(body, *target) == Some(l))
        }),
        ExprKind::Call { func, receiver, args, .. } => {
            let params = &hir.funcs[func.0 as usize].params;
            receiver.is_some_and(|r| root_of(body, r) == Some(l) && (mutates(hir, *func) || object(r)))
                || args.iter().any(|(i, a)| {
                    root_of(body, *a) == Some(l) && (params.get(*i).is_some_and(|p| p.inout) || object(*a))
                })
        }
        _ => false,
    };
    here || children(body, e).iter().any(|c| changes(hir, body, *c, l, in_cond))
}

/// How code entered without having met a cancellation point can be left
/// still without one.
#[derive(Debug, Default, Clone, Copy)]
struct Ways {
    /// To what follows it.
    next: bool,
    /// From the function.
    ret: bool,
    /// To the end, or to the next turn, of the loop that many further out.
    breaks: u32,
    continues: u32,
}

impl Ways {
    const ON: Ways = Ways { next: true, ret: false, breaks: 0, continues: 0 };

    /// The ways of `self`, `other` running after it or beside it.
    fn or(self, other: Ways, next: bool) -> Ways {
        Ways {
            next,
            ret: self.ret || other.ret,
            breaks: self.breaks | other.breaks,
            continues: self.continues | other.continues,
        }
    }

    fn then(self, other: impl FnOnce() -> Ways) -> Ways {
        if !self.next {
            return self;
        }
        let o = other();
        self.or(o, o.next)
    }

    fn beside(self, other: Ways) -> Ways {
        self.or(other, self.next || other.next)
    }
}

/// The summary "may return without meeting a cancellation point" of each
/// function asked for, by whether the functions it is given do: solved
/// from nothing up, so a function that never returns has it false.
struct Meets<'a> {
    hir: &'a Hir,
    known: BTreeMap<(FuncId, bool), bool>,
    changed: bool,
}

fn unresponsive(hir: &Hir, loops: &[(FuncId, ExprId, Place)], out: &mut Vec<Diagnostic>) {
    if loops.is_empty() {
        return;
    }
    let mut m = Meets { hir, known: BTreeMap::new(), changed: true };
    let mut turns = vec![false; loops.len()];
    while std::mem::take(&mut m.changed) {
        for (i, (f, e, _)) in loops.iter().enumerate() {
            let body = hir.funcs[f.0 as usize].body.as_ref().expect("a body with a loop");
            let ExprKind::While { cond, body: inner } = body.expr(*e).kind else { continue };
            let turn = m.turn(body, cond, inner, false);
            turns[i] = turn.next || turn.continues & 1 != 0;
        }
        let asked: Vec<(FuncId, bool)> = m.known.iter().filter(|(_, v)| !**v).map(|(k, _)| *k).collect();
        for (f, given) in asked {
            let Some(body) = &hir.funcs[f.0 as usize].body else { continue };
            let Some(root) = body.root else { continue };
            let w = m.ways(body, root, given);
            if w.next || w.ret {
                m.known.insert((f, given), true);
                m.changed = true;
            }
        }
    }
    for ((f, e, place), _) in loops.iter().zip(&turns).filter(|(_, t)| **t) {
        let body = hir.funcs[f.0 as usize].body.as_ref().expect("a body with a loop");
        let ExprKind::While { cond, .. } = body.expr(*e).kind else { continue };
        let span = body.expr(*e).span;
        let who = match place {
            Place::Timeout => "the `timeout` around it cannot stop it",
            Place::Task => "cancelling its task cannot stop it",
            Place::Test => "the test's time limit cannot stop it",
        };
        out.push(Diagnostic {
            file: span.file,
            range: TextRange::new(span.range.start(), body.expr(cond).span.range.end().max(span.range.start())),
            message: format!(
                "{UNRESPONSIVE}: this loop can go from one turn to the next without a cancellation point, so {who}"
            ),
            help: Some(format!(
                "call `checkCancelled()` on every path to the next turn; `@Suppress(\"{UNRESPONSIVE}\")` on the function keeps it as it is"
            )),
        });
    }
}

impl Meets<'_> {
    /// One turn of a loop: its condition, then its body.
    fn turn(&mut self, body: &Body, cond: ExprId, inner: ExprId, given: bool) -> Ways {
        let c = self.ways(body, cond, given);
        c.then(|| self.ways(body, inner, given))
    }

    fn seq(&mut self, body: &Body, all: &[ExprId], given: bool) -> Ways {
        let mut w = Ways::ON;
        for e in all {
            if !w.next {
                break;
            }
            let o = self.ways(body, *e, given);
            w = w.or(o, o.next);
        }
        w
    }

    /// The ways of `e`; `given`: whether the functions the body was given
    /// may return without meeting a cancellation point.
    fn ways(&mut self, body: &Body, e: ExprId, given: bool) -> Ways {
        match &body.expr(e).kind {
            ExprKind::Lambda { .. } => Ways::ON,
            // The block that starts a task waits for it at its end.
            ExprKind::Async(_) => Ways::default(),
            ExprKind::Await(x) => {
                let w = self.ways(body, *x, given);
                w.or(Ways::default(), false)
            }
            ExprKind::Return(v) => {
                let w = self.seq(body, v.as_slice(), given);
                Ways { ret: w.ret || w.next, next: false, ..w }
            }
            ExprKind::Break(n) => Ways { breaks: 1 << n.min(&31), ..Ways::default() },
            ExprKind::Continue(n) => Ways { continues: 1 << n.min(&31), ..Ways::default() },
            ExprKind::Try(x) => {
                let w = self.ways(body, *x, given);
                Ways { ret: w.ret || w.next, ..w }
            }
            ExprKind::Builtin(Builtin::WaitUntil, _) => Ways::default(),
            ExprKind::Builtin(Builtin::Fail, args) => {
                let w = self.seq(body, args, given);
                Ways { next: false, ..w }
            }
            // The message is made only on failure.
            ExprKind::Builtin(Builtin::Require | Builtin::Assert, args) => {
                self.seq(body, &args[..args.len().min(1)], given)
            }
            ExprKind::Elvis { value: a, default: b }
            | ExprKind::Logic(_, a, b)
            | ExprKind::SafeAccess { base: a, access: b, .. } => {
                let w = self.ways(body, *a, given);
                w.then(|| self.ways(body, *b, given).beside(Ways::ON))
            }
            ExprKind::If { cond, then, els } => {
                let w = self.ways(body, *cond, given);
                w.then(|| {
                    let t = self.ways(body, *then, given);
                    let e = els.map_or(Ways::ON, |x| self.ways(body, x, given));
                    t.beside(e)
                })
            }
            ExprKind::Match { scrutinee, arms } => {
                let w = self.seq(body, scrutinee.as_slice(), given);
                w.then(|| {
                    let mut all = Ways::default();
                    for a in arms {
                        let g = self.seq(body, a.guard.as_slice(), given);
                        all = all.beside(g.then(|| self.ways(body, a.body, given)));
                    }
                    all
                })
            }
            ExprKind::While { cond, body: inner } => {
                let c = self.ways(body, *cond, given);
                let always = matches!(body.expr(*cond).kind, ExprKind::Lit(Lit::Bool(true)));
                let w = c.then(|| self.ways(body, *inner, given));
                Self::after_loop(w, c.next && !always)
            }
            ExprKind::ForEach { list, body: inner, .. } => {
                let w = self.ways(body, *list, given);
                w.then(|| Self::after_loop(self.ways(body, *inner, given), true))
            }
            ExprKind::ForRange { start, end, body: inner, .. } => {
                let w = self.seq(body, &[*start, *end], given);
                w.then(|| Self::after_loop(self.ways(body, *inner, given), true))
            }
            ExprKind::CallC { .. } => Ways::default(),
            ExprKind::CallValue { callee, args } => {
                let mut all = vec![*callee];
                all.extend(args);
                let w = self.seq(body, &all, given);
                // A function given to this one: what the caller gave.
                let param =
                    matches!(body.expr(bare(body, *callee)).kind, ExprKind::Local(l) if body.params.contains(&l));
                Ways { next: w.next && param && given, ..w }
            }
            ExprKind::Call { func, receiver, args, defaults, .. } => {
                let mut all: Vec<ExprId> = receiver.iter().copied().collect();
                all.extend(args.iter().map(|(_, a)| *a));
                let w = self.seq(body, &all, given);
                if !w.next {
                    return w;
                }
                let funcs: Vec<ExprId> = args
                    .iter()
                    .map(|(_, a)| *a)
                    .filter(|a| matches!(body.expr(bare(body, *a)).ty, Ty::Fn(_)))
                    .collect();
                let gives = funcs.iter().all(|a| self.returns(body, *a, given));
                let mut next = true;
                let params = &self.hir.funcs[func.0 as usize].params;
                for i in defaults {
                    if let Some(d) = params.get(*i).and_then(|p| p.default) {
                        next &= self.function(d, false);
                    }
                }
                let to = targets(self.hir, *func, receiver.map(|r| body.expr(bare(body, r)).ty));
                // Through a trait, one implementation that meets none is enough.
                next = next && to.iter().any(|t| self.function(*t, gives));
                Ways { next, ..w }
            }
            _ => {
                let all = children(body, e);
                self.seq(body, &all, given)
            }
        }
    }

    /// What goes on after a loop whose turn has the ways `w`.
    fn after_loop(w: Ways, ends: bool) -> Ways {
        Ways { next: ends || w.breaks & 1 != 0, ret: w.ret, breaks: w.breaks >> 1, continues: w.continues >> 1 }
    }

    /// Whether the function value `e`, given to a call, may return without
    /// meeting a cancellation point; one that is not written there is
    /// taken to meet one.
    fn returns(&mut self, body: &Body, e: ExprId, given: bool) -> bool {
        match &body.expr(bare(body, e)).kind {
            ExprKind::Lambda { body: inner, .. } => {
                let w = self.ways(body, *inner, given);
                w.next || w.ret
            }
            ExprKind::Local(l) => given && body.params.contains(l),
            _ => false,
        }
    }

    fn function(&mut self, f: FuncId, given: bool) -> bool {
        let hir = self.hir;
        let def = &hir.funcs[f.0 as usize];
        let prelude = def.span.file == hir.prelude_file;
        if prelude
            && matches!(
                def.name.as_str(),
                "checkCancelled" | "sleep" | "__sleepFor" | "__clockSettle" | "readLine" | "__fs"
            )
        {
            return false;
        }
        if hir.foreign.contains(&f) {
            return false;
        }
        // Read already, a `lazy let` runs nothing.
        if hir.lazy_lets.contains_key(&f) {
            return true;
        }
        let provided = def.body.as_ref().is_none_or(|b| {
            b.root.is_none() || b.exprs.iter().any(|e| matches!(e.kind, ExprKind::Builtin(Builtin::Intrinsic, _)))
        });
        if provided {
            // The compiler's own functions meet none but those above; any
            // other without a body is code it cannot see.
            return prelude;
        }
        if let Some(v) = self.known.get(&(f, given)) {
            return *v;
        }
        self.known.insert((f, given), false);
        self.changed = true;
        false
    }
}
