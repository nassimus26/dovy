// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Counting loops whose integers stay small (chapter 27.4).
//!
//! In `while j < n { sum += 1.0 / f64((i + j) * (i + j + 1) / 2 + i + 1) * v[j]; j += 1 }`
//! every integer operation is checked, and a check that can fail in the
//! middle of a loop keeps the optimizer from computing several turns at
//! once. But the integers here are made of the loop's variable, of
//! variables the loop does not change and of literals, with `+`, `-`, `*`
//! and division by a literal: when the variables are all below a power of
//! two that the expressions themselves decide (2^31 here), no operation
//! of any turn can leave the range of `Int`. That is tested once, before
//! the loop, and the loop is written twice: one copy whose integer
//! operations are not checked, and the loop as written for when the test
//! does not hold, which fails where the program says.
//!
//! The loop is `while j < end { ...; j += 1 }` with `end` a variable, a
//! literal or the count of a list; its statements are `let`s and
//! assignments to floating-point variables; its expressions are the
//! integers above, `f64` arithmetic and conversions, elements of lists of
//! `f64`, and calls of functions whose whole body is such an expression
//! of their parameters, which are written in place in the unchecked copy.

use std::collections::HashMap;

use dovy_hir as hir;
use dovy_hir::{ExprId, ExprKind, FuncKind, Ty};

use super::{FnLower, Val};
use crate::{BinOp, Const, MTy, Num, Operand, Rvalue, Terminator};

/// What every integer of the loop must stay below, in size.
const LIMIT: u128 = 1 << 62;

const INT: Num = Num::Int { bits: 64, signed: true };
const FLOAT: Num = Num::Float { bits: 64 };

fn is_int(ty: Ty) -> bool {
    matches!(ty, Ty::Int(t) if t.bits() == 64 && t.signed())
}

fn is_float(ty: Ty) -> bool {
    matches!(ty, Ty::Float(hir::FloatTy::F64))
}

/// The expression a body comes down to: itself, or the tail of a block
/// without statements.
fn tail_of(body: &hir::Body, e: ExprId) -> ExprId {
    match &body.expr(e).kind {
        ExprKind::Block { stmts, tail: Some(t) } if stmts.is_empty() => tail_of(body, *t),
        _ => e,
    }
}

/// A loop found to keep its integers small.
pub(super) struct Small {
    /// The variables that must be at least 0 and below `2^bits` when the
    /// loop starts: its own, and those it reads without changing them.
    inputs: Vec<hir::LocalId>,
    /// Where the loop ends, which must be below `2^bits` too.
    end: ExprId,
    bits: u32,
}

impl<'b, 'c> FnLower<'b, 'c> {
    /// The receiver of `e` when it is `xs.count` on a list.
    fn list_count(&self, e: ExprId) -> Option<ExprId> {
        let ExprKind::Call { func, receiver: Some(r), ref args, .. } = self.body.expr(e).kind else {
            return None;
        };
        let def = self.l.hir.func(func);
        let on_list = matches!(def.kind, FuncKind::Method { adt, .. } if Some(adt) == self.l.hir.list);
        let ours = def.body.as_ref().is_some_and(|b| b.root.is_some_and(|root| super::is_intrinsic(b, root)));
        (on_list && ours && args.is_empty() && def.name.rsplit('.').next() == Some("count")).then_some(r)
    }

    /// A variable of this function that only this function's own
    /// statements can change.
    pub(super) fn plain_local(&self, l: hir::LocalId) -> bool {
        let d = self.body.local(l);
        !d.boxed && !d.inout && !d.is_self && !self.cells[l.0 as usize]
    }

    /// The plan for `while cond { body }`, when its integers stay small.
    pub(super) fn small_loop(&mut self, cond: ExprId, body: ExprId) -> Option<Small> {
        if self.wrap {
            return None;
        }
        let ExprKind::Binary(hir::BinOp::Lt, a, end) = self.body.expr(cond).kind else { return None };
        let ExprKind::Local(j) = self.body.expr(a).kind else { return None };
        if !is_int(self.ty(a)) || !self.plain_local(j) {
            return None;
        }
        let ExprKind::Block { ref stmts, tail: None } = self.body.expr(body).kind else { return None };
        let (last, rest) = stmts.split_last()?;
        // `j += 1` ends each turn, and nothing else changes `j`.
        match last {
            hir::Stmt::CompoundAssign { target, op: hir::BinOp::Add, value }
                if matches!(self.body.expr(*target).kind, ExprKind::Local(l) if l == j)
                    && matches!(self.body.expr(*value).kind, ExprKind::Lit(hir::Lit::Int(1))) => {}
            _ => return None,
        }
        // The greatest power of two the loop's own expressions allow.
        for bits in [31u32, 29, 20, 15, 10] {
            let mut inputs = vec![j];
            if self.small_body(j, end, rest, bits, &mut inputs).is_some() {
                // Each input is tested where it is kept.
                if inputs.iter().any(|l| self.var_place(*l).is_none()) {
                    return None;
                }
                return Some(Small { inputs, end, bits });
            }
        }
        None
    }

    /// Whether every integer of the statements stays below [`LIMIT`] when
    /// the variables are below `2^bits`; the variables read are added to
    /// `inputs`.
    fn small_body(
        &self,
        j: hir::LocalId,
        end: ExprId,
        stmts: &[hir::Stmt],
        bits: u32,
        inputs: &mut Vec<hir::LocalId>,
    ) -> Option<()> {
        let top = (1u128 << bits) - 1;
        let mut env: HashMap<hir::LocalId, u128> = HashMap::new();
        env.insert(j, top);
        // Where it ends: a variable (an input), a literal, or the count of
        // a list, which the statements below cannot change.
        match &self.body.expr(end).kind {
            ExprKind::Lit(hir::Lit::Int(v)) if (0..=top as i128).contains(v) => {}
            ExprKind::Local(n) if is_int(self.ty(end)) && self.plain_local(*n) && *n != j => {
                if !inputs.contains(n) {
                    inputs.push(*n);
                }
            }
            _ => {
                let r = self.list_count(end)?;
                let ExprKind::Local(xs) = self.body.expr(r).kind else { return None };
                if !self.plain_local(xs) {
                    return None;
                }
            }
        }
        let mut worth = false;
        for s in stmts {
            match s {
                hir::Stmt::Let { local, init: Some(e) } => {
                    let b = self.small_expr(self.body, true, *e, &env, inputs, top, 0, &mut worth)?;
                    if !self.plain_local(*local) || self.body.local(*local).mutable {
                        return None;
                    }
                    env.insert(*local, b);
                }
                hir::Stmt::Assign { target, value } | hir::Stmt::CompoundAssign { target, value, .. } => {
                    let ExprKind::Local(x) = self.body.expr(*target).kind else { return None };
                    if !is_float(self.ty(*target)) || !self.plain_local(x) {
                        return None;
                    }
                    if let hir::Stmt::CompoundAssign { op, .. } = s
                        && !matches!(op, hir::BinOp::Add | hir::BinOp::Sub | hir::BinOp::Mul | hir::BinOp::Div)
                    {
                        return None;
                    }
                    self.small_expr(self.body, true, *value, &env, inputs, top, 0, &mut worth)?;
                }
                _ => return None,
            }
        }
        worth.then_some(())
    }

    /// The greatest size of the integer `e` (0 for a float), when every
    /// integer inside it stays below [`LIMIT`]. `own` says the expression
    /// is this function's; otherwise it is the body of a function called,
    /// whose only variables are its parameters, in `env`.
    #[allow(clippy::too_many_arguments)]
    fn small_expr(
        &self,
        body: &hir::Body,
        own: bool,
        e: ExprId,
        env: &HashMap<hir::LocalId, u128>,
        inputs: &mut Vec<hir::LocalId>,
        top: u128,
        depth: u32,
        worth: &mut bool,
    ) -> Option<u128> {
        let ty = |x: ExprId| if own { self.ty(x) } else { body.expr(x).ty };
        let fits = |b: u128| (b < LIMIT).then_some(b);
        match &body.expr(e).kind {
            ExprKind::Lit(hir::Lit::Int(v)) if is_int(ty(e)) => fits(v.unsigned_abs()),
            ExprKind::Lit(hir::Lit::Float(_)) if is_float(ty(e)) => Some(0),
            ExprKind::Local(l) => {
                if let Some(b) = env.get(l) {
                    return Some(*b);
                }
                if !own {
                    return None;
                }
                if is_float(ty(e)) {
                    return self.plain_local(*l).then_some(0);
                }
                if !is_int(ty(e)) || !self.plain_local(*l) {
                    return None;
                }
                if !inputs.contains(l) {
                    inputs.push(*l);
                }
                Some(top)
            }
            ExprKind::Block { stmts, tail: Some(t) } if stmts.is_empty() => {
                self.small_expr(body, own, *t, env, inputs, top, depth, worth)
            }
            ExprKind::Binary(op, a, b) => {
                let x = self.small_expr(body, own, *a, env, inputs, top, depth, worth)?;
                let y = self.small_expr(body, own, *b, env, inputs, top, depth, worth)?;
                if is_float(ty(*a)) && is_float(ty(*b)) {
                    return matches!(op, hir::BinOp::Add | hir::BinOp::Sub | hir::BinOp::Mul | hir::BinOp::Div)
                        .then_some(0);
                }
                if !is_int(ty(*a)) || !is_int(ty(*b)) {
                    return None;
                }
                match op {
                    hir::BinOp::Add | hir::BinOp::Sub => fits(x.checked_add(y)?),
                    hir::BinOp::Mul => {
                        *worth = true;
                        fits(x.checked_mul(y)?)
                    }
                    // By a literal above 0 only: nothing to fail on.
                    hir::BinOp::Div | hir::BinOp::Rem if matches!(body.expr(*b).kind, ExprKind::Lit(hir::Lit::Int(k)) if k > 0) => {
                        Some(x)
                    }
                    _ => None,
                }
            }
            ExprKind::Builtin(hir::Builtin::Convert, args) if args.len() == 1 => {
                if !is_float(ty(e)) || !is_int(ty(args[0])) {
                    return None;
                }
                self.small_expr(body, own, args[0], env, inputs, top, depth, worth)?;
                Some(0)
            }
            ExprKind::Call { func, receiver: None, args, defaults, .. } if depth < 3 => {
                let (callee, t) = self.small_function(*func)?;
                if !defaults.is_empty() || args.len() != callee.params.len() {
                    return None;
                }
                let mut inner = HashMap::new();
                for (i, a) in args {
                    let b = self.small_expr(body, own, *a, env, inputs, top, depth, worth)?;
                    inner.insert(*callee.params.get(*i)?, b);
                }
                *worth = true;
                self.small_expr(callee, false, t, &inner, inputs, top, depth + 1, worth)
            }
            // An element of a list of floats, at an index that stays small.
            ExprKind::Call { .. } if own && is_float(ty(e)) => {
                let (r, index) = self.list_get(e)?;
                let ExprKind::Local(xs) = self.body.expr(r).kind else { return None };
                if !self.plain_local(xs) {
                    return None;
                }
                self.small_expr(body, own, index, env, inputs, top, depth, worth)?;
                Some(0)
            }
            _ => None,
        }
    }

    /// The body of `func` and the expression it comes down to, when it is
    /// a function of integers and floats with one expression for a body.
    fn small_function(&self, func: hir::FuncId) -> Option<(&'b hir::Body, ExprId)> {
        let hir: &'b hir::Hir = self.l.hir;
        let def = hir.func(func);
        let plain = matches!(def.kind, FuncKind::Free)
            && def.generics.is_empty()
            && def
                .params
                .iter()
                .all(|p| !p.inout && !p.lazy && p.default.is_none() && (is_int(p.ty) || is_float(p.ty)))
            && (is_int(def.ret) || is_float(def.ret));
        let body = def.body.as_ref().filter(|_| plain)?;
        if body.params.len() != def.params.len() {
            return None;
        }
        let root = body.root?;
        Some((body, tail_of(body, root)))
    }

    /// The test before a small loop: whether its inputs and its end are
    /// at least 0 and below the power of two it needs.
    pub(super) fn small_test(&mut self, plan: &Small) -> Operand {
        let site = self.l.program.add_data(Vec::new());
        let unsigned = Num::Int { bits: 64, signed: false };
        let byte = Num::Int { bits: 8, signed: false };
        let bound = self.int(1i64 << plan.bits, MTy::I64);
        let mut all = self.int(1, MTy::I8);
        let mut values = Vec::new();
        for l in &plan.inputs {
            if let Some(p) = self.var_place(*l) {
                values.push(Operand::Copy(p));
            }
        }
        self.open_temps();
        let end = self.expr(plan.end);
        let end = self.op(end, MTy::I64);
        let end = self.compute(MTy::I64, Rvalue::Use(end));
        self.close_temps();
        values.push(end);
        for v in values {
            // One comparison: a negative number is a huge one, unsigned.
            let ok = self.compute(MTy::I8, Rvalue::Bin(BinOp::Lt, unsigned, v, bound, site));
            all = self.compute(MTy::I8, Rvalue::Bin(BinOp::And, byte, all, ok, site));
        }
        all
    }

    /// `while cond { body }` written twice behind the test of `plan`.
    pub(super) fn small_while(&mut self, plan: &Small, cond: ExprId, body: ExprId) {
        let ok = self.small_test(plan);
        let (fast, slow, join) = (self.new_block(), self.new_block(), self.new_block());
        self.term_to(Terminator::Branch { cond: ok, then: fast, els: slow }, fast);
        self.wrap = true;
        self.plain_while(cond, body);
        self.wrap = false;
        self.term_to(Terminator::Goto(join), slow);
        self.plain_while(cond, body);
        self.term_to(Terminator::Goto(join), join);
    }

    /// In the unchecked copy of a small loop: the call `e` of a function
    /// of one expression, written in place with unchecked integers.
    pub(super) fn small_call(&mut self, e: ExprId) -> Option<Val> {
        let ExprKind::Call { func, receiver: None, ref args, ref defaults, .. } = self.body.expr(e).kind else {
            return None;
        };
        let (callee, t) = self.small_function(func)?;
        if !defaults.is_empty() || args.len() != callee.params.len() {
            return None;
        }
        let mut env: HashMap<hir::LocalId, Operand> = HashMap::new();
        for (i, a) in args {
            let ty = self.ty(*a);
            let mty = if is_int(ty) { MTy::I64 } else { MTy::F64 };
            let v = self.expr(*a);
            let v = self.op(v, mty);
            // Its own copy: a later argument cannot change it.
            let v = self.compute(mty, Rvalue::Use(v));
            env.insert(*callee.params.get(*i)?, v);
        }
        self.small_inline(callee, t, &env).map(Val::Op)
    }

    /// The value of `e`, an expression of a function called from a small
    /// loop, with its parameters in `env`.
    fn small_inline(&mut self, body: &hir::Body, e: ExprId, env: &HashMap<hir::LocalId, Operand>) -> Option<Operand> {
        let site = self.l.program.add_data(Vec::new());
        match &body.expr(e).kind {
            ExprKind::Lit(hir::Lit::Int(v)) => Some(self.int(i64::try_from(*v).ok()?, MTy::I64)),
            ExprKind::Lit(hir::Lit::Float(v)) => Some(Operand::Const(Const::F64(*v))),
            ExprKind::Local(l) => env.get(l).copied(),
            ExprKind::Block { stmts, tail: Some(t) } if stmts.is_empty() => self.small_inline(body, *t, env),
            ExprKind::Binary(op, a, b) => {
                let x = self.small_inline(body, *a, env)?;
                let y = self.small_inline(body, *b, env)?;
                let int = is_int(body.expr(*a).ty);
                let (num, mty) = if int { (INT, MTy::I64) } else { (FLOAT, MTy::F64) };
                let mop = match op {
                    hir::BinOp::Add if int => BinOp::AddWrap,
                    hir::BinOp::Sub if int => BinOp::SubWrap,
                    hir::BinOp::Mul if int => BinOp::MulWrap,
                    hir::BinOp::Add => BinOp::Add,
                    hir::BinOp::Sub => BinOp::Sub,
                    hir::BinOp::Mul => BinOp::Mul,
                    hir::BinOp::Div => BinOp::Div,
                    hir::BinOp::Rem if int => BinOp::Rem,
                    _ => return None,
                };
                Some(self.compute(mty, Rvalue::Bin(mop, num, x, y, site)))
            }
            ExprKind::Builtin(hir::Builtin::Convert, args) if args.len() == 1 => {
                let value = self.small_inline(body, args[0], env)?;
                Some(self.compute(MTy::F64, Rvalue::Cast { from: INT, to: FLOAT, value, site }))
            }
            ExprKind::Call { func, receiver: None, args, .. } => {
                let (callee, t) = self.small_function(*func)?;
                let mut inner = HashMap::new();
                for (i, a) in args {
                    let v = self.small_inline(body, *a, env)?;
                    inner.insert(*callee.params.get(*i)?, v);
                }
                self.small_inline(callee, t, &inner)
            }
            _ => None,
        }
    }

    /// Whether an integer operation of this type is written unchecked
    /// here: in the proven copy of a small loop.
    pub(super) fn unchecked(&self, num: Num) -> bool {
        self.wrap && num == INT
    }
}
