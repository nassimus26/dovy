// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! `@MustConsume` (chapter 10.14): an instance of a type so marked must
//! reach one of the type's `@Consumes` methods on every path that leaves
//! the local holding it normally.
//!
//! The pass follows each function body once, with the set of locals that
//! hold such an instance and have not yet been consumed on the path
//! walked. A call of a `@Consumes` method on the local consumes it; any
//! other use of the local as a value (an argument, a stored or returned
//! value, a lambda's capture, the value of a block) hands the obligation
//! on, and the local is done with too. Calling its other methods and
//! reading its fields keep it pending. Where branches join, a local
//! pending on one of them stays pending; a loop's body may run no time,
//! unless the loop is `while true`, which leaves only by `break`, and what
//! a turn leaves pending arrives at the next. The body of a lambda is
//! walked as a function is. A name that a pattern or a `for` gives holds
//! the instance when nothing else does (`Walk::sole`). A local
//! still pending where its block ends, at a `return`, or at a `break` or
//! `continue` that leaves its loop is an error, and so is an instance made
//! and dropped in one statement. Paths that leave by a failure or by `?`
//! with an error are exempt: cleanup on those paths is what `use` and
//! `close` are for.

use crate::{Annotated, Body, Diagnostic, ExprId, ExprKind, FuncId, Hir, LocalId, PatId, PatKind, Stmt, Ty};

pub(crate) fn check(hir: &Hir, diags: &mut Vec<Diagnostic>) {
    if !hir.annotations.iter().any(|u| hir.builtin_name_of(u.ann) == Some("MustConsume")) {
        return;
    }
    for (i, def) in hir.funcs.iter().enumerate() {
        let Some(body) = &def.body else { continue };
        let Some(root) = body.root else { continue };
        let mut w = Walk {
            hir,
            body,
            func: FuncId(i as u32),
            scope: Vec::new(),
            loops: Vec::new(),
            declared: Vec::new(),
            quiet: 0,
            reported: Vec::new(),
            origin: Vec::new(),
            diags: Vec::new(),
        };
        if let Some(st) = w.expr(root, Vec::new()) {
            w.leave(&st, 0, "reaches the end of its function");
        }
        diags.extend(w.diags);
    }
}

/// The locals still to consume on the path walked; `None` once the path
/// has left (a `return`, a `break`, a failure).
type State = Vec<LocalId>;

/// An open loop: the lengths of `scope` and of `declared` at its start, and
/// what its `break`s and its `continue`s leave with.
struct Loop {
    scope: usize,
    declared: usize,
    breaks: Option<State>,
    turns: Option<State>,
}

struct Walk<'a> {
    hir: &'a Hir,
    body: &'a Body,
    func: FuncId,
    /// The tracked locals of the blocks open, in order.
    scope: Vec<LocalId>,
    loops: Vec<Loop>,
    /// The locals declared so far in the function or lambda walked.
    declared: Vec<LocalId>,
    /// Walking a turn for what it leaves to the next: nothing is reported.
    quiet: u32,
    reported: Vec<LocalId>,
    /// Where each tracked local was last given its instance.
    origin: Vec<(LocalId, ExprId)>,
    diags: Vec<Diagnostic>,
}

/// Whether nothing of an instance can be in a value of the type `ty`.
fn plain(ty: Ty) -> bool {
    matches!(ty, Ty::Unit | Ty::Bool | Ty::Char | Ty::Str | Ty::Int(_) | Ty::Float(_))
}

impl Walk<'_> {
    fn must(&self, ty: Ty) -> Option<String> {
        let (adt, _) = self.hir.adt_of(ty)?;
        self.hir.has_builtin(Annotated::Adt(adt), "MustConsume").then(|| self.hir.adts[adt.0 as usize].name.clone())
    }

    /// Whether `close` is one of the `@Consumes` methods of `ty`.
    fn consumes_by_close(&self, ty: Ty) -> bool {
        let Some((adt, _)) = self.hir.adt_of(ty) else { return false };
        (0..self.hir.funcs.len()).map(|i| FuncId(i as u32)).any(|f| {
            let d = &self.hir.funcs[f.0 as usize];
            matches!(d.kind, crate::FuncKind::Method { adt: a, .. } if a == adt)
                && d.name.rsplit('.').next() == Some("close")
                && self.hir.has_builtin(Annotated::Func(f), "Consumes")
        })
    }

    /// The `@Consumes` methods of `ty`, for the help.
    fn consumers(&self, ty: Ty) -> String {
        let Some((adt, _)) = self.hir.adt_of(ty) else { return String::new() };
        let names: Vec<String> = (0..self.hir.funcs.len())
            .map(|i| FuncId(i as u32))
            .filter(|f| matches!(self.hir.funcs[f.0 as usize].kind, crate::FuncKind::Method { adt: a, .. } if a == adt))
            .filter(|f| self.hir.has_builtin(Annotated::Func(*f), "Consumes"))
            .map(|f| {
                let n = &self.hir.funcs[f.0 as usize].name;
                format!("`{}`", n.rsplit('.').next().unwrap_or(n))
            })
            .collect();
        match names.len() {
            0 => "it has no `@Consumes` method".into(),
            1 => format!("call {}", names[0]),
            _ => format!("call {} or {}", names[..names.len() - 1].join(", "), names[names.len() - 1]),
        }
    }

    fn report(&mut self, l: LocalId, how: &str) {
        if self.quiet > 0 || self.reported.contains(&l) {
            return;
        }
        self.reported.push(l);
        let local = self.body.local(l);
        let ty_name = self.must(local.ty).unwrap_or_default();
        let span = match self.origin.iter().rev().find(|(x, _)| *x == l) {
            Some((_, e)) => self.body.expr(*e).span,
            None => self.hir.funcs[self.func.0 as usize].span,
        };
        self.diags.push(Diagnostic {
            file: span.file,
            range: span.range,
            message: format!(
                "`{}` holds a `{ty_name}`, which is `@MustConsume`, and {how} without being consumed",
                local.name
            ),
            help: Some(format!("{} on every path, or hand it on", self.consumers(local.ty))),
        });
    }

    /// Reports the instance that `e` makes and nothing holds.
    fn dropped(&mut self, e: ExprId) {
        let x = self.body.expr(e);
        let Some(name) = self.must(x.ty).filter(|_| self.quiet == 0) else { return };
        self.diags.push(Diagnostic {
            file: x.span.file,
            range: x.span.range,
            message: format!("this `{name}` is `@MustConsume`, and is dropped here without being consumed"),
            help: Some(format!("keep it in a local and {}", self.consumers(x.ty))),
        });
    }

    /// Whether `e` makes an instance of a `@MustConsume` type by calling its
    /// constructor.
    fn made(&self, e: ExprId) -> bool {
        let x = self.body.expr(e);
        self.must(x.ty).is_some()
            && matches!(x.kind, ExprKind::Call { func, .. }
                if matches!(self.hir.funcs[func.0 as usize].kind, crate::FuncKind::Ctor { .. }))
    }

    /// Whether what `from` gives is held by nothing else, so that the name
    /// a pattern or a `for` (`each`) takes from it holds the instance: it
    /// is made there, or in a local of this turn that is not read after. A
    /// parameter, a field and what an object lends out in a `for` are not.
    fn sole(&self, from: ExprId, each: bool) -> bool {
        let x = self.body.expr(from);
        match &x.kind {
            ExprKind::Local(l) => {
                let since = self.loops.last().map_or(0, |l| l.declared);
                self.declared[since..].contains(l)
                    && !self.body.exprs.iter().any(|o| match &o.kind {
                        ExprKind::Local(m) => m == l && o.span.range.start() > x.span.range.start(),
                        ExprKind::Lambda { captures, .. } => captures.contains(l),
                        _ => false,
                    })
            }
            ExprKind::Call { receiver, .. } => !each || receiver.is_none(),
            ExprKind::Field { .. } => false,
            _ => !each || matches!(x.kind, ExprKind::ListLit(_)),
        }
    }

    /// Walks what `f` does with `names`, each given its instance by `from`,
    /// to the end of it.
    fn holding(
        &mut self,
        names: Vec<LocalId>,
        from: ExprId,
        mut st: State,
        f: impl FnOnce(&mut Self, State) -> Option<State>,
    ) -> Option<State> {
        let mark = self.scope.len();
        for l in names {
            self.scope.push(l);
            self.origin.push((l, from));
            st.push(l);
        }
        let end = f(self, st);
        self.close(mark, end)
    }

    /// The end of what holds the locals of `scope[mark..]`.
    fn close(&mut self, mark: usize, st: Option<State>) -> Option<State> {
        if let Some(cur) = &st {
            self.leave(cur, mark, "reaches the end of its block");
        }
        let inner: Vec<LocalId> = self.scope.drain(mark..).collect();
        st.map(|mut s| {
            s.retain(|l| !inner.contains(l));
            s
        })
    }

    /// The names that `p` binds to a `@MustConsume` instance.
    fn bound(&self, p: PatId, out: &mut Vec<LocalId>) {
        match &self.body.pats[p.0 as usize].kind {
            PatKind::Bind(l) | PatKind::Type { bind: Some(l), .. } => {
                if self.must(self.body.local(*l).ty).is_some() && !out.contains(l) {
                    out.push(*l);
                }
            }
            PatKind::List { before, after, .. } => before.iter().chain(after).for_each(|p| self.bound(*p, out)),
            PatKind::Variant { fields, .. } | PatKind::Fields { fields, .. } => {
                fields.iter().for_each(|(_, p)| self.bound(*p, out));
            }
            PatKind::Or(ps) => ps.iter().for_each(|p| self.bound(*p, out)),
            PatKind::Some(p) => self.bound(*p, out),
            PatKind::Wild | PatKind::Lit(_) | PatKind::Range { .. } | PatKind::Null | PatKind::Type { .. } => {}
        }
    }

    /// The body of a lambda: it runs apart from what is around it.
    fn lambda(&mut self, e: ExprId, body: ExprId) {
        let scope = std::mem::take(&mut self.scope);
        let loops = std::mem::take(&mut self.loops);
        let declared = std::mem::take(&mut self.declared);
        self.expr(body, Vec::new());
        // A lambda that gives nothing drops what its body gives.
        if let Some((_, ret)) = self.hir.fn_of(self.body.expr(e).ty)
            && ret == Ty::Unit
            && self.made(body)
        {
            self.dropped(body);
        }
        (self.scope, self.loops, self.declared) = (scope, loops, declared);
    }

    /// Reports the locals of `scope[from..]` still pending in `st`.
    fn leave(&mut self, st: &State, from: usize, how: &str) {
        let pending: Vec<LocalId> = self.scope[from..].iter().copied().filter(|l| st.contains(l)).collect();
        for l in pending {
            self.report(l, how);
        }
    }

    fn join(a: Option<State>, b: Option<State>) -> Option<State> {
        match (a, b) {
            (None, x) | (x, None) => x,
            (Some(mut a), Some(b)) => {
                for l in b {
                    if !a.contains(&l) {
                        a.push(l);
                    }
                }
                Some(a)
            }
        }
    }

    fn drop_local(st: &mut State, l: LocalId) {
        st.retain(|x| *x != l);
    }

    fn expr(&mut self, e: ExprId, mut st: State) -> Option<State> {
        let x = self.body.expr(e);
        let out = match &x.kind {
            ExprKind::Local(l) => {
                Self::drop_local(&mut st, *l);
                Some(st)
            }
            ExprKind::Lambda { captures, body, .. } => {
                self.lambda(e, *body);
                for c in captures {
                    Self::drop_local(&mut st, *c);
                }
                Some(st)
            }
            ExprKind::Field { base, .. } => match self.body.expr(*base).kind {
                ExprKind::Local(_) => Some(st),
                _ => {
                    if self.made(*base) && plain(x.ty) {
                        self.dropped(*base);
                    }
                    self.expr(*base, st)
                }
            },
            ExprKind::Call { func, receiver, args, .. } => {
                let mut st = Some(st);
                if let Some(r) = receiver {
                    st = match (self.body.expr(*r).kind.clone(), st) {
                        (ExprKind::Local(l), Some(mut s)) => {
                            if self.hir.has_builtin(Annotated::Func(*func), "Consumes") {
                                Self::drop_local(&mut s, l);
                            }
                            Some(s)
                        }
                        (_, Some(s)) => {
                            let consumes = self.hir.has_builtin(Annotated::Func(*func), "Consumes");
                            if !consumes && self.made(*r) && plain(x.ty) {
                                self.dropped(*r);
                            }
                            self.expr(*r, s)
                        }
                        (_, None) => None,
                    };
                }
                for (_, a) in args {
                    st = self.expr(*a, st?);
                }
                st
            }
            ExprKind::Block { stmts, tail } => self.block(stmts, *tail, st),
            ExprKind::If { cond, then, els } => {
                let st = self.expr(*cond, st)?;
                let a = self.expr(*then, st.clone());
                let b = match els {
                    Some(els) => self.expr(*els, st),
                    None => Some(st),
                };
                Self::join(a, b)
            }
            ExprKind::Match { scrutinee, arms } => {
                let st = match scrutinee {
                    Some(s) => self.expr(*s, st)?,
                    None => st,
                };
                let mut out = None;
                for arm in arms {
                    let mut names = Vec::new();
                    if let (Some(p), Some(from)) = (arm.pat, *scrutinee)
                        && self.sole(from, false)
                    {
                        self.bound(p, &mut names);
                    }
                    let mut s = Some(st.clone());
                    if let Some(g) = arm.guard {
                        s = self.expr(g, s.unwrap());
                    }
                    if let Some(s) = s {
                        let from = scrutinee.unwrap_or(arm.body);
                        let end = self.holding(names, from, s, |w, s| w.expr(arm.body, s));
                        out = Self::join(out, end);
                    }
                }
                out
            }
            ExprKind::While { cond, body } => {
                let forever = matches!(self.body.expr(*cond).kind, ExprKind::Lit(crate::Lit::Bool(true)));
                self.looped(st, forever, |w, st| {
                    let st = w.expr(*cond, st);
                    let end = st.clone().and_then(|s| w.expr(*body, s));
                    (st, end)
                })
            }
            ExprKind::ForEach { var, list, body } => {
                let held = self.must(self.body.local(*var).ty).is_some() && self.sole(*list, true);
                let names = if held { vec![*var] } else { Vec::new() };
                let st = self.expr(*list, st)?;
                self.looped(st, false, |w, st| {
                    let end = w.holding(names.clone(), *list, st.clone(), |w, s| w.expr(*body, s));
                    (Some(st), end)
                })
            }
            ExprKind::ForRange { start, end, body, .. } => {
                let st = self.expr(*start, st)?;
                let st = self.expr(*end, st)?;
                self.looped(st, false, |w, st| {
                    let end = w.expr(*body, st.clone());
                    (Some(st), end)
                })
            }
            ExprKind::Break(out) | ExprKind::Continue(out) => {
                let leaving = matches!(x.kind, ExprKind::Break(_));
                if let Some(at) = self.loops.len().checked_sub(1 + *out as usize) {
                    let from = self.loops[at].scope;
                    self.leave(
                        &st,
                        from,
                        if leaving { "leaves its loop by `break`" } else { "leaves its loop's turn by `continue`" },
                    );
                    st.retain(|l| !self.scope[from..].contains(l));
                    let l = &mut self.loops[at];
                    let to = if leaving { &mut l.breaks } else { &mut l.turns };
                    *to = Self::join(to.take(), Some(st));
                }
                None
            }
            ExprKind::Return(v) => {
                let st = match v {
                    Some(v) => self.expr(*v, st)?,
                    None => st,
                };
                self.leave(&st, 0, "is left by `return`");
                None
            }
            ExprKind::Logic(_, a, b) | ExprKind::Elvis { value: a, default: b } => {
                let st = self.expr(*a, st)?;
                let other = self.expr(*b, st.clone());
                Self::join(Some(st), other)
            }
            ExprKind::SafeAccess { base, access, .. } => {
                let st = self.expr(*base, st)?;
                let other = self.expr(*access, st.clone());
                Self::join(Some(st), other)
            }
            _ => {
                let mut st = Some(st);
                for c in crate::effects::children(self.body, e) {
                    st = self.expr(c, st?);
                }
                st
            }
        };
        if x.ty == Ty::Never { None } else { out }
    }

    /// A loop entered with `st`. `turn` walks one turn and gives the state
    /// the loop ends with when it takes no other, and the one it leaves the
    /// turn with, which arrives at the top of the next. A turn consumes a
    /// local, gives it another instance or leaves it as it was, whatever
    /// the others do, so two walks find all there is.
    fn looped(
        &mut self,
        st: State,
        forever: bool,
        turn: impl Fn(&mut Self, State) -> (Option<State>, Option<State>),
    ) -> Option<State> {
        self.quiet += 1;
        let (_, end, _) = self.turn(st.clone(), &turn);
        self.quiet -= 1;
        let top = Self::join(Some(st), end)?;
        let (done, _, breaks) = self.turn(top, &turn);
        Self::join(if forever { None } else { done }, breaks)
    }

    /// One turn: the state the loop ends with before it, the one it leaves
    /// to the next, and that of its `break`s.
    fn turn(
        &mut self,
        st: State,
        turn: &impl Fn(&mut Self, State) -> (Option<State>, Option<State>),
    ) -> (Option<State>, Option<State>, Option<State>) {
        self.loops.push(Loop {
            scope: self.scope.len(),
            declared: self.declared.len(),
            breaks: None,
            turns: None,
        });
        let (done, end) = turn(self, st);
        let l = self.loops.pop().unwrap();
        self.declared.truncate(l.declared);
        (done, Self::join(end, l.turns), l.breaks)
    }

    fn block(&mut self, stmts: &[Stmt], tail: Option<ExprId>, st: State) -> Option<State> {
        let mark = self.scope.len();
        let mut st = Some(st);
        for s in stmts {
            let Some(cur) = st else { break };
            st = match s {
                Stmt::Let { local, init } => {
                    let mut next = match init {
                        Some(i) => self.expr(*i, cur),
                        None => Some(cur),
                    };
                    self.declared.push(*local);
                    if self.must(self.body.local(*local).ty).is_some() {
                        self.scope.push(*local);
                        if let Some(i) = init
                            && let Some(n) = next.as_mut()
                        {
                            n.push(*local);
                            self.origin.push((*local, *i));
                        }
                    }
                    next
                }
                // A `use` binding is held as a `let` is (10.14): its `close`
                // covers the failure paths, not the normal ones, unless
                // `close` is itself `@Consumes`.
                Stmt::Use { local, init, close } => {
                    let mut next = self.expr(*init, cur);
                    let _ = close;
                    let ty = self.body.local(*local).ty;
                    if !self.consumes_by_close(ty) && self.must(self.body.local(*local).ty).is_some() {
                        self.scope.push(*local);
                        if let Some(n) = next.as_mut() {
                            n.push(*local);
                            self.origin.push((*local, *init));
                        }
                    }
                    next
                }
                Stmt::Expr(x) => {
                    let next = self.expr(*x, cur);
                    let ex = self.body.expr(*x);
                    let consumed = matches!(&ex.kind, ExprKind::Call { func, .. }
                        if self.hir.has_builtin(Annotated::Func(*func), "Consumes"));
                    if !consumed
                        && !matches!(
                            ex.kind,
                            ExprKind::Local(_) | ExprKind::Block { .. } | ExprKind::If { .. } | ExprKind::Match { .. }
                        )
                    {
                        self.dropped(*x);
                    }
                    next
                }
                Stmt::Assign { target, value } | Stmt::CompoundAssign { target, value, .. } => {
                    let next = self.expr(*value, cur);
                    match (self.body.expr(*target).kind.clone(), next) {
                        (ExprKind::Local(l), Some(mut n)) => {
                            if self.scope.contains(&l) {
                                if n.contains(&l) {
                                    self.report(l, "is assigned again");
                                }
                                n.push(l);
                                self.origin.push((l, *value));
                            }
                            Some(n)
                        }
                        (ExprKind::Field { base, .. }, Some(n))
                            if matches!(self.body.expr(base).kind, ExprKind::Local(_)) =>
                        {
                            Some(n)
                        }
                        (_, Some(n)) => self.expr(*target, n),
                        (_, None) => None,
                    }
                }
            };
        }
        if let (Some(t), Some(cur)) = (tail, st.clone()) {
            st = self.expr(t, cur);
        }
        self.close(mark, st)
    }
}
