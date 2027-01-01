// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Counters that cannot overflow (chapter 27.4).
//!
//! `var inside = 0` before `for _ in 0..<n { if d2 < 1.0 { inside += 1 } }`
//! counts at most one a turn, and a loop over a range that starts at 0
//! turns at most `Int.max` times: the count can reach `Int.max` but never
//! pass it. Its check can never fail, and while it is there the optimizer
//! must keep a branch for it, so the `if` around the count cannot become a
//! conditional add: on random data that branch is mispredicted a third of
//! the time. Such a count is written unchecked.
//!
//! A variable qualifies when it is a plain local of `Int` (no lambda
//! captures it, it is no `inout` parameter and is never passed as one),
//! starts at a literal `c` from 0 up, and is changed only by one `+= 1`
//! that sits in the body of one loop and in no loop nested in it. The
//! loop is a `for` over a range whose start is a literal of at least `c`
//! (`c + 1` for `...`), or over a list, which has at most `Int.max`
//! elements; and the variable is declared in the same loop nest as the
//! loop, so it starts again each time the loop does.

use std::collections::{HashMap, HashSet};

use dovy_hir as hir;
use dovy_hir::{ExprId, ExprKind, Ty};

use super::FnLower;

#[derive(Default)]
struct Seen {
    /// The literal it starts at, and the loops around its declaration.
    start: Option<(i64, Vec<ExprId>)>,
    /// Each `+= 1`, with the loops around it, innermost last.
    adds: Vec<Vec<ExprId>>,
    /// Changed some other way.
    other: bool,
}

impl<'b, 'c> FnLower<'b, 'c> {
    /// The locals whose `+= 1` is written unchecked.
    pub(super) fn bounded_counters(&self) -> HashSet<hir::LocalId> {
        let Some(root) = self.body.root else { return HashSet::new() };
        let mut seen: HashMap<hir::LocalId, Seen> = HashMap::new();
        let mut loops = Vec::new();
        self.counter_walk(root, &mut loops, &mut seen);
        seen.into_iter()
            .filter(|(l, s)| {
                let d = self.body.local(*l);
                if s.other || s.adds.len() != 1 || !d.mutable || !self.plain_local(*l) {
                    return false;
                }
                if !matches!(d.ty, Ty::Int(t) if t.bits() == 64 && t.signed()) {
                    return false;
                }
                let Some((c, outer)) = &s.start else { return false };
                let around = &s.adds[0];
                let Some((&lp, enclosing)) = around.split_last() else { return false };
                enclosing == outer.as_slice() && self.counter_loop_bound(lp, *c)
            })
            .map(|(l, _)| l)
            .collect()
    }

    /// Whether loop `lp` turns few enough times for a count from `c`.
    fn counter_loop_bound(&self, lp: ExprId, c: i64) -> bool {
        match self.body.expr(lp).kind {
            ExprKind::ForRange { start, inclusive, .. } => match self.body.expr(start).kind {
                ExprKind::Lit(hir::Lit::Int(a)) => a >= i128::from(c) + i128::from(inclusive),
                _ => false,
            },
            ExprKind::ForEach { list, .. } => {
                let ty = self.ty(list);
                self.l.tys.adt_of(ty).is_some_and(|(adt, _)| Some(adt) == self.l.hir.list)
            }
            _ => false,
        }
    }

    fn counter_walk(&self, e: ExprId, loops: &mut Vec<ExprId>, seen: &mut HashMap<hir::LocalId, Seen>) {
        let local = |x: ExprId| match self.body.expr(x).kind {
            ExprKind::Local(l) => Some(l),
            _ => None,
        };
        match &self.body.expr(e).kind {
            ExprKind::Block { stmts, .. } => {
                for s in stmts {
                    match s {
                        hir::Stmt::Let { local: l, init } => {
                            let lit = init.and_then(|i| match self.body.expr(i).kind {
                                ExprKind::Lit(hir::Lit::Int(v)) if (0..=i128::from(i64::MAX)).contains(&v) => {
                                    Some(v as i64)
                                }
                                _ => None,
                            });
                            let entry = seen.entry(*l).or_default();
                            match (lit, &entry.start) {
                                (Some(v), None) => entry.start = Some((v, loops.clone())),
                                _ => entry.other = true,
                            }
                        }
                        hir::Stmt::CompoundAssign { target, op: hir::BinOp::Add, value }
                            if local(*target).is_some()
                                && matches!(self.body.expr(*value).kind, ExprKind::Lit(hir::Lit::Int(1))) =>
                        {
                            seen.entry(local(*target).unwrap()).or_default().adds.push(loops.clone());
                        }
                        hir::Stmt::Assign { target, .. } | hir::Stmt::CompoundAssign { target, .. } => {
                            if let Some(l) = local(*target) {
                                seen.entry(l).or_default().other = true;
                            }
                        }
                        hir::Stmt::Use { local: l, .. } => seen.entry(*l).or_default().other = true,
                        hir::Stmt::Expr(_) => {}
                    }
                }
            }
            ExprKind::Call { func, args, .. } => {
                let params = &self.l.hir.func(*func).params;
                for (i, a) in args {
                    if params.get(*i).is_some_and(|p| p.inout)
                        && let Some(l) = local(*a)
                    {
                        seen.entry(l).or_default().other = true;
                    }
                }
            }
            _ => {}
        }
        let is_loop = matches!(
            self.body.expr(e).kind,
            ExprKind::While { .. } | ExprKind::ForEach { .. } | ExprKind::ForRange { .. }
        );
        for child in hir::expr_children(self.body, e) {
            // A loop's own condition, list or range is evaluated outside
            // its turns; only its body is inside it.
            let inside = is_loop
                && match self.body.expr(e).kind {
                    ExprKind::While { body, .. } | ExprKind::ForEach { body, .. } | ExprKind::ForRange { body, .. } => {
                        child == body
                    }
                    _ => false,
                };
            let in_while_cond = matches!(self.body.expr(e).kind, ExprKind::While { cond, .. } if cond == child);
            if inside || in_while_cond {
                loops.push(e);
                self.counter_walk(child, loops, seen);
                loops.pop();
            } else {
                self.counter_walk(child, loops, seen);
            }
        }
    }
}
