// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Arithmetic on the elements of a list that cannot overflow (chapter 27.4).
//!
//! `range` finds the range of the elements of a local list and of the
//! function's `Int` variables from its source. What is computed from them
//! in MIR, in the lambdas that a joined `map` and `filter` run included,
//! has a range too: one interval for each whole `Int` local, which covers
//! every value it is ever given, whatever the path. A sum, difference or
//! product whose exact result is always an `Int` needs no check
//! ([`crate::PROVED`]), and a loop whose only effect was that it might
//! fail can go.
//!
//! Only functions that read elements with a range are looked at.

use std::collections::BTreeMap;

use dovy_hir as hir;

use super::FnLower;
use super::range::{ALL, Range, binary, join};
use crate::{Base, BinOp, Const, LIST_ELEMS, LIST_LEN, LocalId, MTy, Num, Operand, Place, Rvalue, Stmt, Terminator};

const INT: Num = Num::Int { bits: 64, signed: true };

/// How often the ranges are made narrower again, at most.
const DOWN: usize = 16;

/// What is known of the `Int` locals: `None` until one is given a value.
struct Known<'f> {
    func: &'f crate::Function,
    locals: Vec<Option<Range>>,
}

impl Known<'_> {
    fn place(&self, p: Place) -> Option<Range> {
        match p.base {
            Base::Local(l) if p.ty == MTy::I64 && self.func.locals[l.0 as usize] == MTy::I64 => {
                self.locals[l.0 as usize]
            }
            Base::Deref(l) if p.ty == MTy::I64 && p.offset == LIST_ELEMS => {
                Some(self.func.elem_ranges.get(&l).copied().unwrap_or(ALL))
            }
            Base::Deref(l) if p.ty == MTy::I64 && p.offset == LIST_LEN && self.func.list_blocks.contains(&l) => {
                Some((0, 1 << 56))
            }
            _ => Some(ALL),
        }
    }

    fn operand(&self, o: &Operand) -> Option<Range> {
        match *o {
            Operand::Copy(p) => self.place(p),
            Operand::Const(Const::Int(v, MTy::I64)) => Some((v, v)),
            _ => Some(ALL),
        }
    }

    fn value(&self, v: &Rvalue) -> Option<Range> {
        match v {
            Rvalue::Use(o) => self.operand(o),
            Rvalue::Bin(op, INT, a, b, _) => {
                let (x, y) = (self.operand(a)?, self.operand(b)?);
                let op = match op {
                    BinOp::Add => hir::BinOp::Add,
                    BinOp::Sub => hir::BinOp::Sub,
                    BinOp::Mul => hir::BinOp::Mul,
                    BinOp::Div => hir::BinOp::Div,
                    BinOp::Rem => hir::BinOp::Rem,
                    _ => return Some(ALL),
                };
                Some(binary(op, x, y))
            }
            _ => Some(ALL),
        }
    }
}

/// Whether the result of `op` on any two values of `a` and `b` is an `Int`:
/// an interval cut at an end of `Int` may have gone past it.
fn fits(op: BinOp, a: Range, b: Range) -> bool {
    let op = match op {
        BinOp::Add => hir::BinOp::Add,
        BinOp::Sub => hir::BinOp::Sub,
        BinOp::Mul => hir::BinOp::Mul,
        _ => return false,
    };
    let (lo, hi) = binary(op, a, b);
    lo > i64::MIN && hi < i64::MAX
}

impl FnLower<'_, '_> {
    /// Leave out the overflow checks of the function that the ranges of its
    /// lists' elements and of its variables show can never fail.
    pub(super) fn settle_sums(&mut self) {
        if self.func.elem_ranges.is_empty() {
            return;
        }
        // The variables of the source, where each has a local of its own.
        let found: Vec<(hir::LocalId, Range)> = self.numbers().map_or_else(Vec::new, |n| n.held());
        let mut given: BTreeMap<LocalId, Range> = BTreeMap::new();
        for (v, r) in found {
            if let Some(Place { base: Base::Local(l), ty: MTy::I64, .. }) = self.var_place(v) {
                given.insert(l, r);
            }
        }
        let func = &self.func;
        let mut known = Known { func, locals: vec![None; func.locals.len()] };
        for p in &func.params {
            known.locals[p.0 as usize] = Some(ALL);
        }
        // What is written other than by an assignment of the whole `Int`.
        let mut sets: Vec<(usize, &Rvalue)> = Vec::new();
        let addressed = |o: &Operand| match o {
            Operand::Addr(Place { base: Base::Local(l), .. }) => Some(l.0 as usize),
            _ => None,
        };
        let mut any: Vec<usize> = Vec::new();
        for b in &func.blocks {
            for s in &b.stmts {
                match &s.kind {
                    Stmt::Assign(p, v) => {
                        if let Base::Local(l) = p.base {
                            let whole = p.offset == 0 && p.ty == MTy::I64;
                            if whole && func.locals[l.0 as usize] == MTy::I64 {
                                sets.push((l.0 as usize, v));
                            } else {
                                any.push(l.0 as usize);
                            }
                        }
                        match v {
                            Rvalue::Use(o) | Rvalue::Splat(o) | Rvalue::Un(_, _, o, _) => any.extend(addressed(o)),
                            Rvalue::Cast { value, .. } => any.extend(addressed(value)),
                            Rvalue::Bin(_, _, a, b, _) | Rvalue::Offset(a, b, _) => {
                                any.extend([a, b].into_iter().filter_map(addressed));
                            }
                            Rvalue::Fma(_, a, b, c) | Rvalue::Select(_, a, b, c) => {
                                any.extend([a, b, c].into_iter().filter_map(addressed));
                            }
                        }
                    }
                    Stmt::Copy { dst, src } => {
                        for p in [dst, src] {
                            if let Base::Local(l) = p.base {
                                any.push(l.0 as usize);
                            }
                        }
                    }
                    Stmt::Call { dest, args, .. } => {
                        if let Some(Place { base: Base::Local(l), .. }) = dest
                            && !self.computed_again.contains(l)
                        {
                            any.push(l.0 as usize);
                        }
                        any.extend(args.iter().filter_map(addressed));
                    }
                }
            }
            if let Terminator::Branch { cond, .. } = &b.term {
                any.extend(addressed(cond));
            }
        }
        for l in any {
            known.locals[l] = Some(ALL);
        }
        for (l, r) in &given {
            if known.locals[l.0 as usize].is_none() {
                known.locals[l.0 as usize] = Some(*r);
            }
        }
        sets.retain(|(l, _)| known.locals[*l].is_none());
        // Upward until nothing changes; what still moves after a few rounds
        // may be anything.
        let mut round = 0;
        loop {
            let mut changed = false;
            for (l, v) in &sets {
                let old = known.locals[*l];
                let now = join(old, known.value(v));
                if now != old {
                    known.locals[*l] = if round < 4 { now } else { Some(ALL) };
                    changed = true;
                }
            }
            if !changed {
                break;
            }
            round += 1;
        }
        // Downward from there: what a value is made of bounds it again,
        // like the remainder a loop keeps its sum below. Each turn holds
        // for every value the one before it holds for.
        for _ in 0..DOWN {
            let mut next = known.locals.clone();
            for (l, _) in &sets {
                next[*l] = None;
            }
            for (l, v) in &sets {
                next[*l] = join(next[*l], known.value(v));
            }
            if next == known.locals {
                break;
            }
            known.locals = next;
        }
        let mut proved: Vec<(usize, usize)> = Vec::new();
        for (i, b) in func.blocks.iter().enumerate() {
            for (k, s) in b.stmts.iter().enumerate() {
                if let Stmt::Assign(_, Rvalue::Bin(op, INT, x, y, _)) = &s.kind
                    && let (Some(x), Some(y)) = (known.operand(x), known.operand(y))
                    && fits(*op, x, y)
                {
                    proved.push((i, k));
                }
            }
        }
        for (i, k) in proved {
            if let Stmt::Assign(_, Rvalue::Bin(.., site)) = &mut self.func.blocks[i].stmts[k].kind {
                *site = crate::PROVED;
            }
        }
    }
}
