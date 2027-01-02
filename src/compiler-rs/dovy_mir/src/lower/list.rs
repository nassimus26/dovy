// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! `List<T>` (chapter 28.3).
//!
//! A list is the address of a heap block, or, when it has never held an
//! element, of a constant empty one: the block header, the length, the
//! capacity, then the elements, stored inline. On a target with 32-bit
//! addresses null is the empty list. Elsewhere null is only what a list
//! leaves behind when it is moved out, or what a variable holds before its
//! first value: it is let go of, and never read. Copies of a list share the block, counted like
//! any other; a change first makes the block unique (copy on write). The
//! prelude declares `List`; the members whose body is `intrinsic()` are
//! made here, and the runtime grows and copies blocks.

use std::collections::HashSet;

use dovy_hir as hir;
use dovy_hir::{ExprId, ExprKind, FuncKind, Ty};

use super::rc::at;
use super::{FnLower, Val};
use crate::{
    Base, BinOp, Callee, Const, LIST_CAP, LIST_ELEMS, LIST_LEN, LIST_UNIQUE_MASK, LocalId, MTy, Num, Operand, Place,
    RuntimeFn, Rvalue, Stmt, Terminator, TrapKind,
};

impl FnLower<'_, '_> {
    /// `[a, b, c]`.
    pub(super) fn list_lit(&mut self, elems: &[ExprId], ty: Ty) -> Val {
        let slot = self.temp(MTy::Ptr);
        let empty = if elems.is_empty() { self.empty_list() } else { self.int(0, MTy::Ptr) };
        self.assign(slot, Rvalue::Use(empty));
        if !elems.is_empty() {
            let elem = self.l.list_elem(ty).unwrap();
            let vals = self.eval_list(elems);
            self.reserve(Operand::Addr(slot), ty, elems.len() as i64);
            let block = self.local_of(slot);
            if let Some(emty) = self.l.mty(elem) {
                let size = self.l.program.size_of(emty);
                for (i, v) in vals.into_iter().enumerate() {
                    let mut v = self.take(v, elem);
                    // A value of several words read from a block (`[b.node]`)
                    // goes through a temporary holding the references just
                    // taken, so the store gives exactly those, as in `replace`.
                    if let Val::Mem(src) = v
                        && !matches!(src.base, Base::Local(_))
                    {
                        let t = self.temp(src.ty);
                        self.store(t, v);
                        v = at(t);
                    }
                    let place = Place { base: Base::Deref(block), offset: LIST_ELEMS + i as u32 * size, ty: emty };
                    self.store(place, v);
                }
            }
            let n = self.int(elems.len() as i64, MTy::I64);
            self.assign(Place { base: Base::Deref(block), offset: LIST_LEN, ty: MTy::I64 }, Rvalue::Use(n));
        }
        self.own(Val::Op(Operand::Copy(slot)), ty)
    }

    /// `[1, 2, 4]`, a list of numbers, `Bool`s or `Char`s written there: a
    /// constant block that is never counted, which the first change copies.
    /// Nothing is made each time it is read.
    pub(super) fn fixed_list(&mut self, body: &hir::Body, elems: &[ExprId], ty: Ty) -> Option<Val> {
        let elem = self.l.list_elem(ty)?;
        let emty = self.l.mty(elem)?;
        if self.l.program.ptr_bytes != 8 || elems.is_empty() || emty.is_agg() || emty == MTy::Ptr {
            return None;
        }
        let size = self.l.program.size_of(emty) as usize;
        let mut data = crate::IMMORTAL.to_le_bytes().to_vec();
        data.extend_from_slice(&[0; 8]);
        data.extend_from_slice(&(elems.len() as i64).to_le_bytes());
        data.extend_from_slice(&(elems.len() as i64).to_le_bytes());
        for e in elems {
            let ExprKind::Lit(lit) = &body.expr(*e).kind else { return None };
            if matches!(lit, hir::Lit::Str(_) | hir::Lit::Unit | hir::Lit::Null) {
                return None;
            }
            let bits = match self.lit(lit, elem) {
                Val::Op(Operand::Const(Const::Int(v, _))) => v.to_le_bytes(),
                Val::Op(Operand::Const(Const::F32(v))) => u64::from(v.to_bits()).to_le_bytes(),
                Val::Op(Operand::Const(Const::F64(v))) => v.to_bits().to_le_bytes(),
                _ => return None,
            };
            data.extend_from_slice(&bits[..size]);
        }
        let slot = self.temp(MTy::Ptr);
        let block = Operand::Const(Const::DataAt(self.l.program.add_data(data), 0));
        self.assign(slot, Rvalue::Use(block));
        self.literals.insert(self.local_of(slot));
        Some(Val::Op(Operand::Copy(slot)))
    }

    /// Whether the list written at `e` is only read where it stands: the
    /// value of a `let`, or what a function that makes no object is called
    /// with. One that a `var`, a field or another list holds is most likely
    /// changed there, and is made as a block of its own.
    pub(super) fn read_only_list(&mut self, e: ExprId) -> bool {
        if self.read_only.is_none() {
            let mut found = HashSet::new();
            for x in &self.body.exprs {
                match &x.kind {
                    ExprKind::Block { stmts, .. } => {
                        for s in stmts {
                            if let hir::Stmt::Let { local, init: Some(e) } = s
                                && !self.body.local(*local).mutable
                            {
                                found.insert(*e);
                            }
                        }
                    }
                    ExprKind::Call { func, receiver, args, .. }
                        if !matches!(self.l.hir.func(*func).kind, FuncKind::Ctor { .. }) =>
                    {
                        found.extend(receiver.iter().chain(args.iter().map(|(_, a)| a)));
                    }
                    _ => {}
                }
            }
            self.read_only = Some(found);
        }
        self.read_only.as_ref().is_some_and(|f| f.contains(&e))
    }

    /// The list a call of `func`, a constant such as `const T: List<Int> =
    /// [3, 1, 4]`, gives: its own block, without the call.
    pub(super) fn constant_list(&mut self, e: ExprId, ty: Ty) -> Option<Val> {
        let ExprKind::Call { func, receiver: None, ref args, ref targs, .. } = self.body.expr(e).kind else {
            return None;
        };
        let def = self.l.hir.func(func);
        if !args.is_empty() || !targs.is_empty() || !def.params.is_empty() || !matches!(def.kind, FuncKind::Free) {
            return None;
        }
        let body = def.body.as_ref()?;
        let ExprKind::ListLit(ref elems) = body.expr(body.root?).kind else { return None };
        if self.l.array_of(ty).is_some() {
            return None;
        }
        self.fixed_list(body, elems, ty)
    }

    /// A new empty list: one constant block that is never counted, with no
    /// element and no room, which the first change copies. No read of a
    /// list then looks for a null first ([`Self::list_len`]), nor does a
    /// loop that adds to one, and LLVM keeps its length in a register.
    /// Whatever makes an empty list gives this one.
    pub(super) fn empty_list(&mut self) -> Operand {
        if self.l.program.ptr_bytes != 8 {
            return self.int(0, MTy::Ptr);
        }
        let mut data = crate::IMMORTAL.to_le_bytes().to_vec();
        data.resize(LIST_ELEMS as usize, 0);
        Operand::Const(Const::DataAt(self.l.program.add_data(data), 0))
    }

    /// `for x in source` written for a type parameter with an
    /// `iterator()`, where the function is made for a `List`: the loop's
    /// variable, the list and the body. The checker wrote
    /// `var it = source.iterator()` and `while true { let x = it.next()
    /// ?? break; body }` (28.2); the list's own cursor gives the elements
    /// of the list as it was when the loop started, in order, which is
    /// what `for x in list` does without a cursor and without a call for
    /// each element.
    pub(super) fn list_iteration(&mut self, e: ExprId) -> Option<(hir::LocalId, ExprId, ExprId)> {
        let ExprKind::Block { stmts, tail: Some(looped) } = &self.body.expr(e).kind else { return None };
        let [hir::Stmt::Let { local: it, init: Some(iter) }] = &stmts[..] else { return None };
        if self.body.local(*it).name != "<iterator>" {
            return None;
        }
        let ExprKind::Call { func, receiver: Some(source), .. } = self.body.expr(*iter).kind else { return None };
        let FuncKind::Trait { trait_, index } = self.l.hir.func(func).kind else { return None };
        let lt = self.ty(source);
        self.l.list_elem(lt)?;
        let list = self.l.hir.adt(self.l.hir.list?);
        let own = list.impls.iter().find(|i| i.trait_ref.trait_ == trait_)?.funcs.get(index)?;
        if self.l.hir.func(*own).name != "List.iterator" {
            return None;
        }
        let ExprKind::While { body: step, .. } = self.body.expr(*looped).kind else { return None };
        let ExprKind::Block { stmts, tail: None } = &self.body.expr(step).kind else { return None };
        let [hir::Stmt::Let { local: var, init: Some(_) }, hir::Stmt::Expr(body)] = &stmts[..] else { return None };
        Some((*var, source, *body))
    }

    /// `for x in list`: the elements of the list as it was when the loop
    /// started. The loop holds a reference to the block, so a change to
    /// the list inside the loop copies it.
    pub(super) fn for_each(&mut self, var: hir::LocalId, list: ExprId, body: ExprId) {
        if self.int_sum_loop(var, list, body) || self.fill_loop(var, super::filled::Turns::List(list), body) {
            return;
        }
        let lt = self.ty(list);
        let elem = self.l.list_elem(lt).unwrap();
        // A list parameter the function never reassigns needs no
        // reference of the loop's own: the caller's keeps the block, and
        // a change inside the loop copies it rather than changing it.
        // Nor does an element of a list that stays as it is meanwhile.
        let lent = self.fixed_element(list).or_else(|| self.element_of_kept(list, body));
        let stable = lent.is_some() || self.stable_list(list) || self.stays_during(list, body);
        let row = if stable { None } else { self.held_row(list, body) };
        let restore = self.begin_in_place(&[body], &[list]);
        self.open_temps();
        if let Some((r, idx, changed)) = row {
            let (snap, held) = self.row_held_if(r, idx, self.proved(list), &changed, lt);
            self.close_temps();
            self.own(at(held), lt);
            self.each_of(var, list, body, snap, elem);
            self.end_in_place(restore);
            return;
        }
        let v = match lent {
            Some((r, idx)) => self.lend_element(r, idx, self.proved(list)).expect("a list is a word"),
            None => self.expr(list),
        };
        let snap = self.temp(MTy::Ptr);
        if stable {
            self.store(snap, v);
            self.close_temps();
        } else {
            let v = self.take(v, lt);
            self.store(snap, v);
            self.close_temps();
            self.own(at(snap), lt);
        }
        self.each_of(var, list, body, snap, elem);
        self.end_in_place(restore);
    }

    /// Row `idx` of `r`, for a loop that may change those at `changed`: the
    /// row, and a second reference to it if it is one of them, or null.
    fn row_held_if(&mut self, r: ExprId, idx: ExprId, proved: bool, changed: &[ExprId], lt: Ty) -> (Place, Place) {
        let index = self.expr(idx);
        let index = self.op(index, MTy::I64);
        let index = self.compute(MTy::I64, Rvalue::Use(index));
        let list = self.expr(r);
        let list = self.op(list, MTy::Ptr);
        if !proved {
            self.check_index_of(r, idx, list, index);
        }
        let v = at(self.elem_place(list, index, lt).expect("a list is a word"));
        let snap = self.temp(MTy::Ptr);
        self.store(snap, v);
        let held = self.temp(MTy::Ptr);
        let none = self.int(0, MTy::Ptr);
        self.assign(held, Rvalue::Use(none));
        let (hold, go) = (self.new_block(), self.new_block());
        for &x in changed {
            let other = self.expr(x);
            let other = self.op(other, MTy::I64);
            let site = self.l.program.add_data(Vec::new());
            let num = Num::Int { bits: 64, signed: true };
            let same = self.compute(MTy::I8, Rvalue::Bin(BinOp::Eq, num, index, other, site));
            let next = self.new_block();
            self.term_to(Terminator::Branch { cond: same, then: hold, els: next }, next);
        }
        self.term_to(Terminator::Goto(go), hold);
        self.retain(at(snap), lt);
        self.store(held, at(snap));
        self.term_to(Terminator::Goto(go), go);
        (snap, held)
    }

    /// The turns of `for var in list`, whose block is in `snap`.
    fn each_of(&mut self, var: hir::LocalId, list: ExprId, body: ExprId, snap: Place, elem: Ty) {
        let n = self.list_len(Operand::Copy(snap));
        let i = self.temp(MTy::I64);
        let zero = self.int(0, MTy::I64);
        self.assign(i, Rvalue::Use(zero));
        let (cond, body_b, latch, exit) = (self.new_block(), self.new_block(), self.new_block(), self.new_block());
        self.term_to(Terminator::Goto(cond), cond);
        let site = self.l.program.add_data(Vec::new());
        let num = Num::Int { bits: 64, signed: false };
        let go = self.compute(MTy::I8, Rvalue::Bin(BinOp::Lt, num, Operand::Copy(i), n, site));
        self.term_to(Terminator::Branch { cond: go, then: body_b, els: exit }, body_b);
        if let Some(place) = self.elem_place(Operand::Copy(snap), Operand::Copy(i), elem)
            && let Some(l) = self.locals[var.0 as usize]
        {
            self.state_elem_range(list, place);
            let lty = self.func.locals[l.0 as usize];
            self.store(Place::local(l, lty), at(place));
            self.lent.push(var);
            self.start_text(var);
        }
        self.loop_body(latch, exit, body);
        self.term_to(Terminator::Goto(latch), latch);
        let one = self.int(1, MTy::I64);
        self.assign(i, Rvalue::Bin(BinOp::Add, num, Operand::Copy(i), one, site));
        self.term_to(Terminator::Goto(cond), exit);
    }

    /// Whether `list` is `rows[i]` with `rows` a list that stays as it is
    /// while `body` runs, and `i` only computing: its variable keeps the
    /// block of `rows` until the loop ends, and the block keeps the row. A
    /// change through another holder of either copies it.
    fn element_of_kept(&mut self, list: ExprId, body: ExprId) -> Option<(ExprId, ExprId)> {
        let (r, idx) = self.list_get(list)?;
        (self.quiet_index(idx) && self.stays_during(r, body)).then_some((r, idx))
    }

    /// `xs.add(v)` on a list variable of this function, an `inout` one or a
    /// field reached through what nothing reassigns, whose elements hold references, written where it is called: a value just made
    /// moves into the list, where the call would count it once more for
    /// the list and then release the caller's own (chapter 27.4).
    pub(super) fn add_in_place(
        &mut self,
        func: hir::FuncId,
        receiver: Option<ExprId>,
        args: &[(usize, ExprId)],
        defaults: &[usize],
    ) -> Option<Val> {
        let r = receiver?;
        let [(_, arg)] = args else { return None };
        let def = self.l.hir.func(func);
        let on_list = matches!(def.kind, hir::FuncKind::Method { adt, .. } if Some(adt) == self.l.hir.list);
        if !on_list || !defaults.is_empty() || def.name.rsplit('.').next() != Some("add") {
            return None;
        }
        match self.body.expr(r).kind {
            hir::ExprKind::Local(root) => {
                if self.body.local(root).boxed || self.cells[root.0 as usize] {
                    return None;
                }
            }
            hir::ExprKind::Field { base, index } if self.stays(base) => {
                let of = self.ty(base);
                let (adt, _) = self.l.tys.adt_of(of)?;
                if self.l.hir.adt(adt).shared || self.l.hir.adt(adt).fields.get(index).is_none_or(|f| f.weak) {
                    return None;
                }
            }
            _ => return None,
        }
        let lt = self.ty(r);
        let elem = self.l.list_elem(lt)?;
        if !self.l.managed(elem) {
            return None;
        }
        // The value first, in a temporary that owns it: making room may
        // move the list's block.
        let v = self.expr(*arg);
        let v = self.pin(v, elem);
        let slot = self.place(r).expect("lists take space");
        self.reserve(Operand::Addr(slot), lt, 1);
        let block = self.ptr_local(Operand::Copy(slot));
        let len = Place { base: Base::Deref(block), offset: LIST_LEN, ty: MTy::I64 };
        let n = self.compute(MTy::I64, Rvalue::Use(Operand::Copy(len)));
        if let Some(place) = self.elem_place(Operand::Copy(Place::local(block, MTy::Ptr)), n, elem) {
            let value = self.take(v, elem);
            self.store(place, value);
        }
        self.bump_len(len, n, 1);
        Some(Val::None)
    }

    /// Whether `e` is `xs[i]` with `xs` a list parameter that nothing
    /// reassigns (or a list borrowed from one), and elements that hold
    /// references. The caller keeps the block until the function returns,
    /// and a block with another holder is copied, not changed in place:
    /// the element stays as it is, and alive.
    pub(super) fn fixed_element(&mut self, e: ExprId) -> Option<(ExprId, ExprId)> {
        let hir::ExprKind::Call { func, receiver: Some(r), ref args, ref defaults, .. } = self.body.expr(e).kind else {
            return None;
        };
        let def = self.l.hir.func(func);
        let on_list = matches!(def.kind, hir::FuncKind::Method { adt, .. } if Some(adt) == self.l.hir.list);
        if !on_list || !defaults.is_empty() || args.len() != 1 || def.name.rsplit('.').next() != Some("get") {
            return None;
        }
        // Not a `let` of the function's own: its last use may move its
        // block to another holder, which may then change it in place.
        if !self.stable_list(r) {
            return None;
        }
        let elem = self.l.list_elem(self.ty(r))?;
        self.l.managed(elem).then_some((r, args[0].1))
    }

    /// `xs[i]` of [`Self::fixed_element`], read where it is: checked, then
    /// lent, with no reference of its own (chapter 10.4).
    pub(super) fn get_in_place(&mut self, e: ExprId) -> Option<Val> {
        let (r, idx) = self.fixed_element(e)?;
        self.lend_element(r, idx, self.proved(e))
    }

    /// Element `idx` of the list `r`, checked and read where it is, with
    /// no reference of its own: for a reader that the list outlives.
    pub(super) fn lend_element(&mut self, r: ExprId, idx: ExprId, proved: bool) -> Option<Val> {
        let elem = self.l.list_elem(self.ty(r))?;
        let list = self.expr(r);
        let list = self.op(list, MTy::Ptr);
        let index = self.expr(idx);
        let index = self.op(index, MTy::I64);
        if !proved {
            self.check_index_of(r, idx, list, index);
        }
        let place = self.elem_place(list, index, elem)?;
        // Read once into a temporary: whoever keeps the value counts and
        // stores that one reading.
        let t = self.temp(place.ty);
        self.store(t, at(place));
        Some(at(t))
    }

    /// Whether `e` only reads variables and computes: evaluating it runs
    /// no other code, so nothing a caller has read changes meanwhile.
    pub(super) fn quiet_index(&self, e: ExprId) -> bool {
        match &self.body.expr(e).kind {
            hir::ExprKind::Lit(_) | hir::ExprKind::Local(_) => true,
            hir::ExprKind::Unary(_, a) => self.quiet_index(*a),
            hir::ExprKind::Cast { value, .. } => self.quiet_index(*value),
            hir::ExprKind::Binary(_, a, b) => self.quiet_index(*a) && self.quiet_index(*b),
            // A number in a value or an object that is there already.
            hir::ExprKind::Field { base, .. } => matches!(self.ty(e), Ty::Int(_)) && self.quiet_index(*base),
            _ => false,
        }
    }

    /// The parts of `e` when it is `r.get(i)` on a list, by the member
    /// the compiler writes itself.
    pub(super) fn list_get(&self, e: ExprId) -> Option<(ExprId, ExprId)> {
        let hir::ExprKind::Call { func, receiver: Some(r), ref args, ref defaults, .. } = self.body.expr(e).kind else {
            return None;
        };
        let def = self.l.hir.func(func);
        let on_list = matches!(def.kind, hir::FuncKind::Method { adt, .. } if Some(adt) == self.l.hir.list);
        let plain = on_list && defaults.is_empty() && args.len() == 1 && def.name.rsplit('.').next() == Some("get");
        let ours = def.body.as_ref().is_some_and(|b| b.root.is_some_and(|root| super::is_intrinsic(b, root)));
        (plain && ours).then(|| (r, args[0].1))
    }

    /// Whether `e` is a row of rows, `rows[i]` with `rows` a variable, a
    /// field of one or such a row itself, and an index that only
    /// computes: a list read only to read one of its own elements next.
    fn row(&self, e: ExprId) -> bool {
        self.l.list_elem(self.ty(e)).is_some() && self.quiet_get(e)
    }

    /// Whether `e` is an element of a variable, of a field of one or of a
    /// row, with an index that only computes: finding it runs no code.
    fn quiet_get(&self, e: ExprId) -> bool {
        let Some((r, idx)) = self.list_get(e) else { return false };
        self.quiet_index(idx) && (self.row(r) || self.row_holder(r))
    }

    /// Whether `e` is such an element, of a type that is counted, or a call
    /// of a function that lends one, which [`Self::glance`] can lend.
    pub(super) fn glances(&mut self, e: ExprId) -> bool {
        (self.quiet_get(e) && self.l.managed(self.ty(e))) || self.quiet_lent(e)
    }

    pub(super) fn row_holder(&self, e: ExprId) -> bool {
        match self.body.expr(e).kind {
            hir::ExprKind::Local(_) => true,
            hir::ExprKind::Field { base, .. } => self.row_holder(base),
            _ => false,
        }
    }

    /// Whether `e` is `rows[i][j]`, an element of a row of
    /// [`Self::row`], with an index that only computes.
    pub(super) fn row_element(&self, e: ExprId) -> bool {
        self.list_get(e).is_some_and(|(r, idx)| self.row(r) && self.quiet_index(idx))
    }

    /// The row whose count `e` reads, when it is `rows[i].count`.
    pub(super) fn row_count(&self, e: ExprId) -> Option<ExprId> {
        let hir::ExprKind::Call { func, receiver: Some(r), ref args, .. } = self.body.expr(e).kind else {
            return None;
        };
        let def = self.l.hir.func(func);
        let on_list = matches!(def.kind, hir::FuncKind::Method { adt, .. } if Some(adt) == self.l.hir.list);
        let ours = def.body.as_ref().is_some_and(|b| b.root.is_some_and(|root| super::is_intrinsic(b, root)));
        (on_list && ours && args.is_empty() && def.name.rsplit('.').next() == Some("count") && self.row(r)).then_some(r)
    }

    /// `rows[i].count`: the row is lent for the reading.
    pub(super) fn count_in_row(&mut self, r: ExprId) -> Option<Val> {
        let row = self.lend_row(r)?;
        let n = self.list_len(row);
        Some(Val::Op(n))
    }

    /// The row `e` of [`Self::row`], checked and lent: nothing runs
    /// between this reading and the reading of its element, so the row
    /// needs no reference of its own (chapter 10.4).
    pub(super) fn lend_row(&mut self, e: ExprId) -> Option<Operand> {
        let row = self.glance(e)?;
        Some(self.op(row, MTy::Ptr))
    }

    /// The sides of a comparison of texts such as `names[i] == name`, the
    /// elements read where they are: neither side runs code that could let
    /// go of one, nor does the comparison.
    pub(super) fn texts_in_place(&mut self, op: hir::BinOp, a: ExprId, b: ExprId) -> Option<Vec<Val>> {
        if !matches!(op, hir::BinOp::Eq | hir::BinOp::Ne) || self.ty(a) != Ty::Str {
            return None;
        }
        let sides = [a, b].map(|e| (e, self.glances(e)));
        let quiet = |e: ExprId| matches!(self.body.expr(e).kind, hir::ExprKind::Lit(_) | hir::ExprKind::Local(_));
        if !sides.iter().any(|s| s.1) || !sides.iter().all(|s| s.1 || quiet(s.0)) {
            return None;
        }
        sides.into_iter().map(|(e, peeked)| if peeked { self.glance(e) } else { Some(self.expr(e)) }).collect()
    }

    /// The element `e` of [`Self::glances`], checked and lent, for a use
    /// before any code runs that could let go of it.
    pub(super) fn glance(&mut self, e: ExprId) -> Option<Val> {
        let Some((r, idx)) = self.list_get(e) else { return Some(self.lent_call(e)) };
        let elem = self.l.list_elem(self.ty(r))?;
        let list = if self.row(r) {
            self.lend_row(r)?
        } else {
            let list = self.expr(r);
            self.op(list, MTy::Ptr)
        };
        let index = self.expr(idx);
        let index = self.op(index, MTy::I64);
        if !self.proved(e) {
            self.check_index_of(r, idx, list, index);
        }
        let place = self.elem_place(list, index, elem)?;
        let t = self.temp(place.ty);
        self.store(t, at(place));
        Some(at(t))
    }

    /// `rows[i][j]` of [`Self::row_element`]: the row is lent, and the
    /// element is read as any element is.
    pub(super) fn get_in_row(&mut self, e: ExprId) -> Option<Val> {
        let (r, idx) = self.list_get(e)?;
        let elem = self.l.list_elem(self.ty(r))?;
        let row = self.lend_row(r)?;
        let index = self.expr(idx);
        let index = self.op(index, MTy::I64);
        if !self.proved(e) {
            self.check_index(row, index);
        }
        let Some(place) = self.elem_place(row, index, elem) else { return Some(Val::None) };
        // Read once into a temporary, which owns what it counts.
        let t = self.temp(place.ty);
        self.store(t, at(place));
        if self.l.managed(elem) {
            self.retain(at(t), elem);
        }
        Some(self.own(at(t), elem))
    }

    /// The path to `e` when it is a list that is an element of a list,
    /// `rows[i]` or deeper, from a variable or a field: the lists from
    /// the outermost in, each with its index. A `mut fun` called on it
    /// changes the element where it is (chapter 4.3).
    pub(super) fn element_path(&self, e: ExprId) -> Option<Vec<(ExprId, ExprId)>> {
        let mut path = Vec::new();
        let mut at = e;
        while let Some((r, idx)) = self.list_get(at) {
            self.l.list_elem(self.ty(at))?;
            path.push((r, idx));
            at = r;
        }
        let rooted = matches!(self.body.expr(at).kind, hir::ExprKind::Local(_) | hir::ExprKind::Field { .. });
        if path.is_empty() || !rooted {
            return None;
        }
        path.reverse();
        Some(path)
    }

    /// The indices of `path`, evaluated in order, each kept in a
    /// temporary.
    pub(super) fn path_indices(&mut self, path: &[(ExprId, ExprId)]) -> Vec<Operand> {
        path.iter()
            .map(|&(_, idx)| {
                let v = self.expr(idx);
                let v = self.op(v, MTy::I64);
                self.compute(MTy::I64, Rvalue::Use(v))
            })
            .collect()
    }

    /// The address of the element `path` leads to, for a callee that
    /// changes it: each list on the way is checked and made its block's
    /// only user, as a write to it does. Nothing else may run between
    /// this and the call.
    pub(super) fn path_slot(
        &mut self,
        path: &[(ExprId, ExprId)],
        indices: &[Operand],
        holding: Option<bool>,
    ) -> Option<Operand> {
        // The list of the rows needs no test where its field alone has it.
        let mut own = self.field_alone(path[0].0);
        let mut p = self.held_place(path[0].0, holding)?;
        for (&(list, _), &index) in path.iter().zip(indices) {
            let lt = self.ty(list);
            let elem = self.l.list_elem(lt)?;
            self.check_index(Operand::Copy(p), index);
            if !std::mem::take(&mut own) {
                self.reserve(Operand::Addr(p), lt, 0);
            }
            p = self.elem_place(Operand::Copy(p), index, elem)?;
        }
        Some(Operand::Addr(p))
    }

    /// The body of a `List` member declared `= intrinsic()`.
    pub(super) fn intrinsic(&mut self, name: &str) {
        let (self_index, _) =
            self.body.locals.iter().enumerate().find(|(_, l)| l.is_self).expect("list intrinsics are methods");
        let lt = self.local_tys[self_index];
        let elem = self.l.list_elem(lt).expect("list intrinsics are members of `List`");
        let me = self.locals[self_index].unwrap();
        let params: Vec<LocalId> = self
            .body
            .params
            .iter()
            .filter(|p| !self.body.local(**p).is_self)
            .filter_map(|p| self.locals[p.0 as usize])
            .collect();
        let param = |f: &Self, i: usize| Place::local(params[i], f.func.locals[params[i].0 as usize]);
        // A `mut fun` gets the address of the caller's list.
        let slot = Operand::Copy(Place::local(me, MTy::Ptr));
        let current = |f: &Self| {
            if f.self_by_ref {
                Operand::Copy(Place { base: Base::Deref(me), offset: 0, ty: MTy::Ptr })
            } else {
                Operand::Copy(Place::local(me, MTy::Ptr))
            }
        };
        let result = match name.rsplit('.').next().unwrap_or(name) {
            "count" => Val::Op(self.list_len(current(self))),
            "__countAlone" => Val::Op(self.block_len(current(self))),
            "get" | "getUnchecked" | "__getAlone" => {
                let index = Operand::Copy(param(self, 0));
                let p = current(self);
                if name.ends_with("Alone") {
                    let n = self.block_len(p);
                    self.check_index_against(n, index);
                } else if name.ends_with("get") {
                    self.check_index(p, index);
                }
                match self.elem_place(p, index, elem) {
                    Some(place) => self.take(at(place), elem),
                    None => Val::None,
                }
            }
            // `bytes.__appendString(s)` on a `List<u8>`: the string's bytes,
            // with one reservation and one copy (`StringBuilder`, 17.4).
            // `bytes.__appendStringPart(s, from, until)`: the bytes
            // `from..<until` of the string alone, which the caller checked
            // (`StringBuilder.append(s.slice(...))`, 17.4).
            "__appendString" | "__appendStringPart" => {
                let s = param(self, 0);
                let (from, until) = if name.ends_with("Part") {
                    (Operand::Copy(param(self, 1)), Operand::Copy(param(self, 2)))
                } else {
                    (self.int(0, MTy::I64), Operand::Copy(s.field(self.l.program.ptr_bytes, MTy::I64)))
                };
                self.push(Stmt::Call {
                    dest: None,
                    callee: Callee::Runtime(RuntimeFn::AppendText),
                    args: vec![slot, Operand::Addr(s), from, until],
                });
                Val::None
            }
            // `bytes.__takeText()`: the bytes as a string, and none left
            // (`StringBuilder.build`, 17.4).
            "__takeText" => {
                let out = self.temp(MTy::Agg(crate::STRING));
                self.push(Stmt::Call {
                    dest: None,
                    callee: Callee::Runtime(RuntimeFn::TakeText),
                    args: vec![Operand::Addr(out), slot],
                });
                // The runtime leaves null, which no read of a list expects.
                let empty = self.empty_list();
                self.assign(Place { base: Base::Deref(me), offset: 0, ty: MTy::Ptr }, Rvalue::Use(empty));
                at(out)
            }
            // `bytes.__appendDigits(n)`: the digits of `n`, with no string
            // made of them (`StringBuilder.append("$n")`, 17.4).
            "__appendDigits" => {
                self.push(Stmt::Call {
                    dest: None,
                    callee: Callee::Runtime(RuntimeFn::AppendInt),
                    args: vec![slot, Operand::Copy(param(self, 0))],
                });
                Val::None
            }
            // `bytes.__appendQuoted(s)`: a `"`, the bytes of `s` before the
            // first one a JSON string escapes, and a `"` when there is
            // none. `bytes.__appendInt(n)`: the digits of `n`. Both give
            // how many bytes they added.
            "__appendQuoted" | "__appendInt" => {
                let num = Num::Int { bits: 64, signed: false };
                let site = self.l.program.add_data(Vec::new());
                let (function, mut args, room) = if name.ends_with("Quoted") {
                    let s = param(self, 0);
                    let (sptr, slen) = self.str_parts(s);
                    let two = self.int(2, MTy::I64);
                    let room = self.compute(MTy::I64, Rvalue::Bin(BinOp::Add, num, slen, two, site));
                    (RuntimeFn::QuoteBytes, vec![sptr, slen], room)
                } else {
                    (RuntimeFn::IntBytes, vec![Operand::Copy(param(self, 0))], self.int(20, MTy::I64))
                };
                self.reserve_op(slot, lt, room);
                let p = current(self);
                let block = self.ptr_local(p);
                let len = Place { base: Base::Deref(block), offset: LIST_LEN, ty: MTy::I64 };
                let old = self.compute(MTy::I64, Rvalue::Use(Operand::Copy(len)));
                let list = Operand::Copy(Place::local(block, MTy::Ptr));
                let added = self.temp(MTy::I64);
                if let Some(dst) = self.elem_place(list, old, elem) {
                    args.insert(0, Operand::Addr(dst));
                    self.push(Stmt::Call { dest: Some(added), callee: Callee::Runtime(function), args });
                }
                self.assign(len, Rvalue::Bin(BinOp::Add, num, old, Operand::Copy(added), site));
                at(added)
            }
            "store" | "storePartial" => {
                // As the members of `Simd` (`simd_intrinsic`): a loop over
                // vectors that calls it moves each through memory.
                self.func.inline = crate::Inline::Always;
                let start = Operand::Copy(param(self, 0));
                let v = param(self, 1);
                let hir_param = self.body.params.iter().filter(|p| !self.body.local(**p).is_self).nth(1).copied();
                let vty = self.local_tys[hir_param.expect("a vector parameter").0 as usize];
                self.simd_store(name.ends_with("Partial"), slot, lt, (v, vty), &current, start);
                Val::None
            }
            "set" | "__setUnchecked" | "__setAlone" | "__setAloneUnchecked" => {
                let index = Operand::Copy(param(self, 0));
                let p = current(self);
                if name.ends_with("Alone") {
                    let n = self.block_len(p);
                    self.check_index_against(n, index);
                } else if name.ends_with(".set") {
                    self.check_index(p, index);
                }
                if !name.contains("Alone") {
                    self.reserve(slot, lt, 0);
                }
                let p = current(self);
                if let Some(place) = self.elem_place(p, index, elem) {
                    let value = at(param(self, 1));
                    self.replace(place, value, elem);
                }
                Val::None
            }
            // `xs.__masked(i)` and `xs.__setMasked(i, v)`: element
            // `i & (count - 1)`, which lies in the list whenever the list
            // is not empty, so only emptiness is tested (`Map`, 28.3).
            "__masked" | "__setMasked" => {
                let set = name.ends_with("__setMasked");
                let p = current(self);
                let len = self.list_len(p);
                let site = self.l.program.add_data(Vec::new());
                let num = Num::Int { bits: 64, signed: true };
                let zero = self.int(0, MTy::I64);
                let some = self.compute(MTy::I8, Rvalue::Bin(BinOp::Gt, num, len, zero, site));
                let (good, bad) = (self.new_block(), self.new_block());
                self.term_to(Terminator::Branch { cond: some, then: good, els: bad }, bad);
                let here = self.site_here();
                self.term_to(Terminator::Trap { kind: TrapKind::IndexOutOfRange, site: here }, good);
                let one = self.int(1, MTy::I64);
                let mask = self.compute(MTy::I64, Rvalue::Bin(BinOp::SubWrap, num, len, one, site));
                let i = Operand::Copy(param(self, 0));
                let index = self.compute(MTy::I64, Rvalue::Bin(BinOp::And, num, i, mask, site));
                if set {
                    self.reserve(slot, lt, 0);
                }
                let p = current(self);
                match self.elem_place(p, index, elem) {
                    Some(place) if set => {
                        let value = at(param(self, 1));
                        self.replace(place, value, elem);
                        Val::None
                    }
                    Some(place) => self.take(at(place), elem),
                    None => Val::None,
                }
            }
            // `xs.__leaveTo(&next)`, at the end of a loop's turn (`rooms`).
            "__leaveTo" => {
                let list = Place { base: Base::Deref(me), offset: 0, ty: MTy::Ptr };
                let next = Place { base: Base::Deref(params[0]), offset: 0, ty: MTy::Ptr };
                self.leave_room(list, next, lt);
                Val::None
            }
            // `table.__rehashFrom(old)`: the live slots of a smaller hash
            // table, each put where its probing starts or after (28.3).
            "__rehashFrom" => {
                self.reserve(slot, lt, 0);
                let p = current(self);
                let old = Operand::Copy(param(self, 0));
                self.push(Stmt::Call { dest: None, callee: Callee::Runtime(RuntimeFn::Rehash), args: vec![p, old] });
                Val::None
            }
            // `xs.__prefetch(i)`: the address of element `i`, unchecked,
            // since a prefetch reads nothing, handed to the hint.
            "__prefetch" => {
                let p = current(self);
                let index = Operand::Copy(param(self, 0));
                if let Some(emty) = self.l.mty(elem) {
                    let size = self.l.program.size_of(emty);
                    let at = self.compute(MTy::Ptr, Rvalue::Offset(p, index, size));
                    let elems = self.int(i64::from(LIST_ELEMS), MTy::Ptr);
                    let addr = self.compute(MTy::Ptr, Rvalue::Offset(at, elems, 1));
                    self.push(Stmt::Call {
                        dest: None,
                        callee: Callee::Runtime(RuntimeFn::Prefetch),
                        args: vec![addr],
                    });
                }
                Val::None
            }
            // `bytes.__crc32c(seed)` on a `List<u8>`: its CRC-32C
            // (Castagnoli), continuing from `seed`.
            "__crc32c" => {
                let p = current(self);
                let seed = Operand::Copy(param(self, 0));
                let out = self.temp(MTy::I64);
                self.push(Stmt::Call {
                    dest: Some(out),
                    callee: Callee::Runtime(RuntimeFn::Crc32c),
                    args: vec![p, seed],
                });
                Val::Op(Operand::Copy(out))
            }
            // `bytes.__readBytes(at, size)` on a `List<u8>` holding them: the
            // `size` bytes from `at` as an unsigned little-endian number,
            // big-endian when `size` is negative.
            "__readBytes" => {
                let p = current(self);
                let at_ = Operand::Copy(param(self, 0));
                let size = Operand::Copy(param(self, 1));
                let out = self.temp(MTy::I64);
                self.push(Stmt::Call {
                    dest: Some(out),
                    callee: Callee::Runtime(RuntimeFn::ReadBytes),
                    args: vec![p, at_, size],
                });
                Val::Op(Operand::Copy(out))
            }
            // `out.__appendBytes(src, from, until)` on two `List<u8>`: the
            // bytes `from..<until` of `src` added at the end of `out`, which
            // has room for them (`Bytes.slice`).
            "__appendBytes" => {
                self.reserve(slot, lt, 0);
                let p = current(self);
                let src = Operand::Copy(param(self, 0));
                let from = Operand::Copy(param(self, 1));
                let until = Operand::Copy(param(self, 2));
                self.push(Stmt::Call {
                    dest: None,
                    callee: Callee::Runtime(RuntimeFn::AppendBytes),
                    args: vec![p, src, from, until],
                });
                Val::None
            }
            // `bytes.__addBytes(v, size)` on a `List<u8>` with room: the low
            // `size` bytes of `v` added at the end (`ByteBuffer.addI64`).
            "__addBytes" => {
                self.reserve(slot, lt, 0);
                let p = current(self);
                let v = Operand::Copy(param(self, 0));
                let size = Operand::Copy(param(self, 1));
                self.push(Stmt::Call {
                    dest: None,
                    callee: Callee::Runtime(RuntimeFn::AddBytes),
                    args: vec![p, v, size],
                });
                Val::None
            }
            // `out.__appendWords(src, at, count)` on a `List<Int>` with room:
            // `count` little-endian 8-byte integers of the bytes `src` from
            // `at` added at the end (`Bytes.readI64s`).
            "__appendWords" => {
                self.reserve(slot, lt, 0);
                let p = current(self);
                let src = Operand::Copy(param(self, 0));
                let at_ = Operand::Copy(param(self, 1));
                let count = Operand::Copy(param(self, 2));
                self.push(Stmt::Call {
                    dest: None,
                    callee: Callee::Runtime(RuntimeFn::AppendWords),
                    args: vec![p, src, at_, count],
                });
                Val::None
            }
            // `bytes.__compareBytes(other)` on two `List<u8>`: -1, 0 or 1 as
            // the first comes before, with or after the second, byte by byte.
            "__compareBytes" => {
                let p = current(self);
                let other = Operand::Copy(param(self, 0));
                let out = self.temp(MTy::I64);
                self.push(Stmt::Call {
                    dest: Some(out),
                    callee: Callee::Runtime(RuntimeFn::CompareBytes),
                    args: vec![p, other],
                });
                Val::Op(Operand::Copy(out))
            }
            // `strings.__joinStrings(separator)`: a new string of them all.
            "__joinStrings" => {
                let p = current(self);
                let separator = param(self, 0);
                let out = self.temp(self.func.ret.unwrap());
                self.push(Stmt::Call {
                    dest: None,
                    callee: Callee::Runtime(RuntimeFn::StrJoin),
                    args: vec![Operand::Addr(out), p, Operand::Addr(separator)],
                });
                at(out)
            }
            // `strings.__sortStrings()`: the strings change places in the
            // list's own block, so no count changes (10.4).
            "__sortStrings" => {
                self.reserve(slot, lt, 0);
                let p = current(self);
                self.push(Stmt::Call { dest: None, callee: Callee::Runtime(RuntimeFn::SortStrs), args: vec![p] });
                Val::None
            }
            // `order.__orderByStrings(keys)`: `order`, as long as `keys`,
            // becomes the places of the keys in sorted order (10.4).
            "__orderByStrings" => {
                self.reserve(slot, lt, 0);
                let p = current(self);
                let keys = Operand::Copy(param(self, 0));
                self.push(Stmt::Call {
                    dest: None,
                    callee: Callee::Runtime(RuntimeFn::OrderStrs),
                    args: vec![p, keys],
                });
                Val::None
            }
            // `pieces.__splitInto(text, separator)`: the pieces of `text`
            // added to a list as far as it has room for them, each made
            // once and owned by the list from the start; how many there
            // are (17.4).
            "__splitInto" => {
                self.reserve(slot, lt, 0);
                let p = current(self);
                let (text, separator) = (param(self, 0), param(self, 1));
                let out = self.temp(MTy::I64);
                self.push(Stmt::Call {
                    dest: Some(out),
                    callee: Callee::Runtime(RuntimeFn::SplitInto),
                    args: vec![p, Operand::Addr(text), Operand::Addr(separator)],
                });
                Val::Op(Operand::Copy(out))
            }
            // `pairs.__setSecond(i, v)`: the second component of a pair
            // replaced where it is; the first is neither read nor counted.
            "__setSecond" => {
                let index = Operand::Copy(param(self, 0));
                let p = current(self);
                self.check_index(p, index);
                self.reserve(slot, lt, 0);
                let p = current(self);
                let second = self.l.field_ty(elem, 1);
                if let Some(place) = self.elem_place(p, index, elem)
                    && let Some((offset, mty)) = self.l.field(elem, 1)
                {
                    let place = Place { base: place.base, offset: place.offset + offset, ty: mty };
                    let value = at(param(self, 1));
                    self.replace(place, value, second);
                }
                Val::None
            }
            // `xs.__exchange(i, j)`: two elements that exist exchanged, each
            // with its references.
            "__exchange" => {
                self.reserve(slot, lt, 0);
                let p = current(self);
                let (i, j) = (Operand::Copy(param(self, 0)), Operand::Copy(param(self, 1)));
                if let (Some(a), Some(b)) = (self.elem_place(p, i, elem), self.elem_place(p, j, elem)) {
                    let t = self.temp(a.ty);
                    self.store(t, at(a));
                    self.store(a, at(b));
                    self.store(b, at(t));
                }
                Val::None
            }
            // `pairs.__takeSecond(i)`: the second component moved out, with
            // its reference.
            "__takeSecond" => {
                let index = Operand::Copy(param(self, 0));
                let p = current(self);
                self.check_index(p, index);
                self.reserve(slot, lt, 0);
                let p = current(self);
                match (self.elem_place(p, index, elem), self.l.field(elem, 1)) {
                    (Some(place), Some((offset, mty))) => {
                        let place = Place { base: place.base, offset: place.offset + offset, ty: mty };
                        let t = self.temp(mty);
                        self.store(t, at(place));
                        self.zero(place);
                        at(t)
                    }
                    _ => Val::None,
                }
            }
            "appendCopies" => {
                // `n` copies of an element that holds no reference: one
                // reservation, then plain stores. Callers reach it only for
                // such elements (`__addCopies` tests the type first), but
                // every instance is lowered, the dead ones too.
                let element = Operand::Copy(param(self, 0));
                let n = Operand::Copy(param(self, 1));
                let site = self.l.program.add_data(Vec::new());
                let num = Num::Int { bits: 64, signed: true };
                let zero = self.int(0, MTy::I64);
                let positive = self.compute(MTy::I8, Rvalue::Bin(BinOp::Gt, num, n, zero, site));
                let (go, done) = (self.new_block(), self.new_block());
                self.term_to(Terminator::Branch { cond: positive, then: go, els: done }, go);
                self.reserve_op(slot, lt, n);
                let p = current(self);
                let block = self.ptr_local(p);
                let len = Place { base: Base::Deref(block), offset: LIST_LEN, ty: MTy::I64 };
                let start = self.compute(MTy::I64, Rvalue::Use(Operand::Copy(len)));
                let end = self.compute(MTy::I64, Rvalue::Bin(BinOp::Add, num, start, n, site));
                let i = self.temp(MTy::I64);
                self.assign(i, Rvalue::Use(start));
                let (head, body) = (self.new_block(), self.new_block());
                self.term_to(Terminator::Goto(head), head);
                let more = self.compute(MTy::I8, Rvalue::Bin(BinOp::Lt, num, Operand::Copy(i), end, site));
                let exit = self.new_block();
                self.term_to(Terminator::Branch { cond: more, then: body, els: exit }, body);
                if let Some(place) =
                    self.elem_place(Operand::Copy(Place::local(block, MTy::Ptr)), Operand::Copy(i), elem)
                {
                    self.assign(place, Rvalue::Use(element));
                }
                let one = self.int(1, MTy::I64);
                self.assign(i, Rvalue::Bin(BinOp::Add, num, Operand::Copy(i), one, site));
                self.term_to(Terminator::Goto(head), exit);
                self.assign(len, Rvalue::Use(end));
                self.term_to(Terminator::Goto(done), done);
                Val::None
            }
            "copyRunRaw" => {
                // `n` elements of a number type copied from another list
                // over this one's from `at`, all in range (`__setRun`):
                // the list made unique, then one copy of memory.
                let at = Operand::Copy(param(self, 0));
                let from = Operand::Copy(param(self, 1));
                let start = Operand::Copy(param(self, 2));
                let n = Operand::Copy(param(self, 3));
                let site = self.l.program.add_data(Vec::new());
                let num = Num::Int { bits: 64, signed: true };
                let zero = self.int(0, MTy::I64);
                let positive = self.compute(MTy::I8, Rvalue::Bin(BinOp::Gt, num, n, zero, site));
                let (go, done) = (self.new_block(), self.new_block());
                self.term_to(Terminator::Branch { cond: positive, then: go, els: done }, go);
                self.reserve(slot, lt, 0);
                let p = current(self);
                if let (Some(dst), Some(src)) = (self.elem_place(p, at, elem), self.elem_place(from, start, elem)) {
                    let size = self.int(self.l.program.size_of(dst.ty) as i64, MTy::I64);
                    let bytes = self.compute(MTy::I64, Rvalue::Bin(BinOp::Mul, num, n, size, site));
                    self.push(Stmt::Call {
                        dest: None,
                        callee: Callee::Runtime(RuntimeFn::CopyBytes),
                        args: vec![Operand::Addr(dst), Operand::Addr(src), bytes],
                    });
                }
                self.term_to(Terminator::Goto(done), done);
                Val::None
            }
            "turnRaw" => {
                // The elements from `from` turned round by one, as bytes:
                // the list made unique, then one move of memory.
                let from = Operand::Copy(param(self, 0));
                let up = Operand::Copy(param(self, 1));
                let site = self.l.program.add_data(Vec::new());
                let num = Num::Int { bits: 64, signed: true };
                self.reserve(slot, lt, 0);
                let p = current(self);
                let n = self.list_len(p);
                if let Some(at) = self.elem_place(p, from, elem) {
                    let size = self.l.program.size_of(at.ty) as i64;
                    let bytes = self.int(size, MTy::I64);
                    let count = self.compute(MTy::I64, Rvalue::Bin(BinOp::Sub, num, n, from, site));
                    let count = self.compute(MTy::I64, Rvalue::Bin(BinOp::Mul, num, count, bytes, site));
                    let by = self.temp(MTy::I64);
                    let down = self.int(-size, MTy::I64);
                    self.assign(by, Rvalue::Use(down));
                    let (yes, join) = (self.new_block(), self.new_block());
                    self.term_to(Terminator::Branch { cond: up, then: yes, els: join }, yes);
                    self.assign(by, Rvalue::Use(bytes));
                    self.term_to(Terminator::Goto(join), join);
                    self.push(Stmt::Call {
                        dest: None,
                        callee: Callee::Runtime(RuntimeFn::TurnBytes),
                        args: vec![Operand::Addr(at), count, Operand::Copy(by)],
                    });
                }
                Val::None
            }
            "appendUnset" => {
                // `n` elements of a number type, not written: one
                // reservation, then the length moves.
                let n = Operand::Copy(param(self, 0));
                let site = self.l.program.add_data(Vec::new());
                let num = Num::Int { bits: 64, signed: true };
                let zero = self.int(0, MTy::I64);
                let positive = self.compute(MTy::I8, Rvalue::Bin(BinOp::Gt, num, n, zero, site));
                let (go, done) = (self.new_block(), self.new_block());
                self.term_to(Terminator::Branch { cond: positive, then: go, els: done }, go);
                self.reserve_op(slot, lt, n);
                let p = current(self);
                let block = self.ptr_local(p);
                let len = Place { base: Base::Deref(block), offset: LIST_LEN, ty: MTy::I64 };
                let start = self.compute(MTy::I64, Rvalue::Use(Operand::Copy(len)));
                let end = self.compute(MTy::I64, Rvalue::Bin(BinOp::Add, num, start, n, site));
                self.assign(len, Rvalue::Use(end));
                self.term_to(Terminator::Goto(done), done);
                Val::None
            }
            "reserveExtra" => {
                let extra = Operand::Copy(param(self, 0));
                self.reserve_op(slot, lt, extra);
                Val::None
            }
            "add" | "__addAlone" => {
                if name.ends_with("Alone") && self.l.program.ptr_bytes == 8 {
                    self.grow_alone(slot, lt, current(self));
                } else {
                    self.reserve(slot, lt, 1);
                }
                let p = current(self);
                let block = self.ptr_local(p);
                self.func.list_blocks.insert(block);
                let len = Place { base: Base::Deref(block), offset: LIST_LEN, ty: MTy::I64 };
                let n = self.compute(MTy::I64, Rvalue::Use(Operand::Copy(len)));
                if let Some(place) = self.elem_place(Operand::Copy(Place::local(block, MTy::Ptr)), n, elem) {
                    let value = self.take(at(param(self, 0)), elem);
                    self.store(place, value);
                }
                self.bump_len(len, n, 1);
                Val::None
            }
            "removeLast" | "__removeLastAlone" => {
                let rt = self.ret_ty;
                let out = self.temp(self.func.ret.unwrap());
                let p = current(self);
                let own = name.ends_with("Alone");
                let n = if own { self.block_len(p) } else { self.list_len(p) };
                let site = self.l.program.add_data(Vec::new());
                let num = Num::Int { bits: 64, signed: false };
                let zero = self.int(0, MTy::I64);
                let empty = self.compute(MTy::I8, Rvalue::Bin(BinOp::Eq, num, n, zero, site));
                let (none, some, join) = (self.new_block(), self.new_block(), self.new_block());
                self.term_to(Terminator::Branch { cond: empty, then: none, els: some }, none);
                let null = self.null_of(rt);
                self.store(out, null);
                self.term_to(Terminator::Goto(join), some);
                if !own {
                    self.reserve(slot, lt, 0);
                }
                let p = current(self);
                let block = self.ptr_local(p);
                self.func.list_blocks.insert(block);
                let len = Place { base: Base::Deref(block), offset: LIST_LEN, ty: MTy::I64 };
                let one = self.int(1, MTy::I64);
                let last = self.compute(MTy::I64, Rvalue::Bin(BinOp::Sub, num, n, one, site));
                // The element moves out of the list, with its reference.
                let moved = match self.elem_place(Operand::Copy(Place::local(block, MTy::Ptr)), last, elem) {
                    Some(place) => {
                        let t = self.temp(place.ty);
                        self.store(t, at(place));
                        // The slot gives its reference up: emptied, it
                        // says so in the MIR (the verifier checks moves).
                        if self.l.retain_elems_fn(lt).is_some() {
                            self.zero(place);
                        }
                        self.own(at(t), elem)
                    }
                    None => Val::None,
                };
                let wrapped = self.wrap(moved, rt);
                let wrapped = self.take(wrapped, rt);
                self.store(out, wrapped);
                self.assign(len, Rvalue::Use(last));
                self.term_to(Terminator::Goto(join), join);
                at(out)
            }
            "__clearAlone" if self.l.program.ptr_bytes == 8 => {
                // The block of an empty list may be the constant one.
                let p = current(self);
                let n = self.block_len(p);
                let site = self.l.program.add_data(Vec::new());
                let zero = self.int(0, MTy::I64);
                let num = Num::Int { bits: 64, signed: true };
                let some = self.compute(MTy::I8, Rvalue::Bin(BinOp::Gt, num, n, zero, site));
                let (go, done) = (self.new_block(), self.new_block());
                self.term_to(Terminator::Branch { cond: some, then: go, els: done }, go);
                let p = current(self);
                let block = self.ptr_local(p);
                self.func.list_blocks.insert(block);
                let zero = self.int(0, MTy::I64);
                self.assign(Place { base: Base::Deref(block), offset: LIST_LEN, ty: MTy::I64 }, Rvalue::Use(zero));
                self.term_to(Terminator::Goto(done), done);
                Val::None
            }
            "clear" | "__clearAlone" => {
                let p = current(self);
                // A list of plain values held by nothing else keeps its
                // buffer: a queue emptied and filled again (a channel's)
                // then allocates nothing.
                if self.l.program.ptr_bytes == 8 && self.l.retain_elems_fn(lt).is_none() {
                    let site = self.l.program.add_data(Vec::new());
                    let u64n = Num::Int { bits: 64, signed: false };
                    let lp = self.ptr_local(p);
                    let (keep, drop, join) = (self.new_block(), self.new_block(), self.new_block());
                    let count = Operand::Copy(Place { base: Base::Deref(lp), offset: 0, ty: MTy::I64 });
                    let mask = self.int(LIST_UNIQUE_MASK as i64, MTy::I64);
                    let masked = self.compute(MTy::I64, Rvalue::Bin(BinOp::And, u64n, count, mask, site));
                    let one = self.int(1, MTy::I64);
                    let alone = self.compute(MTy::I8, Rvalue::Bin(BinOp::Eq, u64n, masked, one, site));
                    self.term_to(Terminator::Branch { cond: alone, then: keep, els: drop }, keep);
                    let zero = self.int(0, MTy::I64);
                    self.assign(Place { base: Base::Deref(lp), offset: LIST_LEN, ty: MTy::I64 }, Rvalue::Use(zero));
                    self.term_to(Terminator::Goto(join), drop);
                    self.release(Val::Op(Operand::Copy(Place::local(lp, MTy::Ptr))), lt);
                    let empty = self.empty_list();
                    self.assign(Place { base: Base::Deref(me), offset: 0, ty: MTy::Ptr }, Rvalue::Use(empty));
                    self.term_to(Terminator::Goto(join), join);
                } else {
                    // Emptied first: a `close()` that an element runs may
                    // give the variable another list.
                    let old = self.ptr_local(p);
                    let empty = self.empty_list();
                    self.assign(Place { base: Base::Deref(me), offset: 0, ty: MTy::Ptr }, Rvalue::Use(empty));
                    self.release(Val::Op(Operand::Copy(Place::local(old, MTy::Ptr))), lt);
                }
                Val::None
            }
            other => panic!("no intrinsic `{other}` on `List`"),
        };
        if let Some(r) = self.func.ret_local {
            let t = self.func.ret.unwrap();
            self.store(Place::local(r, t), result);
        }
        self.term(Terminator::Return);
    }

    // ------------------------------------------------------------ helpers

    /// The length of the list `p`. A list is never null where one is read
    /// ([`Self::empty_list`]), but on a target whose addresses have 32
    /// bits, where null is the empty list.
    pub(super) fn list_len(&mut self, p: Operand) -> Operand {
        let out = self.temp(MTy::I64);
        let wide = self.l.program.ptr_bytes == 8;
        if !wide {
            let zero = self.int(0, MTy::I64);
            self.assign(out, Rvalue::Use(zero));
        }
        let block = self.ptr_local(p);
        self.func.list_blocks.insert(block);
        let len = Place { base: Base::Deref(block), offset: LIST_LEN, ty: MTy::I64 };
        if wide {
            self.assign(out, Rvalue::Use(Operand::Copy(len)));
            return Operand::Copy(out);
        }
        let site = self.l.program.add_data(Vec::new());
        let null = self.int(0, MTy::Ptr);
        let num = self.l.ptr_num();
        let set = self
            .compute(MTy::I8, Rvalue::Bin(BinOp::Ne, num, Operand::Copy(Place::local(block, MTy::Ptr)), null, site));
        let (yes, join) = (self.new_block(), self.new_block());
        self.term_to(Terminator::Branch { cond: set, then: yes, els: join }, yes);
        self.assign(out, Rvalue::Use(Operand::Copy(len)));
        self.term_to(Terminator::Goto(join), join);
        Operand::Copy(out)
    }

    /// The length of a list whose block is never null: one that `alone.rs`
    /// found, made for its field from a literal or by adding to one.
    fn block_len(&mut self, p: Operand) -> Operand {
        if self.l.program.ptr_bytes != 8 {
            return self.list_len(p);
        }
        let block = self.ptr_local(p);
        self.func.list_blocks.insert(block);
        let len = Place { base: Base::Deref(block), offset: LIST_LEN, ty: MTy::I64 };
        self.compute(MTy::I64, Rvalue::Use(Operand::Copy(len)))
    }

    /// Room for one more element in the list at `slot`, whose block `p` is
    /// its alone and never null.
    fn grow_alone(&mut self, slot: Operand, lt: Ty, p: Operand) {
        let n = self.block_len(p);
        let block = self.ptr_local(p);
        let room = Place { base: Base::Deref(block), offset: LIST_CAP, ty: MTy::I64 };
        let room = self.compute(MTy::I64, Rvalue::Use(Operand::Copy(room)));
        let site = self.l.program.add_data(Vec::new());
        let full = self.compute(MTy::I8, Rvalue::Bin(BinOp::Eq, Num::Int { bits: 64, signed: false }, n, room, site));
        let (more, done) = (self.new_block(), self.new_block());
        self.term_to(Terminator::Branch { cond: full, then: more, els: done }, more);
        self.reserve(slot, lt, 1);
        self.term_to(Terminator::Goto(done), done);
    }

    /// Fail unless `0 <= index < count`.
    pub(super) fn check_index(&mut self, p: Operand, index: Operand) {
        let n = self.list_len(p);
        self.check_index_against(n, index);
    }

    /// Fail unless `0 <= index < count` of the list `p`, which `r` is, for
    /// the index that `idx` gives.
    pub(super) fn check_index_of(&mut self, r: ExprId, idx: ExprId, p: Operand, index: Operand) {
        match self.level_count(r, &[idx]) {
            Some(n) => self.check_index_against(n, index),
            None => self.check_index(p, index),
        }
    }

    /// The field whose list always has the length of the list that the
    /// field `r` reads (`level.rs`), when it is another one.
    fn level_field(&mut self, r: ExprId) -> Option<(ExprId, usize)> {
        let hir = self.l.hir;
        let ExprKind::Field { base, index } = self.body.expr(r).kind else { return None };
        let (adt, _) = hir.adt_of(self.body.expr(base).ty)?;
        if self.l.shared_lists || self.l.session.is_some() || crate::patched_build() || !self.row_holder(base) {
            return None;
        }
        let first = *self.l.alone.get_or_insert_with(|| super::alone::find(hir)).level.get(&(adt, index))?;
        (first != index).then_some((base, first))
    }

    /// The count of the list that `r` reads, taken from the first of those
    /// that always have its length, so that the checks of one index in
    /// several of them are one. `quiet`: what was evaluated since the list
    /// was read, which must change nothing.
    fn level_count(&mut self, r: ExprId, quiet: &[ExprId]) -> Option<Operand> {
        let (base, first) = self.level_field(r)?;
        if quiet.iter().any(|e| self.may_write(*e)) {
            return None;
        }
        let p = self.field_place(base, first, true, None)?;
        Some(self.list_len(Operand::Copy(p)))
    }

    /// Notes the two elements of `at = if c then left[at] else right[at]`, a
    /// step down a tree. Each keeps a check of its own, against its own list:
    /// with one check for both, the optimizer makes one load of the two,
    /// from a list that `c` chooses, and the processor no longer goes on
    /// down the side it expects while it computes `c`.
    pub(super) fn note_steps(&mut self, target: ExprId, value: ExprId) {
        let ExprKind::Local(at) = self.body.expr(target).kind else { return };
        let ExprKind::If { then, els: Some(els), .. } = self.body.expr(value).kind else { return };
        for mut arm in [then, els] {
            while let ExprKind::Block { ref stmts, tail: Some(t) } = self.body.expr(arm).kind
                && stmts.is_empty()
            {
                arm = t;
            }
            if let Some((_, idx)) = self.list_get(arm)
                && matches!(self.body.expr(idx).kind, ExprKind::Local(l) if l == at)
            {
                self.walk_steps.insert(arm);
            }
        }
    }

    /// `xs[i]` with `xs` of [`Self::level_field`] and elements that hold no
    /// references.
    pub(super) fn level_get(&mut self, e: ExprId) -> Option<Val> {
        let (r, idx) = self.list_get(e)?;
        let elem = self.l.list_elem(self.ty(r))?;
        if self.proved(e) || self.l.managed(elem) || self.l.mty(elem).is_none() || self.may_write(idx) {
            return None;
        }
        if self.walk_steps.contains(&e) {
            return None;
        }
        self.level_field(r)?;
        let index = self.expr(idx);
        let index = self.op(index, MTy::I64);
        let n = self.level_count(r, &[])?;
        self.check_index_once(n, index);
        let list = self.read_place(r)?;
        let place = self.elem_place(Operand::Copy(list), index, elem)?;
        let t = self.temp(place.ty);
        self.store(t, at(place));
        Some(at(t))
    }

    /// `xs[i] = v` with `xs` a field whose list nothing else has: written
    /// where the field is read, so that the backend sees which memory each
    /// access is to. The index and the value change nothing.
    pub(super) fn alone_set(&mut self, e: ExprId) -> Option<Val> {
        let (r, args) = self.map_call(e, "List.set")?;
        let (idx, value) = (args.iter().find(|a| a.0 == 0)?.1, args.iter().find(|a| a.0 == 1)?.1);
        let elem = self.l.list_elem(self.ty(r))?;
        if self.proved(e) || self.l.managed(elem) || self.l.mty(elem).is_none() {
            return None;
        }
        let ExprKind::Field { base, .. } = self.body.expr(r).kind else { return None };
        if !self.row_holder(base) || !self.field_alone(r) || self.may_write(idx) || self.may_write(value) {
            return None;
        }
        let index = self.expr(idx);
        let index = self.op(index, MTy::I64);
        let value = self.expr(value);
        let n = self.level_count(r, &[]);
        let list = self.place(r)?;
        let list = Operand::Copy(Place::local(self.ptr_local(Operand::Copy(list)), MTy::Ptr));
        let n = n.unwrap_or_else(|| self.block_len(list));
        self.check_index_once(n, index);
        let place = self.elem_place(list, index, elem)?;
        self.store(place, value);
        Some(Val::None)
    }

    /// What `m.update(key) { old -> value }` calls in place of `func`:
    /// `Map.__updateAlone` when `value` only computes with numbers, so that
    /// nothing can change the map between the search for the key and the
    /// store.
    pub(super) fn update_alone(&self, func: hir::FuncId, args: &[(usize, ExprId)]) -> hir::FuncId {
        let hir = self.l.hir;
        let def = hir.func(func);
        if def.name != "Map.update" || def.span.file != hir.prelude_file || args.len() != 2 {
            return func;
        }
        let ExprKind::Lambda { body, .. } = self.body.expr(args[1].1).kind else { return func };
        if !self.only_numbers(body) {
            return func;
        }
        let alone = |f: &hir::FuncDef| f.name == "Map.__updateAlone" && f.span.file == hir.prelude_file;
        hir.funcs.iter().position(alone).map_or(func, |at| hir::FuncId(at as u32))
    }

    /// Whether `e` is made of literals, variables and operators on numbers.
    fn only_numbers(&self, e: ExprId) -> bool {
        let ty = self.ty(e);
        match self.body.expr(e).kind {
            ExprKind::Local(_) => self.l.tys.inner(ty).unwrap_or(ty).is_numeric(),
            ExprKind::Lit(_) => ty.is_numeric(),
            ExprKind::Unary(_, a) => ty.is_numeric() && self.only_numbers(a),
            ExprKind::Binary(_, a, b) | ExprKind::Elvis { value: a, default: b } => {
                ty.is_numeric() && self.only_numbers(a) && self.only_numbers(b)
            }
            _ => false,
        }
    }

    /// What a proved `xs[i]` or `xs[i] = v` calls in place of `func`:
    /// `List.getUnchecked` or `List.__setUnchecked`; and `Simd.loadUnchecked`
    /// for a proved `Simd.load(xs, i)`.
    pub(super) fn without_check(&mut self, func: hir::FuncId) -> hir::FuncId {
        let hir = self.l.hir;
        let place = match hir.func(func).name.as_str() {
            "List.get" => 0,
            "List.set" => 1,
            "Simd.load" => 2,
            _ => return func,
        };
        let found = self.l.unchecked.get_or_insert_with(|| {
            ["List.getUnchecked", "List.__setUnchecked", "Simd.loadUnchecked"].map(|name| {
                let at = hir.funcs.iter().position(|f| f.name == name).expect("a member of the prelude");
                hir::FuncId(at as u32)
            })
        });
        found[place]
    }

    /// What `xs[i]`, `xs[i] = v` and `xs.count` call in place of `func` where
    /// nothing but the field `xs` refers to its list: `List.__getAlone` and
    /// the like.
    pub(super) fn list_alone(&mut self, func: hir::FuncId, receiver: Option<ExprId>) -> hir::FuncId {
        let hir = self.l.hir;
        let FuncKind::Method { adt: list, .. } = hir.func(func).kind else { return func };
        let of = match receiver.map(|r| &self.body.expr(r).kind) {
            Some(ExprKind::Field { base, index }) => match hir.adt_of(self.body.expr(*base).ty) {
                Some((adt, _)) => Ok((adt, *index)),
                None => return func,
            },
            Some(ExprKind::Local(l)) => Err(*l),
            _ => return func,
        };
        if Some(list) != hir.list || self.l.shared_lists || self.l.session.is_some() || crate::patched_build() {
            return func;
        }
        let Some(&form) = self.l.alone_forms.get_or_insert_with(|| super::alone::forms(hir)).get(&func) else {
            return func;
        };
        let own = match of {
            Ok(field) => self.l.alone.get_or_insert_with(|| super::alone::find(hir)).fields.contains(&field),
            Err(l) if self.body.local(l).inout => {
                let found = self.l.alone.get_or_insert_with(|| super::alone::find(hir));
                found.params.contains(&(self.owner, l))
            }
            Err(l) => {
                if let Some(known) = self.own_lists.get(&l) {
                    *known
                } else {
                    let finder = self.l.own_lists.get_or_insert_with(|| super::alone::Alone::new(hir));
                    let own = finder.local(self.body, l);
                    self.own_lists.insert(l, own);
                    own
                }
            }
        };
        // One element read may hold what changes the list.
        let elem = own.then(|| receiver.and_then(|r| self.l.list_elem(self.ty(r)))).flatten();
        if elem.is_some_and(|e| !self.l.managed(e)) { form } else { func }
    }

    /// Where the operation `e` fails, written at `at`; nowhere when it is
    /// proved not to.
    pub(super) fn site_of(&mut self, e: ExprId, at: ExprId) -> crate::Site {
        if self.proved(e) { crate::PROVED } else { self.site(at) }
    }

    /// Whether the operation `e` is proved not to fail (32.10).
    pub(super) fn proved(&self, e: ExprId) -> bool {
        !self.doubted && self.body.proved.binary_search_by_key(&e.0, |p| p.0).is_ok()
    }

    /// Fail unless `0 <= index < n`.
    pub(super) fn check_index_against(&mut self, n: Operand, index: Operand) {
        // Two signed comparisons rather than one unsigned: a loop's own
        // `i < n` then decides the second, and the first follows from
        // how `i` started and moves, which loop analyses prove.
        let site = self.l.program.add_data(Vec::new());
        // An index that is a parameter of the function does not move: no
        // loop here says anything of it, and one unsigned comparison
        // decides both (a negative index is above every count).
        if let Operand::Copy(Place { base: Base::Local(i), offset: 0, .. }) = &index
            && self.func.params.contains(i)
        {
            return self.check_index_once(n, index);
        }
        let num = Num::Int { bits: 64, signed: true };
        let (low, good, bad) = (self.new_block(), self.new_block(), self.new_block());
        let positive = self.compute(MTy::I8, Rvalue::Bin(BinOp::Ge, num, index, self.int(0, MTy::I64), site));
        self.term_to(Terminator::Branch { cond: positive, then: low, els: bad }, low);
        let ok = self.compute(MTy::I8, Rvalue::Bin(BinOp::Lt, num, index, n, site));
        self.term_to(Terminator::Branch { cond: ok, then: good, els: bad }, bad);
        let site = self.site_here();
        self.term_to(Terminator::Trap { kind: TrapKind::IndexOutOfRange, site }, good);
    }

    /// [`Self::check_index_against`] in one unsigned comparison.
    fn check_index_once(&mut self, n: Operand, index: Operand) {
        let site = self.l.program.add_data(Vec::new());
        let num = Num::Int { bits: 64, signed: false };
        let (good, bad) = (self.new_block(), self.new_block());
        let ok = self.compute(MTy::I8, Rvalue::Bin(BinOp::Lt, num, index, n, site));
        self.term_to(Terminator::Branch { cond: ok, then: good, els: bad }, bad);
        let site = self.site_here();
        self.term_to(Terminator::Trap { kind: TrapKind::IndexOutOfRange, site }, good);
    }

    /// The site of the code being lowered, for a failure.
    pub(super) fn site_here(&mut self) -> crate::Site {
        let loc = self.loc;
        let text = format!("{}:{}", self.l.program.files[loc.file as usize].display, loc.line);
        self.l.program.add_data(text.into_bytes())
    }

    /// Where element `index` of the list block `p` is; `None` when the
    /// elements take no space.
    /// Say of `place`, an element of the list `list` evaluates to, that
    /// what is read through it lies in the range of the list's elements,
    /// when the list is a local with one (`range`).
    pub(super) fn state_elem_range(&mut self, list: ExprId, place: Place) {
        let hir::ExprKind::Local(xs) = self.body.expr(list).kind else { return };
        if self.elem_ranges.is_none() {
            self.elem_ranges = Some(super::range::elem_ranges(self.l.hir, self.body));
        }
        if let Some(&r) = self.elem_ranges.as_ref().and_then(|m| m.get(&xs))
            && let Place { base: Base::Deref(l), ty: MTy::I64, .. } = place
        {
            self.func.elem_ranges.insert(l, r);
        }
    }

    pub(super) fn elem_place(&mut self, p: Operand, index: Operand, elem: Ty) -> Option<Place> {
        let emty = self.l.mty(elem)?;
        let size = self.l.program.size_of(emty);
        let addr = self.compute(MTy::Ptr, Rvalue::Offset(p, index, size));
        let l = self.ptr_local(addr);
        self.func.list_elems.insert(l);
        Some(Place { base: Base::Deref(l), offset: LIST_ELEMS, ty: emty })
    }

    /// Make the list at the address `slot` unique, with room for `extra`
    /// more elements.
    pub(super) fn reserve(&mut self, slot: Operand, lt: Ty, extra: i64) {
        let extra = self.int(extra, MTy::Ptr);
        self.reserve_op(slot, lt, extra);
    }

    /// Make the list at `slot` its block's only user, with room for
    /// `extra` more elements (an operand, not below 0).
    pub(super) fn reserve_op(&mut self, slot: Operand, lt: Ty, extra: Operand) {
        let elem = self.l.list_elem(lt).unwrap();
        let size = self.l.mty(elem).map_or(0, |m| self.l.program.size_of(m));
        let addr_of = |f: &mut Self, id: Option<crate::FuncId>| match id {
            Some(id) => Operand::Const(Const::FuncAddr(id)),
            None => f.int(0, MTy::Ptr),
        };
        let retain = self.l.retain_elems_fn(lt);
        let retain = addr_of(self, retain);
        let info = match self.l.type_info(lt) {
            Some(i) => Operand::Const(Const::TypeInfo(i)),
            None => self.int(0, MTy::Ptr),
        };
        // The top bit of the size: the list may go to other threads.
        let top = 1i64.wrapping_shl(self.l.program.ptr_bytes * 8 - 1);
        let size = if self.l.hir.shareable_with(&mut self.l.tys, lt) { i64::from(size) | top } else { i64::from(size) };
        let args = vec![slot, self.int(size, MTy::Ptr), extra, retain, info];
        self.push(Stmt::Call { dest: None, callee: Callee::Runtime(RuntimeFn::ListReserve), args });
    }

    pub(super) fn bump_len(&mut self, len: Place, n: Operand, by: i64) {
        let site = self.l.program.add_data(Vec::new());
        let k = self.int(by, MTy::I64);
        self.assign(len, Rvalue::Bin(BinOp::Add, Num::Int { bits: 64, signed: false }, n, k, site));
    }

    /// A pointer in a local of its own, to address through.
    pub(super) fn ptr_local(&mut self, p: Operand) -> LocalId {
        // Only a temporary that is itself a pointer: offset 0 of an
        // aggregate temporary, such as a value's first field, is not one.
        if let Operand::Copy(Place { base: Base::Local(l), offset: 0, ty: MTy::Ptr }) = p
            && self.func.locals[l.0 as usize] == MTy::Ptr
            && self.is_temp(Place::local(l, MTy::Ptr))
        {
            return l;
        }
        let t = self.temp(MTy::Ptr);
        self.assign(t, Rvalue::Use(p));
        self.local_of(t)
    }

    pub(super) fn local_of(&self, p: Place) -> LocalId {
        match p.base {
            Base::Local(l) => l,
            Base::Deref(_) => panic!("{p} is not a local"),
        }
    }
}
