// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Functions that lend what they return (chapter 27.4).
//!
//! `fun get(at: Int): Node = nodes[at]` gives an object that its list
//! keeps, and changes nothing: the object is there as long as the list is.
//! A caller that only looks at it, or whose list stays as it is, calls a
//! version of the function that counts no reference for its result
//! ([`super::Shim::lent`]), and has none to let go of.

use dovy_hir as hir;
use dovy_hir::{ExprId, ExprKind, FuncKind, Ty};

use super::Val;
use super::{FnLower, Lower, is_intrinsic};
use crate::FuncId;

/// Where what a function lends is kept.
#[derive(Clone)]
pub(super) struct Kept<T> {
    /// The parameters, or the arguments of a call, it is found from.
    pub(super) from: Vec<T>,
    /// The `var` fields of classes it is found through: it may end when
    /// one of them changes.
    pub(super) through: Vec<(hir::AdtId, usize)>,
}

impl Lower<'_> {
    /// The parameters that the results of `f` are read from, when it is a
    /// function that lends them: each is a class instance, found through
    /// lists and fields of a parameter, or null.
    pub(super) fn lends(&mut self, f: hir::FuncId, targs: &[Ty]) -> Option<Kept<hir::LocalId>> {
        let key = (f, targs.to_vec());
        if let Some(known) = self.lending.get(&key) {
            return known.clone();
        }
        // Until known, for a function that calls itself.
        self.lending.insert(key.clone(), None);
        let found = self.find_lent(f, targs);
        self.lending.insert(key, found.clone());
        found
    }

    fn find_lent(&mut self, f: hir::FuncId, targs: &[Ty]) -> Option<Kept<hir::LocalId>> {
        let hir = self.hir;
        let def = hir.func(f);
        let body = def.body.as_ref()?;
        let root = body.root?;
        let ours = match def.kind {
            FuncKind::Free | FuncKind::Extension { .. } => true,
            FuncKind::Method { adt, mutates } => !mutates && !hir.adt(adt).shared,
            _ => false,
        };
        let subst: Vec<(hir::ParamId, Ty)> = def.generics.iter().copied().zip(targs.iter().copied()).collect();
        let ret = self.tys.subst(def.ret, &subst);
        if !ours
            || !self.instance(ret)
            || is_intrinsic(body, root)
            || hir.late.contains_key(&(f, targs.to_vec()))
            || hir.lazy_lets.contains_key(&f)
            || !self.closed(f, targs)
        {
            return None;
        }
        // Its other variables hold nothing that ends with it.
        for (i, l) in body.locals.iter().enumerate() {
            let ty = self.tys.subst(l.ty, &subst);
            let param = body.params.contains(&hir::LocalId(i as u32));
            if l.boxed || l.inout || (if param { l.mutable } else { self.managed(ty) }) {
                return None;
            }
        }
        let mut given = Vec::new();
        for x in &body.exprs {
            match x.kind {
                ExprKind::Lambda { .. } | ExprKind::Async(_) | ExprKind::Await(_) | ExprKind::Return(None) => {
                    return None;
                }
                ExprKind::Return(Some(v)) => given.push(v),
                _ => {}
            }
        }
        match body.expr(root).kind {
            ExprKind::Block { tail: None, .. } => {}
            ExprKind::Block { tail: Some(t), .. } if matches!(body.expr(t).kind, ExprKind::Return(_)) => {}
            ExprKind::Block { tail: Some(t), .. } => given.push(t),
            _ => given.push(root),
        }
        let mut kept = Kept { from: Vec::new(), through: Vec::new() };
        let all = given.iter().all(|e| self.lent_from(body, &subst, *e, &mut kept));
        (all && !kept.from.is_empty()).then_some(kept)
    }

    /// Whether `e` in `body` is null or an object that a parameter keeps,
    /// each added to `out`.
    fn lent_from(
        &mut self,
        body: &hir::Body,
        subst: &[(hir::ParamId, Ty)],
        e: ExprId,
        out: &mut Kept<hir::LocalId>,
    ) -> bool {
        let of = |l: &mut Self, e: ExprId| l.tys.subst(body.expr(e).ty, subst);
        match body.expr(e).kind {
            ExprKind::Lit(hir::Lit::Null) => true,
            ExprKind::Lift(x) => {
                let ty = of(self, e);
                self.instance(ty) && self.lent_from(body, subst, x, out)
            }
            ExprKind::NonNull(x) | ExprKind::Upcast(x) => {
                let ty = of(self, x);
                self.instance(ty) && self.lent_from(body, subst, x, out)
            }
            ExprKind::Elvis { value, default } => {
                let ty = of(self, value);
                body.expr(default).ty == Ty::Never && self.instance(ty) && self.lent_from(body, subst, value, out)
            }
            ExprKind::If { then, els: Some(els), .. } => {
                self.lent_from(body, subst, then, out) && self.lent_from(body, subst, els, out)
            }
            ExprKind::Block { ref stmts, tail: Some(x) } => stmts.is_empty() && self.lent_from(body, subst, x, out),
            ExprKind::Local(l) => {
                let param = body.params.contains(&l);
                if param && !out.from.contains(&l) {
                    out.from.push(l);
                }
                param
            }
            ExprKind::Field { base, index } => {
                let ty = of(self, base);
                let Some((adt, _)) = self.tys.adt_of(ty) else { return false };
                let def = self.hir.adt(adt);
                if def.kind == hir::AdtKind::Class && def.fields.get(index).is_some_and(|f| f.mutable) {
                    out.through.push((adt, index));
                }
                let kept = def.fields.get(index).is_some_and(|f| match def.kind {
                    hir::AdtKind::Class => !f.weak && !(f.mutable && def.shared),
                    hir::AdtKind::Value => true,
                    hir::AdtKind::Enum => false,
                });
                kept && self.lent_from(body, subst, base, out)
            }
            ExprKind::Call { func, receiver, ref args, ref defaults, ref targs } if defaults.is_empty() => {
                let def = self.hir.func(func);
                let list = matches!(def.kind, FuncKind::Method { adt, .. } if Some(adt) == self.hir.list);
                if let Some(r) = receiver
                    && list
                    && def.name == "List.get"
                {
                    return self.lent_from(body, subst, r, out);
                }
                let targs: Vec<Ty> = targs.iter().map(|t| self.tys.subst(*t, subst)).collect();
                let Some(kept) = self.lends_when_called(func, &targs, receiver, args) else { return false };
                out.through.extend(kept.through);
                kept.from.into_iter().all(|x| self.lent_from(body, subst, x, out))
            }
            _ => false,
        }
    }

    /// What keeps what this call gives, when it runs `func` and nothing
    /// else, and that lends its result.
    fn lends_when_called(
        &mut self,
        func: hir::FuncId,
        targs: &[Ty],
        receiver: Option<ExprId>,
        args: &[(usize, ExprId)],
    ) -> Option<Kept<ExprId>> {
        if self.hir.dispatch.keys().any(|(_, g)| *g == func) {
            return None;
        }
        let Kept { from, through } = self.lends(func, targs)?;
        let body = self.hir.func(func).body.as_ref()?;
        let own = usize::from(receiver.is_some());
        let given = |l: &hir::LocalId| {
            let at = body.params.iter().position(|p| p == l)?;
            if at < own { receiver } else { args.iter().find(|(i, _)| *i == at - own).map(|(_, e)| *e) }
        };
        Some(Kept { from: from.iter().map(given).collect::<Option<_>>()?, through })
    }

    /// Whether `ty` is a class, or one that may be null: one pointer.
    pub(super) fn instance(&mut self, ty: Ty) -> bool {
        self.is_class(ty) || self.tys.inner(ty).is_some_and(|t| self.is_class(t) && self.niche(ty))
    }

    /// The version of `f` that lends its result (see [`super::Shim::lent`]).
    pub(super) fn lent_id(&mut self, f: hir::FuncId, targs: Vec<Ty>) -> FuncId {
        self.shim_id(f, targs, super::Shim { lent: true, ..Default::default() })
    }
}

impl FnLower<'_, '_> {
    /// What keeps what the call `e` gives, when its callee lends its
    /// result.
    pub(super) fn lent_parts(&mut self, e: ExprId) -> Option<Kept<ExprId>> {
        let body = self.body;
        let ExprKind::Call { func, receiver, ref args, ref defaults, ref targs } = body.expr(e).kind else {
            return None;
        };
        if !defaults.is_empty() || body.direct.contains(&e) || self.list_get(e).is_some() {
            return None;
        }
        let targs: Vec<Ty> = targs.iter().map(|t| self.l.tys.subst(*t, &self.subst)).collect();
        self.l.lends_when_called(func, &targs, receiver, args)
    }

    /// Whether `e` is such a call on variables and their fields: finding
    /// what it is given runs no code.
    pub(super) fn quiet_lent(&mut self, e: ExprId) -> bool {
        let ExprKind::Call { receiver, ref args, .. } = self.body.expr(e).kind else { return false };
        let quiet = receiver.is_none_or(|r| self.row_holder(r))
            && args.iter().all(|(_, a)| self.quiet_index(*a) || self.row_holder(*a));
        quiet && self.lent_parts(e).is_some()
    }

    /// The object that the call `e` of [`Self::lent_parts`] gives, lent.
    pub(super) fn lent_call(&mut self, e: ExprId) -> Val {
        let ExprKind::Call { func, receiver, ref args, ref targs, .. } = self.body.expr(e).kind else { unreachable!() };
        let targs: Vec<Ty> = targs.iter().map(|t| self.l.tys.subst(*t, &self.subst)).collect();
        let outer = std::mem::replace(&mut self.loc, self.l.loc(self.body.expr(e).span));
        self.asks_lent = true;
        let v = self.call_with(func, targs, receiver, args, &[], self.ty(e), false);
        self.loc = outer;
        v
    }
}
