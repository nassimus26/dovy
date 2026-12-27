// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! `@Live` (chapter 33.2): a method so marked needs an object that is not
//! finished, and is not called through a name whose object certainly is.
//!
//! The pass follows each function body with the names whose object is
//! finished on the path walked: after `name.close()`, after a `@Consumes`
//! method that returns `Unit`, and after one that returns a `Result` once
//! its `?` let the program go on. Assigning the name or passing it `inout`
//! makes it unknown again. Where branches join, an object finished on one
//! of them only is *maybe* finished. A `@Live` call is an error on a
//! finished object, and the lint `maybe-finished` on one that may be.
//! What a lambda, a callee or another name finishes is not looked for, and
//! a lambda's body starts with nothing finished, since it may run at any
//! time.

use std::collections::HashSet;

use dovy_syntax::Parse;

use crate::costs::{Files, held_from, held_to};
use crate::{
    AdtId, AdtKind, Annotated, Body, Diagnostic, ExprId, ExprKind, FuncId, FuncKind, Hir, Lit, LocalId, PatId, PatKind,
    Stmt, TraitId, Ty,
};

/// `@Live` calls on an object that is certainly finished, and `@Live`
/// written where nothing can finish the object.
pub(crate) fn check(hir: &Hir, all: &[Parse], diags: &mut Vec<Diagnostic>) {
    let Some(marks) = Marks::of(hir) else { return };
    marks.placed(diags);
    diags.extend(marks.found(all, true));
}

/// The lint `maybe-finished`: `@Live` calls on an object that is finished
/// on some of the paths that arrive. Constants must have been computed,
/// for the text of `@Suppress`.
pub(crate) fn lint(hir: &Hir, all: &[Parse]) -> Vec<Diagnostic> {
    Marks::of(hir).map_or_else(Vec::new, |marks| marks.found(all, false))
}

/// The methods that matter, with those that implement or replace one.
struct Marks<'a> {
    hir: &'a Hir,
    closeable: Option<TraitId>,
    live: HashSet<FuncId>,
    consumes: HashSet<FuncId>,
    /// `close` of `Closeable`.
    closes: HashSet<FuncId>,
}

/// A `@Live` call on an object finished before it.
struct Found {
    call: ExprId,
    method: FuncId,
    /// The type of the receiver, and the name it is called through.
    ty: Ty,
    name: LocalId,
    done: Done,
}

/// How the object of a name was finished.
#[derive(Clone, Copy)]
struct Done {
    /// On every path that arrives.
    certain: bool,
    closed: bool,
    at: ExprId,
}

impl<'a> Marks<'a> {
    fn of(hir: &'a Hir) -> Option<Marks<'a>> {
        let live = held_to(hir, "Live");
        if live.is_empty() {
            return None;
        }
        let closeable = hir.traits.iter().position(|t| {
            t.name == "Closeable"
                && t.members.first().is_some_and(|m| hir.funcs[m.func.0 as usize].span.file == hir.prelude_file)
        });
        let close = closeable.map(|t| hir.traits[t].members[0].func);
        Some(Marks {
            hir,
            closeable: closeable.map(|t| TraitId(t as u32)),
            live,
            consumes: held_to(hir, "Consumes"),
            closes: held_from(hir, close.into_iter().collect()),
        })
    }

    /// Whether something can finish an instance of `adt`: it, or a class it
    /// extends, is `Closeable` or has a `@Consumes` method.
    fn can_finish(&self, adt: AdtId) -> bool {
        let mut at = Some(adt);
        while let Some(a) = at {
            let def = &self.hir.adts[a.0 as usize];
            if def.impls.iter().any(|i| Some(i.trait_ref.trait_) == self.closeable)
                || self
                    .consumes
                    .iter()
                    .any(|f| matches!(self.hir.funcs[f.0 as usize].kind, FuncKind::Method { adt: of, .. } if of == a))
            {
                return true;
            }
            at = def.parent.and_then(|p| self.hir.adt_of(p)).map(|(a, _)| a);
        }
        false
    }

    /// `@Live` is written on a method of a class that can be finished, or
    /// of a trait.
    fn placed(&self, diags: &mut Vec<Diagnostic>) {
        for u in &self.hir.annotations {
            let Annotated::Func(f) = u.owner else { continue };
            if self.hir.builtin_name_of(u.ann) != Some("Live") {
                continue;
            }
            let def = &self.hir.funcs[f.0 as usize];
            let (message, help) = match def.kind {
                FuncKind::Trait { trait_, index } if !self.hir.traits[trait_.0 as usize].members[index].is_static => {
                    continue;
                }
                FuncKind::Method { adt, .. } if self.hir.adts[adt.0 as usize].kind == AdtKind::Class => {
                    if self.can_finish(adt) {
                        continue;
                    }
                    let class = &self.hir.adts[adt.0 as usize].name;
                    (
                        format!(
                            "`{}` is `@Live`, but nothing finishes a `{class}`: it is not `Closeable` and has no `@Consumes` method",
                            def.name
                        ),
                        "remove `@Live`, or mark the method that finishes the object `@Consumes`",
                    )
                }
                _ => (
                    format!("`{}` is `@Live`, but it is not a method of a class or of a trait", def.name),
                    "`@Live` says that a method needs an object that is not finished; remove it here",
                ),
            };
            diags.push(Diagnostic { file: def.span.file, range: def.span.range, message, help: Some(help.into()) });
        }
    }

    /// The calls to report, those on a `certain`ly finished object or the
    /// others, in the order of the files.
    fn found(&self, all: &[Parse], certain: bool) -> Vec<Diagnostic> {
        let hir = self.hir;
        let mut out: Vec<Diagnostic> = Vec::new();
        let mut files = None;
        for (i, def) in hir.funcs.iter().enumerate() {
            let Some(body) = &def.body else { continue };
            let Some(root) = body.root else { continue };
            let calls = |set: &HashSet<FuncId>| {
                body.exprs.iter().any(|e| matches!(&e.kind, ExprKind::Call { func, .. } if set.contains(func)))
            };
            if !calls(&self.live) || !(calls(&self.closes) || calls(&self.consumes)) {
                continue;
            }
            if !certain && hir.lint_suppressed(FuncId(i as u32), "maybe-finished") {
                continue;
            }
            let mut w = Walk {
                marks: self,
                body,
                changed: changed_in_lambdas(hir, body),
                loops: vec![],
                quiet: 0,
                found: vec![],
            };
            w.expr(root, State::new());
            for f in w.found.iter().filter(|f| f.done.certain == certain) {
                let files = files.get_or_insert_with(|| Files::new(all));
                let d = self.report(body, f, files);
                if !out.iter().any(|o| o.file == d.file && o.range == d.range) {
                    out.push(d);
                }
            }
        }
        out.sort_by_key(|d| (d.file, d.range.start()));
        out
    }

    fn report(&self, body: &Body, f: &Found, files: &Files) -> Diagnostic {
        let span = body.expr(f.call).span;
        let method = &self.hir.funcs[f.method.0 as usize].name;
        let method = method.rsplit('.').next().unwrap_or(method);
        let name = &body.local(f.name).name;
        let how = if f.done.closed { "closed" } else { "consumed" };
        let line = files.line(body.expr(f.done.at).span);
        let needs = format!("`{method}` needs a live `{}`, and `{name}`", self.hir.show(f.ty));
        let (message, help) = if f.done.certain {
            (
                format!("{needs} was {how} on line {line}"),
                format!("call `{method}` before that, or give `{name}` a new object"),
            )
        } else {
            (
                format!("maybe-finished: {needs} may have been {how} on line {line}"),
                format!(
                    "call `{method}` only on the paths where `{name}` is live, or write `@Suppress(\"maybe-finished\")` on the function"
                ),
            )
        };
        Diagnostic { file: span.file, range: span.range, message, help: Some(help) }
    }
}

/// The locals that a lambda assigns or passes `inout`: what they hold can
/// change at any time.
fn changed_in_lambdas(hir: &Hir, body: &Body) -> HashSet<LocalId> {
    let mut out = HashSet::new();
    for x in &body.exprs {
        let ExprKind::Lambda { body: inner, locals, .. } = &x.kind else { continue };
        let mut todo = vec![*inner];
        let mut change = |e: ExprId| {
            if let ExprKind::Local(l) = body.expr(e).kind
                && !(locals.0..locals.1).contains(&l.0)
            {
                out.insert(l);
            }
        };
        while let Some(e) = todo.pop() {
            match &body.expr(e).kind {
                ExprKind::Block { stmts, .. } => {
                    for s in stmts {
                        if let Stmt::Assign { target, .. } | Stmt::CompoundAssign { target, .. } = s {
                            change(*target);
                        }
                    }
                }
                ExprKind::Call { func, args, .. } => {
                    for (p, a) in args {
                        if hir.funcs[func.0 as usize].params[*p].inout {
                            change(*a);
                        }
                    }
                }
                _ => {}
            }
            todo.extend(crate::effects::children(body, e));
        }
    }
    out
}

/// The names whose object is finished, or may be, on the path walked.
type State = Vec<(LocalId, Done)>;

/// The states a loop's `break`s and `continue`s leave with.
#[derive(Default)]
struct Loop {
    breaks: Option<State>,
    turns: Option<State>,
}

struct Walk<'a> {
    marks: &'a Marks<'a>,
    body: &'a Body,
    changed: HashSet<LocalId>,
    loops: Vec<Loop>,
    /// Above 0 while a loop's body is walked for what it leaves only.
    quiet: u32,
    found: Vec<Found>,
}

fn forget(st: &mut State, l: LocalId) {
    st.retain(|(x, _)| *x != l);
}

/// What holds where two paths meet; `None` is a path that does not arrive.
fn join(a: Option<State>, b: Option<State>) -> Option<State> {
    let (mut a, b) = match (a, b) {
        (None, x) | (x, None) => return x,
        (Some(a), Some(b)) => (a, b),
    };
    for (l, d) in &mut a {
        d.certain &= b.iter().any(|(x, o)| x == l && o.certain);
    }
    for (l, d) in b {
        if !a.iter().any(|(x, _)| *x == l) {
            a.push((l, Done { certain: false, ..d }));
        }
    }
    Some(a)
}

impl Walk<'_> {
    /// The name a receiver is, seen through what only changes its type.
    fn name(&self, mut e: ExprId) -> Option<LocalId> {
        loop {
            match self.body.expr(e).kind {
                ExprKind::NonNull(x) | ExprKind::Upcast(x) | ExprKind::Downcast(x) | ExprKind::ToDyn(x) => e = x,
                ExprKind::Local(l) => {
                    return (!self.body.local(l).is_self && !self.changed.contains(&l)).then_some(l);
                }
                _ => return None,
            }
        }
    }

    /// `e`, a call that returned, finished the object of its receiver.
    fn finish(&self, e: ExprId, closed: bool, st: &mut State) {
        let ExprKind::Call { receiver: Some(r), .. } = &self.body.expr(e).kind else { return };
        let Some(l) = self.name(*r) else { return };
        if !st.iter().any(|(x, d)| *x == l && d.certain) {
            forget(st, l);
            st.push((l, Done { certain: true, closed, at: e }));
        }
    }

    fn exprs(&mut self, es: impl IntoIterator<Item = ExprId>, st: State) -> Option<State> {
        let mut st = st;
        for e in es {
            st = self.expr(e, st)?;
        }
        Some(st)
    }

    fn expr(&mut self, e: ExprId, st: State) -> Option<State> {
        let out = self.step(e, st);
        if self.body.expr(e).ty == Ty::Never { None } else { out }
    }

    fn step(&mut self, e: ExprId, st: State) -> Option<State> {
        let body = self.body;
        match &body.expr(e).kind {
            ExprKind::Lambda { body: inner, .. } => {
                let loops = std::mem::take(&mut self.loops);
                self.expr(*inner, State::new());
                self.loops = loops;
                Some(st)
            }
            ExprKind::Call { func, receiver, args, .. } => {
                let mut st = self.exprs(receiver.iter().copied().chain(args.iter().map(|(_, a)| *a)), st)?;
                if let Some(r) = receiver
                    && self.quiet == 0
                    && self.marks.live.contains(func)
                    && let Some(name) = self.name(*r)
                    && let Some((_, done)) = st.iter().find(|(x, _)| *x == name)
                {
                    self.found.push(Found { call: e, method: *func, ty: body.expr(*r).ty, name, done: *done });
                }
                let closes = self.marks.closes.contains(func);
                if closes || (body.expr(e).ty == Ty::Unit && self.marks.consumes.contains(func)) {
                    self.finish(e, closes, &mut st);
                }
                for (p, a) in args {
                    if self.marks.hir.funcs[func.0 as usize].params[*p].inout
                        && let ExprKind::Local(l) = body.expr(*a).kind
                    {
                        forget(&mut st, l);
                    }
                }
                Some(st)
            }
            // Past the `?`, the call succeeded.
            ExprKind::Try(x) => {
                let mut st = self.expr(*x, st)?;
                if let ExprKind::Call { func, .. } = &body.expr(*x).kind
                    && self.marks.consumes.contains(func)
                    && self.marks.hir.adt_of(body.expr(*x).ty).is_some_and(|(a, _)| Some(a) == self.marks.hir.result)
                {
                    self.finish(*x, false, &mut st);
                }
                Some(st)
            }
            ExprKind::Block { stmts, tail } => {
                let mut st = st;
                for s in stmts {
                    st = self.stmt(s, st)?;
                }
                self.exprs(*tail, st)
            }
            ExprKind::If { cond, then, els } => {
                let st = self.expr(*cond, st)?;
                let other = match els {
                    Some(els) => self.expr(*els, st.clone()),
                    None => Some(st.clone()),
                };
                join(self.expr(*then, st), other)
            }
            ExprKind::Match { scrutinee, arms } => {
                // A guard that fails leaves its state to the arms after it.
                let mut next = Some(self.exprs(*scrutinee, st)?);
                let mut out = None;
                for arm in arms {
                    let Some(mut st) = next.clone() else { break };
                    if let Some(p) = arm.pat {
                        self.bound(p, &mut st);
                    }
                    let taken = match arm.guard {
                        Some(g) => {
                            let after = self.expr(g, st);
                            next = join(next, after.clone());
                            after
                        }
                        None => Some(st),
                    };
                    if let Some(st) = taken {
                        out = join(out, self.expr(arm.body, st));
                    }
                }
                out
            }
            ExprKind::Matches { value, pat } => {
                let mut st = self.expr(*value, st)?;
                self.bound(*pat, &mut st);
                Some(st)
            }
            ExprKind::While { cond, body: inner } => {
                let forever = matches!(body.expr(*cond).kind, ExprKind::Lit(Lit::Bool(true)));
                self.looped(st, forever, |w, st| {
                    let st = w.expr(*cond, st);
                    let end = st.clone().and_then(|s| w.expr(*inner, s));
                    (st, end)
                })
            }
            ExprKind::ForEach { var, list, body: inner } => {
                let st = self.expr(*list, st)?;
                self.each(*var, *inner, st)
            }
            ExprKind::ForRange { var, start, end, body: inner, .. } => {
                let st = self.exprs([*start, *end], st)?;
                self.each(*var, *inner, st)
            }
            ExprKind::Break(out) | ExprKind::Continue(out) => {
                let leaves = matches!(body.expr(e).kind, ExprKind::Break(_));
                let at = self.loops.len().checked_sub(1 + *out as usize)?;
                let l = &mut self.loops[at];
                let to = if leaves { &mut l.breaks } else { &mut l.turns };
                *to = join(to.take(), Some(st));
                None
            }
            ExprKind::Return(v) => {
                self.exprs(*v, st);
                None
            }
            ExprKind::Logic(_, a, b) | ExprKind::Elvis { value: a, default: b } => {
                let st = self.expr(*a, st)?;
                join(Some(st.clone()), self.expr(*b, st))
            }
            ExprKind::SafeAccess { base, tmp, access } => {
                let mut st = self.expr(*base, st)?;
                forget(&mut st, *tmp);
                join(Some(st.clone()), self.expr(*access, st))
            }
            _ => self.exprs(crate::effects::children(body, e), st),
        }
    }

    fn stmt(&mut self, s: &Stmt, st: State) -> Option<State> {
        match s {
            Stmt::Let { local, init } => {
                let mut st = self.exprs(*init, st)?;
                forget(&mut st, *local);
                Some(st)
            }
            // Its `close` runs when the block ends, after every call here.
            Stmt::Use { local, init, .. } => {
                let mut st = self.expr(*init, st)?;
                forget(&mut st, *local);
                Some(st)
            }
            Stmt::Expr(x) => self.expr(*x, st),
            Stmt::Assign { target, value } | Stmt::CompoundAssign { target, value, .. } => {
                let mut st = self.exprs([*value, *target], st)?;
                if let ExprKind::Local(l) = self.body.expr(*target).kind {
                    forget(&mut st, l);
                }
                Some(st)
            }
        }
    }

    /// The names a pattern binds start again.
    fn bound(&self, p: PatId, st: &mut State) {
        match &self.body.pats[p.0 as usize].kind {
            PatKind::Bind(l) | PatKind::Type { bind: Some(l), .. } => forget(st, *l),
            PatKind::List { before, after, whole, .. } => {
                for p in before.iter().chain(after) {
                    self.bound(*p, st);
                }
                if let Some(l) = whole {
                    forget(st, *l);
                }
            }
            PatKind::Variant { fields, .. } | PatKind::Fields { fields, .. } => {
                for (_, p) in fields {
                    self.bound(*p, st);
                }
            }
            PatKind::Or(ps) => {
                for p in ps {
                    self.bound(*p, st);
                }
            }
            PatKind::Some(p) => self.bound(*p, st),
            PatKind::Wild | PatKind::Lit(_) | PatKind::Range { .. } | PatKind::Null | PatKind::Type { .. } => {}
        }
    }

    fn each(&mut self, var: LocalId, inner: ExprId, st: State) -> Option<State> {
        self.looped(st, false, |w, st| {
            let mut turn = st.clone();
            forget(&mut turn, var);
            (Some(st), w.expr(inner, turn))
        })
    }

    /// A loop entered with `st`. `turn` walks one turn and gives the state
    /// the loop ends with when it takes no other, and the one it leaves the
    /// turn with. What a turn leaves arrives at the top of the next, so the
    /// turn is walked once for that and once to report: a turn finishes a
    /// name, renews it or leaves it as it was, whatever the others do, so
    /// a third walk would find nothing more.
    fn looped(
        &mut self,
        st: State,
        forever: bool,
        turn: impl Fn(&mut Self, State) -> (Option<State>, Option<State>),
    ) -> Option<State> {
        self.quiet += 1;
        self.loops.push(Loop::default());
        let (_, end) = turn(self, st.clone());
        let turns = self.loops.pop().and_then(|l| l.turns);
        self.quiet -= 1;
        let top = join(Some(st), join(end, turns))?;
        self.loops.push(Loop::default());
        let (done, _) = turn(self, top);
        let breaks = self.loops.pop().and_then(|l| l.breaks);
        join(if forever { None } else { done }, breaks)
    }
}
