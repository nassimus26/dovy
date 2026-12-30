// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Changing one field of an element where it is (chapter 27.4).
//!
//! `tasks[i].waiting = true` and `tasks[i].sent += 1`, with elements that
//! are values, mean: read the element, change the copy, store it again, as
//! `var t = tasks[i]`, `t.queue.add(x)`, `tasks[i] = t` says in full. The
//! copy counts every reference that the element holds, and a list in it
//! would be copied to be changed. When the change neither runs code of the program nor stops
//! halfway, only the field is written, in the list's own block.

use dovy_hir as hir;
use dovy_hir::{ExprId, ExprKind, Stmt as HStmt, Ty};

use super::FnLower;
use crate::{MTy, Operand, Rvalue};

/// An element taken from a list, changed and stored again.
pub(super) struct Change<'a> {
    list: ExprId,
    index: ExprId,
    /// The read `xs[i]`: where it fails, and whether it can.
    read: ExprId,
    /// The variable that has the element meanwhile.
    local: hir::LocalId,
    step: &'a HStmt,
}

impl<'a> FnLower<'_, 'a> {
    /// `var t = xs[i]`, one change of `t` and `xs[i] = t`, the first three
    /// of `stmts`, when neither the rest nor `tail`, which ends the block,
    /// names `t`.
    pub(super) fn element_change(&mut self, stmts: &'a [HStmt], tail: Option<ExprId>) -> Option<Change<'a>> {
        let [HStmt::Let { local, init: Some(read) }, step, HStmt::Expr(store), rest @ ..] = stmts else { return None };
        let (local, read) = (*local, *read);
        let (list, index) = self.list_get(read)?;
        let (to, args) = self.map_call(*store, "List.set")?;
        let of = |p: usize| args.iter().find(|(i, _)| *i == p).map(|(_, e)| *e);
        let (again, stored) = (of(0)?, of(1)?);
        let ty = self.local_tys[local.0 as usize];
        let value = self.l.tys.adt_of(ty).is_some_and(|(a, _)| self.l.hir.adt(a).kind == hir::AdtKind::Value);
        if !value
            || !self.same_path(list, to)
            || !self.same_index(index, again)
            || !matches!(self.body.expr(stored).kind, ExprKind::Local(l) if l == local)
            || self.path_root(list).is_none()
            || self.body.local(local).boxed
            || self.cells[local.0 as usize]
            || self.borrowed.contains(&local)
            || !self.l.mty(ty).is_some_and(|m| m.is_agg())
            || !self.changes_once(step, local)
            || !rest.iter().all(|s| self.unnamed_in(s, local))
            || !tail.is_none_or(|e| self.unnamed(e, local))
        {
            return None;
        }
        Some(Change { list, index, read, local, step })
    }

    /// Whether `a` and `b`, two readings of one written index, are the same
    /// variables, numbers and operators.
    fn same_index(&self, a: ExprId, b: ExprId) -> bool {
        match (&self.body.expr(a).kind, &self.body.expr(b).kind) {
            (ExprKind::Binary(o, a, c), ExprKind::Binary(p, b, d)) => {
                o == p && self.same_index(*a, *b) && self.same_index(*c, *d)
            }
            (ExprKind::Unary(o, a), ExprKind::Unary(p, b)) => o == p && self.same_index(*a, *b),
            _ => self.same_path(a, b),
        }
    }

    /// Whether `s` changes a field of `t` as its last act, after computing
    /// what it needs without `t`, and what it lets go of runs no code of
    /// the program.
    fn changes_once(&mut self, s: &'a HStmt, t: hir::LocalId) -> bool {
        match s {
            HStmt::Assign { target, value } | HStmt::CompoundAssign { target, value, .. } => {
                let ty = self.ty(*target);
                self.part_of(*target, t) && self.l.ends_quietly(ty, 0) && self.apart_from(*value, t)
            }
            HStmt::Expr(e) | HStmt::Let { init: Some(e), .. } => {
                let body: &'a hir::Body = self.body;
                let ExprKind::Call { receiver: Some(r), args, .. } = &body.expr(*e).kind else { return false };
                let ty = self.ty(*r);
                self.part_of(*r, t) && self.changes_quietly(*e, ty) && args.iter().all(|(_, a)| self.apart_from(*a, t))
            }
            HStmt::Use { .. } | HStmt::Let { init: None, .. } => false,
        }
    }

    /// Whether `e` is a field of `t`, or of a value in it.
    fn part_of(&self, e: ExprId, t: hir::LocalId) -> bool {
        let ExprKind::Field { base, .. } = self.body.expr(e).kind else { return false };
        let value =
            self.l.tys.adt_of(self.ty(base)).is_some_and(|(a, _)| self.l.hir.adt(a).kind == hir::AdtKind::Value);
        value && (matches!(self.body.expr(base).kind, ExprKind::Local(l) if l == t) || self.part_of(base, t))
    }

    /// Whether evaluating `e` changes nothing and does not name `t`.
    fn apart_from(&mut self, e: ExprId, t: hir::LocalId) -> bool {
        !self.may_write(e) && self.unnamed(e, t)
    }

    fn unnamed(&self, e: ExprId, t: hir::LocalId) -> bool {
        hir::uses::only(self.l.hir, self.body, e, t, false, &|_, _| false)
    }

    fn unnamed_in(&self, s: &HStmt, t: hir::LocalId) -> bool {
        match *s {
            HStmt::Let { init, .. } => init.is_none_or(|e| self.unnamed(e, t)),
            HStmt::Use { init, .. } => self.unnamed(init, t),
            HStmt::Expr(e) => self.unnamed(e, t),
            HStmt::Assign { target, value } | HStmt::CompoundAssign { target, value, .. } => {
                self.unnamed(target, t) && self.unnamed(value, t)
            }
        }
    }

    /// Whether the call `e` on a collection of type `ty` changes it at
    /// once, or fails before it does, and runs no code of the program.
    fn changes_quietly(&mut self, e: ExprId, ty: Ty) -> bool {
        self.adds(e, ty)
            || (["List.set", "List.removeLast", "List.clear"].iter().any(|name| self.map_call(e, name).is_some())
                && self.l.ends_quietly(ty, 0))
    }

    /// The change `c`, made in the block of the list.
    pub(super) fn change_element(&mut self, c: &Change<'a>) {
        let outer = std::mem::replace(&mut self.loc, self.l.loc(self.body.expr(c.read).span));
        let index = self.expr(c.index);
        let index = self.snapshot(index);
        let index = self.arg(index, MTy::I64);
        if !self.proved(c.read) {
            let list = self.expr(c.list);
            let list = self.op(list, MTy::Ptr);
            self.check_index(list, index);
        }
        self.loc = outer;
        // What the change needs comes first: it may fail, or keep the list,
        // whose block is then no longer the list's alone.
        let early = self.stage_by_stage.len();
        let body: &'a hir::Body = self.body;
        let values: Vec<ExprId> = match c.step {
            HStmt::Assign { value, .. } | HStmt::CompoundAssign { value, .. } => vec![*value],
            HStmt::Expr(e) | HStmt::Let { init: Some(e), .. } => match &body.expr(*e).kind {
                ExprKind::Call { args, .. } => args.iter().map(|(_, a)| *a).collect(),
                _ => Vec::new(),
            },
            _ => Vec::new(),
        };
        for a in values {
            if matches!(body.expr(a).kind, ExprKind::Lit(_)) {
                continue;
            }
            let ty = self.ty(a);
            let v = self.expr(a);
            let v = if self.l.managed(ty) { self.pin(v, ty) } else { self.snapshot(v) };
            self.stage_by_stage.push((a, v));
        }
        let lt = self.ty(c.list);
        let slot = self.place(c.list).expect("lists take space");
        self.reserve(Operand::Addr(slot), lt, 0);
        let elem = self.local_tys[c.local.0 as usize];
        let place = self.elem_place(Operand::Copy(slot), index, elem).expect("elements take space");
        let address = self.compute(MTy::Ptr, Rvalue::Use(Operand::Addr(place)));
        let address = self.ptr_local(address);
        let own = self.locals[c.local.0 as usize].replace(address);
        let viewed = self.viewed.replace(c.local);
        self.stmt_inner(c.step);
        self.viewed = viewed;
        self.locals[c.local.0 as usize] = own;
        self.stage_by_stage.truncate(early);
    }
}
