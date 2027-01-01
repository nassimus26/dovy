// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Function values handed to a function that calls them, for the lock
//! proof (chapter 11.6): under a lock, `each(self.handler)` runs `handler`
//! as `self.handler()` does. A lambda counts where it is written, and a
//! parameter is accounted for by the caller, so only the other values
//! matter: a field, a variable, the result of a call.

use std::collections::{BTreeMap, BTreeSet, HashSet};

use crate::effects::{Facts, Node};
use crate::{Body, ExprId, ExprKind, FuncId, Hir, LocalId, Stmt, Ty};

/// The place of the receiver among what a call gives.
pub(crate) const RECEIVER: usize = usize::MAX;

/// A function value a call gives.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum Handed {
    /// The function's own parameter.
    Param(usize),
    /// Any function of this type.
    Held(Ty),
}

/// What the locals of a body hold, as far as handing them on goes.
#[derive(Default)]
pub(crate) struct Places {
    /// The function's own parameters, by place.
    params: BTreeMap<LocalId, usize>,
    /// Those of its lambdas, which whoever runs the lambda accounts for.
    inner: BTreeSet<LocalId>,
    /// A `let`, with what it is given.
    lets: BTreeMap<LocalId, ExprId>,
}

impl Places {
    pub(crate) fn new(hir: &Hir, f: FuncId, body: &Body) -> Places {
        let before = body.params.len().saturating_sub(hir.funcs[f.0 as usize].params.len());
        let mut out = Places::default();
        for (i, p) in body.params.iter().enumerate() {
            out.params.insert(*p, if i < before { RECEIVER } else { i - before });
        }
        for e in &body.exprs {
            match &e.kind {
                ExprKind::Lambda { params, .. } => out.inner.extend(params.iter().copied()),
                ExprKind::Block { stmts, .. } => {
                    for s in stmts {
                        if let Stmt::Let { local, init: Some(init) } = s
                            && !body.local(*local).mutable
                        {
                            out.lets.insert(*local, *init);
                        }
                    }
                }
                ExprKind::SafeAccess { base, tmp, .. } => {
                    out.lets.insert(*tmp, *base);
                }
                _ => {}
            }
        }
        out
    }

    /// The places of the function's own parameters that are functions.
    pub(crate) fn functions<'a>(&'a self, hir: &'a Hir, body: &'a Body) -> impl Iterator<Item = usize> + 'a {
        let is_function = |t: Ty| matches!(hir.inner(t).unwrap_or(t), Ty::Fn(_));
        self.params.iter().filter(move |(l, _)| is_function(body.local(**l).ty)).map(|(_, k)| *k)
    }

    /// The place of the parameter `e` is, if it is one.
    pub(crate) fn param(&self, body: &Body, e: ExprId) -> Option<usize> {
        match body.expr(e).kind {
            ExprKind::Local(l) => self.params.get(&l).copied(),
            _ => None,
        }
    }

    /// The function values `e` may be, but for lambdas and for those whose
    /// type is marked `@NoSuspend`.
    pub(crate) fn values(&self, hir: &Hir, body: &Body, e: ExprId, depth: usize, out: &mut Vec<Handed>) {
        let t = body.expr(e).ty;
        let t = hir.inner(t).unwrap_or(t);
        if !matches!(t, Ty::Fn(_)) || hir.fn_marks(t).no_suspend {
            return;
        }
        let mut each = |es: &[ExprId]| {
            for x in es {
                self.values(hir, body, *x, depth + 1, out);
            }
        };
        match &body.expr(e).kind {
            _ if depth > 32 => out.push(Handed::Held(t)),
            ExprKind::Lambda { .. } => {}
            ExprKind::Local(l) => match (self.params.get(l), self.lets.get(l)) {
                (Some(k), _) => out.push(Handed::Param(*k)),
                _ if self.inner.contains(l) => {}
                (_, Some(init)) => each(&[*init]),
                _ => out.push(Handed::Held(t)),
            },
            ExprKind::Lift(x) | ExprKind::NonNull(x) | ExprKind::Downcast(x) => each(&[*x]),
            ExprKind::Block { tail: Some(x), .. } => each(&[*x]),
            ExprKind::If { then, els: Some(els), .. } => each(&[*then, *els]),
            ExprKind::Elvis { value, default } => each(&[*value, *default]),
            ExprKind::Match { arms, .. } => each(&arms.iter().map(|a| a.body).collect::<Vec<_>>()),
            _ => out.push(Handed::Held(t)),
        }
    }

    /// What a call gives at each place, the receiver first.
    pub(crate) fn given(
        &self,
        hir: &Hir,
        body: &Body,
        receiver: Option<ExprId>,
        args: &[(usize, ExprId)],
    ) -> Vec<(usize, Handed)> {
        let mut out = Vec::new();
        for (k, a) in receiver.iter().map(|r| (RECEIVER, *r)).chain(args.iter().copied()) {
            let mut values = Vec::new();
            self.values(hir, body, a, 0, &mut values);
            out.extend(values.into_iter().map(|v| (k, v)));
        }
        out
    }
}

/// The parameters each function may call, itself or by handing them on.
pub(crate) fn called(facts: &BTreeMap<Node, Facts>) -> HashSet<(FuncId, usize)> {
    let of = |n: &Node| match n {
        Node::Func(f) | Node::Lambda(f, _) => *f,
    };
    let mut out: HashSet<(FuncId, usize)> = HashSet::new();
    let mut on: Vec<(&[FuncId], usize, (FuncId, usize))> = Vec::new();
    for (n, x) in facts {
        out.extend(x.param_calls.iter().map(|k| (of(n), *k)));
        for (to, k, v) in &x.hands {
            if let Handed::Param(p) = v {
                on.push((to, *k, (of(n), *p)));
            }
        }
    }
    loop {
        let before = out.len();
        for (to, k, mine) in &on {
            if !out.contains(mine) && to.iter().any(|g| out.contains(&(*g, *k))) {
                out.insert(*mine);
            }
        }
        if out.len() == before {
            return out;
        }
    }
}
