// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! An argument whose type is known only after it is read (chapter 25.4):
//! `[null]` or `[Same()]` written before the argument that tells what `T`
//! is. Once it is known, what the argument is made of gets the type it is
//! for, as when the type was known first.

use super::{BodyCk, Member};
use crate::{ExprId, ExprKind, Lit, Stmt, Ty};

impl BodyCk<'_> {
    /// Makes `e`, read with no type expected, a `want`: a literal, the
    /// branches of an `if` or a `match` and the end of a block are each
    /// made what they are for, and anything else is converted whole.
    pub(super) fn give_type(&mut self, e: ExprId, want: Ty) {
        let got = self.ty(e);
        if got == want || matches!(got, Ty::Error | Ty::Never) || self.names_error(got) || self.names_error(want) {
            return;
        }
        let target = self.strip(want);
        match self.kind(e).clone() {
            // A `null` in a branch has the type of the other one by now.
            ExprKind::Lit(Lit::Null) => {
                self.body.exprs[e.0 as usize].ty = Ty::Null;
                self.coerce(e, want);
            }
            ExprKind::Block { stmts, .. } if self.is_map_lit(e, &stmts) => self.give_map(e, &stmts, want),
            ExprKind::Block { tail: Some(tail), .. } => {
                self.give_type(tail, want);
                self.body.exprs[e.0 as usize].ty = want;
            }
            ExprKind::If { then, els: Some(els), .. } => {
                self.give_type(then, want);
                self.give_type(els, want);
                self.body.exprs[e.0 as usize].ty = want;
            }
            ExprKind::Match { arms, .. } => {
                for arm in arms {
                    self.give_type(arm.body, want);
                }
                self.body.exprs[e.0 as usize].ty = want;
            }
            ExprKind::Lift(x) if self.cx.hir.inner(want).is_some() => {
                let inner = self.cx.hir.inner(want).unwrap();
                self.give_type(x, inner);
                self.body.exprs[e.0 as usize].ty = want;
            }
            ExprKind::ListLit(items) => match (self.cx.hir.adt_of(got), self.cx.hir.adt_of(target)) {
                (Some((a, _)), Some((b, args))) if a == b => {
                    let elem = args[0];
                    for x in items {
                        self.give_type(x, elem);
                    }
                    self.become_type(e, target, want);
                }
                _ => self.build_from(e, target, want),
            },
            ExprKind::New { adt, fields } if self.cx.hir.adt_of(target).is_some_and(|(a, _)| a == adt) => {
                let subst = self.cx.hir.adt_subst(target);
                for (i, x) in fields.into_iter().enumerate() {
                    let t = self.cx.hir.adts[adt.0 as usize].fields[i].ty;
                    let t = self.cx.hir.subst(t, &subst);
                    self.give_type(x, t);
                }
                self.become_type(e, target, want);
            }
            ExprKind::Variant { adt, variant, fields } if self.cx.hir.adt_of(target).is_some_and(|(a, _)| a == adt) => {
                let subst = self.cx.hir.adt_subst(target);
                for (i, x) in fields {
                    let t = self.cx.hir.adts[adt.0 as usize].variants[variant].fields[i].ty;
                    let t = self.cx.hir.subst(t, &subst);
                    self.give_type(x, t);
                }
                self.become_type(e, target, want);
            }
            _ => self.coerce(e, want),
        }
    }

    /// `e`, whose parts are now those of a `target`, is one, in a `want`.
    fn become_type(&mut self, e: ExprId, target: Ty, want: Ty) {
        self.body.exprs[e.0 as usize].ty = target;
        if want != target {
            self.lift(e, want);
        }
    }

    /// Whether the block `e` of `stmts` is a map literal: a new map, its
    /// entries set, then the map.
    fn is_map_lit(&self, e: ExprId, stmts: &[Stmt]) -> bool {
        let Some(map) = self.cx.hir.map else { return false };
        let ExprKind::Block { tail: Some(tail), .. } = *self.kind(e) else { return false };
        let Some(Stmt::Let { local, init: Some(init) }) = stmts.first() else { return false };
        let ctor = self.cx.hir.adts[map.0 as usize].ctor;
        matches!(*self.kind(tail), ExprKind::Local(l) if l == *local)
            && matches!(*self.kind(*init), ExprKind::Call { func, .. } if func == ctor)
            && stmts[1..].iter().all(|s| {
                matches!(s, Stmt::Expr(x) if matches!(*self.kind(*x), ExprKind::Call { receiver: Some(r), .. }
                    if matches!(*self.kind(r), ExprKind::Local(l) if l == *local)))
            })
    }

    /// The map literal `e` as a `want`.
    fn give_map(&mut self, e: ExprId, stmts: &[Stmt], want: Ty) {
        let target = self.strip(want);
        let map = self.cx.hir.map;
        let args = match self.cx.hir.adt_of(target) {
            Some((a, args)) if Some(a) == map => args.to_vec(),
            _ => return self.build_from(e, target, want),
        };
        for s in stmts {
            let x = match *s {
                Stmt::Let { local, init: Some(init) } => {
                    self.body.locals[local.0 as usize].ty = target;
                    self.body.exprs[init.0 as usize].ty = target;
                    init
                }
                Stmt::Expr(x) => x,
                _ => continue,
            };
            let ExprKind::Call { receiver, args: given, .. } = self.kind(x).clone() else { continue };
            if let Some(r) = receiver {
                self.body.exprs[r.0 as usize].ty = target;
            }
            for (i, a) in given {
                self.give_type(a, args[i]);
            }
            if let ExprKind::Call { targs, .. } = &mut self.body.exprs[x.0 as usize].kind {
                *targs = args.clone();
            }
        }
        if let ExprKind::Block { tail: Some(tail), .. } = *self.kind(e) {
            self.body.exprs[tail.0 as usize].ty = target;
        }
        self.become_type(e, target, want);
    }

    /// The literal `e` where another collection, `target`, is expected
    /// (28.3): given to its `of`, when it has one for such a literal.
    fn build_from(&mut self, e: ExprId, target: Ty, want: Ty) {
        let source = self.cx.hir.adt_of(self.ty(e)).map(|(a, _)| a);
        let Some((func, first, nparams)) = self.builds(target) else { return self.coerce(e, want) };
        if source.is_none() || self.cx.hir.adt_of(first).map(|(a, _)| a) != source {
            return self.coerce(e, want);
        }
        self.give_type(e, first);
        let targs = self.cx.hir.adt_of(target).map(|(_, x)| x.to_vec()).unwrap_or_default();
        self.wrap(e, ExprKind::Lift, target);
        if let ExprKind::Lift(x) = *self.kind(e) {
            self.body.exprs[e.0 as usize].kind =
                ExprKind::Call { func, receiver: None, args: vec![(0, x)], defaults: (1..nparams).collect(), targs };
        }
        if want != target {
            self.lift(e, want);
        }
    }

    /// The static `of` that builds the collection `ty` from a literal, the
    /// type of the literal it takes and the number of its parameters.
    pub(super) fn builds(&mut self, ty: Ty) -> Option<(crate::FuncId, Ty, usize)> {
        let (a, _) = self.cx.hir.adt_of(ty)?;
        let hir = &self.cx.hir;
        if [hir.list, hir.array, hir.map].contains(&Some(a)) {
            return None;
        }
        let Some(Member::Static(f)) = self.cx.members[a.0 as usize].get("of").copied() else { return None };
        let def = &self.cx.hir.funcs[f.0 as usize];
        let adt_generics = &self.cx.hir.adts[a.0 as usize].generics;
        if def.params.is_empty()
            || def.params[1..].iter().any(|p| p.default.is_none())
            || def.generics.iter().any(|g| !adt_generics.contains(g))
        {
            return None;
        }
        let (first, nparams) = (def.params[0].ty, def.params.len());
        let subst = self.cx.hir.adt_subst(ty);
        Some((f, self.cx.hir.subst(first, &subst), nparams))
    }

    /// Whether a part of `ty` is unknown after an error reported already.
    fn names_error(&self, ty: Ty) -> bool {
        let hir = &self.cx.hir;
        match ty {
            Ty::Error => true,
            Ty::Nullable(_) => hir.inner(ty).is_some_and(|t| self.names_error(t)),
            Ty::App(_) => hir.adt_of(ty).is_some_and(|(_, x)| x.iter().any(|t| self.names_error(*t))),
            Ty::Dyn(_) => hir.dyn_of(ty).is_some_and(|d| d.args.iter().any(|t| self.names_error(*t))),
            Ty::Fn(_) => {
                hir.fn_of(ty).is_some_and(|(ps, r)| ps.iter().any(|t| self.names_error(*t)) || self.names_error(r))
            }
            _ => false,
        }
    }
}
