// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! `for x in (a..<b).step(k)` (chapter 27.4).
//!
//! The checker writes such a loop as any `for` over a cursor: the range's
//! `step` makes one, an object, and each turn asks it for the next integer
//! or null. Here it is the loop itself: a counter from `a` up to the last
//! integer, by `k`. The bounds and the step are computed in the order they
//! are written, and a step that is not positive fails as `step` does.

use dovy_hir as hir;
use dovy_hir::{ExprId, ExprKind, Ty};

use super::FnLower;
use crate::{BinOp, Callee, MTy, Num, Operand, Place, Rvalue, Site, Stmt, Terminator};

/// The parts of such a loop.
pub(super) struct Stepped {
    pub(super) start: ExprId,
    pub(super) end: ExprId,
    inclusive: bool,
    by: ExprId,
    /// The prelude's function that fails for a step that is not positive.
    refuse: hir::FuncId,
    pub(super) var: hir::LocalId,
    body: ExprId,
}

/// The loop that the block of `stmts` and `tail` of `body` is, if it is one.
pub(super) fn parts(hir: &hir::Hir, body: &hir::Body, stmts: &[hir::Stmt], tail: Option<ExprId>) -> Option<Stepped> {
    let [hir::Stmt::Let { local: cursor, init: Some(made) }] = stmts else { return None };
    let (from, _) = prelude_call(hir, body, *made, "RangeIterator.iterator")?;
    let (range, given) = prelude_call(hir, body, from?, "Range<Int>.step")?;
    let [by] = given[..] else { return None };
    let (None, given) = prelude_call(hir, body, range?, "Range")? else { return None };
    let [start, end, inclusive] = given[..] else { return None };
    // A bound left out is null, and one that is there a value made one
    // that may be null.
    let bound = |e: ExprId| match body.expr(e).kind {
        ExprKind::Lift(x) if body.expr(x).ty == Ty::INT => Some(x),
        _ => None,
    };
    let (start, end) = (bound(start)?, bound(end)?);
    let ExprKind::Lit(hir::Lit::Bool(inclusive)) = body.expr(inclusive).kind else { return None };
    let ExprKind::While { cond, body: turn } = body.expr(tail?).kind else { return None };
    if !matches!(body.expr(cond).kind, ExprKind::Lit(hir::Lit::Bool(true))) {
        return None;
    }
    let ExprKind::Block { stmts: ref turn, tail: None } = body.expr(turn).kind else { return None };
    let [hir::Stmt::Let { local: var, init: Some(next) }, hir::Stmt::Expr(inner)] = turn[..] else { return None };
    let ExprKind::Elvis { value, default } = body.expr(next).kind else { return None };
    let (Some(asked), _) = prelude_call(hir, body, value, "RangeIterator.next")? else { return None };
    if !matches!(body.expr(asked).kind, ExprKind::Local(l) if l == *cursor)
        || !matches!(body.expr(default).kind, ExprKind::Break(0))
    {
        return None;
    }
    let ExprKind::Call { func, .. } = body.expr(range_step(body, *made)?).kind else { return None };
    let refuse = hir.func(func).body.as_ref()?.exprs.iter().find_map(|x| match x.kind {
        ExprKind::Call { func, .. } if hir.func(func).name == "__noStep" => Some(func),
        _ => None,
    })?;
    Some(Stepped { start, end, inclusive, by, refuse, var, body: inner })
}

/// The receiver and the arguments, in their order, of the call `e` of the
/// prelude's function `name`.
fn prelude_call(hir: &hir::Hir, body: &hir::Body, e: ExprId, name: &str) -> Option<(Option<ExprId>, Vec<ExprId>)> {
    let ExprKind::Call { func, receiver, ref args, ref defaults, .. } = body.expr(e).kind else { return None };
    let f = hir.func(func);
    if f.name != name || f.span.file != hir.prelude_file || !defaults.is_empty() {
        return None;
    }
    let in_order = args.iter().enumerate().all(|(i, a)| a.0 == i);
    in_order.then(|| (receiver, args.iter().map(|a| a.1).collect()))
}

impl FnLower<'_, '_> {
    /// The loop that the block of `stmts` and `tail` is, if it is one whose
    /// variable is a plain one.
    pub(super) fn stepped(&self, stmts: &[hir::Stmt], tail: Option<ExprId>) -> Option<Stepped> {
        let s = parts(self.l.hir, self.body, stmts, tail)?;
        let i = s.var.0 as usize;
        if self.body.local(s.var).boxed || self.cells[i] || self.local_tys[i] != Ty::INT {
            return None;
        }
        self.locals[i]?;
        Some(s)
    }

    pub(super) fn stepped_loop(&mut self, s: &Stepped) {
        let int = Num::Int { bits: 64, signed: true };
        let site = self.site(s.end);
        self.open_temps();
        let vals = self.eval_list(&[s.start, s.end, s.by]);
        let [i, last, by] = [0; 3].map(|_| self.temp(MTy::I64));
        for (to, v) in [i, last, by].into_iter().zip(vals) {
            let v = self.op(v, MTy::I64);
            self.assign(to, Rvalue::Use(v));
        }
        self.close_temps();
        let zero = self.int(0, MTy::I64);
        let (fine, refused) = (self.new_block(), self.new_block());
        let ok = self.compute(MTy::I8, Rvalue::Bin(BinOp::Gt, int, Operand::Copy(by), zero, site));
        self.term_to(Terminator::Branch { cond: ok, then: fine, els: refused }, refused);
        let refuse = self.l.func_id(s.refuse, Vec::new());
        self.push(Stmt::Call { dest: None, callee: Callee::Func(refuse), args: vec![Operand::Copy(by)] });
        self.term_to(Terminator::Goto(fine), fine);
        if !s.inclusive {
            let one = self.int(1, MTy::I64);
            self.assign(last, Rvalue::Bin(BinOp::Sub, int, Operand::Copy(last), one, site));
        }
        let restore = self.begin_in_place(&[s.body], &[]);
        match self.nest(s.var, s.body) {
            Some(nest) => {
                // The last turn's integer: as many steps as there is room for.
                let unsigned = Num::Int { bits: 64, signed: false };
                let none = self.l.program.add_data(Vec::new());
                let first = self.compute(MTy::I64, Rvalue::Use(Operand::Copy(i)));
                let room = self.compute(MTy::I64, Rvalue::Bin(BinOp::SubWrap, int, Operand::Copy(last), first, none));
                let left =
                    self.compute(MTy::I64, Rvalue::Bin(BinOp::Rem, unsigned, room, Operand::Copy(by), crate::PROVED));
                let end = self.compute(MTy::I64, Rvalue::Bin(BinOp::SubWrap, int, Operand::Copy(last), left, none));
                let ok = self.nest_test(&nest, s.var, first, end);
                self.nest_twice(nest, ok, &mut |f| f.each_step(s, i, last, by, site));
            }
            None => self.each_step(s, i, last, by, site),
        }
        self.end_in_place(restore);
    }

    /// The loop from `i` up to `last` by `by`, more than zero.
    fn each_step(&mut self, s: &Stepped, i: Place, last: Place, by: Place, site: Site) {
        let int = Num::Int { bits: 64, signed: true };
        let [body, latch, step, exit] = [0; 4].map(|_| self.new_block());
        let some = self.compute(MTy::I8, Rvalue::Bin(BinOp::Le, int, Operand::Copy(i), Operand::Copy(last), site));
        self.term_to(Terminator::Branch { cond: some, then: body, els: exit }, body);
        let var = self.locals[s.var.0 as usize].expect("checked: a local");
        self.assign(Place::local(var, MTy::I64), Rvalue::Use(Operand::Copy(i)));
        self.loop_body(latch, exit, s.body);
        self.term_to(Terminator::Goto(latch), latch);
        // `i <= last`, so what is left is no less than zero and is counted
        // without a sign: a step past `last`, or past the last `Int`, is
        // more than that.
        let unsigned = Num::Int { bits: 64, signed: false };
        let left =
            self.compute(MTy::I64, Rvalue::Bin(BinOp::SubWrap, int, Operand::Copy(last), Operand::Copy(i), site));
        let more = self.compute(MTy::I8, Rvalue::Bin(BinOp::Ge, unsigned, left, Operand::Copy(by), site));
        self.term_to(Terminator::Branch { cond: more, then: step, els: exit }, step);
        self.assign(i, Rvalue::Bin(BinOp::AddWrap, int, Operand::Copy(i), Operand::Copy(by), site));
        self.term_to(Terminator::Goto(body), exit);
    }
}

/// The call that is the receiver of the call `e`.
fn range_step(body: &hir::Body, e: ExprId) -> Option<ExprId> {
    match body.expr(e).kind {
        ExprKind::Call { receiver, .. } => receiver,
        _ => None,
    }
}
