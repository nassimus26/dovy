// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! `for x in xs { sum += x }` over `Int`, vectorized with its overflow
//! check kept (chapters 14.5 and 27.3).
//!
//! Each `+=` fails on overflow, at the element where the running sum
//! leaves the range of `Int`, so the additions cannot simply be reordered.
//! The loop runs over blocks of 2^12 elements instead. One pass computes a
//! block's sum with wrapping additions and whether all its elements are
//! below 2^50 in size, with operations every vector unit has (add and
//! or). When they are and the sum before the block is below 2^62 in size,
//! no running sum inside the block can leave `Int`, so the wrapped sum is
//! exact. Otherwise the block runs again element by element with the
//! checked addition, which fails at the same element and with the same
//! message as the loop as written.

use dovy_hir as hir;
use dovy_hir::{ExprId, ExprKind, Ty};

use super::FnLower;
use super::rc::at;
use crate::{BinOp, MTy, Num, Operand, Rvalue, Terminator};

/// Elements per block: 2^12, so that with elements below 2^50 a block
/// moves the sum by less than 2^62.
const BLOCK: i64 = 1 << 12;
/// Elements are in [-2^50, 2^50) on the fast path.
const ELEM_BITS: u32 = 50;
/// The sum before a block is in [-2^62, 2^62] on the fast path.
const SUM_BITS: u32 = 62;

impl FnLower<'_, '_> {
    /// The loop `for var in list { acc += var }` as blocks, when that is
    /// its whole body and `acc` is an `Int` variable. `false` otherwise,
    /// having emitted nothing.
    pub(super) fn int_sum_loop(&mut self, var: hir::LocalId, list: ExprId, body: ExprId) -> bool {
        let Some((acc, value)) = self.sum_step(var, body) else { return false };
        let lt = self.ty(list);
        if self.l.list_elem(lt) != Some(Ty::INT) || self.body.local(acc).ty != Ty::INT {
            return false;
        }
        let i = acc.0 as usize;
        // An `inout` variable could be read by a caller that catches the
        // failure, which must see every sum before it; a local cannot.
        let def = self.body.local(acc);
        if self.cells[i] || def.boxed || def.inout || self.by_ref(acc) || self.locals[i].is_none() || acc == var {
            return false;
        }
        let Some(acc_place) = self.var_place(acc) else { return false };
        let site = self.site(value);
        let num = Num::Int { bits: 64, signed: true };
        let unsigned = Num::Int { bits: 64, signed: false };
        let plain = self.l.program.add_data(Vec::new());
        // The list as `for` takes it: its own reference, unless it is a
        // parameter the function never reassigns.
        let stable = self.stable_list(list);
        let v = self.expr(list);
        let snap = self.temp(MTy::Ptr);
        if stable {
            self.store(snap, v);
        } else {
            let v = self.take(v, lt);
            self.store(snap, v);
            self.own(at(snap), lt);
        }
        let n = self.list_len(Operand::Copy(snap));
        let n = self.compute(MTy::I64, Rvalue::Use(n));
        let s = self.temp(MTy::I64);
        self.assign(s, Rvalue::Use(Operand::Copy(acc_place)));
        let start = self.temp(MTy::I64);
        let zero = self.int(0, MTy::I64);
        self.assign(start, Rvalue::Use(zero));
        let (head, block_b, exit) = (self.new_block(), self.new_block(), self.new_block());
        self.term_to(Terminator::Goto(head), head);
        let more = self.compute(MTy::I8, Rvalue::Bin(BinOp::Lt, num, Operand::Copy(start), n, plain));
        self.term_to(Terminator::Branch { cond: more, then: block_b, els: exit }, block_b);
        self.poll();
        // end = start + min(BLOCK, n - start)
        let left = self.compute(MTy::I64, Rvalue::Bin(BinOp::Sub, num, n, Operand::Copy(start), plain));
        let size = self.temp(MTy::I64);
        let b = self.int(BLOCK, MTy::I64);
        self.assign(size, Rvalue::Use(b));
        let (short, sized) = (self.new_block(), self.new_block());
        let fewer = self.compute(MTy::I8, Rvalue::Bin(BinOp::Lt, num, left, b, plain));
        self.term_to(Terminator::Branch { cond: fewer, then: short, els: sized }, short);
        self.assign(size, Rvalue::Use(left));
        self.term_to(Terminator::Goto(sized), sized);
        let end =
            self.compute(MTy::I64, Rvalue::Bin(BinOp::Add, num, Operand::Copy(start), Operand::Copy(size), plain));
        // One pass: the wrapped sum, and whether every element is in
        // [-2^50, 2^50): every `x + 2^50` below 2^51, so their or is too.
        let (t, wide, j) = (self.temp(MTy::I64), self.temp(MTy::I64), self.temp(MTy::I64));
        let zero = self.int(0, MTy::I64);
        self.assign(t, Rvalue::Use(zero));
        self.assign(wide, Rvalue::Use(zero));
        self.assign(j, Rvalue::Use(Operand::Copy(start)));
        let (scan, scan_b, scanned) = (self.new_block(), self.new_block(), self.new_block());
        self.term_to(Terminator::Goto(scan), scan);
        let go = self.compute(MTy::I8, Rvalue::Bin(BinOp::Lt, num, Operand::Copy(j), end, plain));
        self.term_to(Terminator::Branch { cond: go, then: scan_b, els: scanned }, scan_b);
        let p = self.elem_place(Operand::Copy(snap), Operand::Copy(j), Ty::INT).expect("an `Int` takes space");
        let x = self.compute(MTy::I64, Rvalue::Use(Operand::Copy(p)));
        self.assign(t, Rvalue::Bin(BinOp::AddWrap, num, Operand::Copy(t), x, plain));
        let bias = self.int(1 << ELEM_BITS, MTy::I64);
        let biased = self.compute(MTy::I64, Rvalue::Bin(BinOp::AddWrap, unsigned, x, bias, plain));
        self.assign(wide, Rvalue::Bin(BinOp::Or, unsigned, Operand::Copy(wide), biased, plain));
        let one = self.int(1, MTy::I64);
        self.assign(j, Rvalue::Bin(BinOp::Add, num, Operand::Copy(j), one, plain));
        self.term_to(Terminator::Goto(scan), scanned);
        // Every element in [-2^50, 2^50), at most 2^12 of them, and the sum
        // before in [-2^62, 2^62]: every running sum is in
        // [-2^63, 2^63 - 2^12], inside `Int`.
        let top = self.int(1 << (ELEM_BITS + 1), MTy::I64);
        let narrow = self.compute(MTy::I8, Rvalue::Bin(BinOp::Lt, unsigned, Operand::Copy(wide), top, plain));
        let bias = self.int(1 << SUM_BITS, MTy::I64);
        let shifted = self.compute(MTy::I64, Rvalue::Bin(BinOp::AddWrap, unsigned, Operand::Copy(s), bias, plain));
        let limit = self.int(1 << (SUM_BITS + 1), MTy::I64);
        let near = self.compute(MTy::I8, Rvalue::Bin(BinOp::Le, unsigned, shifted, limit, plain));
        let byte = Num::Int { bits: 8, signed: false };
        let ok = self.compute(MTy::I8, Rvalue::Bin(BinOp::And, byte, narrow, near, plain));
        let (fast, slow, next) = (self.new_block(), self.new_block(), self.new_block());
        self.term_to(Terminator::Branch { cond: ok, then: fast, els: slow }, fast);
        self.assign(s, Rvalue::Bin(BinOp::AddWrap, num, Operand::Copy(s), Operand::Copy(t), plain));
        self.term_to(Terminator::Goto(next), slow);
        // The block again, one checked addition at a time.
        self.assign(j, Rvalue::Use(Operand::Copy(start)));
        let (again, again_b, done) = (self.new_block(), self.new_block(), self.new_block());
        self.term_to(Terminator::Goto(again), again);
        let go = self.compute(MTy::I8, Rvalue::Bin(BinOp::Lt, num, Operand::Copy(j), end, plain));
        self.term_to(Terminator::Branch { cond: go, then: again_b, els: done }, again_b);
        if let Some(p) = self.elem_place(Operand::Copy(snap), Operand::Copy(j), Ty::INT) {
            self.assign(s, Rvalue::Bin(BinOp::Add, num, Operand::Copy(s), Operand::Copy(p), site));
        }
        let one = self.int(1, MTy::I64);
        self.assign(j, Rvalue::Bin(BinOp::Add, num, Operand::Copy(j), one, plain));
        self.term_to(Terminator::Goto(again), done);
        self.term_to(Terminator::Goto(next), next);
        self.assign(start, Rvalue::Use(end));
        self.store(acc_place, at(s));
        self.term_to(Terminator::Goto(head), exit);
        true
    }

    /// `(acc, value)` when `body` is `acc += var` or `acc = acc + var`
    /// alone.
    fn sum_step(&self, var: hir::LocalId, body: ExprId) -> Option<(hir::LocalId, ExprId)> {
        let ExprKind::Block { stmts, tail: None } = &self.body.expr(body).kind else { return None };
        let [stmt] = stmts.as_slice() else { return None };
        let local = |e: ExprId| match self.body.expr(e).kind {
            ExprKind::Local(l) => Some(l),
            _ => None,
        };
        let (target, value) = match stmt {
            hir::Stmt::CompoundAssign { target, op: hir::BinOp::Add, value } => (*target, *value),
            hir::Stmt::Assign { target, value } => match self.body.expr(*value).kind {
                ExprKind::Binary(hir::BinOp::Add, a, b) if local(a) == local(*target) => (*target, b),
                _ => return None,
            },
            _ => return None,
        };
        (local(value)? == var).then_some(())?;
        Some((local(target)?, value))
    }
}
