// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! A lambda given to a function that only calls it (spec chapter 7.6).
//!
//! `totals.update(key) { n -> (n ?? 0) + item.price }` makes a new function
//! value at each turn of a loop. `Map.update` calls it and forgets it, so
//! what it captures can lie in the frame of the function that wrote it:
//! no block is allocated, and what the frame's own variables hold needs no
//! further count.
//!
//! The compiler written in Dovy has the same
//! (`src/compiler/src/lower/called.dovy`).

use std::collections::HashSet;

use dovy_hir as hir;
use dovy_hir::{ExprId, ExprKind, FuncKind, Ty};

use super::closure::Slot;
use super::{FnLower, Lower, is_intrinsic};
use crate::{Base, Layout, LayoutId, MTy, Operand, Place, Rvalue};

/// The largest environment kept in a frame.
const MOST: u32 = 256;

impl Lower<'_> {
    /// Whether the function `f` only calls the function value it is given
    /// as parameter `i`, and so does every function it gives it to: when
    /// it returns, nothing refers to that value.
    pub(super) fn only_calls(&mut self, f: hir::FuncId, i: usize) -> bool {
        if let Some(known) = self.only_called.get(&(f, i)) {
            return *known;
        }
        let mut met = HashSet::from([(f, i)]);
        let mut queue = vec![(f, i)];
        while let Some(at) = queue.pop() {
            let next = match self.only_called.get(&at) {
                Some(true) => continue,
                Some(false) => None,
                None => given_to(self.hir, at.0, at.1),
            };
            let Some(next) = next else {
                self.only_called.insert((f, i), false);
                return false;
            };
            queue.extend(next.into_iter().filter(|to| met.insert(*to)));
        }
        self.only_called.extend(met.into_iter().map(|at| (at, true)));
        true
    }

    /// The layout of an environment of `size` bytes in a frame.
    fn frame_layout(&mut self, size: u32) -> LayoutId {
        if let Some(l) = self.frame_layouts.get(&size) {
            return *l;
        }
        let l = LayoutId(self.program.layouts.len() as u32);
        self.program.layouts.push(Layout {
            size,
            align: 8,
            name: "captures".into(),
            class: false,
            variants: Vec::new(),
            refs: Vec::new(),
            fields: Vec::new(),
        });
        self.frame_layouts.insert(size, l);
        l
    }
}

/// The parameters that `f` gives its parameter `i` to, when it does nothing
/// else with it than call it; `None` when it may keep it, or when a call of
/// `f` may run something else. A lambda that captures it counts as the
/// value itself.
fn given_to(hir: &hir::Hir, f: hir::FuncId, i: usize) -> Option<Vec<(hir::FuncId, usize)>> {
    let def = hir.func(f);
    if matches!(def.kind, FuncKind::Trait { .. })
        || hir.dispatch.keys().any(|(_, m)| *m == f)
        || hir.late.keys().any(|(m, _)| *m == f)
    {
        return None;
    }
    let body = def.body.as_ref()?;
    if is_intrinsic(body, body.root?) {
        return None;
    }
    // Self is no parameter of the definition, but is one of the body.
    let p = *body.params.get(i + body.params.len().checked_sub(def.params.len())?)?;
    let local = body.local(p);
    if local.mutable || local.boxed || local.inout {
        return None;
    }
    let is_it = |e: ExprId| match &body.expr(e).kind {
        ExprKind::Local(l) => *l == p,
        ExprKind::Lambda { captures, .. } => captures.contains(&p),
        _ => false,
    };
    let mut fine = HashSet::new();
    let mut out = Vec::new();
    for e in &body.exprs {
        match &e.kind {
            ExprKind::CallValue { callee, .. } if is_it(*callee) => {
                fine.insert(*callee);
            }
            ExprKind::Call { func, args, .. } => {
                for (k, a) in args.iter().filter(|(_, a)| is_it(*a)) {
                    fine.insert(*a);
                    out.push((*func, *k));
                }
            }
            _ => {}
        }
    }
    let kept = (0..body.exprs.len()).map(|e| ExprId(e as u32)).any(|e| is_it(e) && !fine.contains(&e));
    (!kept).then_some(out)
}

impl FnLower<'_, '_> {
    /// Before the arguments `args` of a call of `func` are evaluated: which
    /// of its last ones are lambdas that it only calls. Nothing runs
    /// between their making and the call, so what they capture stays.
    pub(super) fn keep_in_frame(&mut self, func: hir::FuncId, targs: &[Ty], args: &[(usize, ExprId)]) {
        let is_lambda = |b: &hir::Body, e: ExprId| matches!(b.expr(e).kind, ExprKind::Lambda { .. });
        if !args.last().is_some_and(|(_, e)| is_lambda(self.body, *e)) || !self.l.given(func, targs).is_empty() {
            return;
        }
        for (i, e) in args.iter().rev() {
            if !is_lambda(self.body, *e) {
                break;
            }
            if self.l.only_calls(func, *i) {
                self.called.insert(*e);
            }
        }
    }

    /// Room for these slots in this function's frame, as `alloc_env` makes
    /// it on the heap, whose header says that no count is kept; `None` when
    /// they take too much.
    pub(super) fn frame_env(&mut self, slots: &[Slot]) -> Option<(Place, Vec<Option<(u32, MTy)>>)> {
        let (offsets, size, align) = self.l.env_layout(slots);
        if size > MOST || align > 8 {
            return None;
        }
        let layout = self.l.frame_layout(size);
        let room = self.temp(MTy::Agg(layout));
        let ptr = self.temp(MTy::Ptr);
        self.assign(ptr, Rvalue::Use(Operand::Addr(room)));
        let Base::Local(pl) = ptr.base else { unreachable!() };
        let obj = Place { base: Base::Deref(pl), offset: 0, ty: MTy::I64 };
        let uncounted = self.int(crate::IMMORTAL as i64, MTy::I64);
        self.assign(obj, Rvalue::Use(uncounted));
        let none = self.int(0, MTy::Ptr);
        self.assign(obj.field(8, MTy::Ptr), Rvalue::Use(none));
        Some((ptr, offsets))
    }

    /// Whether this function's own variable `local` holds its value until
    /// the function or its block ends: nothing assigns it, and its count is
    /// its own, its caller's or that of the list a loop goes over.
    pub(super) fn keeps(&self, local: hir::LocalId) -> bool {
        let d = self.body.local(local);
        !d.mutable
            && !d.boxed
            && !d.inout
            && (self.params.contains(&local)
                || self.lent.contains(&local)
                || self.locals[local.0 as usize]
                    .is_some_and(|l| self.scopes.iter().flatten().any(|(owned, _)| *owned == l)))
    }
}
