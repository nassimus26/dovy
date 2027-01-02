// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Lists a loop writes in place (chapter 14.5).
//!
//! `y[i] = a * x[i] + y[i]` calls `set`, which makes the list its block's
//! only user before each write, a call the optimizer cannot move out of
//! the loop. When a loop uses a list variable only through `get`, `set`,
//! `store`, `storePartial` and `count`, and as the list of a `Simd.load`
//! or `Simd.loadPartial`, nothing in the loop can share or resize the
//! list: it is made unique and its count read once, before the loop, and
//! each `set` or `store` inside is a checked store. So is `swap`, which reads and writes two.
//!
//! Two lists that such a loop also makes trade places, `let t = prev;
//! prev = curr; curr = t`, as the rows of a table filled row by row, stay
//! each its block's only user: they are made so once, before the loop,
//! and the loops inside it that write them don't ask again.

use dovy_hir as hir;
use dovy_hir::{ExprId, ExprKind, FuncKind};

use super::rc::at;
use super::{FnLower, Val};
use crate::{BinOp, Callee, MTy, Num, Operand, Rvalue, Stmt, Terminator};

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
                let swap = self.is_swap(f);
                if swap {
                    wrote.set(true);
                }
                let part = is_store_partial(self.l.hir, f);
                if part {
                    wrote.set(true);
                }
                in_place(self.l.hir, f, &wrote) || swap || part || is_load_partial(f)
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
        self.alone_before.push(self.alone.len());
        for y in self.trading(parts) {
            let lt = self.local_tys[y.0 as usize];
            let Some(place) = self.var_place(y) else { continue };
            let zero = self.int(0, MTy::Ptr);
            self.reserve_op(Operand::Addr(place), lt, zero);
            self.alone.push(y);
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
            if !self.alone.contains(&y) {
                let zero = self.int(0, MTy::Ptr);
                self.reserve_op(Operand::Addr(place), lt, zero);
            }
            // Its block does not move until the loop ends: read it once, so
            // the optimizer knows where the elements are.
            let block = self.compute(MTy::Ptr, crate::Rvalue::Use(Operand::Copy(place)));
            restore.push((y, self.list_counts.insert(y, Operand::Copy(count))));
            self.in_place.push((y, block));
        }
        restore
    }

    /// The list variables that a loop of `parts` uses as one that it writes
    /// in place, or makes trade places with another of them, when it
    /// writes some and they do trade. Such a loop never shares them.
    fn trading(&mut self, parts: &[ExprId]) -> Vec<hir::LocalId> {
        let mut pairs: Vec<(hir::LocalId, hir::LocalId)> = Vec::new();
        let mut first: Vec<*const hir::Stmt> = Vec::new();
        let mut left = parts.to_vec();
        while let Some(e) = left.pop() {
            left.extend(hir::expr_children(self.body, e));
            let ExprKind::Block { ref stmts, .. } = self.body.expr(e).kind else { continue };
            for (i, s) in stmts.iter().enumerate() {
                // From a map's value on, statements are lowered as one step
                // of its change (`update`), not three as a trade.
                if let hir::Stmt::Let { init: Some(x), .. } = s
                    && matches!(self.body.expr(*x).kind, ExprKind::Elvis { .. })
                {
                    break;
                }
                if self.swaps(&stmts[i..])
                    && let [_, hir::Stmt::Assign { target: a, .. }, hir::Stmt::Assign { target: b, .. }, ..] =
                        stmts[i..]
                    && let (ExprKind::Local(a), ExprKind::Local(b)) = (&self.body.expr(a).kind, &self.body.expr(b).kind)
                {
                    pairs.push((*a, *b));
                    first.push(s);
                }
            }
        }
        if pairs.is_empty() {
            return Vec::new();
        }
        let wrote = std::cell::Cell::new(false);
        let ok = |f: &hir::FuncDef, _: &[(usize, ExprId)]| {
            let list = matches!(f.kind, FuncKind::Method { adt, .. } if Some(adt) == self.l.hir.list);
            let name = f.name.rsplit('.').next().unwrap_or("");
            let swap = self.is_swap(f);
            if list && matches!(name, "set" | "store") || swap {
                wrote.set(true);
            }
            (list && matches!(name, "get" | "set" | "count" | "store" | "__prefetch") || f.name == "Simd.load")
                && is_intrinsic(f)
                || swap
        };
        let trades = |stmts: &[hir::Stmt]| stmts.first().is_some_and(|s| first.contains(&std::ptr::from_ref(s)));
        let mut writes: Vec<hir::LocalId> = Vec::new();
        let mut out: Vec<hir::LocalId> = pairs.iter().flat_map(|p| [p.0, p.1]).collect();
        out.sort();
        out.dedup();
        out.retain(|&y| {
            wrote.set(false);
            let i = y.0 as usize;
            let def = self.body.local(y);
            let holds = self.l.list_elem(self.local_tys[i]).is_some()
                && !def.is_self
                && (def.mutable || def.inout)
                && !self.alone.contains(&y)
                && !self.in_place.iter().any(|l| l.0 == y)
                && parts.iter().all(|p| hir::uses::only_traded(self.l.hir, self.body, *p, y, &ok, &trades));
            if wrote.get() {
                writes.push(y);
            }
            holds
        });
        // Each only trades with another of them.
        while let Some(at) = out.iter().position(|y| {
            pairs.iter().any(|p| (p.0 == *y && !out.contains(&p.1)) || (p.1 == *y && !out.contains(&p.0)))
        }) {
            out.remove(at);
        }
        if out.iter().any(|y| writes.contains(y)) { out } else { Vec::new() }
    }

    /// After the loop: as before [`Self::begin_in_place`].
    pub(super) fn end_in_place(&mut self, restore: Vec<(hir::LocalId, Option<Operand>)>) {
        let before = self.alone_before.pop().expect("a loop was begun");
        self.alone.truncate(before);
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
        let known = match (self.in_place_block(y), self.list_counts.get(&y).cloned()) {
            (Some(block), Some(n)) => Some((block, n)),
            _ if self.alone.contains(&y) => None,
            _ => return None,
        };
        let f = self.l.hir.func(func);
        let name = f.name.rsplit('.').next();
        let (vector, partial) = (name == Some("store"), name == Some("storePartial"));
        if !(vector || partial || name == Some("set")) || args.len() != 2 {
            return None;
        }
        let elem = self.l.list_elem(self.ty(r))?;
        let (index, value) = (args.iter().find(|a| a.0 == 0)?.1, args.iter().find(|a| a.0 == 1)?.1);
        if partial {
            let (block, n) = known?;
            return Some(self.store_part_in_place(block, n, index, value));
        }
        if vector {
            let (block, n) = known?;
            return Some(self.store_in_place(e, block, n, index, value));
        }
        let index = self.expr(index);
        let index = self.op(index, MTy::I64);
        let index = self.compute(MTy::I64, crate::Rvalue::Use(index));
        // `replace` takes the value: taking it here as well counted a
        // local's reference twice.
        let v = self.expr(value);
        let (block, n) = match known {
            Some(known) => known,
            None => {
                let at = self.var_place(y)?;
                let block = self.compute(MTy::Ptr, crate::Rvalue::Use(Operand::Copy(at)));
                let n = self.list_len(block);
                (block, self.compute(MTy::I64, crate::Rvalue::Use(n)))
            }
        };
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
        let partial = is_load_partial(f);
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

    /// `y.swap(i, j)` for a list a loop writes in place: the two indices
    /// checked against the count read before the loop, as `swap` checks
    /// them, then the elements exchanged.
    pub(super) fn swap_in_place(&mut self, e: ExprId) -> Option<Val> {
        let ExprKind::Call { func, receiver: Some(r), ref args, ref defaults, .. } = self.body.expr(e).kind else {
            return None;
        };
        let ExprKind::Local(y) = self.body.expr(r).kind else { return None };
        let block = self.in_place_block(y)?;
        let n = self.list_counts.get(&y).cloned()?;
        let f = self.l.hir.func(func);
        let [(0, i), (1, j)] = args[..] else { return None };
        if !self.is_swap(f) || !defaults.is_empty() {
            return None;
        }
        let refuse = f.body.as_ref()?.exprs.iter().find_map(|x| match x.kind {
            ExprKind::Call { func, .. } if self.l.hir.func(func).name == "__noElement" => Some(func),
            _ => None,
        })?;
        let elem = self.l.list_elem(self.ty(r))?;
        let index = [i, j].map(|x| {
            let v = self.expr(x);
            let v = self.op(v, MTy::I64);
            self.compute(MTy::I64, Rvalue::Use(v))
        });
        // Counted without a sign, one below zero is past every count.
        let unsigned = Num::Int { bits: 64, signed: false };
        for i in index {
            let site = self.l.program.add_data(Vec::new());
            let ok = self.compute(MTy::I8, Rvalue::Bin(BinOp::Lt, unsigned, i, n, site));
            let (fine, refused) = (self.new_block(), self.new_block());
            self.term_to(Terminator::Branch { cond: ok, then: fine, els: refused }, refused);
            let refuse = self.l.func_id(refuse, Vec::new());
            self.push(Stmt::Call { dest: None, callee: Callee::Func(refuse), args: vec![i, n] });
            self.term_to(Terminator::Goto(fine), fine);
        }
        if let (Some(a), Some(b)) = (self.elem_place(block, index[0], elem), self.elem_place(block, index[1], elem)) {
            let t = self.temp(a.ty);
            self.store(t, at(a));
            self.store(a, at(b));
            self.store(b, at(t));
        }
        Some(Val::None)
    }

    /// `List.swap`, which changes neither the block nor the count.
    fn is_swap(&self, f: &hir::FuncDef) -> bool {
        f.name == "List.swap" && f.span.file == self.l.hir.prelude_file
    }

    /// The block of a list a loop writes in place, read before the loop.
    pub(super) fn in_place_block(&self, y: hir::LocalId) -> Option<Operand> {
        self.in_place.iter().rev().find(|l| l.0 == y).map(|l| l.1)
    }
}

/// Whether `f`, called on a list, reads or writes its elements where they
/// are and does nothing else; `wrote` is set when it writes.
pub(super) fn in_place(hir: &hir::Hir, f: &hir::FuncDef, wrote: &std::cell::Cell<bool>) -> bool {
    let list = matches!(f.kind, FuncKind::Method { adt, .. } if Some(adt) == hir.list);
    let name = f.name.rsplit('.').next().unwrap_or("");
    if list && matches!(name, "set" | "store") && is_intrinsic(f) {
        wrote.set(true);
    }
    (list && matches!(name, "get" | "set" | "count" | "store" | "__prefetch") || f.name == "Simd.load")
        && is_intrinsic(f)
}

/// `List.storePartial`, which writes the lanes that are inside the list.
fn is_store_partial(hir: &hir::Hir, f: &hir::FuncDef) -> bool {
    matches!(f.kind, FuncKind::Method { adt, .. } if Some(adt) == hir.list)
        && f.name.rsplit('.').next() == Some("storePartial")
        && is_intrinsic(f)
}

/// `Simd.loadPartial`, which reads the lanes that are inside the list.
fn is_load_partial(f: &hir::FuncDef) -> bool {
    f.name == "Simd.loadPartial" && is_intrinsic(f)
}

/// A prelude member whose body the compiler provides.
fn is_intrinsic(f: &hir::FuncDef) -> bool {
    f.body.as_ref().is_some_and(|b| b.root.is_some_and(|root| super::is_intrinsic(b, root)))
}
