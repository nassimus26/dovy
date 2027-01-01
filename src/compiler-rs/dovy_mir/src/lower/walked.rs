// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Lists that stay as they are while a loop goes through them (chapter
//! 27.4).
//!
//! `for v in list` goes through the list as it was when the loop started:
//! the loop keeps a reference to the block, so that a change copies it.
//! When nothing can change the variable or the field that holds the list
//! before the loop ends, that variable keeps the block, and the loop needs
//! no reference of its own. The same holds for a row, `for v in rows[i]`,
//! when nothing changes `rows`.

use dovy_hir as hir;
use dovy_hir::{ExprId, ExprKind, FuncKind, Stmt as HStmt, Ty};

use super::{FnLower, Lower};

impl Lower<'_> {
    /// Whether a value of type `ty` may have one of type `part` in it, not
    /// behind a reference to an object.
    pub(super) fn may_hold(&mut self, ty: Ty, part: Ty) -> bool {
        self.holds_part(ty, part, &mut Vec::new())
    }

    fn holds_part(&mut self, ty: Ty, part: Ty, seen: &mut Vec<Ty>) -> bool {
        if ty == part {
            return true;
        }
        if seen.contains(&ty) || self.is_class(ty) {
            return false;
        }
        seen.push(ty);
        let parts: Vec<Ty> = match ty {
            Ty::Unit | Ty::Never | Ty::Bool | Ty::Char | Ty::Str | Ty::Int(_) | Ty::Float(_) | Ty::Size(_) => {
                return false;
            }
            Ty::Nullable(_) => self.tys.inner(ty).into_iter().collect(),
            Ty::Adt(_) | Ty::App(_) => {
                let Some((id, mut parts)) = self.tys.adt_of(ty).map(|(a, x)| (a, x.to_vec())) else { return true };
                if self.list_elem(ty).is_none() {
                    let def = self.hir.adt(id);
                    parts.extend((0..def.fields.len()).map(|i| self.field_ty(ty, i)));
                    for (v, variant) in def.variants.iter().enumerate() {
                        for i in 0..variant.fields.len() {
                            parts.push(self.variant_value_ty(ty, v, i));
                        }
                    }
                }
                parts
            }
            _ => return true,
        };
        parts.into_iter().any(|p| self.holds_part(p, part, seen))
    }
}

impl FnLower<'_, '_> {
    /// Whether the list `e`, a variable of this function or a field of a
    /// value in one, stays as it is while `body` runs.
    pub(super) fn stays_during(&mut self, e: ExprId, body: ExprId) -> bool {
        let Some(root) = self.value_root(e) else { return false };
        self.leaves(body, e, root) && !(self.by_ref(root) && self.reached_by_others(root))
    }

    /// The variable that the path `e` starts at, when it goes through values
    /// only and no lambda shares the variable.
    pub(super) fn value_root(&mut self, e: ExprId) -> Option<hir::LocalId> {
        match self.body.expr(e).kind {
            ExprKind::Local(l) => {
                let d = self.body.local(l);
                (!d.boxed && !self.cells[l.0 as usize] && self.viewed != Some(l)).then_some(l)
            }
            ExprKind::Field { base, .. } if self.is_value(base) => self.value_root(base),
            _ => None,
        }
    }

    fn is_value(&mut self, e: ExprId) -> bool {
        let ty = self.ty(e);
        self.l.tys.adt_of(ty).is_some_and(|(a, _)| self.l.hir.adt(a).kind == hir::AdtKind::Value)
    }

    /// Whether code that this function calls, or a `close()` it runs, may
    /// change the value that its `inout` parameter `l` stands for: a field
    /// of a class that may hold such a value is written there.
    fn reached_by_others(&mut self, l: hir::LocalId) -> bool {
        if let Some(known) = self.reached.get(&l) {
            return *known;
        }
        let part = self.local_tys[l.0 as usize];
        let subst = self.subst.clone();
        let reached = match self.l.written_here(self.body, &subst) {
            Some(fields) => fields.iter().any(|(adt, index)| {
                let hir = self.l.hir;
                let def = hir.adt(*adt);
                match def.fields.get(*index) {
                    Some(f) if def.generics.is_empty() => self.l.may_hold(f.ty, part),
                    _ => true,
                }
            }),
            None => true,
        };
        self.reached.insert(l, reached);
        reached
    }

    /// Whether `e` leaves the list `path`, found from the variable `root`,
    /// as it is: it reads its elements at most, or names other fields.
    fn leaves(&mut self, e: ExprId, path: ExprId, root: hir::LocalId) -> bool {
        let body = self.body;
        match &body.expr(e).kind {
            ExprKind::Local(l) => *l != root,
            ExprKind::Field { .. } if self.starts_at(e, root) => self.parts_from(e, path),
            ExprKind::Lambda { captures, .. } if captures.contains(&root) => false,
            ExprKind::ForEach { list, body: inner, .. } if self.same_path(*list, path) => {
                self.leaves(*inner, path, root)
            }
            ExprKind::Call { func, receiver, args, .. } => {
                let def = self.l.hir.func(*func);
                let mutates = match def.kind {
                    FuncKind::Method { mutates, .. } => mutates,
                    FuncKind::Free => false,
                    _ => true,
                };
                let inout = |i: usize| def.params.get(i).is_none_or(|p| p.inout);
                if args.iter().any(|(i, a)| inout(*i) && self.goes_through(*a, path)) {
                    return false;
                }
                let read = |r: ExprId| {
                    let list = matches!(def.kind, FuncKind::Method { adt, .. } if Some(adt) == self.l.hir.list);
                    list && !mutates && def.span.file == self.l.hir.prelude_file && self.same_path(r, path)
                };
                if let Some(r) = *receiver
                    && !read(r)
                    && ((mutates && self.goes_through(r, path)) || !self.leaves(r, path, root))
                {
                    return false;
                }
                args.iter().all(|(_, a)| self.leaves(*a, path, root))
            }
            ExprKind::Block { stmts, .. } => {
                let changed = stmts.iter().any(|s| match s {
                    HStmt::Assign { target, .. } | HStmt::CompoundAssign { target, .. } => {
                        self.goes_through(*target, path)
                    }
                    HStmt::Use { .. } => true,
                    _ => false,
                });
                !changed && hir::expr_children(body, e).into_iter().all(|x| self.leaves(x, path, root))
            }
            _ => hir::expr_children(body, e).into_iter().all(|x| self.leaves(x, path, root)),
        }
    }

    /// Whether `e` is `root` or a field reached from it.
    fn starts_at(&self, e: ExprId, root: hir::LocalId) -> bool {
        match self.body.expr(e).kind {
            ExprKind::Local(l) => l == root,
            ExprKind::Field { base, .. } => self.starts_at(base, root),
            _ => false,
        }
    }

    /// Whether the field `e` lies apart from `path`, found from the same
    /// variable: neither holds the other.
    fn parts_from(&self, e: ExprId, path: ExprId) -> bool {
        let (a, b) = (self.steps(e), self.steps(path));
        a.iter().zip(&b).any(|(x, y)| x != y)
    }

    fn steps(&self, e: ExprId) -> Vec<usize> {
        match self.body.expr(e).kind {
            ExprKind::Field { base, index } => {
                let mut out = self.steps(base);
                out.push(index);
                out
            }
            _ => Vec::new(),
        }
    }

    /// Whether `e`, a place about to be changed, is `path`, holds it or lies
    /// in one of its elements.
    fn goes_through(&mut self, e: ExprId, path: ExprId) -> bool {
        if self.same_path(e, path) {
            return true;
        }
        match self.body.expr(e).kind {
            ExprKind::Field { base, .. } => self.is_value(base) && self.goes_through(base, path),
            ExprKind::Call { receiver: Some(r), .. } => self.goes_through(r, path),
            ExprKind::NonNull(x) | ExprKind::Lift(x) => self.goes_through(x, path),
            _ => false,
        }
    }
}
