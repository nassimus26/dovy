// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! The guard of a stored field, `set age(v) { ... }`, runs on every write
//! (chapter 4.4): a change of a part of the field, `c.t.0 = 9` or
//! `c.list.add(1)`, is made in a copy of its value, which the setter is then
//! given whole. A guard that fails leaves the field as it was.

use super::*;

impl BodyCk<'_> {
    /// The guarded field of a class that `place` is or is a part of, and its
    /// setter.
    pub(super) fn guarded_around(&self, place: ExprId) -> Option<(ExprId, FuncId)> {
        let mut at = place;
        loop {
            match *self.kind(at) {
                ExprKind::Field { base, .. } => {
                    let (adt, _) = self.cx.hir.adt_of(self.ty(base))?;
                    if self.cx.hir.adts[adt.0 as usize].kind == AdtKind::Class {
                        return self.setter_of(at).map(|f| (at, f));
                    }
                    at = base;
                }
                ExprKind::NonNull(e) => at = e,
                ExprKind::Call { receiver: Some(r), .. } if self.row_of_rows(at) => at = r,
                _ => return None,
            }
        }
    }

    /// Makes the guarded `field` a variable with a copy of its value: what
    /// goes before a change of it, and the call of its setter `f` after.
    pub(super) fn copy_guarded(&mut self, field: ExprId, f: FuncId) -> (Vec<Stmt>, Stmt) {
        let ExprKind::Field { base, index } = *self.kind(field) else { unreachable!() };
        let (bt, ty, range) = (self.ty(base), self.ty(field), self.range(field));
        let mut pre = Vec::new();
        let held = match *self.kind(base) {
            ExprKind::Local(l) => l,
            _ => {
                let held = self.temp(bt);
                pre.push(Stmt::Let { local: held, init: Some(base) });
                held
            }
        };
        let from = self.alloc(ExprKind::Local(held), bt, range);
        let read = self.alloc(ExprKind::Field { base: from, index }, ty, range);
        let copy = self.temp(ty);
        self.body.locals[copy.0 as usize].mutable = true;
        if let Some(c) = self.assigned_cond(field) {
            self.meets(copy, c);
        }
        pre.push(Stmt::Let { local: copy, init: Some(read) });
        self.body.exprs[field.0 as usize].kind = ExprKind::Local(copy);
        let recv = self.alloc(ExprKind::Local(held), bt, range);
        let value = self.alloc(ExprKind::Local(copy), ty, range);
        (pre, Stmt::Expr(self.setter_call(f, recv, value, range)))
    }

    /// `target op rhs`, where `target` is a part of the guarded `field`.
    pub(super) fn assign_part(
        &mut self,
        target: ExprId,
        (field, f): (ExprId, FuncId),
        op: &SyntaxToken,
        rhs: Option<SyntaxNode>,
    ) -> Option<Stmt> {
        if !self.check_assignable(target) {
            self.expr(&rhs?, Expect::Infer);
            return None;
        }
        let range = self.range(target);
        let (mut stmts, after) = self.copy_guarded(field, f);
        let plain = op.text() == "=";
        let write = match self.assign_to(target, op, rhs)? {
            // The value first: computing it may change the field.
            Stmt::Assign { target: to, value } if plain => {
                // The one written, in what `assign_held` made around it.
                let (mut written, mut around, mut part) = (value, None, target);
                while let Some((base, _)) = self.whole_held(part)
                    && let ExprKind::Block { stmts, .. } = self.kind(written)
                    && let Some(&Stmt::Let { init: Some(init), .. }) = stmts.first()
                {
                    (written, around, part) = (init, Some(written), base);
                }
                let ty = self.ty(written);
                let local = self.temp(ty);
                let at = stmts.len() - 1;
                stmts.insert(at, Stmt::Let { local, init: Some(written) });
                let read = self.alloc(ExprKind::Local(local), ty, range);
                match around {
                    None => Stmt::Assign { target: to, value: read },
                    Some(block) => {
                        if let ExprKind::Block { stmts, .. } = &mut self.body.exprs[block.0 as usize].kind
                            && let Some(Stmt::Let { init, .. }) = stmts.first_mut()
                        {
                            *init = Some(read);
                        }
                        Stmt::Assign { target: to, value }
                    }
                }
            }
            write => write,
        };
        stmts.extend([write, after]);
        Some(Stmt::Expr(self.alloc(ExprKind::Block { stmts, tail: None }, Ty::Unit, range)))
    }

    /// `target = value` of an assignment that takes a tuple apart.
    pub(super) fn assign_taken(&mut self, target: ExprId, value: ExprId, out: &mut Vec<Stmt>) {
        let Some((field, f)) = self.guarded_around(target) else {
            out.push(Stmt::Assign { target, value });
            return;
        };
        if let ExprKind::Field { base, .. } = *self.kind(target)
            && field == target
        {
            let range = self.range(target);
            let call = self.setter_call(f, base, value, range);
            out.push(Stmt::Expr(call));
            return;
        }
        let (pre, after) = self.copy_guarded(field, f);
        out.extend(pre);
        out.extend([Stmt::Assign { target, value }, after]);
    }
}
