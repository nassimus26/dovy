// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Loops that only fill lists with numbers (chapter 27.4).
//!
//! `for i in 0..<n { parents.add(i) }`, and the same loop over a list, make
//! room once for all they add. The loop then writes the elements side by
//! side and the length when it is done, so it has no check, and it runs on
//! vectors. What is added cannot fail: numbers written in the program,
//! variables, fields, computations with floating-point numbers, those
//! with `Int` that the values of the function's variables keep in range
//! (`range.rs`), and values made of these (`records.add(Record(i, x))`).
//!
//! Between the additions the loop may give number variables such values
//! (`x = x * 48271 % 2147483647`): nothing else sees them before it ends.

use dovy_hir as hir;
use dovy_hir::{ExprId, ExprKind, Stmt as HStmt, Ty};

use super::rc::at;
use super::{FnLower, Val, is_intrinsic};
use crate::{Base, BinOp, LIST_LEN, LocalId, MTy, Num, Operand, Place, Rvalue, Terminator};

/// Above this many elements there is no memory for them: room for as many
/// is asked for, which fails, and nothing overflows on the way.
const MOST: i64 = 1 << 48;

/// What the loop goes through.
#[derive(Clone, Copy)]
pub(super) enum Turns {
    /// `start..<end`, or `start..end` with the end
    Range(ExprId, ExprId, bool),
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

/// What a turn of the loop does, in order.
#[derive(Clone, Copy)]
enum Step {
    /// The statement of the body with this number.
    Do(usize),
    /// The next addition.
    Add(usize),
}

const INT: Num = Num::Int { bits: 64, signed: true };

impl FnLower<'_, '_> {
    /// The loop over `turns` when all that `body` does is to add numbers to
    /// lists, one to each, and to compute them. `false` otherwise, having
    /// emitted nothing.
    pub(super) fn fill_loop(&mut self, var: hir::LocalId, turns: Turns, body: ExprId) -> bool {
        // With small addresses a list can end where they do.
        if self.l.program.ptr_bytes != 8 {
            return false;
        }
        let Some((steps, adds)) = self.only_adds(var, body) else { return false };
        let Some(var_local) = self.locals[var.0 as usize] else { return false };
        if self.cells[var.0 as usize] || self.body.local(var).boxed {
            return false;
        }
        let from = match turns {
            Turns::Range(start, end, _) => {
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
            Turns::Range(start, end, _) => {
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
        // With the end, the last turn is the one where `i` is the end.
        let closed = matches!(turns, Turns::Range(_, _, true));
        let (some, head, exit, done) = (self.new_block(), self.new_block(), self.new_block(), self.new_block());
        let less = if closed { BinOp::Le } else { BinOp::Lt };
        let go = self.compute(MTy::I8, Rvalue::Bin(less, INT, first, last, site));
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
        let one = self.int(1, MTy::I64);
        if closed {
            self.assign(count, Rvalue::Bin(BinOp::AddWrap, INT, Operand::Copy(count), one, site));
        }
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
        // What is computed with `Int` was found to stay in range.
        let sure = std::mem::replace(&mut self.in_range, true);
        let source: &hir::Body = self.body;
        let ExprKind::Block { ref stmts, .. } = source.expr(body).kind else { unreachable!("looked at above") };
        self.open_scope();
        for step in steps {
            let g = match step {
                Step::Do(k) => {
                    self.stmt(&stmts[k]);
                    continue;
                }
                Step::Add(k) => &growing[k],
            };
            self.open_temps();
            let v = self.expr(g.value);
            let block = Operand::Copy(Place::local(g.block, MTy::Ptr));
            let place = self.elem_place(block, Operand::Copy(g.next), g.elem).expect("a number takes space");
            self.store(place, v);
            self.assign(g.next, Rvalue::Bin(BinOp::AddWrap, INT, Operand::Copy(g.next), one, site));
            self.close_temps();
        }
        self.close_scope(Val::None, Ty::Unit);
        self.in_range = sure;
        let more = if closed {
            let more = self.compute(MTy::I8, Rvalue::Bin(BinOp::Ne, INT, Operand::Copy(i), last, site));
            self.assign(i, Rvalue::Bin(BinOp::AddWrap, INT, Operand::Copy(i), one, site));
            more
        } else {
            self.assign(i, Rvalue::Bin(BinOp::AddWrap, INT, Operand::Copy(i), one, site));
            self.compute(MTy::I8, Rvalue::Bin(BinOp::Lt, INT, Operand::Copy(i), last, site))
        };
        self.term_to(Terminator::Branch { cond: more, then: head, els: exit }, exit);
        for g in &growing {
            self.assign(len_of(g.block), Rvalue::Use(Operand::Copy(g.next)));
        }
        self.term_to(Terminator::Goto(done), done);
        true
    }

    /// What a turn does, and the lists that `body` adds to with what it adds
    /// to each, when all else it does is to give number variables values
    /// that cannot fail to be computed.
    fn only_adds(&mut self, var: hir::LocalId, body: ExprId) -> Option<(Vec<Step>, Vec<(ExprId, ExprId)>)> {
        let source: &hir::Body = self.body;
        let ExprKind::Block { ref stmts, tail } = source.expr(body).kind else { return None };
        let mut steps = Vec::new();
        let mut adds: Vec<(ExprId, ExprId)> = Vec::new();
        for (k, s) in stmts.iter().map(Some).chain(tail.map(|_| None)).enumerate() {
            let e = match s {
                None => tail?,
                Some(HStmt::Expr(e)) => *e,
                Some(s) => {
                    if !self.sets_number(var, s) {
                        return None;
                    }
                    steps.push(Step::Do(k));
                    continue;
                }
            };
            let (list, args) = self.map_call(e, "List.add")?;
            let ExprKind::Call { func, .. } = self.body.expr(e).kind else { return None };
            let ours = self.l.hir.func(func).body.as_ref().is_some_and(|b| b.root.is_some_and(|r| is_intrinsic(b, r)));
            let [(_, value)] = args else { return None };
            let elem = self.l.list_elem(self.ty(list))?;
            if !ours
                || self.ty(*value) != elem
                || self.value_root(list).is_none()
                || adds.iter().any(|(other, _)| self.same_path(*other, list))
                || !(self.unfailing(*value) || self.made_of_numbers(*value))
            {
                return None;
            }
            steps.push(Step::Add(adds.len()));
            adds.push((list, *value));
        }
        (!adds.is_empty()).then_some((steps, adds))
    }

    /// Whether `s` gives a number to a variable of this function other than
    /// `var`, and cannot fail.
    fn sets_number(&mut self, var: hir::LocalId, s: &HStmt) -> bool {
        let (local, value) = match *s {
            HStmt::Let { local, init: Some(init) } => (local, init),
            HStmt::Assign { target, value } | HStmt::CompoundAssign { target, value, .. } => {
                let ExprKind::Local(l) = self.body.expr(target).kind else { return false };
                (l, value)
            }
            _ => return false,
        };
        let ty = self.local_tys[local.0 as usize];
        if local == var || !is_number(ty) || ty != self.ty(value) || !self.plain_local(local) || !self.unfailing(value)
        {
            return false;
        }
        match *s {
            HStmt::CompoundAssign { op, .. } if ty == Ty::INT => {
                self.numbers().is_some_and(|r| r.stays_with(local, op, value))
            }
            HStmt::CompoundAssign { op, .. } => matches!(ty, Ty::Float(_)) && is_arithmetic(op),
            _ => true,
        }
    }

    /// Whether `e` makes a value of numbers that cannot fail to be
    /// computed, and its constructor only puts them in the fields.
    fn made_of_numbers(&mut self, e: ExprId) -> bool {
        let source: &hir::Body = self.body;
        let ExprKind::Call { func, receiver: None, ref args, ref defaults, .. } = source.expr(e).kind else {
            return false;
        };
        let hir = self.l.hir;
        let def = hir.func(func);
        let (hir::FuncKind::Ctor { adt }, Some(made)) = (def.kind, def.body.as_ref()) else { return false };
        if hir.adt(adt).kind != hir::AdtKind::Value || !defaults.is_empty() || source.direct.contains(&e) {
            return false;
        }
        let mut root = made.root;
        while let Some(r) = root
            && let ExprKind::Block { ref stmts, tail } = made.expr(r).kind
            && stmts.is_empty()
        {
            root = tail;
        }
        let Some(ExprKind::New { fields, .. }) = root.map(|r| &made.expr(r).kind) else { return false };
        !fields.is_empty()
            && fields.iter().all(|f| matches!(made.expr(*f).kind, ExprKind::Local(l) if !made.local(l).boxed))
            && args.iter().all(|(_, a)| self.unfailing(*a) || self.made_of_numbers(*a))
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
            ExprKind::Binary(op, a, b) if is_arithmetic(op) => {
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

fn is_arithmetic(op: hir::BinOp) -> bool {
    matches!(op, hir::BinOp::Add | hir::BinOp::Sub | hir::BinOp::Mul | hir::BinOp::Div)
}

fn is_number(ty: Ty) -> bool {
    matches!(ty, Ty::Int(_) | Ty::Float(_) | Ty::Bool | Ty::Char)
}

fn len_of(block: LocalId) -> Place {
    Place { base: Base::Deref(block), offset: LIST_LEN, ty: MTy::I64 }
}
