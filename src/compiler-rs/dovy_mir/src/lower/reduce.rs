// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! `for x in xs { sum += term }` over integers, the same sum written as a
//! chain (`xs.sumOf { term }`) and `for i in a..<b { sum += term }` over
//! `xs[i]`, vectorized with their checks kept (chapters 14.5 and 27.4).
//!
//! Each operation fails on overflow, at the element where a product or
//! the running sum leaves the range of its type, so the additions cannot
//! simply be reordered. The loop runs over blocks of 2^12 elements
//! instead. One pass computes a block's sum with wrapping operations and
//! whether all its elements are small enough that nothing in the block
//! could have left the range, with operations every vector unit has (add
//! and or). When they are and the sum before the block is at most a
//! quarter of the type's range, the wrapped sum is exact. Otherwise the
//! block runs again element by element as written, which fails at the same
//! element and with the same message.
//!
//! The term is the element, a wider integer made of it (`Int(x)`),
//! integer literals, and sums, differences and products of those. How
//! small the elements must be follows from the term: below 2^50 in size
//! for `sum += x` on `Int`, below 2^24 for `sum += x * x`, and nothing to
//! test for `sum += Int(x)` over a `List<i32>`. In a loop over indices
//! the elements are `xs[i]` of one or several lists, and a block also
//! takes the checked way when one of its indices is outside one of them.

use dovy_hir as hir;
use dovy_hir::{ExprId, ExprKind, FuncKind, Ty};

use super::rc::at;
use super::{FnLower, Val};
use crate::{BinOp, MTy, Num, Operand, Place, Rvalue, Site, Terminator};

/// Elements per block: 2^12.
const BLOCK_BITS: u32 = 12;
/// The most nodes a term may have, and the most lists it may read.
const TERM_SIZE: usize = 24;
const LISTS: usize = 4;

/// What is added at each step.
#[derive(Debug, Clone)]
enum Term {
    /// The element of list `.0`, converted to the sum's type when it is
    /// narrower.
    Elem(usize),
    Const(i128),
    Bin(BinOp, Box<Term>, Box<Term>),
}

impl Term {
    fn size(&self) -> usize {
        match self {
            Term::Bin(_, a, b) => 1 + a.size() + b.size(),
            _ => 1,
        }
    }

    /// The term with `inner` in place of the element.
    fn of(&self, inner: &Term) -> Term {
        match self {
            Term::Elem(_) => inner.clone(),
            Term::Const(c) => Term::Const(*c),
            Term::Bin(op, a, b) => Term::Bin(*op, Box::new(a.of(inner)), Box::new(b.of(inner))),
        }
    }

    /// The least and greatest value of the term when the element of list
    /// `k` is in `elems[k]`, or `None` if it or a part of it can leave
    /// `[lo, hi]`, the range of the sum's type.
    fn range(&self, elems: &[(i128, i128)], lo: i128, hi: i128) -> Option<(i128, i128)> {
        let r = match self {
            Term::Elem(k) => elems[*k],
            Term::Const(c) => (*c, *c),
            Term::Bin(op, a, b) => {
                let (a, b) = (a.range(elems, lo, hi)?, b.range(elems, lo, hi)?);
                match op {
                    BinOp::AddWrap => (a.0 + b.0, a.1 + b.1),
                    BinOp::SubWrap => (a.0 - b.1, a.1 - b.0),
                    _ => {
                        let all = [a.0 * b.0, a.0 * b.1, a.1 * b.0, a.1 * b.1];
                        (*all.iter().min().unwrap(), *all.iter().max().unwrap())
                    }
                }
            }
        };
        (r.0 >= lo && r.1 <= hi).then_some(r)
    }
}

/// Where a term's elements come from.
#[derive(Clone, Copy)]
enum Over {
    /// The variable of `for x in list`, or a lambda's parameter: the
    /// element of the one list, of this type.
    Element(hir::LocalId, Ty),
    /// The variable of `for i in a..<b`: the elements are `list[i]`.
    Index(hir::LocalId),
}

/// A sum that can be computed by blocks.
struct Plan {
    term: Term,
    /// `Some(b)`: the elements must be in [-2^b, 2^b), or [0, 2^b) when
    /// unsigned and at least 2^b wide, for a block's wrapped sum to be
    /// exact.
    test: Option<u32>,
    /// The sum's type.
    num: Num,
    /// The element type of each list the term reads.
    elems: Vec<Ty>,
}

/// What a blocked loop runs over.
enum Span {
    /// Every element of the list.
    List(ExprId),
    /// The indices from `.0` up to `.1`, in the lists held by the locals.
    Range(Operand, Operand, Vec<hir::LocalId>),
}

/// The term of one step as the source wrote it, with its checks: given
/// the index and the lists, the value and the site of the addition.
type Step<'a, 'b, 'c> = dyn FnMut(&mut FnLower<'b, 'c>, Place, &[Operand]) -> (Operand, Site) + 'a;

impl<'b, 'c> FnLower<'b, 'c> {
    /// The loop `for var in list { acc += term }` as blocks, when that is
    /// its whole body, `acc` is an `Int` or `i32` variable and the term is
    /// one this module computes. `false` otherwise, having emitted nothing.
    pub(super) fn int_sum_loop(&mut self, var: hir::LocalId, list: ExprId, body: ExprId) -> bool {
        let Some((acc, value)) = self.sum_step(body) else { return false };
        let acc_ty = self.body.local(acc).ty;
        let Some(elem_ty) = self.l.list_elem(self.ty(list)) else { return false };
        let mut lists = Vec::new();
        let Some(term) = self.sum_term(value, Over::Element(var, elem_ty), acc_ty, &mut lists) else { return false };
        let Some(plan) = self.sum_plan(term, acc_ty, vec![elem_ty]) else { return false };
        let Some(acc_place) = self.sum_variable(acc, var) else { return false };
        let Some(var_local) = self.locals[var.0 as usize] else { return false };
        let site = self.site(value);
        let ty = plan.num.mty();
        let from = Operand::Copy(acc_place);
        let s = self.sum_blocks(Span::List(list), &plan, from, &mut |f, j, lists| {
            if let Some(p) = f.elem_place(lists[0], Operand::Copy(j), elem_ty) {
                let lty = f.func.locals[var_local.0 as usize];
                f.store(Place::local(var_local, lty), at(p));
            }
            let v = f.expr(value);
            (f.op(v, ty), site)
        });
        self.store(acc_place, at(s));
        true
    }

    /// The loop `for var in start..<end { acc += term }` as blocks, when
    /// that is its whole body and the term is made of `list[var]` for
    /// lists the function holds in variables. `false` otherwise, having
    /// emitted nothing.
    pub(super) fn int_sum_range(&mut self, var: hir::LocalId, start: ExprId, end: ExprId, body: ExprId) -> bool {
        let Some((acc, value)) = self.sum_step(body) else { return false };
        let acc_ty = self.body.local(acc).ty;
        if self.ty(start) != Ty::INT || self.local_tys[var.0 as usize] != Ty::INT {
            return false;
        }
        let mut lists = Vec::new();
        let Some(term) = self.sum_term(value, Over::Index(var), acc_ty, &mut lists) else { return false };
        if lists.is_empty() {
            return false;
        }
        let elems: Vec<Ty> = lists.iter().filter_map(|l| self.l.list_elem(self.local_tys[l.0 as usize])).collect();
        if elems.len() != lists.len() || lists.iter().any(|l| *l == acc || self.var_place(*l).is_none()) {
            return false;
        }
        let Some(plan) = self.sum_plan(term, acc_ty, elems) else { return false };
        let Some(acc_place) = self.sum_variable(acc, var) else { return false };
        let Some(var_local) = self.locals[var.0 as usize] else { return false };
        let site = self.site(value);
        let ty = plan.num.mty();
        // The ends once, in order, as `for` evaluates them.
        let vals = self.eval_list(&[start, end]);
        let first = self.op(vals[0], MTy::I64);
        let first = self.compute(MTy::I64, Rvalue::Use(first));
        let last = self.op(vals[1], MTy::I64);
        let last = self.compute(MTy::I64, Rvalue::Use(last));
        let from = Operand::Copy(acc_place);
        let s = self.sum_blocks(Span::Range(first, last, lists), &plan, from, &mut |f, j, _| {
            f.assign(Place::local(var_local, MTy::I64), Rvalue::Use(Operand::Copy(j)));
            let v = f.expr(value);
            (f.op(v, ty), site)
        });
        self.store(acc_place, at(s));
        true
    }

    /// `source.map(f)...sum()` or `.sumOf(f)`, the call `e`, by blocks: the
    /// lambdas in the order they apply, each a term of its parameter.
    /// `None`, having emitted nothing, when it is not such a sum.
    pub(super) fn sum_chain(&mut self, e: ExprId, source: ExprId, lambdas: &[ExprId]) -> Option<Val> {
        let acc_ty = self.ty(e);
        let elem_ty = self.l.list_elem(self.ty(source))?;
        let mut term = Term::Elem(0);
        let mut input = elem_ty;
        let mut lists = Vec::new();
        for &f in lambdas {
            let ExprKind::Lambda { params, body, .. } = &self.body.expr(f).kind else { return None };
            let [p] = params.as_slice() else { return None };
            if self.local_tys[p.0 as usize] != input || self.body.local(*p).boxed {
                return None;
            }
            term = self.sum_term(*body, Over::Element(*p, input), acc_ty, &mut lists)?.of(&term);
            input = acc_ty;
        }
        if input != acc_ty {
            return None;
        }
        let plan = self.sum_plan(term, acc_ty, vec![elem_ty])?;
        let ty = plan.num.mty();
        let mut places = Vec::new();
        for &f in lambdas {
            self.give_lambda_locals(f);
            places.push(self.temp(ty));
        }
        let site = self.l.program.add_data(Vec::new());
        let zero = self.int(0, ty);
        let s = self.sum_blocks(Span::List(source), &plan, zero, &mut |f, j, lists| {
            let mut current = f.elem_place(lists[0], Operand::Copy(j), elem_ty).expect("an integer takes space");
            for (&lambda, &place) in lambdas.iter().zip(&places) {
                let v = f.apply(lambda, &[current]);
                let v = f.op(v, ty);
                f.assign(place, Rvalue::Use(v));
                current = place;
            }
            (Operand::Copy(current), site)
        });
        Some(Val::Op(Operand::Copy(s)))
    }

    /// Where the sum's variable is, when the loop may keep the sum in a
    /// temporary until it ends. An `inout` variable could be read by a
    /// caller that catches the failure, which must see every sum before
    /// it; a local cannot.
    fn sum_variable(&mut self, acc: hir::LocalId, var: hir::LocalId) -> Option<Place> {
        let i = acc.0 as usize;
        let def = self.body.local(acc);
        if self.cells[i] || def.boxed || def.inout || self.by_ref(acc) || self.locals[i].is_none() || acc == var {
            return None;
        }
        self.var_place(acc)
    }

    /// How the sum of `term` over elements of the types `elems` is
    /// computed by blocks in `acc_ty`, if it can be.
    fn sum_plan(&self, term: Term, acc_ty: Ty, elems: Vec<Ty>) -> Option<Plan> {
        let Ty::Int(_) = acc_ty else { return None };
        let num = self.l.num(acc_ty);
        let Num::Int { bits, signed: true } = num else { return None };
        if !matches!(bits, 32 | 64) || term.size() > TERM_SIZE {
            return None;
        }
        // The values each list's elements can have, and with `Some(b)`
        // the values they have when they pass the test for `b`.
        let mut shapes = Vec::new();
        for &t in &elems {
            let (Ty::Int(_), Num::Int { bits, signed }) = (t, self.l.num(t)) else { return None };
            shapes.push((u32::from(bits), signed));
        }
        let ranges = |test: Option<u32>| -> Vec<(i128, i128)> {
            shapes
                .iter()
                .map(|&(bits, signed)| {
                    let natural = match signed {
                        true => (-(1i128 << (bits - 1)), (1i128 << (bits - 1)) - 1),
                        false => (0, (1i128 << bits) - 1),
                    };
                    match test {
                        Some(b) if Self::tested(bits, signed, b) => {
                            (if signed { -(1i128 << b) } else { 0 }, (1i128 << b) - 1)
                        }
                        _ => natural,
                    }
                })
                .collect()
        };
        // The term of every step within 2^(bits - 14) and the sum before
        // a block within 2^(bits - 2): every running sum in the block is
        // inside the type. The elements are tested against the widest
        // range that keeps the term there.
        let (lo, hi) = (-(1i128 << (bits - 1)), (1i128 << (bits - 1)) - 1);
        let limit = 1i128 << (u32::from(bits) - 2 - BLOCK_BITS);
        let fits = |test: Option<u32>| {
            term.range(&ranges(test), lo, hi).is_some_and(|(least, most)| least >= -limit && most < limit)
        };
        let test = match fits(None) {
            true => None,
            false => Some((4..=62).rev().find(|b| fits(Some(*b)))?),
        };
        Some(Plan { term, test, num, elems })
    }

    /// Whether elements of `bits` bits are tested at all for `b`: when
    /// the type holds values outside [-2^b, 2^b).
    fn tested(bits: u32, signed: bool, b: u32) -> bool {
        b + u32::from(signed) < bits
    }

    /// The sum of the plan's term over `span`, starting at `from`: the
    /// temporary that holds it after the loop.
    fn sum_blocks(&mut self, span: Span, plan: &Plan, from: Operand, step: &mut Step<'_, 'b, 'c>) -> Place {
        let Plan { term, test, num, elems } = plan;
        let (test, num) = (*test, *num);
        let Num::Int { bits, .. } = num else { unreachable!("planned for integers") };
        let ty = num.mty();
        let index = Num::Int { bits: 64, signed: true };
        let offset = Num::Int { bits: 64, signed: false };
        let unsigned = Num::Int { bits, signed: false };
        let byte = Num::Int { bits: 8, signed: false };
        let plain = self.l.program.add_data(Vec::new());
        // The lists, where the indices start, where they end, and for a
        // range whether each index is in every list.
        let mut lists: Vec<Operand> = Vec::new();
        let (first, n, ranged) = match span {
            Span::List(list) => {
                // The list as `for` takes it: its own reference, unless it
                // is a parameter the function never reassigns.
                let lt = self.ty(list);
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
                lists.push(Operand::Copy(snap));
                let n = self.list_len(Operand::Copy(snap));
                (self.int(0, MTy::I64), self.compute(MTy::I64, Rvalue::Use(n)), false)
            }
            Span::Range(first, last, locals) => {
                // The variables keep the lists for the whole loop, which
                // assigns to none of them.
                for l in locals {
                    let p = self.var_place(l).expect("a list variable has a place");
                    let snap = self.temp(MTy::Ptr);
                    self.assign(snap, Rvalue::Use(Operand::Copy(p)));
                    lists.push(Operand::Copy(snap));
                }
                (first, last, true)
            }
        };
        let counts: Vec<Operand> = match ranged {
            true => lists
                .clone()
                .into_iter()
                .map(|l| {
                    let n = self.list_len(l);
                    self.compute(MTy::I64, Rvalue::Use(n))
                })
                .collect(),
            false => Vec::new(),
        };
        let s = self.temp(ty);
        self.assign(s, Rvalue::Use(from));
        let start = self.temp(MTy::I64);
        self.assign(start, Rvalue::Use(first));
        let (head, block_b, exit) = (self.new_block(), self.new_block(), self.new_block());
        self.term_to(Terminator::Goto(head), head);
        let more = self.compute(MTy::I8, Rvalue::Bin(BinOp::Lt, index, Operand::Copy(start), n, plain));
        self.term_to(Terminator::Branch { cond: more, then: block_b, els: exit }, block_b);
        self.poll();
        // end = start + min(BLOCK, n - start); the difference of two `Int`
        // is taken as an unsigned number, which holds it.
        let left = self.compute(MTy::I64, Rvalue::Bin(BinOp::SubWrap, offset, n, Operand::Copy(start), plain));
        let size = self.temp(MTy::I64);
        let b = self.int(1 << BLOCK_BITS, MTy::I64);
        self.assign(size, Rvalue::Use(b));
        let (short, sized) = (self.new_block(), self.new_block());
        let fewer = self.compute(MTy::I8, Rvalue::Bin(BinOp::Lt, offset, left, b, plain));
        self.term_to(Terminator::Branch { cond: fewer, then: short, els: sized }, short);
        self.assign(size, Rvalue::Use(left));
        self.term_to(Terminator::Goto(sized), sized);
        let end = self
            .compute(MTy::I64, Rvalue::Bin(BinOp::AddWrap, index, Operand::Copy(start), Operand::Copy(size), plain));
        let (t, j) = (self.temp(ty), self.temp(MTy::I64));
        let (slow, next) = (self.new_block(), self.new_block());
        if ranged {
            // Every index of the block inside every list, or the block
            // takes the checked way, which fails at the index that is not.
            let zero = self.int(0, MTy::I64);
            let mut inside = self.compute(MTy::I8, Rvalue::Bin(BinOp::Ge, index, Operand::Copy(start), zero, plain));
            for &count in &counts {
                let within = self.compute(MTy::I8, Rvalue::Bin(BinOp::Le, index, end, count, plain));
                inside = self.compute(MTy::I8, Rvalue::Bin(BinOp::And, byte, inside, within, plain));
            }
            let scan = self.new_block();
            self.term_to(Terminator::Branch { cond: inside, then: scan, els: slow }, scan);
        }
        // One pass: the wrapped sum, and whether every element is in the
        // tested range: every `x + 2^b` below 2^(b + 1), so their or is
        // too (an unsigned `x` below 2^b itself).
        let zero = self.int(0, ty);
        self.assign(t, Rvalue::Use(zero));
        let mut wide: Vec<Option<Place>> = Vec::new();
        for &e in elems {
            let (Num::Int { bits, signed }, Some(b)) = (self.l.num(e), test) else {
                wide.push(None);
                continue;
            };
            if !Self::tested(u32::from(bits), signed, b) {
                wide.push(None);
                continue;
            }
            let w = self.temp(self.l.num(e).mty());
            let zero = self.int(0, w.ty);
            self.assign(w, Rvalue::Use(zero));
            wide.push(Some(w));
        }
        self.assign(j, Rvalue::Use(Operand::Copy(start)));
        let (scan, scan_b, scanned) = (self.new_block(), self.new_block(), self.new_block());
        self.term_to(Terminator::Goto(scan), scan);
        let go = self.compute(MTy::I8, Rvalue::Bin(BinOp::Lt, index, Operand::Copy(j), end, plain));
        self.term_to(Terminator::Branch { cond: go, then: scan_b, els: scanned }, scan_b);
        let mut values = Vec::new();
        for (k, &e) in elems.iter().enumerate() {
            let elem_num = self.l.num(e);
            let Num::Int { bits: elem_bits, signed } = elem_num else { unreachable!("planned for integers") };
            let elem_unsigned = Num::Int { bits: elem_bits, signed: false };
            let p = self.elem_place(lists[k], Operand::Copy(j), e).expect("an integer takes space");
            let x = self.compute(p.ty, Rvalue::Use(Operand::Copy(p)));
            if let (Some(w), Some(b)) = (wide[k], test) {
                let seen = match signed {
                    true => {
                        let bias = self.int(1 << b, p.ty);
                        self.compute(p.ty, Rvalue::Bin(BinOp::AddWrap, elem_unsigned, x, bias, plain))
                    }
                    false => x,
                };
                self.assign(w, Rvalue::Bin(BinOp::Or, elem_unsigned, Operand::Copy(w), seen, plain));
            }
            values.push(match elem_num == num {
                true => x,
                // To a wider type: it cannot fail.
                false => self.compute(ty, Rvalue::Cast { from: elem_num, to: num, value: x, site: plain }),
            });
        }
        let add = self.term_value(term, &values, num, plain);
        self.assign(t, Rvalue::Bin(BinOp::AddWrap, num, Operand::Copy(t), add, plain));
        let one = self.int(1, MTy::I64);
        self.assign(j, Rvalue::Bin(BinOp::AddWrap, index, Operand::Copy(j), one, plain));
        self.term_to(Terminator::Goto(scan), scanned);
        // The sum before the block in [-2^(bits - 2), 2^(bits - 2)].
        let quarter = 1i64 << (bits - 2);
        let bias = self.int(quarter, ty);
        let shifted = self.compute(ty, Rvalue::Bin(BinOp::AddWrap, unsigned, Operand::Copy(s), bias, plain));
        let twice = self.int(quarter << 1, ty);
        let mut ok = self.compute(MTy::I8, Rvalue::Bin(BinOp::Le, unsigned, shifted, twice, plain));
        for (k, &e) in elems.iter().enumerate() {
            let (Some(w), Some(b), Num::Int { bits: elem_bits, signed }) = (wide[k], test, self.l.num(e)) else {
                continue;
            };
            let elem_unsigned = Num::Int { bits: elem_bits, signed: false };
            let top = self.int(1 << (b + u32::from(signed)), w.ty);
            let narrow = self.compute(MTy::I8, Rvalue::Bin(BinOp::Lt, elem_unsigned, Operand::Copy(w), top, plain));
            ok = self.compute(MTy::I8, Rvalue::Bin(BinOp::And, byte, narrow, ok, plain));
        }
        let fast = self.new_block();
        self.term_to(Terminator::Branch { cond: ok, then: fast, els: slow }, fast);
        self.assign(s, Rvalue::Bin(BinOp::AddWrap, num, Operand::Copy(s), Operand::Copy(t), plain));
        self.term_to(Terminator::Goto(next), slow);
        // The block again, a step at a time, as written.
        self.assign(j, Rvalue::Use(Operand::Copy(start)));
        let (again, again_b, done) = (self.new_block(), self.new_block(), self.new_block());
        self.term_to(Terminator::Goto(again), again);
        let go = self.compute(MTy::I8, Rvalue::Bin(BinOp::Lt, index, Operand::Copy(j), end, plain));
        self.term_to(Terminator::Branch { cond: go, then: again_b, els: done }, again_b);
        let (v, site) = step(self, j, &lists);
        self.assign(s, Rvalue::Bin(BinOp::Add, num, Operand::Copy(s), v, site));
        let one = self.int(1, MTy::I64);
        self.assign(j, Rvalue::Bin(BinOp::AddWrap, index, Operand::Copy(j), one, plain));
        self.term_to(Terminator::Goto(again), done);
        self.term_to(Terminator::Goto(next), next);
        self.assign(start, Rvalue::Use(end));
        self.term_to(Terminator::Goto(head), exit);
        s
    }

    /// The term's value for the elements `xs`, already of the sum's type,
    /// with operations that wrap.
    fn term_value(&mut self, term: &Term, xs: &[Operand], num: Num, plain: Site) -> Operand {
        match term {
            Term::Elem(k) => xs[*k],
            Term::Const(c) => self.int(*c as i64, num.mty()),
            Term::Bin(op, a, b) => {
                let (a, b) = (self.term_value(a, xs, num, plain), self.term_value(b, xs, num, plain));
                self.compute(num.mty(), Rvalue::Bin(*op, num, a, b, plain))
            }
        }
    }

    /// `e` as a term, every part of it of type `acc`. `lists` gets the
    /// variables of the lists a term over indices reads.
    fn sum_term(&self, e: ExprId, over: Over, acc: Ty, lists: &mut Vec<hir::LocalId>) -> Option<Term> {
        if self.ty(e) != acc {
            return None;
        }
        match &self.body.expr(e).kind {
            // `Int(x)` of a narrower element, which holds every value of it.
            ExprKind::Builtin(hir::Builtin::Convert, args) if args.len() == 1 => {
                let (k, elem) = self.sum_element(args[0], over, lists)?;
                let (Num::Int { bits: to, .. }, Num::Int { bits: from, .. }) = (self.l.num(acc), self.l.num(elem))
                else {
                    return None;
                };
                (matches!(elem, Ty::Int(_)) && from < to).then_some(Term::Elem(k))
            }
            ExprKind::Lit(hir::Lit::Int(v)) => Some(Term::Const(*v)),
            // A lambda's body.
            ExprKind::Block { stmts, tail: Some(t) } if stmts.is_empty() => self.sum_term(*t, over, acc, lists),
            ExprKind::Binary(op, a, b) => {
                let op = match op {
                    hir::BinOp::Add => BinOp::AddWrap,
                    hir::BinOp::Sub => BinOp::SubWrap,
                    hir::BinOp::Mul => BinOp::MulWrap,
                    _ => return None,
                };
                let (a, b) = (self.sum_term(*a, over, acc, lists)?, self.sum_term(*b, over, acc, lists)?);
                Some(Term::Bin(op, Box::new(a), Box::new(b)))
            }
            _ => {
                let (k, elem) = self.sum_element(e, over, lists)?;
                (elem == acc).then_some(Term::Elem(k))
            }
        }
    }

    /// `e` as an element: which list's, and its type.
    fn sum_element(&self, e: ExprId, over: Over, lists: &mut Vec<hir::LocalId>) -> Option<(usize, Ty)> {
        let local = |e: ExprId| match self.body.expr(e).kind {
            ExprKind::Local(l) => Some(l),
            _ => None,
        };
        match over {
            Over::Element(var, ty) => (local(e)? == var).then_some((0, ty)),
            Over::Index(var) => {
                // `list[var]`, the prelude's `List.get`.
                let ExprKind::Call { func, receiver: Some(r), args, defaults, .. } = &self.body.expr(e).kind else {
                    return None;
                };
                let def = self.l.hir.func(*func);
                let FuncKind::Method { adt, .. } = def.kind else { return None };
                let [(_, index)] = args.as_slice() else { return None };
                if Some(adt) != self.l.hir.list
                    || def.name.rsplit('.').next() != Some("get")
                    || !defaults.is_empty()
                    || local(*index)? != var
                {
                    return None;
                }
                let list = local(*r)?;
                let i = list.0 as usize;
                let def = self.body.local(list);
                if self.cells[i] || def.boxed || def.inout || self.locals[i].is_none() {
                    return None;
                }
                let elem = self.l.list_elem(self.local_tys[i])?;
                let k = match lists.iter().position(|l| *l == list) {
                    Some(k) => k,
                    None if lists.len() < LISTS => {
                        lists.push(list);
                        lists.len() - 1
                    }
                    None => return None,
                };
                Some((k, elem))
            }
        }
    }

    /// `(acc, value)` when `body` is `acc += value` or `acc = acc + value`
    /// alone.
    fn sum_step(&self, body: ExprId) -> Option<(hir::LocalId, ExprId)> {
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
        Some((local(target)?, value))
    }
}
