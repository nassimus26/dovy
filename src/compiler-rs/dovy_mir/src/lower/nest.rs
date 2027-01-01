// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Loops inside a loop whose indices are proven once for all of them
//! (chapter 27.4).
//!
//! `affine.rs` tests before an innermost loop that its indices are in range.
//! Where such loops are short, a row of a table or the first passes of a
//! transform, the tests take as long as the loops. When the bound and the
//! indices of every loop inside `for v in ..` follow `v` or do not change
//! while it runs, the last index of all of them is that of the last turn of
//! `v`, or of the first when they go down with it: it is tested once, before
//! the loop over `v`, and that loop is written twice, one copy whose inner
//! loops have no tests, and the loop as `affine.rs` makes it for when the
//! test does not hold.
//!
//! Two lists that the loop makes trade places (`inplace.rs`) are both asked
//! to be as long as the longest index of either.

use dovy_hir as hir;
use dovy_hir::{ExprId, ExprKind, Stmt as HStmt};

use super::FnLower;
use super::affine::{Access, Steady, Sum, Test, View};
use crate::{BinOp, MTy, Num, Operand, Place, Rvalue, Terminator};

/// A list whose count holds while the loop runs.
#[derive(Clone, PartialEq)]
enum Whose {
    /// A variable, and the fields that lead from it to the list.
    One(hir::LocalId, Vec<usize>),
    /// Those that trade places.
    Trading,
}

/// `sum <= count`, for the lists of `of`: past the last index of an access.
struct Limit {
    of: Whose,
    sum: Sum,
}

/// What a loop asks before it runs its inner loops without tests.
pub(super) struct Nest {
    limits: Vec<Limit>,
    /// The accesses of the inner loops, by the call.
    calls: Vec<ExprId>,
}

/// A loop's body has at most this many expressions to be written twice, and
/// a sum adds up at most this many values.
const LARGEST: usize = 600;
const TERMS: i128 = 16;

impl FnLower<'_, '_> {
    /// What the loop over `v` of `body` asks, if it holds loops whose
    /// indices can all be proven before it. The lists it writes in place are
    /// known (`begin_in_place`).
    pub(super) fn nest(&mut self, v: hir::LocalId, body: ExprId) -> Option<Nest> {
        if self.nested || self.wrap {
            return None;
        }
        let mut lets = Vec::new();
        let mut loops = Vec::new();
        let mut size = 0;
        if !self.plain_nest(body, &mut lets, &mut loops, &mut size) || loops.is_empty() {
            return None;
        }
        let def = self.body.local(v);
        if def.mutable || def.boxed || self.cells[v.0 as usize] || self.locals[v.0 as usize].is_none() {
            return None;
        }
        let mut nest = Nest { limits: Vec::new(), calls: Vec::new() };
        for e in loops {
            let (var, end, more, plan) = match self.body.expr(e).kind {
                ExprKind::While { cond, body } => {
                    if self.small_loop(cond, body).is_some() {
                        return None;
                    }
                    let Some(c) = self.counted_while(cond, body) else { continue };
                    (c.var, c.end, c.wide.map_or(0, |w| 1 - i128::from(w.0)), c.plan)
                }
                ExprKind::ForRange { var, start, end, inclusive, body } => {
                    let plan = self.affine_plan(var, Some(start), end, body, None, inclusive);
                    (var, end, i128::from(inclusive), plan)
                }
                _ => continue,
            };
            for a in &plan {
                let limit = self.limit(a, (var, end, more), v, body, &lets)?;
                nest.limits.push(limit);
                nest.calls.push(a.call);
            }
        }
        if nest.calls.is_empty() {
            return None;
        }
        // Of two limits of one list, the further one says the other.
        let mut kept: Vec<Limit> = Vec::new();
        for x in nest.limits {
            if kept.iter().any(|y| y.of == x.of && self.sum_span(&y.sum.less(&x.sum)).0 >= 0) {
                continue;
            }
            kept.retain(|y| y.of != x.of || self.sum_span(&x.sum.less(&y.sum)).0 < 0);
            kept.push(x);
        }
        nest.limits = kept;
        Some(nest)
    }

    /// What the access `a` of a loop over `var` up to `end` (and `more`)
    /// asks of its list, in the turns of a loop over `v` around it, whose
    /// `body` declares and assigns `lets`.
    fn limit(
        &mut self,
        a: &Access,
        (var, end, more): (hir::LocalId, ExprId, i128),
        v: hir::LocalId,
        body: ExprId,
        lets: &[hir::LocalId],
    ) -> Option<Limit> {
        let base = a.plain_base()?;
        if a.row.is_some() || self.int_span(var).0 + self.ahead(base, None).0 < 0 {
            return None;
        }
        let path = a.path.clone().unwrap_or_default();
        let of = if self.alone.contains(&a.list) {
            Whose::Trading
        } else if self.in_place_block(a.list).is_some()
            || self.unchanged(a.list, v, lets)
            || (a.path.is_none() && self.steady_list(a.list, body))
        {
            Whose::One(a.list, path)
        } else {
            return None;
        };
        let mut sum = Sum { parts: Vec::new(), plus: more + i128::from(a.lanes.unwrap_or(1)) - 1 };
        if let Some(b) = base {
            if !b.small_literals() {
                return None;
            }
            sum.add(b, 1);
        }
        // The bound, read before the inner loop: a sum of what does not
        // change in the loop around it, and of `v`.
        let view = View { body: self.body, args: None };
        self.loop_lets.clear();
        self.through.clear();
        let end = self.lin(view, end, var, &[], 0)?.steady()?;
        if !end.small_literals() {
            return None;
        }
        sum.add(&end, 1);
        let holds = sum.parts.iter().all(|(e, _)| self.holds_for(e, v, lets, true));
        (holds && sum.parts.iter().map(|p| p.1.abs()).sum::<i128>() <= TERMS).then_some(Limit { of, sum })
    }

    /// Whether the steady value `e` of an inner loop is the same in every
    /// turn of the loop over `v`, or is `v`, when that is asked.
    fn holds_for(&self, e: &Steady, v: hir::LocalId, lets: &[hir::LocalId], or_v: bool) -> bool {
        match e {
            Steady::Lit(_) => true,
            Steady::Var(l, path) => (or_v && *l == v && path.is_empty()) || self.unchanged(*l, v, lets),
            Steady::Bin(_, a, b) => self.holds_for(a, v, lets, false) && self.holds_for(b, v, lets, false),
        }
    }

    /// The test before the loop over `v`, whose value in the first turn is
    /// `first` and in the last `last`, which lie in `ends`; the loop has a
    /// turn to run, or nothing it asks matters.
    pub(super) fn nest_test(&mut self, nest: &Nest, v: hir::LocalId, first: Operand, last: Operand) -> Operand {
        let int = Num::Int { bits: 64, signed: true };
        let site = self.l.program.add_data(Vec::new());
        let ok = self.int(1, MTy::I8);
        let mut test = Test::new(ok);
        let v_in = self.int_span(v);
        let mut counts: Vec<(Whose, Vec<Operand>)> = Vec::new();
        for limit in &nest.limits {
            let mut sum = self.int(limit.sum.plus as i64, MTy::I64);
            for (e, times) in &limit.sum.parts {
                let x = if *e == Steady::Var(v, Vec::new()) {
                    let end = if *times > 0 { last } else { first };
                    // Its last value is one it has, when it has any.
                    self.small(end, v_in, &mut test);
                    end
                } else {
                    self.exact(e, &mut test).0
                };
                let times = self.int(*times as i64, MTy::I64);
                let x = self.compute(MTy::I64, Rvalue::Bin(BinOp::MulWrap, int, x, times, site));
                sum = self.compute(MTy::I64, Rvalue::Bin(BinOp::AddWrap, int, sum, x, site));
            }
            if !counts.iter().any(|c| c.0 == limit.of) {
                let of = match &limit.of {
                    Whose::One(l, path) => {
                        let known = if path.is_empty() { self.list_counts.get(l).cloned() } else { None };
                        let n = match known {
                            Some(n) => n,
                            None => {
                                let at = self.path_place(*l, path);
                                self.count_at(at)
                            }
                        };
                        vec![n]
                    }
                    Whose::Trading => {
                        let places: Vec<Place> = self.alone.clone().iter().filter_map(|l| self.var_place(*l)).collect();
                        places.into_iter().map(|at| self.count_at(at)).collect()
                    }
                };
                counts.push((limit.of.clone(), of));
            }
            let of = counts.iter().find(|c| c.0 == limit.of).expect("read above").1.clone();
            for n in of {
                self.holds(Rvalue::Bin(BinOp::Le, int, sum, n, site), &mut test);
            }
        }
        test.ok
    }

    fn count_at(&mut self, at: Place) -> Operand {
        let block = self.compute(MTy::Ptr, Rvalue::Use(Operand::Copy(at)));
        let n = self.list_len(block);
        self.compute(MTy::I64, Rvalue::Use(n))
    }

    /// `write` twice: with the inner loops of `nest` without tests where
    /// `ok` holds, and as it is.
    pub(super) fn nest_twice(&mut self, nest: Nest, ok: Operand, write: &mut dyn FnMut(&mut Self)) {
        let (fast, slow, done) = (self.new_block(), self.new_block(), self.new_block());
        self.term_to(Terminator::Branch { cond: ok, then: fast, els: slow }, fast);
        self.nested = true;
        let outer = std::mem::replace(&mut self.trusted, nest.calls);
        write(self);
        self.trusted = outer;
        self.term_to(Terminator::Goto(done), slow);
        write(self);
        self.nested = false;
        self.term_to(Terminator::Goto(done), done);
    }

    /// Whether every access of `plan` was proven before a loop around it.
    pub(super) fn trusts(&self, plan: &[Access]) -> bool {
        !self.trusted.is_empty() && plan.iter().all(|a| self.trusted.contains(&a.call))
    }

    /// Whether `e` is code that a loop can hold twice, loops included.
    /// Collects what it declares and assigns, and its loops.
    fn plain_nest(&self, e: ExprId, lets: &mut Vec<hir::LocalId>, loops: &mut Vec<ExprId>, size: &mut usize) -> bool {
        *size += 1;
        if *size > LARGEST {
            return false;
        }
        match &self.body.expr(e).kind {
            ExprKind::Lit(_)
            | ExprKind::Local(_)
            | ExprKind::Break(0)
            | ExprKind::Continue(0)
            | ExprKind::Unary(..)
            | ExprKind::Lift(_)
            | ExprKind::NonNull(_)
            | ExprKind::Cast { .. }
            | ExprKind::IsNull { .. }
            | ExprKind::Field { .. }
            | ExprKind::Binary(..)
            | ExprKind::Logic(..)
            | ExprKind::Elvis { .. }
            | ExprKind::If { .. }
            | ExprKind::Builtin(..)
            | ExprKind::New { .. }
            | ExprKind::ListLit(_) => {}
            ExprKind::While { .. } => loops.push(e),
            ExprKind::ForRange { var, .. } => {
                lets.push(*var);
                loops.push(e);
            }
            ExprKind::Call { func, receiver, args, defaults, .. } => {
                if !defaults.is_empty() {
                    return false;
                }
                let def = self.l.hir.func(*func);
                for (at, a) in args {
                    if def.params.get(*at).is_none_or(|p| p.inout) {
                        lets.extend(self.root_local(*a));
                    }
                }
                if matches!(def.kind, hir::FuncKind::Method { mutates: true, .. } | hir::FuncKind::Trait { .. }) {
                    lets.extend(receiver.and_then(|r| self.root_local(r)));
                }
            }
            ExprKind::Block { stmts, .. } => {
                for s in stmts {
                    match s {
                        HStmt::Let { local, .. } => lets.push(*local),
                        HStmt::Assign { target, .. } | HStmt::CompoundAssign { target, .. } => {
                            lets.extend(self.root_local(*target));
                        }
                        HStmt::Expr(_) => {}
                        HStmt::Use { .. } => return false,
                    }
                }
            }
            _ => return false,
        }
        hir::expr_children(self.body, e).into_iter().all(|c| self.plain_nest(c, lets, loops, size))
    }
}
