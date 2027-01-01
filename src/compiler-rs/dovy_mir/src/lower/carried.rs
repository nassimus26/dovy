// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! The sums of a row that is made from the element before (chapter 27.4).
//!
//! `curr[j] = min(min(prev[j] + 1, curr[j - 1] + 1), prev[j - 1] + cost)`
//! adds small numbers to elements, and each sum could overflow only if an
//! element were near the ends of `Int`. Where the loop's indices are proven
//! before it (`affine.rs`), the elements it will read of the lists it does
//! not write are looked at there too, many at a time, with the element the
//! first turn goes on from: when all are below 2^60 either way and the loop
//! has fewer than 2^32 turns, each adding a small number, no sum of the
//! loop can overflow, and its copy without index checks has no test of
//! them. Otherwise the loop runs as written, and fails where it says.

use dovy_hir as hir;
use dovy_hir::{ExprId, ExprKind, Stmt as HStmt, Ty};

use super::FnLower;
use super::affine::{Access, Proven, offset};
use crate::{BinOp, MTy, Num, Operand, Place, Rvalue, Terminator};

/// What the elements looked at are below, either way.
const ELEMENT: i64 = 1 << 60;
/// What the loop's variable, an index of a list less a small number, and
/// what the loop stores are below, without what each turn adds.
const FIXED: i128 = 1 << 61;
/// What the carried element is always below: what is stored, and at most
/// `GROWTH` more for each of fewer than `TURNS` turns.
const CARRIED: i128 = 1 << 62;
const GROWTH: i128 = 1 << 20;
const TURNS: i64 = 1 << 32;

/// What an `Int` is at most, either way: the larger of a number and, when
/// it is made of the carried element, that element and a number more.
#[derive(Clone, Copy)]
struct Most {
    fixed: i128,
    carried: Option<i128>,
}

impl Most {
    fn number(fixed: i128) -> Most {
        Most { fixed, carried: None }
    }

    fn either(self, other: Most) -> Most {
        Most { fixed: self.fixed.max(other.fixed), carried: self.carried.max(other.carried) }
    }

    /// Of a sum or a difference, when it is an `Int` for certain.
    fn and(self, other: Most) -> Option<Most> {
        let carried = match (self.carried, other.carried) {
            (Some(_), Some(_)) => return None,
            (Some(more), None) => Some(more + other.fixed),
            (None, Some(more)) => Some(more + self.fixed),
            (None, None) => None,
        };
        Most { fixed: self.fixed + other.fixed, carried }.fits()
    }

    fn fits(self) -> Option<Most> {
        (self.fixed.max(self.carried.map_or(0, |more| more + CARRIED)) < i128::from(i64::MAX)).then_some(self)
    }
}

/// A loop's body as it is read.
struct Row<'p> {
    plan: &'p [Access],
    var: hir::LocalId,
    lets: Vec<(hir::LocalId, Most)>,
    /// The accesses of `plan` whose elements must be small.
    reads: Vec<usize>,
    /// How many sums are made of elements.
    sums: usize,
}

impl FnLower<'_, '_> {
    /// Before the loop over `body` whose accesses `ok` says are in range:
    /// whether its sums are too, when what it computes is a row as above.
    /// `None`, having emitted nothing, when it is not. `counted`: the last
    /// statement of the body is the step of its variable.
    pub(super) fn row_sums(
        &mut self,
        (plan, proven): (&[Access], &[Proven]),
        body: ExprId,
        (of, var, last): (hir::LocalId, Place, Place),
        (inclusive, counted): (bool, bool),
        ok: Operand,
    ) -> Option<Operand> {
        let reads = self.row_reads(plan, body, of, counted)?;
        // Of each list read, the first and the last place from the variable.
        let mut lists: Vec<(usize, i64, i64)> = Vec::new();
        for r in reads {
            let (a, at) = (&plan[r], offset(&plan[r].shift)?);
            match lists.iter_mut().find(|l| plan[l.0].list == a.list && plan[l.0].path == a.path) {
                Some(l) => (l.1, l.2) = (l.1.min(at), l.2.max(at)),
                None => lists.push((r, at, at)),
            }
        }
        if lists.len() > 2 {
            return None;
        }
        let int = Num::Int { bits: 64, signed: true };
        let unsigned = Num::Int { bits: 64, signed: false };
        let site = self.l.program.add_data(Vec::new());
        let result = self.temp(MTy::I8);
        let no = self.int(0, MTy::I8);
        self.assign(result, Rvalue::Use(no));
        let (ready, join) = (self.new_block(), self.new_block());
        self.term_to(Terminator::Branch { cond: ok, then: ready, els: join }, ready);
        let turns =
            self.compute(MTy::I64, Rvalue::Bin(BinOp::SubWrap, int, Operand::Copy(last), Operand::Copy(var), site));
        let most = self.int(TURNS - 1, MTy::I64);
        let few = self.compute(MTy::I8, Rvalue::Bin(BinOp::Lt, unsigned, turns, most, site));
        // An element plus 2^60 is below 2^61, as a number without a sign,
        // when it is small; so is every number whose bits theirs have.
        let bias = self.int(ELEMENT, MTy::I64);
        let all = self.temp(MTy::I64);
        let zero = self.int(0, MTy::I64);
        self.assign(all, Rvalue::Use(zero));
        let first = proven.iter().find(|p| matches!(p.carry, Some((_, false)))).expect("looked at above");
        let at = self.compute(MTy::I64, Rvalue::Use(Operand::Copy(var)));
        let at = match first.base {
            Some(b) => self.compute(MTy::I64, Rvalue::Bin(BinOp::AddWrap, int, b, at, site)),
            None => at,
        };
        let add = |f: &mut Self, block: Operand, index: Operand| {
            let place = f.elem_place(block, index, Ty::INT).expect("an `Int` takes space");
            let x = f.compute(MTy::I64, Rvalue::Bin(BinOp::AddWrap, int, Operand::Copy(place), bias, site));
            f.assign(all, Rvalue::Bin(BinOp::Or, int, Operand::Copy(all), x, site));
        };
        add(self, first.block, at);
        for (r, low, high) in lists {
            let (low, high) = (self.int(low, MTy::I64), self.int(high + i64::from(inclusive), MTy::I64));
            let k = self.temp(MTy::I64);
            self.assign(k, Rvalue::Bin(BinOp::AddWrap, int, Operand::Copy(var), low, site));
            let end = self.compute(MTy::I64, Rvalue::Bin(BinOp::AddWrap, int, Operand::Copy(last), high, site));
            // The loop has a turn, as an element is carried.
            let (head, exit) = (self.new_block(), self.new_block());
            self.term_to(Terminator::Goto(head), head);
            add(self, proven[r].block, Operand::Copy(k));
            let one = self.int(1, MTy::I64);
            self.assign(k, Rvalue::Bin(BinOp::AddWrap, int, Operand::Copy(k), one, site));
            let more = self.compute(MTy::I8, Rvalue::Bin(BinOp::Lt, int, Operand::Copy(k), end, site));
            self.term_to(Terminator::Branch { cond: more, then: head, els: exit }, exit);
        }
        let most = self.int(2 * ELEMENT, MTy::I64);
        let small = self.compute(MTy::I8, Rvalue::Bin(BinOp::Lt, unsigned, Operand::Copy(all), most, site));
        let byte = Num::Int { bits: 8, signed: false };
        self.assign(result, Rvalue::Bin(BinOp::And, byte, few, small, site));
        self.term_to(Terminator::Goto(join), join);
        Some(Operand::Copy(result))
    }

    /// The accesses of `plan` whose elements keep every sum of `body` in
    /// range when they are small, and the element the first turn goes on
    /// from is.
    fn row_reads(&mut self, plan: &[Access], body: ExprId, var: hir::LocalId, counted: bool) -> Option<Vec<usize>> {
        let source: &hir::Body = self.body;
        let ExprKind::Block { ref stmts, tail: None } = source.expr(body).kind else { return None };
        let mut writes = plan.iter().filter(|a| a.write);
        let write = writes.next().filter(|a| a.carry.is_some())?;
        if writes.next().is_some() || self.l.list_elem(self.local_tys[write.list.0 as usize]) != Some(Ty::INT) {
            return None;
        }
        let stmts = if counted { stmts.split_last()?.1 } else { &stmts[..] };
        let mut row = Row { plan, var, lets: Vec::new(), reads: Vec::new(), sums: 0 };
        let mut stored = None;
        for s in stmts {
            match *s {
                HStmt::Let { local, init: Some(init) } => {
                    let (reads, sums) = (row.reads.len(), row.sums);
                    match self.most(init, &mut row) {
                        Some(most) => row.lets.push((local, most)),
                        None => {
                            row.reads.truncate(reads);
                            row.sums = sums;
                            if !self.sums_fit(init, &mut row) {
                                return None;
                            }
                        }
                    }
                }
                HStmt::Expr(e) if e == write.call => {
                    let ExprKind::Call { ref args, .. } = source.expr(e).kind else { return None };
                    let value = args.iter().find(|a| a.0 == 1)?.1;
                    stored = Some(self.most(value, &mut row)?);
                }
                _ => return None,
            }
        }
        let stored = stored?;
        let steps = stored.fixed <= FIXED && stored.carried.is_none_or(|more| more <= GROWTH);
        (steps && row.sums > 1 && !row.reads.is_empty()).then_some(row.reads)
    }

    /// What the `Int` expression `e` is at most, when it is made of numbers
    /// known to be small and no step of it can overflow.
    fn most(&mut self, e: ExprId, row: &mut Row) -> Option<Most> {
        if self.ty(e) != Ty::INT {
            return None;
        }
        let source: &hir::Body = self.body;
        match source.expr(e).kind {
            ExprKind::Lit(hir::Lit::Int(x)) => Most::number(i128::from(x).abs()).fits(),
            ExprKind::Local(l) if l == row.var => Some(Most::number(FIXED)),
            ExprKind::Local(l) => {
                if let Some(x) = row.lets.iter().find(|x| x.0 == l) {
                    return Some(x.1);
                }
                let (low, high) = self.int_span(l);
                let most = low.abs().max(high.abs());
                (self.plain_vars(e) && most <= FIXED).then_some(Most::number(most))
            }
            ExprKind::Binary(op @ (hir::BinOp::Add | hir::BinOp::Sub | hir::BinOp::Mul), a, b) => {
                let (a, b) = (self.most(a, row)?, self.most(b, row)?);
                if a.fixed >= i128::from(ELEMENT) || b.fixed >= i128::from(ELEMENT) || a.carried.or(b.carried).is_some()
                {
                    row.sums += 1;
                }
                if op != hir::BinOp::Mul {
                    return a.and(b);
                }
                let plain = a.carried.or(b.carried).is_none();
                if plain { Most::number(a.fixed * b.fixed).fits() } else { None }
            }
            ExprKind::If { cond, then, els: Some(els) } => {
                if !self.sums_fit(cond, row) {
                    return None;
                }
                Some(self.most(then, row)?.either(self.most(els, row)?))
            }
            ExprKind::Block { ref stmts, tail: Some(tail) } if stmts.is_empty() => self.most(tail, row),
            ExprKind::Call { .. } => {
                if let Some((_, [a, b])) = self.least_of(e) {
                    return Some(self.most(a, row)?.either(self.most(b, row)?));
                }
                let at = row.plan.iter().position(|a| a.call == e)?;
                let a = &row.plan[at];
                if a.write || a.lanes.is_some() || a.row.is_some() {
                    return None;
                }
                if a.carry.is_some() {
                    return Some(Most { fixed: 0, carried: Some(0) });
                }
                if offset(&a.shift).is_none() || row.plan.iter().any(|w| w.write && w.list == a.list) {
                    return None;
                }
                row.reads.push(at);
                Some(Most::number(ELEMENT.into()))
            }
            _ => None,
        }
    }

    /// Whether no step of `e` with `Int` can overflow, whatever `e` is.
    fn sums_fit(&mut self, e: ExprId, row: &mut Row) -> bool {
        let source: &hir::Body = self.body;
        match source.expr(e).kind {
            ExprKind::Lit(_) | ExprKind::Local(_) => true,
            ExprKind::Field { base, .. } => self.sums_fit(base, row),
            ExprKind::Unary(hir::UnOp::Not, a) => self.sums_fit(a, row),
            ExprKind::Logic(_, a, b) => self.sums_fit(a, row) && self.sums_fit(b, row),
            ExprKind::Binary(op, a, b) if op.is_comparison() => self.sums_fit(a, row) && self.sums_fit(b, row),
            ExprKind::Binary(..) => self.most(e, row).is_some(),
            ExprKind::If { cond, then, els } => {
                self.sums_fit(cond, row) && self.sums_fit(then, row) && els.is_none_or(|x| self.sums_fit(x, row))
            }
            ExprKind::Block { ref stmts, tail: Some(tail) } if stmts.is_empty() => self.sums_fit(tail, row),
            ExprKind::Call { receiver, ref args, .. } => {
                receiver.is_none_or(|r| self.sums_fit(r, row)) && args.iter().all(|a| self.sums_fit(a.1, row))
            }
            _ => false,
        }
    }
}
