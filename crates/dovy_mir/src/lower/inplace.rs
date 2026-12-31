// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Lists a loop writes in place (chapter 14.5).
//!
//! `y[i] = a * x[i] + y[i]` calls `set`, which makes the list its block's
//! only user before each write, a call the optimizer cannot move out of
//! the loop. When a loop uses a list variable only through `get`, `set`,
//! `store`, `storePartial` and `count`, and as the list of a `Simd.load`
//! or `Simd.loadPartial`, nothing in the
//! loop can share or resize the list: it is made unique and its count read
//! once, before the loop, and each `set` or `store`
//! inside is a checked store.

use dovy_hir as hir;
use dovy_hir::{ExprId, ExprKind, FuncKind};

use super::{FnLower, Val};
use crate::{MTy, Operand};

impl FnLower<'_, '_> {
    /// Before a loop whose condition and body are `parts`: make unique each
    /// list the loop writes in place, and read its count. `keep` lists
    /// expressions that must not see the writes (a `for` loop's list).
    /// Returns what [`Self::end_in_place`] restores.
    pub(super) fn begin_in_place(&mut self, parts: &[ExprId], keep: &[ExprId]) -> Vec<(hir::LocalId, Option<Operand>)> {
        let mut saved = Vec::new();
        for (i, def) in self.body.locals.iter().enumerate() {
            let y = hir::LocalId(i as u32);
            let lt = self.local_tys[i];
            if self.l.list_elem(lt).is_none()
                || self.cells[i]
                || def.boxed
                || def.is_self
                || !(def.mutable || def.inout)
                || self.locals[i].is_none()
                || self.in_place.iter().any(|l| l.0 == y)
            {
                continue;
            }
            let wrote = std::cell::Cell::new(false);
            let ok = |f: &hir::FuncDef, _: &[(usize, ExprId)]| {
                let list = matches!(f.kind, FuncKind::Method { adt, .. } if Some(adt) == self.l.hir.list);
                let name = f.name.rsplit('.').next().unwrap_or("");
                if list && matches!(name, "set" | "store" | "storePartial") && is_intrinsic(f) {
                    wrote.set(true);
                }
                (list && matches!(name, "get" | "set" | "count" | "store" | "storePartial" | "__prefetch")
                    || matches!(f.name.as_str(), "Simd.load" | "Simd.loadPartial"))
                    && is_intrinsic(f)
            };
            let used = parts.iter().all(|p| hir::uses::only(self.l.hir, self.body, *p, y, false, &ok));
            let none = |f: &hir::FuncDef, _: &[(usize, ExprId)]| {
                let _ = f;
                false
            };
            if !used
                || !wrote.get()
                || !keep.iter().all(|k| hir::uses::only(self.l.hir, self.body, *k, y, false, &none))
            {
                continue;
            }
            saved.push(y);
        }
        let mut restore = Vec::new();
        for y in saved {
            let lt = self.local_tys[y.0 as usize];
            let Some(place) = self.var_place(y) else { continue };
            // Read before the list is made unique, which keeps its count,
            // so the optimizer sees the count the code before read.
            let n = self.list_len(Operand::Copy(place));
            let count = self.temp(MTy::I64);
            self.assign(count, crate::Rvalue::Use(n));
            let zero = self.int(0, MTy::Ptr);
            self.reserve_op(Operand::Addr(place), lt, zero);
            // Its block does not move until the loop ends: read it once, so
            // the optimizer knows where the elements are.
            let block = self.compute(MTy::Ptr, crate::Rvalue::Use(Operand::Copy(place)));
            restore.push((y, self.list_counts.insert(y, Operand::Copy(count))));
            self.in_place.push((y, block));
        }
        restore
    }

    /// After the loop: as before [`Self::begin_in_place`].
    pub(super) fn end_in_place(&mut self, restore: Vec<(hir::LocalId, Option<Operand>)>) {
        for (y, old) in restore.into_iter().rev() {
            if let Some(i) = self.in_place.iter().rposition(|l| l.0 == y) {
                self.in_place.remove(i);
            }
            match old {
                Some(n) => self.list_counts.insert(y, n),
                None => self.list_counts.remove(&y),
            };
        }
    }

    /// `y[i] = v` for a list a loop writes in place: the index checked
    /// against the count read before the loop, then the element replaced.
    pub(super) fn set_in_place(&mut self, e: ExprId) -> Option<Val> {
        let ExprKind::Call { func, receiver: Some(r), ref args, .. } = self.body.expr(e).kind else { return None };
        let ExprKind::Local(y) = self.body.expr(r).kind else { return None };
        let block = self.in_place_block(y)?;
        let f = self.l.hir.func(func);
        let name = f.name.rsplit('.').next();
        let partial = name == Some("storePartial");
        let vector = partial || name == Some("store");
        if !(vector || name == Some("set")) || args.len() != 2 {
            return None;
        }
        let n = self.list_counts.get(&y).cloned()?;
        let elem = self.l.list_elem(self.ty(r))?;
        let (index, value) = (args.iter().find(|a| a.0 == 0)?.1, args.iter().find(|a| a.0 == 1)?.1);
        if partial {
            return Some(self.store_part_in_place(block, n, index, value));
        }
        if vector {
            return Some(self.store_in_place(e, block, n, index, value));
        }
        let index = self.expr(index);
        let index = self.op(index, MTy::I64);
        let index = self.compute(MTy::I64, crate::Rvalue::Use(index));
        // `replace` takes the value: taking it here as well counted a
        // local's reference twice.
        let v = self.expr(value);
        if !self.proved(e) {
            self.check_index_against(n, index);
        }
        if let Some(p) = self.elem_place(block, index, elem) {
            self.replace(p, v, elem);
        }
        Some(Val::None)
    }
}

impl FnLower<'_, '_> {
    /// `Simd.load(y, i)` for a list a loop writes in place: the range
    /// checked against the count read before the loop, then one read.
    pub(super) fn load_in_place(&mut self, e: ExprId) -> Option<Val> {
        let ExprKind::Call { func, receiver: None, ref args, .. } = self.body.expr(e).kind else { return None };
        let f = self.l.hir.func(func);
        let partial = f.name == "Simd.loadPartial";
        if args.len() != 2 || !(partial || f.name == "Simd.load") {
            return None;
        }
        let (list, start) = (args.iter().find(|a| a.0 == 0)?.1, args.iter().find(|a| a.0 == 1)?.1);
        let ExprKind::Local(y) = self.body.expr(list).kind else { return None };
        let block = self.in_place_block(y)?;
        let n = self.list_counts.get(&y).cloned()?;
        let start = self.expr(start);
        let start = self.op(start, MTy::I64);
        let start = self.compute(MTy::I64, crate::Rvalue::Use(start));
        if partial {
            return self.load_part_in_place(e, block, n, start);
        }
        self.vector_in_place(e, block, n, start)
    }

    /// The block of a list a loop writes in place, read before the loop.
    pub(super) fn in_place_block(&self, y: hir::LocalId) -> Option<Operand> {
        self.in_place.iter().rev().find(|l| l.0 == y).map(|l| l.1)
    }
}

/// A prelude member whose body the compiler provides.
fn is_intrinsic(f: &hir::FuncDef) -> bool {
    f.body.as_ref().is_some_and(|b| b.root.is_some_and(|root| super::is_intrinsic(b, root)))
}
