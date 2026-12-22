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
//! unless the loop is `while true`, which leaves only by `break`. A local
//! still pending where its block ends, at a `return`, or at a `break` or
//! `continue` that leaves its loop is an error, and so is an instance made
//! and dropped in one statement. Paths that leave by a failure or by `?`
//! with an error are exempt: cleanup on those paths is what `use` and
//! `close` are for.

use crate::{Annotated, Body, Diagnostic, ExprId, ExprKind, FuncId, Hir, LocalId, Stmt, Ty};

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

struct Walk<'a> {
    hir: &'a Hir,
    body: &'a Body,
    func: FuncId,
    /// The tracked locals of the blocks open, in order.
    scope: Vec<LocalId>,
    /// Each open loop: the length of `scope` at its start, whether it is
    /// `while true`, and the states its `break`s leave with.
    loops: Vec<(usize, bool, Vec<State>)>,
    reported: Vec<LocalId>,
    /// Where each tracked local was last given its instance.
    origin: Vec<(LocalId, ExprId)>,
    diags: Vec<Diagnostic>,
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
        if self.reported.contains(&l) {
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
            ExprKind::Lambda { captures, .. } => {
                for c in captures {
                    Self::drop_local(&mut st, *c);
                }
                Some(st)
            }
            ExprKind::Field { base, .. } => match self.body.expr(*base).kind {
                ExprKind::Local(_) => Some(st),
                _ => self.expr(*base, st),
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
                        (_, Some(s)) => self.expr(*r, s),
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
                    let mut s = Some(st.clone());
                    if let Some(g) = arm.guard {
                        s = self.expr(g, s.unwrap());
                    }
                    if let Some(s) = s {
                        out = Self::join(out, self.expr(arm.body, s));
                    }
                }
                out
            }
            ExprKind::While { cond, body } => {
                let forever = matches!(self.body.expr(*cond).kind, ExprKind::Lit(crate::Lit::Bool(true)));
                let st = self.expr(*cond, st)?;
                self.looped(*body, st, forever)
            }
            ExprKind::ForEach { list, body, .. } => {
                let st = self.expr(*list, st)?;
                self.looped(*body, st, false)
            }
            ExprKind::ForRange { start, end, body, .. } => {
                let st = self.expr(*start, st)?;
                let st = self.expr(*end, st)?;
                self.looped(*body, st, false)
            }
            ExprKind::Break(_) | ExprKind::Continue(_) => {
                let leaving = matches!(x.kind, ExprKind::Break(_));
                if let Some((from, _, _)) = self.loops.last() {
                    let from = *from;
                    self.leave(
                        &st,
                        from,
                        if leaving { "leaves its loop by `break`" } else { "leaves its loop's turn by `continue`" },
                    );
                    let inner: Vec<LocalId> = self.scope[from..].to_vec();
                    st.retain(|l| !inner.contains(l));
                    if leaving && let Some(l) = self.loops.last_mut() {
                        l.2.push(st);
                    }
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

    fn looped(&mut self, body: ExprId, st: State, forever: bool) -> Option<State> {
        self.loops.push((self.scope.len(), forever, Vec::new()));
        let end = self.expr(body, st.clone());
        let (_, _, breaks) = self.loops.pop().unwrap();
        let mut out = if forever { None } else { Self::join(Some(st), end) };
        for b in breaks {
            out = Self::join(out, Some(b));
        }
        out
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
                        && let Some(name) = self.must(ex.ty)
                    {
                        self.diags.push(Diagnostic {
                            file: ex.span.file,
                            range: ex.span.range,
                            message: format!(
                                "this `{name}` is `@MustConsume`, and is dropped here without being consumed"
                            ),
                            help: Some(format!("keep it in a local and {}", self.consumers(ex.ty))),
                        });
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
        if let Some(cur) = &st {
            self.leave(cur, mark, "reaches the end of its block");
        }
        let inner: Vec<LocalId> = self.scope.drain(mark..).collect();
        st.map(|mut s| {
            s.retain(|l| !inner.contains(l));
            s
        })
    }
}
