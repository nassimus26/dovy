// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Loops that only add numbers to lists (chapter 27.4).
//!
//! `for i in 0..<n { parents.add(i) }`, and the same loop over a list, make
//! room once for all they add. The loop then writes the elements side by
//! side and the length when it is done, so it has no check, and it runs on
//! vectors. What is added cannot fail: numbers written in the program,
//! variables, fields, computations with floating-point numbers, and those
//! with `Int` that the values of the function's variables keep in range
//! (`range.rs`).

use dovy_hir as hir;
use dovy_hir::{ExprId, ExprKind, Stmt as HStmt, Ty};

use super::rc::at;
use super::{FnLower, is_intrinsic};
use crate::{Base, BinOp, LIST_LEN, LocalId, MTy, Num, Operand, Place, Rvalue, Terminator};

/// Above this many elements there is no memory for them: room for as many
/// is asked for, which fails, and nothing overflows on the way.
const MOST: i64 = 1 << 48;

/// What the loop goes through.
#[derive(Clone, Copy)]
pub(super) enum Turns {
    /// `start..<end`
    Range(ExprId, ExprId),
    /// The elements of a list.
    List(ExprId),
}

/// A list that grows: its block, and the index the next element gets.
struct Growing {
    block: LocalId,
    next: Place,
    elem: Ty,
    value: ExprId,
}

const INT: Num = Num::Int { bits: 64, signed: true };

impl FnLower<'_, '_> {
    /// The loop over `turns` when all that `body` does is to add numbers to
    /// lists, one to each. `false` otherwise, having emitted nothing.
    pub(super) fn fill_loop(&mut self, var: hir::LocalId, turns: Turns, body: ExprId) -> bool {
        // With small addresses a list can end where they do.
        if self.l.program.ptr_bytes != 8 {
            return false;
        }
        let Some(adds) = self.only_adds(body) else { return false };
        let Some(var_local) = self.locals[var.0 as usize] else { return false };
        if self.cells[var.0 as usize] || self.body.local(var).boxed {
            return false;
        }
        let from = match turns {
            Turns::Range(start, end) => {
                if self.local_tys[var.0 as usize] != Ty::INT || self.ty(start) != Ty::INT || self.ty(end) != Ty::INT {
                    return false;
                }
                None
            }
            Turns::List(list) => {
                let Some(elem) = self.l.list_elem(self.ty(list)) else { return false };
                if !is_number(elem) || !(self.stable_list(list) || self.stays_during(list, body)) {
                    return false;
                }
                Some(elem)
            }
        };
        self.open_temps();
        let i = self.temp(MTy::I64);
        let (first, last, source) = match turns {
            Turns::Range(start, end) => {
                let vals = self.eval_list(&[start, end]);
                let s = self.op(vals[0], MTy::I64);
                self.assign(i, Rvalue::Use(s));
                let e = self.op(vals[1], MTy::I64);
                (Operand::Copy(i), self.compute(MTy::I64, Rvalue::Use(e)), None)
            }
            Turns::List(list) => {
                let v = self.expr(list);
                let v = self.op(v, MTy::Ptr);
                let source = self.compute(MTy::Ptr, Rvalue::Use(v));
                let zero = self.int(0, MTy::I64);
                self.assign(i, Rvalue::Use(zero));
                (Operand::Copy(i), self.list_len(source), Some(source))
            }
        };
        self.close_temps();
        let site = self.l.program.add_data(Vec::new());
        let (some, head, exit, done) = (self.new_block(), self.new_block(), self.new_block(), self.new_block());
        let go = self.compute(MTy::I8, Rvalue::Bin(BinOp::Lt, INT, first, last, site));
        self.term_to(Terminator::Branch { cond: go, then: some, els: done }, some);
        let count = self.temp(MTy::I64);
        self.assign(count, Rvalue::Bin(BinOp::SubWrap, INT, last, first, site));
        // Between the ends of `Int` there are more than `Int` can count.
        let (many, fits) = (self.new_block(), self.new_block());
        let most = self.int(MOST, MTy::I64);
        let unsigned = Num::Int { bits: 64, signed: false };
        let over = self.compute(MTy::I8, Rvalue::Bin(BinOp::Gt, unsigned, Operand::Copy(count), most, site));
        self.term_to(Terminator::Branch { cond: over, then: many, els: fits }, many);
        self.assign(count, Rvalue::Use(most));
        self.term_to(Terminator::Goto(fits), fits);
        let mut growing = Vec::new();
        for (list, value) in adds {
            let lt = self.ty(list);
            let elem = self.l.list_elem(lt).expect("a list");
            let slot = self.place(list).expect("lists take space");
            self.reserve_op(Operand::Addr(slot), lt, Operand::Copy(count));
            let block = self.temp(MTy::Ptr);
            self.assign(block, Rvalue::Use(Operand::Copy(slot)));
            let block = self.local_of(block);
            self.func.list_blocks.insert(block);
            let next = self.temp(MTy::I64);
            self.assign(next, Rvalue::Use(Operand::Copy(len_of(block))));
            growing.push(Growing { block, next, elem, value });
        }
        self.term_to(Terminator::Goto(head), head);
        let var_place = Place::local(var_local, self.func.locals[var_local.0 as usize]);
        match (source, from) {
            (Some(source), Some(elem)) => {
                let read = self.elem_place(source, Operand::Copy(i), elem).expect("a number takes space");
                self.store(var_place, at(read));
            }
            _ => self.assign(var_place, Rvalue::Use(Operand::Copy(i))),
        }
        let one = self.int(1, MTy::I64);
        for g in &growing {
            self.open_temps();
            // What is computed with `Int` was found to stay in range.
            let wrap = std::mem::replace(&mut self.wrap, true);
            let v = self.expr(g.value);
            self.wrap = wrap;
            let block = Operand::Copy(Place::local(g.block, MTy::Ptr));
            let place = self.elem_place(block, Operand::Copy(g.next), g.elem).expect("a number takes space");
            self.store(place, v);
            self.assign(g.next, Rvalue::Bin(BinOp::AddWrap, INT, Operand::Copy(g.next), one, site));
            self.close_temps();
        }
        self.assign(i, Rvalue::Bin(BinOp::AddWrap, INT, Operand::Copy(i), one, site));
        let more = self.compute(MTy::I8, Rvalue::Bin(BinOp::Lt, INT, Operand::Copy(i), last, site));
        self.term_to(Terminator::Branch { cond: more, then: head, els: exit }, exit);
        for g in &growing {
            self.assign(len_of(g.block), Rvalue::Use(Operand::Copy(g.next)));
        }
        self.term_to(Terminator::Goto(done), done);
        true
    }

    /// The lists that `body` adds to, with what it adds to each, when it
    /// does nothing else.
    fn only_adds(&mut self, body: ExprId) -> Option<Vec<(ExprId, ExprId)>> {
        let ExprKind::Block { ref stmts, tail } = self.body.expr(body).kind else { return None };
        let mut calls = Vec::new();
        for s in stmts {
            let HStmt::Expr(e) = s else { return None };
            calls.push(*e);
        }
        calls.extend(tail);
        let mut adds: Vec<(ExprId, ExprId)> = Vec::new();
        for e in calls {
            let (list, args) = self.map_call(e, "List.add")?;
            let ExprKind::Call { func, .. } = self.body.expr(e).kind else { return None };
            let ours = self.l.hir.func(func).body.as_ref().is_some_and(|b| b.root.is_some_and(|r| is_intrinsic(b, r)));
            let [(_, value)] = args else { return None };
            let elem = self.l.list_elem(self.ty(list))?;
            if !ours
                || !is_number(elem)
                || self.ty(*value) != elem
                || self.value_root(list).is_none()
                || adds.iter().any(|(other, _)| self.same_path(*other, list))
                || !self.unfailing(*value)
            {
                return None;
            }
            adds.push((list, *value));
        }
        (!adds.is_empty()).then_some(adds)
    }

    /// Whether evaluating `e`, a number, runs no code and cannot fail.
    fn unfailing(&mut self, e: ExprId) -> bool {
        if !is_number(self.ty(e)) {
            return false;
        }
        match self.body.expr(e).kind {
            ExprKind::Lit(_) => true,
            ExprKind::Local(l) => !self.body.local(l).boxed && !self.cells[l.0 as usize],
            ExprKind::Field { base, .. } => self.value_root(base).is_some(),
            ExprKind::Unary(hir::UnOp::Neg, _) | ExprKind::Binary(..) | ExprKind::Call { .. }
                if self.ty(e) == Ty::INT =>
            {
                self.stays_int(e)
            }
            ExprKind::Unary(hir::UnOp::Neg, a) => matches!(self.ty(e), Ty::Float(_)) && self.unfailing(a),
            // From `Int` to a float: the nearest one, always.
            ExprKind::Builtin(hir::Builtin::Convert, ref args) if args.len() == 1 => {
                let value = args[0];
                matches!(self.ty(e), Ty::Float(_)) && self.ty(value) == Ty::INT && self.unfailing(value)
            }
            ExprKind::Binary(hir::BinOp::Add | hir::BinOp::Sub | hir::BinOp::Mul | hir::BinOp::Div, a, b) => {
                matches!(self.ty(e), Ty::Float(_)) && self.ty(a) == self.ty(b) && self.unfailing(a) && self.unfailing(b)
            }
            _ => false,
        }
    }
}

impl<'a> FnLower<'_, 'a> {
    /// Whether the variables of the `Int` expression `e` are plain ones
    /// whose values keep every step of it in range.
    fn stays_int(&mut self, e: ExprId) -> bool {
        if !self.plain_vars(e) {
            return false;
        }
        self.numbers().is_some_and(|r| r.stays(e))
    }

    /// The intervals of the function's `Int` variables, if they are found.
    pub(super) fn numbers(&mut self) -> Option<&super::range::Analysis<'_>> {
        if self.ranges.is_none() {
            self.ranges = Some(super::range::analysis(self.l.hir, self.body, true));
        }
        self.ranges.as_ref().and_then(|r| r.as_ref())
    }

    pub(super) fn plain_vars(&self, e: ExprId) -> bool {
        match self.body.expr(e).kind {
            ExprKind::Local(l) => !self.body.local(l).boxed && !self.cells[l.0 as usize],
            ExprKind::Unary(_, a) => self.plain_vars(a),
            ExprKind::Binary(_, a, b) => self.plain_vars(a) && self.plain_vars(b),
            ExprKind::Lit(_) | ExprKind::Call { .. } => true,
            _ => false,
        }
    }
}

fn is_number(ty: Ty) -> bool {
    matches!(ty, Ty::Int(_) | Ty::Float(_) | Ty::Bool | Ty::Char)
}

fn len_of(block: LocalId) -> Place {
    Place { base: Base::Deref(block), offset: LIST_LEN, ty: MTy::I64 }
}
