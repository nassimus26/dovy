// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! `for (i, v) in xs.lanes(like).indexed()` over the list itself, when the
//! loop writes only the lanes it is at (chapter 27.5).
//!
//! The loop sees the list as it was when it started, so the first
//! `xs.storePartial(i, ...)` would copy the whole list away from the
//! iterator's reference. When every change the body makes to `xs` is a
//! store at its own `i`, the lanes still to come are the same in the list
//! as in that first view, so the loop reads the list itself instead:
//! `var at = 0; while at < xs.count { let (i, v) = (at, loadPartial(xs, at));
//! at += N; ... }`, which takes no reference and copies nothing.

use super::*;

impl BodyCk<'_> {
    /// The loop over the list itself for the `for` loop whose source is
    /// `source`, whose element `var` of type `elem` the body `body` takes
    /// apart, when it gives the same results, with the list's variable;
    /// `None` otherwise. A lambda that captures the variable could change
    /// it from anywhere, so lowering takes the loop as written when the
    /// variable ends up captured ([`Body::live_lanes`]).
    pub(super) fn live_lanes(
        &mut self,
        source: ExprId,
        var: LocalId,
        elem: Ty,
        body: ExprId,
        range: TextRange,
    ) -> Option<(ExprId, LocalId)> {
        let ExprKind::Call { func, receiver: Some(lanes), .. } = self.body.expr(source).kind.clone() else {
            return None;
        };
        if self.cx.hir.funcs[func.0 as usize].name != "Lanes.indexed" {
            return None;
        }
        let ExprKind::Call { func, receiver: Some(list), args, .. } = self.body.expr(lanes).kind.clone() else {
            return None;
        };
        if self.cx.hir.funcs[func.0 as usize].name != "List.lanes" {
            return None;
        }
        let ExprKind::Local(x) = self.body.expr(list).kind else { return None };
        if self.body.local(x).is_self || !args.iter().all(|(_, a)| self.plain(*a)) {
            return None;
        }
        // `let i = <var>.0` starts the body.
        let ExprKind::Block { stmts, .. } = &self.body.expr(body).kind else { return None };
        let index = stmts.iter().find_map(|s| match s {
            Stmt::Let { local, init: Some(e) } => match self.body.expr(*e).kind {
                ExprKind::Field { base, index: 0 } if matches!(self.body.expr(base).kind, ExprKind::Local(v) if v == var) => {
                    Some(*local)
                }
                _ => None,
            },
            _ => None,
        })?;
        // Reading the list is fine; changing it only by a store at `i`.
        let hir = &self.cx.hir;
        let body_ = &self.body;
        let ok = |def: &crate::FuncDef, args: &[(usize, ExprId)]| {
            let at_i =
                args.iter().any(|(p, a)| *p == 0 && matches!(body_.expr(*a).kind, ExprKind::Local(l) if l == index));
            (matches!(def.name.as_str(), "List.store" | "List.storePartial") && at_i)
                || matches!(def.kind, FuncKind::Method { mutates: false, .. } | FuncKind::Extension { .. })
        };
        if !crate::uses::only(hir, body_, body, x, true, &ok) {
            return None;
        }
        let (tuple, parts) = self.cx.hir.adt_of(elem).map(|(a, p)| (a, p.to_vec()))?;
        let vty = *parts.get(1)?;
        let (simd, targs) = self.cx.hir.adt_of(vty).map(|(a, p)| (a, p.to_vec()))?;
        if Some(simd) != self.cx.hir.simd {
            return None;
        }
        let load = match self.cx.members[simd.0 as usize].get("loadPartial") {
            Some(Member::Static(f)) => *f,
            _ => return None,
        };
        let step = match targs.get(1) {
            Some(Ty::Size(n)) => ExprKind::Lit(Lit::Int(i128::from(*n))),
            Some(Ty::Param(p)) => ExprKind::SizeParam(*p),
            _ => return None,
        };
        let lt = self.body.local(x).ty;
        let at = self.add_local("<at>".into(), Ty::INT, true, false);
        let local = |ck: &mut Self, l: LocalId, ty: Ty| ck.alloc(ExprKind::Local(l), ty, range);
        let x_ref = local(self, x, lt);
        let count = self.member_of(x_ref, "count", range, range);
        let at_ref = local(self, at, Ty::INT);
        let cond = self.alloc(ExprKind::Binary(BinOp::Lt, at_ref, count), Ty::Bool, range);
        let (x_ref, at_ref) = (local(self, x, lt), local(self, at, Ty::INT));
        let read = ExprKind::Call {
            func: load,
            receiver: None,
            args: vec![(0, x_ref), (1, at_ref)],
            defaults: Vec::new(),
            targs,
        };
        let read = self.alloc(read, vty, range);
        let at_ref = local(self, at, Ty::INT);
        let value = self.alloc(ExprKind::New { adt: tuple, fields: vec![at_ref, read] }, elem, range);
        let target = local(self, at, Ty::INT);
        let step = self.alloc(step, Ty::INT, range);
        let stmts = vec![
            Stmt::Let { local: var, init: Some(value) },
            Stmt::CompoundAssign { target, op: BinOp::Add, value: step },
            Stmt::Expr(body),
        ];
        let step = self.alloc(ExprKind::Block { stmts, tail: None }, Ty::Unit, range);
        let looped = self.alloc(ExprKind::While { cond, body: step }, Ty::Unit, range);
        let zero = self.alloc(ExprKind::Lit(Lit::Int(0)), Ty::INT, range);
        let stmts = vec![Stmt::Let { local: at, init: Some(zero) }];
        Some((self.alloc(ExprKind::Block { stmts, tail: Some(looped) }, Ty::Unit, range), x))
    }

    /// An argument that can be dropped unevaluated: a name, a literal, or
    /// a static call on them such as `Simd.splat(0.0)`.
    fn plain(&self, e: ExprId) -> bool {
        match &self.body.expr(e).kind {
            ExprKind::Local(_) | ExprKind::Lit(_) | ExprKind::SizeParam(_) => true,
            ExprKind::Unary(_, a) | ExprKind::Lift(a) | ExprKind::Upcast(a) => self.plain(*a),
            ExprKind::Call { func, receiver: None, args, .. } => {
                matches!(self.cx.hir.funcs[func.0 as usize].kind, FuncKind::Static { adt } if Some(adt) == self.cx.hir.simd)
                    && args.iter().all(|(_, a)| self.plain(*a))
            }
            _ => false,
        }
    }
}
